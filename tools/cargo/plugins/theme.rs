//! Declarative themes share plugin distribution, never source-plugin registration.
use super::{archive, source_excluded, Plugin};
use crate::theme_package;
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File},
    io::{Cursor, Read, Seek, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, DateTime, ZipWriter};

#[cfg(unix)]
use {
    super::{read_source, Kind},
    crate::theme_store::Store,
    clap::{Args, Subcommand},
    serde_json::Value,
    std::os::unix::fs::OpenOptionsExt,
};

const LIMIT: u64 = 8 * 1024 * 1024;
pub(super) const UNIVERSAL: &str = "universal";

fn label(target: &str) -> &str {
    match target {
        "admin" => "后台",
        "frontend" => "前台",
        "both" => "全站",
        _ => target,
    }
}

pub(super) fn write(dir: &Path, id: &str, target: &str) -> Result<()> {
    ensure!(!id.eq_ignore_ascii_case("pear"), "pear 是内置主题，请更换 ID。");
    let label = label(target);
    let guide = match target {
        "admin" => "登录页布局可选 split 或 center，在 login.image 中引用 assets/ 目录下的图片。",
        "frontend" => "在 frontend.layout 中配置首页、列表、详情和页脚。",
        "both" => "根节点设置后台和登录页，frontend 单独配置前台。可在预览中切换前后台。",
        _ => anyhow::bail!("不支持该主题范围。"),
    };
    fs::create_dir(dir)?;
    fs::create_dir(dir.join("assets"))?;
    fs::write(
        dir.join("plugin.toml"),
        format!(
            r#"[plugin]
id = "{id}"
kind = "theme"
name = "{id}"
version = "0.1.0"
description = "{id} {label}主题"

[theme]
api = 1
target = "{target}"
entry = "theme.json"
preview = "preview.png"
"#
        ),
    )?;
    let mut theme = serde_json::json!({});
    let light = serde_json::json!({"primary": "#2459C4", "onPrimary": "#FFFFFF", "surface": "#FFFFFF"});
    let dark = serde_json::json!({"primary": "#91B6FF", "onPrimary": "#10213F", "surface": "#172033"});
    if target != "frontend" {
        theme = serde_json::json!({
            "layout": { "navigation": "side-light", "density": "comfortable", "radius": 8 },
            "login": { "layout": "split" },
            "light": light, "dark": dark
        });
    }
    if target != "admin" {
        theme["frontend"] = serde_json::json!({
            "layout": {
                "navigation": "top", "homepage": "hero", "listing": "grid", "detail": "article",
                "footer": "simple", "width": 1140, "radius": 10, "density": "normal"
            },
            "light": light, "dark": dark
        });
    }
    fs::write(
        dir.join("theme.json"),
        format!("{}\n", serde_json::to_string_pretty(&theme)?),
    )?;
    // Keep the starter fully offline, including its catalog thumbnail.
    image::RgbImage::from_fn(480, 270, |x, y| {
        if target != "admin" {
            return image::Rgb(match (x, y) {
                (23..=79, 16..=24) | (48..=112, 110..=126) => [36, 89, 196],
                (314..=343 | 365..=393 | 412..=448, 16..=23) | (48..=185, 88..=93) => [139, 157, 181],
                (48..=205, 63..=75) => [16, 33, 63],
                (290..=455, 38..=149) if x.abs_diff(350).pow(2) + y.abs_diff(103).pow(2) <= 35_u32.pow(2) => {
                    [145, 182, 255]
                }
                (23..=455, 38..=149) | (23..=157 | 172..=306 | 321..=455, 168..=215) => [225, 236, 255],
                (23..=120 | 172..=270 | 321..=419, 224..=231) => [16, 33, 63],
                (23..=102 | 172..=248 | 321..=401, 239..=244) => [139, 157, 181],
                _ => [255, 255, 255],
            });
        }
        image::Rgb(match (x, y) {
            (16..=76, 17..=26) | (14..=80, 57..=75) | (382..=441, 73..=90) => [36, 89, 196],
            (16..=72, 95..=101 | 130..=136 | 165..=171) | (139..=214, 77..=87) => [139, 157, 181],
            (0..=95, _) | (_, 0..=36) => [249, 252, 255],
            (139..=440, 112..=132 | 160..=180 | 208..=228) => [225, 236, 255],
            (115..=460, 56..=249) => [255, 255, 255],
            _ => [241, 245, 249],
        })
    })
    .save(dir.join("preview.png"))?;
    fs::write(
        dir.join("README.md"),
        format!(
            r#"# {id}

运行 `pear-admin-laravel plugin dev --watch` 打开本机预览。编辑 theme.json 设置导航、间距、圆角和浅深配色。{guide}发布前请用实际效果图替换 preview.png。

执行 `pear-admin-laravel plugin build` 生成通用 ZIP。在已支持主题的项目根目录执行 `pear-admin-laravel plugin install --path <ZIP 路径>`，然后在「系统管理 → 主题管理」预览或执行 `pear-admin-laravel theme use {id} --target {target}` 启用。Windows 本机预览与项目运维请使用 WSL。

使用 `pear-admin-laravel login` 登录后可运行 `pear-admin-laravel plugin publish` 公开送审。官方账号首次发布私有主题须明确指定 `--access private`。不要传入数据库参数。
"#
        ),
    )?;
    encode(&super::read_source(dir)?)?;
    Ok(())
}

