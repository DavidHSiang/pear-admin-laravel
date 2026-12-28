//! Read-only public theme catalog. Only a server-configured base URL is trusted.
use crate::theme_package;
use anyhow::ensure;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::Read, net::IpAddr, time::Duration};
use ureq::Agent;
use ureq::{config::ConfigBuilder, http::Uri, typestate::AgentScope};

const CATALOG_LIMIT: usize = 1024 * 1024;
const THEME_LIMIT: usize = 8 * 1024 * 1024;

pub(crate) fn connection(url: &str) -> Result<(Uri, ConfigBuilder<AgentScope>, bool)> {
    const INVALID: &str = "请提供有效的插件市场地址，不能包含账号、密码、查询参数或片段。";
    ensure!(!url.contains(['?', '#', '\\']), INVALID);
    let uri: Uri = url.parse().context(INVALID)?;
    let authority = uri.authority().context(INVALID)?;
    let host = authority.host();
    ensure!(
        !host.is_empty()
            && !authority.as_str().contains('@')
            && (authority.as_str() == host || authority.port_u16().is_some()),
        INVALID
    );
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    let scheme = uri.scheme_str().context(INVALID)?;
    ensure!(
        scheme == "https" || (scheme == "http" && loopback),
        "插件市场须使用 HTTPS，本机调试可使用 HTTP。"
    );
    let mut config = Agent::config_builder()
        .https_only(!loopback)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("pear-admin-laravel/", env!("CARGO_PKG_VERSION")));
    if loopback {
        config = config.proxy(None);
    }
    Ok((uri, config, loopback))
}

struct Market {
    base: String,
    agent: Agent,
}

impl Market {
    fn new(url: &str) -> Result<Self> {
        let (uri, config, _) = connection(url)?;
        let path = uri.path();
        let dir = ["/index.html", "/catalog.json", "/themes.json", "/themes-v2.json"]
            .into_iter()
            .find_map(|suffix| path.strip_suffix(suffix))
            .unwrap_or(path)
            .trim_end_matches('/');
        ensure!(
            dir.is_empty()
                || (dir.starts_with('/')
                    && dir[1..].split('/').all(|part| {
                        !part.is_empty()
                            && !part.starts_with('.')
                            && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))
                    })),
            "主题市场目录路径无效。"
        );
        let base = format!("{}://{}{dir}/", uri.scheme_str().unwrap(), uri.authority().unwrap());
        Ok(Self {
            base,
            agent: config.build().new_agent(),
        })
    }

    // The caller supplies only fixed catalog paths or paths already bound to a digest.
    fn fetch(&self, file: &str, limit: usize) -> Result<Vec<u8>> {
        let response = self
            .agent
            .get(format!("{}{file}", self.base))
            .call()
            .context("无法连接主题市场。")?;
        ensure!(response.status() == 200, "主题市场文件不允许重定向。");
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)?;
        ensure!(!bytes.is_empty() && bytes.len() <= limit, "主题市场文件大小异常。");
        Ok(bytes)
    }

    fn catalog(&self) -> Result<Catalog> {
        // Only an absent v2 endpoint permits downgrading to the admin-only protocol.
        let (format, bytes) = match self.fetch("themes-v2.json", CATALOG_LIMIT) {
            Ok(bytes) => (2, bytes),
            Err(error) if matches!(error.downcast_ref::<ureq::Error>(), Some(ureq::Error::StatusCode(404))) => {
                (1, self.fetch("themes.json", CATALOG_LIMIT)?)
            }
            Err(error) => return Err(error),
        };
        let mut catalog: Catalog = serde_json::from_slice(&bytes).context("主题市场目录格式无效。")?;
        ensure!(
            catalog.format == format && catalog.themes.len() <= 256,
            "不支持此主题目录格式或条目过多。"
        );
        let mut ids = BTreeSet::new();
        for entry in &mut catalog.themes {
            if format == 1 {
                ensure!(
                    entry.target.is_empty() || entry.target == "admin",
                    "旧版目录仅支持后台主题。"
                );
                entry.target = "admin".into();
            }
            entry.validate()?;
            ensure!(ids.insert(&entry.id), "市场中存在重复的主题 ID。");
            entry.preview = format!("{}{}", self.base, entry.preview);
        }
        Ok(catalog)
    }
}

#[derive(Deserialize, Serialize)]
struct Catalog {
    format: u32,
    themes: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
struct Entry {
    id: String,
    name: String,
    description: String,
    author: String,
    version: String,
    api: u32,
    #[serde(default)]
    target: String,
    preview: String,
    file: String,
    sha256: String,
    size: usize,
}

impl Entry {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.api == 1
                && matches!(self.target.as_str(), "admin" | "frontend" | "both")
                && self.id.len() <= 64
                && self.id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && self
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                && !self.id.eq_ignore_ascii_case("pear")
                && self.version.len() <= 64
                && semver::Version::parse(&self.version).is_ok()
                && !self.name.trim().is_empty()
                && self.name.chars().count() <= 64
                && self.description.chars().count() <= 500
                && self.author.chars().count() <= 80
                && [&self.name, &self.description, &self.author]
                    .iter()
                    .all(|s| !s.chars().any(char::is_control)),
            "市场中的主题信息无效或 API 不兼容。"
        );
        let stem = format!("themes/{}-{}", self.id, self.sha256);
        ensure!(
            (1..=THEME_LIMIT).contains(&self.size)
                && self.sha256.len() == 64
                && self.sha256.bytes().all(|c| c.is_ascii_hexdigit())
                && self.file == format!("{stem}.zip")
                && self.preview == format!("{stem}.png"),
            "市场中的主题资源路径、大小或摘要无效。"
        );
        Ok(())
    }
}

/// Normalize the preview URL after checking every entry in the remote catalog.
pub fn list(url: &str) -> Result<Value> {
    Ok(serde_json::to_value(Market::new(url)?.catalog()?)?)
}

/// Re-check current availability before retrieving a previously selected package.
pub fn download(url: &str, id: &str, version: &str, sha256: &str) -> Result<Vec<u8>> {
    let market = Market::new(url)?;
    let entry = market
        .catalog()?
        .themes
        .into_iter()
        .find(|item| item.id == id && item.version == version && item.sha256 == sha256)
        .context("主题已变更或已下架，请刷新目录后重新选择。")?;
    let bytes = market.fetch(&entry.file, entry.size)?;
    ensure!(
        bytes.len() == entry.size && hex::encode(Sha256::digest(&bytes)).eq_ignore_ascii_case(sha256),
        "主题包大小或 SHA-256 校验失败。"
    );
    let package = theme_package::parse(&bytes)?;
    ensure!(
        package.id == id
            && package.target == entry.target
            && package.version == version
            && package.name == entry.name
            && package.author == entry.author
            && package.description == entry.description,
        "主题包内容与市场目录不一致。"
    );
    Ok(bytes)
}
