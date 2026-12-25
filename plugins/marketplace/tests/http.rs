use laravel::testing::prelude::*;

#[laravel::test]
async fn marketplace_requires_permission_and_uses_the_project_database(app: Application) {
    let path = "/system/marketplace/";
    app.get(path)
        .await
        .assert_redirect_to("/system/passport/login?next=%2Fsystem%2Fmarketplace%2F");
    app.get(path)
        .with_session(json!({"pear":{"user_id":2,"permissions":[]}}))
        .await
        .assert_status(403);
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    app.get("/system/rights/menu")
        .with_session(admin.clone())
        .await
        .assert_ok()
        .assert_see(path);
    let driver = &laravel::config().database.default;
    let response = app.get(path).with_session(admin).await;
    response.assert_status(302);
    if std::env::var("PEAR_MARKETPLACE_URL").unwrap_or_default().is_empty() {
        response.assert_redirect_to(&format!("/marketplace/index.html?db={driver}&embed=1"));
    }
}
