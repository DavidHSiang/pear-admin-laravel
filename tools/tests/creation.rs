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
    ];
    let no_input = init(work.path()).args(args).output()?;
    assert!(!no_input.status.success());
    assert!(!work.path().join("demo").exists());
    let secret = "p@ss:字/+%";
    let mut child = init(work.path()).args(args).stdin(Stdio::piped()).spawn()?;
    writeln!(child.stdin.take().unwrap(), "{secret}")?;
    let output = child.wait_with_output()?;
    password_is_private(&output, secret);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let path = work.path().join("demo/storage/pear-local/settings.json");
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
    let settings: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert!(settings["password"] == secret);
    assert_eq!(settings["mode"], "external");
    assert_eq!(settings["host"], "::1");
    assert_eq!(settings["db_port"], 5432);
    no_staging_dirs(work.path())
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
