//! Split the snapshot's combined account and department tests along the plugin boundary.
use super::edit;
use anyhow::{Context, Result};
use std::{fs, path::Path};

pub(super) fn extract(core: &Path, plugin: &Path) -> Result<()> {
    let access = fs::read_to_string(core.join("tests/pear_access.rs"))?;
    let (accounts, _) = access
        .split_once("#[laravel::test]\nasync fn grants_reflect_current_relationships")
        .context("用户测试模板缺少角色授权测试。")?;
    let tests = plugin.join("tests");
    fs::create_dir_all(&tests)?;
    let mut department = accounts.replace("use laravel::testing::TestResponse;\n", "");
    department.push_str(include_str!("account_tests/department.rs"));
    fs::write(tests.join("accounts.rs"), department)?;

    // Keep the original user CRUD assertions, including duplicate checks and clearing roles.
    let block = |start: &str, end: &str| -> Result<&str> {
        let from = accounts.find(start).context("缺少部门操作测试。")?;
        let (section, _) = accounts[from..].split_once(end).context("缺少用户操作测试。")?;
        Ok(section)
    };
    let creation = block(r#"    app.post("/system/dept/save")"#, "    let account = ")?;
    let deletion = block(
        r#"    app.delete("/system/dept/batchRemove")"#,
        r#"    app.get("/system/user/data?"#,
    )?;
    edit(
        core,
        "tests/pear_access.rs",
        &[
            ("account_and_department_changes", "account_changes", 1),
            (creation, "", 1),
            (deletion, "", 1),
            (r#","deptId":dept_id"#, "", 2),
            (r#","dept_name":"验收部门""#, "", 1),
            (r#""dept_name":null,"#, "", 1),
            (r#","deptId":"1""#, "", 1),
        ],
    )?;
    edit(
        plugin.parent().context("缺少插件目录。")?,
        "log/tests/profile.rs",
        &[("/system/dept/", "/system/user/add", 2)],
    )
}

pub(super) fn core(root: &Path) -> Result<()> {
    edit(
        root,
        "tests/pear_cli.rs",
        &[
            ("部门0, 权限", "权限", 3),
            ("部门5, 权限", "权限", 3),
            ("INSERT INTO admin_dept (dept_name)", "INSERT INTO admin_role (name)", 1),
            ("SELECT dept_name FROM admin_dept", "SELECT name FROM admin_role", 2),
            (r#","deptId":"1""#, "", 2),
        ],
    )
}
