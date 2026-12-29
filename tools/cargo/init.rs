//! Create a project from the same staged tree for both command-line and browser input.
mod admin;
mod market;
mod theme;
mod wizard;

use admin::Admin;
pub(crate) use admin::{prepare_for_start, AdminArgs};

use crate::plugins::{self, Catalog};
pub(crate) use crate::read_password;
use crate::settings::{Driver, Settings};
use crate::templates::driver;
use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use market::Market;
use rustix::fs::{renameat_with, RenameFlags, CWD};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use walkdir::WalkDir;

#[derive(Args)]
pub struct InitArgs {
    /// 新项目目录，默认在当前路径下创建 my-admin
    directory: Option<PathBuf>,
    /// 系统显示名称，留空时使用项目目录名
    #[arg(long, default_value = "", hide_default_value = true, help_heading = "项目设置")]
    display_name: String,
    /// 随项目启用的主题 ID 或本地 ZIP 路径，默认梨青
    #[arg(long)]
    theme: Option<String>,
    /// 单独指定前台主题 ID 或 ZIP，此时 --theme 仅设置后台
    #[arg(long)]
    frontend_theme: Option<String>,
    /// 仅打印选择页地址
    #[arg(long, group = "selection")]
    no_open: bool,
    /// 生成全部内置模块和插件，不下载市场插件
    #[arg(long, group = "selection")]
    all: bool,
    /// 仅生成核心后台
    #[arg(long, group = "selection")]
    minimal: bool,
    /// 用逗号分隔插件 ID，通过 plugin list 查看可用插件
    #[arg(long = "plugins", visible_alias = "modules", group = "selection")]
    modules: Option<String>,
    /// 指定插件市场，优先于 PEAR_MARKETPLACE_URL 和构建时的默认市场
    #[arg(long, conflicts_with_all = ["minimal", "all", "no_marketplace"])]
    marketplace_url: Option<String>,
    /// 跳过插件市场，仅使用脚手架内置插件
    #[arg(long)]
    no_marketplace: bool,
    #[command(flatten, next_help_heading = "后台管理员（命令行创建）")]
    admin: AdminArgs,
    #[command(flatten, next_help_heading = "数据库和 Redis（命令行创建）")]
    connection: Connection,
}

const OFFICIAL_MARKET: &str = "https://pear.davidhsiang.top/marketplace/";

