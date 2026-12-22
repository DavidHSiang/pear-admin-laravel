//! The project-local settings format is shared by the wizard, CLI and service manager.

use anyhow::{bail, ensure, Context, Result};
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub const DB_PORT: u16 = 15433;
pub const HTTP_PORT: u16 = 18082;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Driver {
    #[default]
    Postgres,
    Sqlite,
    Mysql,
}

impl Driver {
    pub fn name(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
        }
    }

    fn parse(value: Option<&Value>) -> Result<Self> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        ensure!(value.is_string(), "数据库类型须为字符串。");
        Self::deserialize(value).map_err(|_| anyhow::anyhow!("数据库类型请选择 PostgreSQL、SQLite 或 MySQL。"))
    }

    pub fn project(root: &Path) -> Result<Self> {
        let bytes = match std::fs::read(root.join("pear-project.json")) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err).context("无法读取 pear-project.json。"),
        };
        let marker: Value = serde_json::from_slice(&bytes).context("无法解析 pear-project.json。")?;
        Self::parse(marker.as_object().context("项目标记须为 JSON 对象。")?.get("driver"))
    }
}

pub fn available_port(preferred: u16, exclude: &[u16]) -> Result<u16> {
    (preferred..=preferred.saturating_add(99))
        .find(|port| !exclude.contains(port) && TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok())
        .with_context(|| format!("从 {preferred} 开始找不到可用端口。请指定其他本机端口。"))
}

fn host(value: &str) -> Result<String> {
    let value = value.trim();
    let value = value
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(value);
    if let Ok(ip) = value.parse::<IpAddr>() {
        return Ok(ip.to_string());
    }
    ensure!(
        value.len() <= 253
            && value.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }),
        "请填写主机名或 IP 地址，端口请单独填写。"
    );
    Ok(value.to_owned())
}

fn identifier(value: &str, label: &str) -> Result<()> {
    ensure!(
        (1..=63).contains(&value.len())
            && (value.as_bytes()[0].is_ascii_alphabetic() || value.starts_with('_'))
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "{label}须以字母或下划线开头，最多 63 位，可使用英文字母、数字、下划线和短横线。"
    );
    Ok(())
}

fn number(value: &Value) -> Option<u16> {
    match value {
        Value::String(text) if text.len() <= 5 && text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok(),
        _ => value.as_u64().and_then(|n| u16::try_from(n).ok()),
    }
}

fn port(value: &Value, label: &str) -> Result<u16> {
    number(value)
        .filter(|n| *n > 0)
        .with_context(|| format!("{label}必须是 1 到 65535 之间的整数。"))
}

fn loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn url_host(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

fn single_line(value: &str, label: &str) -> Result<()> {
    ensure!(
        value.len() <= 512 && !value.contains(['\r', '\n', '\0']),
        "请填写单行{label}，最多 512 字节。"
    );
    Ok(())
}

#[derive(Clone, Serialize)]
pub struct RedisSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub db: u16,
    pub cache_db: u16,
}

impl Default for RedisSettings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 6379,
            username: String::new(),
            password: String::new(),
            db: 0,
            cache_db: 1,
        }
    }
}

impl RedisSettings {
    fn parse(value: &Value) -> Result<Self> {
        let mut redis = Self::default();
        for (key, value) in value.as_object().context("Redis 配置须为 JSON 对象。")? {
            let text = || value.as_str().context("Redis 配置格式无效。");
            let index = || number(value).context("Redis 库号必须是 0 到 65535 之间的整数。");
            match key.as_str() {
                "host" => redis.host = host(text()?)?,
                "port" => redis.port = port(value, "Redis 端口")?,
                "username" => redis.username = text()?.to_owned(),
                "password" => redis.password = text()?.to_owned(),
                "db" => redis.db = index()?,
                "cache_db" => redis.cache_db = index()?,
                _ => bail!("Redis 配置格式无效。"),
            }
        }
        single_line(&redis.username, "Redis 用户名")?;
        single_line(&redis.password, "Redis 密码")?;
        Ok(redis)
    }

