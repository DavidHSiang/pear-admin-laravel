use laravel::{db, testing::prelude::*};
fn gift_app() -> Application {
    app::testing::configure()
        .with_env("PEAR_PLUGINS", "giftManager")
        .create()
}

#[laravel::test(app = gift_app)]
async fn reinitializing_uses_owned_menu_and_renamed_permissions(app: Application) -> laravel::Result<()> {
    app.command("gift init").await.assert_successful();
    for row in db::query!("SELECT id, code FROM admin_power WHERE code LIKE 'system:gift:%'")
        .select()
        .await?
    {
        let id: i64 = row.try_get("id")?;
        let renamed = format!("custom:{}", row.try_get::<String>("code")?);
        db::query!("UPDATE admin_power SET code={renamed} WHERE id={id}")
            .update()
            .await?;
    }
    app.command("gift init").await.assert_successful();
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_power WHERE code LIKE 'system:gift:%'")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    db::query!("DELETE FROM admin_power WHERE code='custom:system:gift:edit'")
        .delete()
        .await?;
    app.command("gift init").await.assert_successful();
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM admin_power p
             JOIN pear_plugin_powers o ON o.power_id=p.id
             JOIN admin_power parent ON parent.id=p.parent_id
             WHERE o.plugin_id='giftManager' AND parent.code='custom:system:gift:main'
               AND p.code IN ('custom:system:gift:add','custom:system:gift:remove','system:gift:edit')"
        )
        .scalar::<i64>()
        .await?,
        Some(3)
    );
    Ok(())
}

#[laravel::test(app = gift_app)]
async fn plugin_commands_follow_configuration_and_initialize_idempotently(app: Application) -> laravel::Result<()> {
    app.command("check auth")
        .await
        .assert_successful()
        .assert_output_contains("/system/gift/");
    for _ in 0..2 {
        app.command("gift init")
            .await
            .assert_successful()
            .assert_output_contains("存入兑换码管理页面数据");
    }
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_power WHERE code LIKE 'system:gift:%'")
            .scalar::<i64>()
            .await?,
        Some(4)
    );
    assert_eq!(db::query!("SELECT count(*) FROM admin_power p JOIN admin_power parent ON parent.id=p.parent_id WHERE parent.code='system:gift:main'").scalar::<i64>().await?, Some(3));
    assert_eq!(
        db::query!("SELECT count(*) FROM admin_gift").scalar::<i64>().await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT `key` FROM admin_gift WHERE id=0 AND enable=1 AND used=0")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("myTestCode")
    );
    db::query!("INSERT INTO admin_gift (`key`) VALUES ('after-init')")
        .insert()
        .await?;
    // InnoDB keeps allocated auto-increment values across test transaction rollbacks.
    let allocated = db::query!("SELECT id FROM admin_gift WHERE `key`='after-init'")
        .scalar::<i64>()
        .await?
        .expect("new gift");
    assert!(allocated > 1);
    if !app::portable::mysql() {
        assert_eq!(allocated, 2);
    }
    // A deleted code leaves a gap. Reinitializing must not reuse its ID.
    db::query!("DELETE FROM admin_gift WHERE `key`='after-init'")
        .statement()
        .await?;
    app.command("gift init").await.assert_successful();
    db::query!("INSERT INTO admin_gift (`key`) VALUES ('after-reinit')")
        .insert()
        .await?;
    assert_eq!(
        db::query!("SELECT id FROM admin_gift WHERE `key`='after-reinit'")
            .scalar::<i64>()
            .await?,
        Some(allocated + 1)
    );
    Ok(())
}
