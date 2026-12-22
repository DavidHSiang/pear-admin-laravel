// This test runs inside the disposable application built by tools/tests/plugin_flow.rs.
use laravel::testing::prelude::*;

#[tokio::test]
async fn real_project_uses_configured_plugins_and_existing_grants() {
    let app = app::create();
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    let menu = app.get("/system/rights/menu").with_session(admin.clone()).await;
    menu.assert_ok();
    let permissions = app.post("/system/power/data").with_session(admin.clone()).await;
    permissions.assert_ok();
    let state = std::env::var("PEAR_EXPECT").unwrap();
    for id in ["article", "dict"] {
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
