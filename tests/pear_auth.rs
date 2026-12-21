use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const LOGIN: &str = "/system/passport/login";
const CAPTCHA: &str = "/system/passport/getCaptcha";
const CENTER: &str = "/system/user/center";
const PASSWORD: &str = "/system/user/editPassword";

#[laravel::test]
async fn password_change_requires_new_credentials_and_preserves_profile(app: Application) {
    let id = laravel::db::query!("SELECT id FROM admin_user WHERE username='admin'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    let old = "123456";
    let new = "f08-test-only";
    let login = sign_in(&app, old, "before-update").await;
    login
        .assert_json_path("success", true)
        .assert_session_has("pear.user_id", id);
    app.get(CENTER)
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_see_html(r#"value="admin" type="text" readonly name="username""#);
    app.put("/system/user/updateInfo")
        .with_cookies_from(&login)
        .json(json!({"realName":"个人资料测试", "details":"更新后可见"}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"更新成功"}));
    assert_profile(&app, &login).await;
    app.get(PASSWORD)
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_see("oldPassword");
    for (current, confirm, error) in [(old, "mismatch", "两次密码不一样"), ("wrong", new, "旧密码错误")] {
        app.put(PASSWORD)
            .with_cookies_from(&login)
            .json(json!({"oldPassword":current, "newPassword":new, "confirmPassword":confirm}))
            .await
            .assert_ok()
            .assert_json(json!({"success":false,"msg":error}));
    }
    sign_out(&app, &login).await;

    let original = sign_in(&app, old, "after-rejections").await;
    original
        .assert_json(json!({"success":true,"msg":"登录成功"}))
        .assert_session_has("pear.user_id", id);
    app.put(PASSWORD)
        .with_cookies_from(&original)
        .json(json!({"oldPassword":old, "newPassword":new, "confirmPassword":new}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"更改成功"}));
    sign_out(&app, &original).await;

    let rejected = sign_in(&app, old, "previous-password").await;
    rejected.assert_json(json!({"success":false,"msg":"用户名或密码错误"}));
    assert_guest(&app, &rejected).await;
    let renewed = sign_in(&app, new, "new-password").await;
    renewed
        .assert_json(json!({"success":true,"msg":"登录成功"}))
        .assert_session_has("pear.user_id", id);
    assert_profile(&app, &renewed).await;
}

async fn sign_in(app: &Application, password: &str, challenge: &str) -> TestResponse {
    let response = app
        .post(LOGIN)
        .with_session(json!({"pear":{"challenge":[challenge,"demo"]}}))
        .form([("username", "admin"), ("password", password), ("captcha", "demo")])
        .await;
    response.assert_ok();
    response
}

async fn assert_profile(app: &Application, login: &TestResponse) {
    app.get(CENTER)
        .with_cookies_from(login)
        .await
        .assert_ok()
        .assert_see_html(r#"value="admin" type="text" readonly name="username""#)
        .assert_see("个人资料测试")
        .assert_see("更新后可见");
}

async fn sign_out(app: &Application, login: &TestResponse) {
    let logout = app.post("/system/passport/logout").with_cookies_from(login).await;
    logout.assert_ok().assert_json(json!({"success":true,"msg":"注销成功"}));
    assert_guest(app, &logout).await;
}

async fn assert_guest(app: &Application, response: &TestResponse) {
    response
        .assert_session_missing("pear.user_id")
        .assert_session_missing("pear.permissions");
    app.get(CENTER)
        .with_cookies_from(response)
        .await
        .assert_redirect_to("/system/passport/login?next=%2Fsystem%2Fuser%2Fcenter");
}

#[laravel::test]
async fn disabled_account_cannot_start_a_new_session(app: Application) {
    let login = sign_in(&app, "123456", "before-disable").await;
    login.assert_json_path("success", true);
    let id = laravel::db::query!("SELECT id FROM admin_user WHERE username='admin'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    app.put("/system/user/disable")
        .with_cookies_from(&login)
        .json(json!({"userId":id}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"禁用成功"}));
    sign_out(&app, &login).await;
    let denied = sign_in(&app, "123456", "after-disable").await;
    denied.assert_json(json!({"success":false,"msg":"用户被暂停使用"}));
    assert_guest(&app, &denied).await;
}

#[laravel::test]
async fn refreshing_the_captcha_replaces_the_old_challenge(app: Application) {
    // Zero is outside the generated alphabet, so a random replacement cannot match.
    let image = app
        .get(CAPTCHA)
        .with_session(json!({"pear":{"challenge":["previous","0000"]}}))
        .await;
    image
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_session_where("pear.challenge", |(id, code): (String, String)| {
            !id.is_empty() && id != "previous" && code.len() == 4 && code != "0000"
        });
    let form = [("username", "admin"), ("password", "123456"), ("captcha", "0000")];
    let denied = app.post(LOGIN).with_cookies_from(&image).form(form).await;
    denied
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"验证码错误"}))
        .assert_session_missing("pear.challenge");
    assert_guest(&app, &denied).await;
    let replay = app.post(LOGIN).with_cookies_from(&denied).form(form).await;
    replay
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"参数错误"}));
    assert_guest(&app, &replay).await;
}

