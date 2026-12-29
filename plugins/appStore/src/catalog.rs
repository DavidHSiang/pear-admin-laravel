use super::host;
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    time::Duration,
};
use tempfile::NamedTempFile;

const BASE: &str = "https://pear.davidhsiang.top/marketplace/";
const INVALID: &str = "应用市场目录格式无效";
const MISMATCH: &str = "插件版本或安装包已变化，请刷新后重试";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Catalog {
    format: u32,
    plugins: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    version: String,
    kind: Option<String>,
    category: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
    default_enabled: Option<bool>,
    downloads: HashMap<String, Package>,
}

#[derive(Deserialize)]
struct Package {
    file: String,
    size: usize,
    sha256: String,
}

pub struct Offer {
    pub item: Value,
    package: Option<Package>,
    pub newer: bool,
    pub comparable: bool,
    pub blocked: Option<String>,
}

fn fetch(path: &str, limit: usize, timeout: u64) -> Result<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(7)))
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build()
        .new_agent();
    let response = agent
        .get(format!("{BASE}{path}"))
        .call()
        .map_err(|_| "无法连接应用市场，请稍后重试")?;
    if response.status() != 200 {
        return Err("应用市场返回异常，请稍后重试");
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "下载未完成，请重试")?;
    if bytes.len() > limit {
        return Err("下载文件超过大小限制");
    }
    Ok(bytes)
}

impl Package {
    fn valid(&self, driver: &str) -> bool {
        let Some(name) = self.file.strip_prefix(&format!("packages/{driver}/")) else {
            return false;
        };
        name.ends_with(".zip")
            && !name.starts_with('.')
            && name.len() <= 255
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_+.-".contains(&c))
            && (1..=64 * 1024 * 1024).contains(&self.size)
            && host::valid_digest(&self.sha256)
    }

    fn save(&self, bytes: &[u8]) -> Result<NamedTempFile> {
        use ring::digest::{SHA256, digest};
        let hash = digest(&SHA256, bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if bytes.len() != self.size || !self.sha256.eq_ignore_ascii_case(&hash) {
            return Err("安装包大小或 SHA-256 校验失败");
        }
        let mut file = NamedTempFile::new().map_err(|_| "无法暂存插件包")?;
        file.write_all(bytes).map_err(|_| "插件包写入失败")?;
        Ok(file)
    }
}

impl Offer {
    pub fn pin(&self, version: &str, sha: &str, update: bool) -> Result<()> {
        if self.item["version"] != version
            || self.item["sha256"] != sha
            || self.blocked.is_some()
            || (update && !self.newer)
            || self.item["installed"] != update
        {
            return Err(MISMATCH);
        }
        Ok(())
    }

