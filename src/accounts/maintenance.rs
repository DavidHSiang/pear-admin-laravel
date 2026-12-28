use laravel::{
    crypt,
    db::{self, Transaction},
    prelude::*,
};
use serde_json::{Value, json};

pub async fn ensure_menu(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.query("SELECT permission_key FROM pear_plugin_powers WHERE permission_key='code:system:user:access:grant'").select_one().await?.is_some()
        || tx.query("SELECT id FROM admin_power WHERE (url='/system/user/access' OR code='system:user:access:grant') AND (COALESCE(url,'')<>'/system/user/access' OR COALESCE(code,'')<>'system:user:access:grant')").select_one().await?.is_some(){
        return Err(laravel::Error::new(409,std::io::Error::other("账号与后台访问菜单已被占用")));
    }
    if tx
        .query("SELECT id FROM admin_power WHERE code='system:user:access:grant'")
        .scalar::<i64>()
        .await?
        .is_none()
    {
        tx.query("INSERT INTO admin_power (name,type,code,url,open_type,parent_id,icon,sort,enable)
           VALUES ('账号与后台访问','1','system:user:access:grant','/system/user/access','_iframe',1,'layui-icon layui-icon-user',2,1)").statement().await?;
    }
    Ok(())
}

// A restored admin ID or a matching address is insufficient to prove a link to a local user.
pub async fn stamp(data: &mut Value) -> laravel::Result<()> {
    let mut links = vec![];
    for row in db::query!(
        "SELECT id,username,account_id,is_root,granted_at FROM admin_user WHERE account_id IS NOT NULL OR is_root=1"
    )
    .select()
    .await?
    {
        let id = row.try_get::<i64>("id")?;
        let username = row.try_get::<String>("username")?;
        let uid = row.try_get::<Option<i64>>("account_id")?;
        let marker = if let Some(uid) = uid {
            let token = super::pear_auth::random_string()?;
            db::query!("UPDATE users SET pear_link_key={token} WHERE id={uid} AND pear_link_key IS NULL")
                .update()
                .await?;
            db::query!("SELECT pear_link_key FROM users WHERE id={uid}")
                .scalar::<String>()
                .await?
                .or_abort(409)?
        } else {
            String::new()
        };
        links.push((
            id,
            username,
            uid,
            marker,
            row.try_get::<i64>("is_root")?,
            row.try_get::<i64>("granted_at")?,
        ));
    }
    data["pear_account_links"] = json!(crypt::encrypt_string(&serde_json::to_string(&links)?)?);
    Ok(())
}

type Link = (i64, String, Option<i64>, String, i64, i64);

pub async fn restore(tx: &mut Transaction<'_>, source: Option<&str>, force: bool) -> laravel::Result<()> {
    ensure_menu(tx).await?;
    if force {
        tx.query("UPDATE users SET pear_version=pear_version+1,remember_token=NULL")
            .statement()
            .await?;
    }
    let data = source.map(serde_json::from_str::<Value>).transpose()?;
    if let Some(seal) = data.as_ref().and_then(|v| v["pear_account_links"].as_str()) {
        let links: Vec<Link> = serde_json::from_str(&crypt::decrypt_string(seal)?)?;
        for (id, name, uid, marker, root, at) in links {
            if let Some(uid) = uid
                && db::query!(tx, "SELECT id FROM users WHERE id={uid} AND pear_link_key={marker}")
                    .scalar::<i64>()
                    .await?
                    .is_none()
            {
                return Err(laravel::Error::new(
                    409,
                    std::io::Error::other("请先恢复同一站点的统一账号备份"),
                ));
            }
            if !force
                && db::query!(tx, "SELECT id FROM admin_user WHERE id={id} AND account_id IS NOT NULL")
                    .scalar::<i64>()
                    .await?
                    .is_some()
            {
                continue;
            }
            db::query!(
                tx,
                "UPDATE admin_user SET account_id={uid},is_root={root},granted_at={at}
                WHERE id={id} AND username={name} AND account_id IS NULL"
            )
            .update()
            .await?;
        }
    } else if force
        || tx
            .query("SELECT id FROM admin_user WHERE is_root=1")
            .scalar::<i64>()
            .await?
            .is_none()
    {
        tx.query("UPDATE admin_user SET is_root=1 WHERE id=1 AND username='admin' AND account_id IS NULL AND password_hash IS NOT NULL").statement().await?;
    }
    Ok(())
}
