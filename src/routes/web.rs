use crate::http::handlers::{pear, pear_access, pear_auth};
use laravel::prelude::*;

pub fn routes(route: &mut Router, plugins: &crate::config::services::Pear) {
    route.middleware(pear_auth::guard).group(|route| {
        pear_auth::routes(route);
        pear_access::routes(route);
        crate::http::handlers::account_access::routes(route);
        crate::accounts::routes(route);
        crate::http::handlers::plugin_console::routes(route);
        crate::http::handlers::themes::routes(route);
        for register in plugins.active.iter().filter_map(|p| p.hooks.routes) {
            register(route);
        }
    });
    route.fallback(pear::missing);
}
