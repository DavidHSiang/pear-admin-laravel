//! Only exact, allowlisted data files can enter a project. The downloaded snapshot is never executed.
mod account_tests;
mod accounts;
mod admin;
mod department;
pub(crate) mod driver;
mod organization;
mod theme;
mod title;

use crate::{plugins, release};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tempfile::{NamedTempFile, TempDir};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const LOCAL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/templates.zip"));
const SNAPSHOT: &str = "3100157d878359f8951580a11f974bf5be5a9ec4";
const FILES: &str = include_str!("../scaffold/templates.sha256");
const LIMIT: u64 = 16 * 1024 * 1024;

fn entries() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES
        .lines()
        .map(|line| line.split_once("  ").expect("invalid template manifest"))
}

fn read_entry<T: Read + Seek>(archive: &mut ZipArchive<T>, name: &str, hash: &str) -> Result<Vec<u8>> {
    let entry = archive.by_name(name).with_context(|| format!("模板缺少 {name}"))?;
    ensure!(
        entry.is_file() && !entry.is_symlink() && entry.size() <= LIMIT,
        "模板目录项无效 {name}"
    );
    let mut data = Vec::new();
    entry.take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "模板文件过大 {name}");

    ensure!(
        hex::encode(Sha256::digest(&data)) == hash,
        "模板 SHA-256 校验失败 {name}"
    );
    Ok(data)
}

fn cache_file() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|dir| dir.join(".local/share")))
        .context("找不到用户数据目录")?;
    ensure!(base.is_absolute(), "用户数据目录必须为绝对路径");
    let mut dir = base;
    for component in ["", crate::NAME, "templates"] {
        if !component.is_empty() {
            dir.push(component);
        }
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let metadata = dir.symlink_metadata()?;
        ensure!(
            metadata.is_dir() && metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o022 == 0,
            "请检查模板缓存目录的归属和权限 {}",
            dir.display()
        );
    }
    Ok(dir.join(format!("{SNAPSHOT}.zip")))
}

fn cache_snapshot(bytes: &[u8], dest: &Path) -> Result<()> {
    let mut source = ZipArchive::new(Cursor::new(bytes))?;
    let mut temp = NamedTempFile::new_in(dest.parent().unwrap())?;
    let mut cache = ZipWriter::new(&mut temp);
    let prefix = format!("{}-{SNAPSHOT}/", crate::NAME);
    let options = SimpleFileOptions::default().compression_level(Some(1));
    for (hash, name) in entries() {
        let data = read_entry(&mut source, &format!("{prefix}{name}"), hash)?;
        cache.start_file(name, options)?;
        cache.write_all(&data)?;
    }
    cache.finish()?;
    temp.persist(dest)?;
    Ok(())
}

fn edit(core: &Path, name: &str, changes: &[(&str, &str, usize)]) -> Result<()> {
    let file = core.join(name);
    let mut text = fs::read_to_string(&file)?;
    for &(before, after, count) in changes {
        ensure!(
            text.matches(before).count() == count,
            "项目模板与 {name} 不匹配，请检查模板版本。"
        );
        text = text.replace(before, after);
    }
    fs::write(file, text)?;
    Ok(())
}

fn unpack<T: Read + Seek>(reader: T, include_core: bool) -> Result<TempDir> {
    let mut zip = ZipArchive::new(reader)?;
    let temp = tempfile::Builder::new().prefix("pear-library-").tempdir()?;
    let root = temp.path();
    let overlay = theme::changes()?;
    for (hash, name) in entries() {
        let path = if name.starts_with("plugins/") {
            root.join(name)
        } else if include_core || department::source(name) {
            root.join("core").join(name)
        } else {
            continue;
        };
        let hash = if LOCAL.is_empty() {
            hash
        } else {
            overlay.get(name).map_or(hash, |change| change.sha256.as_str())
        };
        let data = read_entry(&mut zip, name, hash)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, data)?;
    }
    fs::write(
        root.join("plugins/mail/plugin.toml"),
        include_str!("templates/mail.toml"),
    )?;
    fs::write(root.join("plugins/mail/README.md"), include_str!("templates/mail.md"))?;
    title::plugins(&root.join("plugins"))?;
    let core = root.join("core");
    theme::install(root, overlay, !LOCAL.is_empty(), include_core)?;
    department::extract(&core, &root.join("plugins"))?;
    if include_core {
        admin::configure(&core)?;
        title::core(&core)?;
        let manifest = core.join("Cargo.toml");
        fs::write(
            &manifest,
            plugins::manifest(&fs::read_to_string(&manifest)?, &plugins::Catalog::new())?,
        )?;
        fs::write(core.join("README.md"), include_str!("../scaffold/README.template.md"))?;
        fs::create_dir_all(core.join("tools"))?;
        let launcher = core.join("tools/pear-local");
        fs::write(&launcher, include_str!("../pear-local"))?;
        fs::set_permissions(launcher, fs::Permissions::from_mode(0o755))?;
    }
    Ok(temp)
}

