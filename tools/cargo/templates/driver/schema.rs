//! Adapt the verified Pear schema and built-in plugin migrations, leaving Laravel's own tables alone.
use crate::settings::Driver;
use anyhow::{ensure, Context, Result};
use std::fs;
use std::path::Path;

const CREATE: &str = "database/migrations/2026_12_13_000000_create_pear_admin.rs";
const SEED: &str = "database/migrations/2026_12_13_000001_seed_pear_admin.rs";
const REGISTRY: &str = "database/migrations/2026_12_14_000000_create_pear_plugin_registry.rs";
const MYSQL_TABLE: &str = "ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin";

pub(super) fn core(root: &Path, driver: Driver) -> Result<()> {
    convert(&root.join("database/pear/schema.sql"), driver)?;
    let path = root.join(REGISTRY);
    let registry = fs::read_to_string(&path)?;
    let (before, rest) = registry.split_once('"').context("未找到插件权限建表语句。")?;
    let (sql, after) = rest.split_once('"').context("插件权限建表语句不完整。")?;
    ensure!(
        sql.starts_with("CREATE TABLE pear_plugin_powers ("),
        "插件权限模板版本不匹配。"
    );
    let table = dialect(sql, driver)?;
    fs::write(path, format!("{before}\"{table}\"{after}"))?;
    if driver == Driver::Mysql {
        // MySQL commits CREATE TABLE implicitly. Seed in the next migration's transaction.
        let create = fs::read_to_string(root.join(CREATE))?;
        let ddl = r#"    tx.query(include_str!("../pear/schema.sql")).unprepared().await?;"#;
        let seed = "crate::seeders::pear::import(tx, crate::seeders::pear::INITIAL, false).await";
        ensure!(
            create.contains(ddl) && create.contains(seed),
            "管理员迁移模板版本不匹配。"
        );
        fs::write(root.join(CREATE), create.replace(seed, "Ok(())"))?;
        fs::write(root.join(SEED), create.replace(&format!("{ddl}\n"), ""))?;
    }
    Ok(())
}

pub(super) fn plugin(path: &Path, driver: Driver) -> Result<()> {
    let migrations = path.join("database/migrations");
    if !migrations.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(migrations)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|ext| ext == "sql") {
            convert(&entry.path(), driver)?;
        }
    }
    Ok(())
}

fn convert(path: &Path, driver: Driver) -> Result<()> {
    let sql = fs::read_to_string(path)?;
    fs::write(path, dialect(&sql, driver)?)?;
    Ok(())
}

fn dialect(sql: &str, driver: Driver) -> Result<String> {
    let sql = sql
        .replace("\"desc\" TEXT", "`desc` TEXT")
        .replace("    key TEXT,", "    `key` TEXT,");
    match driver {
        Driver::Sqlite => Ok(sql
            .replace("BIGSERIAL PRIMARY KEY", "INTEGER PRIMARY KEY AUTOINCREMENT")
            .replace(" BIGINT", " INTEGER")
            .replace(" TIMESTAMP ", " TEXT ")
            .replace("TEXT PRIMARY KEY", "TEXT NOT NULL PRIMARY KEY")
            .replace("CHAR(64) PRIMARY KEY", "CHAR(64) NOT NULL PRIMARY KEY")),
        Driver::Mysql => mysql(&sql),
        Driver::Postgres => unreachable!("PostgreSQL uses the original migrations"),
    }
}

fn mysql(sql: &str) -> Result<String> {
    let sql = sql
        .replace("BIGSERIAL PRIMARY KEY", "BIGINT AUTO_INCREMENT PRIMARY KEY")
        .replace(" TIMESTAMP ", " DATETIME ")
        .replace("username TEXT UNIQUE", "username VARCHAR(255) UNIQUE")
        .replace(
            "permission_key TEXT PRIMARY KEY",
            "permission_key VARCHAR(512) PRIMARY KEY",
        )
        .replace("avatar TEXT DEFAULT", "avatar VARCHAR(2048) DEFAULT")
        .replace("content TEXT", "content LONGTEXT");

    // MySQL ignores REFERENCES on column declarations. Promote it to a table constraint.
    let mut lines = Vec::new();
    for line in sql.split('\n') {
        let field = line.trim_start();
        if let Some((definition, target)) = field.split_once(" REFERENCES ") {
            let (name, _) = definition.split_once(' ').context("外键字段定义不完整。")?;
            let indent = &line[..line.len() - field.len()];
            lines.push(format!("{indent}{definition},"));
            lines.push(format!("{indent}FOREIGN KEY ({name}) REFERENCES {target}"));
        } else if matches!(field, ");" | ")") {
            let closing = line.trim_end_matches(';');
            lines.push(format!("{closing} {MYSQL_TABLE}{}", &line[closing.len()..]));
        } else {
            lines.push(line.to_owned());
        }
    }
    Ok(lines.join("\n"))
}

