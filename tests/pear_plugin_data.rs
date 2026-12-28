use app::{plugins::data, seeders::pear};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const CATALOG: &str = r#"{
    "powers": [
        {"id":1,"parent_id":0,"code":"","name":"Inventory","type":"0","sort":3,"enable":1},
        {"id":3,"parent_id":"1","code":"example:inventory:read","name":"Inventory list",
         "type":"1","url":"/system/inventory/","sort":2,"enable":1}
    ],
    "roles":[{"code":"common","power_ids":[1,3]}]
}"#;

async fn apply(plugin: &str, menu: &str) -> laravel::Result<()> {
    let mut tx = db::begin().await?;
    data::install(&mut tx, plugin, menu).await?;
    tx.commit().await
}

#[laravel::test]
async fn menu_install_resolves_id_collisions_and_uninstalled_permissions_are_dormant(
    app: Application,
) -> laravel::Result<()> {
    let admin = app::testing::root_user().await.unwrap();
    apply("inventory", CATALOG).await?;
    let row = db::query!("SELECT id,parent_id FROM admin_power WHERE code='example:inventory:read'")
        .select_one()
        .await?
        .unwrap();
    let id = row.try_get::<i64>("id")?;
    let parent = row.try_get::<i64>("parent_id")?;
    assert_ne!(id, 3);
    assert_ne!(parent, 1);
    app.assert_database_has("admin_power", json!({"id":3,"code":"system:user:main"}))
        .await;
    app.assert_database_has("admin_power", json!({"id":parent,"name":"Inventory"}))
        .await;
    app.assert_database_has("admin_role_power", json!({"role_id":2,"power_id":id}))
        .await;
    let hidden = data::hidden_power_ids().await?;
    assert!(hidden.contains(&id) && hidden.contains(&parent));
    assert!(!hidden.contains(&1) && !hidden.contains(&3));
    assert!(!data::hidden_codes().await?.contains(&String::new()));

    let menu = app.get("/system/rights/menu").acting_as(&admin).await;
    menu.assert_ok();
    assert!(menu.text().contains("system:user:main"));
    assert!(!menu.text().contains("Inventory"));
    let powers = app.post("/system/power/data").acting_as(&admin).await;
    powers.assert_ok();
    assert!(!powers.text().contains("Inventory"));
    let tree = app.get("/system/role/getRolePower/2").acting_as(&admin).await;
    tree.assert_ok();
    assert!(!tree.text().contains("Inventory"));
    app.put("/system/role/saveRolePower")
        .acting_as(&admin)
        .form([("roleId", "2"), ("powerIds", "1,3")])
        .await
        .assert_json_path("success", true);
    app.assert_database_has("admin_role_power", json!({"role_id":2,"power_id":id}))
        .await;

    db::query!("DELETE FROM admin_role_power WHERE role_id=2 AND power_id={id}")
        .delete()
        .await?;
    app.put("/system/role/saveRolePower")
        .acting_as(&admin)
        .form([("roleId", "2".to_owned()), ("powerIds", format!("1,3,{id}"))])
        .await
        .assert_json_path("success", true);
    apply("inventory", CATALOG).await?;
    app.command("admin init").await.assert_successful();
    app.assert_database_missing("admin_role_power", json!({"role_id":2,"power_id":id}))
        .await;
    app.assert_database_has("admin_role_power", json!({"role_id":2,"power_id":parent}))
        .await;
    Ok(())
}

#[laravel::test]
async fn migration_adopts_existing_permissions_without_overwriting_edits_or_grants(
    app: Application,
) -> laravel::Result<()> {
    let id = db::query!(
        "INSERT INTO admin_power(name,code,parent_id,type,enable)
        VALUES ('Legacy title','example:inventory:read',1,'1',0) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    apply("inventory", CATALOG).await?;
    apply("inventory", CATALOG).await?;
    app.assert_database_has(
        "admin_power",
        json!({"id":id,"name":"Legacy title","enable":0,"parent_id":1}),
    )
    .await;
    app.assert_database_has("pear_plugin_powers", json!({"plugin_id":"inventory","power_id":id}))
        .await;
    app.assert_database_missing("admin_role_power", json!({"role_id":2,"power_id":id}))
        .await;
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_power WHERE code='example:inventory:read'")
            .scalar::<i64>()
            .await?,
        Some(1)
    );

    let mut tx = db::begin().await?;
    assert!(data::install(&mut tx, "another", CATALOG).await.is_err());
    tx.rollback().await?;
    let mut tx = db::begin().await?;
    assert!(
        data::install(
            &mut tx,
            "another",
            r#"{"manual":true,"powers":[{"code":"system:user:main"}]}"#
        )
        .await
        .is_err()
    );
    tx.rollback().await?;
    Ok(())
}

#[laravel::test]
async fn manual_bindings_survive_legacy_restore_and_checked_v2_transfer(app: Application) -> laravel::Result<()> {
    let manual = r#"{"manual":true,"powers":[{"code":"example:manual"}]}"#;
    apply("manual", manual).await?;
    app.assert_database_missing("admin_power", json!({"code":"example:manual"}))
        .await;
    let mut legacy: Value = serde_json::from_str(pear::INITIAL)?;
    legacy["powers"].as_array_mut().unwrap().push(json!({
        "id":98765,"parent_id":1, "name":"Manual","code":"example:manual","type":"1","enable":1
    }));
    let mut tx = db::begin().await?;
    pear::import(&mut tx, &legacy.to_string(), true).await?;
    tx.commit().await?;
    assert!(data::hidden_power_ids().await?.contains(&98765));
    app.assert_database_has("pear_plugin_powers", json!({"plugin_id":"manual","power_id":98765}))
        .await;

    db::query!("DELETE FROM pear_plugin_powers WHERE plugin_id='manual'")
        .delete()
        .await?;
    legacy["powers"].as_array_mut().unwrap().last_mut().unwrap()["code"] = json!("operator:renamed");
    let owner = json!({"plugin_id":"manual","permission_key":"code:example:manual","power_id":98765});
    legacy["plugin_powers"] = json!([owner]);
    let mut tx = db::begin().await?;
    pear::import(&mut tx, &legacy.to_string(), true).await?;
    tx.commit().await?;
    assert!(data::hidden_codes().await?.contains(&"operator:renamed".to_owned()));
    for invalid in [
        json!({}),
        json!([owner, owner]),
        json!([{"plugin_id":"bad/", "permission_key":"code:a","power_id":98765}]),
        json!([{"plugin_id":"other", "permission_key":"code:example:manual","power_id":98765}]),
        json!([{"plugin_id":"manual","permission_key":"group:unsafe","power_id":1}]),
        json!([{"plugin_id":"manual","permission_key":"code:system:user:main","power_id":98765}]),
    ] {
        legacy["plugin_powers"] = invalid;
        let mut tx = db::begin().await?;
        assert!(pear::import(&mut tx, &legacy.to_string(), true).await.is_err());
        tx.rollback().await?;
        app.assert_database_has("pear_plugin_powers", json!({"plugin_id":"manual","power_id":98765}))
            .await;
    }
    app.command("admin init --force").await.assert_successful();
    assert!(!data::hidden_power_ids().await?.contains(&98765));
    let admin = app::testing::root_user().await.unwrap();
    app.get("/system/rights/menu").acting_as(&admin).await.assert_ok();
    Ok(())
}