#[derive(Debug, PartialEq)]
enum Marketplace {
    Offline,
    Explicit(String),
    Default(&'static str),
}

impl InitArgs {
    fn marketplace(&self, environment: Option<&std::ffi::OsStr>, default: Option<&'static str>) -> Result<Marketplace> {
        // The market builder uses --all to produce archives from pristine templates.
        if self.no_marketplace || self.minimal || self.all {
            return Ok(Marketplace::Offline);
        }
        if let Some(url) = &self.marketplace_url {
            return Ok(Marketplace::Explicit(url.clone()));
        }
        if let Some(url) = environment.filter(|url| !url.is_empty()) {
            return Ok(Marketplace::Explicit(
                url.to_str()
                    .context("PEAR_MARKETPLACE_URL 必须是有效的 UTF-8 地址。")?
                    .to_owned(),
            ));
        }
        if let Some(url) = default.filter(|url| !url.is_empty()) {
            return Ok(Marketplace::Default(url));
        }
        if self.modules.is_some() {
            return Ok(Marketplace::Offline);
        }
        Ok(Marketplace::Default(OFFICIAL_MARKET))
    }
}

#[derive(Args, Default, PartialEq)]
struct Connection {
    /// 数据库驱动，默认 postgres
    #[arg(long = "db-driver", value_parser = ["postgres", "sqlite", "mysql"])]
    driver: Option<String>,
    /// 本机独立实例或已有 PostgreSQL
    #[arg(long = "db-mode", value_parser = ["local", "external"])]
    mode: Option<String>,
    /// PostgreSQL 或 MySQL 主机名或 IP，默认 127.0.0.1
    #[arg(long = "db-host")]
    host: Option<String>,
    /// 数据库端口，PostgreSQL 默认 15433（本机）或 5432，MySQL 默认 3306
    #[arg(long)]
    db_port: Option<String>,
    /// 专用数据库名，默认 pear_app，SQLite 文件名默认 pear_app.sqlite
    #[arg(long = "db-name")]
    database: Option<String>,
    /// 数据库用户名，PostgreSQL 默认 pear_local，MySQL 默认 root
    #[arg(long = "db-user")]
    username: Option<String>,
    /// 从标准输入读取一行密码，本机默认自动生成
    #[arg(long)]
    db_password_stdin: bool,
    /// 命令行创建时的应用端口，默认 18082
    #[arg(long = "port", help_heading = "项目设置")]
    http_port: Option<String>,
    /// 使用 Redis 存储会话和缓存
    #[arg(long)]
    redis: bool,
    /// Redis 主机名或 IP，默认 127.0.0.1
    #[arg(long, requires = "redis")]
    redis_host: Option<String>,
    /// Redis 端口，默认 6379
    #[arg(long, requires = "redis")]
    redis_port: Option<String>,
    /// Redis ACL 用户名
    #[arg(long, requires = "redis")]
    redis_user: Option<String>,
    /// 从标准输入读取 Redis 密码（数据库密码之后，管理员密码之前）
    #[arg(long, requires = "redis")]
    redis_password_stdin: bool,
    /// Redis 会话库号，默认 0
    #[arg(long, requires = "redis")]
    redis_db: Option<String>,
    /// Redis 缓存库号，默认 1
    #[arg(long, requires = "redis")]
    redis_cache_db: Option<String>,
}

impl Connection {
    fn settings(self) -> Result<Option<Settings>> {
        if self == Self::default() {
            return Ok(None);
        }
        let mut fields = Map::new();
        if self.db_password_stdin {
            fields.insert(
                "password".into(),
                Value::String(read_password(io::stdin().lock(), "数据库")?),
            );
        } else if self.mode.as_deref() == Some("external") || self.driver.as_deref() == Some("mysql") {
            ensure!(
                io::stdin().is_terminal(),
                "请用 --db-password-stdin 从标准输入读取数据库密码。"
            );
            fields.insert(
                "password".into(),
                Value::String(rpassword::prompt_password("数据库密码：")?),
            );
        }
        if self.redis {
            let mut redis = Map::new();
            if self.redis_password_stdin {
                redis.insert(
                    "password".into(),
                    Value::String(read_password(io::stdin().lock(), "Redis")?),
                );
            }
            for (name, value) in [
                ("host", self.redis_host),
                ("port", self.redis_port),
                ("username", self.redis_user),
                ("db", self.redis_db),
                ("cache_db", self.redis_cache_db),
            ] {
                if let Some(value) = value {
                    redis.insert(name.to_owned(), Value::String(value));
                }
            }
            fields.insert("redis".into(), Value::Object(redis));
        }
        for (name, value) in [
            ("driver", self.driver),
            ("mode", self.mode),
            ("host", self.host),
            ("db_port", self.db_port),
            ("database", self.database),
            ("username", self.username),
            ("http_port", self.http_port),
        ] {
            if let Some(value) = value {
                fields.insert(name.to_owned(), Value::String(value));
            }
        }
        Settings::parse(Value::Object(fields)).map(Some)
    }
}

fn destination(directory: &Path) -> Result<(PathBuf, String)> {
    let expanded = if let Ok(relative) = directory.strip_prefix("~") {
        PathBuf::from(env::var_os("HOME").context("无法确定用户目录。")?).join(relative)
    } else {
        directory.to_owned()
    };
    let name = expanded
        .file_name()
        .and_then(|s| s.to_str())
        .context("请指定一个新的项目目录。")?;
    let parent = expanded
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent
        .canonicalize()
        .with_context(|| format!("无法打开项目父目录 {}", parent.display()))?;
    ensure!(parent.is_dir(), "请指定有效的项目父目录。");
    Ok((parent, name.to_owned()))
}

fn instructions(dest: &Path) -> String {
    let path = match env::current_dir() {
        Ok(cwd) if dest.parent() == Some(&cwd) => dest.strip_prefix(&cwd).unwrap_or(dest),
        _ => dest,
    };
    let directory = path.to_string_lossy();
    let quoted = if directory
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        directory.into_owned()
    } else {
        format!("'{}'", directory.replace('\'', "'\\''"))
    };
    format!("cd {quoted}\npear-admin-laravel start")
}

