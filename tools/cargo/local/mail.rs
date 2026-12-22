//! Loopback-only SMTP sink for development. Messages stay in the project's Maildir.
use super::service::Starting;
use crate::plugins;
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs::DirBuilder;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const LIMIT: usize = 10 * 1024 * 1024;

pub(super) struct Mailbox {
    plugin: String,
    port: u16,
    explicit: bool,
}

fn active_services(root: &Path) -> Result<Option<String>> {
    let config = root
        .join(env::var_os("APP_BASE_PATH").unwrap_or_default())
        .join("plugins");
    provider(
        plugins::scan(&root.join("plugins"))?,
        &config,
        &env::var("PEAR_PLUGINS").unwrap_or_default(),
        &env::var("PEAR_DISABLED_PLUGINS").unwrap_or_default(),
    )
}

fn provider(mut catalog: plugins::Catalog, config: &Path, include: &str, exclude: &str) -> Result<Option<String>> {
    let mut enabled = plugins::configured(config)?.unwrap_or_else(|| {
        catalog
            .values()
            .filter(|p| p.default_enabled)
            .map(|p| p.id.clone())
            .collect()
    });
    enabled.extend(
        include
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    );
    for key in exclude.split(',').map(str::trim) {
        enabled.remove(key);
    }
    // Runtime ignores absent providers and their consumers; plugin sync still rejects missing dependencies.
    loop {
        let previous: BTreeSet<_> = catalog.keys().cloned().collect();
        catalog.retain(|_, p| p.required.iter().all(|key| previous.contains(key)));
        if catalog.len() == previous.len() {
            break;
        }
    }
    let mut active = BTreeSet::new();
    let mut provider = None;
    for id in plugins::order(&catalog)? {
        let plugin = &catalog[&id];
        if !enabled.contains(&id) || !plugin.required.iter().all(|key| active.contains(key)) {
            continue;
        }
        active.insert(id.clone());
        if id != "mail" && plugin.path.join("tools/local.py").is_file() {
            eprintln!("插件 {id} 使用旧版 tools/local.py。原生命令不会执行该脚本，请手动配置环境变量或启动辅助服务。");
        }
        if let Some(name) = &plugin.local_service {
            ensure!(name == "mailbox", "插件 {id} 的本机辅助服务无效。");
        } else if id != "mail" {
            continue;
        }
        ensure!(provider.is_none(), "只能启用一个本机测试收件箱。");
        provider = Some(id);
    }
    Ok(provider)
}

impl Mailbox {
    pub(super) fn configured(root: &Path) -> Result<Option<Self>> {
        let Some(plugin) = active_services(root)? else {
            return Ok(None);
        };
        if env::var_os("MAIL_HOST").is_some_and(|host| !host.is_empty()) {
            return Ok(None);
        }
        let value = env::var("PEAR_SMTP_PORT").ok();
        let port = value
            .as_deref()
            .unwrap_or("11026")
            .parse::<u16>()
            .context("请检查 PEAR_SMTP_PORT。")?;
        ensure!(port > 0, "PEAR_SMTP_PORT 必须是 1 到 65535 之间的整数。");
        Ok(Some(Self {
            plugin,
            port,
            explicit: value.is_some(),
        }))
    }

    pub(super) fn configure(&self, command: &mut Command) {
        command
            .env("MAIL_HOST", "127.0.0.1")
            .env("MAIL_PORT", self.port.to_string())
            .env("MAIL_ENCRYPTION", "none")
            .env("MAIL_FROM_ADDRESS", "pear@localhost.invalid");
    }

    pub(super) fn start(&mut self, root: &Path, http_port: u16) -> Result<Starting> {
        if self.port == http_port || TcpListener::bind((Ipv4Addr::LOCALHOST, self.port)).is_err() {
            ensure!(
                !self.explicit,
                "本机邮箱端口 {} 不可用，请检查 PEAR_SMTP_PORT。",
                self.port
            );
            loop {
                self.port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port();
                if self.port != http_port {
                    break;
                }
            }
            println!("本机测试邮箱使用端口 {}。", self.port);
        }
        let folder = super::service::private(root)?.join("mailbox");
        let mut command = Command::new(env::current_exe()?);
        command
            .env_clear()
            .arg("__mailbox")
            .arg(self.port.to_string())
            .arg(folder);
        let name = format!("plugin-{}-smtp", self.plugin);
        let mut service = Starting::launch(root, &name, &mut command, None)?;
        service.wait_ready(&name, || probe(self.port).unwrap_or(false))?;
        Ok(service)
    }
}

