//! The CLI and web host transact against the same local registry, including before the
//! first project database migration. Only converted image assets leave private storage.
use crate::theme_package;
use anyhow::ensure;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

const BUILTIN: &str = "pear";

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Selection {
    id: String,
    version: String,
    settings: Value,
}

impl Selection {
    fn enabled(&self) -> bool {
        self.id != BUILTIN || self.settings.as_object().is_some_and(|s| !s.is_empty())
    }
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            id: BUILTIN.into(),
            version: "1.0.0".into(),
            settings: serde_json::json!({}),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Item {
    #[serde(default = "admin_target")]
    target: String,
    id: String,
    version: String,
    name: String,
    description: String,
    author: String,
    source: String,
    digest: String,
    theme: Value,
    preview_hash: String,
    login_hash: Option<String>,
}

fn admin_target() -> String {
    "admin".to_owned()
}

impl Item {
    fn supports(&self, target: &str) -> bool {
        self.target == target || self.target == "both"
    }

    fn matches(&self, selection: &Selection) -> bool {
        self.id == selection.id && self.version == selection.version
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Registry {
    revision: u64,
    #[serde(flatten)]
    admin: Surface,
    #[serde(default)]
    frontend: Surface,
    items: Vec<Item>,
    history: Vec<Value>,
}

impl Registry {
    fn surface(&self, target: &str) -> Result<&Surface> {
        match target {
            "admin" => Ok(&self.admin),
            "frontend" => Ok(&self.frontend),
            _ => anyhow::bail!("请选择后台或前台"),
        }
    }

    fn surface_mut(&mut self, target: &str) -> Result<&mut Surface> {
        match target {
            "admin" => Ok(&mut self.admin),
            "frontend" => Ok(&mut self.frontend),
            _ => anyhow::bail!("请选择后台或前台"),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Surface {
    active: Selection,
    previous: Option<Selection>,
    preferences: BTreeMap<String, Value>,
}

impl Surface {
    fn remembered(&self, id: &str) -> Value {
        self.preferences
            .get(id)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}))
    }

    fn activate(&mut self, selected: Selection) {
        if selected != self.active {
            self.preferences.insert(selected.id.clone(), selected.settings.clone());
            self.previous = Some(std::mem::replace(&mut self.active, selected));
        }
    }
}

pub struct Store {
    dir: PathBuf,
}

fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn check_dir(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(metadata) => ensure!(metadata.is_dir(), "主题存储不允许符号链接或非目录路径"),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join("storage/themes"),
        }
    }

