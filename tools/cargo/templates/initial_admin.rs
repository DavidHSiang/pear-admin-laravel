use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Clone, Deserialize)]
pub(crate) struct Admin {
    pub username: String,
    pub password_hash: String,
}

fn load() -> laravel::Result<Admin> {
    let config = laravel::config();
    let admin = if let Some(fixture) = config.get::<Admin>() {
        fixture.clone()
    } else {
        let path = config.app.storage_path("pear-local/admin.json");
        let bytes = std::fs::read(&path).map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!(
                    "无法读取 {}，请在终端运行 pear-admin-laravel start 设置初始管理员。",
                    path.display()
                ),
            )
        })?;
        serde_json::from_slice(&bytes)?
    };
    Ok(admin)
}

pub(super) fn fill(user: &mut Map<String, Value>) -> laravel::Result<()> {
    let admin = load()?;
    user.insert("username".into(), admin.username.into());
    user.insert("password_hash".into(), admin.password_hash.into());
    Ok(())
}

pub(crate) async fn restore_owner(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    let username = load()?.username;
    laravel::db::query!(
        tx,
        "UPDATE admin_user SET is_root=1 WHERE id=1 AND username={username}
         AND account_id IS NULL AND password_hash IS NOT NULL"
    )
    .update()
    .await?;
    Ok(())
}
