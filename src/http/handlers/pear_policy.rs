#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub login: bool,
    pub permission: Option<&'static str>,
    pub audit: bool,
    pub limit: Option<&'static str>,
}

const fn theme(login: bool, permission: Option<&'static str>) -> Policy {
    Policy {
        login,
        permission,
        audit: false,
        limit: None,
    }
}

// Route policies follow the decorators of the pinned Pear Admin release.
pub const ROUTES: &[(&str, &str, Policy)] = &[
    (
        "GET",
        "/system/plugins/",
        Policy {
            login: true,
            permission: Some("system:plugin:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/plugins/data",
        Policy {
            login: true,
            permission: Some("system:plugin:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/plugins/status",
        Policy {
            login: true,
            permission: Some("system:plugin:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/plugins/upload",
        Policy {
            login: true,
            permission: Some("system:plugin:manage"),
            audit: false,
            limit: Some("10 per minute"),
        },
    ),
    (
        "POST",
        "/system/plugins/upload/discard",
        Policy {
            login: true,
            permission: Some("system:plugin:manage"),
            audit: false,
            limit: Some("20 per minute"),
        },
    ),
    (
        "POST",
        "/system/plugins/change",
        Policy {
            login: true,
            permission: Some("system:plugin:manage"),
            audit: false,
            limit: Some("5 per minute"),
        },
    ),
    ("GET", "/system/dashboard", theme(true, None)),
    ("GET", "/frontend/theme/current.js", theme(false, None)),
    ("GET", "/frontend/theme/current.json", theme(false, None)),
    ("GET", "/system/theme/current.js", theme(false, None)),
    ("GET", "/system/theme/current.json", theme(false, None)),
    ("GET", "/system/theme/image/<digest>", theme(false, None)),
    ("GET", "/system/theme/", theme(true, Some("system:theme:main"))),
    ("GET", "/system/theme/list", theme(true, Some("system:theme:main"))),
    (
        "GET",
        "/system/theme/thumbnail/<digest>",
        theme(true, Some("system:theme:main")),
    ),
    (
        "GET",
        "/system/theme/illustration/<digest>",
        theme(true, Some("system:theme:preview")),
    ),
    (
        "GET",
        "/system/theme/preview.js",
        theme(true, Some("system:theme:preview")),
    ),
    ("GET", "/system/theme/market", theme(true, Some("system:theme:install"))),
    (
        "POST",
        "/system/theme/install",
        theme(true, Some("system:theme:install")),
    ),
    ("POST", "/system/theme/apply", theme(true, Some("system:theme:apply"))),
    (
        "POST",
        "/system/theme/rollback",
        theme(true, Some("system:theme:apply")),
    ),
    (
        "POST",
        "/system/theme/forget-rollback",
        theme(true, Some("system:theme:apply")),
    ),
    ("POST", "/system/theme/remove", theme(true, Some("system:theme:remove"))),
    (
        "GET",
        "/",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/passport/getCaptcha",
        Policy {
            login: false,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/passport/login",
        Policy {
            login: false,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/passport/login",
        Policy {
            login: false,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/passport/logout",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/rights/configs",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/rights/message",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/rights/menu",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/rights/welcome",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/user/",
        Policy {
            login: true,
            permission: Some("system:user:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/user/data",
        Policy {
            login: true,
            permission: Some("system:user:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/user/add",
        Policy {
            login: true,
            permission: Some("system:user:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/user/save",
        Policy {
            login: true,
            permission: Some("system:user:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/user/remove/<int:id>",
        Policy {
            login: true,
            permission: Some("system:user:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/user/edit/<int:id>",
        Policy {
            login: true,
            permission: Some("system:user:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/update",
        Policy {
            login: true,
            permission: Some("system:user:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/user/center",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/updateInfo",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/user/editPassword",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/editPassword",
        Policy {
            login: true,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/enable",
        Policy {
            login: true,
            permission: Some("system:user:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/user/disable",
        Policy {
            login: true,
            permission: Some("system:user:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/role/",
        Policy {
            login: true,
            permission: Some("system:role:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/role/data",
        Policy {
            login: true,
            permission: Some("system:role:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/role/add",
        Policy {
            login: true,
            permission: Some("system:role:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/role/save",
        Policy {
            login: true,
            permission: Some("system:role:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/role/power/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:role:power"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/role/getRolePower/<int:id>",
        Policy {
            login: true,
            permission: Some("system:role:main"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/role/saveRolePower",
        Policy {
            login: true,
            permission: Some("system:role:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/role/edit/<int:id>",
        Policy {
            login: true,
            permission: Some("system:role:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/role/update",
        Policy {
            login: true,
            permission: Some("system:role:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/role/enable",
        Policy {
            login: true,
            permission: Some("system:role:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/role/disable",
        Policy {
            login: true,
            permission: Some("system:role:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/role/remove/<int:id>",
        Policy {
            login: true,
            permission: Some("system:role:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/power/",
        Policy {
            login: true,
            permission: Some("system:power:main"),
            audit: false,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/power/data",
        Policy {
            login: true,
            permission: Some("system:power:main"),
            audit: false,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/power/add",
        Policy {
            login: true,
            permission: Some("system:power:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/power/selectParent",
        Policy {
            login: true,
            permission: Some("system:power:main"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/power/save",
        Policy {
            login: true,
            permission: Some("system:power:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/power/edit/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:power:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/power/update",
        Policy {
            login: true,
            permission: Some("system:power:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/power/enable",
        Policy {
            login: true,
            permission: Some("system:power:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/power/disable",
        Policy {
            login: true,
            permission: Some("system:power:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/power/remove/<int:id>",
        Policy {
            login: true,
            permission: Some("system:power:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/power/batchRemove",
        Policy {
            login: true,
            permission: Some("system:power:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dept/",
        Policy {
            login: true,
            permission: Some("system:dept:main"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/dept/data",
        Policy {
            login: true,
            permission: Some("system:dept:main"),
            audit: true,
            limit: Some("60 per minute"),
        },
    ),
    (
        "GET",
        "/system/dept/add",
        Policy {
            login: true,
            permission: Some("system:dept:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dept/tree",
        Policy {
            login: true,
            permission: Some("system:dept:main"),
            audit: true,
            limit: None,
        },
    ),
    (
        "POST",
        "/system/dept/save",
        Policy {
            login: true,
            permission: Some("system:dept:add"),
            audit: true,
            limit: None,
        },
    ),
    (
        "GET",
        "/system/dept/edit",
        Policy {
            login: true,
            permission: Some("system:dept:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dept/enable",
        Policy {
            login: true,
            permission: Some("system:dept:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dept/disable",
        Policy {
            login: true,
            permission: Some("system:dept:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "PUT",
        "/system/dept/update",
        Policy {
            login: true,
            permission: Some("system:dept:edit"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dept/remove/<int:_id>",
        Policy {
            login: true,
            permission: Some("system:dept:remove"),
            audit: true,
            limit: None,
        },
    ),
    (
        "DELETE",
        "/system/dept/batchRemove",
        Policy {
            login: true,
            permission: Some("system:dept:remove"),
            audit: true,
            limit: None,
        },
    ),
];

pub fn policy(method: &str, path: &str) -> Option<Policy> {
    let method = if method == "HEAD" { "GET" } else { method };
    crate::plugins::routes().find_map(|(verb, rule, policy)| {
        if *verb != method {
            return None;
        }
        let path = path.trim_end_matches('/');
        let rule = rule.trim_end_matches('/');
        if rule == path {
            return Some(*policy);
        }
        let (prefix, parameter) = rule.rsplit_once('/')?;
        let (actual, value) = path.rsplit_once('/')?;
        (prefix == actual
            && parameter.starts_with('<')
            && !value.is_empty()
            && (!parameter.starts_with("<int:") || value.parse::<u64>().is_ok()))
        .then_some(*policy)
    })
}
