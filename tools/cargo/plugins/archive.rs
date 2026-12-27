//! Standalone source bundles and GitHub snapshots share a single top-level directory.
#[cfg(unix)]
use super::read;
use super::{read_source, source_excluded, Plugin};
use anyhow::{ensure, Context, Result};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use tempfile::NamedTempFile;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, DateTime, ZipArchive, ZipWriter};

pub(crate) const MAX_ARCHIVE: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
const MAX_FILE: u64 = 32 * 1024 * 1024;

pub(super) fn validate_path(path: &Path) -> Result<()> {
    let name = path.to_str().context("插件路径须为 UTF-8。")?;
    ensure!(
        name.len() <= 1024
            && name.split('/').count() <= 64
            && !name.contains(['\\', ':'])
            && !name.chars().any(char::is_control)
            && name.split('/').all(|part| !matches!(part, "" | "." | "..")),
        "插件路径须为有效的相对路径。"
    );
    Ok(())
}

pub(super) fn include(path: &Path) -> bool {
    if source_excluded(path) {
        return false;
    }
    let mut parts = path.iter();
    let Some(first) = parts.next().and_then(|name| name.to_str()) else {
        return false;
    };
    if parts.next().is_none() {
        let stem = first
            .strip_suffix(".md")
            .or_else(|| first.strip_suffix(".txt"))
            .unwrap_or(first);
        if matches!(first, "plugin.toml" | ".env.example")
            || matches!(stem, "README" | "LICENSE" | "NOTICE" | "CHANGELOG")
        {
            return true;
        }
    }
    matches!(
        first,
        "src"
            | "routes"
            | "permissions"
            | "public"
            | "resources"
            | "tests"
            | "database"
            | "docs"
            | "tools"
            | "config"
            | "assets"
            | "lang"
            | "locales"
            | "translations"
            | "i18n"
            | "templates"
            | "fixtures"
            | "examples"
            | "migrations"
            | "views"
    )
}

fn check_entry(root: &Path) -> Result<()> {
    ensure!(root.join("src/mod.rs").is_file(), "插件缺少 src/mod.rs。");
    Ok(())
}

fn copy_file(from: impl Read, mut to: impl io::Write, size: u64, total: &mut u64) -> Result<()> {
    ensure!(
        size <= MAX_FILE && *total + size <= MAX_TOTAL,
        "插件单文件不能超过 32 MiB，合计不能超过 128 MiB。"
    );
    let copied = io::copy(&mut from.take(size + 1), &mut to)?;
    ensure!(copied == size, "插件文件大小与声明不一致。");
    *total += copied;
    Ok(())
}

pub(super) fn build(root: &Path) -> Result<()> {
    let plugin = read_source(root)?;
    package(&plugin).map(drop)
}

pub(super) fn validate_version(version: &str) -> Result<()> {
    ensure!(
        version.len() <= 64
            && version.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'_' | b'-')),
        "插件版本号须以英文字母或数字开头，最多 64 位，只能包含英文字母、数字、点、加号、下划线和短横线。"
    );
    Ok(())
}

pub(super) fn package(plugin: &Plugin) -> Result<File> {
    if plugin.kind == super::Kind::Theme {
        return super::theme::package(plugin);
    }
    let root = &plugin.path;
    check_entry(root)?;
    super::registration::migrations(plugin, &mut Default::default())?;
    let version = &plugin.version;
    validate_version(version)?;
    let dist = root.join("dist");
    ensure!(!dist.is_symlink(), "dist 不能是符号链接。");
    fs::create_dir_all(&dist)?;
    let id = &plugin.id;
    let target = dist.join(format!("{id}-{version}.zip"));
    let mut file = NamedTempFile::new_in(&dist)?;
    let mut writer = ZipWriter::new(&mut file);
    let options = SimpleFileOptions::default().last_modified_time(DateTime::default());
    let mut count = 0;
    let mut total = 0;
    let entries = WalkDir::new(root)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !source_excluded(e.path().strip_prefix(root).unwrap()));
    for entry in entries {
        let entry = entry?;
        let path = entry.path().strip_prefix(root)?;
        if entry.file_type().is_dir() || !include(path) {
            continue;
        }
        ensure!(entry.file_type().is_file(), "插件只能包含普通文件。");
        count += 1;
        ensure!(count <= MAX_ENTRIES, "插件文件数量超限。");
        let name = format!("{id}/{}", path.to_str().context("插件路径须为 UTF-8。")?);
        #[cfg(windows)]
        let name = name.replace('\\', "/");
        validate_path(Path::new(&name))?;
        writer.start_file(name, options)?;
        let source = File::open(entry.path())?;
        copy_file(&source, &mut writer, source.metadata()?.len(), &mut total)?;
    }
    writer.finish()?;
    ensure!(
        file.as_file().metadata()?.len() <= MAX_ARCHIVE as u64,
        "插件压缩包不能超过 64 MiB。"
    );
    let mut saved = file.persist(&target)?;
    saved.rewind()?;
    println!("已打包 {id} {version}，共 {count} 个文件。\n{}", target.display());
    Ok(saved)
}

