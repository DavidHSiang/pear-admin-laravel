use super::*;
use crate::plugins::{self, copy_plugin, order, validate};
use walkdir::WalkDir;

#[derive(Serialize)]
pub(super) struct Installed {
    pub(super) packages: Catalog,
    pub(super) enabled: BTreeSet<String>,
}

enum Source {
    Builtin,
    Archive(PathBuf),
    Backup(PathBuf),
}

pub(super) struct Listing {
    pub(super) rows: BTreeMap<String, Value>,
    pub(super) revision: String,
    sources: BTreeMap<String, Source>,
    library: Option<TempDir>,
}

impl Listing {
    pub(super) fn stage(&self, root: &Path, key: &str, dest: &Path) -> Result<()> {
        match self.sources.get(key).context("安装包不可用")? {
            Source::Builtin => {
                let library = self.library.as_ref().context("内置插件不可用")?;
                let package = super::super::source(Some(key), None, root, &library.path().join("plugins"), dest)?;
                copy_plugin(&package, &dest.join(key))?;
            }
            Source::Archive(path) => {
                let plugin = unpack(&archive_bytes(path)?, dest, root)?;
                ensure!(plugin.id == key, "本地安装包已变化");
            }
            Source::Backup(path) => {
                let plugin = plugins::read(path)?;
                ensure!(plugin.id == key, "备份已变化");
                copy_plugin(&plugin, &dest.join(key))?;
            }
        }
        Ok(())
    }
}

fn row(item: &Plugin, source: &str, installed: bool, enabled: bool, active: bool) -> Result<Value> {
    let mut out = serde_json::to_value(item)?;
    out["installed"] = json!(installed);
    out["enabled"] = json!(enabled);
    out["active"] = json!(active);
    out["source"] = json!(source);
    out["blocked"] = json!({});
    Ok(out)
}

fn external(root: &Path) -> Result<PathBuf> {
    let hash = sha(root.as_os_str().as_encoded_bytes());
    Ok(std::env::home_dir()
        .context("找不到用户目录")?
        .join(".local/share/pear-admin-laravel/backups")
        .join(&hash[..20]))
}

pub(super) fn backup(root: &Path, id: &str) -> Result<PathBuf> {
    Ok(external(root)?.join(id))
}

fn fingerprint(folder: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    for entry in WalkDir::new(folder).sort_by_file_name() {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        ensure!(entry.file_type().is_file(), "备份含特殊文件");
        digest.update(entry.path().strip_prefix(folder)?.as_os_str().as_encoded_bytes());
        let mut hash = Sha256::new();
        io::copy(&mut open(entry.path())?, &mut hash)?;
        digest.update(hash.finalize());
    }
    Ok(hex::encode(digest.finalize()))
}

impl Installed {
    pub(super) fn load(folder: &Path) -> Result<Self> {
        let packages = discover(folder)?;
        let enabled = enabled(folder, &packages)?;
        Ok(Self { packages, enabled })
    }

    pub(super) fn check(&self, r: &Request) -> Result<()> {
        ensure!(
            self.packages.keys().eq(r.installed.iter()) && self.enabled == r.active,
            "插件配置与运行状态不一致，请先重启项目"
        );
        Ok(())
    }

    pub(super) fn preview_revision(&self, hash: &str) -> Result<String> {
        Ok(sha(&serde_json::to_vec(&(self, hash))?))
    }

    pub(super) fn upload(&self, plugin: &Plugin, r: &Request, hash: &str) -> Result<Value> {
        ensure!(
            !self.packages.contains_key(&plugin.id) && !r.installed.contains(&plugin.id),
            "插件已安装，不能覆盖现有插件"
        );
        let mut candidate = self.packages.clone();
        candidate.insert(plugin.id.clone(), plugin.clone());
        order(&candidate)?;
        let mut entry = row(plugin, "upload", false, false, false)?;
        entry["sha256"] = json!(hash);
        Ok(entry)
    }

