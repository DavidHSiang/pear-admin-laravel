//! Theme API 1. Keep validation identical at authoring, review and installation.
use anyhow::ensure;
use anyhow::{Context, Result};
use image::{ImageFormat, ImageReader, Limits};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub target: String,
    pub theme: Value,
    pub preview: Vec<u8>,
    pub login: Option<Vec<u8>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    plugin: Plugin,
    theme: Contract,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plugin {
    id: String,
    name: String,
    version: String,
    kind: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    api: u32,
    target: String,
    entry: String,
    preview: String,
}

fn color(value: &str) -> Result<f64> {
    ensure!(
        value.len() == 7 && value.starts_with('#') && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
        "主题色须为 #RRGGBB"
    );
    let channel = |i: usize| {
        let x = f64::from(u8::from_str_radix(&value[i..i + 2], 16).unwrap()) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok(0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5))
}

fn validate_palette(value: &Value, dark: bool) -> Result<()> {
    let map = value.as_object().context("主题色板须为对象")?;
    for (key, v) in map {
        ensure!(
            matches!(
                key.as_str(),
                "primary"
                    | "onPrimary"
                    | "surface"
                    | "background"
                    | "text"
                    | "muted"
                    | "border"
                    | "danger"
                    | "success"
                    | "warning"
                    | "focus"
                    | "selected"
                    | "hover"
                    | "disabled"
                    | "chart1"
                    | "chart2"
                    | "chart3"
            ),
            "未知色板项 {key}"
        );
        color(v.as_str().context("主题色须为字符串")?)?;
    }
    for (fg, bg, light_pair, dark_pair) in [
        ("onPrimary", "primary", ("#FFFFFF", "#13724E"), ("#111B2A", "#80D7AC")),
        ("text", "surface", ("#213042", "#FFFFFF"), ("#F2F4FA", "#1D2937")),
    ] {
        let defaults = if dark { dark_pair } else { light_pair };
        let a = color(value[fg].as_str().unwrap_or(defaults.0))?;
        let b = color(value[bg].as_str().unwrap_or(defaults.1))?;
        ensure!(
            (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
            "{fg} 与 {bg} 对比度不足 4.5"
        );
    }
    Ok(())
}

pub fn settings_for(target: &str, value: &Value, personal: bool) -> Result<()> {
    ensure!(matches!(target, "admin" | "frontend"), "未知主题范围");
    let front = target == "frontend";
    let obj = value.as_object().context("布局和设置必须是对象")?;
    for (key, v) in obj {
        let valid = match key.as_str() {
            "navigation" if front => matches!(v.as_str(), Some("top" | "center" | "minimal")),
            "homepage" if front => matches!(v.as_str(), Some("hero" | "compact" | "split")),
            "listing" if front => matches!(v.as_str(), Some("grid" | "list" | "magazine")),
            "detail" if front => matches!(v.as_str(), Some("article" | "wide" | "aside")),
            "footer" if front => matches!(v.as_str(), Some("simple" | "center" | "hidden")),
            "width" if front => v.as_u64().is_some_and(|n| (720..=1600).contains(&n)),
            "radius" if front => v.as_u64().is_some_and(|n| n <= 24),
            "navigation" => matches!(v.as_str(), Some("side-dark" | "side-light" | "top")),
            "density" => matches!(v.as_str(), Some("compact" | "normal" | "comfortable")),
            "radius" => v.as_u64().is_some_and(|n| n <= 16),
            "mode" if personal => matches!(v.as_str(), Some("light" | "dark" | "system")),
            "primary" if personal => color(v.as_str().unwrap_or_default()).is_ok(),
            "allowPersonal" if personal => v.is_boolean(),
            _ => false,
        };
        ensure!(valid, "无效主题设置 {key}");
    }
    Ok(())
}

pub fn validate_for(target: &str, theme: &Value) -> Result<()> {
    let mut admin = theme.as_object().context("theme.json 须为对象")?.clone();
    let frontend = admin.remove("frontend");
    match target {
        "admin" => ensure!(frontend.is_none(), "后台主题不能包含前台配置"),
        "frontend" => ensure!(admin.is_empty(), "前台主题不能包含后台配置"),
        "both" => (),
        _ => anyhow::bail!("不支持的主题范围"),
    }
    if target != "frontend" {
        validate_surface("admin", &Value::Object(admin))?;
    }
    if target != "admin" {
        validate_surface("frontend", &frontend.context("缺少前台配置")?)?;
    }
    Ok(())
}

fn validate_surface(target: &str, theme: &Value) -> Result<()> {
    let obj = theme.as_object().context("theme.json 须为对象")?;
    ensure!(!obj.is_empty(), "主题配置不能为空");
    for (key, v) in obj {
        match key.as_str() {
            "light" | "dark" => validate_palette(v, key == "dark")?,
            "layout" => settings_for(target, v, false)?,
            "login" if target == "admin" => {
                for (name, val) in v.as_object().context("login 须为对象")? {
                    match name.as_str() {
                        "layout" => ensure!(matches!(val.as_str(), Some("split" | "center")), "无效的登录布局"),
                        "image" => ensure!(
                            val.as_str()
                                .is_some_and(|s| s.starts_with("assets/") && s.matches('/').count() == 1),
                            "登录插图须使用 assets/ 下的图片"
                        ),
                        _ => anyhow::bail!("未知登录设置 {name}"),
                    }
                }
            }
            _ => anyhow::bail!("未知主题设置 {key}"),
        }
    }
    Ok(())
}

fn png(name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let format = match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("jpg" | "jpeg") => ImageFormat::Jpeg,
        Some("webp") => ImageFormat::WebP,
        Some("png") => ImageFormat::Png,
        _ => anyhow::bail!("仅支持 PNG、WebP 和 JPEG"),
    };
    ensure!(image::guess_format(bytes)? == format, "图片格式与扩展名不符");
    let mut limits = Limits::default();
    limits.max_image_width = Some(3072);
    limits.max_image_height = Some(3072);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let img = reader.decode().context("图片解码失败或超过限制")?;
    ensure!(img.width() * img.height() <= 4_194_304, "主题图片超过 4194304 像素");
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

fn unpack(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    // Check the small, non-ZIP64 directory before the ZIP reader coalesces duplicate names.
    ensure!((22..=MAX_BYTES).contains(&bytes.len()), "主题 ZIP 上限为 8 MiB");
    let tail = &bytes[bytes.len() - 22..];
    let count = u16::from_le_bytes([tail[10], tail[11]]) as usize;
    ensure!(
        tail.starts_with(b"PK\x05\x06") && tail[20..] == [0, 0] && (3..=12).contains(&count),
        "无效主题 ZIP，检查条目数、注释和格式"
    );
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() == count && zip.offset() == 0, "重复或无效 ZIP 条目");
    let mut files = BTreeMap::new();
    let mut remaining = MAX_BYTES;
    for index in 0..count {
        let mut entry = zip.by_index(index)?;
        let name = std::str::from_utf8(entry.name_raw())?.to_owned();
        ensure!(
            name.len() <= 192
                && name.trim_end_matches('/').split('/').all(|part| !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))),
            "主题包包含非法路径"
        );
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        if entry.is_dir() {
            ensure!(matches!(kind, 0 | 0o040000) && entry.size() == 0, "主题目录非法");
            continue;
        }
        ensure!(matches!(kind, 0 | 0o100000), "主题包只允许普通文件");
        let limit = if name.ends_with(".toml") || name.ends_with(".json") {
            remaining.min(32 * 1024)
        } else {
            remaining
        };
        ensure!(entry.size() <= limit as u64, "主题解压内容超过上限");
        let mut data = Vec::new();
        (&mut entry).take(limit as u64 + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() <= limit && data.len() as u64 == entry.size(),
            "主题包条目尺寸异常"
        );
        remaining -= data.len();
        ensure!(files.insert(name, data).is_none(), "主题包文件重复");
    }
    Ok(files)
}

