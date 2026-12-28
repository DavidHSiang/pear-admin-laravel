use app::{theme_package, theme_store::Store};
use laravel::{db, http::client::Attachment, testing::prelude::*};
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use std::sync::OnceLock;
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(version: &str, theme: &Value, extra: Option<&str>) -> Vec<u8> {
    scoped_archive("admin", version, theme, extra)
}

fn scoped_archive(target: &str, version: &str, theme: &Value, extra: Option<&str>) -> Vec<u8> {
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
target = "{target}"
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
    let admin = app::testing::root_user().await.unwrap();
    let viewer = app::models::User::factory().create().await.unwrap();
    app::testing::grant_common_access(&viewer).await.unwrap();
    db::query!(
        "INSERT INTO admin_role_power(role_id,power_id) SELECT 2,id FROM admin_power
         WHERE code='system:theme:main'"
    )
    .insert()
    .await
    .unwrap();
    let current = "/system/theme/current.json";
    app.get(current)
        .await
        .assert_ok()
        .assert_json_path("scope", "anonymous")
        .assert_json_path("id", "pear");
    app.get("/system/theme/list").await.assert_redirect();
    app.get("/system/theme/")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("主题");
    app.get("/system/rights/menu")
        .acting_as(&admin)
        .await
        .assert_see("主题管理");
    app.get("/system/theme/preview.js")
        .acting_as(&viewer)
        .await
        .assert_status(403);
    for name in ["install", "apply", "rollback", "forget-rollback", "remove"] {
        app.post(format!("/system/theme/{name}"))
            .acting_as(&viewer)
            .json(json!({}))
            .await
            .assert_status(403);
    }
    db::query!(
        "INSERT INTO admin_role_power(role_id,power_id) SELECT 2,id FROM admin_power
         WHERE code='system:theme:apply'"
    )
    .insert()
    .await
    .unwrap();
    let stale = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":["theme-login","demo"]}}))
        .form([
            ("username", viewer.email.as_str()),
            ("password", "password"),
            ("captcha", "demo"),
        ])
        .await;
    stale.assert_json_path("success", true);
    app.get("/system/theme/list")
        .with_cookies_from(&stale)
        .await
        .assert_json_path("permissions", json!(["apply"]));
    db::query!(
        "DELETE FROM admin_role_power WHERE role_id=2 AND power_id IN
         (SELECT id FROM admin_power WHERE code='system:theme:apply')"
    )
    .delete()
    .await
    .unwrap();
    app.post("/system/theme/apply")
        .with_cookies_from(&stale)
        .json(json!({"id":"pear","version":"1.0.0","revision":0}))
        .await
        .assert_status(403);
    let response = app
        .post("/system/theme/install")
        .acting_as(&admin)
        .attach("file", Attachment::from_data(sample("1.0.0"), "sea.zip"))
        .await;
    response.assert_ok().assert_json_path("revision", 1);
    let item = &response.json()["items"][1];
    let hash = item["digest"].as_str().unwrap();
    let asset = format!("/system/theme/image/{hash}");
    app.get(&asset).await.assert_status(404);
    app.get(item["preview"].as_str().unwrap())
        .acting_as(&viewer)
        .await
        .assert_ok();
    app.get(item["loginImage"].as_str().unwrap())
        .acting_as(&viewer)
        .await
        .assert_status(403);
    app.get("/system/theme/list")
        .acting_as(&viewer)
        .await
        .assert_json_path("permissions", json!([]))
        .assert_json_path("items.1.theme", Value::Null)
        .assert_json_path("items.1.frontendSettings", Value::Null)
        .assert_json_path("frontend.active.settings", Value::Null)
        .assert_json_path("frontend.enabled", false);
    let apply = json!({"id":"sea","version":"1.0.0","revision":1,"settings":{"mode":"dark"}});
    app.post("/system/theme/apply")
        .acting_as(&admin)
        .json(apply.clone())
        .await
        .assert_ok()
        .assert_json_path("active.id", "sea");
    app.post("/system/theme/apply")
        .acting_as(&admin)
        .json(apply)
        .await
        .assert_status(409);
    app.post("/system/theme/rollback")
        .acting_as(&admin)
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
        .acting_as(&admin)
        .json(json!({"revision":2}))
        .await
        .assert_ok()
        .assert_json_path("active.id", "pear");
    app.post("/system/theme/remove")
        .acting_as(&admin)
        .json(json!({"id":"sea","version":"1.0.0","revision":3}))
        .await
        .assert_ok()
        .assert_json_path("revision", 4);
    app.post("/system/theme/apply")
        .acting_as(&admin)
        .json(json!({
            "id":"pear","version":"1.0.0","settings":{"mode":"dark"},"revision":4
        }))
        .await
        .assert_ok();
    app.post("/system/theme/forget-rollback")
        .acting_as(&admin)
        .json(json!({"revision":5}))
        .await
        .assert_ok()
        .assert_json_path("previous", Value::Null)
        .assert_json_path("active.settings.mode", "dark");
    let store = Store::new(root);
    let front = "/frontend/theme/current.json";
    app.get(front).await.assert_json_path("enabled", false);
    app.get("/").await.assert_redirect();
    store.install(&both(), "upload", "test").unwrap();
    app.post("/system/theme/apply")
        .acting_as(&admin)
        .json(json!({"target":"frontend","revision":7,"id":"sea","version":"2.0.0","settings":{"navigation":"side-dark"}}))
        .await.assert_status(422);
    app.post("/system/theme/apply")
        .acting_as(&admin)
        .json(json!({"target":"both","revision":7,"id":"sea","version":"2.0.0"}))
        .await
        .assert_ok()
        .assert_json_path("frontend.enabled", true)
        .assert_json_path("frontend.active.id", "sea")
        .assert_json_path("active.id", "sea");
    app.get("/")
        .await
        .assert_ok()
        .assert_see_html("data-pear-page=\"home\"")
        .assert_see_html("/frontend/theme/current.js");
    app.get("/system/dashboard").await.assert_redirect();
    app.get("/system/dashboard")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see_html("/system/theme/current.js")
        .assert_dont_see_html("/frontend/theme/");
    app.get("/account/forgot")
        .await
        .assert_ok()
        .assert_see_html("/frontend/theme/current.js")
        .assert_dont_see_html("/system/theme/current.js");
    app.get("/frontend/theme/current.js")
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_see_html("window.PearFrontendSnapshot=")
        .assert_dont_see_html("loginImage");
    let state = app.get(front).await.json();
    assert_eq!(state["theme"]["layout"]["homepage"], "split");
    assert!(state["theme"].get("login").is_none());
    app.get(current).await.assert_dont_see_html("frontend");
    app.post("/system/theme/rollback")
        .acting_as(&admin)
        .json(json!({"target":"frontend","revision":8}))
        .await
        .assert_ok()
        .assert_json_path("active.id", "sea")
        .assert_json_path("frontend.enabled", false);
    app.get("/").await.assert_redirect();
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

fn both() -> Vec<u8> {
    scoped_archive(
        "both",
        "2.0.0",
        &json!({
            "layout":{"navigation":"side-light"}, "login":{"layout":"center","image":"assets/login.png"},
            "frontend":{"layout":{"homepage":"split","navigation":"center","detail":"wide","listing":"magazine","width":930,"radius":22}}
        }),
        None,
    )
}

struct ThemeProject {
    root: TempDir,
    saved: Value,
    admin_zip: Vec<u8>,
    frontend_zip: Vec<u8>,
}

impl ThemeProject {
    fn new() -> anyhow::Result<Self> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path());
        let admin_zip = sample("3.0.0");
        let frontend_zip = scoped_archive("frontend", "4.0.0", &json!({"frontend":{"layout":{"width":930}}}), None);
        store.install(&both(), "upload", "test")?;
        store.apply_to("both", "sea", None, None, None, "test")?;
        store.install(&admin_zip, "upload", "test")?;
        store.install(&frontend_zip, "upload", "test")?;
        store.apply("sea", Some("3.0.0"), Some(json!({"mode":"dark"})), None, "test")?;
        let saved = store.apply_to(
            "frontend",
            "sea",
            Some("4.0.0"),
            Some(json!({"navigation":"minimal"})),
            None,
            "test",
        )?;
        assert_eq!(saved["previous"]["version"], "2.0.0");
        assert_eq!(saved["frontend"]["previous"]["version"], "2.0.0");
        Ok(Self {
            root,
            saved,
            admin_zip,
            frontend_zip,
        })
    }

    fn app(&self, force: &str) -> Application {
        let flag = |target| if force == target { "true" } else { "false" };
        app::testing::configure()
            .with_env("PEAR_TEST_THEME_PROJECT", self.root.path().to_str().unwrap())
            .with_env("PEAR_THEME_FORCE_DEFAULT", flag("both"))
            .with_env("PEAR_ADMIN_THEME_FORCE_DEFAULT", flag("admin"))
            .with_env("PEAR_FRONTEND_THEME_FORCE_DEFAULT", flag("frontend"))
            .create()
    }

    fn item(&self, target: &str) -> &Value {
        self.saved["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["target"] == target)
            .unwrap()
    }

    async fn check(&self, app: &Application, admin_fault: Option<&str>, front_fault: Option<&str>) {
        let registry = self.root.path().join("storage/themes/registry.json");
        let before = std::fs::read(&registry).unwrap();
        let admin = app.scope(app::testing::root_user).await.unwrap();
        let list = app
            .get("/system/theme/list")
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_header("cache-control", "private, no-store")
            .assert_header("cross-origin-resource-policy", "same-origin")
            .json();
        assert_eq!(list["items"], self.saved["items"]);
        assert_eq!(list["frontend"]["enabled"], true);
        let login = format!("/system/theme/image/{}", self.item("admin")["digest"].as_str().unwrap());
        for (target, current, saved, fault, appearance) in [
            ("admin", &list, &self.saved, admin_fault, "梨青"),
            (
                "frontend",
                &list["frontend"],
                &self.saved["frontend"],
                front_fault,
                "保持原样",
            ),
        ] {
            assert_eq!(current["active"], saved["active"]);
            assert_eq!(current["previous"], saved["previous"]);
            let snapshot = public_snapshot(app, target).await;
            let mut expected = saved["active"].clone();
            expected["scope"] = json!("anonymous");
            expected["revision"] = list["revision"].clone();
            if let Some(cause) = fault {
                let message = current["fault"].as_str().unwrap();
                let remedy = if cause == "强制" { "重启" } else { "重新安装" };
                for word in [cause, appearance, remedy] {
                    assert!(message.contains(word), "{target}: {message} missing {word}");
                }
                expected =
                    json!({"id":"pear","version":"1.0.0","scope":"anonymous","settings":{},"theme":{},"revision":0});
            } else {
                assert!(current["fault"].is_null());
                expected["theme"] = self.item(target)["theme"].clone();
            }
            if target == "frontend" {
                expected["enabled"] = json!(fault.is_none());
                if fault.is_none() {
                    expected["theme"] = self.item(target)["theme"]["frontend"].clone();
                }
            } else if fault.is_some() {
                expected["loginImage"] = Value::Null;
            } else {
                expected["loginImage"] = json!(login);
                expected["theme"]["login"]["image"] = json!(login);
            }
            assert_eq!(snapshot, expected, "{target}");
        }
        app.get(&login)
            .await
            .assert_status(if admin_fault.is_some() { 404 } else { 200 });
        assert_eq!(std::fs::read(&registry).unwrap(), before);
        if admin_fault.is_some() || front_fault.is_some() {
            for version in ["2.0.0", "3.0.0", "4.0.0"] {
                app.post("/system/theme/remove")
                    .acting_as(&admin)
                    .json(json!({"id":"sea","version":version,"revision":list["revision"]}))
                    .await
                    .assert_status(422)
                    .assert_see_html("不能卸载");
            }
            assert_eq!(std::fs::read(registry).unwrap(), before);
        }
    }
}

