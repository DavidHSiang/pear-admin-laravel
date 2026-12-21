use laravel::testing::prelude::*;

fn enabled() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "helloworld")
        .create()
}

#[laravel::test]
async fn sample_page_is_disabled_by_default(app: Application) {
    app.get("/hello_world/").await.assert_not_found();
}

#[laravel::test(app = enabled)]
async fn sample_page_is_public_when_enabled(app: Application) {
    app.get("/hello_world/").await.assert_ok().assert_see("你好世界！");
}
