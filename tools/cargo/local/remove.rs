use super::service;
use anyhow::{bail, ensure, Context, Result};
use rustix::fs::{renameat_with, RenameFlags, CWD};
use serde_json::Value;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

fn target(path: &Path) -> Result<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").context("无法确认主目录。")?);
    let path = path
        .strip_prefix("~")
        .map(|rest| home.join(rest))
        .unwrap_or_else(|_| path.to_owned());
    // A trailing slash makes lstat follow a final symlink on Unix.
    let path = path.components().collect::<PathBuf>();
    ensure!(
        path.file_name().is_some() && !path.is_symlink(),
        "请指定生成的项目目录，不能使用根目录、当前目录或符号链接。"
    );
    let root = path.canonicalize()?;
    let metadata = root.metadata()?;
    ensure!(
        metadata.is_dir()
            && metadata.uid() == unsafe { libc::getuid() }
            && root.parent().is_some()
            && root.parent().unwrap().metadata()?.dev() == metadata.dev(),
        "请指定当前用户拥有的项目目录，不能删除挂载点。"
    );
    let exe = env::current_exe()?;
    for protected in [env::current_dir()?, home.canonicalize()?, exe] {
        for ancestor in protected.ancestors() {
            ensure!(
                !service::same_dir(ancestor, &root)?,
                "不能删除当前目录、主目录、脚手架或其上级目录。请先切换到项目的父目录。"
            );
        }
    }
    for name in [
        "pear-admin-laravel",
        "tools/scaffold",
        "tools/reference",
        "tools/cargo/main.rs",
    ] {
        let item = root.join(name);
        ensure!(
            !item.is_symlink() && !item.try_exists()?,
            "目标包含脚手架源码，拒绝删除。"
        );
    }
    Ok(root)
}

fn verify(root: &Path) -> Result<String> {
    for name in [
        "pear-project.json",
        "Cargo.toml",
        "tools/pear-local",
        "plugins/mod.rs",
        "src/app.rs",
    ] {
        let path = root.join(name);
        ensure!(
            path.is_file() && !path.is_symlink() && path.canonicalize()? == path,
            "无法确认是 Pear 生成的项目，请检查 {name}。"
        );
    }
    let state: Value = serde_json::from_slice(&fs::read(root.join("pear-project.json"))?)?;
    let hashes = [
        &state["dependencies_sha256"],
        &state["files"]["plugins/mod.rs"],
        &state["files"]["tests/pear_packages.rs"],
    ];
    ensure!(
        state["format"].as_u64() == Some(2)
            && hashes.into_iter().all(|value| {
                value.as_str().is_some_and(|s| {
                    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                })
            }),
        "项目标记无效，拒绝删除。"
    );
    let package = super::package_name(root)?;
    crate::init::validate(&package)?;
    ensure!(
        !service::private(root)?.join("pgdata").is_symlink(),
        "数据库目录不能是符号链接。"
    );
    Ok(package)
}

#[cfg(target_os = "linux")]
fn check_mounts(root: &Path) -> Result<()> {
    // Bind mounts can share a device ID with the containing project.
    use std::os::unix::ffi::OsStrExt;
    let escaped = regex::bytes::Regex::new(r"\\([0-7]{3})")?;
    let info = fs::read("/proc/self/mountinfo")?;
    for line in info.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
        let value = line.split(|b| *b == b' ').nth(4).context("无法核对系统挂载点。")?;
        let decoded = escaped.replace_all(value, |caps: &regex::bytes::Captures<'_>| {
            let oct = &caps[1];
            vec![((oct[0] - b'0') << 6) | ((oct[1] - b'0') << 3) | (oct[2] - b'0')]
        });
        let mount = Path::new(std::ffi::OsStr::from_bytes(&decoded));
        ensure!(
            !mount.starts_with(root),
            "项目内包含挂载点，请先卸载 {}。",
            mount.display()
        );
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn check_mounts(root: &Path) -> Result<()> {
    let dev = root.metadata()?.dev();
    for item in walkdir::WalkDir::new(root).follow_root_links(false) {
        let entry = item?;
        if entry.file_type().is_dir() {
            ensure!(
                entry.metadata()?.dev() == dev,
                "项目内包含挂载点，请先卸载 {}。",
                entry.path().display()
            );
        }
    }
    Ok(())
}

fn unchanged(path: &Path, identity: &fs::Metadata) -> Result<()> {
    let current = path.symlink_metadata()?;
    ensure!(
        current.is_dir() && current.ino() == identity.ino() && current.dev() == identity.dev(),
        "确认后目标目录已改变，请重新核对。"
    );
    Ok(())
}

