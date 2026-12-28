#[laravel::test]
async fn user_list_filters_by_department_and_account(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    db::query!("INSERT INTO admin_user(username,realname,enable,dept_id) VALUES('branch-reader','分部成员',1,7)")
        .insert()
        .await
        .unwrap();
    app.get("/system/user/data?deptId=1")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json(json!({"count":1,"data":[{"username":"admin","dept_name":"总公司"}]}));
    app.get("/system/user/data?deptId=7&username=branch-reader")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json(json!({"count":1,"data":[{"username":"branch-reader"}]}));
    app.get("/system/user/data?deptId=7&username=admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("count", 0);
}

#[laravel::test]
async fn department_permissions_protect_both_tree_and_forms(app: Application) {
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/dept/").await.assert_redirect();
    let reader = app::models::User::factory().create().await.unwrap();
    app.get("/system/dept/tree").acting_as(&reader).await.assert_forbidden();
    app::testing::grant_common_access(&reader).await.unwrap();
    app.get("/system/dept/tree").acting_as(&reader).await.assert_ok();
    app.post("/system/dept/save")
        .acting_as(&reader)
        .json(json!({"deptName":"无权新增"}))
        .await
        .assert_json(json!({"success":false,"msg":"权限不足!"}));
    app.get("/system/rights/menu")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("system:dept:main");
    for path in ["/system/user/", "/system/user/add", "/system/user/edit/1"] {
        app.get(path)
            .acting_as(&admin)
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
    let admin = app::testing::root_user().await.unwrap();
    for path in ["/system/dept/", "/system/dept/tree"] {
        app.get(path).acting_as(&admin).await.assert_not_found();
    }
    app.get("/system/rights/menu")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_dont_see("system:dept:main");
    for path in ["/system/user/", "/system/user/add", "/system/user/edit/1"] {
        app.get(path)
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_dont_see("/system/dept/tree")
            .assert_dont_see("deptId");
    }
    app.get("/system/user/data")
        .acting_as(&admin)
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
