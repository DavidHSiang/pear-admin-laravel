use app::{theme_package, theme_store::Store};
use laravel::{http::client::Attachment, testing::prelude::*};
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use std::sync::OnceLock;
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(version: &str, theme: &Value, extra: Option<&str>) -> Vec<u8> {
    let manifest = format!(
        r#"
[plugin]
id = "sea"
kind = "theme"
name = "海盐蓝"
author = "Pear"
version = "{version}"
[theme]
api = 1
entry = "theme.json"
target = "admin"
preview = "preview.png"
"#
    );
    let mut bytes = Cursor::new(Vec::new());
    image::RgbImage::new(10, 10)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, body: &[u8]| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body).unwrap();
    };
    add("plugin.toml", manifest.as_bytes());
    add("theme.json", theme.to_string().as_bytes());
    add("preview.png", bytes.get_ref());
    if theme["login"]["image"].is_string() {
        add("assets/login.png", bytes.get_ref());
    }
    if let Some(file) = extra {
        add(file, b"unknown");
    }
    zip.finish().unwrap().into_inner()
}

fn sample(version: &str) -> Vec<u8> {
    archive(
        version,
        &json!({"layout":{"navigation":"side-light"},"login":{"layout":"split","image":"assets/login.png"}}),
        None,
    )
}

#[test]
fn accepts_only_declarative_themes_and_constrained_assets() {
    let original = sample("1.0.0");
    let parsed = theme_package::parse(&original).unwrap();
    assert_eq!(parsed.id, "sea");
    assert!(parsed.login.is_some());
    for invalid in [
        json!({"light":{"primary":"#ffffff"}}),
        json!({"layout":{"radius":17}}),
        json!({"login":{"image":"https://example.org/login.png"}}),
        json!({"js":"alert(1)"}),
        json!({"layout":{"navigation":"<html>"}}),
        json!({"dark":{"text":"#101010","surface":"#101010"}}),
        json!({"light":{"surface":"url(https://example.org)"}}),
    ] {
        assert!(theme_package::parse(&archive("1.0.0", &invalid, None)).is_err());
    }
    for file in [
        "../payload",
        "assets/../unsafe",
        "source.rs",
        "run.js",
        "style.css",
        "install.sql",
    ] {
        let bytes = archive("1.0.0", &json!({"layout":{"radius":1}}), Some(file));
        assert!(theme_package::parse(&bytes).is_err());
    }
    assert!(theme_package::parse(&original[..original.len() - 1]).is_err());
    assert!(theme_package::parse(&sample("not-a-version")).is_err());
}

