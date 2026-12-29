//! Static packages are linked once. Each application resolves its own active set at startup.
use std::{future::Future, net::IpAddr, pin::Pin};

use laravel::{console::Commands, prelude::*};
use serde_json::Value;

use crate::{
    config::services::Pear,
    http::handlers::pear::{Policy, ROUTES},
};

pub mod data;
#[path = "../plugins/mod.rs"]
mod packages;
pub mod support;
pub use packages::INSTALLED;

pub type Task<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;
pub type Route = (&'static str, &'static str, Policy);
type Audit = for<'a> fn(&'a Request, i64, bool, Option<&'a str>) -> Task<'a, ()>;
type DeliveryFailed = for<'a> fn(&'a Request, i64, &'a str) -> Task<'a, ()>;
type FrontendLink = fn() -> Task<'static, Option<(&'static str, &'static str)>>;

pub struct Hooks {
    pub routes: Option<fn(&mut Router)>,
    pub policies: &'static [Route],
    pub static_prefixes: &'static [&'static str],
    pub commands: Option<fn(&mut Commands)>,
    pub announce: Option<fn()>,
    pub booted: Option<fn() -> Task<'static, ()>>,
    pub homepage: Option<&'static str>,
    pub frontend_link: Option<FrontendLink>,
    pub trust_loopback: bool,
    pub client_ip: Option<fn(&Request) -> IpAddr>,
    pub login_options: Option<fn() -> Task<'static, Vec<Value>>>,
    pub account_page: Option<(&'static str, &'static str)>,
    pub profile: Option<fn(i64) -> Task<'static, Value>>,
    pub audit: Option<Audit>,
    pub delivery_failed: Option<DeliveryFailed>,
}

impl Hooks {
    pub const EMPTY: Self = Self {
        routes: None,
        policies: &[],
        static_prefixes: &[],
        commands: None,
        announce: None,
        booted: None,
        homepage: None,
        frontend_link: None,
        trust_loopback: false,
        client_ip: None,
        login_options: None,
        account_page: None,
        profile: None,
        audit: None,
        delivery_failed: None,
    };
}

pub struct Plugin {
    pub id: &'static str,
    pub default_enabled: bool,
    pub required: &'static [&'static str],
    pub menu: Option<&'static str>,
    pub profile_panel: Option<&'static str>,
    pub profile_script: Option<&'static str>,
    pub hooks: Hooks,
}

pub fn active() -> impl Iterator<Item = &'static Plugin> {
    laravel::config().section::<Pear>().active.clone().into_iter()
}

pub fn routes() -> impl Iterator<Item = &'static Route> {
    ROUTES
        .iter()
        .chain(crate::http::handlers::account_access::ROUTES)
        .chain(crate::accounts::ROUTES)
        .chain(active().flat_map(|p| p.hooks.policies))
}

pub async fn login_options() -> laravel::Result<Vec<Value>> {
    let mut items = Vec::new();
    for hook in active().filter_map(|p| p.hooks.login_options) {
        items.extend(hook().await?);
    }
    Ok(items)
}

pub fn homepage() -> Option<&'static str> {
    active().find_map(|p| p.hooks.homepage)
}

pub fn client_ip(req: &Request) -> IpAddr {
    active()
        .find_map(|p| p.hooks.client_ip)
        .map_or_else(|| req.ip(), |resolve| resolve(req))
}

pub async fn delivery_failed(req: &Request, id: i64, error: &str) -> laravel::Result<()> {
    for handler in active().filter_map(|p| p.hooks.delivery_failed) {
        handler(req, id, error).await?;
    }
    Ok(())
}

pub async fn audit(req: &Request, id: i64, success: bool, username: Option<&str>) -> laravel::Result<()> {
    for handler in active().filter_map(|p| p.hooks.audit) {
        handler(req, id, success, username).await?;
    }
    Ok(())
}

pub async fn profile(id: i64, mut data: Value) -> laravel::Result<Value> {
    let mut panels = Vec::new();
    let mut scripts = Vec::new();
    for plugin in active() {
        if let Some(hook) = plugin.hooks.profile {
            let extra = hook(id).await?;
            data.as_object_mut()
                .or_abort(500)?
                .extend(extra.as_object().or_abort(500)?.clone());
        }
        panels.extend(plugin.profile_panel);
        scripts.extend(plugin.profile_script);
    }
    data["profile_panels"] = serde_json::json!(panels);
    data["profile_scripts"] = serde_json::json!(scripts);
    Ok(data)
}

pub async fn booted() {
    for hook in active().filter_map(|p| p.hooks.booted) {
        hook().await.expect("Failed to boot a Pear plugin");
    }
    if std::env::args().nth(1).as_deref() == Some("serve")
        && let Ok(challenge) = std::env::var("PEAR_PANEL_VERIFY")
    {
        if let Ok(ids) = std::env::var("PEAR_PANEL_INSTALL") {
            data::refresh_menus(&ids).await.expect("Failed to refresh plugin menus");
        }
        let runtime = serde_json::json!({
            "challenge": challenge, "pid": std::process::id(),
            "active": active().map(|p|p.id).collect::<Vec<_>>(),
            "installed": INSTALLED.iter().map(|p|p.id).collect::<Vec<_>>(),
        });
        if tokio::fs::write("storage/pear-local/plugin-manager/started.json", runtime.to_string())
            .await
            .is_err()
        {
            tracing::error!("无法写入 Pear 插件启动校验结果");
        }
    }
}
