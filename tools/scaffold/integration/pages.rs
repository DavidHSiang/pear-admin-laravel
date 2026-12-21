use laravel::testing::prelude::*;

fn with_pages() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "helloworld,replacePage")
        .create()
}

#[laravel::test(app = with_pages)]
async fn both_public_pages_can_be_enabled_together(app: Application) {
    app.get("/hello_world/").await.assert_ok().assert_see("你好世界！");
    app.get("/").await.assert_ok().assert_see("主页被我替换了哈哈哈！");
}
