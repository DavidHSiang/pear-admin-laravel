use app::models::User;
use laravel::{db, http::client::Attachment, testing::prelude::*};
use serde_json::json;

const PAGE: &str = "/system/plugins/";
const CHANGE: &str = "/system/plugins/change";
const UPLOAD: &str = "/system/plugins/upload";
const DISCARD: &str = "/system/plugins/upload/discard";
const STORE: &str = "/system/app-store/";

fn without_store() -> Application {
    app::testing::configure()
        .with_env("PEAR_DISABLED_PLUGINS", "appStore")
        .create()
}

fn with_store() -> Application {
    app::testing::configure().with_env("PEAR_PLUGINS", "appStore").create()
}

fn csrf(html: &str) -> &str {
    html.split_once(r#"name="csrf-token" content=""#)
        .and_then(|(_, tail)| tail.split_once('"'))
        .map(|(value, _)| value)
        .filter(|value| !value.is_empty())
        .expect("plugin page should include a CSRF token")
}

async fn grant(code: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO admin_role_power(role_id,power_id)
         SELECT r.id,p.id FROM admin_role r CROSS JOIN admin_power p
         WHERE r.code='common' AND p.code={code}"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test(app = without_store)]
async fn local_plugin_management_works_without_the_market(app: Application) -> laravel::Result<()> {
    let admin = app::testing::root_user().await?;
    app.get("/system/rights/menu")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(PAGE)
        .assert_dont_see(STORE);
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_see_html(r#"id="upload-install""#)
        .assert_see_html(r#"id="confirmation""#)
        .assert_see("/static/system/admin/plugins/manager.js")
        .assert_dont_see("update-bar");
    for path in [STORE, "/system/app-store/catalog", "/system/app-store/updates"] {
        app.get(path).acting_as(&admin).await.assert_status(404);
    }
    Ok(())
}

#[laravel::test]
async fn plugin_browsing_and_management_require_separate_grants(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app::testing::grant_common_access(&user).await?;
    for path in [PAGE, "/system/plugins/data", "/system/plugins/status"] {
        app.get(path).await.assert_redirect();
        app.get(path).acting_as(&user).await.assert_status(403);
    }

    grant("system:plugin:main").await?;
    app.get(PAGE)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see_html(r#"id="installed""#)
        .assert_dont_see("upload-install")
        .assert_dont_see("confirmation");
    for path in [CHANGE, UPLOAD, DISCARD] {
        app.post(path)
            .acting_as(&user)
            .json(json!({}))
            .await
            .assert_json_path("success", false);
    }

    grant("system:plugin:manage").await?;
    app.get(PAGE)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see_html(r#"id="upload-install""#)
        .assert_see_html(r#"id="confirmation""#);
    Ok(())
}

#[laravel::test(app = with_store)]
async fn market_and_update_controls_follow_the_installed_plugin_and_permissions(
    app: Application,
) -> laravel::Result<()> {
    let admin = app::testing::root_user().await?;
    if !app::plugins::INSTALLED.iter().any(|plugin| plugin.id == "appStore") {
        app.get(STORE).acting_as(&admin).await.assert_status(404);
        app.get(PAGE)
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_dont_see("update-bar");
        return Ok(());
    }
    app.get(STORE).await.assert_redirect();
    app.get(STORE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see_html(r#"id="market""#);
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see_html(r#"id="update-all""#);
    let viewer = User::factory().create().await?;
    app::testing::grant_common_access(&viewer).await?;
    grant("system:plugin:main").await?;
    app.get(STORE).acting_as(&viewer).await.assert_status(403);
    app.get(PAGE)
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_dont_see("update-bar");
    grant("system:appstore:main").await?;
    app.get(STORE)
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_dont_see("confirmation");
    app.get(PAGE)
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_see_html(r#"id="update-bar""#)
        .assert_dont_see("update-all");
    Ok(())
}

#[laravel::test]
async fn changes_validate_the_session_action_and_password_before_dispatch(app: Application) -> laravel::Result<()> {
    let admin = app::testing::root_user().await?;
    let page = app.get(PAGE).acting_as(&admin).await;
    let html = page.text();
    let token = csrf(&html);
    let post = |path: &str, header: &str| {
        app.post(path)
            .acting_as(&admin)
            .with_cookies_from(&page)
            .header("X-CSRF-TOKEN", header)
    };
    let change = |header: &str, action: &str, plugin: &str| {
        post(CHANGE, header).json(json!({
            "plugin": plugin, "action": action, "revision": "a".repeat(64), "password": "invalid-test-password"
        }))
    };
    change("invalid", "install", "sample")
        .await
        .assert_status(403)
        .assert_json_path("success", false);
    change(token, "install", "../sample").await.assert_status(422);
    change(token, "sync", "sample").await.assert_status(422);
    change(token, "enable", "sample")
        .await
        .assert_status(403)
        .assert_json_path("msg", "当前密码不正确");
    post(DISCARD, "invalid")
        .json(json!({"upload": "b".repeat(64)}))
        .await
        .assert_status(403);
    for (header, file, status) in [("invalid", "sample.zip", 403), (token, "sample.txt", 422)] {
        post(UPLOAD, header)
            .header("Accept", "application/json")
            .attach("archive", Attachment::fake(file, 1))
            .await
            .assert_status(status)
            .assert_json_path("success", false);
    }
    Ok(())
}

fn sample_plugin() -> Vec<u8> {
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.start_file("sampleUpload/plugin.toml", options).unwrap();
    zip.write_all(
        br#"[plugin]
id = "sampleUpload"
name = "Preview Test"
version = "1.0.0"
category = "extension"
default_enabled = false
"#,
    )
    .unwrap();
    zip.start_file("sampleUpload/src/mod.rs", options).unwrap();
    zip.write_all(b"use crate::plugins::Hooks;\npub const HOOKS: Hooks = Hooks::EMPTY;\n")
        .unwrap();
    zip.finish().unwrap().into_inner()
}

#[laravel::test]
#[ignore = "requires PEAR_ADMIN_CLI pointing to the matching Pear CLI in a disposable project"]
async fn cli_lists_installed_plugins_and_previews_a_zip_without_installing_it(app: Application) -> laravel::Result<()> {
    let admin = app::testing::root_user().await?;
    let response = app.get("/system/plugins/data").acting_as(&admin).await;
    response.assert_ok().assert_json_path("success", true);
    let data = response.json();
    let items = data["data"]["items"].as_array().unwrap();
    for plugin in app::plugins::INSTALLED {
        assert!(
            items
                .iter()
                .any(|item| item["installed"] == true && item["id"] == plugin.id)
        );
    }
    assert_eq!(data["data"]["revision"].as_str().unwrap().len(), 64);
    app.get("/system/plugins/status")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("success", true);

    let page = app.get(PAGE).acting_as(&admin).await;
    let html = page.text();
    let post = |path: &str| {
        app.post(path)
            .acting_as(&admin)
            .with_cookies_from(&page)
            .header("X-CSRF-TOKEN", csrf(&html))
            .header("Accept", "application/json")
    };
    let preview = post(UPLOAD)
        .attach("archive", Attachment::from_data(sample_plugin(), "sample.zip"))
        .await;
    preview
        .assert_ok()
        .assert_json_path("data.item.id", "sampleUpload")
        .assert_json_path("data.item.installed", false);
    let data = preview.json();
    post(DISCARD)
        .json(json!({"upload": data["data"]["upload"]}))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    Ok(())
}
