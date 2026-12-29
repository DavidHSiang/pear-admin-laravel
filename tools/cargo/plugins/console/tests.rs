use super::*;
use zip::{write::SimpleFileOptions, ZipWriter};

fn fixture(root: &Path) -> Result<Panel<'_>> {
    fs::write(root.join("pear-project.json"), r#"{"format":2}"#)?;
    fs::create_dir(root.join("plugins"))?;
    Panel::new(root)
}

fn package(root: &Path, id: &str, version: &str, options: &str) -> Result<Update> {
    let mut writer = ZipWriter::new(io::Cursor::new(Vec::new()));
    writer.start_file(format!("{id}/plugin.toml"), SimpleFileOptions::default())?;
    writeln!(
        writer,
        "[plugin]\nid='{id}'\nname='{id}'\nversion='{version}'\n{options}"
    )?;
    writer.start_file(format!("{id}/src/mod.rs"), SimpleFileOptions::default())?;
    writer.write_all(b"// Example")?;
    let bytes = writer.finish()?.into_inner();
    let file = root.join(format!("{id}-{version}.zip"));
    fs::write(&file, &bytes)?;
    Ok(Update {
        id: id.into(),
        version: version.into(),
        sha256: sha(&bytes),
        file,
        expected: None,
    })
}

#[test]
fn upload_is_bound_to_the_actor_session_revision_and_exact_bytes() -> Result<()> {
    let tmp = TempDir::new()?;
    let root = tmp.path();
    let panel = fixture(root)?;
    let demo = package(root, "demo", "1.0.0", "")?;
    let scope = token();
    let preview = panel.process(Request {
        op: "preview".into(),
        actor: 7,
        scope: scope.clone(),
        file: demo.file.clone(),
        ..Request::default()
    })?;
    assert_eq!(preview["sha256"], demo.sha256);
    assert_eq!(preview["item"]["id"], "demo");
    let installed = Installed::load(&root.join("plugins"))?;
    let stage = TempDir::new()?;
    let mut r = Request {
        op: "change".into(),
        action: "install".into(),
        plugin: demo.id,
        actor: 8,
        scope: scope.clone(),
        upload: Some(preview["upload"].as_str().unwrap().into()),
        revision: preview["revision"].as_str().unwrap().into(),
        ..Request::default()
    };
    assert!(panel.prepare(&r, &installed, stage.path()).is_err());
    r.actor = 7;
    r.scope = token();
    assert!(panel.prepare(&r, &installed, stage.path()).is_err());
    r.scope = scope;
    let path = panel.pending(&r, r.upload.as_ref().unwrap())?;
    fs::write(&path, "changed")?;
    assert!(panel.prepare(&r, &installed, stage.path()).is_err());
    fs::copy(&demo.file, &path)?;
    panel.prepare(&r, &installed, stage.path())?;
    assert!(stage.path().join("demo/src/mod.rs").is_file());
    assert!(!path.exists());
    assert!(panel.prepare(&r, &installed, stage.path()).is_err());
    assert!(!root.join("plugins/demo").exists());
    Ok(())
}

#[test]
fn market_preview_checks_manifest_digest_and_discard() -> Result<()> {
    let tmp = TempDir::new()?;
    let root = tmp.path();
    let panel = fixture(root)?;
    let demo = package(root, "demo", "1.0.0", "")?;
    let mut r = Request {
        op: "preview".into(),
        actor: 7,
        scope: token(),
        file: demo.file,
        expected: Some(
            json!({"id":"demo","version":"1.0.0","name":"other", "sha256":demo.sha256,
                           "required":[], "optional":[], "default_enabled":false}),
        ),
        ..Request::default()
    };
    let installed = Installed::load(&root.join("plugins"))?;
    assert!(panel.preview(&r, &installed).is_err());
    r.expected.as_mut().unwrap()["name"] = json!("demo");
    let result = panel.preview(&r, &installed)?;
    assert_eq!(result["item"]["source"], "market");
    let ticket = result["upload"].as_str().unwrap();
    let pending = panel.pending(&r, ticket)?;
    assert!(pending.exists());
    r.op = "discard".into();
    r.upload = Some(ticket.into());
    panel.process(r)?;
    assert!(!pending.exists());
    Ok(())
}