async fn public_snapshot(app: &Application, target: &str) -> Value {
    let (path, prefix) = match target {
        "frontend" => ("/frontend/theme/current", "window.PearFrontendSnapshot="),
        _ => ("/system/theme/current", "window.PearThemeSnapshot="),
    };
    let script = app.get(format!("{path}.js")).await;
    let data = app.get(format!("{path}.json")).await;
    for response in [&script, &data] {
        response
            .assert_ok()
            .assert_header("cache-control", "private, no-store")
            .assert_header("cross-origin-resource-policy", "same-origin");
    }
    let text = script.text();
    let value = text.strip_prefix(prefix).unwrap().strip_suffix(';').unwrap();
    let snapshot: Value = serde_json::from_str(value).unwrap();
    assert_eq!(snapshot, data.json());
    snapshot
}

#[laravel::test]
async fn frontend_force_default_preserves_the_selection_until_restart() -> anyhow::Result<()> {
    let project = ThemeProject::new()?;
    project.check(&project.app("frontend"), None, Some("强制")).await;
    project.check(&project.app("off"), None, None).await;
    Ok(())
}

#[laravel::test]
async fn admin_and_global_force_default_recover_after_restart() -> anyhow::Result<()> {
    for target in ["admin", "both"] {
        let project = ThemeProject::new()?;
        let frontend = (target == "both").then_some("强制");
        project.check(&project.app(target), Some("强制"), frontend).await;
        project.check(&project.app("off"), None, None).await;
    }
    Ok(())
}

