use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[laravel::test]
async fn account_and_department_changes_survive_refresh(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    app.post("/system/dept/save")
        .acting_as(&admin)
        .json(json!({
            "parentId":1,"deptName":"验收部门","sort":"3","status":"1","leader":"验收负责人"
        }))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"添加部门成功"}));
    let tree = app.get("/system/dept/tree").acting_as(&admin).await;
    let tree = tree.json();
    let dept_id = tree["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["dept_name"] == "验收部门")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    let account = json!({"username":"parity-worker","realName":"验收成员","password":"test-local-only","deptId":dept_id,"roleIds":"2"});
    app.post("/system/user/save")
        .acting_as(&admin)
        .json(&account)
        .await
        .assert_ok()
        .assert_json_path("success", true);
    app.post("/system/user/save")
        .acting_as(&admin)
        .json(&account)
        .await
        .assert_json_path("msg", "用户已经存在");
    let result = app
        .get("/system/user/data?username=parity-worker")
        .acting_as(&admin)
        .await;
    result.assert_json(json!({"count":1,"limit":10,"data":[{"username":"parity-worker","dept_name":"验收部门"}]}));
    let user_id = result.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("/system/user/edit/{user_id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("验收成员");

    app.put("/system/user/update")
        .acting_as(&admin)
        .json(json!({"userId":user_id,"username":"parity-worker","realName":"已编辑","deptId":dept_id,"roleIds":""}))
        .await
        .assert_json_path("success", false);
    let account_id = db::query!("SELECT account_id FROM admin_user WHERE id={user_id} AND password_hash IS NULL")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    app.assert_database_has("users", json!({"id":account_id,"name":"验收成员"}))
        .await;
    app.assert_database_has("admin_user_role", json!({"user_id":user_id,"role_id":2}))
        .await;
    let mut update = account;
    update.as_object_mut().unwrap().remove("password");
    update["userId"] = json!(user_id);
    update["realName"] = json!("已编辑");
    update["username"] = json!("changed-login");
    app.put("/system/user/update")
        .acting_as(&admin)
        .json(&update)
        .await
        .assert_json_path("success", false);
    update["username"] = json!("parity-worker");
    app.put("/system/user/update")
        .acting_as(&admin)
        .json(&update)
        .await
        .assert_json_path("success", true);
    for action in ["disable", "enable"] {
        app.put(format!("/system/user/{action}"))
            .acting_as(&admin)
            .json(json!({"userId":user_id}))
            .await
            .assert_json_path("success", false);
    }
    app.delete(format!("/system/user/remove/{user_id}"))
        .acting_as(&admin)
        .await
        .assert_json_path("success", false);
    app.delete("/system/dept/batchRemove")
        .acting_as(&admin)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("ids%5B%5D={dept_id}&ids%5B%5D=no"))
        .await
        .assert_json_path("msg", "参数提供错误");
    app.delete("/system/dept/batchRemove")
        .acting_as(&admin)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("ids%5B%5D={dept_id}"))
        .await
        .assert_json_path("msg", "删除部门成功");
    app.get("/system/user/data?username=parity-worker")
        .acting_as(&admin)
        .await
        .assert_json(json!({"count":1,"data":[{"dept_name":null,"realname":"已编辑","enable":1}]}));
}

