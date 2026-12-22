//! Adapt the verified application snapshot to the selected Laravel database driver.
mod schema;

use crate::settings::Driver;
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path};

macro_rules! sources {
    ($($file:literal,)*) => {
        &[$(($file, include_str!(concat!("portable/", $file))),)*]
    };
}

const SOURCES: &[(&str, &str)] = sources![
    "database/seeders/pear.rs",
    "plugins/dict/src/mod.rs",
    "plugins/giftManager/src/commands.rs",
    "plugins/giftManager/src/mod.rs",
    "plugins/giftManager/tests/commands.rs",
    "plugins/helloworld/src/mod.rs",
    "plugins/log/src/audit.rs",
    "plugins/log/src/mod.rs",
    "plugins/mail/src/mod.rs",
    "plugins/photo/src/mod.rs",
    "src/console/pear_admin.rs",
    "src/http/handlers/pear_access.rs",
    "src/http/handlers/pear_access/departments.rs",
    "src/http/handlers/pear_access/powers.rs",
    "src/http/handlers/pear_access/roles.rs",
    "src/http/handlers/pear_access/users.rs",
    "src/http/handlers/pear_auth.rs",
    "src/plugins/data.rs",
    "tests/pear_cli.rs",
    "tests/pear_plugin_data.rs",
];

fn replace(root: &Path, file: &str, from: &str, to: &str) -> Result<()> {
    let path = root.join(file);
    let source = fs::read_to_string(&path)?;
    ensure!(source.matches(from).count() == 1, "数据库模板与 {file} 不匹配。");
    fs::write(path, source.replace(from, to))?;
    Ok(())
}

pub(crate) fn plugin(root: &Path, id: &str, driver: Driver) -> Result<()> {
    if id == "dept" {
        super::accounts::plugin(root, driver)?;
        super::organization::plugin(root, driver)?;
    }
    if driver == Driver::Postgres {
        return Ok(());
    }
    let prefix = format!("plugins/{id}/");
    for &(path, contents) in SOURCES {
        if let Some(file) = path.strip_prefix(&prefix) {
            fs::write(root.join(file), contents)?;
        }
    }
    if id == "dict" {
        // Laravel's rate limiter replenishes a token each second even during a burst.
        replace(
            root,
            "tests/routes.rs",
            "    for _ in 0..60 {",
            "    app.freeze_time();\n    for _ in 0..60 {",
        )?;
    }
    schema::plugin(root, driver)
}

pub(crate) fn core(root: &Path, driver: Driver, redis: bool) -> Result<()> {
    if redis {
        replace(root, ".env.example", "SESSION_DRIVER=database", "SESSION_DRIVER=redis")?;
        replace(root, ".env.example", "CACHE_STORE=database", "CACHE_STORE=redis")?;
    }
    if driver != Driver::Postgres {
        portable(root, driver)?;
    }
    if root.join("src/http/handlers/pear_access.rs").is_file() {
        super::accounts::core(root, driver)?;
        super::organization::core(root, driver)?;
        super::account_tests::core(root)?;
    }
    Ok(())
}

fn portable(root: &Path, driver: Driver) -> Result<()> {
    let (url, init) = match driver {
        Driver::Postgres => return Ok(()),
        Driver::Sqlite => (
            "sqlite://storage/pear-local/pear_app.sqlite?mode=rwc&journal_mode=wal&busy_timeout=5000",
            "",
        ),
        Driver::Mysql => (
            "mysql://root@127.0.0.1:3306/pear_app",
            r#"
                .initialize("SET NAMES utf8mb4 COLLATE utf8mb4_bin")
                .initialize("SET SESSION sql_mode = CONCAT_WS(',', @@SESSION.sql_mode, 'NO_AUTO_VALUE_ON_ZERO')")"#,
        ),
    };
    let name = driver.name();
    let connection = if driver == Driver::Sqlite {
        format!("ConnectionConfig::new(\n                \"{url}\",\n            )")
    } else {
        format!("ConnectionConfig::new(\"{url}\"){init}")
    };
    for &(path, contents) in SOURCES {
        if !path.starts_with("plugins/") {
            fs::write(root.join(path), contents)?;
        }
    }
    let helper = include_str!("portable/src/portable.rs");
    fs::write(
        root.join("src/portable.rs"),
        helper.replace("IS_MYSQL", &(driver == Driver::Mysql).to_string()),
    )?;
    replace(
        root,
        "src/lib.rs",
        "pub mod routes;",
        "pub mod portable;\npub mod routes;",
    )?;
    replace(
        root,
        "src/plugins/support.rs",
        "let value: String = row.try_get(\"item\")?;\n        data.push(serde_json::from_str::<Value>(&value)?);",
        "data.push(crate::portable::row(&row)?);",
    )?;
    replace(root, "Cargo.toml", "database-postgres", &format!("database-{name}"))?;
    replace(
        root,
        ".env.example",
        "DB_CONNECTION=postgres\nDATABASE_URL=postgres://postgres@127.0.0.1/laravel",
        &format!("DB_CONNECTION={name}\nDATABASE_URL={url}"),
    )?;
    fs::write(
        root.join("src/config/database.rs"),
        format!(
            r#"use laravel::config::database::{{ConnectionConfig, Database}};
use laravel::config::{{self, Env}};

#[config::section]
fn database(env: &Env) -> Database {{
    let mut database = Database::from_env(env);
    database.default = "{name}".into();
    database
        .add_connection(
            "{name}",
            {connection},
        )
        .apply_env(env);
    database
}}
"#
        ),
    )?;
    ci(root, driver)?;
    schema::core(root, driver)
}

fn ci(root: &Path, driver: Driver) -> Result<()> {
    let path = root.join(".github/workflows/ci.yml");
    let mut source = fs::read_to_string(&path)?;
    let start = source.find("        services:\n").context("CI 模板缺少服务配置。")?;
    let end = source
        .find("        env:\n            CARGO_TERM_COLOR")
        .context("CI 模板缺少项目环境变量。")?;
    let (service, url) = if driver == Driver::Mysql {
        (
            r#"        services:
            mysql:
                image: mysql:8.4
                env:
                    MYSQL_ROOT_PASSWORD: password
                    MYSQL_DATABASE: pear_test_ci
                ports:
                    - 3306:3306
                options: >-
                    --health-cmd "mysqladmin ping -ppassword"
                    --health-interval 5s
                    --health-timeout 5s
                    --health-retries 20
"#,
            "mysql://root:password@127.0.0.1:3306/pear_test_ci",
        )
    } else {
        ("", "sqlite://target/pear_test_ci.sqlite?mode=rwc")
    };
    source.replace_range(start..end, service);
    fs::write(
        path,
        source.replace(
            "DATABASE_URL: postgres://postgres:password@127.0.0.1:5432/laravel",
            &format!("DB_CONNECTION: {}\n            DATABASE_URL: {url}", driver.name()),
        ),
    )?;
    Ok(())
}
