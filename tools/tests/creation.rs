//! Run the native CLI from a source checkout with no system interpreters on PATH.
#![cfg(pear_checkout)]

use anyhow::Result;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

// These tests exercise init's transaction, not Cargo's dependency resolution.
// Synchronize the competing processes inside the last external step before publish.
const CARGO: &str = r#"#!/bin/sh
set -eu
[ "$1" = update ] && [ "$2" = --workspace ] || exit 21
if [ -n "${RACER:-}" ]; then
    printf '%s' "$RACER" > created-by
    : > "$HOME/$RACER.ready"
    n=0
    until [ -f "$HOME/left.ready" ] && [ -f "$HOME/right.ready" ]; do
        [ "$n" -lt 100 ] || exit 22
        n=$((n+1))
        /bin/sleep 0.1
    done
fi
"#;

fn workspace() -> Result<TempDir> {
    let temp = tempfile::tempdir()?;
    let cargo = temp.path().join("cargo");
    fs::write(&cargo, CARGO)?;
    fs::set_permissions(cargo, fs::Permissions::from_mode(0o700))?;
    Ok(temp)
}

fn init(work: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"));
    cmd.current_dir(work)
        .env_clear()
        .env("PATH", work)
        .env("HOME", work)
        .env("TMPDIR", work)
        .env("CARGO_NET_OFFLINE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args(["init", "demo"]);
    cmd
}

fn no_staging_dirs(work: &Path) -> Result<()> {
    for entry in fs::read_dir(work)? {
        assert!(!entry?.file_name().to_string_lossy().starts_with(".pear-init-"));
    }
    Ok(())
}

fn password_is_private(output: &Output, secret: &str) {
    for channel in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(channel).contains(secret));
    }
}