#[laravel::test]
async fn legacy_crud_still_manages_unclaimed_profiles(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    db::query!("INSERT INTO admin_user(username,realname,enable) VALUES('unclaimed','旧账号',1)")
        .insert()
        .await
        .unwrap();
    let id = db::query!("SELECT id FROM admin_user WHERE username='unclaimed'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    db::query!("INSERT INTO admin_user_role(user_id,role_id) VALUES({id},2)")
        .insert()
        .await
        .unwrap();
    app.put("/system/user/update")
        .acting_as(&admin)
        .json(json!({"userId":id,"username":"legacy-worker","realName":"已编辑","roleIds":""}))
        .await
        .assert_json_path("msg", "更新成功");
    app.assert_database_missing("admin_user_role", json!({"user_id":id}))
        .await;
    for (action, enabled) in [("disable", 0), ("enable", 1)] {
        app.put(format!("/system/user/{action}"))
            .acting_as(&admin)
            .json(json!({"userId":id}))
            .await
            .assert_json_path("success", true);
        app.get("/system/user/data?username=legacy-worker")
            .acting_as(&admin)
            .await
            .assert_json(json!({"count":1,"data":[{"realname":"已编辑","enable":enabled}]}));
    }
    app.delete(format!("/system/user/remove/{id}"))
        .acting_as(&admin)
        .await
        .assert_json_path("success", true);
    app.get("/system/user/data?username=legacy-worker")
        .acting_as(&admin)
        .await
        .assert_json_path("count", 0);
}

#[laravel::test]
async fn grants_reflect_current_relationships_and_empty_selection(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    app.post("/system/role/save")
        .acting_as(&admin)
        .json(json!({
            "roleName":"验收角色","roleCode":"parity-role","sort":"1","enable":"1","details":"验收"
        }))
        .await
        .assert_ok()
        .assert_json_path("success", true);
    let response = app
        .get("/system/role/data?roleCode=parity-role")
        .acting_as(&admin)
        .await;
    response.assert_json_path("count", 1);
    let id = response.json()["data"][0]["id"].as_i64().unwrap();

    let save = app
        .put("/system/role/saveRolePower")
        .acting_as(&admin)
        .form([("roleId", id.to_string()), ("powerIds", "1,3".to_owned())])
        .await;
    save.assert_json_path("msg", "授权成功");
    let response = app
        .get(format!("/system/role/getRolePower/{id}"))
        .acting_as(&admin)
        .await;
    let json = response.json();
    let checked: Vec<&str> = json["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["checkArr"] == "1")
        .map(|p| p["powerId"].as_str().unwrap())
        .collect();
    assert_eq!(checked, vec!["1", "3"]);
    app.put("/system/role/saveRolePower")
        .acting_as(&admin)
        .form([("roleId", id.to_string()), ("powerIds", String::new())])
        .await
        .assert_json_path("success", true);
    let grants = db::query!("SELECT count(*) FROM admin_role_power WHERE role_id={id}")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(grants, Some(0));
}

const MEMBER: &str = "f06-member";
const ROLE: &str = "f06-member-role";
const TEST_PASSWORD: &str = "f06-test-only";

enum Change {
    Grant(&'static [i64]),
    Role(bool),
    Power(i64, bool),
}

#[laravel::test]
async fn roles_take_effect_immediately_and_frontend_sessions_cannot_gain_access(app: Application) {
    use Change::{Grant, Power, Role};

    let reference: Value = serde_json::from_str(include_str!("../docs/reference/relogin.json")).unwrap();
    assert_eq!(reference["commit"], "97eda740fee635740f145757a6ced9488f9e6174");
    let seed: Value = serde_json::from_str(include_str!("../resources/pear/seed.json")).unwrap();
    let powers = seed["powers"].as_array().unwrap();
    let power = |code: &str| powers.iter().find(|p| p["code"] == code).unwrap();
    assert_eq!(power("system:role:main")["parent_id"], "1");
    assert_eq!(power("system:role:main")["id"], 9);
    assert_eq!(power("system:role:add")["parent_id"], "9");
    assert_eq!(power("system:role:add")["id"], 27);

    let admin = login(&app, "admin", "123456", "admin").await;
    save_role(&app, &admin, ROLE)
        .await
        .assert_ok()
        .assert_json_path("success", true);
    let role = roles(&app, &admin, ROLE).await;
    assert_eq!(role["count"], 1);
    let id = role["data"][0]["id"].as_i64().unwrap();
    create_account(&app, &admin, MEMBER, &id.to_string()).await;
    grant(&app, &admin, id, &[1]).await;
    assert_eq!(reference["initial"], read_grants(&app, &admin, id, &[1], None).await);
    let mut member = login(&app, MEMBER, TEST_PASSWORD, "initial").await;
    let before = observe(&app, &admin, &member, MEMBER, "f06-before").await;
    assert_eq!(reference["before"], before);

    let full = &[1, 9, 27];
    let changes = [
        ("grant-page", Grant(&[1, 9])),
        ("grant-add", Grant(full)),
        ("revoke-add", Grant(&[1, 9])),
        ("revoke-page", Grant(&[1])),
        ("restore", Grant(full)),
        ("disable-role", Role(false)),
        ("enable-role", Role(true)),
        ("disable-add", Power(27, false)),
        ("enable-add", Power(27, true)),
        ("disable-page", Power(9, false)),
        ("enable-page", Power(9, true)),
    ];
    let steps = reference["steps"].as_array().unwrap();
    assert_eq!(steps.len(), changes.len());
    for (index, (label, change)) in changes.into_iter().enumerate() {
        let step = &steps[index];
        assert_eq!(step["change"], label);
        let (ids, disabled) = match change {
            Grant(ids) => {
                grant(&app, &admin, id, ids).await;
                (ids, None)
            }
            Role(enabled) => {
                toggle(&app, &admin, "role", id, enabled).await;
                let role = roles(&app, &admin, ROLE).await;
                assert_eq!(role["data"][0]["id"], id);
                assert_eq!(role["data"][0]["enable"], i64::from(enabled));
                (full.as_slice(), None)
            }
            Power(power, enabled) => {
                toggle(&app, &admin, "power", power, enabled).await;
                (full.as_slice(), (!enabled).then_some(power))
            }
        };
        let checked = read_grants(&app, &admin, id, ids, disabled).await;
        assert_eq!(step["checked"], checked, "{label}");
        // Menu and page checks now use live grants. The legacy role editor is owner-only.
        let mut expected = step["fresh"].clone();
        expected["success"] = json!(false);
        expected["message"] = json!("权限不足!");
        expected["writes"] = json!(0);
        let current_code = format!("f06-{index:02}-current");
        if matches!(label, "disable-role" | "enable-role") {
            assert_frontend_only(&app, &admin, &member, &current_code).await;
        } else {
            let current = observe(&app, &admin, &member, MEMBER, &current_code).await;
            assert_eq!(expected, current, "{label} current");
        }
        logout(&app, &member).await;
        member = login(&app, MEMBER, TEST_PASSWORD, label).await;
        let fresh_code = format!("f06-{index:02}-fresh");
        if label == "disable-role" {
            assert_frontend_only(&app, &admin, &member, &fresh_code).await;
        } else {
            let fresh = observe(&app, &admin, &member, MEMBER, &fresh_code).await;
            assert_eq!(expected, fresh, "{label} fresh");
        }
    }
    create_account(&app, &admin, "f06-none", "").await;
    let unassigned = login(&app, "f06-none", TEST_PASSWORD, "unassigned").await;
    let mut control = observe(&app, &admin, &admin, "admin", "f06-control-admin").await;
    let mut expected = reference["admin"].clone();
    let mut ids: Vec<i64> = powers.iter().filter_map(|p| p["id"].as_i64()).collect();
    for plugin in app::plugins::INSTALLED.iter().filter(|p| p.default_enabled) {
        if let Some(source) = plugin.menu {
            let menu: Value = serde_json::from_str(source).unwrap();
            ids.extend(
                menu["powers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|p| p["id"].as_i64()),
            );
        }
    }
    // The reference describes the original menu. Additional plugins can add their own entries.
    let original = reference["admin"]["roots"].as_array().unwrap();
    let actual = control["roots"].as_array_mut().unwrap();
    actual.retain(|root| original.iter().any(|r| r["id"] == root["id"]));
    for root in actual {
        let known = original.iter().find(|r| r["id"] == root["id"]).unwrap();
        root["children"]
            .as_array_mut()
            .unwrap()
            .retain(|id| known["children"].as_array().unwrap().contains(id));
    }
    let roots = expected["roots"].as_array_mut().unwrap();
    roots.retain(|root| ids.contains(&root["id"].as_i64().unwrap()));
    for root in roots {
        root["children"]
            .as_array_mut()
            .unwrap()
            .retain(|id| ids.contains(&id.as_i64().unwrap()));
    }
    assert_eq!(expected, control);
    assert_frontend_only(&app, &admin, &unassigned, "f06-control-none").await;
}

async fn assert_frontend_only(app: &Application, admin: &TestResponse, member: &TestResponse, code: &str) {
    for path in [
        "/system/user/center",
        "/system/rights/menu",
        "/system/role/",
        "/system/role/data",
    ] {
        app.get(path).with_cookies_from(member).await.assert_forbidden();
    }
    save_role(app, member, code)
        .await
        .assert_forbidden()
        .assert_json_path("success", false);
    assert_eq!(roles(app, admin, code).await["count"], 0);
}

async fn login(app: &Application, name: &str, password: &str, challenge: &str) -> TestResponse {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":[challenge, "demo"]}}))
        .form([("username", name), ("password", password), ("captcha", "demo")])
        .await;
    login.assert_ok().assert_json(json!({"success":true, "msg":"登录成功"}));
    login
}

async fn logout(app: &Application, member: &TestResponse) {
    let response = app.post("/system/passport/logout").with_cookies_from(member).await;
    response
        .assert_ok()
        .assert_json(json!({"success":true, "msg":"注销成功"}));
    app.get("/system/user/center")
        .with_cookies_from(&response)
        .await
        .assert_redirect();
}

async fn create_account(app: &Application, admin: &TestResponse, name: &str, roles: &str) {
    app.post("/system/user/save")
        .with_cookies_from(admin)
        .json(json!({"username":name,"password":TEST_PASSWORD,"roleIds":roles,"realName":"授权复验","deptId":"1"}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"增加成功"}));
}

async fn save_role(app: &Application, session: &TestResponse, code: &str) -> TestResponse {
    app.post("/system/role/save")
        .with_cookies_from(session)
        .json(json!({"roleName":code,"roleCode":code,"sort":"1","enable":"1","details":"授权复验"}))
        .await
}

async fn roles(app: &Application, admin: &TestResponse, code: &str) -> Value {
    let response = app
        .get(format!("/system/role/data?roleCode={code}"))
        .with_cookies_from(admin)
        .await;
    response.assert_ok().assert_json_path("code", 0);
    let data = response.json();
    let rows = data["data"].as_array().unwrap();
    assert_eq!(data["count"], rows.len());
    assert!(rows.iter().all(|r| r["code"] == code));
    data
}

async fn grant(app: &Application, admin: &TestResponse, id: i64, ids: &[i64]) {
    let powers = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    app.put("/system/role/saveRolePower")
        .with_cookies_from(admin)
        .form([("roleId", id.to_string()), ("powerIds", powers)])
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"授权成功"}));
}

