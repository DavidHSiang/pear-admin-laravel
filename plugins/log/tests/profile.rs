use laravel::{db, testing::prelude::*};

fn disabled() -> Application {
    app::testing::configure()
        .with_env("PEAR_DISABLED_PLUGINS", "log")
        .create()
}

#[laravel::test(app = disabled)]
async fn disabled_logging_hides_the_menu_and_profile_panel_and_stops_recording(app: Application) {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":["disabled-log","demo"]}}))
        .form([("username", "admin"), ("password", "123456"), ("captcha", "demo")])
        .await;
    login.assert_json_path("success", true);
    app.get("/system/dept/").with_cookies_from(&login).await.assert_ok();
    app.get("/system/log/")
        .with_cookies_from(&login)
        .await
        .assert_not_found();
    app.get("/system/rights/menu")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_dont_see("system:log:main");
    app.get("/system/user/center")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_dont_see("登录记录");
    app.assert_database_count("admin_admin_log", 0).await;
}

#[laravel::test]
async fn enabled_logging_provides_a_profile_panel_and_login_records(app: Application) {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":["enabled-log","demo"]}}))
        .form([("username", "admin"), ("password", "123456"), ("captcha", "demo")])
        .await;
    login.assert_json_path("success", true);
    app.get("/system/user/center")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_see("登录记录")
        .assert_see("/system/passport/login");
    app.get("/system/log/loginLog")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json(json!({"data":[{"url":"/system/passport/login","success":true}]}));
}

#[laravel::test]
async fn profile_lists_only_the_current_users_legacy_and_current_logins(app: Application) -> laravel::Result<()> {
    let admin = app::testing::root_user().await.unwrap();
    db::query!(
        "INSERT INTO admin_admin_log(uid,url,create_time) VALUES
         (1,'/passport/login','2020-04-11'),
         (1,'/system/passport/login','2020-04-12'),
         (2,'/passport/login','2020-04-13'),
         (2,'/system/passport/login','2020-04-14'),
         (1,'/system/dept/','2020-04-15')"
    )
    .insert()
    .await?;
    app.get("/system/user/center")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see_in_order(&["/system/passport/login", "2020-04-12", "/passport/login", "2020-04-11"])
        .assert_dont_see("2020-04-13")
        .assert_dont_see("2020-04-14")
        .assert_dont_see("2020-04-15");
    Ok(())
}
