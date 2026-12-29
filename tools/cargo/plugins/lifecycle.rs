use super::sync::{contents, put};
use super::{
    archive, check_id, configured, copy_plugin, copy_tree, defaults, discover, enabled, example, github, order, read,
    read_source, scan, sync, validate, Catalog, Plugin,
};
use anyhow::{bail, ensure, Context, Result};
use clap::Subcommand;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[path = "console.rs"]
mod console;

#[derive(Subcommand)]
pub(super) enum Action {
    #[command(hide = true)]
    Console {
        #[arg(long, hide = true)]
        work: bool,
    },
    /// 查看内置插件和当前项目的安装、启用状态
    List {
        /// 以 JSON 数组输出
        #[arg(long)]
        json: bool,
    },
    /// 安装功能插件或主题，安装后按需启用
    Install {
        /// 内置或市场插件 ID，也可用于核对外部插件的 ID
        id: Option<String>,
        /// 从插件市场下载匹配当前数据库的免费插件
        #[arg(long, requires = "id", conflicts_with_all = ["path", "git"])]
        market: bool,
        /// 指定可信的插件市场目录地址，自动启用 --market
        #[arg(long, requires = "id", conflicts_with_all = ["path", "git"])]
        marketplace_url: Option<String>,
        /// 受信任的本地插件目录、源码包或主题 ZIP
        #[arg(long, conflicts_with = "git")]
        path: Option<PathBuf>,
        /// 公开的 GitHub 仓库 HTTPS 地址。请仅安装已审查的源码
        #[arg(long, value_name = "URL")]
        git: Option<String>,
        /// GitHub 分支、标签或提交哈希，默认使用仓库的 HEAD
        #[arg(long, requires = "git")]
        rev: Option<String>,
        /// 仓库内的插件子目录，例如 plugins/dict
        #[arg(long, requires = "git")]
        subdir: Option<PathBuf>,
        /// 安装时同时启用，可补齐已启用插件新增的依赖
        #[arg(long)]
        enable: bool,
    },
    /// 启用已安装插件
    Enable { id: String },
    /// 禁用插件并保留源码与数据
    Disable { id: String },
    /// 创建并启用带菜单、视图和路由的示例插件
    Make { id: String },
    /// 备份后移除插件源码，保留数据库中的表和数据
    Uninstall {
        id: String,
        /// 项目外的备份目录，默认 ~/.local/share/pear-admin-laravel/backups
        #[arg(long)]
        backup_dir: Option<PathBuf>,
    },
    /// 根据已安装的插件重新生成注册、资源和依赖
    Sync,
}

impl Action {
    pub(super) fn needs_library(&self) -> bool {
        matches!(
            self,
            Action::List { .. }
                | Action::Install {
                    path: None,
                    git: None,
                    market: false,
                    marketplace_url: None,
                    ..
                }
        )
    }
}

pub(super) fn run(action: Action, root: &Path, available: &Path) -> Result<()> {
    if let Action::Console { work } = action {
        return console::run(root, work);
    }
    let marker = root.join("pear-project.json");
    if let Action::List { json } = action {
        if !marker.try_exists()? && !marker.is_symlink() {
            return list(&Catalog::new(), &BTreeSet::new(), &discover(available)?, json);
        }
    }
    crate::require_root(root)?;
    if let Action::Install {
        ref id,
        path: Some(ref path),
        enable,
        ..
    } = action
    {
        let source: PathBuf = std::path::absolute(expand(path)?)?.components().collect();
        if super::theme::install(root, &source, id.as_deref(), enable)? {
            return Ok(());
        }
    }
    with_lock(root, |folder| apply(action, root, folder, available))
}

pub(super) fn with_lock<T>(root: &Path, operation: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let folder = root.join("plugins");
    // The directory remains stable across atomic replacements of the state files.
    let lock = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&folder)
        .context("找不到有效的插件目录")?;
    fs2::FileExt::try_lock_exclusive(&lock).context("当前项目正在处理其他插件操作，请稍后重试。")?;
    let result = operation(&folder);
    // A child spawned on another thread can briefly inherit the open descriptor.
    fs2::FileExt::unlock(&lock)?;
    result
}