    fn load(&self) -> Result<Registry> {
        check_dir(self.dir.parent().unwrap())?;
        check_dir(&self.dir)?;
        let path = self.dir.join("registry.json");
        ensure!(!path.is_symlink(), "主题索引不允许符号链接");
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).context("主题索引不可用，请恢复备份"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Registry::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn asset_dir(&self, item: &Item) -> Result<PathBuf> {
        let mut path = self.dir.clone();
        for part in [&item.id, &item.version, &item.digest] {
            ensure!(
                !part.is_empty()
                    && !part.starts_with('.')
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+' | b'_')),
                "资源路径非法"
            );
            path.push(part);
            check_dir(&path)?;
        }
        Ok(path)
    }

    fn read_image(&self, item: &Item, login: bool) -> Result<Vec<u8>> {
        let (name, expected) = if login {
            ("login.png", item.login_hash.as_ref().context("没有登录插图")?)
        } else {
            ("preview.png", &item.preview_hash)
        };
        let path = self.asset_dir(item)?.join(name);
        ensure!(
            !path.is_symlink() && path.metadata()?.len() <= 40 * 1024 * 1024,
            "无效主题图片"
        );
        let data = fs::read(path)?;
        ensure!(digest(&data) == *expected, "主题图片校验失败");
        Ok(data)
    }

    fn check_selection(&self, reg: &Registry, target: &str, selected: &Selection) -> Result<()> {
        theme_package::settings_for(target, &selected.settings, true)?;
        if selected.id == BUILTIN {
            return Ok(());
        }
        let item = reg.items.iter().find(|i| i.matches(selected)).context("主题未安装")?;
        ensure!(item.supports(target), "主题不适用于所选范围");
        theme_package::validate_for(&item.target, &item.theme)?;
        self.read_image(item, false)?;
        if target == "admin" && item.login_hash.is_some() {
            self.read_image(item, true)?;
        }
        Ok(())
    }

    pub fn image(&self, hash: &str, login: bool, public: bool) -> Result<Vec<u8>> {
        let reg = self.load()?;
        let item = reg.items.iter().find(|i| i.digest == hash).context("无此主题")?;
        ensure!(!public || (login && item.matches(&reg.admin.active)), "未启用的资源");
        self.read_image(item, login)
    }

    fn describe(&self, reg: &Registry) -> Value {
        let mut items = vec![
            serde_json::json!({"id":BUILTIN,"target":"both","frontendSettings":reg.frontend.remembered(BUILTIN),"name":"梨青","version":"1.0.0","description":"系统内置主题","author":"Pear Admin","source":"builtin","digest":"","theme":{},"settings":reg.admin.remembered(BUILTIN),"preview":null,"loginImage":null}),
        ];
        for i in &reg.items {
            items.push(serde_json::json!({"id":i.id,"target":i.target,"frontendSettings":reg.frontend.remembered(&i.id),"name":i.name,"version":i.version,"description":i.description,"author":i.author,"source":i.source,"digest":i.digest,"theme":i.theme,
                "settings":reg.admin.remembered(&i.id),
                "preview":format!("/system/theme/thumbnail/{}",i.digest),
                "loginImage":i.login_hash.as_ref().map(|_|format!("/system/theme/illustration/{}",i.digest))}));
        }
        let fault = |target, surface: &Surface| {
            self.check_selection(reg, target, &surface.active).err().map(|_| {
                if target == "frontend" {
                    "前台主题资源损坏，页面暂时保持原样。请重新安装原始主题包或回退。"
                } else {
                    "后台主题资源损坏，已临时使用梨青。请重新安装原始主题包或回退。"
                }
            })
        };
        serde_json::json!({
            "revision":reg.revision, "items":items,
            "active":reg.admin.active, "previous":reg.admin.previous, "fault":fault("admin", &reg.admin),
            "frontend":{"enabled":reg.frontend.active.enabled(),"active":reg.frontend.active, "previous":reg.frontend.previous, "fault":fault("frontend",&reg.frontend)}
        })
    }

    pub fn list(&self) -> Result<Value> {
        Ok(self.describe(&self.load()?))
    }

    pub fn snapshot(&self) -> Result<Value> {
        self.snapshot_for("admin")
    }

    pub fn snapshot_for(&self, target: &str) -> Result<Value> {
        let reg = self.load()?;
        let active = &reg.surface(target)?.active;
        self.check_selection(&reg, target, active)?;
        let mut value = serde_json::to_value(active)?;
        value["revision"] = serde_json::json!(reg.revision);
        value["theme"] = serde_json::json!({});
        if target == "admin" {
            value["loginImage"] = Value::Null;
        } else {
            value["enabled"] = serde_json::json!(active.enabled());
        }
        if let Some(item) = reg.items.iter().find(|i| i.matches(active)) {
            if target == "frontend" {
                value["theme"] = item.theme["frontend"].clone();
                return Ok(value);
            }
            value["theme"] = item.theme.clone();
            if let Some(theme) = value["theme"].as_object_mut() {
                theme.remove("frontend");
            }
            if item.login_hash.is_some() {
                value["loginImage"] = serde_json::json!(format!("/system/theme/image/{}", item.digest));
                value["theme"]["login"]["image"] = value["loginImage"].clone();
            }
        }
        Ok(value)
    }

    fn transaction(
        &self,
        revision: Option<u64>,
        actor: &str,
        action: &str,
        edit: impl FnOnce(&mut Registry) -> Result<Option<PathBuf>>,
    ) -> Result<Value> {
        check_dir(self.dir.parent().unwrap())?;
        check_dir(&self.dir)?;
        fs::create_dir_all(&self.dir)?;
        let lock = self.dir.join("registry.lock");
        ensure!(!lock.is_symlink(), "主题锁路径非法");
        let handle = OpenOptions::new().create(true).truncate(false).write(true).open(lock)?;
        fs2::FileExt::lock_exclusive(&handle)?;
        let mut reg = self.load()?;
        let before = reg.admin.active.clone();
        let front_before = reg.frontend.active.clone();
        let result = if revision.is_some_and(|rev| rev != reg.revision) {
            Err(anyhow::anyhow!("主题状态已变更，请刷新后再试"))
        } else {
            edit(&mut reg)
        };
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        if let Err(error) = &result {
            self.audit(
                serde_json::json!({"at":timestamp,"actor":actor,"action":action,"error":error.to_string(),"revision":reg.revision}),
            )?;
        }
        let cleanup = result?;
        reg.revision += 1;
        let record = serde_json::json!({"at":timestamp,"actor":actor,"action":action,"from":before,"to":reg.admin.active,"frontend":{"from":front_before,"to":reg.frontend.active},"revision":reg.revision});
        reg.history.push(record);
        if reg.history.len() > 500 {
            reg.history.remove(0);
        }
        let mut temp = NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut temp, &reg)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(self.dir.join("registry.json"))?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        if let Some(e) = cleanup
            .and_then(|path| fs::remove_dir_all(path).err())
            .filter(|e| e.kind() != ErrorKind::NotFound)
        {
            self.audit(serde_json::json!({"at":timestamp,"actor":actor,"action":"cleanup","error":e.to_string()}))?;
        }
        Ok(self.describe(&reg))
    }

