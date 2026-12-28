use laravel::testing::prelude::*;

async fn create(app: &Application, admin: &app::models::User, resource: &str, label: &str) {
    let prefix = format!("/system/dict/{resource}");
    let form = app.get("/system/dict/dictType/add").acting_as(admin).await;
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
        .acting_as(admin)
        .with_cookies_from(&form)
        .json(payload)
        .await
        .assert_ok()
        .assert_json_path("success", true);
}

async fn ids(app: &Application, admin: &app::models::User, resource: &str) -> Vec<i64> {
    let result = app
        .get(format!("/system/dict/{resource}/data?typeCode=test-sequence&limit=90"))
        .acting_as(admin)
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

async fn delete(app: &Application, admin: &app::models::User, resource: &str, id: i64) {
    app.delete(format!("/system/dict/{resource}/remove/{id}"))
        .acting_as(admin)
        .await
        .assert_json_path("success", true);
}

#[laravel::test]
async fn dictionary_ids_use_the_highest_existing_row_and_serialize_concurrent_creates(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    for resource in ["dictType", "dictData"] {
        tokio::join!(
            create(&app, &admin, resource, "first"),
            create(&app, &admin, resource, "second"),
            create(&app, &admin, resource, "third")
        );
        assert_eq!(ids(&app, &admin, resource).await, [1, 2, 3]);
        delete(&app, &admin, resource, 2).await;
        create(&app, &admin, resource, "fourth").await;
        assert_eq!(ids(&app, &admin, resource).await, [1, 3, 4]);
        delete(&app, &admin, resource, 4).await;
        create(&app, &admin, resource, "replacement").await;
        assert_eq!(ids(&app, &admin, resource).await, [1, 3, 4]);
    }
}
