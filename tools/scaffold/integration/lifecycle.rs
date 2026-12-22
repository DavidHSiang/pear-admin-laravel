// This test runs inside the disposable application built by tools/tests/plugin_flow.rs.
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const CHANGED_PASSWORD: &str = "flow-changed-密码";

async fn login(app: &Application, username: &str, password: &str, challenge: &str) -> TestResponse {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":[challenge,"demo"]}}))
        .form([("username", username), ("password", password), ("captcha", "demo")])
        .await;
    login.assert_ok();
    login
}

#[tokio::test]
#[ignore = "run once before admin init by plugin_flow"]
async fn configured_admin_can_sign_in_and_change_password() {
    let app = app::create();
    let username = std::env::var("PEAR_FLOW_USER").unwrap();
    let password = std::env::var("PEAR_FLOW_PASSWORD").unwrap();
    login(&app, "admin", "123456", "legacy")
        .await
        .assert_json_path("success", false)
        .assert_session_missing("pear.user_id");

    let admin = login(&app, &username, &password, "configured").await;
    admin.assert_json_path("success", true);
    app.get("/")
        .with_cookies_from(&admin)
        .await
        .assert_ok()
        .assert_see_html("<title>Test Admin 1.0</title>");
    app.get("/system/rights/configs")
        .with_cookies_from(&admin)
        .await
        .assert_ok()
        .assert_json_path("logo.title", "Test Admin 1.0");
    app.get("/system/role/")
        .with_cookies_from(&admin)
        .await
        .assert_ok()
        .assert_see_html(r#"lay-event="add""#);
    app.get("/system/rights/menu")
        .with_cookies_from(&admin)
        .await
        .assert_ok()
        .assert_see("/system/role/");
    app.get("/system/user/data")
        .with_cookies_from(&admin)
        .await
        .assert_ok()
        .assert_json_path("code", 0);
    app.put("/system/user/editPassword")
        .with_cookies_from(&admin)
        .json(json!({"oldPassword":password,"newPassword":CHANGED_PASSWORD,"confirmPassword":CHANGED_PASSWORD}))
        .await
        .assert_json_path("success", true);
}

#[tokio::test]
#[ignore = "run once after admin init by plugin_flow"]
async fn changed_password_survives_reinit_and_restart() {
    let app = app::create();
    let username = std::env::var("PEAR_FLOW_USER").unwrap();
    let password = std::env::var("PEAR_FLOW_PASSWORD").unwrap();
    login(&app, &username, &password, "stale")
        .await
        .assert_json_path("msg", "用户名或密码错误");
    let owner = login(&app, &username, CHANGED_PASSWORD, "changed").await;
    owner.assert_json_path("success", true);

    // The old name must be available without granting superuser rights to its new owner.
    app.post("/system/user/save")
        .with_cookies_from(&owner)
        .json(json!({"username":"admin","realName":"普通用户","password":"flow-member","roleIds":""}))
        .await
        .assert_json_path("success", true);
    let member = login(&app, "admin", "flow-member", "ordinary").await;
    member.assert_json_path("success", true);
    app.get("/system/role/")
        .with_cookies_from(&member)
        .await
        .assert_status(403);
    let id = member.session("pear.user_id").unwrap();
    app.delete(format!("/system/user/remove/{id}"))
        .with_cookies_from(&owner)
        .await
        .assert_json_path("success", true);
}

#[tokio::test]
async fn real_project_uses_configured_plugins_and_existing_grants() {
    let app = app::create();
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    let menu = app.get("/system/rights/menu").with_session(admin.clone()).await;
    menu.assert_ok();
    let permissions = app.post("/system/power/data").with_session(admin.clone()).await;
    permissions.assert_ok();
    let state = std::env::var("PEAR_EXPECT").unwrap();
    let departments = state.split(',').any(|p| p == "dept");
    for path in ["/system/user/", "/system/user/add", "/system/user/edit/1"] {
        let response = app.get(path).with_session(admin.clone()).await;
        response.assert_ok();
        assert_eq!(response.text().contains("/system/dept/tree"), departments, "{path}");
    }
    let users = app.get("/system/user/data").with_session(admin.clone()).await;
    users.assert_ok();
    assert_eq!(users.text().contains("dept_name"), departments);
    for id in ["article", "dept", "dict"] {
        let path = format!("/system/{id}/");
        let visible = state.split(',').any(|p| p == id);
        assert_eq!(menu.text().contains(&path), visible, "menu {path}");
        assert_eq!(permissions.text().contains(&path), visible, "power {path}");
        let response = app.get(&path).with_session(admin.clone()).await;
        if visible {
            response.assert_ok();
            app.get(&path).await.assert_redirect();
            app.get(&path)
                .with_session(json!({"pear":{"user_id":3,"permissions":[]}}))
                .await
                .assert_status(403);
            if id == "article" {
                response.assert_see("article");
            }
        } else {
            response.assert_not_found();
            app.request(laravel::http::Method::OPTIONS, &path)
                .await
                .assert_not_found();
        }
    }
}