fn included(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some("plugin.toml" | "theme.json" | "preview.png" | "preview.jpg" | "preview.jpeg" | "preview.webp")
    ) || path.starts_with("assets")
}

/// The same deterministic archive is validated for preview, publishing and directory installs.
pub(super) fn encode(plugin: &Plugin) -> Result<(Vec<u8>, theme_package::Package)> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().last_modified_time(DateTime::default());
    let entries = WalkDir::new(&plugin.path)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !source_excluded(e.path().strip_prefix(&plugin.path).unwrap()));
    let mut remaining = LIMIT;
    let mut file_count = 0;
    for entry in entries {
        let entry = entry?;
        let path = entry.path().strip_prefix(&plugin.path)?;
        if entry.file_type().is_dir() {
            continue;
        }
        ensure!(entry.file_type().is_file(), "主题不能包含链接或特殊文件。");
        if !included(path) {
            ensure!(
                matches!(
                    path.to_str(),
                    Some("README.md" | "LICENSE" | "LICENSE.md" | ".gitignore")
                ),
                "主题中存在不支持的文件 {}。",
                path.display()
            );
            continue;
        }
        file_count += 1;
        ensure!(file_count <= 4, "仅支持清单、主题配置、预览图和可选登录插图。");
        let name = path.to_str().context("主题文件名须为 UTF-8。")?;
        #[cfg(windows)]
        let name = name.replace('\\', "/");
        archive::validate_path(Path::new(&name))?;
        writer.start_file(name, options)?;
        let file = File::open(entry.path())?;
        let size = file.metadata()?.len();
        ensure!(size <= LIMIT && size <= remaining, "主题文件过大。");
        let copied = std::io::copy(&mut file.take(size + 1), &mut writer)?;
        ensure!(copied == size, "主题文件已变更，请重试。");
        remaining -= size;
    }
    let bytes = writer.finish()?.into_inner();
    let package = theme_package::parse(&bytes)?;
    ensure!(
        package.id == plugin.id
            && package.version == plugin.version
            && package.name == plugin.name
            && package.description == plugin.description,
        "主题清单已变更，请重试。"
    );
    Ok((bytes, package))
}

pub(super) fn package(plugin: &Plugin) -> Result<File> {
    let (bytes, _) = encode(plugin)?;
    let dist = plugin.path.join("dist");
    ensure!(!dist.is_symlink(), "dist 不能是符号链接。");
    fs::create_dir_all(&dist)?;
    let dest = dist.join(format!("{}-{}.zip", plugin.id, plugin.version));
    let mut file = NamedTempFile::new_in(&dist)?;
    file.write_all(&bytes)?;
    let mut saved = file.persist(&dest)?;
    saved.rewind()?;
    println!("已打包通用主题 {} {}。\n{}", plugin.id, plugin.version, dest.display());
    Ok(saved)
}

#[cfg(unix)]
fn store(root: &Path) -> Result<Store> {
    crate::require_root(root)?;
    ensure!(
        root.join("src/lib.rs").is_file()
            && ["src/theme_store.rs", "tools/cargo/theme_store.rs"].iter().any(|name| {
                let entry = root.join(name);
                entry.is_file() && !entry.is_symlink()
            }),
        "此项目尚未接入主题功能。请先按项目主题升级指南更新后台、完成迁移并重新构建，单独更新脚手架无法升级已有项目。"
    );
    Ok(Store::new(root))
}

#[cfg(unix)]
fn archive_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    let mut input = File::options().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let mut zip = archive::open(&mut input)?;
    let manifest = zip
        .file_names()
        .find(|name| *name == "plugin.toml" || name.split_once('/').is_some_and(|(_, rest)| rest == "plugin.toml"))
        .map(str::to_owned);
    let Some(name) = manifest else { return Ok(None) };
    let mut text = String::new();
    zip.by_name(&name)?.take(1024 * 1024 + 1).read_to_string(&mut text)?;
    ensure!(text.len() <= 1024 * 1024, "清单文件过大。");
    let manifest: toml::Table = toml::from_str(&text)?;
    if manifest
        .get("plugin")
        .and_then(|p| p.get("kind"))
        .and_then(toml::Value::as_str)
        != Some("theme")
    {
        return Ok(None);
    }
    drop(zip);
    input.rewind()?;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "主题 ZIP 不能超过 8 MiB。");
    Ok(Some(bytes))
}

