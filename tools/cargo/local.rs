//! Project-local runtime shared by the installed CLI and tools/pear-local.
mod mail;
mod postgres;
mod remove;
mod service;
pub(crate) use service::{lock_application, private};

pub use remove::destroy;

use crate::settings::{Driver, Settings};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use mail::Mailbox;
use serde::{Deserialize, Serialize};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[derive(Serialize, Deserialize)]
struct Instance {
    key: String,
    db_secret: String,
}

fn instance(root: &Path) -> Result<Instance> {
    let private = service::private(root)?;
    if !private.try_exists()? {
        DirBuilder::new().mode(0o700).create(&private)?;
    }
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&private)?;
    let metadata = dir.metadata()?;
    ensure!(
        metadata.uid() == unsafe { libc::getuid() } && metadata.mode() & 0o022 == 0,
        "storage/pear-local 须为当前用户拥有的私有目录，权限为 700。"
    );
    // Some v2.0 projects created this directory with the user's ordinary umask.
    if metadata.mode() & 0o077 != 0 {
        dir.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    let marker = private.join("instance.json");
    if !marker.try_exists()? && !marker.is_symlink() {
        let result = Instance {
            key: format!("base64:{}", STANDARD.encode(rand::random::<[u8; 32]>())),
            db_secret: hex::encode(rand::random::<[u8; 24]>()),
        };
        let output = tempfile::NamedTempFile::new_in(private)?;
        serde_json::to_writer(output.as_file(), &result)?;
        output.persist_noclobber(marker)?;
        return Ok(result);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&marker)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.mode() & 0o077 == 0,
        "请检查 instance.json 的文件类型和权限。"
    );
    let instance: Instance = serde_json::from_reader(file).context("instance.json 格式有误，请检查本机实例密钥。")?;
    ensure!(
        !instance.key.is_empty() && !instance.db_secret.is_empty(),
        "instance.json 格式有误，请检查本机实例密钥。"
    );
    Ok(instance)
}

fn package_name(root: &Path) -> Result<String> {
    let cargo: toml::Table = toml::from_str(&fs::read_to_string(root.join("Cargo.toml"))?)?;
    let name = cargo
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .context("无法确认 Cargo 项目名称。")?;
    ensure!(
        Path::new(name).file_name() == Some(OsStr::new(name)),
        "无效的 Cargo 项目名称。"
    );
    Ok(name.to_owned())
}

struct Redis {
    url: String,
    db: u16,
    cache_db: u16,
    prefix: String,
}

struct Runtime<'a> {
    root: &'a Path,
    port: u16,
    database: String,
    driver: Driver,
    redis: Option<Redis>,
    key: String,
    mail: Option<Mailbox>,
}

fn uses_local_marketplace(root: &Path, get: impl Fn(&str) -> Option<OsString>) -> Result<bool> {
    // Match the host's Laravel configuration: process first, then the first assignment in .env.
    let contents = match fs::read_to_string(root.join(".env")) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let vars = dotenvy::from_read_iter(contents.trim_start_matches('\u{feff}').as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| anyhow::anyhow!("无法解析项目 .env，请检查配置格式。"))?;
    let setting = |key: &str| {
        get(key)
            .or_else(|| vars.iter().find(|(k, _)| k == key).map(|(_, v)| OsString::from(v)))
            .filter(|url| !url.is_empty())
    };
    let selected =
        |name| setting(name).is_some_and(|v| v.to_string_lossy().split(',').any(|id| id.trim() == "marketplace"));
    let enabled = root.join("plugins/enabled.json");
    if selected("PEAR_DISABLED_PLUGINS")
        || (enabled.try_exists()?
            && !selected("PEAR_PLUGINS")
            && !serde_json::from_slice::<Vec<String>>(&fs::read(enabled)?)?
                .iter()
                .any(|id| id == "marketplace"))
    {
        return Ok(false);
    }
    let manifest = root.join("plugins/marketplace/plugin.toml");
    let shared = setting("PEAR_MARKETPLACE_URL");
    if !manifest.try_exists()? {
        return Ok(shared.is_none());
    }
    let manifest: toml::Table = toml::from_str(&fs::read_to_string(manifest)?)?;
    let version = manifest
        .get("plugin")
        .and_then(|plugin| plugin.get("version"))
        .and_then(toml::Value::as_str)
        .context("无法确认市场入口插件版本。")?;
    if version.starts_with("1.0.") {
        return Ok(shared.is_none());
    }
    if let Some(admin) = setting("PEAR_ADMIN_MARKETPLACE_URL") {
        return Ok(admin == "local");
    }
    // cargo build inherits this process's environment, independent of the CLI's own compiled default.
    Ok(shared.is_none() && get("PEAR_DEFAULT_MARKETPLACE_URL").is_none_or(|url| url.is_empty()))
}