#[laravel::test]
async fn guest_redirect_and_single_use_challenges(app: Application) {
    app.get("/").await.assert_redirect_to("/system/passport/login?next=%2F");
    app.post(LOGIN)
        .form([("username", "admin"), ("password", "123456")])
        .await
        .assert_json_path("msg", "参数错误");
    let first = app.get(CAPTCHA).await;
    first.assert_ok().assert_header("content-type", "image/png");

    let wrong = app
        .post(LOGIN)
        .with_cookies_from(&first)
        .form([("username", "admin"), ("password", "123456"), ("captcha", "invalid")])
        .await;
    wrong
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"验证码错误"}));
    app.post(LOGIN)
        .with_cookies_from(&wrong)
        .form([("username", "admin"), ("password", "123456"), ("captcha", "invalid")])
        .await
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"参数错误"}));
}

#[laravel::test]
async fn public_seed_can_sign_in_and_revoke_its_remembered_device(app: Application) {
    let login = app
        .post(LOGIN)
        .with_session(json!({"pear":{"challenge":["remember-check","demo"]}}))
        .form([
            ("username", "admin"),
            ("password", "123456"),
            ("captcha", "DeMo"),
            ("remember-me", "on"),
        ])
        .await;
    login
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"登录成功"}))
        .assert_cookie_present("pear_remember");

    let menu = app.get("/system/rights/menu").with_cookies_from(&login).await;
    menu.assert_ok();
    assert!(menu.json().as_array().is_some_and(|menu| !menu.is_empty()));
    app.get("/system/rights/configs")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json_path("tab.max", 30);

    let remembered = login.cookie("pear_remember").expect("remembered device");
    app.get("/")
        .cookie("pear_remember", &remembered)
        .await
        .assert_ok()
        .assert_see("pear-admin");
    app.post("/system/passport/logout")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"注销成功"}))
        .assert_cookie_expired("pear_remember");
    app.get("/")
        .cookie("pear_remember", &remembered)
        .await
        .assert_redirect();
}

#[laravel::test]
async fn restricted_users_receive_the_original_permission_responses(app: Application) {
    let restricted = json!({"pear":{"user_id":2,"permissions":[]}});
    app.get("/system/user/")
        .with_session(restricted.clone())
        .await
        .assert_status(403);
    app.put("/system/user/update")
        .with_session(restricted.clone())
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json(json!({"success":false,"msg":"权限不足!"}));
    app.get("/system/rights/menu")
        .with_session(json!({"pear":{"user_id":3,"permissions":[]}}))
        .await
        .assert_status(500);
}

