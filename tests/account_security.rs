use app::{accounts, http::handlers::pear_auth, models::User};
use laravel::{
    db,
    mail::{self, MailFake, Message},
    testing::{TestResponse, prelude::*},
};

const ACCOUNT: &str = "/account";
const SECURITY: &str = "/account/security";
const EMAIL: &str = "/account/email";
const VERIFY: &str = "/account/email/verify";
const PASSWORD: &str = "/account/password";
const CLAIM: &str = "/account/claim";
const LOGOUT: &str = "/account/logout";
const LOGIN: &str = "/system/passport/login";
const BACKEND: &str = "/system/rights/configs";
const NEW_PASSWORD: &str = "first-local-password";
const ADDRESS: &str = "reader@example.test";

async fn login(app: &Application, username: &str, password: &str, challenge: &str) -> TestResponse {
    app.post(LOGIN)
        .with_session(json!({"pear":{"challenge":[challenge,"demo"]}}))
        .form([
            ("username", username),
            ("password", password),
            ("captcha", "demo"),
            ("remember-me", "on"),
        ])
        .await
}

fn email_code(mail: &MailFake) -> String {
    mail.assert_sent_times::<Message>(1);
    let sent = mail.sent::<Message>();
    let message = &sent[0];
    assert!(message.has_to(ADDRESS));
    assert_eq!(message.subject(), "验证账号邮箱");
    let (_, body) = message.text().unwrap().split_once("验证码 ").unwrap();
    body.split_once('，').unwrap().0.to_owned()
}

async fn role() -> laravel::Result<i64> {
    let code = "security-operator";
    db::query!("INSERT INTO admin_role(name,code,enable) VALUES ('安全设置测试',{code},1)")
        .insert()
        .await?;
    Ok(db::query!("SELECT id FROM admin_role WHERE code={code}")
        .scalar::<i64>()
        .await?
        .unwrap())
}

#[laravel::test]
async fn account_first_password_requires_recent_authentication_and_a_real_verified_email(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    for path in [ACCOUNT, SECURITY] {
        app.get(path).await.assert_redirect_to(LOGIN);
    }
    let user = accounts::register("新读者").await?;
    assert!(user.password.is_none());
    app.get(ACCOUNT)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header_contains("cache-control", "no-store")
        .assert_see("新读者")
        .assert_see("暂未设置邮箱")
        .assert_dont_see("@accounts.invalid")
        .assert_dont_see("进入后台");
    app.get(SECURITY)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("首次设置密码")
        .assert_see("重新登录")
        .assert_dont_see(&user.email);
    app.post(EMAIL)
        .acting_as(&user)
        .form([("email", ADDRESS)])
        .await
        .assert_invalid(&["current_password"]);
    mail.assert_nothing_sent();

    // The optional OAuth plugin records this proof when it signs the new account in.
    let recent = json!({"account.verified":[user.id, accounts::now()]});
    let password = [("password", NEW_PASSWORD), ("password_confirmation", NEW_PASSWORD)];
    app.post(PASSWORD)
        .acting_as(&user)
        .with_session(recent.clone())
        .form(password)
        .await
        .assert_invalid(&["password"]);
    let sent = app
        .post(EMAIL)
        .acting_as(&user)
        .with_session(recent)
        .form([("email", "Reader@Example.test")])
        .await;
    sent.assert_status(303).assert_redirect_to(SECURITY);
    let code = email_code(&mail);
    app.get(SECURITY)
        .acting_as(&user)
        .with_cookies_from(&sent)
        .await
        .assert_ok()
        .assert_see("确认邮箱")
        .assert_dont_see(&code);
    app.post(VERIFY)
        .acting_as(&user)
        .with_cookies_from(&sent)
        .form([("code", "invalid")])
        .await
        .assert_invalid(&["code"]);
    assert_eq!(User::find_or_fail(user.id).await?.email, user.email);
    let verified = app
        .post(VERIFY)
        .acting_as(&user)
        .with_cookies_from(&sent)
        .form([("code", &code)])
        .await;
    verified
        .assert_status(303)
        .assert_redirect_to(SECURITY)
        .assert_session_missing("account.challenge");
    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.email, ADDRESS);
    assert!(user.email_verified_at.is_some() && user.password.is_none());
    app.post(VERIFY)
        .acting_as(&user)
        .with_cookies_from(&verified)
        .form([("code", &code)])
        .await
        .assert_invalid(&["code"]);

    app.post(PASSWORD)
        .acting_as(&user)
        .form(password)
        .await
        .assert_invalid(&["current_password"]);
    let saved = app
        .post(PASSWORD)
        .acting_as(&user)
        .with_cookies_from(&verified)
        .form(password)
        .await;
    saved.assert_status(303).assert_redirect_to(SECURITY);
    let updated = User::find_or_fail(user.id).await?;
    assert!(updated.password.is_some());
    app.get(SECURITY)
        .with_cookies_from(&saved)
        .await
        .assert_ok()
        .assert_see("修改密码")
        .assert_see(ADDRESS);
    login(&app, ADDRESS, NEW_PASSWORD, "new-password")
        .await
        .assert_authenticated_as(&updated)
        .assert_json_path("redirect", ACCOUNT);
    app.assert_database_missing("admin_user", json!({"account_id":user.id}))
        .await;
    Ok(())
}