fn remove(root: &Path, identity: &fs::Metadata) -> Result<()> {
    // Keep the staging directory on failure: TempDir's Drop must never delete an unconfirmed replacement.
    let stage = tempfile::Builder::new()
        .prefix(".pear-destroy-")
        .tempdir_in(root.parent().context("缺少项目父目录。")?)?;
    let moved = stage.path().join("project");
    renameat_with(CWD, root, CWD, &moved, RenameFlags::NOREPLACE)?;
    let stage = stage.keep();
    let result = unchanged(&moved, identity).and_then(|()| Ok(fs::remove_dir_all(&moved)?));
    if result.is_err() && renameat_with(CWD, &moved, CWD, root, RenameFlags::NOREPLACE).is_err() {
        return result.with_context(|| format!("请检查保留的目录 {}。", moved.display()));
    }
    fs::remove_dir(stage)?;
    result
}

pub fn destroy(directory: &Path, yes: bool, dry_run: bool) -> Result<()> {
    let root = target(directory)?;
    let identity = root.metadata()?;
    let name = verify(&root)?;
    println!("项目 {name}\n目标目录 {}", root.display());
    println!("将停止此项目的应用、插件服务及专用 PostgreSQL，永久删除整个目录。");
    println!("包括源码、未提交的修改、上传文件和本机数据库。外接数据库及目录外的备份不受影响。");
    if dry_run {
        println!("仅预览，未停止服务或删除文件。");
        return Ok(());
    }
    if !yes {
        let expected = root.file_name().and_then(|s| s.to_str()).context("无法确认目录名。")?;
        print!("请输入目录名 {expected} 确认删除，按回车取消。\n> ");
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        if line.trim_end_matches(['\r', '\n']) != expected {
            bail!("已取消，项目及服务保持原状。");
        }
    }
    let _lock = service::lock(&root)?;
    let _plugins = service::lock(&root.join("plugins"))?;
    unchanged(&root, &identity)?;
    ensure!(
        target(&root)? == root && verify(&root)? == name,
        "确认后目标目录已改变，请重新核对。"
    );
    check_mounts(&root)?;
    unchanged(&root, &identity)?;
    service::stop(&root, true)?;
    remove(&root, &identity)?;
    println!("已删除 {}", root.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn fixture(parent: &Path) -> PathBuf {
        let root = parent.join("demo");
        for path in ["plugins", "src", "tools", "storage"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        for path in ["tools/pear-local", "src/app.rs", "plugins/mod.rs"] {
            fs::write(root.join(path), "").unwrap();
        }
        fs::write(root.join("Cargo.toml"), "[package]\nname='demo'\n").unwrap();
        let state = serde_json::json!({"format":2,"dependencies_sha256":"a".repeat(64),"files":{
            "plugins/mod.rs":"b".repeat(64),"tests/pear_packages.rs":"c".repeat(64)
        }});
        fs::write(root.join("pear-project.json"), state.to_string()).unwrap();
        root
    }

    #[test]
    fn preview_and_confirm_do_not_follow_links_or_run_project_code() {
        let temp = tempfile::tempdir().unwrap();
        let root = fixture(temp.path());
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("data"), "keep").unwrap();
        symlink(&outside, root.join("linked")).unwrap();
        destroy(&root, false, true).unwrap();
        assert!(!root.join("storage/pear-local").exists());
        let lock = service::lock(&root).unwrap();
        assert!(destroy(&root, true, false).is_err());
        // Parallel Cargo tests can briefly inherit the descriptor before exec.
        fs2::FileExt::unlock(&lock).unwrap();
        drop(lock);
        destroy(&root, true, false).unwrap();
        assert!(!root.exists());
        assert_eq!(fs::read_to_string(outside.join("data")).unwrap(), "keep");
    }

    #[test]
    fn confirmation_flag_cannot_bypass_invalid_or_replaced_target() {
        let temp = tempfile::tempdir().unwrap();
        let root = fixture(temp.path());
        let alias = temp.path().join("alias");
        symlink(&root, &alias).unwrap();
        assert!(destroy(&alias, true, false).is_err());
        assert!(destroy(&alias.join(""), true, false).is_err());
        assert!(destroy(&alias.join("."), true, false).is_err());
        assert!(root.is_dir());
        let protected = root.join("tools/scaffold");
        fs::create_dir(&protected).unwrap();
        assert!(destroy(&root, true, false).is_err());
        fs::remove_dir(protected).unwrap();
        let identity = root.metadata().unwrap();
        fs::rename(&root, temp.path().join("original")).unwrap();
        let replacement = fixture(temp.path());
        assert!(remove(&replacement, &identity).is_err());
        assert!(replacement.is_dir());
        fs::write(root.join("pear-project.json"), r#"{"format":2, "files":{}}"#).unwrap();
        assert!(destroy(&root, true, false).is_err());
        assert!(root.is_dir());
    }

    #[test]
    fn invalid_process_or_cluster_identity_prevents_removal() {
        let temp = tempfile::tempdir().unwrap();
        let root = fixture(temp.path());
        let private = service::private(&root).unwrap();
        fs::create_dir_all(&private).unwrap();
        let marker = private.join("application.json");
        for pid in [0, 1, -1, std::process::id() as i32, unsafe { libc::getppid() }] {
            let record = serde_json::json!({"pid":pid,"command":"fake","started":"old"});
            fs::write(&marker, record.to_string()).unwrap();
            assert!(destroy(&root, true, false).is_err());
        }
        fs::remove_file(marker).unwrap();
        let data = private.join("pgdata");
        symlink(temp.path(), &data).unwrap();
        assert!(destroy(&root, true, false).is_err());
        fs::remove_file(&data).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(data.join("PG_VERSION"), "14").unwrap();
        fs::write(
            data.join("postmaster.pid"),
            format!("12345\n{}\n", temp.path().display()),
        )
        .unwrap();
        assert!(destroy(&root, true, false).is_err());
        assert!(root.is_dir());
    }

    #[test]
    #[ignore = "requires a PostgreSQL server installation and loopback access"]
    fn disposable_postgres_restart_and_external_client() -> Result<()> {
        use crate::local::{postgres, run};
        use crate::settings::Settings;
        use std::net::{Ipv4Addr, TcpListener};
        use std::process::Command;

        struct Shutdown {
            data: PathBuf,
            ctl: PathBuf,
        }
        impl Drop for Shutdown {
            fn drop(&mut self) {
                if self.data.join("postmaster.pid").is_file() {
                    let _ = Command::new(&self.ctl)
                        .arg("-D")
                        .arg(&self.data)
                        .args(["-m", "fast", "-w", "stop"])
                        .status();
                }
            }
        }

        let tmp = tempfile::Builder::new().prefix("pear pg ").tempdir()?;
        let parent = tmp.path().canonicalize()?;
        let owner = fixture(&parent.join("owner"));
        let external = fixture(&parent.join("external"));
        let private = service::private(&owner)?;
        let data = private.join("pgdata");
        let bin = postgres::discover(&owner, &data)?;
        let _shutdown = Shutdown {
            data: data.clone(),
            ctl: bin.join("pg_ctl"),
        };
        let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let settings = Settings {
            db_port: probe.local_addr()?.port(),
            database: "local_fixture".to_owned(),
            username: "fixture_user".to_owned(),
            password: format!("{}@:/?#%+ $", hex::encode(rand::random::<[u8; 16]>())),
            ..Settings::default()
        };
        drop(probe);
        settings.save(&owner)?;
        let mut connection = settings.clone();
        connection.mode = "external".to_owned();
        connection.save(&external)?;

        run(&owner, "db", &[])?;
        let sql = |query: &str| {
            postgres::query(
                &bin.join("psql"),
                &settings,
                &settings.password,
                &settings.database,
                query,
            )
        };
        assert_eq!(Path::new(&sql("SHOW data_directory")?), data);
        sql("CREATE TABLE keep_me (n integer); INSERT INTO keep_me VALUES (42)")?;
        let original = service::database_pid(&owner)?.unwrap();
        run(&owner, "stop", &[])?;
        assert_eq!(service::database_pid(&owner)?, Some(original));
        run(&owner, "stop", &["--all".into()])?;
        assert!(!data.join("postmaster.pid").exists());
        run(&owner, "stop", &["--all".into()])?;
        run(&owner, "db", &[])?;
        assert_eq!(sql("SELECT n FROM keep_me")?, "42");
        let restarted = service::database_pid(&owner)?.unwrap();
        run(&external, "db", &[])?;
        assert!(!service::private(&external)?.join("pgdata").exists());
        run(&external, "stop", &["--all".into()])?;
        destroy(&external, true, false)?;
        assert_eq!(service::database_pid(&owner)?, Some(restarted));
        assert_eq!(sql("SELECT n FROM keep_me")?, "42");
        connection.password.push('!');
        let error = postgres::check_external(&connection).unwrap_err().to_string();
        assert!(!error.contains(&settings.password));
        destroy(&owner, true, false)?;
        assert!(!owner.exists());
        Ok(())
    }
}
