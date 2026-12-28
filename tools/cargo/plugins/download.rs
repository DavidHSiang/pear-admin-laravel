//! Save a verified package from the signed-in user's library without installing it.
use super::{archive, check_id, theme::UNIVERSAL, Kind};
use crate::market::MarketArgs;
use anyhow::{ensure, Context, Result};
use clap::Args;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Args)]
pub(super) struct DownloadArgs {
    /// 个人插件库中的插件 ID
    id: String,
    #[command(flatten)]
    market: MarketArgs,
    /// 功能插件的数据库版本，默认 sqlite。主题请省略
    #[arg(long, alias = "db-driver", value_parser = ["sqlite", "postgres", "mysql"])]
    driver: Option<String>,
    /// 保存目录，默认当前目录，不覆盖已有文件
    #[arg(long, default_value = ".")]
    output_dir: PathBuf,
}

#[derive(Deserialize)]
struct Library {
    plugins: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    kind: Kind,
    target: Option<String>,
    plugin_key: String,
    version: String,
    revision_id: u64,
    downloads: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    driver: String,
    sha256: String,
    size: u64,
}

pub(super) fn run(root: &Path, args: DownloadArgs) -> Result<()> {
    let id = args.id;
    check_id(&id)?;
    let (mut client, workspace) = args.market.authenticated::<serde_json::Value>()?;
    ensure!(workspace["user"]["show_library"] != false, "当前账号没有个人插件库。");
    let library: Library = client.page("/developer/library", "Developer/Library")?;
    let entry = library
        .plugins
        .into_iter()
        .find(|p| p.plugin_key == id)
        .context("个人插件库中没有此插件，请核对登录账号、插件 ID 和版本状态。")?;
    archive::validate_version(&entry.version)?;
    let driver = match entry.kind {
        Kind::Theme => {
            ensure!(args.driver.is_none(), "主题使用通用包，请移除 --driver 参数。");
            ensure!(
                workspace["theme_api"] == 1 && entry.downloads.len() == 1,
                "市场主题下载协议不兼容。"
            );
            UNIVERSAL
        }
        Kind::Plugin => args.driver.as_deref().unwrap_or("sqlite"),
    };
    let package = entry
        .downloads
        .iter()
        .find(|p| p.driver == driver)
        .with_context(|| format!("此插件没有可用的 {driver} 版本。"))?;
    let limit = if entry.kind == Kind::Theme {
        8 * 1024 * 1024
    } else {
        archive::MAX_ARCHIVE as u64
    };
    ensure!(
        entry.revision_id > 0
            && (1..=limit).contains(&package.size)
            && package.sha256.len() == 64
            && package.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "插件下载信息无效。"
    );
    let dir = root.join(args.output_dir);
    ensure!(!dir.is_symlink(), "保存目录不能是符号链接。");
    let target = match entry.kind {
        Kind::Theme => dir.join(format!("{id}-{}.zip", entry.version)),
        Kind::Plugin => dir.join(format!("{id}-{}-{driver}.zip", entry.version)),
    };
    ensure!(
        !target.is_symlink() && !target.try_exists()?,
        "目标文件已存在，请更换保存目录。"
    );

    let path = format!("/developer/library/{}/{driver}", entry.revision_id);
    let bytes = client.download(&path, package.size)?;
    ensure!(
        hex::encode(Sha256::digest(&bytes)).eq_ignore_ascii_case(&package.sha256),
        "插件包 SHA-256 校验失败。"
    );
    if entry.kind == Kind::Theme {
        let theme = crate::theme_package::parse(&bytes)?;
        ensure!(
            entry.target.as_deref().unwrap_or("admin") == theme.target,
            "主题包适用范围与个人库不一致。"
        );
        ensure!(
            theme.id == id && theme.version == entry.version,
            "主题包的 ID 或版本不匹配。"
        );
    } else {
        validate_plugin(&bytes, &id)?;
    }
    fs::create_dir_all(&dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(&bytes)?;
    file.persist_noclobber(&target)?;
    println!("已下载 {id} {}（{driver}）\n{}", entry.version, target.display());
    Ok(())
}

fn validate_plugin(bytes: &[u8], id: &str) -> Result<()> {
    let zip = archive::open(Cursor::new(bytes))?;
    for name in zip.file_names() {
        let path = Path::new(name.trim_end_matches('/'));
        archive::validate_path(path)?;
        ensure!(path.starts_with(id), "插件包目录与插件 ID 不符。");
    }
    ensure!(
        zip.index_for_name(&format!("{id}/plugin.toml")).is_some()
            && zip.index_for_name(&format!("{id}/src/mod.rs")).is_some(),
        "插件包缺少清单或源码入口。"
    );
    Ok(())
}