#[laravel::test]
async fn account_email_code_is_bound_to_the_browser_and_expires(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let browser = login(&app, &user.email, "password", "email-change").await;
    browser.assert_authenticated_as(&user);
    app.post(EMAIL)
        .with_cookies_from(&browser)
        .form([("email", ADDRESS), ("current_password", "incorrect")])
        .await
        .assert_invalid(&["current_password"]);
    mail.assert_nothing_sent();
    let sent = app
        .post(EMAIL)
        .with_cookies_from(&browser)
        .form([("email", ADDRESS), ("current_password", "password")])
        .await;
    sent.assert_status(303);
    let code = email_code(&mail);
    let other = login(&app, &user.email, "password", "second-browser").await;
    app.post(VERIFY)
        .with_cookies_from(&other)
        .form([("code", &code)])
        .await
        .assert_invalid(&["code"]);
    app.travel(11.minutes());
    app.post(VERIFY)
        .with_cookies_from(&sent)
        .form([("code", &code)])
        .await
        .assert_invalid(&["code"]);
    assert_eq!(User::find_or_fail(user.id).await?.email, user.email);
    Ok(())
}

#[laravel::test]
async fn account_rejects_internal_addresses_and_already_used_email_without_sending_mail(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let taken = other.email.to_uppercase();
    for address in ["reserved@ACCOUNTS.invalid", &taken] {
        app.post(EMAIL)
            .acting_as(&user)
            .form([("email", address), ("current_password", "password")])
            .await
            .assert_invalid(&["email"]);
    }
    mail.assert_nothing_sent();
    assert_eq!(User::find_or_fail(user.id).await?.email, user.email);
    Ok(())
}

#[laravel::test]
async fn account_claim_requires_both_passwords_and_retires_only_the_legacy_credential(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let username = "security-legacy";
    let old = "old-admin-secret";
    let hash = pear_auth::hash_password(old)?;
    let role_id = role().await?;
    db::query!("INSERT INTO admin_user(username,realname,password_hash,enable) VALUES ({username},'旧后台',{hash},1)")
        .insert()
        .await?;
    let admin_id = db::query!("SELECT id FROM admin_user WHERE username={username}")
        .scalar::<i64>()
        .await?
        .unwrap();
    db::query!("INSERT INTO admin_user_role(user_id,role_id) VALUES({admin_id},{role_id})")
        .insert()
        .await?;

    let first = login(&app, &user.email, "password", "claim-current").await;
    let other = login(&app, &user.email, "password", "claim-other").await;
    app.get(SECURITY)
        .with_cookies_from(&first)
        .await
        .assert_ok()
        .assert_see("验证并关联");
    let claim = |current: &str, legacy: &str| json!({"username":username,"current_password":current,"password":legacy});
    app.post(CLAIM)
        .with_cookies_from(&first)
        .json(claim("incorrect", old))
        .await
        .assert_invalid(&["current_password"]);
    app.post(CLAIM)
        .with_cookies_from(&first)
        .json(claim("password", "incorrect"))
        .await
        .assert_invalid(&["username"]);
    app.assert_database_has(
        "admin_user",
        json!({"id":admin_id,"account_id":null,"password_hash":hash}),
    )
    .await;
    let linked = app
        .post(CLAIM)
        .with_cookies_from(&first)
        .json(claim("password", old))
        .await;
    linked
        .assert_status(303)
        .assert_redirect_to(SECURITY)
        .assert_authenticated_as(&user);
    app.assert_database_count("users", 1).await;
    app.assert_database_has(
        "admin_user",
        json!({"id":admin_id,"account_id":user.id,"password_hash":null}),
    )
    .await;
    app.assert_database_has(
        "pear_access_events",
        json!({"actor_id":admin_id,"account_id":user.id,"action":"claim"}),
    )
    .await;
    app.get(ACCOUNT)
        .with_cookies_from(&linked)
        .await
        .assert_ok()
        .assert_see("管理员 · 永久会员")
        .assert_see("进入后台");
    app.get(BACKEND).with_cookies_from(&linked).await.assert_ok();
    app.get(BACKEND).with_cookies_from(&other).await.assert_forbidden();
    login(&app, username, old, "claim-old")
        .await
        .assert_json_path("success", false)
        .assert_guest();
    login(&app, username, "password", "claim-alias")
        .await
        .assert_authenticated_as(&user);
    login(&app, &user.email, "password", "claim-email")
        .await
        .assert_authenticated_as(&user);
    let stranger = User::factory().create().await?;
    app.post(CLAIM)
        .acting_as(&stranger)
        .json(claim("password", old))
        .await
        .assert_invalid(&["username"]);
    app.assert_database_missing("admin_user", json!({"account_id":stranger.id}))
        .await;
    Ok(())
}