fn probe(port: u16) -> std::io::Result<bool> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(b"NOOP\r\nQUIT\r\n")?;
    let mut response = [0u8; 28];
    stream.read_exact(&mut response)?;
    Ok(&response == b"220 localhost SMTP\r\n250 OK\r\n")
}

fn prepare(folder: &Path) -> Result<()> {
    for directory in [
        folder.to_path_buf(),
        folder.join("tmp"),
        folder.join("cur"),
        folder.join("new"),
    ] {
        ensure!(!directory.is_symlink(), "收件箱目录不能是符号链接。");
        if !directory.try_exists()? {
            DirBuilder::new().mode(0o700).create(&directory)?;
        }
        ensure!(directory.is_dir(), "收件箱路径不是目录。");
    }
    Ok(())
}

pub(super) fn serve(args: &[OsString]) -> Result<()> {
    let [port, folder] = args else {
        bail!("缺少收件箱配置。")
    };
    let port = port.to_str().context("缺少端口。")?.parse::<u16>()?;
    let folder = Path::new(folder);
    prepare(folder)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    for stream in listener.incoming() {
        let stream = stream?;
        let folder = folder.to_owned();
        std::thread::Builder::new().name("mailbox".to_owned()).spawn(move || {
            let _ = session(stream, &folder);
        })?;
    }
    Ok(())
}

fn address(arg: &str) -> Option<&str> {
    let address = arg
        .trim()
        .split_ascii_whitespace()
        .next()?
        .trim_start_matches('<')
        .trim_end_matches('>');
    address.bytes().all(|ch| ch.is_ascii_graphic()).then_some(address)
}

fn session(mut stream: TcpStream, folder: &Path) -> Result<()> {
    let timeout = Some(Duration::from_secs(120));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut input = BufReader::new(stream.try_clone()?);
    stream.write_all(b"220 localhost SMTP\r\n")?;
    let mut sender = None;
    let mut recipients = Vec::new();
    loop {
        let mut line = Vec::new();
        if input.by_ref().take(1025).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.len() > 1024 || !line.ends_with(b"\n") {
            stream.write_all(b"500 Invalid command\r\n")?;
            return Ok(());
        }
        let line = std::str::from_utf8(&line)?.trim();
        let (verb, arg) = line.split_once(' ').unwrap_or((line, ""));
        match verb.to_ascii_uppercase().as_str() {
            "QUIT" => {
                stream.write_all(b"221 Bye\r\n")?;
                return Ok(());
            }
            "EHLO" => {
                write!(stream, "250-localhost\r\n250-SIZE {LIMIT}\r\n250 8BITMIME\r\n")?;
                continue;
            }
            "NOOP" => {}
            "HELO" | "RSET" => {
                sender = None;
                recipients.clear();
            }
            "MAIL" if arg.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("FROM:")) => {
                sender = address(&arg[5..]).map(str::to_owned);
                recipients.clear();
                if sender.is_none() {
                    stream.write_all(b"501 Missing sender\r\n")?;
                    continue;
                }
            }
            "RCPT" if sender.is_some() && arg.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("TO:")) => {
                let Some(recipient) = address(&arg[3..]).filter(|a| !a.is_empty()) else {
                    stream.write_all(b"501 Missing recipient\r\n")?;
                    continue;
                };
                if recipients.len() >= 1000 {
                    stream.write_all(b"452 Too many recipients\r\n")?;
                    continue;
                }
                recipients.push(recipient.to_owned());
            }
            "DATA" if !recipients.is_empty() => {
                stream.write_all(b"354 End message with a line containing only a dot\r\n")?;
                if !capture(&mut input, folder, &sender.take().unwrap_or_default(), &recipients)? {
                    stream.write_all(b"552 Message too large\r\n")?;
                    return Ok(());
                }
                recipients.clear();
            }
            _ => {
                stream.write_all(b"503 Unexpected command\r\n")?;
                continue;
            }
        }
        stream.write_all(b"250 OK\r\n")?;
    }
}

