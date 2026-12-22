use super::service;
use crate::settings::{available_port, Settings};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const BINARIES: [&str; 5] = ["postgres", "initdb", "pg_ctl", "psql", "createdb"];

fn versioned(base: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(entries) = base.read_dir() {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(prefix) {
                let version = name
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|s| s.parse::<u32>().ok())
                    .collect::<Vec<_>>();
                paths.push((version, entry.path().join("bin")));
            }
        }
    }
    paths.sort_by(|a, b| b.cmp(a));
    paths.into_iter().map(|(_, p)| p).collect()
}

fn locations(root: &Path) -> Vec<PathBuf> {
    let mut candidates = versioned(&root.join("target/reference-tools"), "postgresql-");
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).filter(|p| !p.as_os_str().is_empty()));
    }
    for (base, prefix) in [
        ("/opt/homebrew/opt", "postgresql"),
        ("/usr/local/opt", "postgresql"),
        ("/Applications/Postgres.app/Contents/Versions", ""),
        ("/Library/PostgreSQL", ""),
        ("/usr/lib/postgresql", ""),
        ("/usr", "pgsql-"),
    ] {
        candidates.extend(versioned(Path::new(base), prefix));
    }
    candidates.push("/usr/local/pgsql/bin".into());
    candidates
}

fn major(path: &Path) -> Option<String> {
    let mut child = Command::new(path.join("postgres"))
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..100 {
        if let Some(status) = child.try_wait().ok()? {
            if !status.success() {
                return None;
            }
            let version = String::from_utf8(child.wait_with_output().ok()?.stdout).ok()?;
            let raw = version.split_once("PostgreSQL) ")?.1.split_whitespace().next()?;
            let mut parts = raw.split('.');
            let major = parts.next()?.parse::<u32>().ok()?;
            if major >= 10 {
                return Some(major.to_string());
            }
            return Some(format!("{major}.{}", parts.next()?.parse::<u32>().ok()?));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn choose(candidates: Vec<PathBuf>, expected: Option<&str>, explicit: bool) -> Result<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut versions = BTreeSet::new();
    for candidate in candidates {
        // Homebrew's command symlinks may mix an unrelated libpq and a full server.
        let directory = candidate
            .join("postgres")
            .canonicalize()
            .ok()
            .and_then(|path| path.parent().map(Path::to_owned))
            .unwrap_or(candidate);
        if !seen.insert(directory.clone()) {
            continue;
        }
        let missing: Vec<_> = BINARIES
            .into_iter()
            .filter(|tool| {
                !directory
                    .join(tool)
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
            })
            .collect();
        if !missing.is_empty() {
            ensure!(
                !explicit,
                "PEAR_PG_BIN={} 缺少可执行的 {}。请指定完整 PostgreSQL 服务端的 bin 目录，或取消该变量以自动查找。",
                directory.display(),
                missing.join(", ")
            );
            continue;
        }
        if let Some(version) = major(&directory) {
            if expected.is_none_or(|v| v == version) {
                return Ok(directory);
            }
            versions.insert(version);
        }
    }
    let prefix = if explicit { "PEAR_PG_BIN 中" } else { "" };
    let version = expected.map(|v| format!(" {v}")).unwrap_or_default();
    let others = if versions.is_empty() {
        String::new()
    } else {
        format!(
            "检测到的其他主版本为 {}。",
            versions.into_iter().collect::<Vec<_>>().join(", ")
        )
    };
    bail!("{prefix}找不到可用的 PostgreSQL{version} 服务端。{others}请安装完整服务端（仅有 libpq 不够），或设置 PEAR_PG_BIN 指向其 bin 目录。")
}

pub(super) fn discover(root: &Path, data: &Path) -> Result<PathBuf> {
    let marker = data.join("PG_VERSION");
    ensure!(!marker.is_symlink(), "不能通过符号链接读取数据库版本。");
    let expected = if marker.try_exists()? {
        let version = fs::read_to_string(&marker)?.trim().to_string();
        ensure!(
            Regex::new(r"^[0-9]+(?:\.[0-9]+)?$")?.is_match(&version),
            "无法识别已有数据库版本，请检查 {}。",
            marker.display()
        );
        Some(version)
    } else {
        None
    };
    if let Some(directory) = configured_bin() {
        return choose(vec![directory], expected.as_deref(), true);
    }
    choose(locations(root), expected.as_deref(), false)
}

fn configured_bin() -> Option<PathBuf> {
    let directory = PathBuf::from(std::env::var_os("PEAR_PG_BIN").filter(|p| !p.is_empty())?);
    if let (Some(home), Ok(suffix)) = (std::env::var_os("HOME"), directory.strip_prefix("~")) {
        return Some(PathBuf::from(home).join(suffix));
    }
    Some(directory)
}

fn running_port(data: &Path) -> Result<u16> {
    let pid = data.join("postmaster.pid");
    ensure!(!pid.is_symlink(), "数据库 PID 文件不能是符号链接。");
    Ok(fs::read_to_string(pid)?
        .lines()
        .nth(3)
        .context("缺失数据库端口。")?
        .parse()?)
}

pub(super) fn for_tests(mut settings: Settings, private: &Path, suite: &OsStr) -> Result<Settings> {
    // Never migrate or modify an external project's database in test mode.
    if settings.mode == "external" {
        let data = private.join("pgdata");
        ensure!(!data.is_symlink(), "数据库目录不能是符号链接。");
        let port = if let Some(port) = std::env::var_os("PEAR_TEST_PG_PORT") {
            port.to_string_lossy()
                .parse::<u16>()
                .context("请检查 PEAR_TEST_PG_PORT。")?
        } else if data.join("postmaster.pid").try_exists()? {
            running_port(&data)?
        } else {
            available_port(15433, &[])?
        };
        settings = Settings::parse(serde_json::json!({"db_port":port}))?;
    }
    let digest = hex::encode(Sha256::digest(suite.as_encoded_bytes()));
    settings.database = format!("pear_test_{}", &digest[..12]);
    Ok(settings)
}

fn connection(command: &mut Command, settings: &Settings, password: &str) {
    command
        .args([
            "-h",
            &settings.host,
            "-p",
            &settings.db_port.to_string(),
            "-U",
            &settings.username,
        ])
        .env("PGPASSWORD", password)
        .env("PGCONNECT_TIMEOUT", "5")
        .env_remove("PGHOSTADDR")
        .env_remove("PGSERVICE");
}

pub(super) fn query(exe: &Path, settings: &Settings, password: &str, database: &str, sql: &str) -> Result<String> {
    let mut command = Command::new(exe);
    command.arg("-XwqAt");
    connection(&mut command, settings, password);
    let output = command
        .args(["-d", database, "-v", "ON_ERROR_STOP=1", "-c", sql])
        .output()
        .context("检测数据库连接需要 psql 客户端。")?;
    ensure!(
        output.status.success(),
        "无法连接 {}:{}/{database}。请检查数据库是否存在、服务状态、用户名、密码及访问权限。",
        settings.host,
        settings.db_port
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub(super) fn check_external(settings: &Settings) -> Result<()> {
    let psql = configured_bin()
        .map(|dir| dir.join("psql"))
        .unwrap_or_else(|| "psql".into());
    query(&psql, settings, &settings.password, &settings.database, "SELECT 1")?;
    Ok(())
}

fn init(bin: &Path, data: &Path, settings: &Settings, password: &str) -> Result<()> {
    let mut child = Command::new(bin.join("initdb"))
        .arg("-D")
        .arg(data)
        .args([
            "-U",
            &settings.username,
            "--pwfile=/dev/stdin",
            "--auth=scram-sha-256",
            "--locale=C",
            "--encoding=UTF8",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let written = writeln!(child.stdin.take().context("initdb 无法读取凭据。")?, "{password}");
    let status = child.wait()?;
    ensure!(status.success(), "initdb 执行失败，请检查上方提示。");
    written?;
    Ok(())
}

pub(super) fn start(root: &Path, settings: &Settings, password: &str) -> Result<()> {
    let private = service::private(root)?;
    let data = private.join("pgdata");
    ensure!(
        !data.is_symlink() && (!data.try_exists()? || data.is_dir()),
        "请检查数据库目录 {}，不能使用符号链接或普通文件。",
        data.display()
    );
    let initialized = data.join("PG_VERSION").is_file();
    if !initialized && data.exists() {
        ensure!(
            data.read_dir()?.next().is_none(),
            "{} 不是空目录且缺少 PG_VERSION。请检查已有数据，未执行初始化。",
            data.display()
        );
    }
    let bin = discover(root, &data)?;
    if !initialized {
        init(&bin, &data, settings, password)?;
    }
    if service::database_pid(root)?.is_none() {
        let log = private.join("database.log");
        ensure!(
            !log.is_symlink() && (!log.try_exists()? || log.is_file()),
            "数据库日志必须是普通文件。"
        );
        let options = format!("-h 127.0.0.1 -p {} -c unix_socket_directories=''", settings.db_port);
        let status = Command::new(bin.join("pg_ctl"))
            .arg("-D")
            .arg(&data)
            .arg("-l")
            .arg(log)
            .args(["-o", &options, "-w", "start"])
            .status()?;
        ensure!(
            status.success() && service::database_pid(root)?.is_some(),
            "数据库启动失败，请检查端口 {} 是否已被占用，详情见 storage/pear-local/database.log。",
            settings.db_port
        );
    }
    ensure!(
        running_port(&data)? == settings.db_port,
        "本项目的数据库已在其他端口运行。请使用原端口或先执行 tools/pear-local stop --all 再修改端口。"
    );
    // The database name is either a validated identifier or the generated test database name.
    let sql = format!("SELECT 1 FROM pg_database WHERE datname='{}'", settings.database);
    if query(&bin.join("psql"), settings, password, "postgres", &sql)? != "1" {
        let mut command = Command::new(bin.join("createdb"));
        command.arg("-w");
        connection(&mut command, settings, password);
        ensure!(
            command.arg(&settings.database).status()?.success(),
            "createdb 执行失败，请检查上方提示。"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn install(root: &Path, version: &str) -> PathBuf {
        let bin = root.join(version).join("bin");
        fs::create_dir_all(&bin).unwrap();
        for tool in BINARIES {
            let file = bin.join(tool);
            fs::write(
                &file,
                format!("#!/bin/sh\necho '{tool} (PostgreSQL) {version} (Homebrew)'\n"),
            )
            .unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        bin
    }

    #[test]
    fn full_server_and_sibling_tools_beat_libpq_and_mixed_homebrew_links() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let newer = install(&root, "18.6");
        let compatible = install(&root, "14.24");
        let client = install(&root, "17.1");
        fs::remove_file(client.join("postgres")).unwrap();
        let links = root.join("links");
        fs::create_dir(&links).unwrap();
        for tool in BINARIES {
            let directory = if tool == "postgres" { &compatible } else { &client };
            symlink(directory.join(tool), links.join(tool)).unwrap();
        }
        let bins = vec![client.clone(), newer.clone(), links];
        assert_eq!(choose(bins.clone(), None, false).unwrap(), newer);
        assert_eq!(choose(bins, Some("14"), false).unwrap(), compatible);
        assert!(choose(vec![client], None, true)
            .unwrap_err()
            .to_string()
            .contains("PEAR_PG_BIN"));
        assert!(choose(vec![newer], Some("14"), true).is_err());
        assert_eq!(versioned(&root, "")[0], root.join("18.6/bin"));
    }

    #[test]
    fn external_tests_use_an_isolated_local_cluster() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("pgdata");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("postmaster.pid"), "5\npath\n0\n17433\n").unwrap();
        let external = Settings::parse(
            serde_json::json!({"mode":"external","host":"db.local","username":"admin","password":"not-reused"}),
        )
        .unwrap();
        let isolated = for_tests(external, temp.path(), OsStr::new("full")).unwrap();
        assert_eq!(isolated.host, "127.0.0.1");
        assert_eq!(isolated.mode, "local");
        assert!(isolated.password.is_empty());
        assert!(isolated.database.starts_with("pear_test_"));
    }
}