async fn toggle(app: &Application, admin: &TestResponse, resource: &str, id: i64, enabled: bool) {
    let action = if enabled { "enable" } else { "disable" };
    let message = match (resource, enabled) {
        (_, false) => "禁用成功",
        ("role", true) => "启动成功",
        _ => "启用成功",
    };
    app.put(format!("/system/{resource}/{action}"))
        .with_cookies_from(admin)
        .json(json!({format!("{resource}Id"):id}))
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":message}));
}

async fn read_grants(app: &Application, admin: &TestResponse, id: i64, ids: &[i64], disabled: Option<i64>) -> Value {
    let tree = app
        .get(format!("/system/role/getRolePower/{id}"))
        .with_cookies_from(admin)
        .await;
    tree.assert_ok();
    let mut checked: Vec<i64> = tree.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["checkArr"] == "1")
        .map(|p| {
            let id = p["powerId"].as_str().unwrap().parse().unwrap();
            assert_eq!(p["enable"], i64::from(Some(id) != disabled));
            id
        })
        .collect();
    checked.sort_unstable();
    assert_eq!(checked, ids);
    json!(checked)
}

fn menu_roots(menu: &TestResponse) -> Value {
    if menu.status().as_u16() == 500 {
        menu.assert_status(500);
        return Value::Null;
    }
    menu.assert_ok();
    let roots: Vec<_> = menu
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|root| {
            let children: Vec<_> = root["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| &c["id"])
                .collect();
            json!({"id":root["id"],"children":children})
        })
        .collect();
    json!(roots)
}