fn capture(input: &mut impl BufRead, folder: &Path, sender: &str, recipients: &[String]) -> Result<bool> {
    let mut envelope = format!("X-Envelope-From: {sender}\n");
    for recipient in recipients {
        envelope.push_str(&format!("X-Envelope-To: {recipient}\n"));
    }
    let mut length = envelope.len();
    let mut message = tempfile::NamedTempFile::new_in(folder.join("tmp"))?;
    message.write_all(envelope.as_bytes())?;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = input.by_ref().take(65537).read_until(b'\n', &mut line)?;
        if n == 0 {
            bail!("SMTP 连接已关闭。");
        }
        if line == b".\r\n" || line == b".\n" {
            let name = message.path().file_name().context("收件箱临时文件无效。")?.to_owned();
            // A leading dot would make Maildir clients skip this delivery.
            message.persist_noclobber(folder.join("new").join(format!("pear-{}", name.to_string_lossy())))?;
            return Ok(true);
        }
        length += n;
        if n > 65536 || length > LIMIT {
            return Ok(false);
        }
        let body = line.strip_prefix(b".").unwrap_or(&line);
        if let Some(content) = body.strip_suffix(b"\r\n") {
            message.write_all(content)?;
            message.write_all(b"\n")?;
        } else {
            message.write_all(body)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn plugin_selection_respects_dependencies_overrides_and_legacy_mail() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let plugins = temp.path();
        let add = |name: &str, enabled: bool, extra: &str| -> Result<()> {
            let dir = plugins.join(name);
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join("plugin.toml"),
                format!("[plugin]\nid='{name}'\nname='{name}'\nversion='1.0'\ndefault_enabled={enabled}\n{extra}"),
            )?;
            Ok(())
        };
        let selected = |include, exclude| provider(plugins::scan(plugins)?, plugins, include, exclude);
        add("mail", true, "[dependencies]\noptional=['log']")?;
        assert_eq!(selected("", "")?.as_deref(), Some("mail"));
        add(
            "demo",
            false,
            "[dependencies]\nrequired=['base']\n[local]\nservice='mailbox'",
        )?;
        fs::write(plugins.join("enabled.json"), r#"["demo"]"#)?;
        assert_eq!(selected("", "")?, None);
        add("base", true, "")?;
        assert_eq!(selected("", "")?, None);
        assert_eq!(selected(" base ", "")?.as_deref(), Some("demo"));
        assert_eq!(selected(" base, mail ", "base")?.as_deref(), Some("mail"));
        assert_eq!(selected(" base, mail ", "base, mail")?, None);
        assert!(selected("base,mail", "").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires loopback sockets"]
    fn smtp_session_delivers_only_a_complete_envelope() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().to_owned();
        prepare(&folder)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut client = TcpStream::connect(listener.local_addr()?)?;
        client.set_read_timeout(Some(Duration::from_secs(3)))?;
        let server = std::thread::spawn(move || session(listener.accept()?.0, &folder));
        client.write_all(
            b"EHLO local\r\nDATA\r\nMAIL FROM:<sender@example.invalid> SIZE=100\r\n\
                           RCPT TO:<test@localhost.invalid>\r\nDATA\r\nSubject: demo\r\n\r\n..body\r\n.\r\nQUIT\r\n",
        )?;
        let mut replies = String::new();
        client.read_to_string(&mut replies)?;
        server.join().unwrap()?;
        assert!(replies.contains("250 8BITMIME\r\n503 Unexpected command\r\n"));
        assert!(replies.contains("354 End message"));
        assert!(replies.ends_with("250 OK\r\n221 Bye\r\n"));
        let files = fs::read_dir(temp.path().join("new"))?.collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(files.len(), 1);
        assert_eq!(
            fs::read_to_string(files[0].path())?,
            "X-Envelope-From: sender@example.invalid\nX-Envelope-To: test@localhost.invalid\nSubject: demo\n\n.body\n"
        );
        Ok(())
    }

    #[test]
    fn capture_writes_envelope_and_unstuffs_data_atomically() {
        let temp = tempfile::tempdir().unwrap();
        prepare(temp.path()).unwrap();
        let mut data = &b"Subject: test\r\n\r\n..body\r\n.\r\n"[..];
        assert!(capture(&mut data, temp.path(), "sender", &["one".into(), "two".into()]).unwrap());
        let file = fs::read_dir(temp.path().join("new")).unwrap().next().unwrap().unwrap();
        assert!(!file.file_name().to_string_lossy().starts_with('.'));
        assert_eq!(
            fs::read_to_string(file.path()).unwrap(),
            "X-Envelope-From: sender\nX-Envelope-To: one\nX-Envelope-To: two\nSubject: test\n\n.body\n"
        );
        let mut too_long = vec![b'x'; 65537];
        too_long.extend_from_slice(b"\r\n.\r\n");
        assert!(!capture(&mut too_long.as_slice(), temp.path(), "", &[]).unwrap());
        assert_eq!(fs::read_dir(temp.path().join("new")).unwrap().count(), 1);
        assert_eq!(fs::read_dir(temp.path().join("tmp")).unwrap().count(), 0);
    }
}