impl Runtime<'_> {
    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        if let Ok(exe) = env::current_exe() {
            command.env("PEAR_ADMIN_CLI", exe);
        }
        command
            .current_dir(self.root)
            .env("DATABASE_URL", &self.database)
            .env("DB_CONNECTION", self.driver.name())
            .env("APP_KEY", &self.key)
            .env("APP_ENV", "local")
            .env("APP_DEBUG", "false")
            .env("APP_URL", format!("http://localhost:{}", self.port))
            .env("SERVER_HOST", "127.0.0.1")
            .env("SERVER_PORT", self.port.to_string())
            .env("CACHE_STORE", "database")
            .env("SESSION_DRIVER", "database")
            .env("SESSION_LIFETIME", "10080")
            .env("SESSION_ENCRYPT", "true")
            .env("SESSION_EXPIRE_ON_CLOSE", "true")
            .env("INERTIA_SSR", "false");
        if let Some(redis) = &self.redis {
            command
                .env("REDIS_URL", &redis.url)
                .env("REDIS_DB", redis.db.to_string())
                .env("REDIS_CACHE_DB", redis.cache_db.to_string())
                .env("SESSION_DRIVER", "redis")
                .env("SESSION_CONNECTION", "default")
                .env("CACHE_STORE", "redis")
                .env("REDIS_CACHE_CONNECTION", "cache")
                .env("CACHE_PREFIX", &redis.prefix);
        }
        if let Some(mail) = &self.mail {
            mail.configure(&mut command);
        }
        command
    }

    fn start(&mut self, options: StartOptions) -> Result<()> {
        if self.root.join("marketplace/build.mjs").is_file()
            && self.root.join("tools/cargo/main.rs").is_file()
            && !self.root.join("public/marketplace/index.html").try_exists()?
            && uses_local_marketplace(self.root, |key| env::var_os(key))?
        {
            execute(Command::new("node").current_dir(self.root).arg("marketplace/build.mjs"))?;
        }
        if !self.root.join("node_modules").is_dir() {
            execute(Command::new("npm").current_dir(self.root).arg("ci"))?;
        }
        execute(Command::new("npm").current_dir(self.root).args(["run", "build"]))?;
        execute(self.command("cargo").args(["build", "--locked"]))?;
        let target = env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
        let binary = self.root.join(target).join("debug").join(package_name(self.root)?);
        execute(self.command(&binary).args(["migrate", "--force"]))?;
        if options.refresh_menu {
            // Menu migrations run once. Seed new permissions without resetting existing grants.
            execute(self.command(&binary).args(["admin", "init"]))?;
        }
        service::stop(self.root, false)?;
        check_port(self.root, self.port)?;
        let smtp = self.mail.as_mut().map(|m| m.start(self.root, self.port)).transpose()?;
        let mut serve = self.command(binary);
        serve.arg("serve").env_remove("PEAR_DEV_RELOAD");
        if let Some(stamp) = options.reload {
            serve.env("PEAR_DEV_RELOAD", stamp);
        }
        let mut app = service::Starting::launch(self.root, "application", &mut serve, Some(self.port))?;
        app.wait_ready("application", || live(self.port).unwrap_or(false))?;
        app.detach();
        if let Some(smtp) = smtp {
            smtp.detach();
        }
        println!("Pear Admin http://localhost:{}/", self.port);
        Ok(())
    }
}