pub fn load(core: bool) -> Result<TempDir> {
    if !LOCAL.is_empty() {
        return unpack(Cursor::new(LOCAL), core).context("内嵌模板与校验清单不一致，请从干净的源码重新安装");
    }
    let path = cache_file()?;
    ensure!(
        !path.is_symlink() && (!path.try_exists()? || path.is_file()),
        "无效的模板缓存路径 {}",
        path.display()
    );
    if path.exists() {
        match unpack(File::open(&path)?, core) {
            Ok(temp) => return Ok(temp),
            Err(err) => eprintln!("模板缓存校验失败，将重新下载。{err}"),
        }
    }
    eprintln!("正在从 GitHub 下载并校验项目模板…");
    let url = format!("https://codeload.github.com/DavidHSiang/pear-admin-laravel/zip/{SNAPSHOT}");
    let data = release::download(&url, 64 * 1024 * 1024)?;
    cache_snapshot(&data, &path)?;
    unpack(File::open(path)?, core)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn template_scope_and_digests() -> Result<()> {
        let mut paths = BTreeSet::new();
        for (hash, name) in entries() {
            ensure!(paths.insert(name) && !name.ends_with(".py") && !name.starts_with("tools/"));
            ensure!(Path::new(name)
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_))));
            ensure!(hash.len() == 64 && !name.ends_with("/.env") && name != ".env");
        }
        ensure!(paths.contains(".agents/skills/writing-laravel-rust-apps/SKILL.md"));
        assert!(!paths.iter().any(|name| name.starts_with("plugins/photo/")));
        assert!(!theme::changes()?.keys().any(|name| name.starts_with("plugins/photo/")));
        if !LOCAL.is_empty() {
            let temp = unpack(Cursor::new(LOCAL), true)?;
            let library = plugins::discover(&temp.path().join("plugins"))?;
            assert_eq!(library.len(), 9);
            let enabled = plugins::defaults(&library)?;
            assert_eq!(
                enabled,
                BTreeSet::from(["dept", "dict", "log", "mail", "monitor"].map(String::from))
            );
            let core = temp.path().join("core");
            ensure!(!core.join("plugins").exists() && !core.join("tools/Cargo.toml").exists());
            let seed: serde_json::Value = serde_json::from_slice(&fs::read(core.join("resources/pear/seed.json"))?)?;
            assert_eq!(seed["users"].as_array().unwrap().len(), 1);
            assert_eq!(seed["users"][0]["initial_admin"], true);
            assert_eq!(seed["users"][0]["role_ids"], serde_json::json!([1]));
            let dept = temp.path().join("plugins/dept/database/seed.json");
            let departments: serde_json::Value = serde_json::from_slice(&fs::read(dept)?)?;
            assert_eq!(departments["assignments"], serde_json::json!({"1": 1}));
            for (src, name) in [("plugin.toml", "mail.toml"), ("README.md", "mail.md")] {
                ensure!(
                    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/mail").join(src))?
                        == fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("cargo/templates").join(name))?
                );
            }
        }
        Ok(())
    }

    #[test]
    #[cfg(pear_checkout)]
    fn stale_cache_does_not_restore_removed_plugins() -> Result<()> {
        let mut cache = ZipWriter::new_append(Cursor::new(LOCAL.to_vec()))?;
        cache.start_file("plugins/photo/plugin.toml", SimpleFileOptions::default())?;
        cache.write_all(b"[plugin]\nid = \"photo\"\n")?;

        let temp = unpack(cache.finish()?, false)?;
        assert!(!temp.path().join("plugins/photo").exists());
        Ok(())
    }

    #[test]
    fn rejects_wrong_digest() -> Result<()> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("Cargo.toml", SimpleFileOptions::default())?;
        zip.write_all(b"changed")?;
        let mut zip = ZipArchive::new(zip.finish()?)?;
        assert!(read_entry(&mut zip, "Cargo.toml", "wrong").is_err());
        Ok(())
    }
}
