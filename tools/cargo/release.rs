//! Native executable distribution. No downloaded program is run for version detection.
mod cargo;

use crate::{NAME, VERSION};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tempfile::NamedTempFile;

const RELEASES: &str = "https://github.com/DavidHSiang/pear-admin-laravel/releases";
const TARGET: &str = env!("PEAR_TARGET");
const MAX_BINARY: usize = 128 * 1024 * 1024;
const MARKER: &str = concat!("\0PEAR-CLI/", env!("PEAR_TARGET"), "/", env!("CARGO_PKG_VERSION"), "\0");

fn network<T>(redirects: u32, request: impl Fn(&ureq::Agent) -> Result<T>) -> Result<T> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(90)))
        .user_agent(concat!("pear-admin-laravel/", env!("CARGO_PKG_VERSION")))
        .max_redirects(redirects)
        .max_redirects_will_error(false)
        .build()
        .new_agent();
    for attempt in 0..3 {
        match request(&agent) {
            Ok(result) => return Ok(result),
            Err(err)
                if attempt == 2
                    || matches!(
                        err.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(400..=499))
                    ) =>
            {
                return Err(err).context("无法获取远程数据，请检查网络或稍后重试")
            }
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    }
    unreachable!()
}

pub fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    network(5, |agent| {
        let response = agent.get(url).call()?;
        ensure!(response.status().is_success(), "下载未完成。");
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(!bytes.is_empty() && bytes.len() <= limit, "下载文件大小异常。");
        Ok(bytes)
    })
}

fn version(text: &str) -> Result<[u32; 3]> {
    let mut fields = text.split('.');
    let mut parsed = [0; 3];
    for v in &mut parsed {
        let part = fields.next().context("缺少版本号")?;
        *v = part.parse().context("版本号无效")?;
        ensure!(v.to_string() == part, "版本号无效");
    }
    ensure!(fields.next().is_none(), "版本号无效");
    Ok(parsed)
}

fn release_tag(url: &str) -> Result<&str> {
    let tag = url
        .strip_prefix(&format!("{RELEASES}/tag/v"))
        .context("无法识别 GitHub 最新正式版")?;
    version(tag)?;
    Ok(tag)
}

fn github_latest() -> Result<String> {
    network(0, |agent| {
        let response = agent.get(format!("{RELEASES}/latest")).call()?;
        ensure!(response.status().is_redirection(), "未找到最新正式版");
        let url = response.headers().get("location").context("缺少正式版链接")?.to_str()?;
        Ok(release_tag(url)?.to_owned())
    })
}

fn native_version(data: &[u8]) -> Option<&str> {
    let header = if cfg!(target_os = "macos") {
        b"\xcf\xfa\xed\xfe"
    } else {
        b"\x7fELF"
    };
    if !data.starts_with(header) {
        return None;
    }
    let prefix = format!("PEAR-CLI/{TARGET}/");
    data.split(|b| *b == 0)
        .filter_map(|line| line.strip_prefix(prefix.as_bytes()))
        .filter_map(|s| std::str::from_utf8(s).ok())
        .find(|s| version(s).is_ok())
}

fn legacy(data: &[u8]) -> bool {
    if !data.starts_with(b"#!/usr/bin/env python3\n") {
        return false;
    }
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return false;
    };
    [
        "__main__.py",
        "scaffold/cli.py",
        "scaffold/source.py",
        "scaffold/wizard.html",
    ]
    .iter()
    .all(|name| archive.by_name(name).is_ok())
}

type Fingerprint = (u64, u64, i64, i64, u64);
fn identity(info: &fs::Metadata) -> Fingerprint {
    (info.dev(), info.ino(), info.mtime(), info.mtime_nsec(), info.len())
}