#[laravel::test]
async fn account_logout_closes_both_surfaces_and_revokes_the_remember_cookie(app: Application) -> laravel::Result<()> {
    let owner = app::testing::root_user().await?;
    let session = login(&app, &owner.email, "password", "logout").await;
    session.assert_authenticated_as(&owner);
    let remembered = session.cookie("remember_web").unwrap();
    for path in [ACCOUNT, BACKEND] {
        app.get(path).with_cookies_from(&session).await.assert_ok();
    }
    let end = app.post(LOGOUT).with_cookies_from(&session).await;
    end.assert_status(303)
        .assert_redirect_to(LOGIN)
        .assert_guest()
        .assert_cookie_expired("remember_web")
        .assert_session_missing("account.verified");
    for path in [ACCOUNT, BACKEND] {
        app.get(path).with_cookies_from(&end).await.assert_redirect();
        app.get(path)
            .cookie("remember_web", &remembered)
            .await
            .assert_redirect();
    }
    Ok(())
}

#[laravel::test]
async fn account_reactivation_cannot_restore_previous_sessions_or_remembered_devices(
    app: Application,
) -> laravel::Result<()> {
    let owner = app::testing::root_user().await?;
    let user = User::factory().create().await?;
    let role_id = role().await?;
    let url = format!("/system/user/access/{}", user.id);
    app.put(&url)
        .acting_as(&owner)
        .json(json!({
            "action":"grant","version":1,"access_version":0,"roles":[role_id],"reason":"交接","password":"password"
        }))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    let first = login(&app, &user.email, "password", "active-device").await;
    let dormant = login(&app, &user.email, "password", "offline-device").await;
    let remembered = dormant.cookie("remember_web").unwrap();
    app.get(BACKEND).with_cookies_from(&first).await.assert_ok();
    let status = |action: &str, version: i64| {
        json!({
            "action":action,"version":version,"access_version":1,"roles":[],"reason":"账号复核","password":"password"
        })
    };
    app.put(&url)
        .acting_as(&owner)
        .json(status("disable", 1))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    app.get(ACCOUNT).with_cookies_from(&first).await.assert_status(401);
    login(&app, &user.email, "password", "disabled")
        .await
        .assert_json_path("success", false)
        .assert_guest();
    app.put(&url)
        .acting_as(&owner)
        .json(status("enable", 2))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    app.get(BACKEND).with_cookies_from(&dormant).await.assert_status(401);
    app.get(ACCOUNT)
        .cookie("remember_web", &remembered)
        .await
        .assert_redirect_to(LOGIN);
    let renewed = login(&app, &user.email, "password", "renewed").await;
    renewed.assert_authenticated_as(&user);
    app.get(BACKEND).with_cookies_from(&renewed).await.assert_ok();
    Ok(())
}
