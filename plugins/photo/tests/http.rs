use laravel::{http::client::Attachment, testing::prelude::*};
use serde_json::Value;
fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
}

#[laravel::test]
async fn photo_upload_preview_and_removal(app: Application) {
    let upload = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach("file", Attachment::fake_image("pear-operations-preview.png", 4, 4))
        .await;
    upload
        .assert_ok()
        .assert_json(json!({"success":true,"code":0,"msg":"上传成功"}));
    let upload = upload.json();
    let src = upload["data"]["src"].as_str().unwrap();
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let id = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    app.post("/system/file/delete")
        .with_session(admin())
        .form([("id", id.to_string())])
        .await
        .assert_json_path("msg", "删除成功");
    app.get(src).await.assert_status(404);
    let cropped = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach(
            "file",
            Attachment::fake_image("crop.png", 4, 4)
                .named("1700000000000.jpg")
                .mime("image/png"),
        )
        .await;
    cropped.assert_ok().assert_json_path("msg", "上传成功");
    let cropped = cropped.json();
    let src = cropped["data"]["src"].as_str().unwrap();
    assert!(src.ends_with(".jpg"));
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap();
    assert_eq!(row["mime"], "image/png");
    app.post("/system/file/delete")
        .with_session(admin())
        .form([("id", row["id"].to_string())])
        .await
        .assert_json_path("success", true);
    let svg = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach(
            "file",
            Attachment::from_data(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle r="2"/></svg>"#.as_slice(),
                "pear-operations-vector.svg",
            ),
        )
        .await;
    svg.assert_ok().assert_json_path("msg", "上传成功");
    let svg = svg.json();
    let src = svg["data"]["src"].as_str().unwrap();
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/svg+xml")
        .assert_header_contains("content-security-policy", "sandbox");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let id = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    app.post("/system/file/batchRemove")
        .with_session(admin())
        .form([("ids[]", id.to_string())])
        .await
        .assert_json_path("msg", "删除成功");
    app.get(src).await.assert_status(404);
}

#[laravel::test]
async fn avatar_cropper_and_update_are_available_in_the_profile(app: Application) {
    app.get("/system/user/center")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("/system/user/profile");
    app.get("/system/user/profile")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("头像上传");
    let src = "/_uploads/photos/avatar.png";
    app.put("/system/user/updateAvatar")
        .with_session(admin())
        .json(json!({"avatar":{"src":src}}))
        .await
        .assert_json_path("success", true);
    app.get("/system/user/center")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see(src);
}

fn disabled() -> Application {
    app::testing::configure()
        .with_env("PEAR_DISABLED_PLUGINS", "photo")
        .create()
}

#[laravel::test(app = disabled)]
async fn disabled_uploads_have_no_routes_menu_or_avatar_editor(app: Application) {
    app.get("/system/user/center")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_dont_see("/system/user/profile");
    app.get("/system/rights/menu")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_dont_see("system:file:main");
    for path in ["/system/user/profile", "/system/file/", "/_uploads/photos/avatar.png"] {
        app.get(path).with_session(admin()).await.assert_not_found();
    }
    app.put("/system/user/updateAvatar")
        .with_session(admin())
        .json(json!({"avatar":{"src":"/_uploads/photos/avatar.png"}}))
        .await
        .assert_not_found();
}
