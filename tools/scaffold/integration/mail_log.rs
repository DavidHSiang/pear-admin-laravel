use laravel::testing::prelude::*;
use serde_json::Value;

fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
}

#[laravel::test]
async fn failed_mail_is_audited_separately_from_the_request(app: Application) {
    // An invalid mailbox fails locally, before the SMTP transport can connect.
    app.post("/system/mail/save")
        .with_session(admin())
        .json(json!({"receiver":"invalid","subject":"failed","content":"audit"}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"发送失败，请检查日志。"}));
    let logs = app.get("/system/log/operateLog").with_session(admin()).await.json();
    assert!(
        logs["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["url"] == "/system/mail/save"
                && r["success"] == false
                && r["desc"].as_str().unwrap().contains("发送日志失败"))
    );
    let logins = app.get("/system/log/loginLog").with_session(admin()).await.json();
    assert!(
        logins["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["url"] == "/system/passport/login")
    );
}