#[laravel::test]
async fn damaged_assets_only_affect_their_surface_until_reinstalled() -> anyhow::Result<()> {
    for (target, file) in [("frontend", "preview.png"), ("admin", "login.png")] {
        let project = ThemeProject::new()?;
        let item = project.item(target);
        let asset = project
            .root
            .path()
            .join("storage/themes/sea")
            .join(item["version"].as_str().unwrap())
            .join(item["digest"].as_str().unwrap())
            .join(file);
        std::fs::write(asset, b"damaged")?;
        project.check(&project.app("both"), Some("强制"), Some("强制")).await;
        let app = project.app("off");
        let frontend = target == "frontend";
        project
            .check(&app, (!frontend).then_some("资源损坏"), frontend.then_some("资源损坏"))
            .await;
        let admin = app.scope(app::testing::root_user).await.unwrap();
        let preview = project.item("frontend")["preview"].as_str().unwrap();
        app.get(preview)
            .acting_as(&admin)
            .await
            .assert_status(if frontend { 404 } else { 200 });
        let zip = if frontend {
            &project.frontend_zip
        } else {
            &project.admin_zip
        };
        app.post("/system/theme/install")
            .acting_as(&admin)
            .attach("file", Attachment::from_data(zip.clone(), "sea.zip"))
            .await
            .assert_ok()
            .assert_json_path("fault", Value::Null)
            .assert_json_path("frontend.fault", Value::Null);
        project.check(&app, None, None).await;
        app.get(preview).acting_as(&admin).await.assert_ok();
    }
    Ok(())
}

