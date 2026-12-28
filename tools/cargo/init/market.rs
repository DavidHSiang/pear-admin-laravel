//! Freeze one catalog for the whole wizard session. The browser submits IDs, never download URLs.
mod source;

use crate::plugins::{self, Catalog, Plugin};
use crate::settings::Driver;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use source::Source;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

#[derive(Deserialize)]
struct Index {
    format: u32,
    plugins: Vec<Listing>,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(flatten)]
    plugin: Plugin,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
    default_enabled: Option<bool>,
    downloads: BTreeMap<String, Download>,
}

#[derive(Deserialize)]
struct Download {
    file: String,
    sha256: String,
    size: usize,
}

pub(super) struct Market {
    source: Source,
    downloads: BTreeMap<String, BTreeMap<String, Download>>,
}

impl Market {
    pub(super) fn load_default(url: &str, packages: &mut Catalog) -> Result<Option<Self>> {
        ensure!(url.starts_with("https://"), "默认插件市场须使用 HTTPS。");
        Self::load(Some(url), packages)
    }

    pub(super) fn load(url: Option<&str>, packages: &mut Catalog) -> Result<Option<Self>> {
        let Some(source) = Source::open(url)? else {
            return Ok(None);
        };
        let index = source.read("catalog.json", 1024 * 1024)?;
        Self::parse(source, &index, packages).map(Some)
    }

    fn parse(source: Source, bytes: &[u8], packages: &mut Catalog) -> Result<Self> {
        let index: Index = serde_json::from_slice(bytes).context("插件市场目录格式无效。")?;
        ensure!(
            index.format == 1 && index.plugins.len() <= 256,
            "不支持此市场目录格式或插件过多。"
        );
        // Keep the built-in catalog intact if a later entry or dependency fails validation.
        let mut merged = packages.clone();
        let mut downloads = BTreeMap::new();
        for listing in index.plugins {
            let mut plugin = listing.plugin;
            let id = &plugin.id;
            // Older catalogs contain the retired image uploader under the same ID as Pear Gallery.
            if id == "photo"
                && !semver::Version::parse(&plugin.version)
                    .is_ok_and(|version| version >= semver::Version::new(3, 0, 0))
            {
                continue;
            }
            plugin.required = listing.required;
            plugin.optional = listing.optional;
            // Early format-1 catalogs did not record the manifest's default.
            plugin.default_enabled = listing
                .default_enabled
                .unwrap_or_else(|| packages.get(id).is_some_and(|p| p.default_enabled));
            plugins::validate_metadata(&plugin)?;
            ensure!(!listing.downloads.is_empty(), "插件 {id} 没有可用的下载包。");
            for (driver, package) in &listing.downloads {
                ensure!(
                    matches!(driver.as_str(), "postgres" | "sqlite" | "mysql")
                        && package.file.starts_with(&format!("packages/{driver}/"))
                        && (1..=plugins::MAX_ARCHIVE).contains(&package.size)
                        && package.sha256.len() == 64
                        && package.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                    "插件 {id} 的 {driver} 下载信息无效。"
                );
            }
            ensure!(
                downloads.insert(id.clone(), listing.downloads).is_none(),
                "市场目录中插件 {id} 重复。"
            );
            merged.insert(id.clone(), plugin);
        }
        plugins::order(&merged)?;
        *packages = merged;
        Ok(Self { source, downloads })
    }

    pub(super) fn label(&self) -> &str {
        self.source.label()
    }

    pub(super) fn sizes(&self, id: &str) -> Option<BTreeMap<&str, usize>> {
        Some(
            self.downloads
                .get(id)?
                .iter()
                .map(|(driver, item)| (driver.as_str(), item.size))
                .collect(),
        )
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.downloads.contains_key(id)
    }

    pub(super) fn check_selection(&self, selected: &BTreeSet<String>, driver: Driver) -> Result<()> {
        let mut total = 0u64;
        for id in selected {
            if let Some(variants) = self.downloads.get(id) {
                let download = variants
                    .get(driver.name())
                    .with_context(|| format!("插件 {id} 暂不支持 {}。", driver.name()))?;
                total += download.size as u64;
            }
        }
        ensure!(
            total <= 256 * 1024 * 1024,
            "所选插件下载量超过 256 MiB，请减少勾选的插件。"
        );
        Ok(())
    }

