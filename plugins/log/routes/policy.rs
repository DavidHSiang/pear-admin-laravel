use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/log/",
        Policy {
            login: true,
            permission: Some("system:log:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/log/loginLog",
        Policy {
            login: true,
            permission: Some("system:log:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/log/operateLog",
        Policy {
            login: true,
            permission: Some("system:log:main"),
            audit: false,
            limit: None,
        },
    ),
];
