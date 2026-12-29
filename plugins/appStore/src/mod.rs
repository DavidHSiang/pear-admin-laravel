use crate::{
    http::handlers::{
        pear::{self, Policy},
        pear_auth, plugin_console as host,
    },
    models::User,
    plugins::Hooks,
};
use laravel::{auth::Auth, hash::Password, http::middleware::Timeout, prelude::*, validation::ValidRequest};
use serde_json::json;
use std::time::Duration;

const PAGE: &str = "/system/app-store/";
const CATALOG: &str = "/system/app-store/catalog";
const PREVIEW: &str = "/system/app-store/preview";
const UPDATES: &str = "/system/app-store/updates";
mod catalog;
const ACCESS: &str = "system:appstore:main";
const VIEW: Policy = Policy {
    login: true,
    permission: Some(ACCESS),
    audit: false,
    limit: None,
};

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    static_prefixes: &["/static/plugins/appStore/"],
    policies: &[
        ("GET", PAGE, VIEW),
        (
            "GET",
            CATALOG,
            Policy {
                limit: Some("30 per minute"),
                ..VIEW
            },
        ),
        (
            "POST",
            PREVIEW,
            Policy {
                limit: Some("10 per minute"),
                ..VIEW
            },
        ),
        (
            "GET",
            UPDATES,
            Policy {
                limit: Some("30 per minute"),
                ..VIEW
            },
        ),
        (
            "POST",
            UPDATES,
            Policy {
                limit: Some("5 per minute"),
                ..VIEW
            },
        ),
    ],
    ..Hooks::EMPTY
};

fn routes(router: &mut Router) {
    router.get(PAGE, index);
    router
        .get(UPDATES, updates::index)
        .middleware(Timeout::after(Duration::from_secs(40)));
    router
        .post(UPDATES, updates::store)
        .middleware(Timeout::after(Duration::from_secs(480)));
    router
        .get(CATALOG, catalog)
        .middleware(Timeout::after(Duration::from_secs(40)));
    router
        .post(PREVIEW, store)
        .middleware(Timeout::after(Duration::from_secs(150)));
}

async fn index(req: Request) -> laravel::Result<Response> {
    let actor = pear_auth::user(&req).await?.or_abort(403)?;
    let can_manage = host::can_manage(&actor).await?;
    Ok(
        pear::render(&req, "plugins/appStore/index.html", json!({"can_manage":can_manage}))
            .await?
            .with_header("Cache-Control", "private, no-store"),
    )
}

struct Market {
    driver: String,
    revision: String,
    total: usize,
    offers: Vec<catalog::Offer>,
}

async fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| host::denied(503, "市场服务暂不可用"))?
        .map_err(|message| host::denied(502, message))
}

async fn market() -> Result<Market, Response> {
    let local = host::query(json!({"op":"list"})).await?;
    let driver = laravel::config().database.default.to_string();
    background(move || {
        let total = local["items"]
            .as_array()
            .ok_or("未取得已安装插件")?
            .iter()
            .filter(|p| p["installed"] == true)
            .count();
        let revision = local["revision"].as_str().ok_or("插件列表不可用")?.to_owned();
        let offers = catalog::list(&driver, &local)?;
        Ok(Market {
            driver,
            revision,
            total,
            offers,
        })
    })
    .await
}

fn success(data: serde_json::Value) -> Response {
    host::reply(200, json!({"success":true, "data":data}))
}

async fn catalog() -> Response {
    let market = match market().await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let items: Vec<_> = market.offers.into_iter().map(|offer| offer.item).collect();
    success(json!({"driver":market.driver,"items":items}))
}

#[laravel::input]
#[validate(authenticated)]
struct Selection {
    #[validate(required, max_length(64))]
    plugin: String,
    #[validate(required, max_length(256))]
    version: String,
    #[validate(required, max_length(64))]
    sha256: String,
}