fn execute(command: &mut Command) -> Result<()> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command.status().with_context(|| format!("无法运行 {program}。"))?;
    ensure!(status.success(), "{program} 执行失败（{status}），请检查上方提示。");
    Ok(())
}

fn check_port(root: &Path, port: u16) -> Result<()> {
    if TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err() && !service::owns_port(root, port)? {
        bail!("应用端口 {port} 不可用，请修改 settings.json 中的 http_port 或设置 PEAR_PORT。");
    }
    Ok(())
}

fn live(port: u16) -> Result<bool> {
    // Probe the loopback socket directly, independent of HTTP proxy settings.
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    write!(
        stream,
        "GET /api/version HTTP/1.0\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = String::new();
    stream.take(65536).read_to_string(&mut response)?;
    let (head, body) = response.split_once("\r\n\r\n").context("无效的 HTTP 响应。")?;
    Ok(head.split_whitespace().nth(1) == Some("200")
        && serde_json::from_str::<serde_json::Value>(body)?
            .get("laravel")
            .is_some_and(|value| !value.is_null()))
}

fn test_settings(mut settings: Settings, private: &Path, suite: &OsStr) -> Result<Settings> {
    settings.redis = None;
    match settings.driver {
        Driver::Postgres => return postgres::for_tests(settings, private, suite),
        Driver::Sqlite => {
            use sha2::{Digest, Sha256};
            let digest = hex::encode(Sha256::digest(suite.as_encoded_bytes()));
            settings.database = format!("pear_test_{}.sqlite", &digest[..12]);
        }
        Driver::Mysql => {
            let name = env::var("PEAR_TEST_MYSQL_DATABASE")
                .context("请创建独立的 MySQL 测试库，并设置 PEAR_TEST_MYSQL_DATABASE=pear_test_cli。")?;
            ensure!(
                name.starts_with("pear_test_")
                    && name.len() <= 64
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "MySQL 测试库名必须以 pear_test_ 开头，仅允许字母、数字和下划线，最多 64 字节。"
            );
            settings.database = name;
        }
    }
    Ok(settings)
}

fn sqlite_file(private: &Path, name: &str) -> Result<()> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(private.join(name))
        .context("无法打开 SQLite 数据库文件。")?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.nlink() == 1 && metadata.uid() == unsafe { libc::getuid() },
        "SQLite 数据库须为当前用户拥有的独立文件。"
    );
    Ok(())
}

pub fn run(root: &Path, action: &str, args: &[OsString]) -> Result<()> {
    run_action(root, action, args, StartOptions::default())
}

#[derive(Default)]
pub(crate) struct StartOptions {
    pub port: Option<u16>,
    pub refresh_menu: bool,
    pub reload: Option<String>,
}

pub(crate) fn start_dev(root: &Path, options: StartOptions) -> Result<()> {
    run_action(root, "start", &[], options)
}