fn public_market_url(explicit: Option<String>) -> Result<String> {
    if let Some(url) = explicit {
        return Ok(url);
    }
    if let Some(url) = env::var_os("PEAR_MARKETPLACE_URL").filter(|value| !value.is_empty()) {
        return url.into_string().map_err(|_| anyhow::anyhow!("市场地址须为 UTF-8。"));
    }
    Ok(option_env!("PEAR_DEFAULT_MARKETPLACE_URL")
        .filter(|url| !url.is_empty())
        .unwrap_or(OFFICIAL_MARKET)
        .to_owned())
}

pub(crate) fn market_plugin(
    id: &str,
    url: Option<String>,
    driver: Driver,
    mut packages: Catalog,
    folder: &Path,
) -> Result<plugins::Plugin> {
    let url = public_market_url(url)?;
    let market = Market::load(Some(&url), &mut packages)?.context("无法读取指定的市场目录。")?;
    ensure!(market.contains(id), "市场中未找到已上架的免费插件 {id}。");
    market.check_selection(&BTreeSet::from([id.to_owned()]), driver)?;
    market.install(&packages[id], driver, folder)
}

pub fn run(args: InitArgs, templates: &Path) -> Result<()> {
    let batch = args.all || args.minimal || args.modules.is_some();
    ensure!(!batch || args.directory.is_some(), "非交互模式需指定项目目录。");
    ensure!(
        batch || (args.connection == Connection::default() && args.admin == AdminArgs::default()),
        "命令行配置端口、数据库、Redis 或管理员时请同时指定 --minimal、--all 或 --plugins。也可直接运行 init 在浏览器中配置。"
    );
    let (parent, name) = destination(args.directory.as_deref().unwrap_or(Path::new("my-admin")))?;
    let display_name = display_name(&args.display_name)?;
    let source = args.marketplace(
        env::var_os("PEAR_MARKETPLACE_URL").as_deref(),
        option_env!("PEAR_DEFAULT_MARKETPLACE_URL"),
    )?;
    ensure!(
        batch || (args.theme.is_none() && args.frontend_theme.is_none()),
        "非交互指定主题请同时使用 --minimal、--all 或 --plugins"
    );
    let theme_url = if args.no_marketplace {
        None
    } else {
        let url = args
            .marketplace_url
            .clone()
            .or_else(|| env::var("PEAR_THEME_MARKETPLACE_URL").ok().filter(|s| !s.is_empty()));
        Some(public_market_url(url)?)
    };
    let settings = args.connection.settings()?;
    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = interrupted.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    let mut packages = plugins::discover(&templates.join("plugins"))?;
    let mut confirm_builtin = false;
    let market = match source {
        Marketplace::Offline => None,
        Marketplace::Explicit(url) => {
            Market::load(Some(&url), &mut packages).context("无法读取指定的插件市场，请检查市场地址后重试。")?
        }
        Marketplace::Default(url) => match Market::load_default(url, &mut packages) {
            Ok(market) => market,
            Err(error) if !batch => {
                eprintln!("无法读取默认插件市场。{error:#}\n可在向导中选择使用内置插件，或按 Ctrl+C 后重新运行 init。");
                confirm_builtin = true;
                None
            }
            Err(error) => {
                return Err(error).context(
                    "无法读取默认插件市场。请重试，或确认所选插件均为内置插件后，在原命令中添加 --no-marketplace。",
                )
            }
        },
    };
    let project = Project {
        parent,
        core: templates.join("core"),
        packages,
        market,
        theme_url: if confirm_builtin { None } else { theme_url },
        confirm_builtin,
        interrupted,
    };
    let dest = if batch {
        let modules = if args.all {
            project.packages.keys().cloned().collect()
        } else if let Some(names) = args.modules {
            names.split(',').map(|id| id.trim().to_owned()).collect()
        } else {
            BTreeSet::new()
        };
        let admin = args.admin.read()?;
        let theme = theme::Bundle::from_cli(
            args.theme.as_deref(),
            args.frontend_theme.as_deref(),
            project.theme_url.as_deref(),
        )?;
        let dest = project.create(&name, display_name, &modules, settings, admin.as_ref(), theme)?;
        if admin.is_none() {
            eprintln!(
                "尚未设置后台管理员。请在终端首次启动时设置，或创建时使用 --admin-user 和 --admin-password-stdin。"
            );
        }
        dest
    } else {
        wizard::serve(&project, &name, display_name, !args.no_open)?
    };
    println!("项目已创建于 {}\n\n{}", dest.display(), instructions(&dest));
    Ok(())
}

