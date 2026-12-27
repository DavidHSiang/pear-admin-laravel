use laravel::db::Transaction;

// Existing deployments may have allocated the starter's IDs to custom menus.
// Resolve by permission code and let the database allocate IDs on upgrade.
pub async fn ensure_permissions(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let collision = tx
        .query(
            "SELECT p.id FROM admin_power p LEFT JOIN pear_plugin_powers owner ON owner.power_id=p.id
         WHERE (p.code LIKE 'system:theme:%' OR p.url LIKE '/system/theme/%' OR p.url='/system/theme')
         AND (owner.power_id IS NOT NULL OR p.code IS NULL OR NOT (
             (p.code='system:theme:main' AND p.type='1' AND p.url='/system/theme/' AND p.parent_id=1)
             OR (p.code IN ('system:theme:preview','system:theme:install','system:theme:apply','system:theme:remove')
                 AND p.type='2' AND COALESCE(p.url,'')='' AND p.parent_id IN
                    (SELECT id FROM admin_power WHERE code='system:theme:main'))
         ) OR p.parent_id IS NULL OR p.type IS NULL OR (p.code='system:theme:main' AND p.url IS NULL))
         LIMIT 1",
        )
        .scalar::<i64>()
        .await?;
    let reserved = tx
        .query(
            "SELECT permission_key FROM pear_plugin_powers
        WHERE permission_key LIKE 'code:system:theme:%' LIMIT 1",
        )
        .select_one()
        .await?;
    let duplicates = tx
        .query(
            "SELECT code FROM admin_power WHERE code LIKE 'system:theme:%'
        GROUP BY code HAVING COUNT(*) > 1 LIMIT 1",
        )
        .select_one()
        .await?;
    if collision.is_some() || reserved.is_some() || duplicates.is_some() {
        return Err(laravel::Error::new(
            422,
            std::io::Error::other("系统主题路由或权限已被占用，请先核对并迁移旧插件菜单和授权"),
        ));
    }
    let menu = "SELECT id FROM admin_power WHERE code='system:theme:main' ORDER BY id LIMIT 1";
    if tx.query(menu).scalar::<i64>().await?.is_none() {
        tx.query("INSERT INTO admin_power (name, type, code, url, open_type, parent_id, icon, sort, enable)
            VALUES ('主题管理','1','system:theme:main','/system/theme/','_iframe',1,'layui-icon layui-icon-theme',15,1)")
            .statement().await?;
    }
    let parent = tx
        .query(menu)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    for (position, (key, name)) in [
        ("preview", "预览主题"),
        ("install", "安装主题"),
        ("apply", "应用主题"),
        ("remove", "卸载主题"),
    ]
    .into_iter()
    .enumerate()
    {
        let sort = position as i64 + 1;
        let code = format!("system:theme:{key}");
        if laravel::db::query!(tx, "SELECT id FROM admin_power WHERE code={code} LIMIT 1")
            .scalar::<i64>()
            .await?
            .is_none()
        {
            laravel::db::query!(
                tx,
                "INSERT INTO admin_power (name, type, code, url, open_type, parent_id, icon, sort, enable)
                VALUES ({name},'2',{code},'','',{parent},'',{sort},1)"
            )
            .statement()
            .await?;
        }
    }
    Ok(())
}
