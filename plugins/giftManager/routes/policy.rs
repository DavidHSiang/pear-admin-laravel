use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/gift/",
        Policy {
            login: true,
            permission: Some("system:gift:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/gift/add",
        Policy {
            login: true,
            permission: Some("system:gift:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/gift/data",
        Policy {
            login: true,
            permission: Some("system:gift:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/gift/enable",
        Policy {
            login: true,
            permission: Some("system:gift:edit"),
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/gift/disable",
        Policy {
            login: true,
            permission: Some("system:gift:edit"),
            audit: false,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/gift/remove/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:gift:remove"),
            audit: false,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/gift/save",
        Policy {
            login: true,
            permission: Some("system:gift:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/gift/edit/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:gift:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/gift/update",
        Policy {
            login: true,
            permission: Some("system:gift:edit"),
            audit: true,
            limit: None,
        },
    ),
];
