use super::super::{change, save, toggle};
use super::catalog::Installed;
use super::*;
use crate::plugins::{copy_plugin, order, sync, validate};
use semver::Version;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::SystemTime;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[derive(Serialize, Deserialize)]
struct Task {
    id: String,
    actor: i64,
    action: String,
    plugin: String,
    versions: BTreeMap<String, String>,
    custom_restart: bool,
    before: String,
    pid: i32,
}

fn key(installed: &Installed) -> Result<String> {
    Ok(sha(&serde_json::to_vec(installed)?))
}

fn updates(r: &Request, root: &Path, installed: &Installed, dest: &Path) -> Result<BTreeMap<String, String>> {
    ensure!((1..=256).contains(&r.plugins.len()), "请选择需要更新的插件");
    let mut candidate = installed.packages.clone();
    let mut versions = BTreeMap::new();
    for item in &r.plugins {
        let id = &item.id;
        check_id(id)?;
        ensure!(versions.insert(id.clone(), item.version.clone()).is_none(), "插件重复");
        let current = installed.packages.get(id).context("请选择已安装的插件")?;
        let parse = |s: &str| Version::parse(s.strip_prefix('v').unwrap_or(s)).context("插件版本无效");
        let old = parse(&current.version)?;
        let new = parse(&item.version)?;
        ensure!(
            new.cmp_precedence(&old).is_gt() && (!old.pre.is_empty() || new.pre.is_empty()),
            "请选择较新的兼容版本"
        );
        let bytes = archive_bytes(&item.file)?;
        ensure!(sha(&bytes) == item.sha256, "更新包校验失败");
        let plugin = unpack(&bytes, dest, root)?;
        ensure!(
            plugin.id == *id && plugin.version == item.version,
            "更新包 ID 或版本不匹配"
        );
        if let Some(expected) = &item.expected {
            verify_market(&plugin, &item.sha256, expected)?;
        }
        candidate.insert(id.clone(), plugin);
    }
    order(&candidate)?;
    validate(&candidate, &installed.enabled)?;
    Ok(versions)
}