#[laravel::test]
async fn fallback_keeps_management_permissions_and_settings_private() -> anyhow::Result<()> {
    let project = ThemeProject::new()?;
    let app = project.app("both");
    app.get("/system/theme/list").await.assert_redirect();
    app.scope(async || {
        let viewer = app::models::User::factory().create().await.unwrap();
        app::testing::grant_common_access(&viewer).await.unwrap();
        app.get("/system/theme/list")
            .acting_as(&viewer)
            .await
            .assert_status(403);
        db::query!(
            "INSERT INTO admin_role_power(role_id,power_id) SELECT r.id,p.id FROM admin_role r
             CROSS JOIN admin_power p WHERE r.code='common' AND p.code='system:theme:main'"
        )
        .insert()
        .await
        .unwrap();
        let list = app
            .get("/system/theme/list")
            .acting_as(&viewer)
            .await
            .assert_ok()
            .assert_json_path("permissions", json!([]))
            .json();
        for surface in [&list, &list["frontend"]] {
            assert!(surface["fault"].as_str().unwrap().contains("强制"));
            for key in ["active", "previous"] {
                assert_eq!(surface[key]["id"], "sea");
                assert!(surface[key]["settings"].is_null());
            }
        }
        for item in list["items"].as_array().unwrap() {
            for key in ["theme", "settings", "frontendSettings", "loginImage"] {
                assert!(item[key].is_null());
            }
        }
        for action in ["apply", "remove", "install", "rollback", "forget-rollback"] {
            app.post(format!("/system/theme/{action}"))
                .acting_as(&viewer)
                .json(json!({"revision":list["revision"]}))
                .await
                .assert_status(403);
        }
    })
    .await;
    Ok(())
}