pub(crate) fn development(parent: &Path, port: u16, admin: AdminArgs) -> Result<PathBuf> {
    let admin = admin
        .read()?
        .context("首次运行请在终端设置开发管理员，或使用 --admin-user 和 --admin-password-stdin。")?;
    let settings = Settings::parse(serde_json::json!({"driver":"sqlite","http_port":port}))?;
    let templates = crate::templates::load(true)?;
    let project = Project {
        parent: parent.to_owned(),
        core: templates.path().join("core"),
        packages: Catalog::new(),
        market: None,
        theme_url: None,
        confirm_builtin: false,
        interrupted: Arc::new(AtomicBool::new(false)),
    };
    project.create(
        "host",
        "Pear Admin · 插件开发",
        &BTreeSet::new(),
        Some(settings),
        Some(&admin),
        None,
    )
}

struct Project {
    parent: PathBuf,
    core: PathBuf,
    packages: Catalog,
    market: Option<Market>,
    theme_url: Option<String>,
    confirm_builtin: bool,
    interrupted: Arc<AtomicBool>,
}

fn display_name(value: &str) -> Result<&str> {
    let name = value.trim();
    ensure!(
        name.chars().count() <= 64 && !name.chars().any(|c| c.is_control() || matches!(c, '<' | '>')),
        "系统显示名称最多 64 个字符，不能包含控制字符或尖括号。"
    );
    Ok(name)
}

pub(crate) fn validate(name: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&name.len())
            && name.as_bytes()[0].is_ascii_lowercase()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'),
        "项目目录名须以小写字母开头，最多 64 位，可用小写字母、数字、短横线和下划线。"
    );
    ensure!(
        !matches!(
            name,
            "deps" | "examples" | "build" | "incremental" | "test" | "proc-macro"
        ),
        "项目目录名与 Cargo 保留名称冲突。"
    );
    Ok(())
}

impl Project {
    fn check_cancel(&self) -> Result<()> {
        ensure!(!self.interrupted.load(Ordering::Relaxed), "已取消创建项目。");
        Ok(())
    }

    fn checked_destination(&self, name: &str) -> Result<PathBuf> {
        validate(name)?;
        let dest = self.parent.join(name);
        ensure!(
            !dest.try_exists()? && !dest.is_symlink(),
            "{name} 已存在，请换一个项目目录名。"
        );
        Ok(dest)
    }

    fn copy_core(&self, root: &Path) -> Result<()> {
        for entry in WalkDir::new(&self.core).follow_root_links(false) {
            self.check_cancel()?;
            let entry = entry?;
            let dest = root.join(entry.path().strip_prefix(&self.core)?);
            if entry.file_type().is_dir() {
                fs::create_dir(&dest)?;
            } else if entry.file_type().is_file() {
                fs::copy(entry.path(), &dest)?;
            } else {
                bail!("核心模板不能包含符号链接或特殊文件 {}", entry.path().display());
            }
        }
        Ok(())
    }