#[test]
fn batch_requires_new_authenticated_versions_and_valid_active_dependencies() -> Result<()> {
    let tmp = TempDir::new()?;
    let root = tmp.path();
    let _panel = fixture(root)?;
    let folder = root.join("plugins");
    for id in ["base", "demo"] {
        let old = package(root, id, "1.1.0", "")?;
        unpack(&archive_bytes(&old.file)?, &folder, root)?;
    }
    save(&folder, &BTreeSet::from(["demo".to_owned()]))?;
    let before = Installed::load(&folder)?;
    let mut r = Request::default();
    let stage = |r: &Request| updates(r, root, &before, TempDir::new()?.path());
    for bad in ["1.0.0", "1.1.0+rebuild", "1.2.0-rc.1"] {
        r.plugins = vec![package(root, "demo", bad, "")?];
        assert!(stage(&r).is_err());
    }
    r.plugins = vec![package(root, "demo", "1.2.0", "[dependencies]\nrequired=['base']")?];
    assert!(stage(&r).is_err());
    r.plugins = vec![package(root, "demo", "1.2.0", "")?, package(root, "base", "2.0.0", "")?];
    let versions = stage(&r)?;
    assert_eq!(versions.len(), 2);
    r.plugins[1].sha256 = token();
    assert!(stage(&r).is_err());
    assert_eq!(key(&before)?, key(&Installed::load(&folder)?)?);
    Ok(())
}

#[test]
fn status_recovers_after_worker_exit_and_changes_require_a_managed_host() -> Result<()> {
    let tmp = TempDir::new()?;
    let panel = fixture(tmp.path())?;
    let lock = panel.lock()?;
    assert!(panel.lock().is_err());
    fs::write(panel.state.join("job.json"), r#"{"status":"running"}"#)?;
    assert_eq!(panel.current()?["status"], "running");
    drop(lock);
    assert_eq!(panel.current()?["status"], "failed");
    assert!(panel
        .process(Request {
            op: "change".into(),
            actor: 1,
            ..Request::default()
        })
        .is_err());
    Ok(())
}

#[test]
fn failed_reload_restores_enabled_set_and_checks_fresh_boot_confirmation() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new()?;
    let root = tmp.path();
    let panel = fixture(root)?;
    let folder = root.join("plugins");
    let demo = package(root, "demo", "1.0.0", "default_enabled=true")?;
    unpack(&archive_bytes(&demo.file)?, &folder, root)?;
    let installed = Installed::load(&folder)?;
    let task = Task {
        id: token(),
        actor: 7,
        action: "disable".into(),
        plugin: "demo".into(),
        versions: BTreeMap::new(),
        custom_restart: true,
        before: key(&installed)?,
        pid: 42,
    };
    let script = root.join("preview.sh");
    fs::write(
        &script,
        r#"#!/bin/sh
set -eu
test "$1" = plugins
test "${PATH%%:*}" = "${PEAR_ADMIN_CLI%/*}"
echo "$PEAR_PANEL_VERIFY" >> attempts
test ! -f plugins/enabled.json
printf '{"challenge":"%s","pid":43,"installed":["demo"],"active":["demo"]}' "$PEAR_PANEL_VERIFY" > storage/pear-local/plugin-manager/started.json
printf '{"pid":43}' > storage/pear-local/application.json
"#,
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
    let error = panel.apply(&task, &installed, root, File::open(root)?).unwrap_err();
    assert!(error.to_string().contains("已恢复"));
    assert!(!folder.join("enabled.json").exists());
    assert_eq!(key(&installed)?, key(&Installed::load(&folder)?)?);
    let challenges = fs::read_to_string(root.join("attempts"))?;
    assert_eq!(challenges.lines().collect::<BTreeSet<_>>().len(), 2);
    Ok(())
}