async fn observe(app: &Application, admin: &TestResponse, session: &TestResponse, name: &str, code: &str) -> Value {
    let profile = app.get("/system/user/center").with_cookies_from(session).await;
    profile.assert_ok();
    assert!(profile.text().contains(&format!("value=\"{name}\"")));
    let menu = app.get("/system/rights/menu").with_cookies_from(session).await;
    let roots = menu_roots(&menu);
    let page = app.get("/system/role/").with_cookies_from(session).await;
    let add = if page.status().as_u16() == 403 {
        None
    } else {
        page.assert_ok().assert_see("role-table");
        Some(page.text().contains("lay-event=\"add\""))
    };
    let listing = app.get("/system/role/data").with_cookies_from(session).await;
    if listing.status().as_u16() != 403 {
        listing.assert_ok().assert_json_path("code", 0);
        assert!(!listing.json()["data"].as_array().unwrap().is_empty());
    }
    let save = save_role(app, session, code).await;
    save.assert_ok();
    let body = save.json();
    let success = body["success"].as_bool().unwrap();
    let writes = roles(app, admin, code).await["count"].as_u64().unwrap();
    assert_eq!(writes, u64::from(success), "{code}");
    assert_eq!(body["msg"], if success { "添加角色成功" } else { "权限不足!" });
    json!({"menu":menu.status().as_u16(),"roots":roots,"page":page.status().as_u16(),
           "listing":listing.status().as_u16(),"add":add,
           "save":save.status().as_u16(),"success":success,"message":body["msg"],"writes":writes})
}

#[laravel::test]
async fn personal_profile_uses_current_session_and_checks_old_password(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    let profile = app.get("/system/user/center").acting_as(&admin).await;
    profile.assert_ok().assert_see("admin");
    app.put("/system/user/updateInfo")
        .acting_as(&admin)
        .json(json!({"realName":"个人资料测试","details":"更新后可见"}))
        .await
        .assert_json_path("msg", "更新成功");
    app.get("/system/user/center")
        .acting_as(&admin)
        .await
        .assert_see("个人资料测试")
        .assert_see("更新后可见");
    app.put("/system/user/editPassword")
        .acting_as(&admin)
        .json(json!({"oldPassword":"invalid","newPassword":"new-value","confirmPassword":"mismatch"}))
        .await
        .assert_json_path("msg", "两次密码不一样");
    app.put("/system/user/editPassword")
        .acting_as(&admin)
        .json(json!({"oldPassword":"invalid","newPassword":"new-value","confirmPassword":"new-value"}))
        .await
        .assert_json_path("msg", "旧密码错误");
}
