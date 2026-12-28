//! Publish through the same verified developer workspace as the website.
use super::{archive, read_source, theme::UNIVERSAL, Kind, Plugin};
use crate::market::{plain, Client, MarketArgs};
use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Args)]
pub(super) struct PublishArgs {
    #[command(flatten)]
    market: MarketArgs,
    /// 功能插件已测试的数据库，默认 sqlite，多个用逗号分隔。主题请省略
    #[arg(long, alias = "db-driver", value_delimiter = ',', value_parser = ["sqlite", "postgres", "mysql"])]
    driver: Vec<String>,
    /// 版本更新说明，省略时保留已有说明
    #[arg(long)]
    changelog: Option<String>,
    /// 首次创建时设置访问类型，默认免费。仅官方账号可发布私有和付费插件
    #[arg(long, value_parser = ["free", "private", "paid"])]
    access: Option<String>,
    /// 付费插件价格（人民币元，如 19.90），仅与 --access paid 一起使用
    #[arg(long = "price", value_name = "CNY", required_if_eq("access", "paid"), value_parser = parse_price)]
    price_cents: Option<u64>,
}

fn parse_price(value: &str) -> Result<u64, &'static str> {
    const INVALID: &str = "请输入 0.01 至 999999.99 元，最多两位小数。";
    let (yuan, fraction) = match value.split_once('.') {
        Some((yuan, fraction)) if (1..=2).contains(&fraction.len()) => (yuan, fraction),
        Some(_) => return Err(INVALID),
        None => (value, ""),
    };
    if yuan.is_empty() || !yuan.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(INVALID);
    }
    format!("{yuan}{fraction:0<2}")
        .parse::<u64>()
        .ok()
        .filter(|price| (1..=99_999_999).contains(price))
        .ok_or(INVALID)
}

#[derive(Deserialize)]
struct Index {
    plugins: Vec<Listing>,
    #[serde(flatten)]
    permissions: PublishPermissions,
}

#[derive(Deserialize)]
struct PublishPermissions {
    access_version: Option<u64>,
    theme_api: Option<u64>,
    theme_targets: Option<Vec<String>>,
    user: Value,
    #[serde(default, deserialize_with = "private_permission")]
    can_publish_private: Option<bool>,
    #[serde(default)]
    can_publish_paid: bool,
}

// Only a missing field means the original v1 protocol. An explicit denial or malformed value wins over role.
fn private_permission<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<bool>, D::Error> {
    Ok(Some(Value::deserialize(input)? == true))
}

impl PublishPermissions {
    fn check_target(&self, target: &str) -> Result<()> {
        ensure!(self.theme_api == Some(1), "此市场未声明支持主题 API 1，已停止发布。");
        let supported = self
            .theme_targets
            .as_ref()
            .map_or(target == "admin", |targets| targets.iter().any(|t| t == target));
        ensure!(supported, "此市场未声明支持 {target} 主题，已停止发布。");
        Ok(())
    }

