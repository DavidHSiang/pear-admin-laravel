//! Source plugin catalogs, including the installed subset of a project.
mod archive;
mod download;
mod example;
#[cfg(unix)]
mod github;
#[cfg(unix)]
mod lifecycle;
mod publish;
// Windows uses only the migration and menu checks during packaging.
#[cfg_attr(windows, allow(dead_code))]
mod registration;
#[cfg(unix)]
mod reload;
mod standalone;
#[cfg(unix)]
mod sync;
mod theme;
#[cfg(unix)]
mod theme_dev;
#[cfg(unix)]
pub(crate) use theme::ThemeArgs;

#[cfg(all(unix, test))]
mod tests;

#[cfg(unix)]
pub(crate) use archive::{unpack, MAX_ARCHIVE};
#[cfg(unix)]
pub(crate) use lifecycle::save as save_enabled;
#[cfg(unix)]
pub use registration::manifest;
#[cfg(unix)]
pub use sync::sync;

use anyhow::{bail, ensure, Context, Result};
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Args)]
pub struct PluginArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// 创建独立的功能插件或主题，无需现有后台
    Init {
        id: String,
        /// 插件类型，theme 用于仅含外观资源的主题
        #[arg(long, value_enum, default_value = "plugin")]
        kind: Kind,
        /// 主题适用范围，默认后台
        #[arg(long, value_parser = ["admin", "frontend", "both"])]
        target: Option<String>,
    },
    /// 在插件根目录启动开发后台或主题预览
    #[cfg(unix)]
    Dev(standalone::DevArgs),
    /// 将当前插件打包到 dist 目录
    Build,
    /// 将当前插件打包并提交审核。官方账号的私有插件直接保存到个人插件库
    Publish(publish::PublishArgs),
    /// 从个人插件库下载当前版本的源码包或主题
    Download(download::DownloadArgs),
    #[cfg(unix)]
    #[command(flatten)]
    Host(lifecycle::Action),
}

#[cfg(unix)]
impl PluginArgs {
    pub fn needs_library(&self) -> bool {
        matches!(&self.action, Action::Host(action) if action.needs_library())
    }
}

pub fn run(args: PluginArgs, root: &Path, #[cfg(unix)] available: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    match args.action {
        Action::Init { id, kind, target } => {
            ensure!(
                kind == Kind::Theme || target.is_none(),
                "--target 仅用于 --kind theme。"
            );
            standalone::init(&root, &id, kind, target.as_deref().unwrap_or("admin"))
        }
        #[cfg(unix)]
        Action::Dev(options) => standalone::dev(&root, options),
        Action::Build => archive::build(&root),
        Action::Publish(options) => publish::run(&root, options),
        Action::Download(options) => download::run(&root, options),
        #[cfg(unix)]
        Action::Host(action) => lifecycle::run(action, &root, available),
    }
}

pub type Catalog = BTreeMap<String, Plugin>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Plugin,
    Theme,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Plugin {
    pub id: String,
    #[serde(default, skip_serializing)]
    kind: Kind,
    pub name: String,
    pub version: String,
    #[serde(default = "business")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default, skip_serializing)]
    #[cfg_attr(windows, allow(dead_code))]
    standalone: bool,
    #[serde(skip_deserializing)]
    pub required: Vec<String>,
    #[serde(skip_deserializing)]
    pub optional: Vec<String>,
    #[serde(skip)]
    pub local_service: Option<String>,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    cargo: toml::Table,
}

fn business() -> String {
    "business".into()
}

#[derive(Deserialize)]
struct Manifest {
    plugin: Plugin,
    #[serde(default)]
    dependencies: Dependencies,
    #[serde(default)]
    cargo: Cargo,
    #[serde(default)]
    local: Local,
}

#[derive(Deserialize, Default)]
struct Local {
    service: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Dependencies {
    required: Vec<String>,
    optional: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cargo {
    dependencies: toml::Table,
}

#[cfg(unix)]
pub fn discover(folder: &Path) -> Result<Catalog> {
    let plugins = scan(folder)?;
    order(&plugins)?;
    Ok(plugins)
}

// Scan without ordering to allow installing a newly introduced dependency.
#[cfg(unix)]
pub fn scan(folder: &Path) -> Result<Catalog> {
    ensure!(
        folder.is_dir() && !folder.is_symlink(),
        "找不到有效的插件目录 {}",
        folder.display()
    );
    let mut plugins = Catalog::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        ensure!(!path.is_symlink(), "插件目录中不能包含符号链接 {}", path.display());
        if path.is_dir() {
            let plugin = read(&path)?;
            plugins.insert(plugin.id.clone(), plugin);
        }
    }
    Ok(plugins)
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        id.len() <= 64
            && id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "插件 ID 须以字母开头，最多 64 位，可用英文字母、数字、短横线和下划线。"
    );
    Ok(())
}