#[test]
fn frontend_contract_rejects_cross_surface_data_and_unsafe_assets() {
    for (target, theme) in [
        ("admin", json!({"frontend":{"layout":{}}})),
        ("both", json!({"light":{}})),
        ("both", json!({"frontend":{"light":{}}})),
        ("both", json!({"layout":{},"frontend":{}})),
        ("other", json!({"light":{}})),
        ("frontend", json!({"light":{},"frontend":{"light":{}}})),
        ("frontend", json!({"frontend":{"login":{"layout":"center"}}})),
        ("frontend", json!({"frontend":{"layout":{"width":1601}}})),
        ("frontend", json!({"frontend":{"layout":{"homepage":"<script>"}}})),
        ("frontend", json!({"frontend":{"light":{"primary":"#ffffff"}}})),
        ("frontend", json!({"frontend":{"templates":{"home":"file.html"}}})),
    ] {
        assert!(
            theme_package::parse(&scoped_archive(target, "1.0.0", &theme, None)).is_err(),
            "{theme}"
        );
    }
    let theme = json!({"frontend":{"layout":{"footer":"hidden","width":720}}});
    assert!(theme_package::parse(&scoped_archive("frontend", "1.0.0", &theme, Some("page.js"))).is_err());
    assert_eq!(
        theme_package::parse(&scoped_archive("frontend", "1.0.0", &theme, None))
            .unwrap()
            .target,
        "frontend"
    );
}

#[test]
fn legacy_registry_and_shared_versions_remain_reversible() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::new(dir.path());
    store.install(&sample("1.0.0"), "legacy", "A")?;
    let old = store.apply("sea", None, Some(json!({"mode":"dark"})), None, "A")?;
    let path = dir.path().join("storage/themes/registry.json");
    let mut legacy: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    legacy.as_object_mut().unwrap().remove("frontend");
    legacy["items"][0].as_object_mut().unwrap().remove("target");
    std::fs::write(&path, serde_json::to_vec(&legacy)?)?;
    assert_eq!(store.list()?, old);
    let installed = store.install(&both(), "local", "B")?;
    let invalid = json!({"admin":{"mode":"light"},"frontend":{"radius":25}});
    assert!(
        store
            .apply_to("both", "sea", None, Some(invalid), Some(3), "B")
            .is_err()
    );
    assert_eq!(store.list()?, installed);
    assert!(store.apply_to("both", "sea", Some("1.0.0"), None, None, "B").is_err());
    let settings = json!({"admin":{"navigation":"top"},"frontend":{"navigation":"minimal"}});
    let next = store.apply_to("both", "sea", None, Some(settings), Some(3), "B")?;
    assert_eq!(next["revision"], 4);
    assert_eq!(next["previous"]["version"], "1.0.0");
    assert_eq!(next["frontend"]["previous"]["id"], "pear");
    assert_eq!(store.snapshot()?["settings"]["navigation"], "top");
    let front = store.snapshot_for("frontend")?;
    assert_eq!(front["settings"]["navigation"], "minimal");
    assert!(front.get("loginImage").is_none());
    assert!(store.snapshot()?["theme"].get("frontend").is_none());
    assert!(store.rollback_for("both", None, "B").is_err());
    assert!(store.rollback_for("frontend", Some(3), "A").is_err());
    let hash = next["items"][2]["digest"].as_str().unwrap();
    std::fs::remove_file(dir.path().join("storage/themes/sea/2.0.0").join(hash).join("login.png"))?;
    assert!(store.snapshot().is_err());
    assert_eq!(store.snapshot_for("frontend")?, front);
    store.rollback(Some(4), "A")?;
    assert_eq!(store.snapshot()?["settings"]["mode"], "dark");
    assert!(store.remove("sea", "2.0.0", false, None, "B").is_err());
    store.apply_to("frontend", "pear", None, None, None, "B")?;
    assert!(store.remove("sea", "2.0.0", false, None, "B").is_err());
    store.forget_rollback_for("frontend", None, "B")?;
    store.remove("sea", "2.0.0", false, None, "B")?;
    assert_eq!(store.snapshot()?["version"], "1.0.0");
    Ok(())
}
