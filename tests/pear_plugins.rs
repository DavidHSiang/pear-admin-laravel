use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn admin() -> Value {
    json!({"pear":{"user_id":1,"permissions":[]}})
}

fn with_gifts() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "giftManager")
        .create()
}

fn with_pages() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "helloworld,replacePage")
        .create()
}

#[laravel::test]
async fn plugins_are_disabled_in_a_default_install(app: Application) {
    for path in ["/hello_world/", "/system/gift/"] {
        app.get(path).with_session(admin()).await.assert_not_found();
    }
}

#[laravel::test(app = with_pages)]
async fn both_public_pages_can_be_enabled_together(app: Application) {
    app.get("/hello_world/").await.assert_ok().assert_see("你好世界！");
    app.get("/").await.assert_ok().assert_see("主页被我替换了哈哈哈！");
}

#[laravel::test(app = with_gifts)]
async fn gift_management_supports_the_original_form_lifecycle(app: Application) {
    app.get("/system/gift/")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("激活码");
    app.get("/system/gift/add").with_session(admin()).await.assert_ok();
    app.post("/system/gift/save")
        .with_session(admin())
        .json(json!({"key":"QA-CODE","content":"示例礼品","enable":"wrong"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "参数 enable 错误");
    app.post("/system/gift/save")
        .with_session(admin())
        .json(json!({"key":"QA-CODE","content":"示例礼品","enable":"1"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "添加成功");
    let list = app.get("/system/gift/data?key=QA-CODE").with_session(admin()).await;
    list.assert_ok().assert_json_path("count", 1);
    let id = list.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("/system/gift/edit/{id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("QA-CODE");
    app.post("/system/gift/update")
        .with_session(admin())
        .json(json!({"id":id,"key":"QA-EDIT","content":"礼品","enable":"0"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "编辑成功");
    for (action, expected) in [("enable", 1), ("disable", 0)] {
        app.put(format!("/system/gift/{action}"))
            .with_session(admin())
            .json(json!({"id":id}))
            .await
            .assert_ok()
            .assert_json_path("success", true);
        app.get("/system/gift/data?key=QA-EDIT")
            .with_session(admin())
            .await
            .assert_json_path("data.0.enable", expected);
    }
    app.delete(format!("/system/gift/remove/{id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_json_path("msg", "删除成功");
    app.get("/system/gift/data?key=QA-EDIT")
        .with_session(admin())
        .await
        .assert_json_path("count", 0);
}
