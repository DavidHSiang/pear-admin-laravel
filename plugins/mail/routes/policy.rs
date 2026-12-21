use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/mail/",
        Policy {
            login: true,
            permission: Some("system:mail:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/mail/data",
        Policy {
            login: true,
            permission: Some("system:mail:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/mail/add",
        Policy {
            login: true,
            permission: Some("system:mail:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/mail/save",
        Policy {
            login: true,
            permission: Some("system:mail:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/mail/remove/<int:id>",
        Policy {
            login: true,
            permission: Some("system:mail:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/mail/batchRemove",
        Policy {
            login: true,
            permission: Some("system:mail:remove"),
            audit: true,
            limit: None,
        },
    ),
];
