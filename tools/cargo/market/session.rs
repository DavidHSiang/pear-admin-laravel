use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use tempfile::NamedTempFile;
use ureq::http::HeaderMap;

#[derive(Deserialize, Serialize)]
pub(super) struct Session {
    pub origin: String,
    pub email: String,
    pub user_id: Option<u64>,
    cookies: BTreeMap<String, String>,
}

impl Session {
    pub fn new(origin: String, email: String) -> Self {
        Self {
            origin,
            email,
            user_id: None,
            cookies: BTreeMap::new(),
        }
    }

    pub fn update(&mut self, headers: &HeaderMap) -> Result<bool> {
        let mut changed = false;
        for value in headers.get_all("set-cookie") {
            let pair = value.to_str()?.split(';').next().unwrap_or_default();
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            if value.is_empty() {
                changed |= self.cookies.remove(key).is_some();
            } else if self.cookies.get(key).is_none_or(|v| v != value) {
                self.cookies.insert(key.into(), value.into());
                changed = true;
            }
        }
        Ok(changed)
    }

    pub fn header(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn csrf(&self) -> Result<String> {
        let token = self
            .cookies
            .get("XSRF-TOKEN")
            .context("缺少市场会话，请检查网址并重新运行 pear-admin-laravel login。")?;
        Ok(urlencoding::decode(token)?.into_owned())
    }
}

pub(super) struct Store {
    path: PathBuf,
    _lock: File,
}

impl Store {
    pub fn open(origin: &str) -> Result<Self> {
        let home = std::env::var_os("HOME").context("请设置 HOME。")?;
        let dir = PathBuf::from(home).join(".config/pear-admin-laravel");
        ensure!(dir.is_absolute(), "HOME 须为绝对路径。");
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&dir)?;
        let meta = lock.metadata()?;
        ensure!(
            meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "请将 {} 设置为仅本人可访问的目录（0700）。",
            dir.display()
        );
        fs2::FileExt::try_lock_exclusive(&lock).context("另一个命令正在使用市场会话，请稍后重试。")?;
        let key = hex::encode(Sha256::digest(origin.as_bytes()));
        Ok(Self {
            path: dir.join(format!("market-{key}.json")),
            _lock: lock,
        })
    }

    pub fn load(&self, origin: &str) -> Result<Session> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&self.path)
            .with_context(|| format!("未登录 {origin}，请先运行 pear-admin-laravel login。"))?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "市场登录文件必须是仅本人可读写的普通文件（0600）。"
        );
        let data: Session = serde_json::from_reader(file.take(65536))
            .map_err(|_| anyhow::anyhow!("登录文件无效，请重新运行 pear-admin-laravel login。"))?;
        ensure!(
            data.origin == origin && data.user_id.is_some(),
            "登录的市场不匹配，请重新运行 pear-admin-laravel login。"
        );
        Ok(data)
    }

    pub fn save(&self, data: &Session) -> Result<()> {
        let mut temp = NamedTempFile::new_in(self.path.parent().unwrap())?;
        serde_json::to_writer(&mut temp, data)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}
