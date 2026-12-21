use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/monitor/",
        Policy {
            login: true,
            permission: Some("system:monitor:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/monitor/polling",
        Policy {
            login: true,
            permission: Some("system:monitor:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/monitor/kill",
        Policy {
            login: true,
            permission: Some("system:monitor:main"),
            audit: false,
            limit: None,
        },
    ),
];
