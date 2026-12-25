//! Exercise standalone plugin projects through the same binary as host-side plugin management.
#![cfg(pear_checkout)]

use anyhow::Result;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output};

const VIEW: &str = "resources/views/plugins/article/index.html";

fn cli(work: &Path, cwd: &str, args: &[&str], success: bool) -> Result<Output> {
    let output = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"))
        .current_dir(work.join(cwd))
        .env_clear()
        .env("HOME", work)
        .env("TMPDIR", work)
        .env("PATH", work)
        .env("CARGO_NET_OFFLINE", "true")
        .args(args)
        .output()?;
    assert_eq!(
        output.status.success(),
        success,
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output)
}

#[test]
fn init_creates_an_independent_plugin_and_preserves_existing_work() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let work = temp.path();
    for invalid in ["9invalid", "user", "target", "node_modules"] {
        cli(work, ".", &["plugin", "init", invalid], false)?;
    }
    assert!(fs::read_dir(work)?.next().is_none());
    cli(work, ".", &["plugin", "init", "article"], true)?;
    let plugin = work.join("article");
    let manifest: toml::Table = toml::from_str(&fs::read_to_string(plugin.join("plugin.toml"))?)?;
    assert_eq!(manifest["plugin"]["id"].as_str(), Some("article"));
    assert_eq!(manifest["plugin"]["standalone"].as_bool(), Some(true));
    assert!(!plugin.join("pear-project.json").exists());
    cli(work, "article", &["plugin", "dev", "--watch", "--stop"], false)?;
    let missing = cli(work, "article", &["plugin", "dev", "--no-open"], false)?;
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--watch"));
    cli(
        work,
        "article",
        &["plugin", "dev", "--watch", "--no-open", "--help"],
        true,
    )?;
    cli(work, "article", &["plugin", "dev"], false)?;
    assert!(!plugin.join(".pear-dev").exists());
    let menu: Value = serde_json::from_slice(&fs::read(plugin.join("permissions/menu.json"))?)?;
    assert_eq!(menu["powers"][0]["url"], "/system/article/");
    assert_eq!(menu["powers"][0]["code"], "system:article:main");
    assert!(fs::read_to_string(plugin.join("src/mod.rs"))?.contains("system:article:main"));
    assert!(plugin.join(VIEW).is_file());
    fs::write(plugin.join(VIEW), "edited")?;
    cli(work, ".", &["plugin", "init", "article"], false)?;
    assert_eq!(fs::read_to_string(plugin.join(VIEW))?, "edited");
    Ok(())
}

#[test]
fn archive_and_local_sources_share_the_existing_install_and_rollback_rules() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let work = temp.path();
    cli(work, ".", &["plugin", "init", "article"], true)?;
    let plugin = work.join("article");
    fs::create_dir(plugin.join(".pear-dev"))?;
    symlink("missing", plugin.join(".pear-dev/ignored"))?;
    fs::write(plugin.join(".env"), "private")?;
    fs::write(plugin.join(VIEW), "packaged")?;
    cli(work, "article", &["plugin", "build"], true)?;
    let archive = plugin.join("dist/article-0.1.0.zip");
    let zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let packaged_view = format!("article/{VIEW}");
    assert!(zip.file_names().any(|name| name == packaged_view));
    assert!(!zip
        .file_names()
        .any(|name| name.contains(".pear-dev") || name.ends_with("/.env")));
    fs::write(plugin.join(VIEW), "local")?;

    // The host synchronizer only needs Cargo's workspace lockfile update.
    let cargo = work.join("cargo");
    fs::write(&cargo, "#!/bin/sh\n[ \"$1\" = update ] && [ \"$2\" = --workspace ]\n")?;
    fs::set_permissions(cargo, fs::Permissions::from_mode(0o700))?;
    cli(work, ".", &["init", "site", "--minimal", "--db-driver", "sqlite"], true)?;
    let site = work.join("site");
    let installed = site.join("plugins/article");
    let local = ["plugin", "install", "--path", "../article", "--enable"];
    let packaged = [
        "plugin",
        "install",
        "--path",
        "../article/dist/article-0.1.0.zip",
        "--enable",
    ];
    cli(work, "site", &["plugin", "install", "--git", "file:///invalid"], false)?;
    let conflict = cli(
        work,
        "site",
        &[
            "plugin",
            "install",
            "--git",
            "https://example.invalid/a/b",
            "--path",
            "../article",
        ],
        false,
    )?;
    let error = String::from_utf8_lossy(&conflict.stderr);
    assert!(error.contains("--git") && error.contains("--path"), "{error}");
    assert!(!installed.exists());

    fs::create_dir_all(site.join(VIEW).parent().unwrap())?;
    fs::write(site.join(VIEW), "host")?;
    let marker = fs::read(site.join("pear-project.json"))?;
    let enabled = fs::read(site.join("plugins/enabled.json"))?;
    cli(work, "site", &packaged, false)?;
    assert_eq!(fs::read_to_string(site.join(VIEW))?, "host");
    assert_eq!(fs::read(site.join("pear-project.json"))?, marker);
    assert_eq!(fs::read(site.join("plugins/enabled.json"))?, enabled);
    assert!(!installed.exists());
    fs::remove_file(site.join(VIEW))?;

    cli(work, "site", &packaged, true)?;
    assert_eq!(fs::read_to_string(site.join(VIEW))?, "packaged");
    let enabled: Value = serde_json::from_slice(&fs::read(site.join("plugins/enabled.json"))?)?;
    assert_eq!(enabled, json!(["article"]));
    cli(work, "site", &local, false)?;
    assert_eq!(fs::read_to_string(installed.join(VIEW))?, "packaged");
    cli(work, "site", &["plugin", "uninstall", "article"], true)?;
    assert!(!site.join(VIEW).exists());
    fs::rename(plugin.join(".pear-dev"), work.join("saved-dev"))?;
    fs::write(plugin.join("credentials.json"), "local only")?;
    cli(work, "site", &local, true)?;
    assert_eq!(fs::read_to_string(site.join(VIEW))?, "local");
    for excluded in [".env", ".pear-dev", "dist", "credentials.json"] {
        assert!(!installed.join(excluded).exists(), "{excluded}");
    }
    cli(work, "site/plugins/article", &["plugin", "dev"], false)?;
    cli(work, "site/plugins", &["plugin", "init", "another"], false)?;
    Ok(())
}
