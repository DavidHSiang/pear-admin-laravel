use app::models::User;
use laravel::db;
use laravel::testing::{TestResponse, prelude::*};
use serde_json::{Value, json};

const ACCESS: &str = "/system/user/access";

async fn login(app: &Application, username: &str, password: &str, challenge: &str) -> TestResponse {
    let response = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":[challenge,"demo"]}}))
        .form([("username", username), ("password", password), ("captcha", "demo")])
        .await;
    response.assert_ok().assert_json_path("success", true);
    response
}

fn change(action: &str, version: i64, access_version: i64, roles: &[i64]) -> Value {
    json!({
        "action":action, "roles":roles, "version":version, "access_version":access_version,
        "reason":"调整值班安排", "password":"123456"
    })
}

async fn role(code: &str, enabled: i64) -> laravel::Result<i64> {
    db::query!("INSERT INTO admin_role(name, code, enable) VALUES ({code}, {code}, {enabled})")
        .insert()
        .await?;
    Ok(db::query!("SELECT id FROM admin_role WHERE code={code}")
        .scalar::<i64>()
        .await?
        .unwrap())
}

async fn active(id: i64) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT user_id FROM pear_active_admins_v1 WHERE user_id={id}")
            .scalar::<i64>()
            .await?
            .is_some(),
    )
}

#[laravel::test]
async fn access_search_includes_frontend_accounts_but_hides_unverified_mail(app: Application) -> laravel::Result<()> {
    let owner = login(&app, "admin", "123456", "search").await;
    let first = User::factory().create().await?;
    let second = User::factory().unverified().create().await?;
    let id = second.id as i64;
    db::query!("UPDATE users SET name='pear-name-98', email='not-public@local.test' WHERE id={id}")
        .update()
        .await?;
    app.get(ACCESS)
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_see("用户访问权限");
    app.get(format!("{ACCESS}/data?state=front&q=pear-name-98"))
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_json_path("count", 1)
        .assert_json_path("items.0.account.id", id)
        .assert_json_path("items.0.account.email", Value::Null)
        .assert_json_path("items.0.account.access_version", 0)
        .assert_dont_see("not-public@local.test");
    app.get(format!("{ACCESS}/data?q=not-public"))
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_json_path("count", 0);
    let search = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("q", &first.email)
        .finish();
    app.get(format!("{ACCESS}/data?{search}"))
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_json_path("items.0.account.id", first.id);
    app.get(format!("{ACCESS}/data?state=admin"))
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_json_path("items.0.editable", false)
        .assert_json_path("items.0.self", true);
    Ok(())
}

#[laravel::test]
async fn access_grant_suspend_restore_and_revoke_preserve_one_identity(app: Application) -> laravel::Result<()> {
    let owner = login(&app, "admin", "123456", "grant").await;
    let user = User::factory().create().await?;
    let id = user.id as i64;
    let frontend = login(&app, &user.email, "password", "before-grant").await;
    db::query!("UPDATE users SET remember_token='test-only' WHERE id={id}")
        .update()
        .await?;
    let url = format!("{ACCESS}/{id}");
    let editor = role("access-editor", 1).await?;
    let operator = role("access-operator", 1).await?;
    assert!(!active(id).await?);
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("grant", 1, 0, &[editor]))
        .await
        .assert_ok()
        .assert_json_path("action", "grant");
    assert!(active(id).await?);
    assert_eq!(
        db::query!("SELECT count(*) FROM users WHERE id={id} AND remember_token IS NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    app.get("/system/rights/configs")
        .with_cookies_from(&frontend)
        .await
        .assert_status(403);
    let editor_session = login(&app, &user.email, "password", "after-grant").await;
    app.get("/system/rights/configs")
        .with_cookies_from(&editor_session)
        .await
        .assert_ok();
    let admin = db::query!("SELECT id FROM admin_user WHERE account_id={id} AND password_hash IS NULL AND is_root=0")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("grant", 1, 0, &[operator]))
        .await
        .assert_status(409);
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("grant", 1, 1, &[operator]))
        .await
        .assert_ok()
        .assert_json_path("action", "roles");
    app.get("/system/rights/configs")
        .with_cookies_from(&editor_session)
        .await
        .assert_status(403);
    assert_eq!(
        db::query!("SELECT role_id FROM admin_user_role WHERE user_id={admin}")
            .select_as::<i64>()
            .await?,
        vec![operator]
    );
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("disable", 1, 2, &[]))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    assert!(!active(id).await?);
    app.get(format!("{ACCESS}/data?state=disabled&q={id}"))
        .with_cookies_from(&owner)
        .await
        .assert_ok()
        .assert_json_path("items.0.account.version", 2)
        .assert_json_path("items.0.account.enabled", 0)
        .assert_json_path("items.0.roles.0", operator);
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("enable", 2, 2, &[]))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    assert!(active(id).await?);
    app.put(&url)
        .with_cookies_from(&owner)
        .json(change("revoke", 3, 2, &[]))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    assert!(!active(id).await?);
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_user_role WHERE user_id={admin}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT pear_enabled FROM users WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let log = app.get(format!("{ACCESS}/events/{id}")).with_cookies_from(&owner).await;
    log.assert_ok()
        .assert_json_path("events.0.action", "revoke")
        .assert_json_path("events.0.detail.before.roles.0", operator)
        .assert_json_path("events.0.detail.after.roles", json!([]))
        .assert_json_path("events.0.detail.reason", "调整值班安排")
        .assert_json_path("events.4.action", "grant")
        .assert_dont_see("123456")
        .assert_dont_see("password");
    assert_eq!(log.json()["events"].as_array().unwrap().len(), 5);
    Ok(())
}

