use laravel::testing::prelude::*;

#[laravel::test]
async fn failed_mail_is_audited_separately_from_the_request(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    // An invalid mailbox fails locally, before the SMTP transport can connect.
    app.post("/system/mail/save")
        .acting_as(&admin)
        .json(json!({"receiver":"invalid","subject":"failed","content":"audit"}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"发送失败，请检查日志。"}));
    let logs = app.get("/system/log/operateLog").acting_as(&admin).await.json();
    assert!(
        logs["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["url"] == "/system/mail/save"
                && r["success"] == false
                && r["desc"].as_str().unwrap().contains("发送日志失败"))
    );
    let logins = app.get("/system/log/loginLog").acting_as(&admin).await.json();
    assert!(
        logins["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["url"] == "/system/passport/login")
    );
}
