use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[(
    "GET",
    "/hello_world/",
    Policy {
        login: false,
        permission: None,
        audit: false,
        limit: None,
    },
)];