impl Panel<'_> {
    fn pid(&self) -> Result<i32> {
        let marker = self.root.join("storage/pear-local/application.json");
        let data: Value = serde_json::from_reader(open(&marker).context("请从当前运行的 Pear 后台操作")?)?;
        let pid = data["pid"].as_i64().context("无法确认管理进程")?;
        Ok(pid.try_into()?)
    }

    fn prepare(&self, r: &Request, installed: &Installed, dest: &Path) -> Result<Task> {
        ensure!(r.actor > 0, "无操作权限");
        installed.check(r)?;
        let id = &r.plugin;
        let mut task = Task {
            id: token(),
            actor: r.actor,
            action: r.action.clone(),
            plugin: id.clone(),
            versions: BTreeMap::new(),
            custom_restart: r.custom_restart,
            before: key(installed)?,
            pid: unsafe { libc::getppid() },
        };
        if r.op == "change" {
            check_id(id)?;
            ensure!(
                matches!(r.action.as_str(), "install" | "uninstall" | "enable" | "disable"),
                "无效操作"
            );
        }
        if let Some(ticket) = &r.upload {
            ensure!(r.op == "change" && r.action == "install", "无效的上传请求");
            let pending = self.pending(r, ticket)?;
            let bytes = archive_bytes(&pending).context("预览已失效，请重新上传")?;
            let hash = sha(&bytes);
            ensure!(
                installed.preview_revision(&hash)? == r.revision,
                "预览已变化，请重新上传"
            );
            let package = unpack(&bytes, dest, self.root)?;
            ensure!(package.id == *id, "插件与预览不一致");
            installed.upload(&package, r, &hash)?;
            fs::remove_file(pending)?;
        } else {
            let list = installed.catalog(self, r)?;
            ensure!(list.revision == r.revision, "插件列表已变化，请刷新重试");
            if r.op == "update" {
                task.action = "update".into();
                task.versions = updates(r, self.root, installed, dest)?;
            } else {
                let row = list.rows.get(id).context("找不到插件")?;
                let on = installed.enabled.contains(id);
                let exists = installed.packages.contains_key(id);
                let allowed = match r.action.as_str() {
                    "install" => !exists,
                    "enable" => exists && !on,
                    "disable" => on,
                    "uninstall" => exists,
                    _ => false,
                };
                ensure!(allowed, "该操作不适用于当前状态");
                if let Some(reason) = row["blocked"][&r.action].as_str() {
                    bail!("{reason}");
                }
                if r.action == "install" {
                    list.stage(self.root, id, dest)?;
                }
            }
        }
        Ok(task)
    }

    fn state(&self, task: &Task, status: &str, message: &str) -> Result<Value> {
        let data = json!({"id":task.id, "actor":task.actor,"action":task.action,"plugin":task.plugin,"versions":task.versions,
            "status":status,"message":message,"time":SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs()});
        put(&self.state.join("job.json"), Some(&serde_json::to_vec(&data)?))?;
        if let Ok(mut history) = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.state.join("history.jsonl"))
        {
            let _ = writeln!(history, "{data}");
        }
        Ok(data)
    }

    pub(super) fn current(&self) -> Result<Value> {
        let path = self.state.join("job.json");
        let Some(bytes) = contents(&path)? else {
            return Ok(Value::Null);
        };
        let mut job: Value = serde_json::from_slice(&bytes)?;
        if job["status"] == "running" {
            if let Ok(_lock) = self.lock() {
                job = serde_json::from_reader(open(&path)?)?;
                if job["status"] == "running" {
                    job["status"] = json!("failed");
                    job["message"] = json!("执行进程已中断，请核对插件状态");
                }
            }
        }
        Ok(job)
    }

    pub(super) fn schedule(&self, r: &Request, mut lock: File) -> Result<Value> {
        ensure!(
            self.pid()? == unsafe { libc::getppid() },
            "请从当前运行的 Pear 后台操作"
        );
        let temp = TempDir::new_in(&self.state)?;
        let task = with_lock(self.root, |folder| {
            self.prepare(r, &Installed::load(folder)?, temp.path())
        })?;
        let work = self.state.join(&task.id);
        fs::rename(temp.path(), &work)?;
        let result = (|| {
            // The child inherits the open file description and its exclusive lock across exec.
            lock.set_len(0)?;
            serde_json::to_writer(&lock, &task)?;
            lock.rewind()?;
            let log = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(self.state.join("latest.log"))?;
            let job = self.state(&task, "running", "正在核对插件")?;
            Command::new(std::env::current_exe()?)
                .args(["plugin", "console", "--work"])
                .stdin(lock.try_clone()?)
                .stdout(log.try_clone()?)
                .stderr(log)
                .process_group(0)
                .current_dir(self.root)
                .spawn()
                .context("无法启动插件任务")?;
            Ok(job)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(work);
        }
        result
    }

    pub(super) fn worker(&self) -> Result<()> {
        let info = open(&self.state.join("operation.lock"))?.metadata()?;
        let input = io::stdin();
        use std::os::fd::AsFd;
        let lock = File::from(input.as_fd().try_clone_to_owned()?);
        ensure!(
            (info.dev(), info.ino()) == (lock.metadata()?.dev(), lock.metadata()?.ino()),
            "无效的插件任务"
        );
        lock.try_lock_exclusive()?;
        let task: Task = serde_json::from_reader(&lock)?;
        lock.set_len(0)?;
        ensure!(digest(&task.id), "无效的插件任务");
        let job: Value = serde_json::from_reader(open(&self.state.join("job.json"))?)?;
        ensure!(job["id"] == task.id && job["status"] == "running", "任务已失效");
        let work = self.state.join(&task.id);
        let outcome = with_lock(self.root, |folder| {
            let installed = Installed::load(folder)?;
            ensure!(
                self.pid()? == task.pid && key(&installed)? == task.before,
                "运行状态已变化，请刷新重试"
            );
            let host = crate::local::lock_application(self.root, task.pid)?;
            self.apply(&task, &installed, &work, host)
        });
        let _ = fs::remove_dir_all(work);
        match outcome {
            Ok(()) => {
                self.state(
                    &task,
                    "success",
                    match task.action.as_str() {
                        "enable" => "插件已启用",
                        "disable" => "插件已停用",
                        "uninstall" => "插件已卸载",
                        "install" => "插件已安装",
                        _ => "插件已更新",
                    },
                )?;
            }
            Err(error) => {
                eprintln!("{error:#}");
                let message = error.to_string();
                self.state(
                    &task,
                    "failed",
                    if message.contains('/') || message.len() > 512 {
                        "操作失败，请检查插件管理日志"
                    } else {
                        &message
                    },
                )?;
            }
        }
        Ok(())
    }

    fn restart(&self, task: &Task, selection: Option<&str>, expected: &Installed) -> Result<()> {
        let nonce = token();
        let exe = std::env::current_exe()?;
        let mut command = if task.custom_restart {
            let mut preview = Command::new(self.root.join("preview.sh"));
            let mut paths = vec![exe.parent().unwrap().to_path_buf()];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            preview.env("PATH", std::env::join_paths(paths)?).arg("plugins");
            preview
        } else {
            let mut cli = Command::new(&exe);
            cli.arg("start");
            cli
        };
        command
            .current_dir(self.root)
            .stdin(Stdio::null())
            .env("PEAR_ADMIN_CLI", &exe)
            .env_remove("PEAR_PANEL_INSTALL")
            .env("PEAR_PANEL_VERIFY", &nonce);
        if let Some(ids) = selection {
            command.env("PEAR_PANEL_INSTALL", ids);
        }
        if std::env::var("MAIL_HOST").as_deref() == Ok("127.0.0.1")
            && std::env::var("MAIL_FROM_ADDRESS").as_deref() == Ok("pear@localhost.invalid")
            && std::env::var("MAIL_ENCRYPTION").as_deref() == Ok("none")
        {
            for key in ["MAIL_HOST", "MAIL_FROM_ADDRESS", "MAIL_PORT", "MAIL_ENCRYPTION"] {
                command.env_remove(key);
            }
        }
        ensure!(command.status()?.success(), "项目构建或重载失败");
        let boot: Value = serde_json::from_reader(open(&self.state.join("started.json"))?)?;
        ensure!(
            boot["challenge"] == nonce && boot["pid"] == self.pid()?,
            "未能确认新进程"
        );
        ensure!(
            serde_json::from_value::<BTreeSet<String>>(boot["installed"].clone())?
                .iter()
                .eq(expected.packages.keys())
                && serde_json::from_value::<BTreeSet<String>>(boot["active"].clone())? == expected.enabled,
            "插件运行状态与预期不符"
        );
        ensure!(
            key(&Installed::load(&self.root.join("plugins"))?)? == key(expected)?,
            "插件版本或启用状态发生变化"
        );
        Ok(())
    }

    fn apply(&self, task: &Task, before: &Installed, work: &Path, host: File) -> Result<()> {
        let root = self.root;
        let folder = root.join("plugins");
        let key = &task.plugin;
        let state = folder.join("enabled.json");
        let enabled = contents(&state)?;
        let lockfile = root.join("Cargo.lock");
        let lock = contents(&lockfile)?;
        let mut replacements = Vec::new();
        let mut committed = false;
        let mut reboot = false;
        let result = (|| {
            self.state(task, "running", "正在应用插件变更")?;
            let refresh = match task.action.as_str() {
                "enable" | "disable" => {
                    toggle(&folder, key, task.action == "enable")?;
                    None
                }
                "install" => {
                    let plugin = crate::plugins::read(&work.join(key))?;
                    change(root, key, Some(&plugin), false, None)?;
                    Some(key.clone())
                }
                "uninstall" => {
                    let backup = catalog::backup(root, &task.id)?;
                    change(root, key, None, false, Some(&backup))?;
                    committed = true;
                    let entry = fs::read_dir(backup)?.next().context("未找到卸载备份")??;
                    replacements.push((entry.path().join(key), folder.join(key)));
                    None
                }
                "update" => {
                    let backups = self.state.join("backups");
                    ensure!(!backups.is_symlink(), "更新备份目录无效");
                    let backup = backups.join(&task.id);
                    fs::DirBuilder::new().recursive(true).mode(0o700).create(&backup)?;
                    put(&backup.join("Cargo.lock"), lock.as_deref())?;
                    put(&backup.join("enabled.json"), enabled.as_deref())?;
                    for (id, version) in &task.versions {
                        let src = work.join(id);
                        let pkg = crate::plugins::read(&src)?;
                        ensure!(pkg.version == *version, "待更新版本发生变化");
                        let old = backup.join(id);
                        let dest = folder.join(id);
                        fs::rename(&dest, &old)?;
                        replacements.push((old, dest.clone()));
                        copy_plugin(&pkg, &dest)?;
                    }
                    save(&folder, &before.enabled)?;
                    sync(root)?;
                    Some(task.versions.keys().cloned().collect::<Vec<_>>().join(","))
                }
                _ => bail!("无效的插件任务"),
            };
            committed = true;
            let expected = Installed::load(&folder)?;
            self.state(task, "running", "正在构建并重载服务")?;
            reboot = true;
            // The native start command acquires this same project lock.
            drop(host);
            self.restart(task, refresh.as_deref(), &expected)
        })();
        let Err(error) = result else {
            return Ok(());
        };
        if !committed && replacements.is_empty() {
            return Err(error);
        }
        eprintln!("{error:#}");
        let _ = self.state(task, "running", "正在恢复原插件和启用状态");
        let restored = (|| -> Result<()> {
            if task.action == "install" {
                fs::remove_dir_all(folder.join(key))?;
            }
            if task.action == "uninstall" && replacements.is_empty() {
                bail!("无法定位原插件备份");
            }
            for (old, dest) in replacements.iter().rev() {
                if dest.exists() {
                    fs::remove_dir_all(dest)?;
                }
                fs::rename(old, dest)?;
            }
            put(&state, enabled.as_deref())?;
            if committed && matches!(task.action.as_str(), "install" | "uninstall" | "update") {
                sync(root)?;
            }
            put(&lockfile, lock.as_deref())?;
            if reboot {
                self.restart(task, None, before)?;
            }
            Ok(())
        })();
        restored.context("自动恢复失败，请检查插件管理日志及备份")?;
        bail!("变更失败，已恢复原插件和启用状态")
    }
}
