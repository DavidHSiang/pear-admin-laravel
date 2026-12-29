use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    crate::seeders::plugin_permissions::ensure_permissions(tx).await
}
