//! Adapt the pinned v2.0.4 snapshot after verification, for both embedded and downloaded templates.
use super::edit;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

pub(super) fn configure(core: &Path) -> Result<()> {
    let path = core.join("resources/pear/seed.json");
    let mut seed: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let users = seed["users"].as_array_mut().context("模板缺少用户列表。")?;
    ensure!(
        users.len() == 1 && users[0]["id"] == 1 && users[0]["username"] == "admin",
        "新项目模板只能包含一个初始管理员。"
    );
    let admin = users[0].as_object_mut().context("初始管理员格式无效。")?;
    admin.remove("username");
    let fixture = admin.remove("password_hash").context("模板缺少管理员测试凭据。")?;
    admin.insert("initial_admin".into(), json!(true));
    fs::write(path, format!("{}\n", serde_json::to_string_pretty(&seed)?))?;

    fs::write(
        core.join("database/seeders/initial_admin.rs"),
        include_str!("initial_admin.rs"),
    )?;
    edit(
        core,
        "database/seeders/mod.rs",
        &[("pub mod pear;", "pub(crate) mod initial_admin;\npub mod pear;", 1)],
    )?;
    edit(
        core,
        "database/seeders/pear.rs",
        &[(
            r#"if name == "users" {"#,
            r#"if name == "users" {
                if fields.remove("initial_admin") == Some(json!(true)) {
                    super::initial_admin::fill(fields)?;
                }"#,
            1,
        )],
    )?;
    let testing = format!(
        r#".with_config(|config, _| {{
            config.set(crate::seeders::initial_admin::Admin {{
                username: "admin".into(),
                password_hash:
                    {fixture}
                        .into(),
            }});
        }})
        .refresh_database()"#
    );
    edit(core, "src/testing.rs", &[(".refresh_database()", &testing, 1)])?;
    // The scaffold provisions the owner at id 1 with a site-specific login.
    edit(
        core,
        "src/accounts/maintenance.rs",
        &[(
            r#"tx.query("UPDATE admin_user SET is_root=1 WHERE id=1 AND username='admin' AND account_id IS NULL AND password_hash IS NOT NULL").statement().await?;"#,
            "crate::seeders::initial_admin::restore_owner(tx).await?;",
            1,
        )],
    )?;
    edit(
        core,
        "database/migrations/2026_12_28_001001_unified_accounts.rs",
        &[(
            r#""UPDATE admin_user SET is_root=1 WHERE id=1 AND username='admin'""#,
            r#""UPDATE admin_user SET is_root=1 WHERE id=1""#,
            1,
        )],
    )
}