    fn audit(&self, line: Value) -> Result<()> {
        let log = self.dir.join("failures.jsonl");
        ensure!(!log.is_symlink(), "主题日志路径非法");
        writeln!(OpenOptions::new().append(true).create(true).open(log)?, "{line}")?;
        Ok(())
    }

    pub fn supports_scoped(&self) -> bool {
        // Old generated hosts silently discard fields they do not understand.
        let root = self.dir.parent().unwrap().parent().unwrap();
        let sources = [root.join("src/theme_store.rs"), root.join("tools/cargo/theme_store.rs")];
        !sources.iter().any(|p| p.exists())
            || sources
                .iter()
                .any(|p| fs::read_to_string(p).is_ok_and(|s| s.contains("fn snapshot_for(")))
    }

    pub fn install(&self, bytes: &[u8], source: &str, actor: &str) -> Result<Value> {
        let pkg = match theme_package::parse(bytes) {
            Ok(pkg) => pkg,
            Err(error) => return self.transaction(None, actor, "install rejected", |_| Err(error)),
        };
        ensure!(
            pkg.target == "admin" || self.supports_scoped(),
            "当前项目仅支持后台主题，请先升级宿主"
        );
        let item = Item {
            target: pkg.target,
            id: pkg.id,
            version: pkg.version,
            name: pkg.name,
            description: pkg.description,
            author: pkg.author,
            source: source.to_owned(),
            digest: digest(bytes),
            theme: pkg.theme,
            preview_hash: digest(&pkg.preview),
            login_hash: pkg.login.as_deref().map(digest),
        };
        let action = format!("install {}@{} {}", item.id, item.version, item.digest);
        self.transaction(None, actor, &action, |reg| {
            let existing = reg.items.iter().find(|i| i.id == item.id && i.version == item.version);
            if let Some(prev) = existing {
                ensure!(
                    prev.digest == item.digest,
                    "同版本主题内容不一致，无法覆盖。请先递增版本号"
                );
            }
            let path = self.asset_dir(&item)?;
            let parent = path.parent().unwrap();
            fs::create_dir_all(parent)?;
            let staged = tempfile::tempdir_in(parent)?;
            fs::write(staged.path().join("preview.png"), pkg.preview)?;
            if let Some(login) = pkg.login {
                fs::write(staged.path().join("login.png"), login)?;
            }
            if path.exists() {
                // Reinstalling identical bytes can repair a missing or corrupt asset.
                for file in fs::read_dir(staged.path())? {
                    let file = file?;
                    fs::rename(file.path(), path.join(file.file_name()))?;
                }
            } else {
                fs::rename(staged.path(), &path)?;
            }
            if existing.is_none() {
                reg.items.push(item);
            }
            Ok(None)
        })
    }

    pub fn apply(
        &self,
        id: &str,
        version: Option<&str>,
        settings: Option<Value>,
        revision: Option<u64>,
        actor: &str,
    ) -> Result<Value> {
        self.apply_to("admin", id, version, settings, revision, actor)
    }

