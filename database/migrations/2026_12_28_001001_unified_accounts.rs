use laravel::db::{Driver, Transaction};

const INITIAL_OWNER_SQL: &str = "UPDATE admin_user SET is_root=1 WHERE id=1 AND username='admin'";

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let account_column = match tx.driver() {
        Driver::Postgres => {
            tx.query("ALTER TABLE users ALTER COLUMN password DROP NOT NULL")
                .statement()
                .await?;
            "ALTER TABLE admin_user ADD COLUMN account_id BIGINT UNIQUE REFERENCES users(id)"
        }
        Driver::Sqlite => {
            for sql in [
                "ALTER TABLE users ADD COLUMN pear_nullable_password VARCHAR(255)",
                "UPDATE users SET pear_nullable_password=password",
                "ALTER TABLE users DROP COLUMN password",
                "ALTER TABLE users RENAME COLUMN pear_nullable_password TO password",
                "ALTER TABLE admin_user ADD COLUMN account_id INTEGER REFERENCES users(id)",
            ] {
                tx.query(sql).statement().await?;
            }
            "CREATE UNIQUE INDEX admin_user_account_unique ON admin_user(account_id)"
        }
        Driver::MySql | Driver::MariaDb => {
            tx.query("ALTER TABLE users MODIFY COLUMN password VARCHAR(255) NULL")
                .statement()
                .await?;
            "ALTER TABLE admin_user ADD COLUMN account_id BIGINT UNSIGNED UNIQUE, ADD FOREIGN KEY (account_id) REFERENCES users(id)"
        }
    };
    tx.query(account_column).statement().await?;
    for sql in [
        "ALTER TABLE users ADD COLUMN pear_enabled BIGINT NOT NULL DEFAULT 1",
        "ALTER TABLE users ADD COLUMN pear_version BIGINT NOT NULL DEFAULT 1",
        "ALTER TABLE users ADD COLUMN pear_link_key VARCHAR(64)",
        "ALTER TABLE admin_user ADD COLUMN is_root BIGINT NOT NULL DEFAULT 0",
        "ALTER TABLE admin_user ADD COLUMN granted_at BIGINT NOT NULL DEFAULT 0",
        "ALTER TABLE admin_user ADD COLUMN access_version BIGINT NOT NULL DEFAULT 1",
        "DELETE FROM pear_remember_sessions",
        "CREATE VIEW pear_active_admins_v1 AS
            SELECT a.account_id AS user_id, a.granted_at
            FROM admin_user a JOIN users u ON u.id=a.account_id
            WHERE a.enable=1 AND u.pear_enabled=1 AND (a.is_root=1 OR EXISTS(
                SELECT 1 FROM admin_user_role ur JOIN admin_role r ON r.id=ur.role_id
                WHERE ur.user_id=a.id AND r.enable=1))",
    ] {
        tx.query(sql).statement().await?;
    }
    tx.schema()
        .create("pear_access_events", |table| {
            table.id();
            table.big_integer("actor_id");
            table.big_integer("account_id").index();
            table.string("action");
            table.text("detail");
            table.big_integer("created_at");
        })
        .await?;
    tx.query(INITIAL_OWNER_SQL).statement().await?;
    crate::accounts::ensure_menu(tx).await
}
