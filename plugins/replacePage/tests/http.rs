use laravel::testing::prelude::*;

fn enabled() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "replacePage")
        .create()
}

#[laravel::test(app = enabled)]
async fn homepage_can_be_replaced_without_changing_login(app: Application) {
    app.get("/").await.assert_ok().assert_see("主页被我替换了哈哈哈！");
    app.get("/system/user/").await.assert_redirect();
}