#[laravel::test]
async fn login_failures_and_operation_audit_are_visible_in_the_log_tables(app: Application) {
    let credentials = |name: &str, password: &str| {
        [
            ("username", name.to_string()),
            ("password", password.to_string()),
            ("captcha", "abcd".into()),
        ]
    };
    for (username, message) in [("absent-fixture-user", "不存在的用户"), ("admin", "用户名或密码错误")] {
        app.post(LOGIN)
            .with_session(json!({"pear":{"challenge":[username,"abcd"]}}))
            .form(credentials(username, "wrong-fixture-password"))
            .await
            .assert_json_path("msg", message);
    }
    let admin = json!({"pear":{"user_id":1,"permissions":[]}});
    app.get("/system/log/loginLog")
        .with_session(admin.clone())
        .await
        .assert_json(json!({"data":[{"desc":"admin", "url":LOGIN,"success":false}]}));
    app.put("/system/user/update")
        .with_session(json!({"pear":{"user_id":2,"permissions":[]}}))
        .json(json!({"userId":42, "password":"private-test-input"}))
        .await
        .assert_json_path("msg", "权限不足!");
    let audit = app.get("/system/log/operateLog").with_session(admin).await;
    audit.assert_json(json!({"data":[{"url":"/system/user/update","success":false}]}));
    let rows = audit.json();
    let desc = rows["data"][0]["desc"].as_str().unwrap();
    assert!(desc.contains("已隐藏") && !desc.contains("private-test-input"));
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "runs only from tools/reference/parity_authenticated.py in a disposable database"]
async fn prepare_authenticated_browser_fixture() {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = std::path::PathBuf::from(std::env::var("PEAR_PARITY_RUN").expect("disposable browser fixture"));
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pear-authenticated-")
    );
    let db = url::Url::parse(&std::env::var("DATABASE_URL").unwrap()).unwrap();
    assert_eq!(db.host_str(), Some("127.0.0.1"));
    assert_eq!(db.path(), "/pear_browser_parity");
    assert_eq!(std::env::var("APP_ENV").unwrap(), "testing");
    assert_eq!(std::env::var("SESSION_COOKIE").unwrap(), "pear_visual_fixture");
    let app = app::create();
    let mut sessions = serde_json::Map::new();
    for (name, id) in [("admin", 1i64), ("test", 2), ("wind", 3)] {
        let rights: Vec<String> = app.scope(async || {
            laravel::db::query!("SELECT p.code FROM admin_user_role ur JOIN admin_role r ON r.id=ur.role_id JOIN admin_role_power rp ON rp.role_id=r.id JOIN admin_power p ON p.id=rp.power_id WHERE ur.user_id={id} AND r.enable=1 AND p.enable=1 AND p.code IS NOT NULL")
                .select().await.unwrap().iter().map(|row| row.try_get("code").unwrap()).collect()
        }).await;
        let res = app
            .get("/system/rights/configs")
            .with_session(json!({"pear":{"user_id":id,"permissions":rights}}))
            .await;
        res.assert_ok().assert_json_path("tab.max", 30);
        let raw = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap())
            .find_map(|s| s.split(';').next()?.strip_prefix("pear_visual_fixture="))
            .unwrap();
        sessions.insert(name.to_string(), json!({"name":"pear_visual_fixture","value":raw}));
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join("rust-session-fixture.json"))
        .unwrap();
    f.write_all(serde_json::to_string(&sessions).unwrap().as_bytes())
        .unwrap();
}

#[laravel::test]
async fn simultaneous_submissions_can_consume_a_challenge_only_once(app: Application) {
    let attempt = || {
        app.post(LOGIN)
            .with_session(json!({"pear":{"challenge":["same-challenge","xyza"]}}))
            .form([("username", "admin"), ("password", "123456"), ("captcha", "xyza")])
    };
    let (a, b) = tokio::join!(async { attempt().await }, async { attempt().await });
    let messages = [
        a.json()["msg"].as_str().unwrap().to_owned(),
        b.json()["msg"].as_str().unwrap().to_owned(),
    ];
    assert!(messages.iter().any(|s| s == "登录成功"));
    assert!(messages.iter().any(|s| s == "参数错误"));
}

fn browser_session_app() -> Application {
    app::testing::configure()
        .with_env("SESSION_EXPIRE_ON_CLOSE", "true")
        .with_env("SESSION_COOKIE", "pear_browser_session")
        .create()
}

#[laravel::test(app = browser_session_app)]
async fn unchecked_remember_keeps_only_the_current_browser_session(app: Application) {
    let login = sign_in(&app, "123456", "browser-session").await;
    login
        .assert_json(json!({"success":true,"msg":"登录成功"}))
        .assert_cookie_expired("pear_remember");
    let session = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|cookie| cookie.starts_with("pear_browser_session="))
        .expect("login must issue a session cookie")
        .to_ascii_lowercase();
    assert!(!session.contains("expires=") && !session.contains("max-age="));

    app.get("/")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_see("pear-admin");
    app.get(LOGIN)
        .with_cookies_from(&login)
        .await
        .assert_status(302)
        .assert_redirect_to("/");
    app.get("/").await.assert_redirect_to("/system/passport/login?next=%2F");
}
