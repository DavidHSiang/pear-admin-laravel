use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("PEAR_TEST_DEFAULTS", "true"),
            ("PEAR_PLUGINS", ""),
            ("PEAR_DISABLED_PLUGINS", ""),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

pub async fn root_user() -> laravel::Result<crate::models::User> {
    use crate::models::User;
    use laravel::db;
    assert!(
        laravel::config().app.env.as_str() == "testing",
        "Only available inside a test application"
    );
    if let Some(id) = db::query!("SELECT account_id FROM admin_user WHERE is_root=1 AND account_id IS NOT NULL")
        .scalar::<i64>()
        .await?
    {
        return User::find_or_fail(u64::try_from(id)?).await;
    }
    let user = User::factory().create().await?;
    let uid = i64::try_from(user.id)?;
    let now = crate::accounts::now();
    db::query!("UPDATE admin_user SET account_id={uid},granted_at={now},password_hash=NULL WHERE is_root=1")
        .update()
        .await?;
    Ok(user)
}

pub async fn grant_common_access(user: &crate::models::User) -> laravel::Result<()> {
    use laravel::db;
    assert_eq!(laravel::config().app.env.as_str(), "testing");
    let uid = i64::try_from(user.id)?;
    let name = format!("reader-{uid}");
    db::query!("INSERT INTO admin_user(username,realname,enable,account_id) VALUES({name},'Reader',1,{uid})")
        .insert()
        .await?;
    db::query!(
        "INSERT INTO admin_user_role(user_id,role_id) SELECT u.id,r.id FROM admin_user u
         JOIN admin_role r ON r.code='common' WHERE u.account_id={uid}"
    )
    .insert()
    .await?;
    Ok(())
}