    pub fn apply_to(
        &self,
        target: &str,
        id: &str,
        version: Option<&str>,
        settings: Option<Value>,
        revision: Option<u64>,
        actor: &str,
    ) -> Result<Value> {
        self.transaction(revision, actor, &format!("apply {target}"), |reg| {
            ensure!(matches!(target, "admin" | "frontend" | "both"), "未知主题范围");
            let version = if id == BUILTIN {
                ensure!(version.is_none_or(|v| v == "1.0.0"), "内置版本无效");
                "1.0.0".to_owned()
            } else {
                reg.items
                    .iter()
                    .filter(|i| i.id == id && i.supports(target) && version.is_none_or(|v| i.version == v))
                    .max_by_key(|i| semver::Version::parse(&i.version).ok())
                    .context("未找到已安装的主题版本")?
                    .version
                    .clone()
            };
            let scopes: &[&str] = if target == "both" {
                if let Some(overrides) = &settings {
                    let obj = overrides.as_object().context("全站设置须按前后台分组")?;
                    ensure!(
                        obj.keys().all(|k| matches!(k.as_str(), "frontend" | "admin")),
                        "未知全站设置"
                    );
                }
                &["admin", "frontend"]
            } else {
                &[target]
            };
            for &scope in scopes {
                let surface = reg.surface(scope)?;
                let overrides = if target == "both" {
                    settings.as_ref().and_then(|v| v.get(scope))
                } else {
                    settings.as_ref()
                };
                let next = Selection {
                    id: id.to_owned(),
                    version: version.clone(),
                    settings: overrides.cloned().unwrap_or_else(|| surface.remembered(id)),
                };
                self.check_selection(reg, scope, &next)?;
                let invalid = self.check_selection(reg, scope, &surface.active).is_err();
                let surface = reg.surface_mut(scope)?;
                surface.activate(next);
                if invalid {
                    surface.previous = None;
                }
            }
            Ok(None)
        })
    }

    pub fn forget_rollback(&self, revision: Option<u64>, actor: &str) -> Result<Value> {
        self.forget_rollback_for("admin", revision, actor)
    }

    pub fn forget_rollback_for(&self, target: &str, revision: Option<u64>, actor: &str) -> Result<Value> {
        self.transaction(revision, actor, &format!("forget-rollback {target}"), |reg| {
            reg.surface_mut(target)?
                .previous
                .take()
                .context("没有可放弃的回退记录")?;
            Ok(None)
        })
    }

    pub fn rollback(&self, revision: Option<u64>, actor: &str) -> Result<Value> {
        self.rollback_for("admin", revision, actor)
    }

    pub fn rollback_for(&self, target: &str, revision: Option<u64>, actor: &str) -> Result<Value> {
        self.transaction(revision, actor, &format!("rollback {target}"), |reg| {
            let previous = reg
                .surface_mut(target)?
                .previous
                .take()
                .context("没有可恢复的上一版主题")?;
            self.check_selection(reg, target, &previous)?;
            let surface = reg.surface_mut(target)?;
            surface.activate(previous);
            surface.previous = None;
            Ok(None)
        })
    }

    pub fn remove(&self, id: &str, version: &str, purge: bool, revision: Option<u64>, actor: &str) -> Result<Value> {
        let action = format!("remove {id}@{version} purge={purge}");
        self.transaction(revision, actor, &action, |reg| {
            ensure!(id != BUILTIN, "不能移除内置主题");
            let index = reg
                .items
                .iter()
                .position(|i| i.id == id && i.version == version)
                .context("主题版本不存在")?;
            let item = &reg.items[index];
            for surface in [&reg.admin, &reg.frontend] {
                ensure!(!item.matches(&surface.active), "不能卸载当前主题");
                ensure!(
                    !surface.previous.as_ref().is_some_and(|p| item.matches(p)),
                    "该版本仍用于回退，不能卸载"
                );
            }
            let path = self.asset_dir(item)?;
            reg.items.remove(index);
            if purge {
                ensure!(
                    !reg.items.iter().any(|i| i.id == id),
                    "仍有其他版本，请卸载最后一个版本时清除设置"
                );
                reg.admin.preferences.remove(id);
                reg.frontend.preferences.remove(id);
            }
            Ok(Some(path))
        })
    }
}