// zip 4 coalesces duplicate names. Compare with the classic ZIP end record before extracting.
pub(super) fn open<R: Read + Seek>(mut reader: R) -> Result<ZipArchive<R>> {
    const END: usize = 22;
    let size = reader.seek(SeekFrom::End(0))?;
    ensure!(size <= MAX_ARCHIVE as u64, "插件压缩包不能超过 64 MiB。");
    let mut tail = vec![0; (size as usize).min(END + u16::MAX as usize)];
    reader.seek(SeekFrom::End(-(tail.len() as i64)))?;
    reader.read_exact(&mut tail)?;
    let (offset, record) = tail
        .windows(END)
        .enumerate()
        .rev()
        .find(|(i, entry)| {
            entry.starts_with(b"PK\x05\x06")
                && i + END + u16::from_le_bytes([entry[20], entry[21]]) as usize == tail.len()
        })
        .context("无效的 ZIP 结束记录。")?;
    let count = u16::from_le_bytes([record[10], record[11]]) as usize;
    ensure!(
        count <= MAX_ENTRIES && !(offset >= 20 && tail[offset - 20..].starts_with(b"PK\x06\x07")),
        "仅支持不超过 10000 项的普通 ZIP。"
    );
    let zip = ZipArchive::new(reader)?;
    ensure!(zip.len() == count, "ZIP 中存在重名条目。");
    Ok(zip)
}

