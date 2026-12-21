use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/user/profile",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/updateAvatar",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/file/",
        Policy {
            login: true,
            permission: Some("system:file:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/file/table",
        Policy {
            login: true,
            permission: Some("system:file:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/file/upload",
        Policy {
            login: true,
            permission: Some("system:file:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/file/upload",
        Policy {
            login: true,
            permission: Some("system:file:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/file/delete",
        Policy {
            login: true,
            permission: Some("system:file:delete"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/file/delete",
        Policy {
            login: true,
            permission: Some("system:file:delete"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/file/batchRemove",
        Policy {
            login: true,
            permission: Some("system:file:delete"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/file/batchRemove",
        Policy {
            login: true,
            permission: Some("system:file:delete"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/_uploads/photos/<name>",
        Policy {
            login: false,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
];
