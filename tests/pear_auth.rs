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
    let changed = app
        .put(PASSWORD)
        .with_cookies_from(&original)
        .json(json!({"oldPassword":old, "newPassword":new, "confirmPassword":new}))
        .await;
    changed
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"更改成功"}));
    app.get(CENTER).with_cookies_from(&original).await.assert_redirect();
    sign_out(&app, &changed).await;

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
async fn legacy_route_cannot_disable_initial_owner(app: Application) {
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
        .assert_json_path("success", false);
    sign_out(&app, &login).await;
    let owner = sign_in(&app, "123456", "after-disable").await;
    owner.assert_json_path("success", true);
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
        .assert_cookie_present("remember_web");

    let menu = app.get("/system/rights/menu").with_cookies_from(&login).await;
    menu.assert_ok();
    assert!(menu.json().as_array().is_some_and(|menu| !menu.is_empty()));
    app.get("/system/rights/configs")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json_path("tab.max", 30);

    let remembered = login.cookie("remember_web").expect("remembered device");
    app.get("/")
        .cookie("remember_web", &remembered)
        .await
        .assert_ok()
        .assert_see("pear-admin");
    app.post("/system/passport/logout")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"注销成功"}))
        .assert_cookie_expired("remember_web");
    app.get("/").cookie("remember_web", &remembered).await.assert_redirect();
}

#[laravel::test]
async fn legacy_keys_never_authenticate_and_ordinary_users_are_forbidden(app: Application) {
    let forged = json!({"pear":{"user_id":1,"permissions":["*"]}});
    app.get("/system/user/")
        .with_session(forged.clone())
        .await
        .assert_redirect();
    app.put("/system/user/update")
        .with_session(forged)
        .json(json!({}))
        .await
        .assert_redirect();
    let ordinary = app::models::User::factory().create().await.unwrap();
    app.get("/system/rights/menu")
        .acting_as(&ordinary)
        .await
        .assert_forbidden();
    app.get("/account").acting_as(&ordinary).await.assert_ok();
}

#[laravel::test]
async fn login_failures_report_the_reason(app: Application) {
    let credentials = |name: &str, password: &str| {
        [
            ("username", name.to_string()),
            ("password", password.to_string()),
            ("captcha", "abcd".into()),
        ]
    };
    for (username, message) in [
        ("absent-fixture-user", "用户名或密码错误"),
        ("admin", "用户名或密码错误"),
    ] {
        app.post(LOGIN)
            .with_session(json!({"pear":{"challenge":[username,"abcd"]}}))
            .form(credentials(username, "wrong-fixture-password"))
            .await
            .assert_json_path("msg", message);
    }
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
    let owner = sign_in(&app, "123456", "fixture-owner").await;
    owner.assert_json_path("success", true);
    for (name, label, roles) in [("test", "测试", "2"), ("wind", "风", "")] {
        app.post("/system/user/save")
            .with_cookies_from(&owner)
            .json(json!({"username":name,"realName":label,"roleIds":roles,"password":"fixture-only"}))
            .await
            .assert_json_path("success", true);
    }
    for name in ["admin", "test", "wind"] {
        let password = if name == "admin" { "123456" } else { "fixture-only" };
        let res = app
            .post(LOGIN)
            .with_session(json!({"pear":{"challenge":[name,"demo"]}}))
            .form([("username", name), ("password", password), ("captcha", "demo")])
            .await;
        res.assert_ok().assert_json_path("success", true);
        let configs = app.get("/system/rights/configs").with_cookies_from(&res).await;
        if name == "wind" {
            configs.assert_forbidden();
        } else {
            configs.assert_ok().assert_json_path("tab.max", 30);
        }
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
