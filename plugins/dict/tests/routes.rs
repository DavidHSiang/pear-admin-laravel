use laravel::testing::prelude::*;
#[laravel::test]
async fn sixty_request_limit_returns_the_upstream_json(app: Application) {
    for _ in 0..60 {
        app.get("/system/dict/dictType/data")
            .with_session(json!({"pear":{"user_id":1}}))
            .await
            .assert_ok()
            .assert_json_path("code", 0);
    }
    app.get("/system/dict/dictType/data")
        .with_session(json!({"pear":{"user_id":1}}))
        .await
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"请求频率超限，请稍后再试。"}));
}
