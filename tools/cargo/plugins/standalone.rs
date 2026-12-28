//! A plugin checkout owns its sources. Only copies are placed in the disposable development host.
use super::{check_id, example, theme, Kind};
use anyhow::{ensure, Context, Result};
use std::fs;
use std::path::Path;

#[cfg(unix)]
use {
    super::{archive, copy_tree, lifecycle, read_source, reload::Reload, sync, Plugin},
    crate::{init::AdminArgs, local, settings},
    clap::Args,
    rustix::fs::{renameat_with, RenameFlags, CWD},
    std::{
        collections::BTreeSet,
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, SystemTime},
    },
    walkdir::WalkDir,
};

#[cfg(unix)]
#[derive(Args)]
pub(super) struct DevArgs {
    /// 开发后台端口，首次默认从 18083 开始选择
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// 打开浏览器，监听源码并在重新构建成功后刷新页面，Ctrl+C 停止
    #[arg(long)]
    watch: bool,
    /// 不自动打开浏览器，保留页面自动刷新
    #[arg(long, requires = "watch")]
    no_open: bool,
    /// 停止此插件的开发服务，保留数据库和管理员
    #[arg(long, conflicts_with_all = ["port", "watch", "admin_user", "admin_password_stdin"])]
    stop: bool,
    #[command(flatten, next_help_heading = "首次创建开发后台")]
    admin: AdminArgs,
}

pub(super) fn init(parent: &Path, id: &str, kind: Kind, target: &str) -> Result<()> {
    check_id(id)?;
    ensure!(!super::excluded(Path::new(id)), "插件 ID {id} 是保留的目录名。");
    ensure!(
        kind == Kind::Theme || !matches!(id, "user" | "role" | "power" | "theme"),
        "示例路由 /system/{id}/ 与后台基础功能冲突，请更换插件 ID。"
    );
    ensure!(
        !installed_in_host(parent),
        "在后台内新建插件请使用 plugin make，独立插件请在项目外创建。"
    );
    let dest = parent.join(id);
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "{id} 已存在，未覆盖任何文件。"
    );
    let stage = tempfile::Builder::new().prefix(".pear-plugin-").tempdir_in(parent)?;
    let source = stage.path().join(id);
    if kind == Kind::Theme {
        theme::write(&source, id, target)?;
    } else {
        example::write(&source, id, true)?;
        write_readme(&source, id)?;
    }
    fs::write(
        source.join(".gitignore"),
        "/.pear-dev/\n/dist/\n/target/\n/node_modules/\n.env\n.env.*\n!.env.example\n",
    )?;
    #[cfg(unix)]
    let result = renameat_with(CWD, &source, CWD, &dest, RenameFlags::NOREPLACE);
    #[cfg(windows)]
    let result = move_new_directory(&source, &dest);
    result.with_context(|| format!("无法创建插件目录 {}", dest.display()))?;
    let next = match (cfg!(windows), kind) {
        (true, _) => "build",
        (_, Kind::Theme) => "dev --watch",
        _ => "dev",
    };
    println!(
        "已创建独立插件 {}\n\ncd {id}\npear-admin-laravel plugin {next}",
        dest.display()
    );
    Ok(())
}

fn write_readme(source: &Path, id: &str) -> Result<()> {
    let platform = if cfg!(windows) {
        "Windows 原生命令支持插件创建、打包与送审。以下开发后台和安装命令请在 WSL、Linux 或 macOS 中执行。\n\n"
    } else {
        ""
    };
    fs::write(
        source.join("README.md"),
        format!(
            r#"# {id}

{platform}在本目录执行 `pear-admin-laravel plugin dev --watch`，首次启动请设置开发管理员。
服务就绪后会自动打开浏览器，登录后打开「系统管理」中的 `{id}`，页面地址为 `/system/{id}/`。
重新构建成功后页面自动刷新。如需手动打开浏览器，使用 `--watch --no-open`。

- 在 `src/mod.rs` 中维护路由、权限策略和业务逻辑。
- 在 `permissions/menu.json` 中设置菜单和权限，在 `resources/views/plugins/{id}/index.html` 中编辑页面。
- 后台页面沿用示例中的 `system.common.header`，自动跟随后台主题。
- 新增前台列表页时，在 `/system/` 以外的 GET 路由输出完整 HTML，使用 `<html data-pear-page="list">` 和 `<main data-pear-slot="listing">`。样式可引用 `var(--pear-primary, #13724e)`，保留默认值兼容旧宿主。
- 临时后台位于 `.pear-dev/host`，仅用于本机开发。请勿提交开发数据和凭据。

运行 `pear-admin-laravel plugin build` 生成 ZIP。在目标后台根目录执行
`pear-admin-laravel plugin install --path <ZIP 文件路径> --enable`，再运行 `pear-admin-laravel start`。

提交市场审核前请检查源码与示例配置中是否含有密钥。执行 `pear-admin-laravel login` 登录市场，
再在本目录执行 `pear-admin-laravel plugin publish`。默认提交 SQLite 包，可用 `--driver` 指定已验证的数据库。
"#
        ),
    )?;
    Ok(())
}