#[cfg(unix)]
pub(super) fn install(root: &Path, source: &Path, expected: Option<&str>, enable: bool) -> Result<bool> {
    let bytes = if source.is_file() {
        let Some(bytes) = archive_bytes(source)? else {
            return Ok(false);
        };
        bytes
    } else if source.is_dir() && !root.starts_with(source.canonicalize()?) {
        let plugin = read_source(source)?;
        if plugin.kind != Kind::Theme {
            return Ok(false);
        }
        encode(&plugin)?.0
    } else {
        return Ok(false);
    };
    let store = store(root)?;
    let package = theme_package::parse(&bytes)?;
    let (id, version) = (&package.id, &package.version);
    ensure!(expected.is_none_or(|key| key == id), "指定的 ID 与主题清单不一致。");
    let state = store.install(&bytes, "local", "cli")?;
    if enable {
        store.apply_to(
            &package.target,
            id,
            Some(version),
            None,
            state["revision"].as_u64(),
            "cli",
        )?;
        println!("已安装并启用主题 {id} {version}。");
    } else {
        println!("已安装主题 {id} {version}。可在主题管理中预览，或运行 pear-admin-laravel theme use {id} --version {version} --target {} 启用。", package.target);
    }
    Ok(true)
}

#[cfg(unix)]
#[derive(Args)]
pub(crate) struct ThemeArgs {
    #[command(subcommand)]
    action: Action,
}

#[cfg(unix)]
#[derive(Subcommand)]
enum Action {
    /// 查看已安装的主题和当前状态
    List {
        #[arg(long)]
        json: bool,
        /// 筛选可用于该范围的主题，默认显示完整列表
        #[arg(long, value_parser = ["admin", "frontend", "both"])]
        target: Option<String>,
    },
    /// 启用指定主题，both 同时设置前后台
    Use {
        id: String,
        #[arg(long)]
        version: Option<String>,
        #[arg(long, default_value = "admin", value_parser = ["admin", "frontend", "both"])]
        target: String,
    },
    /// 恢复上次启用的主题和配置
    Rollback {
        #[arg(long, default_value = "admin", value_parser = ["admin", "frontend"])]
        target: String,
    },
    /// 放弃上一个版本的回退保护，保留安装包和外观设置
    ForgetRollback {
        #[arg(long, required = true)]
        yes: bool,
        #[arg(long, default_value = "admin", value_parser = ["admin", "frontend"])]
        target: String,
    },
    /// 恢复内置梨青。前台或全站重置会清空对应端的梨青设置
    Reset {
        #[arg(long, default_value = "admin", value_parser = ["admin", "frontend", "both"])]
        target: String,
    },
    /// 移除未被引用的主题版本，默认保留设置
    Uninstall {
        id: String,
        #[arg(long)]
        version: Option<String>,
        /// 同时清除该主题保留的设置
        #[arg(long, requires = "yes")]
        purge: bool,
        #[arg(long, requires = "purge")]
        yes: bool,
    },
    /// 检查宿主支持和当前主题状态
    Doctor {
        #[arg(long, default_value = "admin", value_parser = ["admin", "frontend", "both"])]
        target: String,
    },
}

