use laravel::testing::prelude::*;
const LOGIN: &str = "/system/passport/login";
#[laravel::test]
async fn login_failures_and_operation_audit_are_visible_in_the_log_tables(app: Application) {
    let credentials = |name: &str, password: &str| {
        [
            ("username", name.to_string()),
            ("password", password.to_string()),
            ("captcha", "abcd".into()),
        ]
    };
    for (username, message) in [("absent-fixture-user", "不存在的用户"), ("admin", "用户名或密码错误")] {
        app.post(LOGIN)
            .with_session(json!({"pear":{"challenge":[username,"abcd"]}}))
            .form(credentials(username, "wrong-fixture-password"))
            .await
            .assert_json_path("msg", message);
    }
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    app.get("/system/log/loginLog")
        .with_session(admin.clone())
        .await
        .assert_json(json!({"data":[{"desc":"admin", "url":LOGIN,"success":false}]}));
    app.put("/system/user/update")
        .with_session(json!({"pear":{"user_id":2,"permissions":[]}}))
        .json(json!({"userId":42, "password":"private-test-input"}))
        .await
        .assert_json_path("msg", "权限不足!");
    let audit = app.get("/system/log/operateLog").with_session(admin).await;
    audit.assert_json(json!({"data":[{"url":"/system/user/update","success":false}]}));
    let rows = audit.json();
    let desc = rows["data"][0]["desc"].as_str().unwrap();
    assert!(desc.contains("已隐藏") && !desc.contains("private-test-input"));
}
