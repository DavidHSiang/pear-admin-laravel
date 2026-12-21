use crate::http::handlers::pear::Policy;
use crate::plugins::Route;

pub const ROUTES: &[Route] = &[
    (
        "GET",
        "/system/dict/",
        Policy {
            login: true,
            permission: Some("system:dict:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dict/dictType/data",
        Policy {
            login: true,
            permission: Some("system:dict:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/dict/dictType/add",
        Policy {
            login: true,
            permission: Some("system:dict:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/dict/dictType/save",
        Policy {
            login: true,
            permission: Some("system:dict:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dict/dictType/edit",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictType/update",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictType/enable",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictType/disable",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dict/dictType/remove/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:dict:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dict/dictData/data",
        Policy {
            login: true,
            permission: Some("system:dict:main"),
            audit: true,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/dict/dictData/add",
        Policy {
            login: true,
            permission: Some("system:dict:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/dict/dictData/save",
        Policy {
            login: true,
            permission: Some("system:dict:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dict/dictData/edit",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictData/update",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictData/enable",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dict/dictData/disable",
        Policy {
            login: true,
            permission: Some("system:dict:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dict/dictData/remove/<int:id>",
        Policy {
            login: true,
            permission: Some("system:dict:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dict/dictData/batchRemoveDictType",
        Policy {
            login: true,
            permission: Some("system:dict:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dict/dictData/batchRemoveDictData",
        Policy {
            login: true,
            permission: Some("system:dict:remove"),
            audit: true,
            limit: None,
        },
    ),
];