    fn create(
        &self,
        name: &str,
        display_name: &str,
        modules: &BTreeSet<String>,
        settings: Option<Settings>,
        admin: Option<&Admin>,
        theme: Option<theme::Bundle>,
    ) -> Result<PathBuf> {
        let dest = self.checked_destination(name)?;
        plugins::validate(&self.packages, modules)?;
        let driver = settings.as_ref().map(|s| s.driver).unwrap_or_default();
        if let Some(market) = &self.market {
            market.check_selection(modules, driver)?;
        }
        let stage = tempfile::Builder::new()
            .prefix(".pear-init-")
            .tempdir_in(&self.parent)?;
        let root = stage.path().join(name);
        self.copy_core(&root)?;
        driver::core(&root, driver, settings.as_ref().is_some_and(|s| s.redis.is_some()))?;
        let folder = root.join("plugins");
        fs::create_dir(&folder)?;
        for key in modules {
            self.check_cancel()?;
            let plugin = &self.packages[key];
            if let Some(market) = self.market.as_ref().filter(|m| m.contains(key)) {
                market.install(plugin, driver, &folder)?;
            } else {
                let path = folder.join(key);
                plugins::copy_plugin(plugin, &path)?;
                driver::plugin(&path, key, driver)?;
            }
        }
        let enabled = plugins::defaults(&plugins::discover(&folder)?)?;
        plugins::save_enabled(&folder, &enabled)?;
        let mut marker = serde_json::json!({
            "format": 2,
            "display_name": if display_name.is_empty() { name } else { display_name },
        });
        if driver != Driver::Postgres {
            marker["driver"] = serde_json::json!(driver);
        }
        fs::write(root.join("pear-project.json"), serde_json::to_vec(&marker)?)?;
        for file in ["Cargo.toml", "package-lock.json"] {
            let path = root.join(file);
            let text = fs::read_to_string(&path)?;
            ensure!(text.contains("\"pear-admin-laravel\""), "核心模板 {file} 缺少包名。");
            fs::write(
                &path,
                text.replacen("\"pear-admin-laravel\"", &format!("\"{name}\""), 1),
            )?;
        }
        plugins::sync(&root)?;
        if let Some(settings) = settings {
            settings.save(&root)?;
        }
        if let Some(admin) = admin {
            admin.save(&root)?;
        }
        if let Some(theme) = theme {
            theme.install(&root)?;
        }
        let readme = root.join("README.md");
        fs::write(&readme, fs::read_to_string(&readme)?.replace("__PROJECT__", name))?;
        self.check_cancel()?;
        // Publish in one filesystem operation, including when a second init races us.
        renameat_with(CWD, &root, CWD, &dest, RenameFlags::NOREPLACE)
            .with_context(|| format!("无法创建项目 {}。请确认目标目录不存在。", dest.display()))?;
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::os::unix::fs::symlink;

    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        args: InitArgs,
    }

    #[test]
    fn argument_modes_and_aliases() -> Result<()> {
        for (a, b) in [
            ("--minimal", "--all"),
            ("--all", "--no-open"),
            ("--minimal", "--plugins=mail"),
        ] {
            assert!(Command::try_parse_from(["init", "demo", a, b]).is_err());
        }
        for alias in ["--plugins", "--modules"] {
            let init = Command::try_parse_from(["init", "demo", alias, "mail,dict", "--db-port", "15999"])?.args;
            assert_eq!(init.modules.as_deref(), Some("mail,dict"));
            assert_eq!(init.connection.settings()?.unwrap().db_port, 15999);
        }
        let prompt = Command::try_parse_from(["init", "--no-open"])?.args;
        assert!(prompt.no_open && prompt.connection.settings()?.is_none());
        Ok(())
    }

    #[test]
    fn marketplace_choice_respects_overrides_and_offline_modes() -> Result<()> {
        let environment = Some(std::ffi::OsStr::new("environment"));
        let default = Some("default");
        let cli = Command::try_parse_from(["init", "--marketplace-url=cli"])?.args;
        assert_eq!(
            cli.marketplace(environment, default)?,
            Marketplace::Explicit("cli".into())
        );
        for offline in ["--all", "--minimal", "--no-marketplace"] {
            let args = Command::try_parse_from(["init", "demo", offline])?.args;
            assert_eq!(args.marketplace(environment, default)?, Marketplace::Offline);
        }
        let args = Command::try_parse_from(["init", "demo", "--plugins=dict"])?.args;
        assert_eq!(
            args.marketplace(environment, default)?,
            Marketplace::Explicit("environment".into())
        );
        assert_eq!(args.marketplace(None, default)?, Marketplace::Default("default"));
        assert_eq!(args.marketplace(None, None)?, Marketplace::Offline);
        for command in [vec!["init"], vec!["init", "demo", "--no-open"]] {
            let wizard = Command::try_parse_from(command)?.args;
            assert_eq!(wizard.marketplace(None, default)?, Marketplace::Default("default"));
            assert_eq!(
                wizard.marketplace(None, None)?,
                Marketplace::Default("https://pear.davidhsiang.top/marketplace/")
            );
        }
        Ok(())
    }

    #[test]
    fn password_input_is_one_bounded_line() -> Result<()> {
        assert_eq!(read_password("  空格 \r\nsecond".as_bytes(), "管理员")?, "  空格 ");
        assert_eq!(read_password("x".repeat(512).as_bytes(), "数据库")?.len(), 512);
        assert!(read_password("x".repeat(513).as_bytes(), "数据库").is_err());
        assert!(read_password("".as_bytes(), "管理员").is_err());
        Ok(())
    }

