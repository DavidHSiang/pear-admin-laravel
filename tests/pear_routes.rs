use laravel::{http::Method, testing::prelude::*};

#[laravel::test]
async fn strict_slashes_options_methods_and_numbers_follow_pear(app: Application) {
    app.get("/system/dict?limit=5")
        .await
        .assert_status(308)
        .assert_header_contains("location", "/system/dict/?limit=5");
    app.get("/system/dict/")
        .await
        .assert_redirect_to("/system/passport/login?next=%2Fsystem%2Fdict%2F");
    app.get("/system/passport/login/")
        .await
        .assert_status(404)
        .assert_see("抱歉，你访问的页面不存在或仍在开发中");
    app.post("/system/user/data")
        .await
        .assert_status(404)
        .assert_see("抱歉，你访问的页面不存在或仍在开发中");
    app.get("/system/user/edit/no-number").await.assert_status(404);
    app.get("/system/user/edit/1").await.assert_redirect();
    app.request(Method::OPTIONS, "/system/passport/login")
        .await
        .assert_ok()
        .assert_header_contains("allow", "POST");
    app.request(Method::OPTIONS, "/static/unknown.png")
        .await
        .assert_ok()
        .assert_header_contains("allow", "HEAD");
    app.request(Method::OPTIONS, "/system/gift/").await.assert_status(404);
}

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