async fn store(input: ValidRequest<Selection>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    let Some(actor) = host::operator(&req).await? else {
        return Ok(host::denied(403, "无操作权限或会话已失效"));
    };
    if !host::valid_id(&form.plugin) || !host::valid_digest(&form.sha256) {
        return Ok(host::denied(422, "插件 ID 或校验值无效"));
    }
    let market = match market().await {
        Ok(value) => value,
        Err(response) => return Ok(response),
    };
    let Some(offer) = market.offers.into_iter().find(|offer| offer.item["id"] == form.plugin) else {
        return Ok(host::denied(409, "插件已下架，请刷新应用市场"));
    };
    if let Err(message) = offer.pin(&form.version, &form.sha256, false) {
        return Ok(host::denied(409, message));
    }
    let expected = offer.item.clone();
    let package = match background(move || offer.download()).await {
        Ok(file) => file,
        Err(response) => return Ok(response),
    };
    Ok(
        host::manager(json!({"op":"preview","actor":actor,"scope":host::scope(&req)?,
                    "expected":expected,"file":package.path()}))
        .await,
    )
}

mod updates {
    use super::*;
    use std::collections::HashSet;

    pub(super) async fn index(req: Request) -> laravel::Result<Response> {
        let actor = pear_auth::user(&req).await?.or_abort(403)?;
        if !pear_auth::allowed(&actor, "system:plugin:main").await? {
            return Ok(host::denied(403, "无插件查看权限"));
        }
        let market = match market().await {
            Ok(value) => value,
            Err(response) => return Ok(response),
        };
        let matched = market.offers.iter().filter(|offer| offer.comparable).count();
        let items: Vec<_> = market
            .offers
            .iter()
            .filter(|o| o.newer)
            .map(|o| {
                json!({
                    "id":o.item["id"],"version":o.item["version"],"sha256":o.item["sha256"],"blocked":o.blocked
                })
            })
            .collect();
        Ok(success(json!({"matched":matched,"total":market.total,"items":items})))
    }

    #[laravel::input]
    struct Release {
        #[validate(required, max_length(64))]
        id: String,
        #[validate(required, max_length(256))]
        version: String,
        #[validate(required, max_length(64))]
        sha256: String,
    }

    #[laravel::input]
    #[validate(authenticated)]
    pub(super) struct Update {
        #[validate(required, max_length(64))]
        revision: String,
        #[validate(required, min_items(1), max_items(256))]
        plugins: Vec<Release>,
        #[validate(required)]
        password: Password,
    }

    pub(super) async fn store(auth: Auth<User>, input: ValidRequest<Update>) -> laravel::Result<Response> {
        let (form, req) = input.into_parts();
        let Some(actor) = host::operator(&req).await? else {
            return Ok(host::denied(403, "无操作权限或会话已失效"));
        };
        let mut seen = HashSet::new();
        if !host::valid_digest(&form.revision)
            || form
                .plugins
                .iter()
                .any(|p| !host::valid_id(&p.id) || !host::valid_digest(&p.sha256) || !seen.insert(&p.id))
        {
            return Ok(host::denied(422, "更新清单无效，请重新检查更新"));
        }
        if !host::check_password(&auth, &form.password).await? {
            return Ok(host::denied(403, "当前密码不正确"));
        }
        let market = match market().await {
            Ok(value) => value,
            Err(response) => return Ok(response),
        };
        if market.revision != form.revision {
            return Ok(host::denied(409, "插件列表已变化，请刷新重试"));
        }
        let mut selected = Vec::new();
        for pin in form.plugins {
            let Some(offer) = market.offers.iter().find(|o| o.item["id"] == pin.id) else {
                return Ok(host::denied(409, "待更新插件已下架"));
            };
            if let Err(message) = offer.pin(&pin.version, &pin.sha256, true) {
                return Ok(host::denied(409, message));
            }
            selected.push(pin.id);
        }
        let files = background(move || {
            let mut files = Vec::new();
            for offer in market.offers {
                if selected.iter().any(|id| offer.item["id"] == *id) {
                    let file = offer.download()?;
                    files.push((offer.item, file));
                }
            }
            Ok(files)
        })
        .await;
        let files = match files {
            Ok(files) => files,
            Err(response) => return Ok(response),
        };
        let plugins: Vec<_> = files
            .iter()
            .map(|(item, file)| {
                json!({
                    "id":item["id"],"version":item["version"],"sha256":item["sha256"],"file":file.path(),"expected":item
                })
            })
            .collect();
        Ok(host::manager(json!({"op":"update","actor":actor,"revision":form.revision,"plugins":plugins})).await)
    }
}
