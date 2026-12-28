use super::{discover, enabled, excluded, registration};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

#[derive(Deserialize, Serialize)]
struct State {
    format: u8,
    #[serde(default)]
    files: BTreeMap<String, String>,
    dependencies_sha256: Option<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl State {
    fn bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let indent = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        self.serialize(&mut serde_json::Serializer::with_formatter(&mut bytes, indent))?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

fn hash(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

// v2.0 hashes sorted JSON with ASCII escapes and a space after every comma and colon.
fn legacy_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut members: Vec<_> = map
                .iter()
                .map(|(key, v)| format!("{}: {}", legacy_json(&Value::String(key.clone())), legacy_json(v)))
                .collect();
            members.sort();
            format!("{{{}}}", members.join(", "))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(legacy_json).collect::<Vec<_>>().join(", ")),
        _ => {
            let mut result = String::new();
            for unit in value.to_string().encode_utf16() {
                if unit < 127 {
                    result.push(unit as u8 as char);
                } else {
                    result.push_str(&format!("\\u{unit:04x}"));
                }
            }
            result
        }
    }
}

fn dependencies_hash(manifest: &str) -> Result<String> {
    Ok(hash(legacy_json(&registration::dependencies(manifest)?).as_bytes()))
}

pub fn sync(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    crate::require_root(&root)?;
    let folder = root.join("plugins");
    let plugins = discover(&folder)?;
    enabled(&folder, &plugins)?;
    let marker = root.join("pear-project.json");
    let mut state: State = serde_json::from_slice(&fs::read(&marker)?)?;
    let themes = root.join("src/theme_store.rs").is_file();
    let accounts = root.join("src/http/handlers/account_access.rs").is_file();
    if themes || accounts {
        for (id, plugin) in &plugins {
            let menu = plugin.path.join("permissions/menu.json");
            if let Some(contents) = contents(&menu)? {
                let document: Value = serde_json::from_slice(&contents)?;
                for power in document["powers"].as_array().into_iter().flatten() {
                    let url = power["url"]
                        .as_str()
                        .unwrap_or("")
                        .split(['?', '#'])
                        .next()
                        .unwrap_or("");
                    let code = power["code"].as_str().unwrap_or("");
                    if themes {
                        ensure!(
                            !code.starts_with("system:theme:")
                                && url != "/system/theme"
                                && !url.starts_with("/system/theme/")
                                && url != "/frontend/theme"
                                && !url.starts_with("/frontend/theme/"),
                            "插件 {id} 占用系统主题路由或权限，请先调整插件菜单。"
                        );
                    }
                    if accounts {
                        ensure!(
                            !code.starts_with("system:user:access:")
                                && url != "/system/user/access"
                                && !url.starts_with("/system/user/access/"),
                            "插件 {id} 占用用户访问权限路由或权限，请先调整插件菜单。"
                        );
                    }
                }
            }
        }
    }
    let outputs = registration::render(&plugins)?;
    let mut changes = Vec::new();

    for key in state.files.keys().chain(outputs.keys()).collect::<BTreeSet<_>>() {
        let path = target(&root, key)?;
        let desired = outputs.get(key);
        let old = contents(&path)?;
        if let Some(existing) = &old {
            let previous = state.files.get(key);
            if desired == Some(existing) && previous.is_some() {
                continue;
            }
            ensure!(
                previous == Some(&hash(existing)),
                "保留已有文件 {key}。请将修改移至对应插件，恢复原发布副本再同步。"
            );
        }
        if old.as_ref() != desired {
            changes.push((path, old, desired.cloned()));
        }
    }
    state.files = outputs.into_iter().map(|(k, v)| (k, hash(&v))).collect();

    let manifest = root.join("Cargo.toml");
    let old = contents(&manifest)?.context("项目缺少 Cargo.toml。")?;
    let current = std::str::from_utf8(&old)?;
    let digest = dependencies_hash(current)?;
    ensure!(
        state
            .dependencies_sha256
            .as_ref()
            .map_or_else(|| digest == hash(b"{}"), |expected| &digest == expected),
        "Cargo.toml 的插件依赖区已修改。请将自定义依赖移到标记区之外，恢复原依赖后重试。"
    );
    let updated = registration::manifest(current, &plugins)?;
    state.dependencies_sha256 = Some(dependencies_hash(&updated)?);
    changes.push((manifest, Some(old), Some(updated.into_bytes())));
    changes.push((marker.clone(), contents(&marker)?, Some(state.bytes()?)));

    let lock = root.join("Cargo.lock");
    let lock_before = contents(&lock)?;
    let mut saved = Vec::new();
    let result = (|| {
        for (path, before, desired) in changes {
            if before != desired {
                ensure!(
                    contents(&path)? == before,
                    "文件在同步过程中已被修改 {}",
                    path.display()
                );
                put(&path, desired.as_deref())?;
                saved.push((path, before));
            }
        }
        saved.push((lock, lock_before));
        update_lock(&root)
    })();

    if let Err(mut error) = result {
        for (path, old) in saved.iter().rev() {
            if let Err(restore) = put(path, old.as_deref()) {
                error = error.context(format!("恢复 {} 失败 {restore}", path.display()));
            }
        }
        prune(&root, &saved);
        return Err(error);
    }
    prune(&root, &saved);
    Ok(())
}