    fn blockers(&self, key: &str, r: &Request) -> Value {
        let mut blocked = json!({});
        let item = &self.packages[key];
        for (action, verb) in [("disable", "停用"), ("uninstall", "卸载")] {
            let dependents: Vec<_> = self
                .packages
                .values()
                .filter(|p| p.required.contains(&item.id) && (action == "uninstall" || self.enabled.contains(&p.id)))
                .map(|p| p.name.as_str())
                .collect();
            if r.protected.contains(key) {
                blocked[action] = json!("当前项目依赖此插件");
            } else if !dependents.is_empty() {
                blocked[action] = json!(format!("请先{verb} {}", dependents.join("、")));
            }
        }
        let inactive: Vec<_> = item
            .required
            .iter()
            .filter(|id| !r.active.contains(*id))
            .map(|id| self.packages[id].name.as_str())
            .collect();
        if let Some(reason) = r.conflicts.get(key) {
            blocked["enable"] = json!(reason);
        } else if !inactive.is_empty() {
            blocked["enable"] = json!(format!("请先启用 {}", inactive.join("、")));
        }
        blocked
    }

    pub(super) fn catalog(&self, panel: &Panel, r: &Request) -> Result<Listing> {
        let mut rows = BTreeMap::new();
        let mut sources = BTreeMap::new();
        let mut hashes = BTreeMap::new();
        let library = crate::templates::load(false).ok();
        let mut candidates = if let Some(temp) = &library {
            discover(&temp.path().join("plugins"))?
        } else {
            Catalog::new()
        };
        for (id, plugin) in &self.packages {
            let mut entry = row(
                plugin,
                if candidates.contains_key(id) {
                    "builtin"
                } else {
                    "installed"
                },
                true,
                self.enabled.contains(id),
                r.active.contains(id),
            )?;
            entry["blocked"] = self.blockers(id, r);
            rows.insert(id.clone(), entry);
        }
        let dist = panel.root.join("dist");
        if dist.is_dir() && !dist.is_symlink() {
            for file in WalkDir::new(&dist)
                .min_depth(1)
                .max_depth(2)
                .sort_by_file_name()
                .into_iter()
                .flatten()
            {
                let path = file.path();
                if !file.file_type().is_file() || path.extension().is_none_or(|ext| ext != "zip") {
                    continue;
                }
                let Ok(bytes) = archive_bytes(path) else {
                    continue;
                };
                let temp = TempDir::new_in(&panel.state)?;
                let Ok(plugin) = unpack(&bytes, temp.path(), panel.root) else {
                    continue;
                };
                if self.packages.contains_key(&plugin.id) {
                    continue;
                }
                hashes.insert(plugin.id.clone(), sha(&bytes));
                sources.insert(plugin.id.clone(), Source::Archive(path.to_owned()));
                candidates.insert(plugin.id.clone(), plugin);
            }
        }
        if let Ok(base) = external(panel.root) {
            let mut backups: Vec<_> = WalkDir::new(base)
                .min_depth(3)
                .max_depth(3)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_dir())
                .collect();
            backups.sort_by_key(|e| e.path().parent().and_then(|p| p.metadata().ok()?.modified().ok()));
            for entry in backups {
                let Ok(plugin) = plugins::read(entry.path()) else {
                    continue;
                };
                if self.packages.contains_key(&plugin.id) {
                    continue;
                }
                hashes.insert(plugin.id.clone(), fingerprint(&plugin.path)?);
                sources.insert(plugin.id.clone(), Source::Backup(plugin.path.clone()));
                candidates.insert(plugin.id.clone(), plugin);
            }
        }
        if built_in_departments(panel.root) {
            candidates.remove("dept");
        }
        for (id, plugin) in candidates {
            if self.packages.contains_key(&id) {
                continue;
            }
            let label = match sources.entry(id.clone()).or_insert(Source::Builtin) {
                Source::Archive(_) => "local",
                Source::Backup(_) => "backup",
                Source::Builtin => "builtin",
            };
            let mut item = row(&plugin, label, false, false, false)?;
            let mut candidate = self.packages.clone();
            candidate.insert(id.clone(), plugin);
            if let Err(problem) = order(&candidate).and_then(|_| validate(&candidate, &self.enabled)) {
                item["blocked"]["install"] = json!(problem.to_string());
            }
            rows.insert(id, item);
        }
        let revision = sha(&serde_json::to_vec(&(&rows, hashes))?);
        Ok(Listing {
            rows,
            revision,
            sources,
            library,
        })
    }
}
