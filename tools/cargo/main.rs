//! Pear Admin's native command-line interface. Project data stays in the selected project.
mod init;
mod local;
mod market;
mod plugins;
mod release;
mod settings;
mod templates;

use anyhow::{ensure, Context, Result};
use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const NAME: &str = env!("CARGO_PKG_NAME");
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
    /// 登录插件市场，保存当前用户的开发者会话
    Login(market::LoginArgs),
    /// 设置数据库和管理员，从插件市场按需勾选，或指定插件在终端创建
    Init(Box<init::InitArgs>),
    /// 在当前项目根目录构建、迁移并启动后台
    Start,
    /// 停止当前项目的应用和插件服务
    Stop {
        /// 同时停止项目专用 PostgreSQL，保留数据，不停止外接数据库
        #[arg(long)]
        all: bool,
    },
    /// 启动项目专用 PostgreSQL 或检查选定的数据库连接
    Db,
    /// 停止服务并永久删除生成的项目
    Destroy {
        directory: PathBuf,
        /// 仅预览目录和删除范围
        #[arg(long, conflicts_with = "yes")]
        dry_run: bool,
        /// 跳过目录名确认，仍校验项目与服务归属
        #[arg(long)]
        yes: bool,
    },
    /// 查看和管理源码插件
    Plugin(plugins::PluginArgs),
    /// 复制当前原生命令到指定目录
    Install {
        /// 安装目录，默认 ~/.local/bin
        #[arg(long)]
        bin_dir: Option<PathBuf>,
        /// 备份并升级已安装的脚手架
        #[arg(long)]
        upgrade: bool,
    },
    /// 按安装来源升级脚手架（Cargo 使用 crates.io，独立安装使用 GitHub Release）
    Update {
        /// 只检查对应来源的最新稳定版，不安装
        #[arg(long)]
        check: bool,
    },
    /// 在隔离的测试数据库上运行测试
    Test {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// 使用当前工程的数据库执行应用命令
    Artisan {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    #[command(name = "__mailbox", hide = true)]
    Mailbox { port: OsString, folder: OsString },
}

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
        Action::Init(args) => init::run(*args, templates::load(true)?.path()),
        Action::Plugin(args) => {
            let library = args.needs_library().then(|| templates::load(false)).transpose()?;
            let path = library.as_ref().map(|l| l.path().join("plugins")).unwrap_or_default();
            plugins::run(args, &root, &path)
        }
        Action::Destroy {
            directory,
            yes,
            dry_run,
        } => local::destroy(&directory, yes, dry_run),
        Action::Install { bin_dir, upgrade } => release::install(bin_dir, upgrade),
        Action::Update { check } => release::update(check),
        Action::Mailbox { port, folder } => local::run(&root, "__mailbox", &[port, folder]),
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
    release::identify();
    match dispatch(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("操作失败。{err:#}");
            ExitCode::FAILURE
        }
    }
}