pub fn parse(bytes: &[u8]) -> Result<Package> {
    let mut files = unpack(bytes)?;
    let manifest = files
        .keys()
        .find(|name| name.as_str() == "plugin.toml" || name.ends_with("/plugin.toml"))
        .cloned()
        .context("缺少 plugin.toml")?;
    let prefix = manifest.strip_suffix("plugin.toml").unwrap();
    ensure!(prefix.matches('/').count() <= 1, "主题清单应在包根目录");
    let Manifest { plugin: p, theme: t } = toml::from_str(std::str::from_utf8(&files.remove(&manifest).unwrap())?)?;
    ensure!(
        p.kind == "theme"
            && p.category.as_deref().is_none_or(|c| c == "extension")
            && t.api == 1
            && matches!(t.target.as_str(), "admin" | "frontend" | "both")
            && t.entry == "theme.json",
        "不支持的主题类型、适用范围或 API 版本"
    );
    ensure!(
        p.id.len() <= 64
            && p.id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && p.id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            && !p.id.eq_ignore_ascii_case("pear"),
        "无效或保留的主题 ID"
    );
    ensure!(
        !p.name.trim().is_empty()
            && p.name.chars().count() <= 64
            && p.author.chars().count() <= 80
            && p.description.chars().count() <= 500
            && [&p.name, &p.author, &p.description]
                .iter()
                .all(|s| !s.chars().any(char::is_control)),
        "无效的主题名称、作者或介绍"
    );
    ensure!(
        p.version.len() <= 64 && semver::Version::parse(&p.version).is_ok(),
        "无效的主题版本"
    );
    ensure!(
        matches!(
            t.preview.as_str(),
            "preview.png" | "preview.webp" | "preview.jpg" | "preview.jpeg"
        ),
        "无效预览图文件名"
    );
    let mut take = |path: &str| {
        files
            .remove(&format!("{prefix}{path}"))
            .with_context(|| format!("主题文件缺失 {path}"))
    };
    let theme: Value = serde_json::from_slice(&take("theme.json")?)?;
    validate_for(&t.target, &theme)?;
    let preview = png(&t.preview, &take(&t.preview)?)?;
    let login = theme["login"]["image"]
        .as_str()
        .map(|path| png(path, &take(path)?))
        .transpose()?;
    ensure!(files.is_empty(), "主题含有未声明的资源或代码");
    Ok(Package {
        target: t.target,
        id: p.id,
        name: p.name,
        version: p.version,
        description: p.description,
        author: p.author,
        theme,
        preview,
        login,
    })
}
