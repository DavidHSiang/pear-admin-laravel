//! The project-local settings format is shared by the wizard, CLI and service manager.

use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub const DB_PORT: u16 = 15433;
pub const HTTP_PORT: u16 = 18082;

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

fn port(value: &Value, label: &str) -> Result<u16> {
    let parsed = match value {
        Value::String(text) if text.len() <= 5 && text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok(),
        _ => value.as_u64().and_then(|n| u16::try_from(n).ok()),
    };
    parsed
        .filter(|n| *n > 0)
        .with_context(|| format!("{label}必须是 1 到 65535 之间的整数。"))
}

// Deliberately omit Debug to avoid logging the password.
#[derive(Clone, Serialize)]
pub struct Settings {
    pub mode: String,
    pub host: String,
    pub db_port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub http_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: "local".into(),
            host: "127.0.0.1".into(),
            db_port: DB_PORT,
            database: "pear_app".into(),
            username: "pear_local".into(),
            password: String::new(),
            http_port: HTTP_PORT,
        }
    }
}

impl Settings {
    pub fn parse(value: Value) -> Result<Self> {
        let fields = value.as_object().context("数据库配置须为 JSON 对象。")?;
        let mut settings = Self::default();
        for (key, value) in fields {
            let text = || value.as_str().context("数据库配置格式无效。");
            match key.as_str() {
                "mode" => settings.mode = text()?.to_owned(),
                "host" => settings.host = host(text()?)?,
                "db_port" => settings.db_port = port(value, "数据库端口")?,
                "http_port" => settings.http_port = port(value, "网页端口")?,
                "database" => settings.database = text()?.to_owned(),
                "username" => settings.username = text()?.to_owned(),
                "password" => settings.password = text()?.to_owned(),
                _ => bail!("数据库配置格式无效。"),
            }
        }
        match settings.mode.as_str() {
            "local" => ensure!(
                settings.host == "127.0.0.1",
                "本机独立数据库仅支持 127.0.0.1，连接其他主机请选择已有 PostgreSQL。"
            ),
            "external" => {
                ensure!(
                    !settings.password.is_empty(),
                    "连接已有 PostgreSQL 时请输入数据库密码。"
                );
                if !fields.contains_key("db_port") {
                    settings.db_port = 5432;
                }
            }
            _ => bail!("请选择本机独立数据库或已有 PostgreSQL。"),
        }
        if settings.host.eq_ignore_ascii_case("localhost")
            || settings.host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        {
            ensure!(
                settings.db_port != settings.http_port,
                "本机数据库和网页不能使用同一个端口。"
            );
        }
        identifier(&settings.database, "数据库名")?;
        identifier(&settings.username, "数据库用户名")?;
        let database = settings.database.to_ascii_lowercase();
        ensure!(
            !matches!(database.as_str(), "postgres" | "template0" | "template1") && !database.starts_with("pear_test_"),
            "请使用专用业务库，系统库和 pear_test_ 测试库不能用作业务库。"
        );
        ensure!(
            !settings.username.to_ascii_lowercase().starts_with("pg_"),
            "数据库用户名不能以 pg_ 开头。"
        );
        ensure!(
            settings.password.len() <= 512 && !settings.password.contains(['\r', '\n', '\0']),
            "请填写单行数据库密码，最多 512 字节。"
        );
        Ok(settings)
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let directory = root.join("storage/pear-local");
        DirBuilder::new().recursive(true).mode(0o700).create(&directory)?;
        let metadata = directory.symlink_metadata()?;
        ensure!(
            metadata.is_dir() && metadata.permissions().mode() & 0o077 == 0,
            "数据库配置目录应为仅本人可访问的普通目录。"
        );
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join("settings.json"))?;
        serde_json::to_writer_pretty(&mut file, self)?;
        writeln!(file)?;
        Ok(())
    }

    pub fn load(directory: &Path) -> Result<Self> {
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
            Err(err) if err.kind() == io::ErrorKind::NotFound => Value::Object(Default::default()),
            Err(err) => return Err(err).context("无法读取 settings.json。"),
        };
        let fields = data.as_object_mut().context("settings.json 须为 JSON 对象。")?;
        for (key, env) in [("db_port", "PEAR_PG_PORT"), ("http_port", "PEAR_PORT")] {
            if let Ok(value) = std::env::var(env) {
                fields.insert(key.to_owned(), Value::String(value));
            }
        }
        Self::parse(data)
    }

    pub fn url(&self, password: &str) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!(
            "postgres://{}:{}@{}:{}/{}",
            self.username,
            urlencoding::encode(password),
            host,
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
