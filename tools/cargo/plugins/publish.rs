//! Publish through the same verified developer workspace as the website.
use super::{archive, read_source, Plugin};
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
    /// 已测试的数据库。多个数据库共用同一个源码包时可用逗号分隔
    #[arg(long, alias = "db-driver", value_delimiter = ',', value_parser = ["sqlite", "postgres", "mysql"], default_value = "sqlite")]
    driver: Vec<String>,
    /// 版本更新说明，省略时保留已有说明
    #[arg(long)]
    changelog: Option<String>,
}

#[derive(Deserialize)]
struct Index {
    plugins: Vec<Listing>,
}

#[derive(Deserialize)]
struct Listing {
    id: u64,
    plugin_key: String,
}

#[derive(Deserialize)]
struct Detail {
    plugin: Value,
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
    bytes: Vec<u8>,
    sha256: String,
    drivers: Vec<String>,
    changelog: Option<String>,
}

pub(super) fn run(root: &Path, args: PublishArgs) -> Result<()> {
    ensure!(
        root.join("plugin.toml").is_file(),
        "请在包含 plugin.toml 的插件根目录运行 plugin publish。"
    );
    let plugin = read_source(root)?;
    ensure!(
        !plugin.description.trim().is_empty() && plugin.description.chars().count() <= 10000,
        "请在 plugin.toml 中填写插件介绍 description（最多 10000 字）。"
    );
    ensure!(
        args.changelog.as_ref().is_none_or(|s| s.chars().count() <= 10000),
        "更新说明不能超过 10000 字。"
    );
    let mut client = args.market.authenticated()?;
    let index: Index = client.workspace("/developer")?;
    let mut bytes = Vec::new();
    archive::package(&plugin)?
        .take(archive::MAX_ARCHIVE as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= archive::MAX_ARCHIVE, "插件包超过 64 MiB。");
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let release = Release {
        plugin,
        bytes,
        sha256,
        drivers: args.driver,
        changelog: args.changelog.map(|s| s.trim().to_owned()),
    };
    eprintln!("目标市场 {}（{}）", client.origin, release.drivers.join(", "));
    let id = release.plugin_id(&mut client, index)?;
    let path = format!("/developer/plugins/{id}");
    let link = format!("{}{path}", client.origin);
    let message = release
        .submit(&mut client, &path, id)
        .with_context(|| format!("未完成送审，请核对 {link}"))?;
    println!("{} {} {message}\n{link}", release.plugin.id, release.plugin.version);
    Ok(())
}

impl Release {
    fn metadata(&self, key: &str) -> Value {
        let p = &self.plugin;
        json!({
            (key): p.id,
            "name": p.name,
            "category": p.category,
            "description": p.description,
            "required": p.required,
            "optional": p.optional,
            "default_enabled": p.default_enabled
        })
    }

    fn plugin_id(&self, client: &mut Client, index: Index) -> Result<u64> {
        if let Some(plugin) = index.plugins.iter().find(|p| p.plugin_key == self.plugin.id) {
            return Ok(plugin.id);
        }
        let target = client.post("/developer/plugins", &self.metadata("plugin_key"))?;
        target
            .strip_prefix("/developer/plugins/")
            .and_then(|id| id.parse().ok())
            .context("市场未确认插件编号。")
    }

    fn submit(&self, client: &mut Client, path: &str, id: u64) -> Result<&'static str> {
        let (version, head) = self.prepare(client, path, id)?;
        if head.state == "submitted" {
            ensure!(
                self.matches(&head),
                "该版本已送审且内容不同，请等待审核结果或更新版本号。"
            );
            return Ok("已在审核队列中，未重复提交。");
        }
        let head = self.upload_drivers(client, path, version, head)?;
        self.request_review(client, path, version, head)?;
        Ok("已提交审核，审核通过后上架。")
    }

    fn prepare(&self, client: &mut Client, path: &str, id: u64) -> Result<(u64, Revision)> {
        let detail: Detail = client.workspace(path)?;
        ensure!(
            detail.plugin["id"] == id && detail.plugin["plugin_key"] == self.plugin.id,
            "市场插件信息不匹配。"
        );
        let version = detail.versions.into_iter().find(|v| v.version == self.plugin.version);
        let current = version.map(Version::head).transpose()?;
        if let Some((version, head)) = current {
            if head.state == "submitted" {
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
                "市场修订或插件包摘要不匹配，已停止送审。"
            );
            head = next;
        }
        ensure!(self.matches(&head), "数据库包与本地插件不匹配。");
        Ok(head)
    }

    fn request_review(&self, client: &mut Client, path: &str, version: u64, mut head: Revision) -> Result<()> {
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
                    "市场仍在校验，稍后重新执行相同命令可继续送审。"
                );
                std::thread::sleep(Duration::from_secs(2));
                head = self.refresh(client, path, version, revision)?;
            }
        }
        match head.state.as_str() {
            "submitted" => return Ok(()),
            "ready" => (),
            "invalid" => bail!("市场校验失败。{}", head.failure()),
            "interrupted" => bail!("市场校验中断，稍后重新执行相同命令可重试。"),
            _ => bail!("当前修订不可送审，请检查工作台。"),
        }
        ensure!(
            client.post(&format!("{endpoint}/submissions"), &json!({}))? == path,
            "市场未确认送审。"
        );
        let final_head = self.refresh(client, path, version, revision)?;
        ensure!(final_head.state == "submitted", "市场未确认修订已进入审核队列。");
        Ok(())
    }

    fn current(&self, client: &mut Client, path: &str) -> Result<(u64, Revision)> {
        let detail: Detail = client.workspace(path)?;
        ensure!(detail.plugin["plugin_key"] == self.plugin.id, "市场插件不匹配。");
        detail
            .versions
            .into_iter()
            .find(|v| v.version == self.plugin.version)
            .context("市场没有返回目标版本。")?
            .head()
    }

    fn refresh(&self, client: &mut Client, path: &str, version: u64, revision: u64) -> Result<Revision> {
        let (id, head) = self.current(client, path)?;
        ensure!(
            id == version && head.id == revision && self.matches(&head),
            "修订已变更，已停止送审。"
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
    fn head(self) -> Result<(u64, Revision)> {
        ensure!(
            self.published_revision_id.is_none(),
            "此版本已发布，请在 plugin.toml 中更新版本号。"
        );
        let revision = self
            .revisions
            .into_iter()
            .find(|r| r.id == self.head_revision_id)
            .context("市场未返回当前修订。")?;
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
