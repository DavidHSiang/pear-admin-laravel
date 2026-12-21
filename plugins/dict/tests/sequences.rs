use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn admin() -> Value {
    json!({"pear":{"user_id":1,"permissions":[]}})
}

async fn create(app: &Application, resource: &str, label: &str) {
    let prefix = format!("/system/dict/{resource}");
    let form = app.get("/system/dict/dictType/add").with_session(admin()).await;
    form.assert_ok();
    let html = form.text();
    let token = html
        .split_once("name=\"_token\" value=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let payload = match resource {
        "dictType" => json!({"_token":token,"typeCode":label,"typeName":label,"enable":"1"}),
        _ => json!({"_token":token,"typeCode":"test-sequence","dataLabel":label,"dataValue":label,"enable":"1"}),
    };
    app.post(format!("{prefix}/save"))
        .with_cookies_from(&form)
        .json(payload)
        .await
        .assert_ok()
        .assert_json_path("success", true);
}

async fn ids(app: &Application, resource: &str) -> Vec<i64> {
    let result = app
        .get(format!("/system/dict/{resource}/data?typeCode=test-sequence&limit=90"))
        .with_session(admin())
        .await;
    result.assert_ok();
    result.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r.get("id")
                .or_else(|| r.get("dataId"))
                .unwrap()
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}

async fn delete(app: &Application, resource: &str, id: i64) {
    app.delete(format!("/system/dict/{resource}/remove/{id}"))
        .with_session(admin())
        .await
        .assert_json_path("success", true);
}

#[laravel::test]
async fn dictionary_ids_use_the_highest_existing_row_and_serialize_concurrent_creates(app: Application) {
    for resource in ["dictType", "dictData"] {
        tokio::join!(
            create(&app, resource, "first"),
            create(&app, resource, "second"),
            create(&app, resource, "third")
        );
        assert_eq!(ids(&app, resource).await, [1, 2, 3]);
        delete(&app, resource, 2).await;
        create(&app, resource, "fourth").await;
        assert_eq!(ids(&app, resource).await, [1, 3, 4]);
        delete(&app, resource, 4).await;
        create(&app, resource, "replacement").await;
        assert_eq!(ids(&app, resource).await, [1, 3, 4]);
    }
}
