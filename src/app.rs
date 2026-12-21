use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::http::middleware::{HandleInertiaRequests, example_middleware};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_commands(crate::console::pear_commands)
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, config| {
            let pear = config.section::<crate::config::services::Pear>().clone();
            for plugin in &pear.active {
                if let Some(announce) = plugin.hooks.announce {
                    announce();
                }
            }
            routing
                .web(move |route| routes::web::routes(route, &pear))
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .booted(|_| crate::plugins::booted())
        .with_middleware(|middleware, config| {
            if config
                .section::<crate::config::services::Pear>()
                .active
                .iter()
                .any(|p| p.hooks.trust_loopback)
            {
                middleware.trust_proxies(["127.0.0.1", "::1"]);
            }
            middleware.prepend(crate::http::middleware::route_conventions);
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