#[test]
fn version_activation_is_atomic_auditable_and_reversible() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::new(dir.path());
    let first = sample("1.0.0");
    let second = sample("2.0.0");
    let saved = json!({"mode":"dark","allowPersonal":false,"radius":6});
    let installed = store.install(&first, "upload", "A")?;
    let hash = installed["items"][1]["digest"].as_str().unwrap();
    assert!(store.image(hash, true, true).is_err());
    let active = store.apply("sea", None, Some(saved.clone()), Some(1), "A")?;
    assert!(store.image(hash, true, true).is_ok());
    assert!(store.install(b"invalid", "upload", "B").is_err());
    let conflict = archive("1.0.0", &json!({"layout":{"radius":0}}), None);
    assert!(store.install(&conflict, "upload", "B").is_err());
    assert_eq!(store.list()?, active);
    store.install(&second, "upload", "A")?;
    assert_eq!(store.snapshot()?["version"], "1.0.0");
    let attempts = std::thread::scope(|scope| {
        let task = |n| store.apply("sea", Some("2.0.0"), Some(json!({"radius":n})), Some(3), "B");
        let left = scope.spawn(move || task(12));
        let right = scope.spawn(move || task(10));
        [left.join().unwrap(), right.join().unwrap()]
    });
    assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
    for version in ["1.0.0", "2.0.0"] {
        assert!(store.remove("sea", version, false, None, "B").is_err());
    }
    store.rollback(Some(4), "A")?;
    assert_eq!(store.snapshot()?["settings"], saved);
    let preview = dir
        .path()
        .join("storage/themes/sea/1.0.0")
        .join(hash)
        .join("preview.png");
    std::fs::write(preview, b"damaged")?;
    assert!(store.snapshot().is_err());
    assert!(store.list()?["fault"].is_string());
    store.install(&first, "upload", "A")?;
    assert_eq!(store.snapshot()?["version"], "1.0.0");
    store.apply("pear", None, None, None, "A")?;
    assert!(store.remove("sea", "1.0.0", false, None, "A").is_err());
    store.forget_rollback(None, "A")?;
    assert!(store.rollback(None, "A").is_err());
    store.remove("sea", "2.0.0", false, None, "A")?;
    store.remove("sea", "1.0.0", false, None, "A")?;
    assert_eq!(store.install(&first, "upload", "A")?["items"][1]["settings"], saved);
    store.remove("sea", "1.0.0", true, None, "A")?;
    assert_eq!(store.install(&first, "upload", "A")?["items"][1]["settings"], json!({}));
    let errors = std::fs::read_to_string(dir.path().join("storage/themes/failures.jsonl"))?;
    assert!(errors.contains("install rejected") && errors.contains("主题状态已变更"));
    Ok(())
}

static PROJECT: OnceLock<TempDir> = OnceLock::new();

fn isolated_app() -> Application {
    let root = PROJECT.get_or_init(|| tempfile::tempdir().unwrap());
    app::testing::configure()
        .with_env("PEAR_TEST_THEME_PROJECT", root.path().to_str().unwrap())
        .create()
}