    #[test]
    fn display_names_are_independent_of_directory_names() -> Result<()> {
        assert_eq!(display_name("  Test Admin 1.0  ")?, "Test Admin 1.0");
        assert_eq!(display_name("运营 & 销售")?, "运营 & 销售");
        assert_eq!(display_name("   ")?, "");
        assert!(display_name(&"名".repeat(64)).is_ok());
        for value in ["<script>", "line\nbreak", &"名".repeat(65)] {
            assert!(display_name(value).is_err());
        }
        assert!(validate("Test Admin 1.0").is_err());
        Ok(())
    }

    #[test]
    fn project_names_and_quoted_paths() {
        for bad in [
            "",
            "-name",
            "_name",
            "Demo",
            "../escape",
            "a/b",
            "test",
            "build",
            "proc-macro",
            &"x".repeat(65),
        ] {
            assert!(validate(bad).is_err(), "{bad}");
        }
        assert!(validate("a_1-x").is_ok());
        assert_eq!(
            instructions(Path::new("/tmp/one's workspace/demo")),
            "cd '/tmp/one'\\''s workspace/demo'\npear-admin-laravel start"
        );
    }

    #[test]
    fn no_files_left_on_failure_cancellation_or_conflict() -> Result<()> {
        let work = tempfile::tempdir()?;
        let parent = work.path().join("projects");
        let core = work.path().join("core");
        fs::create_dir(&parent)?;
        fs::create_dir(&core)?;
        fs::write(core.join("unexpected"), "partial core")?;
        let project = Project {
            parent,
            core,
            packages: Catalog::new(),
            market: None,
            theme_url: None,
            confirm_builtin: false,
            interrupted: Arc::default(),
        };
        let attempt = || project.create("demo", "", &BTreeSet::new(), None, None, None);
        assert!(attempt().is_err());
        project.interrupted.store(true, Ordering::Relaxed);
        assert!(attempt().unwrap_err().to_string().contains("取消"));
        project.interrupted.store(false, Ordering::Relaxed);
        assert_eq!(fs::read_dir(&project.parent)?.count(), 0);
        let dest = project.parent.join("demo");
        fs::create_dir(&dest)?;
        assert!(attempt().unwrap_err().to_string().contains("已存在"));
        fs::remove_dir(&dest)?;
        symlink(project.parent.join("missing"), &dest)?;
        assert!(attempt().unwrap_err().to_string().contains("已存在"));
        assert!(dest.is_symlink());
        Ok(())
    }

    #[test]
    fn minimal_project_commits_as_one_directory() -> Result<()> {
        let work = tempfile::tempdir()?;
        let core = work.path().join("core");
        fs::create_dir_all(core.join("src"))?;
        fs::write(core.join("src/main.rs"), "fn main() {}")?;
        fs::write(core.join("Cargo.toml"), "[package]\nname = \"pear-admin-laravel\"\nversion = \"2.1.0\"\nedition = \"2021\"\n[dependencies]\n# BEGIN Pear dependencies\n# END Pear dependencies\n[workspace]\n")?;
        fs::write(core.join("package-lock.json"), r#"{"name":"pear-admin-laravel"}"#)?;
        fs::write(core.join("README.md"), "# __PROJECT__")?;
        let project = Project {
            parent: work.path().to_owned(),
            core,
            packages: Catalog::new(),
            market: None,
            theme_url: None,
            confirm_builtin: false,
            interrupted: Arc::default(),
        };
        let dest = project.create(
            "native-demo",
            "",
            &BTreeSet::new(),
            Some(Settings::default()),
            None,
            None,
        )?;
        let marker: Value = serde_json::from_slice(&fs::read(dest.join("pear-project.json"))?)?;
        assert_eq!(marker["display_name"], "native-demo");
        assert_eq!(fs::read_to_string(dest.join("README.md"))?, "# native-demo");
        assert_eq!(
            fs::read_to_string(dest.join("package-lock.json"))?,
            r#"{"name":"native-demo"}"#
        );
        assert!(fs::read_to_string(dest.join("Cargo.lock"))?.contains("native-demo"));
        assert_eq!(fs::read_to_string(dest.join("plugins/enabled.json"))?.trim(), "[]");
        assert!(dest.join("storage/pear-local/settings.json").is_file());
        assert_eq!(fs::read_dir(work.path())?.count(), 2);
        Ok(())
    }
}
