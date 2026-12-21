use laravel::testing::prelude::*;

fn with_proxy() -> Application {
    app::testing::configure().with_env("PEAR_PLUGINS", "realip").create()
}

#[laravel::test(app = with_proxy)]
async fn enabling_proxy_support_registers_the_address_resolver(_app: Application) {
    let proxy = app::plugins::active().find(|p| p.id == "realip").unwrap();
    assert!(proxy.hooks.trust_loopback);
    assert!(proxy.hooks.client_ip.is_some());
}