#[cfg(unix)]
fn read(path: &Path) -> Result<Plugin> {
    let plugin = read_manifest(path, false)?;
    ensure!(
        path.file_name().and_then(|v| v.to_str()) == Some(&plugin.id),
        "插件 {} 需要同名目录，当前为 {}。",
        plugin.id,
        path.display()
    );
    Ok(plugin)
}

// A checkout may have a different name from the plugin it contains.
fn read_source(path: &Path) -> Result<Plugin> {
    read_manifest(path, true)
}

fn read_manifest(path: &Path, source: bool) -> Result<Plugin> {
    ensure!(
        path.is_dir() && !path.is_symlink(),
        "插件路径须为真实目录 {}",
        path.display()
    );
    let file = path.join("plugin.toml");
    ensure!(
        file.is_file() && !file.is_symlink(),
        "插件缺少有效的清单文件 {}",
        file.display()
    );
    for entry in WalkDir::new(path)
        .follow_root_links(false)
        .into_iter()
        .filter_entry(|e| !source || !source_excluded(e.path().strip_prefix(path).unwrap()))
    {
        let entry = entry?;
        ensure!(
            entry.file_type().is_file() || entry.file_type().is_dir(),
            "插件中不能包含符号链接或特殊文件 {}",
            entry.path().display()
        );
    }
    let Manifest {
        mut plugin,
        dependencies,
        cargo,
        local,
    } = toml::from_str(&fs::read_to_string(&file)?).with_context(|| format!("插件清单无效 {}", file.display()))?;
    plugin.required = dependencies.required;
    plugin.optional = dependencies.optional;
    if plugin.kind == Kind::Theme {
        ensure!(
            source,
            "主题不属于 plugins/ 源码目录，请通过 plugin install --path 安装。"
        );
        plugin.category = "extension".into();
    }
    validate_fields(&plugin)?;
    validate_cargo(&cargo.dependencies)?;
    plugin.path = path.into();
    plugin.cargo = cargo.dependencies;
    plugin.local_service = local.service;
    Ok(plugin)
}

#[cfg(unix)]
pub(crate) fn validate_metadata(plugin: &Plugin) -> Result<()> {
    ensure!(plugin.kind == Kind::Plugin, "主题不能出现在功能插件目录中。");
    validate_fields(plugin)
}

fn validate_fields(plugin: &Plugin) -> Result<()> {
    let id = &plugin.id;
    check_id(id)?;
    for (key, value) in [("name", &plugin.name), ("version", &plugin.version)] {
        ensure!(
            !value.trim().is_empty()
                && !value
                    .chars()
                    .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}'),
            "插件 {id} 的 {key} 须为非空单行字符串。"
        );
    }
    ensure!(
        matches!(plugin.category.as_str(), "business" | "extension" | "example"),
        "插件 {id} 的 category 无效。"
    );
    let mut seen = BTreeSet::new();
    for dep in plugin.required.iter().chain(&plugin.optional) {
        check_id(dep)?;
        ensure!(seen.insert(dep), "插件 {id} 重复声明了依赖。");
    }
    Ok(())
}

fn validate_cargo(dependencies: &toml::Table) -> Result<()> {
    for (name, spec) in dependencies {
        check_id(name)?;
        let version = spec.as_str().or_else(|| spec.get("version")?.as_str());
        ensure!(
            version.is_some_and(|v| !v.trim().is_empty()),
            "Cargo 依赖 {name} 缺少版本号。"
        );
        if let Some(fields) = spec.as_table() {
            for (field, value) in fields {
                match field.as_str() {
                    "version" => (),
                    "features" => ensure!(
                        value
                            .as_array()
                            .is_some_and(|items| items.iter().all(toml::Value::is_str)),
                        "Cargo 依赖 {name} 的 features 须为字符串数组。"
                    ),
                    "default-features" => {
                        ensure!(value.is_bool(), "Cargo 依赖 {name} 的 default-features 须为布尔值。")
                    }
                    "package" => check_id(value.as_str().unwrap_or_default())?,
                    _ => bail!("Cargo 依赖 {name} 中有不支持的字段 {field}。"),
                }
            }
        }
    }
    Ok(())
}

fn slug(id: &str) -> String {
    id.to_ascii_lowercase().replace('-', "_")
}