    pub fn url(&self) -> Result<String> {
        let hostname = url_host(&host(&self.host)?);
        let credentials = match (self.username.is_empty(), self.password.is_empty()) {
            (true, true) => String::new(),
            (false, true) => format!("{}@", urlencoding::encode(&self.username)),
            (_, false) => format!(
                "{}:{}@",
                urlencoding::encode(&self.username),
                urlencoding::encode(&self.password)
            ),
        };
        Ok(format!("redis://{credentials}{hostname}:{}", self.port))
    }
}

// Deliberately omit Debug to avoid logging the password.
#[derive(Clone)]
pub struct Settings {
    pub driver: Driver,
    pub mode: String,
    pub host: String,
    pub db_port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub http_port: u16,
    pub redis: Option<RedisSettings>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            driver: Driver::Postgres,
            mode: "local".into(),
            host: "127.0.0.1".into(),
            db_port: DB_PORT,
            database: "pear_app".into(),
            username: "pear_local".into(),
            password: String::new(),
            http_port: HTTP_PORT,
            redis: None,
        }
    }
}

impl Serialize for Settings {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        if self.driver != Driver::Postgres {
            map.serialize_entry("driver", &self.driver)?;
        }
        map.serialize_entry("mode", &self.mode)?;
        if self.driver != Driver::Sqlite {
            map.serialize_entry("host", &self.host)?;
            map.serialize_entry("db_port", &self.db_port)?;
        }
        map.serialize_entry("database", &self.database)?;
        if self.driver != Driver::Sqlite {
            map.serialize_entry("username", &self.username)?;
            map.serialize_entry("password", &self.password)?;
        }
        map.serialize_entry("http_port", &self.http_port)?;
        if let Some(redis) = &self.redis {
            map.serialize_entry("redis", redis)?;
        }
        map.end()
    }
}

pub(crate) fn save_private(root: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    let directory = root.join("storage/pear-local");
    DirBuilder::new().recursive(true).mode(0o700).create(&directory)?;
    let metadata = directory.symlink_metadata()?;
    ensure!(
        metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0,
        "配置目录应为仅本人可访问的普通目录。"
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join(name))?;
    serde_json::to_writer_pretty(&mut file, value)?;
    writeln!(file)?;
    Ok(())
}

impl Settings {
    pub fn parse(value: Value) -> Result<Self> {
        let fields = value.as_object().context("数据库配置须为 JSON 对象。")?;
        let driver = Driver::parse(fields.get("driver"))?;
        let mut settings = match driver {
            Driver::Postgres => Self::default(),
            Driver::Sqlite => Self {
                driver,
                database: "pear_app.sqlite".into(),
                host: String::new(),
                db_port: 0,
                username: String::new(),
                ..Self::default()
            },
            Driver::Mysql => Self {
                driver,
                mode: "external".into(),
                db_port: 3306,
                username: "root".into(),
                ..Self::default()
            },
        };
        for (key, value) in fields {
            let text = || value.as_str().context("数据库配置格式无效。");
            match key.as_str() {
                "driver" => {}
                "mode" => settings.mode = text()?.to_owned(),
                "http_port" => settings.http_port = port(value, "网页端口")?,
                "database" => settings.database = text()?.to_owned(),
                "redis" => settings.redis = Some(RedisSettings::parse(value)?),
                _ if driver == Driver::Sqlite => bail!("SQLite 仅需填写数据库文件名，无需连接参数。"),
                "host" => settings.host = host(text()?)?,
                "db_port" => settings.db_port = port(value, "数据库端口")?,
                "username" => settings.username = text()?.to_owned(),
                "password" => settings.password = text()?.to_owned(),
                _ => bail!("数据库配置格式无效。"),
            }
        }
        if driver == Driver::Postgres && settings.mode == "external" && !fields.contains_key("db_port") {
            settings.db_port = 5432;
        }
        settings.validate()?;
        Ok(settings)
    }

