use super::Session;
use anyhow::{ensure, Context, Result};
use security_framework::passwords::{generic_password, set_generic_password, PasswordOptions};

fn service(session: &Session) -> Result<String> {
    ensure!(session.origin.starts_with("https://"), "仅 HTTPS 市场可使用钥匙串。");
    Ok(format!("pear-admin-laravel {}", session.origin))
}

pub(super) fn save(session: &Session, password: &str) -> Result<()> {
    set_generic_password(&service(session)?, &session.email, password.as_bytes())
        .context("无法将市场密码写入 macOS 钥匙串。")
}

pub(super) fn read(session: &Session) -> Result<String> {
    let options = PasswordOptions::new_generic_password(&service(session)?, &session.email);
    let bytes = generic_password(options)
        .context("无法读取 macOS 钥匙串，请解锁或运行 pear-admin-laravel login --force 重新登录。")?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("钥匙串中的市场密码格式无效。"))
}
