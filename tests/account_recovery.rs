use app::{accounts, models::User};
use laravel::{
    mail::{self, Message},
    testing::prelude::*,
};

#[laravel::test]
async fn unified_recovery_rejects_unverified_or_unknown_destinations(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let unverified = User::factory().unverified().create().await?;
    let external = accounts::register("访客").await?;

    let path = "/account/forgot";
    app.get(path).await.assert_ok().assert_see("找回密码");
    for address in ["unknown@example.test", &unverified.email, &external.email] {
        app.post(path)
            .form([("email", address)])
            .await
            .assert_redirect_to(path)
            .assert_session_has("account.recovery_sent", true);
    }
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn unified_recovery_expires_after_use(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let path = "/account/forgot";
    app.post(path)
        .form([("email", &user.email)])
        .await
        .assert_redirect_to(path)
        .assert_session_has("account.recovery_sent", true);
    let sent = mail.queued::<Message>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].has_to(&user.email));
    let link = sent[0].text().unwrap().lines().last().unwrap();
    let url = url::Url::parse(link)?;
    assert_eq!(url.path(), "/account/reset");
    let token = url
        .query_pairs()
        .find(|(key, _)| key == "token")
        .unwrap()
        .1
        .into_owned();
    app.get(link)
        .await
        .assert_ok()
        .assert_header_contains("cache-control", "no-store")
        .assert_see("设置新密码");
    let pass = "set-after-mail-recovery";
    app.post("/account/reset")
        .form([
            ("email", user.email.as_str()),
            ("token", token.as_str()),
            ("password", pass),
            ("password_confirmation", pass),
        ])
        .await
        .assert_redirect_to("/system/passport/login");
    app.get(link).await.assert_forbidden();
    assert!(accounts::verify_password(user.id as i64, pass).await?);
    assert!(!accounts::verify_password(user.id as i64, "password").await?);
    Ok(())
}