fn unified_accounts(project: &Path) -> Result<()> {
    let seed: Value = serde_json::from_slice(&fs::read(project.join("resources/pear/seed.json"))?)?;
    let users = seed["users"].as_array().unwrap();
    assert_eq!(users.len(), 1);
    let owner = &users[0];
    assert_eq!(owner["initial_admin"], true);
    assert!(owner.get("password_hash").is_none() && owner.get("username").is_none());
    assert_eq!(owner["role_ids"], serde_json::json!([1]));
    let default_seeder = fs::read_to_string(project.join("database/seeders/mod.rs"))?;
    assert!(!default_seeder.contains("test@example.com"));
    let departments = project.join("plugins/dept/database/seed.json");
    if departments.exists() {
        let data: Value = serde_json::from_slice(&fs::read(departments)?)?;
        assert_eq!(data["assignments"], serde_json::json!({"1":1}));
    }
    for path in [
        "src/accounts.rs",
        "src/accounts/maintenance.rs",
        "src/accounts/security.rs",
        "src/http/handlers/account_access.rs",
        "resources/views/account/index.html",
        "resources/views/account/recovery.html",
        "resources/views/system/user/access.html",
        "public/static/system/admin/css/account.css",
        "public/static/system/admin/js/account-access.js",
        "public/static/system/admin/css/account-access.css",
        "tests/account_access.rs",
        "tests/account_security.rs",
    ] {
        assert!(project.join(path).is_file(), "{path}");
    }
    let migration = fs::read_to_string(project.join("database/migrations/2026_12_28_001001_unified_accounts.rs"))?;
    assert!(migration.contains(r#""UPDATE admin_user SET is_root=1 WHERE id=1""#));
    let auth = fs::read_to_string(project.join("src/http/handlers/pear_auth.rs"))?;
    assert!(!auth.contains("INITIAL_ADMIN_ID") && !auth.contains(r#"user["username"] == "admin""#));
    let command = fs::read_to_string(project.join("src/console/pear_admin.rs"))?;
    assert!(command.contains("accounts::restore(") && command.contains("accounts::stamp("));
    let users = fs::read_to_string(project.join("src/http/handlers/pear_access/users.rs"))?;
    assert_eq!(users.matches("save_extensions(&mut tx, id, &form)").count(), 3);
    assert_eq!(users.matches("p.hooks.user_saved").count(), 1);
    assert!(users.contains("accounts::provision(") && users.contains("accounts::editable("));
    assert!(!users.contains("UPDATE admin_user SET password_hash="));
    Ok(())
}

fn without_departments(project: &Path) -> Result<()> {
    for path in [
        "plugins/dept",
        "resources/views/system/dept",
        "src/http/handlers/pear_access/departments.rs",
    ] {
        assert!(!project.join(path).exists(), "{path}");
    }
    for folder in [
        "database",
        "src",
        "resources/pear",
        "resources/views/system/user",
        "tests",
        "plugins",
    ] {
        for file in walkdir::WalkDir::new(project.join(folder)) {
            let file = file?;
            if file.file_type().is_file() && !file.path().extension().is_some_and(|ext| ext == "png") {
                let body = fs::read_to_string(file.path())?;
                for token in [
                    "admin_dept",
                    "dept_id",
                    "deptId",
                    "dept_name",
                    "system:dept:",
                    "/system/dept/",
                    "部门管理",
                ] {
                    assert!(!body.contains(token), "{} contains {token}", file.path().display());
                }
            }
        }
    }
    Ok(())
}

#[test]
fn external_password_is_read_from_stdin_and_saved_privately() -> Result<()> {
    let work = workspace()?;
    let args = [
        "--minimal",
        "--db-mode",
        "external",
        "--db-host",
        "::1",
        "--db-password-stdin",
        "--admin-user",
        "运营@example.com",
        "--admin-password-stdin",
    ];
    let no_input = init(work.path()).args(args).output()?;
    assert!(!no_input.status.success());
    assert!(!work.path().join("demo").exists());
    let secret = "p@ss:字/+%";
    let admin_secret = "私有 with spaces  ";
    let mut incomplete = init(work.path()).args(args).stdin(Stdio::piped()).spawn()?;
    writeln!(incomplete.stdin.take().unwrap(), "{secret}")?;
    let missing = incomplete.wait_with_output()?;
    assert!(!missing.status.success());
    password_is_private(&missing, secret);
    assert!(!work.path().join("demo").exists());
    let mut child = init(work.path()).args(args).stdin(Stdio::piped()).spawn()?;
    writeln!(child.stdin.take().unwrap(), "{secret}\r\n{admin_secret}")?;
    let output = child.wait_with_output()?;
    password_is_private(&output, secret);
    password_is_private(&output, admin_secret);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let path = work.path().join("demo/storage/pear-local/settings.json");
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
    let settings: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert!(settings["password"] == secret);
    assert_eq!(settings["mode"], "external");
    assert_eq!(settings["host"], "::1");
    assert_eq!(settings["db_port"], 5432);
    let project = work.path().join("demo");
    let private = project.join("storage/pear-local");
    let admin_path = private.join("admin.json");
    assert_eq!(private.metadata()?.permissions().mode() & 0o777, 0o700);
    assert_eq!(admin_path.metadata()?.permissions().mode() & 0o777, 0o600);
    let admin: Value = serde_json::from_slice(&fs::read(admin_path)?)?;
    assert_eq!(admin["username"], "运营@example.com");
    assert_eq!(admin.as_object().unwrap().len(), 2);
    let hash = admin["password_hash"].as_str().unwrap();
    assert!(hash.starts_with("pbkdf2:sha256:600000$"));
    assert!(!admin.to_string().contains(admin_secret));
    for name in [
        "resources/pear/seed.json",
        "README.md",
        "pear-project.json",
        "storage/pear-local/settings.json",
        "src/testing.rs",
    ] {
        let text = fs::read_to_string(project.join(name))?;
        assert!(!text.contains(admin_secret) && !text.contains(hash) && !text.contains("运营@example.com"));
    }
    let seed: Value = serde_json::from_slice(&fs::read(project.join("resources/pear/seed.json"))?)?;
    assert!(seed.get("depts").is_none());
    unified_accounts(&project)?;
    without_departments(&project)?;
    no_staging_dirs(work.path())
}

#[test]
fn formerly_reserved_sample_names_can_be_configured_as_the_only_owner() -> Result<()> {
    for name in ["test", "wind"] {
        let work = workspace()?;
        let mut child = init(work.path())
            .args(["--minimal", "--admin-user", name, "--admin-password-stdin"])
            .stdin(Stdio::piped())
            .spawn()?;
        writeln!(child.stdin.take().unwrap(), "owner-test-secret")?;
        let output = child.wait_with_output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let project = work.path().join("demo");
        let admin: Value = serde_json::from_slice(&fs::read(project.join("storage/pear-local/admin.json"))?)?;
        assert_eq!(admin["username"], name);
        unified_accounts(&project)?;
    }
    Ok(())
}

#[test]
fn minimal_project_keeps_plugin_management_when_the_store_is_removed() -> Result<()> {
    let work = workspace()?;
    let result = init(work.path()).args(["--minimal", "--no-marketplace"]).output()?;
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let project = work.path().join("demo");
    let plugin = |args: &[&str]| -> Result<()> {
        let output = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"))
            .current_dir(&project)
            .env_clear()
            .env("PATH", work.path())
            .env("HOME", work.path())
            .arg("plugin")
            .args(args)
            .output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        Ok(())
    };
    let page = project.join("resources/views/system/plugins/main.html");
    let manager = fs::read(&page)?;
    let store = project.join("resources/views/plugins/appStore/index.html");
    assert!(project.join("src/http/handlers/plugin_console.rs").is_file());
    assert!(!project.join("plugins/appStore").exists() && !store.exists());
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/appStore");
    plugin(&["install", "appStore", "--path", source.to_str().unwrap(), "--enable"])?;
    assert!(store.is_file() && fs::read_to_string(project.join("plugins/enabled.json"))?.contains("appStore"));
    plugin(&["disable", "appStore"])?;
    plugin(&["uninstall", "appStore", "--backup-dir", "../backups"])?;
    assert!(!project.join("plugins/appStore").exists() && !store.exists());
    assert_eq!(fs::read(page)?, manager);
    Ok(())
}

#[test]
fn sqlite_creates_a_file_only_at_runtime_and_installs_portable_plugins() -> Result<()> {
    let work = workspace()?;
    let display_name = r#"运营 & "销售" {{ 123 }}"#;
    let output = init(work.path())
        .args(["--minimal", "--db-driver", "sqlite", "--db-name", "local.db"])
        .args(["--display-name", display_name])
        .output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let project = work.path().join("demo");
    assert!(!project.join("storage/pear-local/local.db").exists());
    unified_accounts(&project)?;
    without_departments(&project)?;
    assert!(!project.join("plugins/dict").exists());
    let settings: Value = serde_json::from_slice(&fs::read(project.join("storage/pear-local/settings.json"))?)?;
    assert_eq!(settings["driver"], "sqlite");
    assert!(settings.get("username").is_none() && settings.get("redis").is_none());
    let output = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"))
        .current_dir(&project)
        .env("PATH", work.path())
        .args(["plugin", "install", "dict", "--enable"])
        .output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let manifest = fs::read_to_string(project.join("Cargo.toml"))?;
    assert!(manifest.contains("database-sqlite") && !manifest.contains("database-postgres"));
    let marker: Value = serde_json::from_slice(&fs::read(project.join("pear-project.json"))?)?;
    assert_eq!(marker["driver"], "sqlite");
    assert_eq!(marker["display_name"], display_name);
    assert!(manifest.contains(r#"name = "demo""#));
    assert!(!manifest.contains("运营"));
    let plugin = fs::read_to_string(project.join("plugins/dict/src/mod.rs"))?;
    assert!(!plugin.contains("::text") && plugin.contains("crate::portable::row"));
    assert!(!project.join("plugins/mail").exists());
    let output = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"))
        .current_dir(&project)
        .env("PATH", work.path())
        .args(["plugin", "install", "dept", "--enable"])
        .output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(project.join("resources/views/system/dept/main.html").is_file());
    assert!(fs::read_to_string(project.join("plugins/dept/src/departments.rs"))?.contains("/system/dept/tree"));
    let dept = fs::read_to_string(project.join("plugins/dept/src/users.rs"))?;
    assert!(dept.contains("accounts::editor(id)") && !dept.contains("replace_roles"));
    unified_accounts(&project)?;
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(project.join("plugins/enabled.json"))?)?,
        serde_json::json!(["dept", "dict"])
    );
    Ok(())
}

#[test]
fn mysql_and_redis_use_independent_private_credentials() -> Result<()> {
    let work = workspace()?;
    let mut child = init(work.path())
        .args([
            "--all",
            "--db-driver",
            "mysql",
            "--db-password-stdin",
            "--redis",
            "--redis-host",
            "cache.example.test",
            "--redis-port",
            "6380",
            "--redis-user",
            "cache",
            "--redis-password-stdin",
            "--redis-db",
            "4",
            "--redis-cache-db",
            "5",
            "--admin-user",
            "operator",
            "--admin-password-stdin",
        ])
        .stdin(Stdio::piped())
        .spawn()?;
    let secrets = ["mysql-secret", "redis-secret", "admin-secret"];
    writeln!(child.stdin.take().unwrap(), "{}", secrets.join("\n"))?;
    let output = child.wait_with_output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let project = work.path().join("demo");
    unified_accounts(&project)?;
    let path = project.join("storage/pear-local/settings.json");
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
    let settings: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(settings["password"], secrets[0]);
    assert_eq!(settings["redis"]["password"], secrets[1]);
    assert_eq!(settings["redis"]["db"], 4);
    assert_eq!(settings["redis"]["cache_db"], 5);
    for secret in secrets {
        password_is_private(&output, secret);
        for file in [
            "Cargo.toml",
            "pear-project.json",
            "README.md",
            ".env.example",
            "src/config/database.rs",
        ] {
            assert!(!fs::read_to_string(project.join(file))?.contains(secret));
        }
    }
    let env = fs::read_to_string(project.join(".env.example"))?;
    assert!(
        env.contains("DB_CONNECTION=mysql")
            && env.contains("SESSION_DRIVER=redis")
            && env.contains("CACHE_STORE=redis")
    );
    assert!(fs::read_to_string(project.join("database/pear/schema.sql"))?.contains("AUTO_INCREMENT"));
    assert!(project.join("plugins/dept/src/mod.rs").is_file());
    assert!(project.join("resources/views/system/dept/main.html").is_file());
    assert!(fs::read_to_string(project.join("plugins/dept/routes/policy.rs"))?.contains("system:dept:main"));
    assert!(fs::read_to_string(project.join("plugins/enabled.json"))?.contains("\"dept\""));
    Ok(())
}

#[test]
fn rejected_dependencies_and_existing_destinations_do_not_modify_files() -> Result<()> {
    let work = workspace()?;
    let dest = work.path().join("demo");
    let invalid = init(work.path()).args(["--plugins", "realip"]).output()?;
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("log"));
    assert!(!dest.exists());
    fs::create_dir(&dest)?;
    fs::write(dest.join("sentinel"), "original")?;
    assert!(!init(work.path()).arg("--minimal").output()?.status.success());
    assert_eq!(fs::read_to_string(dest.join("sentinel"))?, "original");
    fs::rename(&dest, work.path().join("saved"))?;
    symlink("missing", &dest)?;
    assert!(!init(work.path()).arg("--minimal").output()?.status.success());
    assert!(dest.is_symlink());
    assert!(!work.path().join("missing").exists());
    no_staging_dirs(work.path())
}

#[test]
fn concurrent_initializers_cannot_replace_each_other() -> Result<()> {
    let work = workspace()?;
    let race = |name: &str| init(work.path()).arg("--minimal").env("RACER", name).spawn();
    let left = race("left")?;
    let right = race("right")?;
    let left = left.wait_with_output()?;
    let right = right.wait_with_output()?;
    assert!(work.path().join("left.ready").exists() && work.path().join("right.ready").exists());
    assert_ne!(left.status.success(), right.status.success());
    let winner = if left.status.success() { "left" } else { "right" };
    assert_eq!(fs::read_to_string(work.path().join("demo/created-by"))?, winner);
    assert!(work.path().join("demo/pear-project.json").is_file());
    no_staging_dirs(work.path())
}

#[test]
fn offline_theme_init_applies_whole_site_or_distinct_packages_without_partial_output() -> Result<()> {
    let temp = workspace()?;
    let root = temp.path();
    let cli = env!("CARGO_BIN_EXE_pear-admin-laravel");
    for (id, target) in [("sand", "admin"), ("sky", "frontend"), ("ocean", "both")] {
        let created = Command::new(cli)
            .current_dir(root)
            .args(["plugin", "init", id, "--kind", "theme", "--target", target])
            .output()?;
        assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
        let built = Command::new(cli)
            .current_dir(root.join(id))
            .args(["plugin", "build"])
            .output()?;
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    }
    let zip = |id: &str| format!("{id}/dist/{id}-0.1.0.zip");
    let destination = root.join("demo");
    for (theme, frontend, expected) in [
        ("sand", Some("sand"), None),
        ("sky", Some("ocean"), None),
        ("sand", Some("sky"), Some(("sand", "sky"))),
        ("sky", None, Some(("pear", "sky"))),
        ("ocean", Some("pear"), Some(("ocean", "pear"))),
        ("ocean", None, Some(("ocean", "ocean"))),
    ] {
        let mut cmd = init(root);
        cmd.args(["--minimal", "--no-marketplace", "--theme", &zip(theme)]);
        if let Some(id) = frontend {
            cmd.arg("--frontend-theme")
                .arg(if id == "pear" { "pear".to_owned() } else { zip(id) });
        }
        let output = cmd.output()?;
        no_staging_dirs(root)?;
        assert_eq!(
            output.status.success(),
            expected.is_some(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let Some((admin, frontend)) = expected else {
            assert!(!destination.exists());
            continue;
        };
        let list = Command::new(cli)
            .current_dir(&destination)
            .args(["theme", "list", "--json"])
            .output()?;
        assert!(list.status.success(), "{}", String::from_utf8_lossy(&list.stderr));
        let summary: Value = serde_json::from_slice(&list.stdout)?;
        assert_eq!(summary["active"]["id"], admin);
        assert_eq!(summary["frontend"]["active"]["id"], frontend);
        assert!(summary["fault"].is_null());
        assert!(summary["frontend"]["fault"].is_null());
        fs::remove_dir_all(&destination)?;
    }
    Ok(())
}