#[cfg(all(test, pear_checkout))]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn fixture(driver: Driver) -> Result<TempDir> {
        let root = tempfile::tempdir()?;
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for (_, file) in crate::templates::entries() {
            if file.ends_with(".sql") || [CREATE, REGISTRY].contains(&file) {
                let target = root.path().join(file);
                fs::create_dir_all(target.parent().unwrap())?;
                fs::copy(source.join(file), target)?;
            }
        }
        core(root.path(), driver)?;
        for entry in fs::read_dir(root.path().join("plugins"))? {
            plugin(&entry?.path(), driver)?;
        }
        Ok(root)
    }

    #[test]
    fn mysql_keeps_constraints_and_seeds_after_ddl() -> Result<()> {
        let root = fixture(Driver::Mysql)?;
        let sql = fs::read_to_string(root.path().join("database/pear/schema.sql"))?;
        assert_eq!(sql.matches("BIGINT AUTO_INCREMENT PRIMARY KEY").count(), 6);
        assert_eq!(sql.matches("FOREIGN KEY (").count(), 5);
        assert_eq!(sql.matches("ON DELETE CASCADE").count(), 5);
        assert_eq!(sql.matches(MYSQL_TABLE).count(), 7);
        assert!(sql.contains("username VARCHAR(255) UNIQUE"));
        assert!(sql.contains("expires_at DATETIME NOT NULL"));
        assert!(!sql.contains(" TEXT DEFAULT"));
        let registry = fs::read_to_string(root.path().join(REGISTRY))?;
        assert!(registry.contains("permission_key VARCHAR(512) PRIMARY KEY"));
        assert!(registry.contains("FOREIGN KEY (power_id) REFERENCES admin_power(id) ON DELETE SET NULL"));
        let create = fs::read_to_string(root.path().join(CREATE))?;
        let seed = fs::read_to_string(root.path().join(SEED))?;
        assert!(create.contains(".unprepared()") && !create.contains("pear::import"));
        assert!(!seed.contains(".unprepared()") && seed.contains("pear::import"));
        Ok(())
    }

    #[test]
    fn sqlite_keeps_foreign_keys_and_transactional_seed() -> Result<()> {
        let root = fixture(Driver::Sqlite)?;
        let sql = fs::read_to_string(root.path().join("database/pear/schema.sql"))?;
        assert_eq!(sql.matches("INTEGER PRIMARY KEY AUTOINCREMENT").count(), 6);
        assert_eq!(sql.matches("ON DELETE CASCADE").count(), 5);
        assert!(sql.contains("create_at TEXT DEFAULT CURRENT_TIMESTAMP"));
        assert!(sql.contains("expires_at TEXT NOT NULL"));
        let registry = fs::read_to_string(root.path().join(REGISTRY))?;
        assert!(registry.contains("power_id INTEGER UNIQUE REFERENCES admin_power(id) ON DELETE SET NULL"));
        assert!(fs::read_to_string(root.path().join(CREATE))?.contains("pear::import"));
        assert!(!root.path().join(SEED).exists());
        Ok(())
    }

    #[test]
    fn all_plugin_tables_include_portable_ids_dates_and_quoted_identifiers() -> Result<()> {
        for (driver, id, date) in [
            (Driver::Sqlite, "INTEGER PRIMARY KEY AUTOINCREMENT", "TEXT"),
            (Driver::Mysql, "BIGINT AUTO_INCREMENT PRIMARY KEY", "DATETIME"),
        ] {
            let root = fixture(driver)?;
            let mut sql = String::new();
            for (_, path) in crate::templates::entries() {
                if path.starts_with("plugins/") && path.ends_with(".sql") {
                    sql.push_str(&fs::read_to_string(root.path().join(path))?);
                }
            }
            let tables = sql.matches("CREATE TABLE").count();
            assert_eq!(tables, 6);
            assert_eq!(sql.matches(id).count(), tables);
            assert!(sql.contains(&format!("create_time {date} DEFAULT CURRENT_TIMESTAMP")));
            assert!(sql.contains("`key` TEXT") && sql.contains("`desc` TEXT"));
        }
        Ok(())
    }
}
