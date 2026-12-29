//! Project-owned processes. Neither shutdown nor deletion runs code from the project.
use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;
use tempfile::NamedTempFile;

pub(super) fn lock(directory: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(directory)?;
    FileExt::try_lock_exclusive(&file).context("项目正在启动、停止或执行其他管理命令，请稍后重试。")?;
    Ok(file)
}

pub(crate) fn private(root: &Path) -> Result<PathBuf> {
    let storage = root.join("storage");
    let private = storage.join("pear-local");
    for path in [&storage, &private] {
        ensure!(
            !path.is_symlink() && (!path.try_exists()? || path.is_dir()),
            "无法确认项目数据目录 {}。",
            path.display()
        );
    }
    if private.exists() {
        let metadata = private.metadata()?;
        ensure!(
            metadata.uid() == unsafe { libc::getuid() } && metadata.mode() & 0o022 == 0,
            "项目运行目录须属于当前用户且仅允许当前用户写入。"
        );
    }
    Ok(private)
}

pub(super) fn same_dir(left: &Path, right: &Path) -> Result<bool> {
    let a = left.metadata()?;
    let b = right.metadata()?;
    Ok(a.is_dir() && b.is_dir() && (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

fn running(pid: i32) -> Result<bool> {
    // Never accept process-group selectors or the invoking shell/CLI.
    ensure!(
        pid > 1 && pid != std::process::id() as i32 && pid != unsafe { libc::getppid() },
        "运行记录中的进程号无效。"
    );
    if unsafe { libc::kill(pid, 0) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(false);
        }
        return Err(error.into());
    }
    #[cfg(target_os = "linux")]
    {
        match fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(line)
                if line
                    .rsplit_once(") ")
                    .is_some_and(|(_, fields)| fields.starts_with("Z ")) =>
            {
                return Ok(false)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err.into()),
            _ => {}
        }
    }
    Ok(true)
}

fn process_field(pid: i32, column: &str) -> Result<String> {
    let result = Command::new("/bin/ps")
        .args(["-ww", "-p", &pid.to_string(), "-o", &format!("{column}=")])
        .output()?;
    let field = String::from_utf8(result.stdout)?.trim().to_owned();
    ensure!(
        result.status.success() && !field.is_empty(),
        "无法核对进程 {pid}，请检查后重试。"
    );
    Ok(field)
}

fn verify_cwd(pid: i32, expected: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let matches = {
        let result = Command::new("/usr/sbin/lsof")
            .args(["-nP", "-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
            .output()?;
        result.status.success()
            && String::from_utf8(result.stdout)?
                .lines()
                .filter_map(|row| row.strip_prefix('n'))
                .any(|name| name.starts_with('/') && same_dir(Path::new(name), expected).unwrap_or(false))
    };
    #[cfg(not(target_os = "macos"))]
    let matches = same_dir(&PathBuf::from(format!("/proc/{pid}/cwd")), expected)?;
    ensure!(matches, "无法确认进程 {pid} 的工作目录属于本项目，已中止。");
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Record {
    pid: i32,
    started: String,
    command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
}

fn managed(root: &Path, name: &str) -> Result<Option<Record>> {
    let path = private(root)?.join(format!("{name}.json"));
    ensure!(
        !path.is_symlink() && (!path.try_exists()? || path.is_file()),
        "无效的进程记录 {}。",
        path.display()
    );
    if !path.exists() {
        return Ok(None);
    }
    let record: Record =
        serde_json::from_slice(&fs::read(&path)?).with_context(|| format!("无法识别进程记录 {}。", path.display()))?;
    let pid = record.pid;
    if !running(pid)? {
        return Ok(None);
    }
    ensure!(
        unsafe { libc::getsid(pid) } == pid
            && process_field(pid, "lstart")? == record.started
            && process_field(pid, "command")? == record.command,
        "{name} 的进程身份不匹配，已中止。请检查 {}。",
        path.display()
    );
    verify_cwd(pid, root)?;
    Ok(Some(record))
}

pub(super) fn owns_port(root: &Path, port: u16) -> Result<bool> {
    Ok(managed(root, "application")?.is_some_and(|rec| rec.port.unwrap_or(18082) == port))
}

pub(crate) fn lock_application(root: &Path, pid: i32) -> Result<File> {
    let guard = lock(root)?;
    ensure!(
        managed(root, "application")?.is_some_and(|record| record.pid == pid),
        "运行进程已变化，请刷新后重试。"
    );
    Ok(guard)
}

fn service_names(root: &Path) -> Result<Vec<String>> {
    let dir = private(root)?;
    let mut names = vec!["application".to_owned()];
    if !dir.exists() {
        return Ok(names);
    }
    let legacy = format!("{}/tools/", root.display());
    for item in dir.read_dir()? {
        let entry = item?;
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
            continue;
        };
        if matches!(stem, "application" | "settings" | "instance") {
            continue;
        }
        if stem.starts_with("plugin-")
            || (entry.file_type()?.is_file()
                && serde_json::from_slice::<Record>(&fs::read(entry.path())?)
                    .is_ok_and(|r| r.command.contains(&legacy)))
        {
            names.push(stem.to_owned());
        }
    }
    Ok(names)
}

pub(super) fn database_pid(root: &Path) -> Result<Option<i32>> {
    let data = private(root)?.join("pgdata");
    let marker = data.join("postmaster.pid");
    let version = data.join("PG_VERSION");
    ensure!(
        !data.is_symlink() && !marker.is_symlink() && !version.is_symlink(),
        "不能通过符号链接管理数据库。"
    );
    if !marker.try_exists()? {
        return Ok(None);
    }
    ensure!(
        marker.is_file() && version.is_file(),
        "无法识别 PostgreSQL 数据目录 {}。",
        data.display()
    );
    let state = fs::read_to_string(&marker)?;
    let mut rows = state.lines();
    let pid: i32 = rows
        .next()
        .unwrap_or_default()
        .parse()
        .context("无效的数据库 PID 文件。")?;
    let folder = Path::new(rows.next().unwrap_or_default());
    ensure!(
        folder.is_absolute() && same_dir(folder, &data)?,
        "数据库 PID 文件与项目目录不匹配，请检查 {}。",
        marker.display()
    );
    if !running(pid)? {
        return Ok(None);
    }
    let command = process_field(pid, "comm")?;
    ensure!(
        Path::new(&command).file_name().is_some_and(|name| name == "postgres"),
        "进程 {pid} 不是 PostgreSQL 服务端，已中止。"
    );
    verify_cwd(pid, &data)?;
    Ok(Some(pid))
}

fn terminate(pid: i32, signal: i32, seconds: u32) -> Result<()> {
    // The caller has checked the PID, process identity and working directory immediately before this call.
    if unsafe { libc::kill(pid, signal) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        return Err(error.into());
    }
    for _ in 0..seconds * 10 {
        if !running(pid)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    bail!("进程 {pid} 未能在 {seconds} 秒内停止，请检查 storage/pear-local 下的日志。")
}

pub(super) fn stop(root: &Path, all: bool) -> Result<()> {
    let names = service_names(root)?;
    for name in &names {
        managed(root, name)?;
    }
    if all {
        database_pid(root)?;
    }
    for name in names {
        if let Some(record) = managed(root, &name)? {
            terminate(record.pid, libc::SIGTERM, 8)?;
            fs::remove_file(private(root)?.join(format!("{name}.json")))?;
        }
    }
    if all {
        if let Some(pid) = database_pid(root)? {
            // PostgreSQL treats SIGINT as a fast, checkpointed shutdown.
            terminate(pid, libc::SIGINT, 60)?;
            ensure!(
                !private(root)?.join("pgdata/postmaster.pid").try_exists()?,
                "数据库退出后仍有 postmaster.pid，请先检查。"
            );
        }
    }
    Ok(())
}

/// Until all startup probes succeed, own the child so a failed launch cannot orphan a daemon.
pub(super) struct Starting {
    child: Option<Child>,
    marker: PathBuf,
}

impl Starting {
    pub(super) fn launch(root: &Path, name: &str, command: &mut Command, port: Option<u16>) -> Result<Self> {
        let dir = private(root)?;
        let log = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(format!("{name}.log")))?;
        ensure!(log.metadata()?.is_file(), "项目日志必须是普通文件。");
        command
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        // SAFETY: setsid is async-signal-safe and takes no pointers.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let process = command.spawn().with_context(|| format!("无法启动 {name}。"))?;
        let pid = process.id() as i32;
        let mut starting = Self {
            child: Some(process),
            marker: PathBuf::new(),
        };
        let record = Record {
            pid,
            started: process_field(pid, "lstart")?,
            command: process_field(pid, "command")?,
            port,
        };
        let tmp = NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(tmp.as_file(), &record)?;
        let path = dir.join(format!("{name}.json"));
        tmp.persist(&path)?;
        starting.marker = path;
        Ok(starting)
    }

    pub(super) fn wait_ready(&mut self, name: &str, mut probe: impl FnMut() -> bool) -> Result<()> {
        let child = self.child.as_mut().expect("child has not been detached");
        for _ in 0..100 {
            if child.try_wait()?.is_some() {
                bail!("{name} 已退出，请检查 storage/pear-local/{name}.log。");
            }
            if probe() && child.try_wait()?.is_none() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(200));
        }
        bail!("{name} 启动超时，请检查 storage/pear-local/{name}.log。")
    }

    pub(super) fn detach(mut self) {
        // A foreground watcher outlives its services and must reap them between restarts.
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            if !self.marker.as_os_str().is_empty() {
                let _ = fs::remove_file(&self.marker);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    #[test]
    fn recognizes_legacy_helpers_and_ignores_unrelated_records() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let dir = private(root)?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        for (name, base) in [("legacy", root), ("other", Path::new("/unrelated"))] {
            let record = Record {
                pid: 1000,
                command: format!("{} run", base.join("tools/service").display()),
                started: "old".into(),
                port: None,
            };
            fs::write(dir.join(format!("{name}.json")), serde_json::to_vec(&record)?)?;
        }
        assert_eq!(service_names(root)?, ["application", "legacy"]);
        Ok(())
    }

    #[test]
    #[ignore = "requires local process inspection"]
    fn foreground_watcher_can_stop_its_own_detached_service() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(private(&root)?)?;
        let service = Starting::launch(&root, "application", Command::new("/bin/sleep").arg("30"), Some(18082))?;
        let marker = service.marker.clone();
        let pid = service.child.as_ref().unwrap().id() as i32;
        service.detach();
        stop(&root, false)?;
        assert!(!running(pid)?);
        assert!(!marker.exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires local process inspection"]
    fn service_rejects_copied_records_and_rolls_back_an_unready_child() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let other = root.join("other");
        for directory in [&root, &other] {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(private(directory)?)?;
        }
        let mut service = Starting::launch(&root, "application", Command::new("/bin/sleep").arg("30"), Some(18082))?;
        let child = service.child.as_mut().unwrap();
        let pid = child.id() as i32;
        let marker = service.marker.clone();
        assert!(owns_port(&root, 18082)?);
        assert!(!owns_port(&root, 18081)?);
        fs::copy(&marker, private(&other)?.join("application.json"))?;
        assert!(managed(&other, "application").is_err());
        let mut record: Record = serde_json::from_slice(&fs::read(&marker)?)?;
        record.command.push_str(" different");
        fs::write(&marker, serde_json::to_vec(&record)?)?;
        assert!(managed(&root, "application").is_err());
        assert!(child.try_wait()?.is_none());
        drop(service);
        assert!(!running(pid)?);
        assert!(!marker.exists());
        Ok(())
    }
}