fn fingerprint(dest: &Path) -> Result<Option<Fingerprint>> {
    let info = match dest.symlink_metadata() {
        Ok(info) => info,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        info.is_file() && info.uid() == unsafe { libc::geteuid() } && info.len() <= MAX_BINARY as u64,
        "拒绝覆盖符号链接、其他用户或非普通文件 {}",
        dest.display()
    );
    Ok(Some(identity(&info)))
}

fn replace(dest: &Path, upgrade: bool, make: impl FnOnce() -> Result<Vec<u8>>) -> Result<()> {
    let dir = dest.parent().context("安装路径无效")?;
    let original = fingerprint(dest)?;
    ensure!(
        upgrade || original.is_none(),
        "{} 已存在，请指定其他目录或使用 --upgrade。",
        dest.display()
    );
    if original.is_some() {
        let current = fs::read(dest)?;
        if let Some(installed) = native_version(&current) {
            ensure!(
                version(installed)? <= version(VERSION)?,
                "已安装的版本 {installed} 高于 {VERSION}，拒绝降级。"
            );
        } else {
            ensure!(legacy(&current), "已有文件并非 Pear Admin 脚手架，拒绝覆盖。");
        }
    }
    let data = make()?;
    let mut staged = NamedTempFile::new_in(dir)?;
    staged.write_all(&data)?;
    staged.as_file().set_permissions(fs::Permissions::from_mode(0o755))?;
    staged.as_file().sync_all()?;
    let lock = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?;
    fs2::FileExt::lock_exclusive(&lock)?;
    ensure!(original == fingerprint(dest)?, "安装文件在更新期间发生变化，请重试。");
    if original.is_none() {
        staged.persist_noclobber(dest)?;
    } else {
        let backup = tempfile::Builder::new().prefix(".pear-backup-").tempdir_in(dir)?;
        let path = backup.path().join(NAME);
        fs::hard_link(dest, &path)?;
        staged.persist(dest)?;
        let _ = backup.keep();
        println!("旧命令备份于 {}", path.display());
    }
    Ok(())
}

pub fn install(directory: Option<PathBuf>, upgrade: bool) -> Result<()> {
    let directory = match directory {
        Some(path) => path,
        None => std::env::home_dir().context("无法找到主目录")?.join(".local/bin"),
    };
    fs::create_dir_all(&directory)?;
    let directory = directory.canonicalize()?;
    let dest = directory.join(NAME);
    replace(&dest, upgrade, || {
        let data = fs::read(std::env::current_exe()?)?;
        ensure!(native_version(&data) == Some(VERSION), "当前程序标识无效");
        Ok(data)
    })?;
    println!("已安装到 {}", dest.display());
    if !std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p == directory) {
        println!("请将 {} 加入 PATH。", directory.display());
    }
    Ok(())
}

fn verified_binary(tag: &str, mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let name = format!("{NAME}-{TARGET}");
    let url = format!("{RELEASES}/download/v{tag}/{name}");
    let checksum = String::from_utf8(fetch(&format!("{url}.sha256"), 4096)?)?;
    let checksum = checksum.trim_end_matches(['\r', '\n']);
    let (hash, file) = checksum.split_once(' ').context("SHA-256 校验文件格式错误")?;
    ensure!(
        hash.len() == 64 && (file == format!(" {name}") || file == format!("*{name}")),
        "校验文件名错误"
    );
    let data = fetch(&url, MAX_BINARY)?;
    ensure!(
        hex::encode(Sha256::digest(&data)).eq_ignore_ascii_case(hash),
        "SHA-256 校验失败，已取消更新。"
    );
    ensure!(native_version(&data) == Some(tag), "安装包的平台或版本与目标不一致。");
    Ok(data)
}

