use laravel::testing::prelude::*;
#[laravel::test]
async fn sixty_request_limit_returns_the_upstream_json(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    for _ in 0..60 {
        app.get("/system/dict/dictType/data")
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_json_path("code", 0);
    }
    app.get("/system/dict/dictType/data")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"请求频率超限，请稍后再试。"}));
}
