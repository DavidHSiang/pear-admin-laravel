//! Pear Admin's native command-line interface. Project data stays in the selected project.
#[cfg(unix)]
mod init;
#[cfg(unix)]
mod local;
mod market;
mod plugins;
#[cfg(unix)]
mod release;
#[cfg(unix)]
mod settings;
#[cfg(unix)]
mod templates;
#[cfg_attr(windows, allow(dead_code))]
mod theme_catalog;
#[cfg_attr(windows, allow(dead_code))]
mod theme_package;
#[cfg(unix)]
pub mod theme_store;

#[cfg(unix)]
use anyhow::Context;
use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
#[cfg(unix)]
use std::ffi::OsString;
use std::io::BufRead;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[cfg(unix)]
const NAME: &str = env!("CARGO_PKG_NAME");
#[cfg(unix)]
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(
    version,
    about = "创建和管理 Pear Admin · Laravel for Rust 项目",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// 登录插件市场，在本机各项目间复用有效会话
    Login(market::LoginArgs),
    /// 清除本机用户在指定市场的登录状态，不影响其他设备
    Logout(market::MarketArgs),
    /// 设置数据库和管理员，从插件市场按需勾选，或指定插件在终端创建
    #[cfg(unix)]
    Init(Box<init::InitArgs>),
    /// 在当前项目根目录构建、迁移并启动后台
    #[cfg(unix)]
    Start,
    /// 停止当前项目的应用和插件服务
    #[cfg(unix)]
    Stop {
        /// 同时停止项目专用 PostgreSQL，保留数据，不停止外接数据库
        #[arg(long)]
        all: bool,
    },
    /// 启动项目专用 PostgreSQL 或检查选定的数据库连接
    #[cfg(unix)]
    Db,
    /// 停止服务并永久删除生成的项目
    #[cfg(unix)]
    Destroy {
        directory: PathBuf,
        /// 仅预览目录和删除范围
        #[arg(long, conflicts_with = "yes")]
        dry_run: bool,
        /// 跳过目录名确认，仍校验项目与服务归属
        #[arg(long)]
        yes: bool,
    },
    /// 开发、打包和发布功能插件或主题
    Plugin(plugins::PluginArgs),
    /// 管理当前项目的前后台主题，切换外观无需重启
    #[cfg(unix)]
    Theme(plugins::ThemeArgs),
    /// 复制当前原生命令到指定目录
    #[cfg(unix)]
    Install {
        /// 安装目录，默认 ~/.local/bin
        #[arg(long)]
        bin_dir: Option<PathBuf>,
        /// 备份并升级已安装的脚手架
        #[arg(long)]
        upgrade: bool,
    },
    /// 按安装来源升级脚手架（Cargo 使用 crates.io，独立安装使用 GitHub Release）
    #[cfg(unix)]
    Update {
        /// 只检查对应来源的最新稳定版，不安装
        #[arg(long)]
        check: bool,
    },
    /// 在隔离的测试数据库上运行测试
    #[cfg(unix)]
    Test {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// 使用当前工程的数据库执行应用命令
    #[cfg(unix)]
    Artisan {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    #[cfg(unix)]
    #[command(name = "__mailbox", hide = true)]
    Mailbox { port: OsString, folder: OsString },
}

pub(crate) fn read_password(reader: impl BufRead, label: &str) -> Result<String> {
    let mut line = String::new();
    // Only one line, up to 512 bytes of password plus CRLF.
    ensure!(reader.take(514).read_line(&mut line)? != 0, "没有读到{label}密码。");
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    ensure!(line.len() <= 512, "请填写单行{label}密码，最多 512 字节。");
    Ok(line)
}

#[cfg(unix)]
fn open_browser(url: String) {
    use std::process::{Command, Stdio};
    std::thread::spawn(move || {
        let browser = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let result = Command::new(browser)
            .arg(&url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !result.is_ok_and(|status| status.success()) {
            eprintln!("无法启动默认浏览器，请手动打开 {url}");
        }
    });
}

#[cfg(unix)]
fn require_root(root: &Path) -> Result<()> {
    let marker = root.join("pear-project.json");
    ensure!(
        marker.is_file() && !marker.is_symlink(),
        "请在含 pear-project.json 的 Pear Admin v2 项目根目录中运行。"
    );
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(marker)?).context("项目标记无效")?;
    ensure!(
        state["format"] == 2 && state.get("files").is_none_or(|v| v.is_object()),
        "项目格式不兼容，请使用对应版本的脚手架。"
    );
    Ok(())
}

fn dispatch(cli: Cli) -> Result<()> {
    let root = std::env::current_dir()?;
    match cli.command {
        Action::Login(args) => market::login(args),
        Action::Logout(args) => market::logout(args),
        #[cfg(unix)]
        Action::Init(args) => init::run(*args, templates::load(true)?.path()),
        #[cfg(unix)]
        Action::Theme(args) => args.run(&root),
        #[cfg(windows)]
        Action::Plugin(args) => plugins::run(args, &root),
        #[cfg(unix)]
        Action::Plugin(args) => {
            let library = args.needs_library().then(|| templates::load(false)).transpose()?;
            let path = library.as_ref().map(|l| l.path().join("plugins")).unwrap_or_default();
            plugins::run(args, &root, &path)
        }
        #[cfg(unix)]
        Action::Destroy {
            directory,
            yes,
            dry_run,
        } => local::destroy(&directory, yes, dry_run),
        #[cfg(unix)]
        Action::Install { bin_dir, upgrade } => release::install(bin_dir, upgrade),
        #[cfg(unix)]
        Action::Update { check } => release::update(check),
        #[cfg(unix)]
        Action::Mailbox { port, folder } => local::run(&root, "__mailbox", &[port, folder]),
        #[cfg(unix)]
        action => {
            require_root(&root)?;
            let (name, args) = match action {
                Action::Start => ("start", vec![]),
                Action::Stop { all } => ("stop", if all { vec!["--all".into()] } else { vec![] }),
                Action::Db => ("db", vec![]),
                Action::Test { mut args } => {
                    // clap consumes an initial delimiter. Cargo needs it to pass flags to libtest.
                    if std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("--")) {
                        args.insert(0, "--".into());
                    }
                    ("test", args)
                }
                Action::Artisan { args } => ("artisan", args),
                _ => unreachable!(),
            };
            local::run(&root, name, &args)
        }
    }
}

fn main() -> ExitCode {
    #[cfg(unix)]
    release::identify();
    match dispatch(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("操作失败。{err:#}");
            ExitCode::FAILURE
        }
    }
}
