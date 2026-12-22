use crate::settings::save_private;
use anyhow::{ensure, Result};
use clap::Args;
use ring::pbkdf2;
use serde::Serialize;
use std::io::{self, IsTerminal, Write};
use std::num::NonZeroU32;
use std::path::Path;

#[derive(Args, Default, PartialEq)]
pub(super) struct AdminArgs {
    /// 后台管理员账号，省略时在终端询问
    #[arg(long = "admin-user", alias = "admin-username")]
    admin_user: Option<String>,
    /// 从标准输入读取管理员密码。若同时指定 --db-password-stdin，数据库密码在第一行
    #[arg(long, requires = "admin_user")]
    admin_password_stdin: bool,
}

impl AdminArgs {
    pub(super) fn read(self) -> Result<Option<Admin>> {
        if self.admin_password_stdin {
            let password = super::read_password(io::stdin().lock(), "管理员")?;
            return Admin::new(self.admin_user.unwrap(), &password).map(Some);
        }
        if !io::stdin().is_terminal() && self.admin_user.is_none() {
            // Existing unattended builds may generate sources before provisioning a local database.
            return Ok(None);
        }
        Admin::prompt(self.admin_user).map(Some)
    }
}

#[derive(Serialize)]
pub(super) struct Admin {
    username: String,
    password_hash: String,
}

fn validate_username(username: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&username.chars().count())
            && !username.chars().any(|c| c.is_whitespace() || c.is_control())
            && !username.contains(['<', '>', '&', '\'', '"']),
        "管理员账号须为 1 到 64 个字符，不能包含空白、控制字符、尖括号、引号或 &。"
    );
    ensure!(
        !matches!(username, "test" | "wind"),
        "该账号已被内置用户使用，请换一个账号。"
    );
    Ok(())
}

impl Admin {
    fn new(username: String, password: &str) -> Result<Self> {
        validate_username(&username)?;
        ensure!(
            password.chars().count() >= 8 && !password.trim().is_empty(),
            "管理员密码至少 8 个字符，不能全为空白。"
        );
        ensure!(
            password.len() <= 512 && !password.chars().any(char::is_control),
            "管理员密码不能包含控制字符，最多 512 字节。"
        );
        // Match the generated application's pear_auth::verify_password format.
        let salt = hex::encode(rand::random::<[u8; 32]>());
        let rounds = NonZeroU32::new(600_000).unwrap();
        let mut derived = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            rounds,
            salt.as_bytes(),
            password.as_bytes(),
            &mut derived,
        );
        Ok(Self {
            username,
            password_hash: format!("pbkdf2:sha256:{rounds}${salt}${}", hex::encode(derived)),
        })
    }

    pub(super) fn confirmed(username: String, password: &str, confirmation: &str) -> Result<Self> {
        ensure!(password == confirmation, "两次输入的管理员密码不一致。");
        Self::new(username, password)
    }

    fn prompt(username: Option<String>) -> Result<Self> {
        ensure!(
            io::stdin().is_terminal(),
            "请用 --admin-user 和 --admin-password-stdin 提供后台管理员凭据。"
        );
        let username = if let Some(name) = username {
            name
        } else {
            eprint!("后台管理员账号：");
            io::stderr().flush()?;
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            line.trim_end_matches(['\r', '\n']).to_owned()
        };
        validate_username(&username)?;
        let password = rpassword::prompt_password("管理员密码（至少 8 个字符）：")?;
        let confirmation = rpassword::prompt_password("确认管理员密码：")?;
        Self::confirmed(username, &password, &confirmation)
    }

    pub(super) fn save(&self, root: &Path) -> Result<()> {
        save_private(root, "admin.json", self)
    }
}

pub(crate) fn prepare_for_start(root: &Path) -> Result<()> {
    if root.join("database/seeders/initial_admin.rs").is_file()
        && !root.join("storage/pear-local/admin.json").try_exists()?
        && io::stdin().is_terminal()
    {
        eprintln!("本机尚未配置初始管理员。仅首次初始化数据库时使用，不会修改已有账号。");
        Admin::prompt(None)?.save(root)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_values_match_the_login_form_and_seed_users() {
        for invalid in [
            "",
            "test",
            "wind",
            "two names",
            "a\u{0}b",
            "a&b",
            "<tag>",
            &"界".repeat(65),
        ] {
            assert!(validate_username(invalid).is_err());
        }
        for valid in ["admin", "技术主管", "support@example.com", &"界".repeat(64)] {
            assert!(validate_username(valid).is_ok());
        }
        for invalid in [
            "",
            "123456",
            "七个字符不够长",
            "        ",
            "1234567\n",
            &"界".repeat(171),
        ] {
            assert!(Admin::new("owner".into(), invalid).is_err());
        }
        assert!(Admin::confirmed("owner".into(), "example password", "different").is_err());
    }

    #[test]
    fn identical_passwords_get_independent_salts() -> Result<()> {
        let create = || Admin::new("owner".into(), "  test 密码 #  ");
        assert_ne!(create()?.password_hash, create()?.password_hash);
        Ok(())
    }
}
