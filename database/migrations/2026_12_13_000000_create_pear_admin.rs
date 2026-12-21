use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../pear/schema.sql")).unprepared().await?;
    crate::seeders::pear::import(tx, crate::seeders::pear::INITIAL, false).await
}