    pub(super) fn install(&self, expected: &Plugin, driver: Driver, folder: &Path) -> Result<Plugin> {
        let id = &expected.id;
        let package = &self.downloads[id][driver.name()];
        eprintln!("正在获取插件 {id} v{} ({})", expected.version, driver.name());
        let data = self.source.read(&package.file, package.size).with_context(|| {
            format!("插件 {id} 下载失败，请检查市场连接和文件大小后重试。若插件已撤回，请重新运行 init 获取最新目录。")
        })?;
        ensure!(
            data.len() == package.size && hex::encode(Sha256::digest(&data)).eq_ignore_ascii_case(&package.sha256),
            "插件 {id} 的 SHA-256 校验失败，请确认市场文件后重试。"
        );
        // Archive contents are already adapted to the driver by the market builder.
        let actual = plugins::unpack(Cursor::new(data), folder, None)
            .with_context(|| format!("插件 {id} 解压失败，请检查市场安装包后重试。"))?;
        ensure!(
            actual.id == *id
                && actual.name == expected.name
                && actual.version == expected.version
                && actual.required == expected.required
                && actual.optional == expected.optional
                && actual.default_enabled == expected.default_enabled,
            "插件 {id} 的清单与市场目录不一致，请重新运行 init 更新目录后重试。"
        );
        Ok(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn entry(id: &str) -> Value {
        json!({
            "id": id, "name": id, "version": "1.0", "default_enabled": true,
            "downloads": {"sqlite": {
                "file": format!("packages/sqlite/{id}.zip"), "size": 1234, "sha256": "ab".repeat(32)
            }}
        })
    }

    fn load(entries: Vec<Value>, packages: &mut Catalog) -> Result<Market> {
        let index = serde_json::to_vec(&json!({"format": 1, "plugins": entries}))?;
        Market::parse(Source::Local(Default::default()), &index, packages)
    }

    #[test]
    fn retired_uploader_is_not_offered_as_the_standalone_gallery() -> Result<()> {
        let mut packages = Catalog::new();
        let mut gallery = entry("photo");
        for version in ["2.0.0", "3.0.0-beta.1"] {
            gallery["version"] = json!(version);
            let legacy = load(vec![gallery.clone(), entry("dict")], &mut packages)?;
            assert!(legacy.contains("dict"));
            assert!(!legacy.contains("photo") && !packages.contains_key("photo"));
        }
        gallery["version"] = json!("3.0.0");
        let market = load(vec![gallery], &mut packages)?;
        assert!(market.contains("photo"));
        let selected = BTreeSet::from(["photo".to_owned()]);
        market.check_selection(&selected, Driver::Sqlite)?;
        assert!(market.check_selection(&selected, Driver::Mysql).is_err());
        Ok(())
    }

    #[test]
    fn earlier_catalogs_keep_defaults_and_resolve_dependencies_against_builtins() -> Result<()> {
        let mut packages = Catalog::new();
        load(vec![entry("log")], &mut packages)?;
        let mut log = entry("log");
        log.as_object_mut().unwrap().remove("default_enabled");
        load(vec![log], &mut packages)?;
        assert!(packages["log"].default_enabled);
        let mut extension = entry("article");
        extension["required"] = json!(["log"]);
        let market = load(vec![extension], &mut packages)?;
        let mut selected = BTreeSet::from(["article".to_owned()]);
        assert!(plugins::validate(&packages, &selected).is_err());
        selected.insert("log".to_owned());
        plugins::validate(&packages, &selected)?;
        market.check_selection(&selected, Driver::Sqlite)?;
        assert!(market.check_selection(&selected, Driver::Mysql).is_err());
        assert!(market.sizes("log").is_none());
        assert_eq!(market.sizes("article").unwrap()["sqlite"], 1234);
        Ok(())
    }

    #[test]
    fn invalid_market_metadata_is_rejected_before_selection() {
        let mut wrong_driver = entry("article");
        wrong_driver["downloads"]["sqlite"]["file"] = json!("packages/mysql/article.zip");
        let mut wrong_hash = entry("article");
        wrong_hash["downloads"]["sqlite"]["sha256"] = json!("invalid");
        let mut missing = entry("article");
        missing["required"] = json!(["unknown"]);
        for entries in [
            vec![entry("../bad")],
            vec![entry("dup"), entry("dup")],
            vec![wrong_driver],
            vec![wrong_hash],
            vec![missing],
        ] {
            assert!(load(entries, &mut Catalog::new()).is_err());
        }
    }

    #[test]
    fn marketplace_default_requires_https_even_on_loopback() {
        let error = Market::load_default("http://127.0.0.1/", &mut Catalog::new())
            .err()
            .unwrap();
        assert!(error.to_string().contains("HTTPS"));
    }

    #[test]
    fn marketplace_rejects_partial_catalog_without_replacing_builtins() -> Result<()> {
        let mut packages = Catalog::new();
        load(vec![entry("log")], &mut packages)?;
        let mut replacement = entry("log");
        replacement["version"] = json!("2.0");
        let mut broken = entry("article");
        broken["required"] = json!(["unknown"]);
        assert!(load(vec![replacement, entry("news"), broken], &mut packages).is_err());
        assert_eq!(packages.len(), 1);
        assert_eq!(packages["log"].version, "1.0");
        Ok(())
    }
}