fn update_at(
    dest: &Path,
    check: bool,
    github: impl FnOnce() -> Result<String>,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>>,
    cargo: &mut Command,
) -> Result<()> {
    let current = identity(&dest.symlink_metadata()?);
    let installation = cargo::detect(dest)?;
    let source = if installation.is_some() {
        "Cargo（crates.io）"
    } else {
        "GitHub Release"
    };
    println!("当前版本 {VERSION}，正在检查 {source} 的最新正式版…");
    let tag = if installation.is_some() {
        cargo::latest(&mut fetch).context("检查 crates.io 版本失败")?
    } else {
        github().context("检查 GitHub 版本失败")?
    };
    ensure!(
        identity(&dest.symlink_metadata()?) == current && cargo::detect(dest)? == installation,
        "当前命令或安装记录已被替换，请重新检查版本。"
    );
    match version(&tag)?.cmp(&version(VERSION)?) {
        std::cmp::Ordering::Less => println!("本机版本高于 {source} 的最新正式版 {tag}，保留当前版本。"),
        std::cmp::Ordering::Equal => println!("已是最新版本 {tag}。"),
        std::cmp::Ordering::Greater if check => println!("发现新版本 {tag}。运行 {NAME} update 即可升级。"),
        _ => {
            let build = dest.parent().and_then(Path::file_name);
            let target = dest.ancestors().nth(2).and_then(Path::file_name);
            ensure!(
                !(target == Some("target".as_ref()) && build.is_some_and(|b| b == "debug" || b == "release")),
                "这是源码构建目录。请更新仓库源码，或先运行 {NAME} install 后再使用已安装的命令更新。"
            );
            if let Some(installation) = installation {
                installation.upgrade(dest, &tag, cargo)?;
            } else {
                println!("正在下载并校验 {NAME} {tag}…");
                replace(dest, true, || {
                    let data = verified_binary(&tag, fetch)?;
                    ensure!(
                        cargo::detect(dest)?.is_none(),
                        "下载期间命令已由 Cargo 接管，请重新检查版本。"
                    );
                    Ok(data)
                })?;
            }
            println!("已升级 {NAME} {VERSION} → {tag}（{}）。", dest.display());
        }
    }
    Ok(())
}

pub fn update(check: bool) -> Result<()> {
    let exe = std::env::current_exe()?.canonicalize()?;
    update_at(&exe, check, github_latest, download, &mut Command::new("cargo"))
}

