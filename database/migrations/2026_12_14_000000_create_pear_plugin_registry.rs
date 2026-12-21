use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Keep the stable owner across source removal and admin import --force.
    tx.query(
        "CREATE TABLE pear_plugin_powers (
            plugin_id TEXT NOT NULL,
            permission_key TEXT PRIMARY KEY,
            power_id BIGINT UNIQUE REFERENCES admin_power(id) ON DELETE SET NULL
        )",
    )
    .statement()
    .await?;
    Ok(())
}
