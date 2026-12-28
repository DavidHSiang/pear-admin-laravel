//! Split the snapshot's combined account and department tests along the plugin boundary.
use super::edit;
use anyhow::{Context, Result};
use std::{fs, path::Path};

pub(super) fn extract(core: &Path, plugin: &Path) -> Result<()> {
    let access = fs::read_to_string(core.join("tests/pear_access.rs"))?;
    let (accounts, _) = access
        .split_once("#[laravel::test]\nasync fn legacy_crud_still_manages_unclaimed_profiles")
        .context("用户测试模板缺少历史用户测试。")?;
    let tests = plugin.join("tests");
    fs::create_dir_all(&tests)?;
    let mut department = accounts.replace("use laravel::testing::TestResponse;\n", "");
    department.push_str(include_str!("account_tests/department.rs"));
    fs::write(tests.join("accounts.rs"), department)?;

    // Keep the account and role checks in both the core and department suites.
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

pub(super) fn portable(root: &Path) -> Result<()> {
    edit(
        root,
        "tests/pear_plugin_data.rs",
        &[(
            r#"VALUES ('Legacy title','example:inventory:read',1,'1',0) RETURNING id"
    )
    .scalar::<i64>()
    .await?"#,
            r#"VALUES ('Legacy title','example:inventory:read',1,'1',0)"
    )
    .insert()
    .await?
    .last_insert_id()?"#,
            1,
        )],
    )?;
    edit(
        root,
        "tests/pear_cli.rs",
        &[
            (
                r#"    let PrivateExport { file, path } = &export(&app, "cli-test").await?;"#,
                r#"    let account = "O'Reilly";
    db::query!("UPDATE admin_user SET username={account} WHERE id=1")
        .update()
        .await?;
    let PrivateExport { file, path } = &export(&app, "cli-test").await?;"#,
                1,
            ),
            (
                r#"    assert_eq!(data["users"].as_array().unwrap().len(), 1);"#,
                r#"    assert_eq!(data["users"].as_array().unwrap().len(), 1);
    assert_eq!(data["users"][0]["username"], account);
    assert!(data["users"][0].get("initial_admin").is_none());"#,
                1,
            ),
            (
                r#"VALUES ('恢复事务校验') RETURNING id")
        .scalar::<i64>()
        .await?"#,
                r#"VALUES ('恢复事务校验')")
        .insert()
        .await?
        .last_insert_id()?"#,
                1,
            ),
            (
                r#"    assert_eq!(
        db::query!("SELECT count(*) FROM admin_user_role")"#,
                r#"    app.assert_database_has(
        "admin_user",
        json!({"id":1,"username":account,"password_hash":data["users"][0]["password_hash"]}),
    )
    .await;
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_user_role")"#,
                1,
            ),
            (
                r#"    let roles = db::query!(
        "SELECT to_jsonb(ARRAY(SELECT role_id FROM admin_user_role WHERE user_id=u.id ORDER BY role_id))
                           FROM admin_user u WHERE username={MEMBER} AND id={id}"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    let powers = db::query!(
        "SELECT to_jsonb(ARRAY(SELECT power_id FROM admin_role_power WHERE role_id={role} ORDER BY power_id))"
    )
    .scalar::<Value>()
    .await?
    .unwrap();"#,
                r#"    let roles = db::query!(
        "SELECT r.role_id FROM admin_user_role r JOIN admin_user u ON r.user_id=u.id
         WHERE u.username={MEMBER} AND u.id={id} ORDER BY r.role_id"
    )
    .select_as::<i64>()
    .await?;
    let powers = db::query!("SELECT power_id FROM admin_role_power WHERE role_id={role} ORDER BY power_id")
        .select_as::<i64>()
        .await?;
    let (roles, powers) = (json!(roles), json!(powers));"#,
                1,
            ),
        ],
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