    fn validate(&self) -> Result<()> {
        if let Some(redis) = &self.redis {
            let local = loopback(&redis.host);
            ensure!(
                !local || redis.port != self.http_port,
                "本机 Redis 和网页不能使用同一个端口。"
            );
            let same_host = redis.host.eq_ignore_ascii_case(&self.host) || (local && loopback(&self.host));
            ensure!(
                !same_host || redis.port != self.db_port,
                "同一主机上的 Redis 和数据库不能使用同一个端口。"
            );
        }
        let database = self.database.to_ascii_lowercase();
        ensure!(!database.starts_with("pear_test_"), "pear_test_ 测试库不能用作业务库。");
        match self.driver {
            Driver::Sqlite => {
                ensure!(self.mode == "local", "SQLite 仅支持本机文件。");
                let (stem, _) = database
                    .rsplit_once('.')
                    .filter(|(_, extension)| matches!(*extension, "sqlite" | "sqlite3" | "db"))
                    .context("SQLite 文件名应以 .sqlite、.sqlite3 或 .db 结尾。")?;
                return identifier(stem, "SQLite 文件名（不含扩展名）");
            }
            Driver::Postgres => {
                match self.mode.as_str() {
                    "local" => ensure!(
                        self.host == "127.0.0.1",
                        "本机独立数据库仅支持 127.0.0.1，连接其他主机请选择已有 PostgreSQL。"
                    ),
                    "external" => ensure!(!self.password.is_empty(), "连接已有 PostgreSQL 时请输入数据库密码。"),
                    _ => bail!("请选择本机独立数据库或已有 PostgreSQL。"),
                }
                ensure!(
                    !matches!(database.as_str(), "postgres" | "template0" | "template1"),
                    "请使用专用业务库，PostgreSQL 系统库不能用作业务库。"
                );
                ensure!(
                    !self.username.to_ascii_lowercase().starts_with("pg_"),
                    "数据库用户名不能以 pg_ 开头。"
                );
            }
            Driver::Mysql => {
                ensure!(self.mode == "external", "请选择已有 MySQL 服务并填写连接信息。");
                ensure!(!self.password.is_empty(), "连接已有 MySQL 时请输入数据库密码。");
                ensure!(
                    !matches!(
                        database.as_str(),
                        "mysql" | "sys" | "information_schema" | "performance_schema"
                    ),
                    "请使用专用业务库，MySQL 系统库不能用作业务库。"
                );
            }
        }
        ensure!(
            !loopback(&self.host) || self.db_port != self.http_port,
            "本机数据库和网页不能使用同一个端口。"
        );
        identifier(&self.database, "数据库名")?;
        identifier(&self.username, "数据库用户名")?;
        single_line(&self.password, "数据库密码")
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        save_private(root, "settings.json", self)
    }

    pub fn load(directory: &Path) -> Result<Self> {
        let root = directory
            .parent()
            .and_then(Path::parent)
            .context("无法确定项目根目录。")?;
        let driver = Driver::project(root)?;
        let path = directory.join("settings.json");
        ensure!(
            !directory.is_symlink() && !path.is_symlink(),
            "数据库配置目录及 settings.json 不允许使用符号链接。"
        );
        let mut data = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
        {
            Ok(file) => {
                let metadata = file.metadata()?;
                ensure!(
                    metadata.is_file() && metadata.permissions().mode() & 0o077 == 0,
                    "请将数据库配置文件权限设为仅本人可读写。执行 chmod 600 {}",
                    path.display()
                );
                serde_json::from_reader(file).context("无法解析 settings.json。")?
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                ensure!(
                    driver != Driver::Mysql,
                    "请先创建 MySQL 专用业务库，在 storage/pear-local/settings.json 配置 driver=mysql、host、db_port、database、username、password，并将权限设为 0600。"
                );
                serde_json::json!({"driver": driver})
            }
            Err(err) => return Err(err).context("无法读取 settings.json。"),
        };
        let fields = data.as_object_mut().context("settings.json 须为 JSON 对象。")?;
        ensure!(
            Driver::parse(fields.get("driver"))? == driver,
            "settings.json 的数据库类型与项目不符，请使用 {}。",
            driver.name()
        );
        for (key, env) in [("db_port", "PEAR_PG_PORT"), ("http_port", "PEAR_PORT")] {
            if key == "db_port" && driver != Driver::Postgres {
                continue;
            }
            if let Ok(value) = std::env::var(env) {
                fields.insert(key.to_owned(), Value::String(value));
            }
        }
        Self::parse(data)
    }

