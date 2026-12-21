use crate::http::handlers::{pear, pear_access, pear_auth, pear_ops, pear_plugins};
use laravel::prelude::*;

pub fn routes(route: &mut Router, plugins: &crate::config::services::Pear) {
    route.middleware(pear_auth::guard).group(|route| {
        pear_auth::routes(route);
        pear_access::routes(route);
        pear_ops::routes(route);
        pear_plugins::routes(route, plugins);
    });
    route.fallback(pear::missing);
}
