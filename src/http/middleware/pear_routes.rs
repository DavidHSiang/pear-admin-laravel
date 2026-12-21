use laravel::{
    http::{Next, middleware},
    prelude::*,
};
use serde_json::json;

use crate::plugins;

fn matches(rule: &str, path: &str) -> bool {
    if rule == path {
        return true;
    }
    let Some((prefix, segment)) = rule.rsplit_once('/') else {
        return false;
    };
    if !segment.starts_with('<') {
        return false;
    }
    path.rsplit_once('/').is_some_and(|(p, id)| {
        p == prefix && !id.is_empty() && (!segment.starts_with("<int:") || id.bytes().all(|c| c.is_ascii_digit()))
    })
}

fn methods(path: &str) -> Vec<&'static str> {
    let framework_file = path.strip_prefix("/static/").is_some_and(|s| !s.is_empty())
        || plugins::active()
            .flat_map(|p| p.hooks.static_prefixes)
            .any(|prefix| path.strip_prefix(prefix).is_some_and(|s| !s.is_empty()));
    if framework_file {
        return vec!["GET", "HEAD", "OPTIONS"];
    }
    let mut found = Vec::new();
    for (verb, rule, _) in plugins::routes() {
        if matches(rule, path) {
            found.push(*verb);
            if *verb == "GET" {
                found.push("HEAD");
            }
        }
    }
    if !found.is_empty() {
        found.push("OPTIONS");
    }
    found
}

fn not_found() -> laravel::Result<Response> {
    Ok(view("errors.404", json!({"routing_error": true}))
        .render()?
        .into_response()
        .with_status(404))
}

#[middleware]
pub async fn route_conventions(req: Request, next: Next) -> laravel::Result<Response> {
    let path = req.path();
    if path.starts_with("/api/")
        || path.starts_with("/build/")
        || path.starts_with("/_workflow/")
        || path.starts_with("/broadcasting/")
        || path == "/up"
    {
        return Ok(next.run(req).await);
    }
    let verb = req.method().as_str();
    let allowed = methods(path);
    if allowed.is_empty() {
        if !path.ends_with('/') {
            let target = format!("{path}/");
            if methods(&target).contains(&verb) {
                let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
                let location = format!("{}{target}{query}", req.origin());
                return Ok(Response::new("").with_status(308).with_header("Location", location));
            }
        }
        if path.starts_with("/system/") {
            return not_found();
        }
    } else {
        if verb == "OPTIONS" {
            return Ok(Response::new("")
                .with_header("Content-Type", "text/html; charset=utf-8")
                .with_header("Allow", allowed.join(", ")));
        }
        if !allowed.contains(&verb) {
            return not_found();
        }
    }
    let response = next.run(req).await;
    if matches!(
        response.status(),
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
    ) {
        return not_found();
    }
    Ok(response)
}
