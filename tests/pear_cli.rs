use std::fs;

use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn default_app() -> Application {
    app::testing::configure().with_env("PEAR_PLUGINS", "").create()
}

fn gift_app() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "giftManager,helloworld")
        .create()
}

struct PrivateExport {
    file: String,
    path: std::path::PathBuf,
}

async fn export(app: &Application, prefix: &str) -> laravel::Result<PrivateExport> {
    let name = format!("{prefix}-{}", std::process::id());
    let file = format!("{name}.json");
    let path = laravel::config().app.storage_path("app/pear-data").join(&file);
    assert!(!path.try_exists()?);
    let backup = PrivateExport { file, path };
    app.command_args(["admin", "export", "--name", &name])
        .await
        .assert_successful()
        .assert_output_contains(&backup.file);
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&backup.path)?.permissions()) & 0o777,
        0o600
    );
    Ok(backup)
}

impl Drop for PrivateExport {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path)
            && !std::thread::panicking()
        {
            panic!("failed to remove test export: {error}");
        }
    }
}

#[laravel::test(app = default_app)]
async fn backups_roundtrip_and_failed_force_restores_preserve_data(app: Application) -> laravel::Result<()> {
    app.command("admin init")
        .await
        .assert_successful()
        .assert_output_contains("部门0, 权限0, 角色0, 用户0");
    let PrivateExport { file, path } = &export(&app, "cli-test").await?;
    let original = fs::read(path)?;
    let data: Value = serde_json::from_slice(&original)?;
    assert_eq!(data["users"].as_array().unwrap().len(), 3);
    assert!(
        data["users"][0]["password_hash"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert_eq!(data["roles"][0]["create_time"].as_str().unwrap().len(), 19);
    assert!(data["roles"][0]["power_ids"].is_array());
    assert!(data["users"][0]["role_ids"].is_array());

    let role_count = db::query!("SELECT count(*) FROM admin_user_role")
        .scalar::<i64>()
        .await?;
    let power_count = db::query!("SELECT count(*) FROM admin_role_power")
        .scalar::<i64>()
        .await?;
    let id = db::query!("INSERT INTO admin_dept (dept_name) VALUES ('恢复事务校验') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();
    let mut broken = data.clone();
    broken["users"][0]["create_at"] = json!("wrong-date");
    fs::write(path, serde_json::to_vec(&broken)?)?;
    app.command_args(["admin", "import", "--file", file, "--force"])
        .await
        .assert_failed();
    assert_eq!(
        db::query!("SELECT dept_name FROM admin_dept WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("恢复事务校验")
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_role_power")
            .scalar::<i64>()
            .await?,
        power_count
    );

    fs::write(path, original)?;
    app.command_args(["admin", "import", "--file", file, "--force"])
        .await
        .assert_successful()
        .assert_output_contains("部门5, 权限31, 角色2, 用户3");
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_user_role")
            .scalar::<i64>()
            .await?,
        role_count
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_role_power")
            .scalar::<i64>()
            .await?,
        power_count
    );
    assert_eq!(
        db::query!("SELECT dept_name FROM admin_dept WHERE id={id}")
            .scalar::<String>()
            .await?,
        None
    );
    Ok(())
}

const MEMBER: &str = "f11-reader";
const TEST_PASSWORD: &str = "f11-test-only";

#[laravel::test(app = default_app)]
async fn restricted_login_survives_rollback_and_recovers_after_force_import(app: Application) -> laravel::Result<()> {
    app.command("admin init")
        .await
        .assert_successful()
        .assert_output_contains("部门0, 权限0, 角色0, 用户0");
    app.command("admin init --force")
        .await
        .assert_successful()
        .assert_output_contains("部门5, 权限31, 角色2, 用户3");
    let role = db::query!("SELECT id FROM admin_role WHERE code='common'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let admin = login(&app, "admin", "123456", "create-member").await;
    app.put("/system/role/saveRolePower")
        .with_cookies_from(&admin)
        .form([("roleId", role.to_string()), ("powerIds", "1,9".into())])
        .await
        .assert_json(json!({"success":true,"msg":"授权成功"}));
    app.post("/system/user/save")
        .with_cookies_from(&admin)
        .json(
            json!({"username":MEMBER,"password":TEST_PASSWORD,"roleIds":role.to_string(),
                     "realName":"回导验证","deptId":"1"}),
        )
        .await
        .assert_json_path("success", true);
    logout(&app, &admin).await;
    let id = db::query!("SELECT id FROM admin_user WHERE username={MEMBER}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let menu = check_access(&app, id, role, "before-export", true).await?;

    let PrivateExport { file, path } = &export(&app, "cli-relogin").await?;
    let original = fs::read(path)?;
    let mut data: Value = serde_json::from_slice(&original)?;
    let exported = data["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == role)
        .unwrap();
    assert_eq!(exported["power_ids"], json!([1, 9]));
    let member = data["users"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|u| u["username"] == MEMBER)
        .unwrap();
    assert_eq!(member["id"], id);
    assert_eq!(member["role_ids"], json!([role]));
    app.command_args(["admin", "import", "--file", file])
        .await
        .assert_successful()
        .assert_output_contains("部门0, 权限0, 角色0, 用户0");

    member["create_at"] = json!("wrong-date");
    fs::write(path, serde_json::to_vec(&data)?)?;
    let restore = ["admin", "import", "--file", file, "--force"];
    app.command_args(restore).await.assert_failed();
    assert_eq!(check_access(&app, id, role, "after-rollback", true).await?, menu);

    let admin = login(&app, "admin", "123456", "remove-grants").await;
    app.put("/system/user/update")
        .with_cookies_from(&admin)
        .json(json!({"username":MEMBER,"userId":id,"realName":"回导验证","deptId":"1","roleIds":""}))
        .await
        .assert_json_path("success", true);
    app.put("/system/role/saveRolePower")
        .with_cookies_from(&admin)
        .form([("roleId", role.to_string()), ("powerIds", "1".into())])
        .await
        .assert_json_path("success", true);
    logout(&app, &admin).await;
    check_access(&app, id, role, "after-removal", false).await?;

    fs::write(path, original)?;
    app.command_args(restore)
        .await
        .assert_successful()
        .assert_output_contains("部门5, 权限31, 角色2, 用户4");
    assert_eq!(check_access(&app, id, role, "after-restore", true).await?, menu);
    Ok(())
}

async fn login(app: &Application, username: &str, password: &str, challenge: &str) -> TestResponse {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":[challenge,"demo"]}}))
        .form([("username", username), ("password", password), ("captcha", "demo")])
        .await;
    login.assert_ok().assert_json(json!({"success":true,"msg":"登录成功"}));
    login
}

async fn logout(app: &Application, login: &TestResponse) {
    app.post("/system/passport/logout")
        .with_cookies_from(login)
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"注销成功"}))
        .assert_session_missing("pear.user_id");
}

async fn check_access(
    app: &Application,
    id: i64,
    role: i64,
    challenge: &str,
    can_read: bool,
) -> laravel::Result<Option<Value>> {
    let roles = db::query!(
        "SELECT to_jsonb(ARRAY(SELECT role_id FROM admin_user_role WHERE user_id=u.id ORDER BY role_id))
                           FROM admin_user u WHERE username={MEMBER} AND id={id}"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    let powers = db::query!(
        "SELECT to_jsonb(ARRAY(SELECT power_id FROM admin_role_power WHERE role_id={role} ORDER BY power_id))"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    let login = login(app, MEMBER, TEST_PASSWORD, challenge).await;
    login.assert_session_has("pear.user_id", id);
    let menu = app.get("/system/rights/menu").with_cookies_from(&login).await;
    let page = app.get("/system/role/").with_cookies_from(&login).await;
    if can_read {
        assert_eq!(roles, json!([role]));
        assert_eq!(powers, json!([1, 9]));
        login.assert_session_where("pear.permissions", |mut codes: Vec<String>| {
            codes.sort();
            codes == ["", "system:role:main"]
        });
        menu.assert_ok()
            .assert_json_path("0.children.0.code", "system:role:main");
        page.assert_ok();
    } else {
        assert_eq!(roles, json!([]));
        assert_eq!(powers, json!([1]));
        login.assert_session_has("pear.permissions", json!([]));
        menu.assert_status(500);
        page.assert_status(403);
    }
    app.post("/system/role/save")
        .with_cookies_from(&login)
        .json(json!({"roleName":challenge,"roleCode":challenge,"sort":"1","enable":"1"}))
        .await
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"权限不足!"}));
    app.assert_database_missing("admin_role", json!({"code":challenge}))
        .await;
    logout(app, &login).await;
    Ok(can_read.then(|| menu.json()))
}

#[laravel::test(app = default_app)]
async fn default_auth_report_includes_enabled_routes(app: Application) {
    app.command("check auth")
        .await
        .assert_successful()
        .assert_output_contains("/system/user/update")
        .assert_output_contains("system:role:power")
        .assert_output_missing("/system/gift/")
        .assert_output_missing("/hello_world/");
    app.command("gift init").await.assert_failed();
}

#[laravel::test(app = gift_app)]
async fn plugin_commands_follow_configuration_and_initialize_idempotently(app: Application) -> laravel::Result<()> {
    app.command("check auth")
        .await
        .assert_successful()
        .assert_output_contains("/system/gift/")
        .assert_output_contains("/hello_world/");
    // nextval survives test rollbacks. Model a fresh installation inside this transaction.
    db::query!("ALTER SEQUENCE admin_gift_id_seq RESTART WITH 1")
        .statement()
        .await?;
    for _ in 0..2 {
        app.command("gift init")
            .await
            .assert_successful()
            .assert_output_contains("存入兑换码管理页面数据");
    }
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_power WHERE code LIKE 'system:gift:%'")
            .scalar::<i64>()
            .await?,
        Some(4)
    );
    assert_eq!(db::query!("SELECT count(*) FROM admin_power p JOIN admin_power parent ON parent.id=p.parent_id WHERE parent.code='system:gift:main'").scalar::<i64>().await?, Some(3));
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_gift").scalar::<i64>().await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT key FROM admin_gift WHERE id=0 AND enable=1 AND used=0")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("myTestCode")
    );
    assert_eq!(
        db::query!("INSERT INTO admin_gift (key) VALUES ('after-init') RETURNING id")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    // A deleted code leaves a gap. Reinitializing must not reuse its ID.
    db::query!("DELETE FROM admin_gift WHERE key='after-init'")
        .statement()
        .await?;
    app.command("gift init").await.assert_successful();
    assert_eq!(
        db::query!("INSERT INTO admin_gift (key) VALUES ('after-reinit') RETURNING id")
            .scalar::<i64>()
            .await?,
        Some(3)
    );
    Ok(())
}
