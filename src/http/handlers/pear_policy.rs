#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub login: bool,
    pub permission: Option<&'static str>,
    pub audit: bool,
    pub limit: Option<&'static str>,
}

// Route policies follow the decorators of the pinned Pear Admin release.
pub const ROUTES: &[(&str, &str, Policy)] = &[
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
    (
        "GET",
        "/hello_world/",
        Policy {
            login: false,
            permission: None,
            audit: false,
            limit: None,
        },
    ),
];

pub fn policy(method: &str, path: &str) -> Option<Policy> {
    let method = if method == "HEAD" { "GET" } else { method };
    ROUTES.iter().find_map(|(verb, rule, policy)| {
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
