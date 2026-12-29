use laravel::db::Transaction;

// New projects use the seed IDs. Upgrades and older backups may already use those IDs for custom entries.
pub async fn ensure_permissions(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let conflict = tx
        .query(
            "SELECT p.id FROM admin_power p LEFT JOIN pear_plugin_powers owner ON owner.power_id=p.id
             WHERE (p.code IN ('system:plugin:main','system:plugin:manage')
                OR p.url LIKE '/system/plugins/%' OR p.url='/system/plugins')
             AND (owner.power_id IS NOT NULL OR p.code IS NULL OR p.parent_id IS NULL OR p.type IS NULL OR NOT (
                 (p.code='system:plugin:main' AND p.type='1' AND COALESCE(p.url,'')='/system/plugins/' AND p.parent_id=1)
                 OR (p.code='system:plugin:manage' AND p.type='2' AND COALESCE(p.url,'')='' AND p.parent_id IN
                     (SELECT id FROM admin_power WHERE code='system:plugin:main'))
             )) LIMIT 1",
        )
        .select_one()
        .await?;
    let reserved = tx
        .query(
            "SELECT permission_key FROM pear_plugin_powers
             WHERE permission_key IN ('code:system:plugin:main','code:system:plugin:manage') LIMIT 1",
        )
        .select_one()
        .await?;
    let duplicates = tx
        .query(
            "SELECT code FROM admin_power WHERE code IN ('system:plugin:main','system:plugin:manage')
             GROUP BY code HAVING COUNT(*) > 1 LIMIT 1",
        )
        .select_one()
        .await?;
    if conflict.is_some() || reserved.is_some() || duplicates.is_some() {
        return Err(laravel::Error::new(
            422,
            std::io::Error::other("插件管理路由或权限已被占用，请核对原有菜单和授权"),
        ));
    }
    let menu = "SELECT id FROM admin_power WHERE code='system:plugin:main'";
    if tx.query(menu).select_one().await?.is_none() {
        tx.query(
            "INSERT INTO admin_power (name, type, code, url, open_type, parent_id, icon, sort, enable)
             VALUES ('插件','1','system:plugin:main','/system/plugins/','_iframe',1,'layui-icon layui-icon-component',5,1)",
        )
        .statement()
        .await?;
    }
    if tx
        .query("SELECT id FROM admin_power WHERE code='system:plugin:manage'")
        .select_one()
        .await?
        .is_none()
    {
        tx.query(
            "INSERT INTO admin_power (name, type, code, url, open_type, parent_id, icon, sort, enable)
             SELECT '管理插件','2','system:plugin:manage','','',id,'',1,1 FROM admin_power WHERE code='system:plugin:main'",
        )
        .statement()
        .await?;
    }
    Ok(())
}