pub fn order(plugins: &Catalog) -> Result<Vec<String>> {
    let mut pending = BTreeMap::new();
    let mut modules = BTreeMap::new();
    for (id, plugin) in plugins {
        if let Some(other) = modules.insert(slug(id), id) {
            bail!("插件 ID 冲突 {other} 与 {id}。");
        }
        for required in &plugin.required {
            ensure!(
                plugins.contains_key(required),
                "插件 {id} 依赖 {required}，请先安装或启用所需插件。"
            );
        }
        let dependencies = plugin
            .required
            .iter()
            .chain(&plugin.optional)
            .filter(|key| plugins.contains_key(*key))
            .collect::<BTreeSet<_>>();
        pending.insert(id, dependencies);
    }
    // Keep each topological layer in alphabetical order to preserve v2.0 registry hashes.
    let mut result = Vec::new();
    while !pending.is_empty() {
        let ready: Vec<_> = pending
            .iter()
            .filter(|(_, deps)| deps.is_empty())
            .map(|(&id, _)| id)
            .collect();
        if ready.is_empty() {
            bail!(
                "插件依赖存在循环，无法加载 {}",
                pending.keys().map(|id| id.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
        for id in ready {
            pending.remove(id);
            for deps in pending.values_mut() {
                deps.remove(id);
            }
            result.push(id.clone());
        }
    }
    Ok(result)
}

#[cfg(unix)]
pub fn validate(plugins: &Catalog, selected: &BTreeSet<String>) -> Result<()> {
    let mut subset = Catalog::new();
    for id in selected {
        let plugin = plugins.get(id).with_context(|| format!("未找到插件 {id}"))?;
        subset.insert(id.clone(), plugin.clone());
    }
    order(&subset)?;
    Ok(())
}

#[cfg(unix)]
pub fn defaults(plugins: &Catalog) -> Result<BTreeSet<String>> {
    let mut active = BTreeSet::new();
    for id in order(plugins)? {
        let plugin = &plugins[&id];
        if plugin.default_enabled && plugin.required.iter().all(|key| active.contains(key)) {
            active.insert(id);
        }
    }
    Ok(active)
}

#[cfg(unix)]
pub fn configured(folder: &Path) -> Result<Option<BTreeSet<String>>> {
    let path = folder.join("enabled.json");
    ensure!(
        !path.is_symlink() && (!path.try_exists()? || path.is_file()),
        "enabled.json 须为普通文件。"
    );
    if !path.try_exists()? {
        return Ok(None);
    }
    let names: Vec<String> = serde_json::from_slice(&fs::read(path)?).context("enabled.json 须为插件 ID 数组。")?;
    let mut active = BTreeSet::new();
    for name in names {
        check_id(&name)?;
        ensure!(active.insert(name), "enabled.json 含有重复的插件 ID。");
    }
    Ok(Some(active))
}

#[cfg(unix)]
pub fn enabled(folder: &Path, plugins: &Catalog) -> Result<BTreeSet<String>> {
    match configured(folder)? {
        Some(active) => {
            validate(plugins, &active)?;
            Ok(active)
        }
        None => defaults(plugins),
    }
}

pub fn excluded(relative: &Path) -> bool {
    relative.iter().any(|part| {
        let name = part.to_string_lossy();
        matches!(
            name.as_ref(),
            ".git"
                | ".gsd"
                | ".planning"
                | ".env"
                | ".DS_Store"
                | "__pycache__"
                | "target"
                | "node_modules"
                | ".codex"
                | ".claude"
        ) || (name.starts_with(".env.") && name != ".env.example")
    })
}

fn source_excluded(relative: &Path) -> bool {
    excluded(relative)
        || workspace_path(relative)
        || [
            "dist", "storage", ".idea", ".vscode", ".github", ".cargo", ".agents", ".cache",
        ]
        .iter()
        .any(|name| relative.starts_with(name))
}

fn workspace_path(relative: &Path) -> bool {
    relative.iter().next().is_some_and(|part| {
        let name = part.to_string_lossy();
        name == ".pear-dev" || name.starts_with(".pear-dev-")
    })
}

#[cfg(unix)]
pub fn copy_plugin(plugin: &Plugin, dest: &Path) -> Result<()> {
    // Legacy directory installs may load files outside the standalone bundle layout.
    if plugin.standalone {
        copy_tree(&plugin.path, dest, archive::include)
    } else {
        copy_tree(&plugin.path, dest, |path| !excluded(path))
    }
}

#[cfg(unix)]
fn copy_tree(src: &Path, dest: &Path, include: fn(&Path) -> bool) -> Result<()> {
    ensure!(
        src.is_dir() && !src.is_symlink(),
        "插件路径须为真实目录 {}",
        src.display()
    );
    for entry in WalkDir::new(src)
        .follow_root_links(false)
        .into_iter()
        .filter_entry(|e| {
            let path = e.path().strip_prefix(src).unwrap();
            path.as_os_str().is_empty() || (!workspace_path(path) && include(path))
        })
    {
        let entry = entry?;
        let path = entry.path();
        let relative = path.strip_prefix(src)?;
        ensure!(
            entry.file_type().is_file() || entry.file_type().is_dir(),
            "插件中不能包含符号链接或特殊文件 {}",
            path.display()
        );
        let target = dest.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir(&target)?;
        } else {
            fs::copy(path, &target)?;
        }
    }
    Ok(())
}
