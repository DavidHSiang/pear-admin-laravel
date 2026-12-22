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
    let owner = &seed["users"][0];
    assert!(seed.get("depts").is_none());
    without_departments(&project)?;
    assert_eq!(owner["initial_admin"], true);
    assert!(owner.get("password_hash").is_none() && owner.get("username").is_none());
    no_staging_dirs(work.path())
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