pub fn identify() {
    // Keep a version and platform marker in stripped builds, without running untrusted binaries.
    std::hint::black_box(MARKER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const NEXT: &str = "2.100.0";

    fn upgrade(dest: &Path, tag: &str, check: bool, fetch: impl FnMut(&str, usize) -> Result<Vec<u8>>) -> Result<()> {
        update_at(
            dest,
            check,
            || Ok(tag.to_owned()),
            fetch,
            &mut Command::new("unused-cargo"),
        )
    }

    fn executable(target: &str, tag: &str) -> Vec<u8> {
        let mut data = if cfg!(target_os = "macos") {
            b"\xcf\xfa\xed\xfe"
        } else {
            b"\x7fELF"
        }
        .to_vec();
        data.extend(format!("\0PEAR-CLI/{target}/{tag}\0").as_bytes());
        data
    }

    fn assets(data: &[u8], hash: String) -> impl FnMut(&str, usize) -> Result<Vec<u8>> + '_ {
        move |url, limit| {
            let name = format!("{NAME}-{TARGET}");
            let expected = format!("{RELEASES}/download/v{NEXT}/{name}");
            if url == format!("{expected}.sha256") {
                assert_eq!(limit, 4096);
                return Ok(format!("{hash}  {name}\n").into_bytes());
            }
            assert_eq!(url, expected);
            assert_eq!(limit, MAX_BINARY);
            Ok(data.to_owned())
        }
    }

    #[test]
    fn accepts_only_stable_release_urls_and_never_downgrades() -> Result<()> {
        assert_eq!(release_tag(&format!("{RELEASES}/tag/v{NEXT}"))?, NEXT);
        for url in [
            "https://example.org/tag/v2.1.0".to_string(),
            format!("{RELEASES}/tag/v2.1.0-rc1"),
            format!("{RELEASES}/tag/v2.1.0/other"),
            format!("{RELEASES}/tag/v02.1.1"),
        ] {
            assert!(release_tag(&url).is_err());
        }
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("target/debug/pear-admin-laravel");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, executable(TARGET, VERSION))?;
        for (tag, check) in [("2.0.5", false), (VERSION, false), (NEXT, true)] {
            upgrade(&path, tag, check, |_, _| panic!("unexpected download"))?;
        }
        assert!(upgrade(&path, NEXT, false, |_, _| panic!()).is_err());
        Ok(())
    }

    #[test]
    fn upgrade_validates_artifact_and_preserves_previous_executable() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(NAME);
        let old = executable(TARGET, VERSION);
        fs::write(&path, &old)?;
        let new = executable(TARGET, NEXT);
        for bad in [old.clone(), executable("other-target", NEXT), b"unrelated".to_vec()] {
            assert!(upgrade(&path, NEXT, false, assets(&bad, hex::encode(Sha256::digest(&bad)))).is_err());
        }
        assert!(upgrade(&path, NEXT, false, assets(&new, "a".repeat(64))).is_err());
        assert!(upgrade(&path, NEXT, false, |_, _| Ok(b"malformed".to_vec())).is_err());
        assert_eq!(fs::read(&path)?, old);
        assert_eq!(fs::read_dir(temp.path())?.count(), 1);
        upgrade(&path, NEXT, false, assets(&new, hex::encode(Sha256::digest(&new))))?;
        assert_eq!(fs::read(&path)?, new);
        assert_eq!(path.metadata()?.mode() & 0o777, 0o755);
        let backup = fs::read_dir(temp.path())?
            .flatten()
            .map(|entry| entry.path())
            .find(|p| p.is_dir())
            .context("missing backup")?;
        assert_eq!(fs::read(backup.join(NAME))?, old);
        Ok(())
    }

    #[test]
    fn a_new_cargo_record_prevents_a_pending_github_replacement() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let bin = temp.path().join("bin");
        fs::create_dir(&bin)?;
        let dest = bin.join(NAME);
        let current = executable(TARGET, VERSION);
        fs::write(&dest, &current)?;
        let new = executable(TARGET, NEXT);
        let mut fetch = assets(&new, hex::encode(Sha256::digest(&new)));
        let err = upgrade(&dest, NEXT, false, |url, size| {
            fs::write(
                temp.path().join(".crates.toml"),
                format!("[v1]\n\"{NAME} {VERSION} (path+file:///local)\" = [\"{NAME}\"]\n"),
            )?;
            fetch(url, size)
        })
        .unwrap_err();
        assert!(err.to_string().contains("Cargo 接管"));
        assert_eq!(fs::read(dest)?, current);
        Ok(())
    }

    #[test]
    fn install_refuses_to_downgrade_a_newer_command() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(NAME);
        let newer = executable(TARGET, NEXT);
        fs::write(&path, &newer)?;
        let err = install(Some(dir.path().to_owned()), true).unwrap_err();
        assert!(err.to_string().contains("拒绝降级"));
        assert_eq!(fs::read(&path)?, newer);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn unrelated_symlinked_or_replaced_commands_are_never_overwritten() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(NAME);
        fs::write(&path, b"mine")?;
        let link = tmp.path().join("link");
        symlink(&path, &link)?;
        for dest in [&path, &link] {
            assert!(replace(dest, true, || panic!("should refuse before download")).is_err());
        }
        fs::write(&path, executable(TARGET, VERSION))?;
        assert!(replace(&path, false, || panic!()).is_err());
        assert!(replace(&path, true, || {
            fs::write(&path, b"changed")?;
            Ok(executable(TARGET, NEXT))
        })
        .is_err());
        assert_eq!(fs::read(&path)?, b"changed");
        Ok(())
    }
}
