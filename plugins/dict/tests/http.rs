use laravel::testing::prelude::*;
use serde_json::Value;

fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
}

#[laravel::test]
async fn dictionary_forms_crud_and_batch_rollback(app: Application) {
    let form = app.get("/system/dict/dictType/add").with_session(admin()).await;
    form.assert_ok().assert_see("字典增加");
    let form_html = form.text();
    let token = form_html
        .split_once("name=\"_token\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let mut payload = json!({"typeName":"验收字典","typeCode":"ops_mode","enable":"1","description":"测试"});
    app.post("/system/dict/dictType/save")
        .with_cookies_from(&form)
        .json(&payload)
        .await
        .assert_json(json!({"success":false,"msg":"非法请求"}));
    payload["_token"] = json!(token);
    app.post("/system/dict/dictType/save")
        .with_cookies_from(&form)
        .json(&payload)
        .await
        .assert_ok()
        .assert_json_path("msg", "增加成功");
    let types = app
        .get("/system/dict/dictType/data?typeName=%E9%AA%8C%E6%94%B6%E5%AD%97%E5%85%B8&limit=5&page=1")
        .with_session(admin())
        .await;
    types.assert_json(json!({"data":[{"typeName":"验收字典","enable":"1"}],"count":1,"limit":5}));
    let types = types.json();
    let id = types["data"][0]["id"].as_str().unwrap();
    app.get(format!("/system/dict/dictType/edit?dictTypeId={id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("ops_mode");
    payload["id"] = json!(id);
    payload["description"] = json!("更新说明");
    app.put("/system/dict/dictType/update")
        .with_session(admin())
        .json(&payload)
        .await
        .assert_json_path("msg", "更新成功");
    app.get(format!("/system/dict/dictType/edit?dictTypeId={id}"))
        .with_session(admin())
        .await
        .assert_see("更新说明");
    app.put("/system/dict/dictType/disable")
        .with_session(admin())
        .json(json!({"id":id}))
        .await
        .assert_json_path("msg", "禁用成功");
    app.post("/system/dict/dictData/save")
        .with_session(admin())
        .json(json!({"dataLabel":"排班","dataValue":"scheduled","enable":"1","typeCode":"ops_mode"}))
        .await
        .assert_json_path("msg", "增加成功");
    let data = app
        .get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await;
    data.assert_json(json!({"count":1,"data":[{"dataLabel":"排班","dataValue":"scheduled"}]}));
    let data = data.json();
    let data_id = data["data"][0]["dataId"].as_str().unwrap();
    app.get(format!("/system/dict/dictData/edit?dataId={data_id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("排班");
    app.put("/system/dict/dictData/update")
        .with_session(admin())
        .json(json!({"dataId":data_id,"dataLabel":"轮班","dataValue":"rotation","typeCode":"ops_mode","enable":"0"}))
        .await
        .assert_json_path("msg", "更新成功");
    app.put("/system/dict/dictData/enable")
        .with_session(admin())
        .json(json!({"dataId":data_id}))
        .await
        .assert_json_path("msg", "启动成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json(json!({"data":[{"dataLabel":"轮班","dataValue":"rotation","enable":"1"}]}));
    app.delete("/system/dict/dictData/batchRemoveDictData")
        .with_session(admin())
        .form([("ids[]", data_id), ("ids[]", "99999999")])
        .await
        .assert_json_path("success", false);
    app.delete(format!("/system/dict/dictType/remove/{id}"))
        .with_session(admin())
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json_path("count", 1);
    app.delete("/system/dict/dictData/batchRemoveDictData")
        .with_session(admin())
        .form([("ids[]", data_id)])
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json_path("count", 0);
}