fn apply(action: Action, root: &Path, folder: &Path, available: &Path) -> Result<()> {
    match action {
        Action::Console { .. } => unreachable!(),
        Action::List { json } => {
            let installed = discover(folder)?;
            let mut library = discover(available)?;
            if built_in_departments(root) {
                library.remove("dept");
            }
            list(&installed, &enabled(folder, &installed)?, &library, json)?;
        }
        Action::Install {
            id,
            market,
            marketplace_url,
            path,
            git,
            rev,
            subdir,
            enable,
        } => {
            let temp = tempfile::tempdir()?;
            let source = if market || marketplace_url.is_some() {
                let key = id.as_deref().context("请指定市场插件 ID。")?;
                check_id(key)?;
                let installed = discover(folder)?;
                ensure!(!installed.contains_key(key), "插件 {key} 已存在，未覆盖任何文件。");
                crate::init::market_plugin(
                    key,
                    marketplace_url,
                    crate::settings::Driver::project(root)?,
                    installed,
                    temp.path(),
                )?
            } else if let Some(url) = git {
                github::fetch(&url, rev.as_deref(), subdir.as_deref(), temp.path())?
            } else {
                source(id.as_deref(), path, root, available, temp.path())?
            };
            ensure!(id.is_none_or(|id| id == source.id), "指定的 ID 与插件清单不一致。");
            ensure!(
                source.id != "dept" || !built_in_departments(root),
                "该项目已内置部门管理，无需重复安装。"
            );
            change(root, &source.id, Some(&source), enable, None)?;
        }
        Action::Make { id } => change(root, &id, None, true, None)?,
        Action::Uninstall { id, backup_dir } => {
            let directory = backup_dir.unwrap_or_else(|| PathBuf::from("~/.local/share/pear-admin-laravel/backups"));
            change(root, &id, None, false, Some(&directory))?;
        }
        Action::Enable { id } => toggle(folder, &id, true)?,
        Action::Disable { id } => toggle(folder, &id, false)?,
        Action::Sync => {
            sync(root)?;
            println!("已同步插件。请运行 pear-admin-laravel start 重新构建、迁移并启动项目。");
            println!("已迁移的插件若新增了菜单或权限，请再运行 pear-admin-laravel artisan admin init 补齐新增项，保留已有授权。");
        }
    }
    Ok(())
}

fn list(installed: &Catalog, active: &BTreeSet<String>, available: &Catalog, json: bool) -> Result<()> {
    #[derive(Serialize)]
    struct Record<'a> {
        #[serde(flatten)]
        plugin: &'a Plugin,
        installed: bool,
        enabled: bool,
        available: bool,
    }
    let mut records = Vec::new();
    for key in installed.keys().chain(available.keys()).collect::<BTreeSet<_>>() {
        let plugin = installed.get(key).unwrap_or_else(|| &available[key]);
        let record = Record {
            plugin,
            installed: installed.contains_key(key),
            enabled: active.contains(key),
            available: available.contains_key(key),
        };
        if json {
            records.push(record);
        } else {
            let status = if record.enabled {
                "已启用"
            } else if record.installed {
                "已禁用"
            } else {
                "未安装"
            };
            let deps = if plugin.required.is_empty() {
                String::new()
            } else {
                format!("  依赖 {}", plugin.required.join(", "))
            };
            println!("{status}  {key}  {}  {}{deps}", plugin.version, plugin.name);
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&records)?);
    }
    Ok(())
}

fn expand(path: &Path) -> Result<PathBuf> {
    match path.strip_prefix("~") {
        Ok(rest) => Ok(PathBuf::from(std::env::var_os("HOME").context("请设置 HOME 或使用绝对路径。")?).join(rest)),
        Err(_) => Ok(path.to_owned()),
    }
}

// Earlier projects and the reference application already register these routes in their core.
fn built_in_departments(root: &Path) -> bool {
    root.join("src/http/handlers/pear_access/departments.rs").is_file()
}

fn source(id: Option<&str>, path: Option<PathBuf>, root: &Path, available: &Path, temp: &Path) -> Result<Plugin> {
    if let Some(path) = path {
        // On Unix a trailing slash makes lstat follow a directory symlink.
        let path: PathBuf = std::path::absolute(expand(&path)?)?.components().collect();
        if path.is_file() {
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path)?;
            return archive::unpack(file, temp, None).context("无法读取本地插件 ZIP。");
        }
        ensure!(
            !root.starts_with(path.canonicalize()?),
            "不能把当前项目或其父目录作为插件安装。"
        );
        let plugin = read_source(&path)?;
        ensure!(plugin.kind == super::Kind::Plugin, "主题源目录已变更，请重试。");
        return Ok(plugin);
    }
    let id = id.context("请指定插件 ID、--path 或 --git。")?;
    check_id(id)?;
    let plugin = discover(available)?
        .remove(id)
        .with_context(|| format!("找不到内置插件 {id}，可加 --market 从插件市场安装，或使用 --path 安装本地插件。"))?;
    crate::templates::driver::plugin(&plugin.path, id, crate::settings::Driver::project(root)?)?;
    read(&plugin.path)
}

fn required_by_active(id: &str, installed: &Catalog, active: &BTreeSet<String>) -> bool {
    installed
        .values()
        .any(|p| active.contains(&p.id) && p.required.iter().any(|dep| dep == id))
}

pub(crate) fn save(folder: &Path, active: &BTreeSet<String>) -> Result<()> {
    let names = active
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ");
    put(&folder.join("enabled.json"), Some(format!("[{names}]\n").as_bytes()))
}

