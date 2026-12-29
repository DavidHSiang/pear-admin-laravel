//! Private JSON bridge used by an authenticated Pear application. Only the detached worker
//! mutates the project, using the same lifecycle and synchronization as the public CLI.
use super::{archive, built_in_departments, check_id, contents, discover, enabled, put, with_lock, Catalog, Plugin};
use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

#[path = "console/catalog.rs"]
mod catalog;
#[path = "console/jobs.rs"]
mod jobs;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Request {
    op: String,
    actor: i64,
    scope: String,
    action: String,
    plugin: String,
    upload: Option<String>,
    file: PathBuf,
    expected: Option<Value>,
    revision: String,
    installed: BTreeSet<String>,
    active: BTreeSet<String>,
    conflicts: BTreeMap<String, String>,
    protected: BTreeSet<String>,
    custom_restart: bool,
    plugins: Vec<Update>,
}

#[derive(Deserialize)]
struct Update {
    id: String,
    version: String,
    sha256: String,
    file: PathBuf,
    expected: Option<Value>,
}

fn verify_market(plugin: &Plugin, hash: &str, expected: &Value) -> Result<()> {
    let item = serde_json::to_value(plugin)?;
    ensure!(expected["sha256"] == hash, "插件包校验失败");
    for key in ["id", "version", "name", "required", "optional", "default_enabled"] {
        ensure!(
            expected[key] == item[key] || (key == "default_enabled" && expected[key].is_null()),
            "插件清单与下载信息不一致"
        );
    }
    Ok(())
}

fn token() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn open(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "请使用普通文件。");
    Ok(file)
}

fn archive_bytes(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open(path)?
        .take(archive::MAX_ARCHIVE as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        (1..=archive::MAX_ARCHIVE).contains(&bytes.len()),
        "请选择不超过 64 MiB 的 ZIP 插件包"
    );
    Ok(bytes)
}

fn unpack(bytes: &[u8], dest: &Path, root: &Path) -> Result<Plugin> {
    let plugin =
        archive::unpack(io::Cursor::new(bytes), dest, None).context("无法读取插件 ZIP，请核对目录、清单和完整性")?;
    ensure!(plugin.id != "dept" || !built_in_departments(root), "项目已内置部门管理");
    Ok(plugin)
}

struct Panel<'a> {
    root: &'a Path,
    state: PathBuf,
}

impl<'a> Panel<'a> {
    fn new(root: &'a Path) -> Result<Self> {
        crate::require_root(root)?;
        let state = crate::local::private(root)?.join("plugin-manager");
        ensure!(!state.is_symlink(), "无效的插件管理目录");
        fs::DirBuilder::new().mode(0o700).recursive(true).create(&state)?;
        let meta = state.metadata()?;
        ensure!(
            meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o022 == 0,
            "请检查插件管理目录权限"
        );
        Ok(Self { root, state })
    }

    fn lock(&self) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.state.join("operation.lock"))?;
        ensure!(
            file.metadata()?.is_file() && file.metadata()?.nlink() == 1,
            "无效的管理锁"
        );
        file.try_lock_exclusive().context("已有插件操作正在进行")?;
        Ok(file)
    }

    fn pending(&self, r: &Request, ticket: &str) -> Result<PathBuf> {
        ensure!(r.actor > 0 && digest(&r.scope) && digest(ticket), "无效的上传凭据");
        let binding = sha(format!("{}{ticket}", r.scope).as_bytes());
        Ok(self.state.join(format!("pending-{}-{binding}.zip", r.actor)))
    }

    fn cleanup(&self, replace: Option<i64>) -> Result<()> {
        let prefix = replace.map(|id| format!("pending-{id}-"));
        for entry in fs::read_dir(&self.state)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("pending-")
                && name.ends_with(".zip")
                && entry.file_type()?.is_file()
                && (prefix.as_ref().is_some_and(|p| name.starts_with(p))
                    || entry.metadata()?.modified()?.elapsed().unwrap_or_default() > Duration::from_secs(900))
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn preview(&self, r: &Request, installed: &catalog::Installed) -> Result<Value> {
        let ticket = token();
        let path = self.pending(r, &ticket)?;
        let bytes = archive_bytes(&r.file).context("上传文件无效，请重新上传")?;
        let hash = sha(&bytes);
        let temp = TempDir::new_in(&self.state)?;
        let plugin = unpack(&bytes, temp.path(), self.root)?;
        let mut item = installed.upload(&plugin, r, &hash)?;
        if let Some(expected) = &r.expected {
            verify_market(&plugin, &hash, expected)?;
            item["source"] = json!("market");
        }
        self.cleanup(Some(r.actor))?;
        put(&path, Some(&bytes))?;
        Ok(
            json!({"item": item, "upload": ticket, "size":bytes.len(), "sha256":hash,
            "revision": installed.preview_revision(&hash)?}),
        )
    }

    fn process(&self, r: Request) -> Result<Value> {
        if r.op == "status" {
            return self.current();
        }
        if r.op == "list" {
            let job = self.current()?;
            if job["status"] == "running" {
                return Ok(json!({"items":[],"job":job,"revision":null}));
            }
            if let Ok(_lock) = self.lock() {
                self.cleanup(None)?;
            }
            return with_lock(self.root, |dir| {
                let installed = catalog::Installed::load(dir)?;
                let list = installed.catalog(self, &r)?;
                Ok(json!({"items":list.rows.values().collect::<Vec<_>>(),"revision":list.revision,"job":job}))
            });
        }
        let lock = self.lock()?;
        self.cleanup(None)?;
        if r.op == "discard" {
            let path = self.pending(&r, r.upload.as_deref().unwrap_or(""))?;
            if path.exists() {
                fs::remove_file(path)?;
            }
            return Ok(Value::Null);
        }
        match r.op.as_str() {
            "preview" => with_lock(self.root, |dir| self.preview(&r, &catalog::Installed::load(dir)?)),
            "change" | "update" => self.schedule(&r, lock),
            _ => bail!("无效的插件操作"),
        }
    }
}

pub(super) fn run(root: &Path, work: bool) -> Result<()> {
    if work {
        return Panel::new(root)?.worker();
    }
    let request: Result<Request, _> = serde_json::from_reader(io::stdin().lock().take(1024 * 1024));
    let preview = request.as_ref().is_ok_and(|r| r.op == "preview");
    let reply = match request
        .context("无效的插件请求")
        .and_then(|r| Panel::new(root)?.process(r))
    {
        Ok(data) => json!({"success":true,"data":data}),
        Err(error) => {
            eprintln!("{error:#}");
            let msg = error.to_string();
            let msg = if msg.contains('/') || msg.len() > 512 {
                "插件操作失败，请检查本机配置和插件包"
            } else {
                &msg
            };
            json!({"success":false,"invalid":preview,"msg":msg})
        }
    };
    println!("{reply}");
    Ok(())
}
