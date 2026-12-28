use laravel::testing::prelude::*;

fn enabled() -> Application {
    app::testing::configure().with_env("PEAR_PLUGINS", "realip").create()
}

async fn recorded_address(app: &Application, peer: [u8; 4]) -> String {
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/user/add")
        .with_ip(peer)
        .header("x-forwarded-for", "203.0.113.41")
        .acting_as(&admin)
        .await
        .assert_ok();
    let rows = app.get("/system/log/operateLog").acting_as(&admin).await.json();
    rows["data"][0]["ip"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn forwarding_is_ignored_by_default(app: Application) {
    assert_eq!(recorded_address(&app, [127, 0, 0, 1]).await, "127.0.0.1");
}

#[laravel::test(app = enabled)]
async fn only_trusted_proxies_can_set_the_audit_address(app: Application) {
    assert_eq!(recorded_address(&app, [127, 0, 0, 1]).await, "203.0.113.41");
    assert_eq!(recorded_address(&app, [192, 0, 2, 17]).await, "192.0.2.17");
}