#[cfg(windows)]
fn move_new_directory(source: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;

    let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (source, dest) = (wide(source), wide(dest));
    // MoveFileW fails if another process created the destination during staging.
    if unsafe { MoveFileW(source.as_ptr(), dest.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn installed_in_host(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == "plugins")
        && folder.parent().is_some_and(|p| p.join("pear-project.json").is_file())
}

#[cfg(unix)]
pub(super) fn dev(root: &Path, args: DevArgs) -> Result<()> {
    if !args.stop && read_source(root)?.kind == Kind::Theme {
        ensure!(args.admin == AdminArgs::default(), "主题预览不需要管理员或数据库。");
        return super::theme_dev::serve(root, args.port, args.watch, !args.no_open);
    }
    let workspace = root.join(".pear-dev");
    ensure!(!workspace.is_symlink(), ".pear-dev 不能是符号链接。");
    if !args.stop && root.parent().is_some_and(installed_in_host) {
        anyhow::bail!(
            "此插件已在后台项目内。请在项目根目录使用 plugin sync 和 start，或复制到独立目录后再运行 plugin dev。"
        );
    }
    if !args.stop && !workspace.try_exists()? {
        let plugin = read_source(root)?;
        ensure!(root.join("src/mod.rs").is_file(), "插件缺少 src/mod.rs。");
        let stage = tempfile::Builder::new().prefix(".pear-dev-").tempdir_in(root)?;
        fs::write(stage.path().join(".gitignore"), "*\n")?;
        fs::write(stage.path().join("plugin-id"), &plugin.id)?;
        let port = match args.port {
            Some(port) => port,
            None => settings::available_port(18083, &[])?,
        };
        crate::init::development(stage.path(), port, args.admin)?;
        renameat_with(CWD, stage.path(), CWD, &workspace, RenameFlags::NOREPLACE)
            .context("无法创建 .pear-dev，请检查是否有另一个开发进程正在启动。")?;
    } else {
        ensure!(
            args.admin == AdminArgs::default(),
            "开发后台已存在，管理员参数仅用于首次创建。"
        );
    }
    let (host, id) = existing(&workspace)?;
    let lock = fs::File::open(&workspace)?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .context("已有开发进程正在运行。如使用 --watch，请在监听终端按 Ctrl+C 停止。")?;
    if args.stop {
        return local::run(&host, "stop", &[]);
    }
    let port = match args.port {
        Some(port) => port,
        None => settings::Settings::load(&host.join("storage/pear-local"))?.http_port,
    };
    let start = |reload: Option<String>| {
        let plugin = read_source(root)?;
        ensure!(id == plugin.id, "此开发后台属于插件 {id}，请检查 plugin.toml。");
        lifecycle::with_lock(&host, |folder| refresh(&host, folder, &plugin))?;
        let menu = sync::contents(&host.join("plugins").join(&id).join("permissions/menu.json"))?;
        let previous = workspace.join("menu.json");
        let changed = sync::contents(&previous)? != menu;
        local::start_dev(
            &host,
            local::StartOptions {
                port: Some(port),
                refresh_menu: changed && menu.is_some(),
                reload,
            },
        )?;
        if changed {
            sync::put(&previous, menu.as_deref())?;
        }
        if let Some(menu) = menu {
            let data: serde_json::Value = serde_json::from_slice(&menu)?;
            if let Some(url) = data["powers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| item["url"].as_str())
                .find(|url| url.starts_with('/') && !url.starts_with("//") && !url.chars().any(char::is_control))
            {
                println!("插件入口 {url}");
            }
        }
        Ok(())
    };
    if !args.watch {
        start(None)?;
        println!("再次执行 plugin dev 可刷新源码，停止请运行 pear-admin-laravel plugin dev --stop。");
        return Ok(());
    }
    watch(root, &host, port, !args.no_open, start)
}

#[cfg(unix)]
fn existing(workspace: &Path) -> Result<(PathBuf, String)> {
    let host = workspace.join("host");
    let owner = workspace.join("plugin-id");
    ensure!(
        host.is_dir() && !host.is_symlink() && owner.is_file() && !owner.is_symlink(),
        "未找到有效的 .pear-dev 开发后台。"
    );
    let id = fs::read_to_string(owner)?;
    check_id(&id)?;
    crate::require_root(&host)?;
    ensure!(
        settings::Driver::project(&host)? == settings::Driver::Sqlite,
        "开发后台必须使用 SQLite。"
    );
    Ok((host, id))
}

// Only the managed plugin copy may be replaced. sync rolls back the host's published files.
#[cfg(unix)]
pub(super) fn refresh(host: &Path, folder: &Path, plugin: &Plugin) -> Result<()> {
    let temp = tempfile::Builder::new().prefix(".pear-refresh-").tempdir_in(host)?;
    let next = temp.path().join(&plugin.id);
    copy_tree(&plugin.path, &next, archive::include)?;
    let target = folder.join(&plugin.id);
    let previous = temp.path().join(".previous");
    let installed = super::discover(folder)?;
    let mut active = super::enabled(folder, &installed)?;
    active.insert(plugin.id.clone());
    let state = folder.join("enabled.json");
    let before = sync::contents(&state)?;
    if installed.contains_key(&plugin.id) {
        fs::rename(&target, &previous)?;
    }
    let result = (|| {
        renameat_with(CWD, &next, CWD, &target, RenameFlags::NOREPLACE)?;
        lifecycle::save(folder, &active)?;
        super::sync(host)
    })();
    if let Err(error) = result {
        if !next.exists() {
            fs::rename(&target, &next)?;
        }
        if previous.exists() {
            fs::rename(&previous, &target)?;
        }
        sync::put(&state, before.as_deref())?;
        return Err(error.context("开发后台同步失败。必需依赖可在 .pear-dev/host 中用 plugin install 安装并启用。"));
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn sources(root: &Path, include: fn(&Path) -> bool) -> Result<BTreeSet<(PathBuf, SystemTime, u64)>> {
    let mut files = BTreeSet::new();
    let entries = WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || include(e.path().strip_prefix(root).unwrap()));
    for entry in entries {
        let entry = entry?;
        if !entry.file_type().is_dir() {
            let meta = entry.metadata()?;
            files.insert((entry.into_path(), meta.modified()?, meta.len()));
        }
    }
    Ok(files)
}

#[cfg(unix)]
fn watch(root: &Path, host: &Path, port: u16, open: bool, start: impl Fn(Option<String>) -> Result<()>) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    let mut last = sources(root, archive::include)?;
    let mut reload = Reload::new(host)?;
    start(Some(reload.next()))?;
    if let Err(error) = reload.ready() {
        local::run(host, "stop", &[])?;
        return Err(error);
    }
    if open && !stop.load(Ordering::Relaxed) {
        crate::open_browser(format!("http://localhost:{port}/"));
    }
    println!("正在监听源码，构建成功后自动刷新浏览器。按 Ctrl+C 停止开发服务。");
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(800));
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match sources(root, archive::include) {
            Ok(snapshot) if snapshot != last => {
                last = snapshot;
                if let Err(error) = start(Some(reload.next())).and_then(|_| reload.ready()) {
                    eprintln!("刷新失败，修改文件后将重试。{error:#}");
                }
            }
            Err(error) => eprintln!("读取源码失败。{error:#}"),
            _ => (),
        }
    }
    local::run(host, "stop", &[])
}
