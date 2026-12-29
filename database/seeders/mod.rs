use laravel::db::seeder;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    Ok(())
}

pub mod pear;
pub(crate) mod plugin_permissions;
pub(crate) mod themes;
