use crate::http::handlers::pear::Policy;
use crate::plugins::Hooks;
use laravel::prelude::*;
use url::Url;

const ROUTE: &str = "/system/marketplace/";
pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: &[(
        "GET",
        ROUTE,
        Policy {
            login: true,
            permission: Some("system:marketplace:main"),
            audit: false,
            limit: None,
        },
    )],
    ..Hooks::EMPTY
};

fn routes(router: &mut Router) {
    router.get(ROUTE, index);
}

async fn index() -> laravel::Result<Response> {
    let config = laravel::config();
    let driver = match config.database.default.as_str() {
        "postgres" => "postgres",
        "mysql" => "mysql",
        "sqlite" => "sqlite",
        _ => return Err(laravel::abort(500)),
    };
    let base = match std::env::var("PEAR_MARKETPLACE_URL") {
        Ok(value) if !value.is_empty() => {
            let url = Url::parse(&value).map_err(|_| laravel::abort(500))?;
            if !matches!(url.scheme(), "http" | "https")
                || url.host().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(laravel::abort(500));
            }
            url.to_string()
        }
        _ => "/marketplace/index.html".to_owned(),
    };
    Ok(Redirect::to(format!("{base}?db={driver}&embed=1"))
        .with_status(302)
        .with_header("Cache-Control", "no-store")
        .with_header("Referrer-Policy", "no-referrer"))
}