fn run_action(root: &Path, action: &str, args: &[OsString], options: StartOptions) -> Result<()> {
    if action == "__mailbox" {
        return mail::serve(args);
    }
    let _lock = service::lock(root)?;
    if action == "stop" {
        ensure!(
            args.is_empty() || matches!(args,[arg] if arg=="--all"),
            "stop 仅支持 --all 参数。"
        );
        let all = !args.is_empty();
        service::stop(root, all)?;
        if all {
            println!("项目服务已停止，数据已保留。如有本机专用 PostgreSQL，也已停止。");
        } else {
            println!("项目服务已停止，数据库运行状态未改变。");
        }
        return Ok(());
    }
    ensure!(
        matches!(action, "test" | "artisan") || (matches!(action, "db" | "start") && args.is_empty()),
        "无效的服务命令或参数。"
    );
    let private = service::private(root)?;
    let mut settings = Settings::load(&private)?;
    if let Some(port) = options.port {
        settings.http_port = port;
    }
    if action == "test" {
        let suite = args
            .first()
            .map(OsString::as_os_str)
            .unwrap_or_else(|| OsStr::new("full"));
        settings = test_settings(settings, &private, suite)?;
    }
    if action == "start" {
        check_port(root, settings.http_port)?;
        crate::init::prepare_for_start(root)?;
    }
    let mail = Mailbox::configured(root)?;
    let config = instance(root)?;
    let password = if settings.password.is_empty() {
        &config.db_secret
    } else {
        &settings.password
    };
    match settings.driver {
        Driver::Postgres if settings.mode == "local" => postgres::start(root, &settings, password)?,
        Driver::Postgres if action == "db" => postgres::check_external(&settings)?,
        Driver::Sqlite => sqlite_file(&private, &settings.database)?,
        _ => {}
    }
    let redis = if let Some(redis) = &settings.redis {
        Some(Redis {
            url: redis.url()?,
            db: redis.db,
            cache_db: redis.cache_db,
            prefix: format!("{}:cache:", package_name(root)?),
        })
    } else {
        None
    };
    let mut runtime = Runtime {
        root,
        port: settings.http_port,
        database: settings.url(password),
        driver: settings.driver,
        redis,
        key: config.key,
        mail,
    };
    match action {
        "db" => {
            match settings.driver {
                Driver::Postgres => println!(
                    "PostgreSQL on {}:{}, database {}",
                    settings.host, settings.db_port, settings.database
                ),
                driver => {
                    execute(
                        runtime
                            .command("cargo")
                            .args(["run", "--locked", "--", "migrate:status", "-q"]),
                    )?;
                    println!("{} database {}", driver.name(), settings.database);
                }
            }
            Ok(())
        }
        "test" => {
            let mut cargo = runtime.command("cargo");
            cargo.args(["test", "--locked"]);
            if args.first().is_some_and(|arg| !arg.to_string_lossy().starts_with('-')) {
                cargo.arg("--test");
            }
            execute(cargo.args(args))
        }
        "artisan" => execute(runtime.command("cargo").args(["run", "--locked", "--"]).args(args)),
        "start" => runtime.start(options),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marketplace_build_follows_the_host_plugin_and_environment() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let plugin = root.join("plugins/marketplace");
        fs::create_dir_all(&plugin)?;
        let manifest = plugin.join("plugin.toml");
        let local = |admin: &str, shared: &str, default: &str| {
            uses_local_marketplace(root, |key| match key {
                "PEAR_ADMIN_MARKETPLACE_URL" => Some(admin.into()),
                "PEAR_MARKETPLACE_URL" => Some(shared.into()),
                "PEAR_DEFAULT_MARKETPLACE_URL" => Some(default.into()),
                _ => None,
            })
        };
        let remote = "https://example.org/index.html";
        fs::write(&manifest, "[plugin]\nversion = '1.0.0'")?;
        assert!(local(remote, "", remote)?);
        assert!(!local("local", remote, "")?);
        fs::write(&manifest, "[plugin]\nversion = '1.1.0'")?;
        assert!(local("", "", "")?);
        assert!(!local("", "", remote)?);
        assert!(!local("", remote, "")?);
        assert!(!local(remote, "", "")?);
        assert!(local("local", remote, remote)?);
        fs::write(root.join(".env"), "PEAR_ADMIN_MARKETPLACE_URL='local'\n")?;
        assert!(uses_local_marketplace(root, |key| {
            (key == "PEAR_MARKETPLACE_URL").then(|| remote.into())
        })?);
        assert!(!local(remote, "", "")?);
        fs::write(root.join(".env"), format!("PEAR_MARKETPLACE_URL={remote}\n"))?;
        assert!(!uses_local_marketplace(root, |_| None)?);
        fs::write(root.join(".env"), format!("PEAR_DEFAULT_MARKETPLACE_URL={remote}\n"))?;
        assert!(uses_local_marketplace(root, |_| None)?);
        fs::write(root.join("plugins/enabled.json"), r#"["appStore"]"#)?;
        assert!(!uses_local_marketplace(root, |_| None)?);
        assert!(uses_local_marketplace(root, |key| (key == "PEAR_PLUGINS").then(|| "marketplace".into()))?);
        fs::write(root.join("plugins/enabled.json"), r#"["marketplace"]"#)?;
        assert!(!uses_local_marketplace(root, |key| (key == "PEAR_DISABLED_PLUGINS")
            .then(|| "marketplace".into()))?);
        Ok(())
    }

    #[test]
    fn sqlite_test_files_are_private_and_do_not_share_the_application_database() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let app = Settings::parse(serde_json::json!({"driver":"sqlite","database":"sales.db","redis":{}}))?;
        let test = test_settings(app, directory.path(), OsStr::new("pear_access"))?;
        assert!(test.redis.is_none());
        assert!(test.database.starts_with("pear_test_") && test.database.ends_with(".sqlite"));
        sqlite_file(directory.path(), &test.database)?;
        assert!(!directory.path().join("sales.db").exists());
        let db = directory.path().join(&test.database);
        assert_eq!(db.metadata()?.mode() & 0o777, 0o600);
        std::os::unix::fs::symlink(db, directory.path().join("sales.db"))?;
        assert!(sqlite_file(directory.path(), "sales.db").is_err());
        Ok(())
    }

    #[test]
    fn runtime_selects_the_driver_and_routes_cache_and_sessions_to_redis() {
        let mut runtime = Runtime {
            root: Path::new("."),
            port: 18082,
            driver: Driver::Mysql,
            database: "mysql://localhost/app".into(),
            key: "test-key".into(),
            mail: None,
            redis: None,
        };
        let environment = |runtime: &Runtime<'_>| {
            runtime
                .command("cargo")
                .get_envs()
                .map(|(name, value)| {
                    (
                        name.to_string_lossy().into_owned(),
                        value.unwrap().to_string_lossy().into_owned(),
                    )
                })
                .collect::<std::collections::HashMap<_, _>>()
        };
        let plain = environment(&runtime);
        assert_eq!(plain["DB_CONNECTION"], "mysql");
        assert_eq!(plain["SESSION_DRIVER"], "database");
        assert_eq!(plain["CACHE_STORE"], "database");
        assert!(!plain.contains_key("REDIS_URL"));
        runtime.redis = Some(Redis {
            url: "redis://localhost:6380".into(),
            db: 3,
            cache_db: 6,
            prefix: "sales:cache:".into(),
        });
        let config = environment(&runtime);
        assert_eq!(config["SESSION_DRIVER"], "redis");
        assert_eq!(config["CACHE_STORE"], "redis");
        assert_eq!(config["REDIS_URL"], "redis://localhost:6380");
        assert_eq!(config["REDIS_DB"], "3");
        assert_eq!(config["REDIS_CACHE_DB"], "6");
        assert_eq!(config["CACHE_PREFIX"], "sales:cache:");
    }

    #[test]
    fn instance_credentials_are_private_persistent_and_project_specific() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("storage")).unwrap();
        let private = service::private(root).unwrap();
        fs::create_dir(&private).unwrap();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o755)).unwrap();
        let original = instance(root).unwrap();
        assert_eq!(private.metadata().unwrap().mode() & 0o777, 0o700);
        assert_eq!(private.join("instance.json").metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(original.db_secret.len(), 48);
        assert_eq!(
            STANDARD
                .decode(original.key.strip_prefix("base64:").unwrap())
                .unwrap()
                .len(),
            32
        );
        let second = instance(root).unwrap();
        assert_eq!(original.key, second.key);
        assert_eq!(original.db_secret, second.db_secret);
        fs::write(private.join("instance.json"), "{}").unwrap();
        assert!(instance(root).is_err());
    }
}