    pub fn download(&self) -> Result<NamedTempFile> {
        let package = self.package.as_ref().ok_or(MISMATCH)?;
        package.save(&fetch(&package.file, package.size, 90)?)
    }
}

fn slug(id: &str) -> String {
    id.to_ascii_lowercase().replace('-', "_")
}

fn version(value: &str) -> Option<Version> {
    Version::parse(value.strip_prefix('v').unwrap_or(value)).ok()
}

fn parse(data: &[u8], driver: &str, installed: &Value) -> Result<Vec<Offer>> {
    let catalog: Catalog = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if catalog.format != 1 || catalog.plugins.len() > 256 || !matches!(driver, "postgres" | "sqlite" | "mysql") {
        return Err(INVALID);
    }
    let local: HashMap<_, _> = installed["items"]
        .as_array()
        .ok_or("无法读取已安装插件")?
        .iter()
        .filter(|p| p["installed"] == true)
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let ids: HashSet<_> = local.keys().map(|id| slug(id)).collect();
    let mut seen = HashSet::new();
    let mut offers = Vec::new();
    for mut entry in catalog.plugins {
        let mut deps = HashSet::new();
        let category = entry.category.as_deref().unwrap_or("business");
        if !host::valid_id(&entry.id)
            || entry.id.len() > 64
            || !seen.insert(slug(&entry.id))
            || entry.kind.as_deref().is_some_and(|v| v != "plugin")
            || !matches!(category, "business" | "extension" | "example")
            || entry.name.trim().is_empty()
            || entry.version.is_empty()
            || entry.version.len() > 256
            || entry.downloads.is_empty()
            || !entry
                .required
                .iter()
                .chain(&entry.optional)
                .all(|id| id != &entry.id && host::valid_id(id) && id.len() <= 64 && deps.insert(id))
        {
            return Err(INVALID);
        }
        let package = entry.downloads.remove(driver);
        if package.as_ref().is_some_and(|p| !p.valid(driver)) {
            return Err(INVALID);
        }
        let current = local.get(entry.id.as_str()).copied();
        let old = current.and_then(|p| p["version"].as_str());
        let pair = old.and_then(version).zip(version(&entry.version));
        let newer = pair
            .as_ref()
            .is_some_and(|(from, to)| to.cmp_precedence(from).is_gt() && (to.pre.is_empty() || !from.pre.is_empty()));
        let missing: Vec<_> = entry
            .required
            .iter()
            .filter(|id| !local.contains_key(id.as_str()))
            .cloned()
            .collect();
        let inactive: Vec<_> = entry
            .required
            .iter()
            .filter(|id| local.get(id.as_str()).is_some_and(|row| row["enabled"] != true))
            .cloned()
            .collect();
        let blocked = if current.is_none() && ids.contains(&slug(&entry.id)) {
            Some("与已安装插件 ID 冲突".to_string())
        } else if package.is_none() {
            Some("暂无当前数据库的插件包".to_string())
        } else if !missing.is_empty() {
            Some(format!("请先安装 {}", missing.join("、")))
        } else if current.is_some_and(|p| p["enabled"] == true) && !inactive.is_empty() {
            Some(format!("请先启用 {}", inactive.join("、")))
        } else {
            None
        };
        let install = if current.is_some() {
            Some("已安装")
        } else {
            blocked.as_deref()
        };
        let item = json!({"id":entry.id,"name":entry.name,"version":entry.version,"category":category,
            "required":entry.required,"optional":entry.optional,"default_enabled":entry.default_enabled,
            "description":entry.description,"source":"market","installed":current.is_some(),"installed_version":old,
            "blocked":{"install":install},"size":package.as_ref().map(|p|p.size),"sha256":package.as_ref().map(|p|p.sha256.to_ascii_lowercase())});
        offers.push(Offer {
            item,
            package,
            newer,
            comparable: pair.is_some(),
            blocked,
        });
    }
    Ok(offers)
}

pub fn list(driver: &str, installed: &Value) -> Result<Vec<Offer>> {
    parse(&fetch("catalog.json", 1024 * 1024, 15)?, driver, installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(driver: &str, v: &str, file: &str) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"format":1,"plugins":[{"id":"example","name":"Example","version":v,
            "downloads":{(driver):{"file":file,"size":3,"sha256":"a".repeat(64)}}}]}),
        )
        .unwrap()
    }

    #[test]
    fn driver_and_release_must_match() {
        let local = json!({"items":[{"id":"example","installed":true,"enabled":true,"version":"1.9.0"}]});
        for driver in ["sqlite", "mysql", "postgres"] {
            let file = format!("packages/{driver}/example.zip");
            let mut offers = parse(&data(driver, "1.10.0", &file), driver, &local).unwrap();
            let offer = offers.pop().unwrap();
            assert!(offer.pin("1.10.0", &"a".repeat(64), true).is_ok());
            assert!(offer.pin("1.10.0", &"a".repeat(64), false).is_err());
            assert!(offer.pin("1.10.0", &"b".repeat(64), true).is_err());
            assert!(offer.package.unwrap().save(b"bad").is_err());
            for v in ["1.8.0", "1.9.0+2", "2.0.0-rc.1"] {
                assert!(!parse(&data(driver, v, &file), driver, &local).unwrap()[0].newer);
            }
        }
        let item = data("postgres", "2.0.0", "packages/postgres/test.zip");
        assert!(parse(&item, "sqlite", &local).unwrap()[0].blocked.is_some());
        for file in [
            "packages/mysql/plugin.zip",
            "https://example.org/x.zip",
            "packages/postgres/../x.zip",
        ] {
            assert!(parse(&data("postgres", "2.0.0", file), "postgres", &local).is_err());
        }
    }

    #[test]
    #[ignore = "requires the public Pear catalog"]
    fn live_catalog_and_archive() {
        let offers = list("postgres", &json!({"items":[]})).unwrap();
        let first = offers.into_iter().find(|o| o.blocked.is_none()).unwrap();
        let package = first.download().unwrap();
        assert!(package.as_file().metadata().unwrap().len() > 0);
    }
}
