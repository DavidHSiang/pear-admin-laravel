//! Adapt the pinned v2.0.4 snapshot after verification, for both embedded and downloaded templates.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn edit(core: &Path, name: &str, changes: &[(&str, &str, usize)]) -> Result<()> {
    let file = core.join(name);
    let mut text = fs::read_to_string(&file)?;
    for &(before, after, count) in changes {
        ensure!(
            text.matches(before).count() == count,
            "管理员模板与 {name} 不匹配，请检查模板版本。"
        );
        text = text.replace(before, after);
    }
    fs::write(file, text)?;
    Ok(())
}

pub(super) fn configure(core: &Path) -> Result<()> {
    let path = core.join("resources/pear/seed.json");
    let mut seed: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let admin = seed["users"]
        .as_array_mut()
        .and_then(|users| {
            users
                .iter_mut()
                .find(|user| user["id"] == 1 && user["username"] == "admin")
        })
        .and_then(Value::as_object_mut)
        .context("模板缺少初始管理员。")?;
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
    edit(
        core,
        "src/http/handlers/pear_auth.rs",
        &[
            (
                "const LOGIN: &str",
                "const INITIAL_ADMIN_ID: i64 = 1;\nconst LOGIN: &str",
                1,
            ),
            (r#"user["username"] == "admin""#, r#"user["id"] == INITIAL_ADMIN_ID"#, 3),
        ],
    )?;
    edit(
        core,
        "resources/views/system/login.html",
        &[(r#" value="admin""#, "", 1), (r#" value="123456""#, "", 1)],
    )?;
    edit(
        core,
        "resources/js/pages/PearLogin.tsx",
        &[
            (r#"defaultValue="admin""#, r#"defaultValue="""#, 1),
            (r#"defaultValue="123456""#, r#"defaultValue="""#, 1),
        ],
    )
}