#[cfg(unix)]
impl ThemeArgs {
    pub(crate) fn run(self, root: &Path) -> Result<()> {
        let store = store(root)?;
        let scope = match &self.action {
            Action::List { target, .. } => target.as_deref().unwrap_or("admin"),
            Action::Use { target, .. }
            | Action::Rollback { target }
            | Action::ForgetRollback { target, .. }
            | Action::Reset { target }
            | Action::Doctor { target } => target,
            Action::Uninstall { .. } => "admin",
        };
        ensure!(
            scope == "admin" || store.supports_scoped(),
            "当前项目仅支持后台主题，请先升级宿主。"
        );
        let state = store.list()?;
        let items = state["items"].as_array().context("无法读取已安装主题列表。")?;
        let revision = Some(state["revision"].as_u64().context("主题修订号无效。")?);
        let next = match &self.action {
            Action::List { json, target } => return print_list(state, target.as_deref(), *json),
            Action::Doctor { .. } => return doctor(&store, items, scope),
            Action::Use { id, version, .. } => {
                // Explicitly selecting Pear must opt the frontend in, unlike reset.
                let settings = if id == "pear"
                    && scope != "admin"
                    && items.iter().any(|item| {
                        item["id"] == "pear" && item["frontendSettings"].as_object().is_some_and(|o| o.is_empty())
                    }) {
                    let light = serde_json::json!({"mode":"light"});
                    Some(if scope == "both" {
                        serde_json::json!({"frontend":light})
                    } else {
                        light
                    })
                } else {
                    None
                };
                store.apply_to(scope, id, version.as_deref(), settings, revision, "cli")?
            }
            Action::ForgetRollback { yes, .. } => {
                ensure!(*yes, "放弃回退记录需要 --yes 确认");
                store.forget_rollback_for(scope, revision, "cli")?
            }
            Action::Rollback { .. } => store.rollback_for(scope, revision, "cli")?,
            Action::Reset { .. } => {
                // Empty frontend settings return the site to its original homepage and plugin styling.
                // The original admin-only reset intentionally recalls the saved Pear preferences.
                let settings = match scope {
                    "frontend" => Some(serde_json::json!({})),
                    "both" => Some(serde_json::json!({"admin": {}, "frontend": {}})),
                    _ => None,
                };
                store.apply_to(scope, "pear", None, settings, revision, "cli")?
            }
            Action::Uninstall { id, version, purge, .. } => {
                let mut versions = items.iter().filter(|t| t["id"] == *id);
                let version = match version.as_deref() {
                    Some(version) => version,
                    None => {
                        let item = versions.next().context("该主题未安装。")?;
                        ensure!(versions.next().is_none(), "有多个已安装版本，请用 --version 指定版本。");
                        item["version"].as_str().context("主题版本无效。")?
                    }
                };
                store.remove(id, version, *purge, revision, "cli")?;
                println!("已卸载主题 {id} {version}。");
                return Ok(());
            }
        };
        if scope != "admin" && next["frontend"]["enabled"] == false {
            if scope == "both" {
                println!("后台已恢复梨青。");
            }
            println!("前台保持原样。");
            return Ok(());
        }
        let active = if scope == "frontend" {
            &next["frontend"]["active"]
        } else {
            &next["active"]
        };
        println!(
            "{}当前主题 {} {}。",
            label(scope),
            value(active, "id"),
            value(active, "version")
        );
        Ok(())
    }
}

#[cfg(unix)]
fn print_list(mut state: Value, target: Option<&str>, json: bool) -> Result<()> {
    if let Some(target) = target {
        state["items"]
            .as_array_mut()
            .context("无法读取已安装主题列表。")?
            .retain(|item| supports(item, target));
        state["target"] = serde_json::json!(target);
        if json && target == "frontend" {
            for key in ["active", "previous", "fault"] {
                state[key] = state["frontend"][key].clone();
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&state)?);
        return Ok(());
    }
    for item in state["items"].as_array().context("无法读取已安装主题列表。")? {
        let active = |slot: &Value| slot["id"] == item["id"] && slot["version"] == item["version"];
        let front_active = state["frontend"]["enabled"] == true && active(&state["frontend"]["active"]);
        let status = match (active(&state["active"]), front_active) {
            (true, true) => "全站启用",
            (true, false) => "后台启用",
            (false, true) => "前台启用",
            _ => "已安装",
        };
        println!(
            "{status}  {}  {}  {}  {}",
            value(item, "id"),
            value(item, "version"),
            value(item, "name"),
            label(value(item, "target"))
        );
    }
    Ok(())
}

#[cfg(unix)]
fn doctor(store: &Store, items: &[Value], target: &str) -> Result<()> {
    for side in ["admin", "frontend"]
        .into_iter()
        .filter(|side| target == "both" || *side == target)
    {
        let current = store.snapshot_for(side).with_context(|| {
            format!("当前主题异常。请运行 pear-admin-laravel theme reset --target {side} 或重新安装原始包。")
        })?;
        if side == "frontend" && current["enabled"] == false {
            println!("主题 API 1 可用。前台保持原样。");
        } else {
            println!("主题 API 1 可用。{}当前主题 {}。", label(side), value(&current, "id"));
        }
    }
    for item in items
        .iter()
        .filter(|i| i["source"] != "builtin" && (target == "both" || supports(i, target)))
    {
        let check = || {
            format!(
                "主题 {} {} 资源异常，请重新安装原始包。",
                value(item, "id"),
                value(item, "version")
            )
        };
        store.image(value(item, "digest"), false, false).with_context(check)?;
        if !item["loginImage"].is_null() {
            store.image(value(item, "digest"), true, false).with_context(check)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn supports(item: &Value, target: &str) -> bool {
    item["target"] == "both" || item["target"] == target
}

#[cfg(unix)]
fn value<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default()
}
