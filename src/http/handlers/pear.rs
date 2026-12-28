use laravel::inertia::props;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::pear_auth;

#[path = "pear_policy.rs"]
mod policies;
pub use policies::{Policy, ROUTES, policy};

pub async fn render(req: &Request, template: &str, mut data: Value) -> laravel::Result<Response> {
    let name = template.trim_end_matches(".html").replace('/', ".");
    if name == "system.login" {
        let options = crate::plugins::login_options().await?;
        let membership = crate::plugins::active().any(|p| p.id == "membership");
        return Ok(
            laravel::inertia::render("PearLogin", props! {loginOptions=>options, membership=>membership})
                .into_response()
                .with_header("Cache-Control", "private, no-store"),
        );
    }
    if !data.is_object() {
        data = json!({});
    }
    data["pear_fragment"] = json!(req.ajax());
    data["permissions"] = json!(pear_auth::permissions(req).await?);
    Ok(view(name, data).render()?.into_response())
}

pub async fn missing(req: Request) -> laravel::Result<Response> {
    Ok(render(&req, "errors/404", json!({})).await?.with_status(404))
}