fn prune(root: &Path, changed: &[(PathBuf, Option<Vec<u8>>)]) {
    for (path, _) in changed {
        if !path.exists() {
            for folder in path.ancestors().skip(1) {
                if folder == root
                    || folder == root.join("public/static")
                    || folder == root.join("resources/views")
                    || folder == root.join("database/migrations")
                    || fs::remove_dir(folder).is_err()
                {
                    break;
                }
            }
        }
    }
}

fn target(root: &Path, key: &str) -> Result<PathBuf> {
    let allowed = ["resources/views/", "public/static/", "database/migrations/"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
        || matches!(key, "plugins/mod.rs" | "tests/pear_packages.rs");
    ensure!(
        allowed
            && !excluded(Path::new(key))
            && !key.contains('\\')
            && key
                .split('/')
                .all(|part| !matches!(part, "" | "." | ".." | ".env.example")),
        "禁止写入不受管理的路径 {key}"
    );
    let mut path = root.to_owned();
    let mut parts = key.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        ensure!(!path.is_symlink(), "禁止写入符号链接 {}", path.display());
        if parts.peek().is_some() {
            ensure!(
                !path.try_exists()? || path.is_dir(),
                "插件目录被占用 {}",
                path.display()
            );
        }
    }
    Ok(path)
}

pub(super) fn contents(path: &Path) -> Result<Option<Vec<u8>>> {
    ensure!(!path.is_symlink(), "禁止写入符号链接 {}", path.display());
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(path.is_file(), "目标不是普通文件 {}", path.display());
    Ok(Some(fs::read(path)?))
}

pub(super) fn put(path: &Path, data: Option<&[u8]>) -> Result<()> {
    ensure!(!path.is_symlink(), "禁止写入符号链接 {}", path.display());
    if let Some(data) = data {
        let folder = path.parent().context("无效的目标路径")?;
        fs::create_dir_all(folder)?;
        let mut staged = NamedTempFile::new_in(folder)?;
        staged.write_all(data)?;
        let mode = if path.try_exists()? {
            fs::metadata(path)?.permissions().mode() & 0o777
        } else {
            0o644
        };
        staged.as_file().set_permissions(fs::Permissions::from_mode(mode))?;
        staged.persist(path)?;
    } else if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn update_lock(root: &Path) -> Result<()> {
    for offline in [true, false] {
        let mut errors = tempfile::tempfile()?;
        let mut cmd = Command::new("cargo");
        cmd.args(["update", "--workspace", "--quiet"]);
        if offline {
            cmd.arg("--offline");
        }
        let mut child = cmd
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(errors.try_clone()?)
            .spawn()
            .context("无法执行 Cargo，请检查 Rust 工具链。")?;
        let start = Instant::now();
        let timeout = Duration::from_secs(if offline { 60 } else { 120 });
        loop {
            if let Some(status) = child.try_wait()? {
                if status.success() {
                    return Ok(());
                }
                break;
            }
            if start.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Cargo 生成锁文件超时。请检查工具链和依赖缓存。");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        errors.rewind()?;
        let mut message = String::new();
        errors.read_to_string(&mut message)?;
        if !offline || !message.contains("offline") {
            bail!(
                "Cargo 无法生成锁文件。请检查工具链和依赖缓存。\n{}",
                message.chars().take(500).collect::<String>()
            );
        }
    }
    unreachable!()
}