#[laravel::test]
async fn access_rejects_wrong_password_self_changes_and_invalid_roles(app: Application) -> laravel::Result<()> {
    let owner = login(&app, "admin", "123456", "reject").await;
    let root = db::query!("SELECT account_id FROM admin_user WHERE is_root=1")
        .scalar::<i64>()
        .await?
        .unwrap();
    let id = User::factory().create().await?.id as i64;
    let enabled = role("assignable-role", 1).await?;
    let disabled = role("disabled-role", 0).await?;
    let mut body = change("grant", 1, 0, &[enabled]);
    body["password"] = json!("incorrect");
    app.put(format!("{ACCESS}/{id}"))
        .with_cookies_from(&owner)
        .json(body)
        .await
        .assert_status(403)
        .assert_json_path("success", false);
    app.put(format!("{ACCESS}/{root}"))
        .with_cookies_from(&owner)
        .json(change("disable", 1, 1, &[]))
        .await
        .assert_status(403);
    app.put(format!("{ACCESS}/{id}"))
        .with_cookies_from(&owner)
        .json(change("grant", 1, 0, &[enabled, disabled]))
        .await
        .assert_status(403);
    app.put(format!("{ACCESS}/{id}"))
        .with_cookies_from(&owner)
        .json(change("grant", 1, 0, &[]))
        .await
        .assert_status(422);
    assert!(active(root).await?);
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_user WHERE account_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM pear_access_events WHERE account_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn access_delegates_cannot_pass_on_authority_or_edit_higher_roles(app: Application) -> laravel::Result<()> {
    let owner = login(&app, "admin", "123456", "delegate-owner").await;
    let delegate = User::factory().create().await?;
    let target = User::factory().create().await?;
    let protected = User::factory().create().await?;
    let manager = role("access-delegate", 1).await?;
    let viewer = role("access-viewer", 1).await?;
    let higher = role("access-higher", 1).await?;
    for (role_id, code) in [
        (manager, "system:user:access:grant"),
        (manager, "system:user:main"),
        (viewer, "system:user:main"),
        (higher, "system:role:power"),
    ] {
        db::query!(
            "INSERT INTO admin_role_power(role_id,power_id) SELECT {role_id},id FROM admin_power WHERE code={code}"
        )
        .insert()
        .await?;
    }
    for (user, role_id) in [(&delegate, manager), (&protected, higher)] {
        app.put(format!("{ACCESS}/{}", user.id))
            .with_cookies_from(&owner)
            .json(change("grant", 1, 0, &[role_id]))
            .await
            .assert_ok()
            .assert_json_path("success", true);
    }
    let session = login(&app, &delegate.email, "password", "delegate").await;
    let data = app.get(format!("{ACCESS}/data")).with_cookies_from(&session).await;
    data.assert_ok();
    let catalog = &data.json()["catalog"]["roles"];
    assert_eq!(catalog[viewer.to_string()]["assignable"], true);
    assert_eq!(catalog[higher.to_string()]["assignable"], false);
    assert_eq!(catalog[manager.to_string()]["assignable"], false);
    for (id, mut body) in [
        (target.id, change("grant", 1, 0, &[higher])),
        (target.id, change("grant", 1, 0, &[manager])),
        (delegate.id, change("grant", 1, 1, &[viewer])),
        (protected.id, change("disable", 1, 1, &[])),
    ] {
        body["password"] = json!("password");
        app.put(format!("{ACCESS}/{id}"))
            .with_cookies_from(&session)
            .json(body)
            .await
            .assert_status(403);
    }
    let mut body = change("grant", 1, 0, &[viewer]);
    body["password"] = json!("password");
    app.put(format!("{ACCESS}/{}", target.id))
        .with_cookies_from(&session)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("success", true);
    let viewer_session = login(&app, &target.email, "password", "viewer").await;
    app.get(format!("{ACCESS}/events/{}", target.id))
        .with_cookies_from(&viewer_session)
        .await
        .assert_status(403);
    app.put(format!("{ACCESS}/{}", delegate.id))
        .with_cookies_from(&owner)
        .json(change("revoke", 1, 1, &[]))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    let stale = app.get(format!("{ACCESS}/data")).with_cookies_from(&session).await;
    assert!(matches!(stale.status().as_u16(), 302 | 401 | 403));
    Ok(())
}