#[cfg(unix)]
pub(crate) fn unpack<R: Read + Seek>(reader: R, dest: &Path, subdir: Option<&Path>) -> Result<Plugin> {
    if let Some(dir) = subdir {
        validate_path(dir)?;
    }
    let mut zip = open(reader)?;
    let first = zip.file_names().next().context("插件 ZIP 为空。")?;
    let prefix = first.split_once('/').context("ZIP 须包含一个顶层目录。")?.0.to_owned();
    let folder = Path::new(&prefix).join(subdir.unwrap_or(Path::new("")));
    let stage = tempfile::tempdir_in(dest)?;
    let mut total = 0;
    for index in 0..zip.len() {
        let file = zip.by_index(index)?;
        let name = file.name().strip_suffix('/').unwrap_or(file.name());
        let path = Path::new(name);
        validate_path(path)?;
        ensure!(path.starts_with(&prefix), "ZIP 须包含一个顶层目录。");
        let Ok(relative) = path.strip_prefix(&folder) else {
            continue;
        };
        let kind = file.unix_mode().unwrap_or_default() & 0o170000;
        ensure!(
            kind == 0 || kind == if file.is_dir() { 0o040000 } else { 0o100000 },
            "插件 ZIP 中不能包含链接或特殊文件。"
        );
        if file.is_dir() || !include(relative) {
            continue;
        }
        let target = stage.path().join(relative);
        fs::create_dir_all(target.parent().unwrap())?;
        let out = File::create_new(&target).with_context(|| format!("无法创建插件文件 {name}，请检查重名。"))?;
        let size = file.size();
        copy_file(file, out, size, &mut total)?;
    }
    let plugin = read_source(stage.path())?;
    ensure!(
        plugin.kind == super::Kind::Plugin,
        "请使用主题 ZIP 和 plugin install --path 安装主题。"
    );
    check_entry(stage.path())?;
    let target = dest.join(&plugin.id);
    ensure!(!target.try_exists()? && !target.is_symlink(), "插件解压目录已存在。");
    fs::rename(stage.path(), &target)?;
    read(&target)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use std::os::unix::fs::symlink;

    const MANIFEST: &str = "[plugin]\nid='article'\nname='文章'\nversion='0.1.0'\n";

    fn snapshot(entries: &[(&str, &str)]) -> Result<Cursor<Vec<u8>>> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.set_comment("repo commit");
        for &(name, data) in entries {
            if data == "symlink" {
                writer.add_symlink(name, "../outside", SimpleFileOptions::default())?;
            } else {
                writer.start_file(name, SimpleFileOptions::default())?;
                writer.write_all(data.as_bytes())?;
            }
        }
        Ok(writer.finish()?)
    }

    #[test]
    fn build_is_reproducible_and_excludes_local_state() -> Result<()> {
        let source = tempfile::tempdir()?;
        let root = source.path();
        fs::write(root.join("plugin.toml"), MANIFEST)?;
        fs::create_dir(root.join("src"))?;
        fs::write(root.join("src/mod.rs"), "source")?;
        fs::create_dir_all(root.join("public/static/dist"))?;
        fs::write(root.join("public/static/dist/style.css"), "css")?;
        fs::write(root.join("src/.env.local"), "private")?;
        fs::write(root.join("credentials.json"), "private")?;
        let outside = tempfile::tempdir()?;
        symlink(outside.path(), root.join("dist"))?;
        assert!(build(root).is_err());
        assert!(fs::read_dir(outside.path())?.next().is_none());
        fs::remove_file(root.join("dist"))?;
        build(root)?;
        let path = root.join("dist/article-0.1.0.zip");
        let first = fs::read(&path)?;
        build(root)?;
        assert_eq!(first, fs::read(&path)?);
        let zip = open(File::open(path)?)?;
        assert_eq!(
            zip.file_names().collect::<Vec<_>>(),
            [
                "article/plugin.toml",
                "article/public/static/dist/style.css",
                "article/src/mod.rs"
            ]
        );
        fs::write(root.join("plugin.toml"), MANIFEST.replace("0.1.0", "../../outside"))?;
        assert!(build(root).is_err());
        Ok(())
    }

    #[test]
    fn github_subdirectory_is_extracted_under_its_manifest_id() -> Result<()> {
        let archive = snapshot(&[
            ("demo-main/plugins/editor/plugin.toml", MANIFEST),
            ("demo-main/plugins/editor/src/mod.rs", "source"),
            ("demo-main/plugins/editor/.env", "private"),
            ("demo-main/src/mod.rs", "unrelated"),
        ])?;
        let target = tempfile::tempdir()?;
        let plugin = unpack(archive, target.path(), Some(Path::new("plugins/editor")))?;
        assert_eq!(plugin.path, target.path().join("article"));
        assert_eq!(fs::read_to_string(plugin.path.join("src/mod.rs"))?, "source");
        assert!(!plugin.path.join(".env").exists());
        Ok(())
    }

    #[test]
    fn unsafe_paths_and_links_cannot_publish_partial_plugins() -> Result<()> {
        let root = tempfile::tempdir()?;
        for entry in [
            ("repo/src/../../outside", "x"),
            ("repo/src//foo.rs", "x"),
            (r"repo/src/..\outside", "x"),
            ("other/src/unrelated.rs", "x"),
            ("repo/src/link.rs", "symlink"),
        ] {
            let archive = snapshot(&[("repo/plugin.toml", MANIFEST), ("repo/src/mod.rs", "source"), entry])?;
            assert!(unpack(archive, root.path(), None).is_err(), "{entry:?}");
            assert!(fs::read_dir(root.path())?.next().is_none());
        }
        Ok(())
    }

    #[test]
    fn duplicate_names_and_false_sizes_are_rejected() -> Result<()> {
        let mut data = snapshot(&[("repo/src/mod.rs", "a"), ("repo/src/two.rs", "b")])?.into_inner();
        while let Some(i) = data.windows(6).position(|value| value == b"two.rs") {
            data[i..i + 6].copy_from_slice(b"mod.rs");
        }
        assert!(open(Cursor::new(data)).is_err());
        let mut total = MAX_TOTAL - 1;
        assert!(copy_file(&b"ab"[..], io::sink(), 1, &mut total).is_err());
        assert!(copy_file(&b"ab"[..], io::sink(), 2, &mut total).is_err());
        Ok(())
    }
}
