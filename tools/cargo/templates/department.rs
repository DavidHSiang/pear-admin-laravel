//! Reuse the verified v2 snapshot to build the same optional package for init and later installs.
use super::{account_tests, accounts, edit, organization};
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path};

pub(super) fn source(name: &str) -> bool {
    name.starts_with("resources/views/system/dept/")
        || name.starts_with("resources/views/system/user/")
        || matches!(
            name,
            "database/pear/schema.sql"
                | "database/seeders/pear.rs"
                | "public/static/system/admin/css/other/user.css"
                | "resources/pear/seed.json"
                | "src/http/handlers/pear_access/departments.rs"
                | "src/http/handlers/pear_access/users.rs"
                | "src/http/handlers/pear_policy.rs"
                | "src/plugins.rs"
                | "tests/pear_access.rs"
        )
}

pub(super) fn extract(core: &Path, plugins: &Path) -> Result<()> {
    let plugin = plugins.join("dept");
    fs::create_dir(&plugin)?;
    fs::write(
        plugin.join("plugin.toml"),
        r#"[plugin]
id = "dept"
name = "部门管理"
version = "1.0.0"
description = "维护部门层级，按部门管理用户"
category = "business"
default_enabled = true
"#,
    )?;
    fs::write(
        plugin.join("README.md"),
        "# 部门管理\n\n维护部门层级和用户的所属部门。停用后用户管理隐藏部门筛选和选择器，已有数据保留。\n",
    )?;
    policies(core, &plugin)?;
    edit(
        core,
        "src/plugins.rs",
        &[
            (
                "type Audit =",
                "type UserSaved = for<'a> fn(&'a mut laravel::db::Transaction<'_>, i64, &'a Value) -> Task<'a, ()>;\ntype Audit =",
                1,
            ),
            (
                "pub struct Hooks {",
                "pub struct Hooks {\n    pub user_routes: Option<fn(&mut Router)>,\n    pub user_saved: Option<UserSaved>,\n    pub admin_data: Option<&'static crate::seeders::pear::AdminData>,",
                1,
            ),
            (
                "pub const EMPTY: Self = Self {",
                "pub const EMPTY: Self = Self {\n        user_routes: None,\n        user_saved: None,\n        admin_data: None,",
                1,
            ),
        ],
    )?;
    edit(
        plugins,
        "helloworld/src/mod.rs",
        &[
            ("admin_dept", "admin_role", 2),
            ("department tree", "roles", 1),
            ("读取部门信息", "读取角色信息", 1),
        ],
    )?;
    account_tests::extract(core, &plugin)?;
    accounts::extract(core, &plugin)?;
    organization::extract(core, &plugin)
}

fn policies(core: &Path, plugin: &Path) -> Result<()> {
    let source = core.join("src/http/handlers/pear_policy.rs");
    let policies = fs::read_to_string(&source)?;
    let first = policies
        .find("    (\n        \"GET\",\n        \"/system/dept/\",")
        .context("找不到部门路由权限。")?;
    let (rows, rest) = policies[first..].split_once("];").context("部门权限模板不完整。")?;
    ensure!(rows.matches("Policy {").count() == 11 && rows.matches("\"/system/dept/").count() == 11);
    fs::create_dir(plugin.join("routes"))?;
    fs::write(
        plugin.join("routes/policy.rs"),
        format!(
            "use crate::http::handlers::pear::Policy;\nuse crate::plugins::Route;\n\npub const ROUTES: &[Route] = &[\n{rows}];\n"
        ),
    )?;
    fs::write(source, format!("{}];{rest}", &policies[..first]))?;
    Ok(())
}