    fn check(&self, access: Option<&str>) -> Result<()> {
        match access {
            Some("private") => {
                let allowed = self
                    .can_publish_private
                    .unwrap_or_else(|| self.access_version == Some(1) && self.user["role"] == "official");
                ensure!(allowed, "仅官方账号可发布私有插件。");
            }
            Some("paid") => ensure!(self.can_publish_paid, "仅官方账号可发布付费插件。"),
            _ => (),
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Listing {
    id: u64,
    plugin_key: String,
    #[serde(default)]
    kind: Kind,
    access: Option<String>,
}

#[derive(Deserialize)]
struct Detail {
    plugin: Value,
    #[serde(flatten)]
    permissions: PublishPermissions,
    versions: Vec<Version>,
}

#[derive(Deserialize)]
struct Version {
    id: u64,
    version: String,
    published_revision_id: Option<u64>,
    head_revision_id: u64,
    revisions: Vec<Revision>,
}

#[derive(Deserialize)]
struct Revision {
    id: u64,
    parent_revision_id: Option<u64>,
    state: String,
    metadata: Value,
    changelog: String,
    variants: Vec<Variant>,
    validation_report: Option<Value>,
}

#[derive(Deserialize, PartialEq)]
struct Variant {
    driver: String,
    sha256: String,
    size: u64,
    notes: String,
}

struct Release {
    plugin: Plugin,
    theme_target: Option<String>,
    bytes: Vec<u8>,
    sha256: String,
    drivers: Vec<String>,
    changelog: Option<String>,
    access: Option<String>,
    price_cents: u64,
}

pub(super) fn run(root: &Path, args: PublishArgs) -> Result<()> {
    ensure!(
        args.price_cents.is_none() || args.access.as_deref() == Some("paid"),
        "仅 --access paid 可指定 --price。"
    );
    ensure!(
        root.join("plugin.toml").is_file(),
        "请在包含 plugin.toml 的插件根目录运行 plugin publish。"
    );
    let plugin = read_source(root)?;
    let drivers = match plugin.kind {
        Kind::Theme => {
            ensure!(args.driver.is_empty(), "主题使用通用包，请移除 --driver 参数。");
            vec![UNIVERSAL.into()]
        }
        Kind::Plugin if args.driver.is_empty() => vec!["sqlite".into()],
        Kind::Plugin => args.driver,
    };
    ensure!(
        !plugin.description.trim().is_empty() && plugin.description.chars().count() <= 10000,
        "请在 plugin.toml 中填写插件介绍 description（最多 10000 字）。"
    );
    ensure!(
        args.changelog.as_ref().is_none_or(|s| s.chars().count() <= 10000),
        "更新说明不能超过 10000 字。"
    );
    let (mut client, index) = args.market.authenticated::<Index>()?;
    ensure!(
        plugin.kind != Kind::Theme || index.permissions.theme_api == Some(1),
        "此市场未声明支持主题 API 1，已停止发布。"
    );
    let supports_access = index.permissions.access_version == Some(1);
    ensure!(
        !matches!(args.access.as_deref(), Some("private" | "paid")) || supports_access,
        "此市场未声明支持私有和付费插件，已停止发布。"
    );
    let existing = index.plugins.iter().find(|p| p.plugin_key == plugin.id);
    ensure!(
        existing.is_none_or(|entry| entry.kind == plugin.kind),
        "此 ID 已用于其他插件类型，请更换 ID。"
    );
    let listed_access = existing.and_then(|p| p.access.as_deref());
    index.permissions.check(args.access.as_deref())?;
    index.permissions.check(listed_access)?;
    let mut bytes = Vec::new();
    archive::package(&plugin)?
        .take(archive::MAX_ARCHIVE as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= archive::MAX_ARCHIVE, "插件包超过 64 MiB。");
    let theme_target = if plugin.kind == Kind::Theme {
        let target = crate::theme_package::parse(&bytes)?.target;
        index.permissions.check_target(&target)?;
        Some(target)
    } else {
        None
    };
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let mut release = Release {
        plugin,
        theme_target,
        bytes,
        sha256,
        drivers,
        changelog: args.changelog.map(|s| s.trim().to_owned()),
        access: args.access,
        price_cents: args.price_cents.unwrap_or_default(),
    };
    eprintln!("目标市场 {}（{}）", client.origin, release.drivers.join(", "));
    let id = match existing {
        Some(listing) => listing.id,
        None => release.create(&mut client, supports_access)?,
    };
    let path = format!("/developer/plugins/{id}");
    let link = format!("{}{path}", client.origin);
    let message = release
        .submit(&mut client, &path, listed_access)
        .with_context(|| format!("未完成发布，请核对 {link}"))?;
    println!("{} {} {message}\n{link}", release.plugin.id, release.plugin.version);
    Ok(())
}

impl Release {
    fn metadata(&self, key: &str) -> Value {
        let p = &self.plugin;
        let mut metadata = json!({
            (key): p.id,
            "name": p.name,
            "category": p.category,
            "description": p.description,
            "required": p.required,
            "optional": p.optional,
            "default_enabled": p.default_enabled
        });
        if p.kind == Kind::Theme {
            metadata["kind"] = json!("theme");
        }
        metadata
    }

    fn create(&self, client: &mut Client, supports_access: bool) -> Result<u64> {
        let mut profile = self.metadata("plugin_key");
        if supports_access {
            profile["access"] = json!(self.access.as_deref().unwrap_or("free"));
            profile["price_cents"] = json!(self.price_cents);
        }
        let target = client.post("/developer/plugins", &profile)?;
        target
            .strip_prefix("/developer/plugins/")
            .and_then(|id| id.parse().ok())
            .context("市场未确认插件编号。")
    }

    fn private(&self) -> bool {
        self.access.as_deref() == Some("private")
    }

    fn submit(&mut self, client: &mut Client, path: &str, listed_access: Option<&str>) -> Result<&'static str> {
        let detail = self.detail(client, path)?;
        ensure!(
            listed_access.is_none_or(|access| detail.plugin["access"] == access),
            "市场列表和详情中的访问类型不一致，已停止发布。"
        );
        if self.access.is_none() {
            self.access = detail.plugin["access"].as_str().map(str::to_owned);
            self.price_cents = detail.plugin["price_cents"].as_u64().unwrap_or_default();
        }
        let (version, head) = self.prepare(client, path, detail)?;
        if head.state == "published" {
            ensure!(
                self.matches(&head),
                "个人插件库中已有该版本，请在 plugin.toml 中更新版本号。"
            );
            return Ok("已在个人插件库中，未重复提交。");
        }
        if head.state == "submitted" {
            ensure!(
                self.matches(&head),
                "该版本已送审且内容不同，请等待审核结果或更新版本号。"
            );
            return Ok("已在审核队列中，未重复提交。");
        }
        let head = self.upload_drivers(client, path, version, head)?;
        self.finish(client, path, version, head)?;
        if self.private() {
            Ok("已存入个人插件库，仅本人可见。")
        } else {
            Ok("已提交审核，审核通过后上架。")
        }
    }

    fn detail(&self, client: &mut Client, path: &str) -> Result<Detail> {
        let detail: Detail = client.workspace(path)?;
        let id = detail.plugin["id"].as_u64().context("市场未返回插件编号。")?;
        ensure!(
            path == format!("/developer/plugins/{id}") && detail.plugin["plugin_key"] == self.plugin.id,
            "市场插件信息不匹配。"
        );
        if let Some(target) = self.theme_target.as_deref() {
            detail.permissions.check_target(target)?;
        }
        let valid_kind = match self.plugin.kind {
            Kind::Theme => detail.plugin["kind"] == "theme",
            Kind::Plugin => detail.plugin.get("kind").is_none() || detail.plugin["kind"] == "plugin",
        };
        ensure!(valid_kind, "市场返回的插件类型与本地清单不一致。");
        ensure!(
            detail
                .versions
                .iter()
                .flat_map(|v| &v.revisions)
                .flat_map(|r| &r.variants)
                .all(|variant| (variant.driver == UNIVERSAL) == (self.plugin.kind == Kind::Theme)),
            "市场返回的安装包类型与本地清单不一致。"
        );
        detail.permissions.check(detail.plugin["access"].as_str())?;
        if let Some(access) = &self.access {
            let plugin = &detail.plugin;
            let legacy_free = access == "free" && plugin.get("access").is_none() && plugin.get("price_cents").is_none();
            ensure!(
                legacy_free || (plugin["access"] == *access && plugin["price_cents"] == self.price_cents),
                "市场返回的访问类型或价格与指定值不符，已停止发布。插件创建后不能更改访问类型和价格。"
            );
        }
        Ok(detail)
    }

    fn prepare(&self, client: &mut Client, path: &str, detail: Detail) -> Result<(u64, Revision)> {
        let version = detail.versions.into_iter().find(|v| v.version == self.plugin.version);
        let current = version.map(|v| v.head(self.private())).transpose()?;
        if let Some((version, head)) = current {
            if matches!(head.state.as_str(), "submitted" | "published") {
                return Ok((version, head));
            }
            ensure!(
                matches!(
                    head.state.as_str(),
                    "draft" | "ready" | "pending" | "invalid" | "interrupted" | "returned"
                ),
                "该修订不可编辑，请检查版本状态。"
            );
            self.sync_profile(client, path, &detail.plugin)?;
            return Ok((version, head));
        }
        self.sync_profile(client, path, &detail.plugin)?;
        let body = json!({
            "version": self.plugin.version,
            "changelog": self.changelog.as_deref().unwrap_or_default()
        });
        let target = client.post(&format!("{path}/versions"), &body)?;
        ensure!(target == path, "市场未确认版本创建。");
        let (version, head) = self.current(client, path)?;
        ensure!(
            head.state == "draft" && head.variants.is_empty(),
            "新版本已变更，请刷新后重试。"
        );
        Ok((version, head))
    }

    fn sync_profile(&self, client: &mut Client, path: &str, remote: &Value) -> Result<()> {
        let profile = self.metadata("plugin_key");
        if profile
            .as_object()
            .unwrap()
            .iter()
            .any(|(key, value)| remote[key] != *value)
        {
            let target = client.write("PATCH", path, "application/json", &serde_json::to_vec(&profile)?)?;
            ensure!(target == path, "市场未确认资料更新。");
        }
        Ok(())
    }

    fn upload_drivers(&self, client: &mut Client, path: &str, version: u64, mut head: Revision) -> Result<Revision> {
        let revisions = format!("{path}/versions/{version}/revisions");
        let changelog = self.changelog.as_deref().unwrap_or(&head.changelog).to_owned();
        for driver in &self.drivers {
            if head.state != "returned"
                && head.metadata == self.metadata("id")
                && head.changelog == changelog
                && self.has_package(&head, driver)
            {
                continue;
            }
            eprintln!("正在上传 {} {}（{driver}）…", self.plugin.id, self.plugin.version);
            let (content_type, data) = self.upload(&head, driver, &changelog)?;
            let target = client.write("POST", &revisions, &content_type, &data)?;
            drop(data);
            ensure!(target == path, "市场未确认上传。");
            let (v, next) = self.current(client, path)?;
            ensure!(
                v == version
                    && next.parent_revision_id == Some(head.id)
                    && head
                        .variants
                        .iter()
                        .filter(|v| &v.driver != driver)
                        .all(|v| next.variants.contains(v))
                    && self.has_package(&next, driver)
                    && next.metadata == self.metadata("id")
                    && next.changelog == changelog,
                "市场修订或插件包摘要不匹配，已停止发布。"
            );
            head = next;
        }
        ensure!(self.matches(&head), "数据库包与本地插件不匹配。");
        Ok(head)
    }

    fn finish(&self, client: &mut Client, path: &str, version: u64, mut head: Revision) -> Result<()> {
        let revision = head.id;
        let endpoint = format!("{path}/versions/{version}/revisions/{revision}");
        if head.state == "interrupted" {
            ensure!(
                client.post(&format!("{endpoint}/retries"), &json!({}))? == path,
                "无法重试市场校验。"
            );
            head = self.refresh(client, path, version, revision)?;
        }
        if head.state == "pending" {
            eprintln!("正在等待市场校验…");
            let start = Instant::now();
            while head.state == "pending" {
                ensure!(
                    start.elapsed() < Duration::from_secs(120),
                    "市场仍在校验，稍后重新执行相同命令可继续发布。"
                );
                std::thread::sleep(Duration::from_secs(2));
                head = self.refresh(client, path, version, revision)?;
            }
        }
        match head.state.as_str() {
            "submitted" | "published" => return Ok(()),
            "ready" => (),
            "invalid" => bail!("市场校验失败。{}", head.failure()),
            "interrupted" => bail!("市场校验中断，稍后重新执行相同命令可重试。"),
            _ => bail!("当前修订不可提交，请检查工作台。"),
        }
        ensure!(
            client.post(&format!("{endpoint}/submissions"), &json!({}))? == path,
            "市场未确认提交。"
        );
        let final_head = self.refresh(client, path, version, revision)?;
        if self.private() {
            ensure!(final_head.state == "published", "市场未确认插件已存入个人插件库。");
        } else {
            ensure!(final_head.state == "submitted", "市场未确认修订已进入审核队列。");
        }
        Ok(())
    }

    fn current(&self, client: &mut Client, path: &str) -> Result<(u64, Revision)> {
        self.detail(client, path)?
            .versions
            .into_iter()
            .find(|v| v.version == self.plugin.version)
            .context("市场没有返回目标版本。")?
            .head(self.private())
    }

    fn refresh(&self, client: &mut Client, path: &str, version: u64, revision: u64) -> Result<Revision> {
        let (id, head) = self.current(client, path)?;
        ensure!(
            id == version && head.id == revision && self.matches(&head),
            "修订已变更，已停止发布。"
        );
        Ok(head)
    }

    fn has_package(&self, head: &Revision, driver: &str) -> bool {
        head.variants
            .iter()
            .any(|v| v.driver == driver && v.sha256 == self.sha256 && v.size == self.bytes.len() as u64)
    }

    fn matches(&self, head: &Revision) -> bool {
        head.metadata == self.metadata("id")
            && self.changelog.as_ref().is_none_or(|text| text == &head.changelog)
            && self.drivers.iter().all(|driver| self.has_package(head, driver))
    }

    fn upload(&self, head: &Revision, driver: &str, changelog: &str) -> Result<(String, Vec<u8>)> {
        let keep = head
            .variants
            .iter()
            .filter(|v| v.driver != driver)
            .map(|v| v.driver.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let notes = head
            .variants
            .iter()
            .find(|v| v.driver == driver)
            .map_or("", |v| v.notes.as_str());
        let boundary = format!("pear-{:032x}", rand::random::<u128>());
        let mut body = Vec::with_capacity(self.bytes.len() + 2048);
        for (key, value) in [
            ("revision_id", head.id.to_string().as_str()),
            ("keep", &keep),
            ("driver", driver),
            ("notes", notes),
            ("changelog", changelog),
        ] {
            write!(
                body,
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )?;
        }
        let filename = format!("{}-{}.zip", self.plugin.id, self.plugin.version);
        write!(
            body,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"package\"; filename=\"{filename}\"\r\n\
             Content-Type: application/zip\r\n\r\n"
        )?;
        body.extend_from_slice(&self.bytes);
        write!(body, "\r\n--{boundary}--\r\n")?;
        Ok((format!("multipart/form-data; boundary={boundary}"), body))
    }
}

impl Version {
    fn head(self, private: bool) -> Result<(u64, Revision)> {
        let revision = self
            .revisions
            .into_iter()
            .find(|r| r.id == self.head_revision_id)
            .context("市场未返回当前修订。")?;
        if self.published_revision_id.is_some() || revision.state == "published" {
            ensure!(
                private && self.published_revision_id == Some(revision.id) && revision.state == "published",
                "此版本已发布，请在 plugin.toml 中更新版本号。"
            );
        }
        ensure!(
            !private || revision.state != "submitted",
            "私有插件不应进入审核队列，请检查工作台。"
        );
        Ok((self.id, revision))
    }
}

impl Revision {
    fn failure(&self) -> String {
        let Some(report) = &self.validation_report else {
            return String::new();
        };
        std::iter::once(report)
            .chain(report["variants"].as_array().into_iter().flatten())
            .flat_map(|part| part["issues"].as_array().into_iter().flatten())
            .filter_map(|issue| issue["reason"].as_str())
            .take(5)
            .map(plain)
            .collect::<Vec<_>>()
            .join("；")
    }
}

#[cfg(test)]
mod tests {
    use super::parse_price;

    #[test]
    fn prices_are_exact_in_fen_for_whole_and_fractional_amounts() {
        for (input, cents) in [
            ("0.01", 1),
            ("0.29", 29),
            ("19", 1900),
            ("19.9", 1990),
            ("999999.99", 99_999_999),
        ] {
            assert_eq!(parse_price(input), Ok(cents));
        }
    }
}
