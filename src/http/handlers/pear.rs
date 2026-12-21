use laravel::prelude::*;
use serde_json::{Value, json};

use super::pear_auth;

#[path = "pear_policy.rs"]
mod policies;
pub use policies::{Policy, ROUTES, policy};

pub fn plugin_enabled(name: &str) -> bool {
    laravel::config()
        .section::<crate::config::services::Pear>()
        .enabled(name)
}

pub async fn render(req: &Request, template: &str, mut data: Value) -> laravel::Result<Response> {
    let name = template.trim_end_matches(".html").replace('/', ".");
    if name == "system.login" {
        return Ok(laravel::inertia::render("PearLogin", ()).into_response());
    }
    if !data.is_object() {
        data = json!({});
    }
    data["permissions"] = json!(pear_auth::permissions(req).await?);
    Ok(view(name, data).render()?.into_response())
}

pub async fn replacement_page(req: &Request) -> laravel::Result<Option<Response>> {
    if plugin_enabled("replacePage") {
        return Ok(Some(render(req, "replacePage_index", json!({})).await?));
    }
    Ok(None)
}

pub async fn missing(req: Request) -> laravel::Result<Response> {
    Ok(render(&req, "errors/404", json!({})).await?.with_status(404))
}
