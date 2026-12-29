use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
#[cfg(unix)]
use std::fs::{DirBuilder, OpenOptions};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use tempfile::NamedTempFile;
use ureq::http::HeaderMap;

use super::cookies;
#[cfg(windows)]
mod windows;

#[derive(Deserialize, Serialize)]
pub(super) struct Session {
    pub origin: String,
    pub email: String,
    pub user_id: Option<u64>,
    #[serde(default)]
    pub keychain: bool,
    #[cfg(unix)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_file: Option<PathBuf>,
    cookies: BTreeMap<String, String>,
    #[serde(default)]
    expires: BTreeMap<String, u64>,
}

impl Session {
    pub fn new(origin: String, email: String) -> Self {
        Self {
            origin,
            email,
            user_id: None,
            keychain: false,
            #[cfg(unix)]
            credentials_file: None,
            cookies: BTreeMap::new(),
            expires: BTreeMap::new(),
        }
    }

    pub fn update(&mut self, headers: &HeaderMap) -> Result<bool> {
        cookies::update(&mut self.cookies, &mut self.expires, headers)
    }

    pub fn remembered(&self) -> bool {
        self.cookies.contains_key("remember_web")
    }

    pub fn has_short_session(&self) -> bool {
        self.cookies.contains_key("XSRF-TOKEN") || self.cookies.contains_key("laravel_session")
    }

    pub fn keep_remember_cookie(&mut self) {
        self.cookies.retain(|key, _| key == "remember_web");
        self.expires.retain(|key, _| key == "remember_web");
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

#[cfg(unix)]
#[derive(Deserialize)]
pub(super) struct Credentials {
    pub email: String,
    pub password: String,
}

#[cfg(unix)]
impl Credentials {
    pub fn read(path: &std::path::Path, origin: &str) -> Result<Self> {
        ensure!(
            origin == "https://pear.davidhsiang.top",
            "开发者凭据文件仅用于 Pear 官网，不能用于其他市场。"
        );
        ensure!(path.is_absolute(), "请指定开发者凭据文件的绝对路径。");
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .context("无法打开开发者凭据文件。")?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file()
                && meta.uid() == unsafe { libc::geteuid() }
                && meta.mode() & 0o077 == 0
                && meta.len() <= 65536,
            "开发者凭据须为本人私有的普通文件（0600），最大 64 KiB。"
        );
        let mut data: Self = serde_json::from_reader(file.take(65537))
            .map_err(|_| anyhow::anyhow!("开发者凭据格式无效，需包含 email 和 password。"))?;
        data.email = data.email.trim().to_lowercase();
        ensure!(
            data.email.contains('@')
                && !data.email.chars().any(|c| c.is_control() || c.is_whitespace())
                && !data.password.is_empty(),
            "请检查开发者凭据中的邮箱和密码。"
        );
        Ok(data)
    }
}

pub(super) struct Store {
    path: PathBuf,
    _lock: File,
}

impl Store {
    #[cfg(unix)]
    fn directory() -> Result<(PathBuf, File)> {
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
        Ok((dir, lock))
    }

    pub fn open(origin: &str) -> Result<Self> {
        #[cfg(unix)]
        let (dir, lock) = Self::directory()?;
        #[cfg(windows)]
        let (dir, lock) = windows::directory()?;
        fs2::FileExt::try_lock_exclusive(&lock).context("另一个命令正在使用市场会话，请稍后重试。")?;
        let key = hex::encode(Sha256::digest(origin.as_bytes()));
        Ok(Self {
            #[cfg(unix)]
            path: dir.join(format!("market-{key}.json")),
            #[cfg(windows)]
            path: dir.join(format!("market-{key}.dat")),
            _lock: lock,
        })
    }

    pub fn load(&self, origin: &str) -> Result<Option<Session>> {
        #[cfg(unix)]
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&self.path);
        #[cfg(windows)]
        let opened = windows::open(&self.path);
        let file = match opened {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err).context("无法读取市场登录文件。"),
        };
        let meta = file.metadata()?;
        ensure!(meta.is_file() && meta.len() <= 65536, "市场登录文件类型或大小异常。");
        #[cfg(unix)]
        ensure!(
            meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "市场登录文件必须是仅本人可读写的普通文件（0600）。"
        );
        let mut bytes = Vec::new();
        file.take(65536).read_to_end(&mut bytes)?;
        #[cfg(windows)]
        let bytes = windows::unprotect(&bytes)?;
        let mut data: Session = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("登录文件无效，请运行 pear-admin-laravel login --force。"))?;
        ensure!(
            data.origin == origin && data.user_id.is_some(),
            "登录的市场不匹配，请运行 pear-admin-laravel login --force。"
        );
        cookies::purge(&mut data.cookies, &mut data.expires);
        Ok(Some(data))
    }

    pub fn forget(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).context("无法清除本机市场登录文件。"),
        }
    }

    pub fn save(&self, data: &Session) -> Result<()> {
        let mut temp = NamedTempFile::new_in(self.path.parent().unwrap())?;
        use std::io::Write;
        let bytes = serde_json::to_vec(data)?;
        #[cfg(windows)]
        let bytes = windows::protect(&bytes)?;
        ensure!(bytes.len() <= 65536, "市场登录文件过大。");
        temp.write_all(&bytes)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs::Permissions;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn developer_login_retains_a_reference_only_to_a_private_regular_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("developer.json");
        fs::write(
            &path,
            br#"{"email":"User@Example.org","password":"test-only-passphrase"}"#,
        )?;
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        let origin = "https://pear.davidhsiang.top";
        let credentials = Credentials::read(&path, origin)?;
        assert_eq!(credentials.email, "user@example.org");
        let mut saved = Session::new(origin.into(), credentials.email);
        saved.credentials_file = Some(path.clone());
        let json = serde_json::to_string(&saved)?;
        assert!(!json.contains("test-only-passphrase"));
        assert_eq!(
            serde_json::from_str::<Session>(&json)?.credentials_file.as_ref(),
            Some(&path)
        );
        for other in [
            "http://pear.davidhsiang.top",
            "https://pear.davidhsiang.top.example.org",
            "https://pear.davidhsiang.top:444",
        ] {
            assert!(Credentials::read(&path, other).is_err());
        }
        let link = dir.path().join("link");
        symlink(&path, &link)?;
        assert!(Credentials::read(&link, origin).is_err());
        fs::set_permissions(&path, Permissions::from_mode(0o644))?;
        assert!(Credentials::read(&path, origin).is_err());
        Ok(())
    }
}
