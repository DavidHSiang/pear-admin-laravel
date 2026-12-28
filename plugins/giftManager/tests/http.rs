use laravel::testing::prelude::*;

fn with_gifts() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "giftManager")
        .create()
}

#[laravel::test]
async fn disabled_gift_routes_do_not_answer_options(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/gift/").acting_as(&admin).await.assert_not_found();
    app.request(laravel::http::Method::OPTIONS, "/system/gift/")
        .await
        .assert_not_found();
}

#[laravel::test(app = with_gifts)]
async fn gift_management_supports_the_original_form_lifecycle(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/gift/")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("激活码");
    app.get("/system/gift/add").acting_as(&admin).await.assert_ok();
    app.post("/system/gift/save")
        .acting_as(&admin)
        .json(json!({"key":"QA-CODE","content":"示例礼品","enable":"wrong"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "参数 enable 错误");
    app.post("/system/gift/save")
        .acting_as(&admin)
        .json(json!({"key":"QA-CODE","content":"示例礼品","enable":"1"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "添加成功");
    let list = app.get("/system/gift/data?key=QA-CODE").acting_as(&admin).await;
    list.assert_ok().assert_json_path("count", 1);
    let id = list.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("/system/gift/edit/{id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("QA-CODE");
    app.post("/system/gift/update")
        .acting_as(&admin)
        .json(json!({"id":id,"key":"QA-EDIT","content":"礼品","enable":"0"}))
        .await
        .assert_ok()
        .assert_json_path("msg", "编辑成功");
    for (action, expected) in [("enable", 1), ("disable", 0)] {
        app.put(format!("/system/gift/{action}"))
            .acting_as(&admin)
            .json(json!({"id":id}))
            .await
            .assert_ok()
            .assert_json_path("success", true);
        app.get("/system/gift/data?key=QA-EDIT")
            .acting_as(&admin)
            .await
            .assert_json_path("data.0.enable", expected);
    }
    app.delete(format!("/system/gift/remove/{id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("msg", "删除成功");
    app.get("/system/gift/data?key=QA-EDIT")
        .acting_as(&admin)
        .await
        .assert_json_path("count", 0);
}