    pub fn url(&self, password: &str) -> String {
        if self.driver == Driver::Sqlite {
            return format!(
                "sqlite://storage/pear-local/{}?mode=rwc&journal_mode=wal&busy_timeout=5000",
                self.database
            );
        }
        format!(
            "{}://{}:{}@{}:{}/{}",
            self.driver.name(),
            self.username,
            urlencoding::encode(password),
            url_host(&self.host),
            self.db_port,
            self.database
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn defaults_and_external_settings() -> Result<()> {
        let defaults = Settings::parse(json!({}))?;
        assert_eq!(defaults.driver, Driver::Postgres);
        let legacy = serde_json::to_value(&defaults)?;
        assert!(legacy.get("driver").is_none());
        assert!(legacy.get("redis").is_none());
        assert_eq!(
            defaults.url("secret"),
            "postgres://pear_local:secret@127.0.0.1:15433/pear_app"
        );
        assert_eq!(defaults.http_port, 18082);
        let settings = Settings::parse(json!({
            "mode":"external","host":"[::1]","username":"dev-user","database":"custom","password":"a@b#c:/? +字"
        }))?;
        assert_eq!(
            settings.url(&settings.password),
            "postgres://dev-user:a%40b%23c%3A%2F%3F%20%2B%E5%AD%97@[::1]:5432/custom"
        );
        assert_eq!(Settings::parse(json!({"db_port":"16544"}))?.db_port, 16544);
        Ok(())
    }

    #[test]
    fn sqlite_stores_a_local_filename_without_connection_fields() -> Result<()> {
        let settings = Settings::parse(json!({"driver":"sqlite"}))?;
        assert_eq!(
            serde_json::to_value(&settings)?,
            json!({"driver":"sqlite","mode":"local","database":"pear_app.sqlite","http_port":18082})
        );
        assert_eq!(
            settings.url("ignored"),
            "sqlite://storage/pear-local/pear_app.sqlite?mode=rwc&journal_mode=wal&busy_timeout=5000"
        );
        for name in ["app.sqlite3", "my-db.db", "_App.SQLITE"] {
            let settings = Settings::parse(json!({"driver":"sqlite", "database":name}))?;
            assert_eq!(settings.database, name);
        }
        for name in [
            "app",
            ".db",
            "../app.db",
            "/app.db",
            "x\\x.db",
            "test.sql",
            "pear_test_x.db",
            "app?mode=ro.db",
        ] {
            assert!(Settings::parse(json!({"driver":"sqlite","database":name})).is_err());
        }
        Ok(())
    }

    #[test]
    fn mysql_requires_a_dedicated_database_and_password() -> Result<()> {
        let settings = Settings::parse(json!({"driver":"mysql","password":"@#% +/","host":"::1"}))?;
        assert_eq!(settings.mode, "external");
        assert_eq!(
            settings.url(&settings.password),
            "mysql://root:%40%23%25%20%2B%2F@[::1]:3306/pear_app"
        );
        let saved = serde_json::to_value(&settings)?;
        assert_eq!(saved["driver"], "mysql");
        assert_eq!(Settings::parse(saved)?.username, "root");
        for name in [
            "MySQL",
            "sys",
            "information_schema",
            "performance_schema",
            "pear_test_db",
        ] {
            assert!(Settings::parse(json!({"driver":"mysql","database":name,"password":"x"})).is_err());
        }
        Ok(())
    }

    #[test]
    fn project_driver_controls_defaults_and_rejects_foreign_settings() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("storage/pear-local");
        let marker = root.path().join("pear-project.json");
        fs::write(&marker, r#"{"format":2}"#)?;
        assert_eq!(Settings::load(&directory)?.driver, Driver::Postgres);
        fs::write(&marker, r#"{"format":2,"driver":"mysql"}"#)?;
        assert!(Settings::load(&directory).err().unwrap().to_string().contains("MySQL"));
        fs::write(&marker, r#"{"format":2,"driver":"sqlite"}"#)?;
        assert_eq!(Settings::load(&directory)?.database, "pear_app.sqlite");
        let settings = Settings::parse(json!({"driver":"sqlite","database":"app.db","redis":{"db":5}}))?;
        settings.save(root.path())?;
        let loaded = Settings::load(&directory)?;
        assert_eq!(loaded.database, "app.db");
        assert_eq!(loaded.redis.unwrap().db, 5);
        fs::write(&marker, r#"{"format":2,"driver":"postgres"}"#)?;
        assert!(Settings::load(&directory).is_err());
        fs::write(&marker, r#"{"format":2,"driver":"other"}"#)?;
        assert!(Driver::project(root.path()).is_err());
        Ok(())
    }

    #[test]
    fn redis_urls_escape_credentials_and_keep_database_numbers_separate() -> Result<()> {
        let defaults = Settings::parse(json!({"redis":{}}))?;
        assert_eq!(
            serde_json::to_value(&defaults)?["redis"],
            json!({
                "host":"127.0.0.1", "port":6379, "username":"", "password":"", "db":0, "cache_db":1
            })
        );
        assert_eq!(defaults.redis.unwrap().url()?, "redis://127.0.0.1:6379");
        let password_only = Settings::parse(json!({"redis":{"password":"#"}}))?;
        assert_eq!(password_only.redis.unwrap().url()?, "redis://:%23@127.0.0.1:6379");
        let settings = Settings::parse(json!({"driver":"mysql","password":"x","redis":{
            "host":"[::1]","port":"6380","db":"65535","cache_db":65535,"username":"a@b","password":"字:/% "
        }}))?;
        let redis = settings.redis.unwrap();
        assert_eq!((redis.db, redis.cache_db), (65535, 65535));
        assert_eq!(redis.url()?, "redis://a%40b:%E5%AD%97%3A%2F%25%20@[::1]:6380");
        Ok(())
    }

    #[test]
    fn configuration_is_private_and_never_overwritten() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("storage/pear-local");
        let path = directory.join("settings.json");
        let settings = Settings::parse(json!({"password":"local test"}))?;
        settings.save(root.path())?;
        assert_eq!(directory.metadata()?.permissions().mode() & 0o777, 0o700);
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        assert!(settings.save(root.path()).is_err());
        assert_eq!(Settings::load(&directory)?.password, settings.password);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        assert!(Settings::load(&directory).is_err());
        fs::rename(&path, directory.join("elsewhere"))?;
        symlink(directory.join("elsewhere"), &path)?;
        assert!(Settings::load(&directory).is_err());
        Ok(())
    }

    #[test]
    fn reject_unsafe_or_ill_typed_settings() {
        for data in [
            json!({"driver":null}),
            json!({"driver":{"mysql":null}}),
            json!({"driver":"unknown"}),
            json!({"driver":"mysql"}),
            json!({"driver":"mysql","mode":"local","password":"x"}),
            json!({"driver":"sqlite","mode":"external"}),
            json!({"driver":"sqlite","host":"localhost"}),
            json!({"driver":"sqlite","db_port":3306}),
            json!({"driver":"sqlite","password":"x"}),
            json!({"driver":"sqlite","username":"x"}),
            json!({"redis":false}),
            json!({"redis":{"enabled":true}}),
            json!({"redis":{"host":"localhost:6379"}}),
            json!({"redis":{"port":0}}),
            json!({"redis":{"port":18082}}),
            json!({"redis":{"host":"localhost","port":15433}}),
            json!({"redis":{"db":-1}}),
            json!({"redis":{"cache_db":65536}}),
            json!({"redis":{"db":true}}),
            json!({"redis":{"username":"one\ntwo"}}),
            json!({"redis":{"password":"one\rtwo"}}),
            json!({"mode":"unknown"}),
            json!({"mode":"external"}),
            json!({"username":"pg_reserved"}),
            json!({"username":"-h"}),
            json!({"database":"Postgres"}),
            json!({"database":"template0"}),
            json!({"database":"pear_test_oops"}),
            json!({"database":"a' OR '1'='1"}),
            json!({"database":null}),
            json!({"host":"localhost:5432"}),
            json!({"host":"localhost?host=example"}),
            json!({"host":"wrong@host"}),
            json!({"host":"192.0.2.1"}),
            json!({"password":"one\ntwo"}),
            json!({"password":"a\u{0}b"}),
            json!({"db_port":18082}),
            json!({"db_port":0}),
            json!({"http_port":65536}),
            json!({"http_port":true}),
            json!({"password":5}),
            json!({"db_port":"1 -h host"}),
            json!({"extra":"unexpected"}),
            json!({"password":"字".repeat(171)}),
            json!({"mode":"external","password":"x","host":"-flag"}),
        ] {
            assert!(Settings::parse(data).is_err());
        }
    }
}
