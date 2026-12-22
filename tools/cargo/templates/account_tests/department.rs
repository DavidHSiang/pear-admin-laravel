#[laravel::test]
async fn user_list_filters_by_department_and_account(app: Application) {
    app.get("/system/user/data?deptId=1")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_json(json!({"count":2,"data":[{"dept_name":"总公司"},{"dept_name":"总公司"}]}));
    app.get("/system/user/data?deptId=7&username=admin")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_json_path("count", 0);
}

#[laravel::test]
async fn department_permissions_protect_both_tree_and_forms(app: Application) {
    app.get("/system/dept/").await.assert_redirect();
    app.get("/system/dept/tree")
        .with_session(json!({"pear":{"user_id":3,"permissions":[]}}))
        .await
        .assert_forbidden();
    let reader = json!({"pear":{"user_id":2,"permissions":["system:dept:main"]}});
    app.get("/system/dept/tree")
        .with_session(reader.clone())
        .await
        .assert_ok();
    app.post("/system/dept/save")
        .with_session(reader)
        .json(json!({"deptName":"无权新增"}))
        .await
        .assert_json(json!({"success":false,"msg":"权限不足!"}));
    app.get("/system/rights/menu")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("system:dept:main");
    for path in ["/system/user/", "/system/user/add", "/system/user/edit/1"] {
        app.get(path)
            .with_session(admin())
            .await
            .assert_ok()
            .assert_see("/system/dept/tree");
    }
}

fn disabled() -> Application {
    app::testing::configure()
        .with_env("PEAR_DISABLED_PLUGINS", "dept")
        .create()
}

#[laravel::test(app = disabled)]
async fn disabling_departments_keeps_user_management_available(app: Application) {
    for path in ["/system/dept/", "/system/dept/tree"] {
        app.get(path).with_session(admin()).await.assert_not_found();
    }
    app.get("/system/rights/menu")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_dont_see("system:dept:main");
    for path in ["/system/user/", "/system/user/add", "/system/user/edit/1"] {
        app.get(path)
            .with_session(admin())
            .await
            .assert_ok()
            .assert_dont_see("/system/dept/tree")
            .assert_dont_see("deptId");
    }
    app.get("/system/user/data")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.dept_name");
}

#[laravel::test]
async fn force_import_restores_departments_and_user_assignments(app: Application) -> laravel::Result<()> {
    let name = format!("dept-test-{}", std::process::id());
    let file = format!("{name}.json");
    let path = laravel::config().app.storage_path("app/pear-data").join(&file);
    assert!(!path.try_exists()?);
    app.command_args(["admin", "export", "--name", &name])
        .await
        .assert_successful();
    let data: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    db::query!("UPDATE admin_user SET dept_id=NULL").update().await?;
    db::query!("DELETE FROM admin_dept").delete().await?;
    let result = app.command_args(["admin", "import", "--file", &file, "--force"]).await;
    std::fs::remove_file(path)?;
    result.assert_successful();
    assert_eq!(data["depts"].as_array().unwrap().len(), 5);
    for row in data["depts"].as_array().unwrap() {
        app.assert_database_has("admin_dept", json!({"id":row["id"], "dept_name":row["dept_name"]}))
            .await;
    }
    for user in data["users"].as_array().unwrap() {
        assert!(user["dept_id"].is_number());
        app.assert_database_has("admin_user", json!({"id":user["id"], "dept_id":user["dept_id"]}))
            .await;
    }
    Ok(())
}