fn toggle(folder: &Path, id: &str, enable: bool) -> Result<()> {
    check_id(id)?;
    let installed = discover(folder)?;
    ensure!(installed.contains_key(id), "插件 {id} 尚未安装。");
    let mut active = match configured(folder)? {
        Some(active) => active,
        None => defaults(&installed)?,
    };
    let repairing = !active.contains(id) && required_by_active(id, &installed, &active);
    if enable {
        active.insert(id.into());
    } else {
        active.remove(id);
    }
    validate(&installed, &active)?;
    save(folder, &active)?;
    if repairing {
        println!("已启用 {id}。如已修改 plugin.toml，请运行 pear-admin-laravel plugin sync 后重新构建并启动应用。");
    } else {
        println!("已{} {id}，重启应用后生效。", if enable { "启用" } else { "禁用" });
    }
    Ok(())
}

fn backup(root: &Path, path: &Path, directory: &Path, id: &str) -> Result<PathBuf> {
    let base = std::path::absolute(expand(directory)?)?;
    let ancestor = base
        .ancestors()
        .find(|part| part.exists())
        .context("备份目录不可用。")?;
    ensure!(
        !ancestor.canonicalize()?.starts_with(root),
        "请指定项目以外的备份目录。"
    );
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&base)?;
    let base = base.canonicalize()?;
    ensure!(!base.starts_with(root), "请指定项目以外的备份目录。");
    let dir = tempfile::Builder::new().prefix(&format!("{id}-")).tempdir_in(base)?;
    let dest = dir.path().join(id);
    copy_tree(path, &dest, |_| true)?;
    let _ = dir.keep();
    Ok(dest)
}

fn change(root: &Path, id: &str, plugin: Option<&Plugin>, enable: bool, backup_dir: Option<&Path>) -> Result<()> {
    check_id(id)?;
    let folder = root.join("plugins");
    let mut installed = scan(&folder)?;
    let state = folder.join("enabled.json");
    let configured = configured(&folder)?;
    let before = contents(&state)?;
    let target = folder.join(id);
    let temporary = tempfile::Builder::new().prefix(".pear-plugin-").tempdir_in(root)?;
    let staged = temporary.path().join(id);
    let mut active;
    let mut backup_path = None;
    if let Some(directory) = backup_dir {
        ensure!(installed.remove(id).is_some(), "插件 {id} 尚未安装。");
        order(&installed)?;
        active = match configured {
            Some(active) => active,
            None => defaults(&installed)?,
        };
        active.remove(id);
        validate(&installed, &active)?;
        backup_path = Some(backup(root, &target, directory, id)?);
        fs::rename(&target, &staged)?;
    } else {
        ensure!(
            !installed.contains_key(id) && !target.try_exists()? && !target.is_symlink(),
            "插件 {id} 已存在，未覆盖任何文件。"
        );
        if let Some(plugin) = plugin {
            copy_plugin(plugin, &staged)?;
        } else {
            example::create(root, &installed, &staged, id)?;
        }
        ensure!(staged.join("src/mod.rs").is_file(), "插件 {id} 缺少 src/mod.rs。");
        installed.insert(id.into(), read(&staged)?);
        order(&installed)?;
        active = match configured {
            Some(active) => active,
            None => {
                let mut active = defaults(&installed)?;
                active.remove(id);
                active
            }
        };
        if enable {
            active.insert(id.to_owned());
        } else if active.contains(id) || required_by_active(id, &installed, &active) {
            bail!("当前启用配置需要 {id}。请在安装命令后加 --enable，同时安装并启用该插件。");
        }
        validate(&installed, &active)?;
        fs::create_dir(&target)?;
        if let Err(err) = fs::rename(&staged, &target) {
            let _ = fs::remove_dir(&target);
            return Err(err.into());
        }
    }

    if let Err(mut err) = save(&folder, &active).and_then(|_| sync(root)) {
        let restored = if backup_path.is_some() {
            fs::rename(&staged, &target)
        } else {
            fs::rename(&target, &staged)
        };
        if let Err(restore) = restored {
            let hint = backup_path
                .as_ref()
                .map_or(String::new(), |p| format!("。源码备份保存于 {}", p.display()));
            err = err.context(format!("恢复 {} 失败 {restore}{hint}", target.display()));
        }
        if let Err(restore) = put(&state, before.as_deref()) {
            err = err.context(format!("恢复 {} 失败 {restore}", state.display()));
        }
        return Err(err);
    }
    if let Some(path) = &backup_path {
        println!("已卸载 {id}，数据库中的表和数据保留。源码备份保存于 {}", path.display());
    } else if plugin.is_none() {
        println!("已创建并启用 {id}。启动后使用管理员账号访问 /system/{id}/。");
    } else if active.contains(id) {
        println!("已安装并启用 {id}。");
    } else {
        println!("已安装 {id}。运行 pear-admin-laravel plugin enable {id} 启用。");
    }
    if id == "mail"
        && backup_path.is_none()
        && fs::read_to_string(root.join("tools/pear-local"))
            .is_ok_and(|s| s.lines().next().is_some_and(|line| line.contains("python")))
    {
        eprintln!("旧版 tools/pear-local 无法启动新版测试邮箱。请使用原生命令启动，避免误投到其他 SMTP 服务。");
    }
    println!("请运行 pear-admin-laravel start 重新构建、迁移并启动项目。");
    Ok(())
}
