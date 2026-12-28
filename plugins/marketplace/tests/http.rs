use laravel::{db, testing::prelude::*};

const PATH: &str = "/system/marketplace/";
const PRIVATE: &str = "https://private.example.org/custom/index.html";
const LEGACY: &str = "http://127.0.0.1:18082/marketplace/index.html";
const LOCAL: &str = "/marketplace/index.html";

fn configured(admin: &str, shared: &str) -> Application {
    app::testing::configure()
        .with_env("PEAR_ADMIN_MARKETPLACE_URL", admin)
        .with_env("PEAR_MARKETPLACE_URL", shared)
        .create()
}

fn private() -> Application {
    configured(PRIVATE, LEGACY)
}

fn shared() -> Application {
    configured("", LEGACY)
}

fn local() -> Application {
    configured("local", PRIVATE)
}

fn defaults() -> Application {
    configured("", "")
}

fn invalid() -> Application {
    configured("https://user@private.example.org/index.html", PRIVATE)
}

async fn assert_destination(app: &Application, base: &str) {
    let reader = app::models::User::factory().create().await.unwrap();
    app::testing::grant_common_access(&reader).await.unwrap();
    app.get(PATH).acting_as(&reader).await.assert_forbidden();
    db::query!(
        "INSERT INTO admin_role_power(role_id,power_id)
                SELECT 2,id FROM admin_power WHERE code='system:marketplace:main'"
    )
    .insert()
    .await
    .unwrap();
    let driver = &laravel::config().database.default;
    app.get(format!("{PATH}?db=other&embed=0&token=discard"))
        .acting_as(&reader)
        .await
        .assert_status(302)
        .assert_redirect_to(format!("{base}?db={driver}&embed=1"))
        .assert_header("cache-control", "no-store")
        .assert_header("referrer-policy", "no-referrer");
}

#[laravel::test(app = private)]
async fn marketplace_requires_permission_and_uses_the_project_database(app: Application) {
    app.get(PATH)
        .await
        .assert_redirect_to("/system/passport/login?next=%2Fsystem%2Fmarketplace%2F");
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/rights/menu")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(PATH);
    let driver = &laravel::config().database.default;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_redirect_to(format!("{PRIVATE}?db={driver}&embed=1"));
    assert_destination(&app, PRIVATE).await;
}

#[laravel::test(app = shared)]
async fn marketplace_honors_the_legacy_shared_url(app: Application) {
    assert_destination(&app, LEGACY).await;
}

#[laravel::test(app = local)]
async fn marketplace_can_roll_back_independently(app: Application) {
    assert_destination(&app, LOCAL).await;
}

#[laravel::test(app = defaults)]
async fn marketplace_uses_the_host_build_default_or_local_site(app: Application) {
    let base = option_env!("PEAR_DEFAULT_MARKETPLACE_URL")
        .filter(|url| !url.is_empty())
        .unwrap_or(LOCAL);
    assert_destination(&app, base).await;
}

#[laravel::test(app = invalid)]
async fn marketplace_invalid_override_never_redirects_to_another_site(app: Application) {
    app.get(PATH)
        .acting_as(&app::testing::root_user().await.unwrap())
        .await
        .assert_status(500)
        .assert_header_missing("location");
}
