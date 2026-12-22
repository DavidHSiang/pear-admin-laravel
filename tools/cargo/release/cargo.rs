//! Use the installation root of the running CLI, even if Cargo's current defaults differ.
use super::{fingerprint, native_version, version, NAME, TARGET};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const INDEX: &str = "https://index.crates.io/pe/ar/pear-admin-laravel";

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq)]
pub(super) struct Installation {
    root: PathBuf,
    installed: String,
    source: String,
}

#[derive(Deserialize)]
struct Manifest {
    v1: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Tracker {
    installs: BTreeMap<String, Binaries>,
}

#[derive(Deserialize)]
struct Binaries {
    bins: Vec<String>,
}

fn owner(entries: impl Iterator<Item = (String, Vec<String>)>) -> Result<Option<String>> {
    let mut matches = entries.filter(|(_, bins)| bins.iter().any(|bin| bin == NAME));
    let Some((package, _)) = matches.next() else {
        return Ok(None);
    };
    ensure!(matches.next().is_none(), "多个 Cargo 包声明了 {NAME}，请检查安装记录。");
    Ok(Some(package))
}

pub(super) fn detect(exe: &Path) -> Result<Option<Installation>> {
    let Some(bin) = exe.parent() else { return Ok(None) };
    if exe.file_name() != Some(NAME.as_ref()) || bin.file_name() != Some("bin".as_ref()) {
        return Ok(None);
    }
    let root = bin.parent().context("无法确定 Cargo 安装目录")?;
    let mut record = None;
    for name in [".crates.toml", ".crates2.json"] {
        let path = root.join(name);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).with_context(|| format!("无法读取 Cargo 安装记录 {}", path.display())),
        };
        let entry = if name == ".crates.toml" {
            let manifest: Manifest = toml::from_str(&text).context("无法解析 Cargo 安装记录 .crates.toml")?;
            owner(manifest.v1.into_iter())?
        } else {
            let tracker: Tracker = serde_json::from_str(&text).context("无法解析 Cargo 安装记录 .crates2.json")?;
            owner(tracker.installs.into_iter().map(|(id, info)| (id, info.bins)))?
        };
        if let Some(previous) = &record {
            ensure!(
                *previous == entry,
                "Cargo 安装记录不一致，请先核对 {}。",
                root.display()
            );
        }
        record = Some(entry);
    }
    let Some(package) = record.flatten() else {
        return Ok(None);
    };
    let mut fields = package.splitn(3, ' ');
    ensure!(fields.next() == Some(NAME), "此命令归其他 Cargo 包管理，拒绝覆盖。");
    let installed = fields.next().context("Cargo 安装记录缺少版本号")?;
    version(installed)?;
    let source = fields.next().context("Cargo 安装记录缺少来源")?;
    ensure!(
        matches!(
            source,
            "(registry+https://github.com/rust-lang/crates.io-index)" | "(sparse+https://index.crates.io/)"
        ) || (source.starts_with("(path+file:") && source.ends_with(')')),
        "此 Cargo 包来自其他仓库，请使用原来的安装命令升级。"
    );
    Ok(Some(Installation {
        root: root.to_owned(),
        installed: installed.to_owned(),
        source: source.to_owned(),
    }))
}

#[derive(Deserialize)]
struct Release {
    name: String,
    vers: String,
    yanked: bool,
}

pub(super) fn latest(fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>) -> Result<String> {
    let index = fetch(INDEX, 4 * 1024 * 1024)?;
    let mut latest = None;
    for release in serde_json::Deserializer::from_slice(&index).into_iter::<Release>() {
        let release = release?;
        ensure!(release.name == NAME, "crates.io 返回的包名不正确");
        if release.yanked {
            continue;
        }
        let Ok(number) = version(&release.vers) else { continue };
        if latest.as_ref().is_none_or(|(best, _)| number > *best) {
            latest = Some((number, release.vers));
        }
    }
    latest.map(|(_, tag)| tag).context("crates.io 暂无可用的正式版")
}

impl Installation {
    pub(super) fn upgrade(&self, exe: &Path, tag: &str, cargo: &mut Command) -> Result<()> {
        ensure!(fingerprint(exe)?.is_some(), "找不到已安装的命令");
        ensure!(
            version(&self.installed)? < version(tag)?,
            "Cargo 已记录版本 {}，请先检查实际安装版本。",
            self.installed
        );
        println!(
            "正在通过 Cargo 从 crates.io 安装 {NAME} {tag} 到 {}…",
            self.root.display()
        );
        let status = cargo
            .current_dir(&self.root)
            .args(["install", NAME, "--locked", "--registry", "crates-io", "--version"])
            .arg(format!("={tag}"))
            .args(["--target", TARGET, "--root"])
            .arg(&self.root)
            .status()
            .context("无法启动 cargo，请检查 Rust 工具链和 PATH")?;
        ensure!(status.success(), "Cargo 升级失败（{status}），请检查上方输出。");
        let updated = detect(exe)?.context("升级后未找到 Cargo 安装记录")?;
        ensure!(
            updated.installed == tag && native_version(&fs::read(exe)?) == Some(tag),
            "升级后 Cargo 记录或可执行文件版本与目标 {tag} 不一致，请检查 {}。",
            self.root.display()
        );
        Ok(())
    }
}