#[laravel::test(app = isolated_app)]
async fn host_isolates_drafts_restricts_writes_and_falls_back_on_damage(app: Application) {
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    let viewer = json!({"pear":{"user_id":2,"permissions":["system:theme:main"]}});
    let current = "/system/theme/current.json";
    app.get(current)
        .await
        .assert_ok()
        .assert_json_path("scope", "anonymous")
        .assert_json_path("id", "pear");
    app.get("/system/theme/list").await.assert_redirect();
    app.get("/system/theme/")
        .with_session(admin.clone())
        .await
        .assert_ok()
        .assert_see("主题");
    app.get("/system/rights/menu")
        .with_session(admin.clone())
        .await
        .assert_see("主题管理");
    app.get("/system/theme/preview.js")
        .with_session(viewer.clone())
        .await
        .assert_status(403);
    for name in ["install", "apply", "rollback", "forget-rollback", "remove"] {
        app.post(format!("/system/theme/{name}"))
            .with_session(viewer.clone())
            .json(json!({}))
            .await
            .assert_status(403);
    }
    let stale = json!({"pear":{"user_id":2,"permissions":["system:theme:apply"]}});
    app.post("/system/theme/apply")
        .with_session(stale)
        .json(json!({"id":"pear","version":"1.0.0","revision":0}))
        .await
        .assert_status(403);
    let response = app
        .post("/system/theme/install")
        .with_session(admin.clone())
        .attach("file", Attachment::from_data(sample("1.0.0"), "sea.zip"))
        .await;
    response.assert_ok().assert_json_path("revision", 1);
    let item = &response.json()["items"][1];
    let hash = item["digest"].as_str().unwrap();
    let asset = format!("/system/theme/image/{hash}");
    app.get(&asset).await.assert_status(404);
    app.get(item["preview"].as_str().unwrap())
        .with_session(viewer.clone())
        .await
        .assert_ok();
    app.get(item["loginImage"].as_str().unwrap())
        .with_session(viewer.clone())
        .await
        .assert_status(403);
    app.get("/system/theme/list")
        .with_session(viewer)
        .await
        .assert_json_path("permissions", json!([]))
        .assert_json_path("items.1.theme", Value::Null);
    let apply = json!({"id":"sea","version":"1.0.0","revision":1,"settings":{"mode":"dark"}});
    app.post("/system/theme/apply")
        .with_session(admin.clone())
        .json(apply.clone())
        .await
        .assert_ok()
        .assert_json_path("active.id", "sea");
    app.post("/system/theme/apply")
        .with_session(admin.clone())
        .json(apply)
        .await
        .assert_status(409);
    app.post("/system/theme/rollback")
        .with_session(admin.clone())
        .json(json!({}))
        .await
        .assert_status(422);
    let snapshot = app.get(current).await.json();
    assert_eq!(snapshot["loginImage"], asset);
    assert!(snapshot.get("author").is_none() && snapshot.get("items").is_none());
    app.get(&asset)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    app.get("/system/theme/current.js")
        .await
        .assert_header("cache-control", "private, no-store")
        .assert_see_html("window.PearThemeSnapshot=");
    let root = PROJECT.get().unwrap().path();
    std::fs::remove_file(root.join("storage/themes/sea/1.0.0").join(hash).join("login.png")).unwrap();
    app.get(current).await.assert_json_path("id", "pear");
    app.post("/system/theme/rollback")
        .with_session(admin.clone())
        .json(json!({"revision":2}))
        .await
        .assert_ok()
        .assert_json_path("active.id", "pear");
    app.post("/system/theme/remove")
        .with_session(admin)
        .json(json!({"id":"sea","version":"1.0.0","revision":3}))
        .await
        .assert_ok()
        .assert_json_path("revision", 4);
    let session = json!({"pear":{"user_id":1,"permissions":[]}});
    app.post("/system/theme/apply")
        .with_session(session.clone())
        .json(json!({
            "id":"pear","version":"1.0.0","settings":{"mode":"dark"},"revision":4
        }))
        .await
        .assert_ok();
    app.post("/system/theme/forget-rollback")
        .with_session(session)
        .json(json!({"revision":5}))
        .await
        .assert_ok()
        .assert_json_path("previous", Value::Null)
        .assert_json_path("active.settings.mode", "dark");
    std::fs::remove_dir_all(root.join("storage/themes")).unwrap();
}

#[laravel::test]
async fn legacy_backups_restore_permissions_without_overwriting_existing_menu_ids(
    app: Application,
) -> laravel::Result<()> {
    let name = format!("theme-legacy-{}", std::process::id());
    let file = format!("{name}.json");
    let path = laravel::config().app.storage_path("app/pear-data").join(&file);
    assert!(!path.exists());
    app.command_args(["admin", "export", "--name", &name])
        .await
        .assert_successful();
    let mut backup: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let rows = backup["powers"].as_array_mut().unwrap();
    rows.retain(|p| !p["code"].as_str().unwrap_or("").starts_with("system:theme:"));
    rows.push(json!({"id":160,"type":"1","name":"Custom","code":"example:custom:main","url":"/custom","parent_id":1,"enable":1}));
    std::fs::write(&path, backup.to_string())?;
    let command = ["admin", "import", "--file", &file, "--force"];
    app.command_args(command).await.assert_successful();
    app.command("admin init").await.assert_successful();
    let powers = laravel::db::query!("SELECT id FROM admin_power WHERE code LIKE 'system:theme:%'")
        .select()
        .await?;
    assert_eq!(powers.len(), 5);
    assert!(powers.iter().all(|p| p.try_get::<i64>("id").unwrap() != 160));
    backup["powers"].as_array_mut().unwrap().last_mut().unwrap()["code"] = json!("system:theme:apply");
    std::fs::write(&path, backup.to_string())?;
    app.command_args(command).await.assert_failed();
    std::fs::remove_file(path)?;
    assert_eq!(
        laravel::db::query!("SELECT code FROM admin_power WHERE id=160")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("example:custom:main")
    );
    Ok(())
}
