//! One project per short-lived, same-origin loopback session.

use super::{instructions, Project};
use crate::plugins;
use crate::settings::{available_port, Settings, DB_PORT, HTTP_PORT};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const WIZARD: &str = include_str!("../../scaffold/wizard.html");
const MAX_HEADERS: usize = 16 * 1024;
const MAX_BODY: usize = 8192;

fn page(project: &Project, name: &str, db_port: u16, http_port: u16) -> Result<String> {
    let active = plugins::defaults(&project.packages)?;
    let mut config = json!({
        "parent": project.parent.to_string_lossy(),
        "name": name,
        "features": {},
        "plugins": {},
        "required": {},
        "dbPort": db_port,
        "httpPort": http_port,
    });
    for (id, plugin) in &project.packages {
        let enabled = active.contains(id);
        let group = if enabled { "features" } else { "plugins" };
        let mut description = plugin.description.clone();
        if plugin.default_enabled && !enabled {
            description.push_str("（需先启用依赖）");
        }
        config[group][id] = json!([plugin.name, description]);
        config["required"][id] = json!(plugin.required);
    }
    // A path or plugin name can contain e.g. </script>; keep it inside the JSON literal.
    let payload = config.to_string().replace('<', "\\u003c");
    Ok(WIZARD.replace("__CONFIG__", &payload))
}

#[derive(Deserialize)]
struct Form {
    name: String,
    modules: BTreeSet<String>,
    settings: Option<Value>,
}

fn submit(project: &Project, body: &[u8]) -> Result<PathBuf> {
    let form: Form = serde_json::from_slice(body).context("请输入项目名称并选择有效模块。")?;
    let settings = form.settings.map(Settings::parse).transpose()?;
    project.create(&form.name, &form.modules, settings)
}

enum Action {
    Page,
    Submit(Vec<u8>),
}

struct Session {
    host: String,
    path: String,
    origin: String,
}

impl Session {
    fn new(port: u16) -> Self {
        let host = format!("127.0.0.1:{port}");
        Self {
            origin: format!("http://{host}"),
            host,
            path: format!("/{}/", hex::encode(rand::random::<[u8; 24]>())),
        }
    }

    fn request(&self, mut read: impl FnMut(&mut [u8]) -> io::Result<usize>) -> Result<Action, u16> {
        let mut buffer = vec![0; MAX_HEADERS];
        let mut used = 0;
        let start = loop {
            if used == MAX_HEADERS {
                return Err(431);
            }
            let n = read(&mut buffer[used..]).map_err(|_| 408u16)?;
            if n == 0 {
                return Err(400);
            }
            let offset = used.saturating_sub(3);
            used += n;
            if let Some(end) = buffer[offset..used].windows(4).position(|w| w == b"\r\n\r\n") {
                break offset + end + 4;
            }
        };
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut request = httparse::Request::new(&mut headers);
        if !request.parse(&buffer[..start]).is_ok_and(|status| status.is_complete()) {
            return Err(400);
        }
        let header = |name: &str| {
            let mut matches = request.headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name));
            let first = matches.next()?;
            if matches.next().is_some() {
                return None;
            }
            std::str::from_utf8(first.value).ok()
        };
        let allowed = request.path == Some(&self.path) && header("Host") == Some(&self.host);
        match request.method {
            Some("GET") => return if allowed { Ok(Action::Page) } else { Err(404) },
            Some("POST") if !allowed || header("Origin") != Some(&self.origin) => return Err(403),
            Some("POST") => {}
            _ => return Err(405),
        }
        if !header("Content-Type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        {
            return Err(415);
        }
        if request
            .headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("Transfer-Encoding"))
        {
            return Err(400);
        }
        let size = header("Content-Length")
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| (1..=MAX_BODY).contains(n))
            .ok_or(413u16)?;
        let mut body = buffer[start..used.min(start + size)].to_vec();
        let mut filled = body.len();
        body.resize(size, 0);
        while filled < size {
            let n = read(&mut body[filled..]).map_err(|_| 408u16)?;
            if n == 0 {
                return Err(400);
            }
            filled += n;
        }
        Ok(Action::Submit(body))
    }
}

fn reply(stream: &mut impl Write, status: u16, body: &[u8]) -> io::Result<()> {
    let mime = if status == 200 { "text/html" } else { "application/json" };
    let reason = match status {
        200 => "OK",
        201 => "Created",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Bad Request",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Length: {}\r\n\
        Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\
        Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; \
        connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn handle(
    session: &Session,
    project: &Project,
    page: &str,
    mut stream: TcpStream,
    deadline: Instant,
) -> Result<Option<PathBuf>> {
    stream.set_nonblocking(false)?;
    let timeout = Duration::from_secs(5);
    stream.set_write_timeout(Some(timeout))?;
    let until = deadline.min(Instant::now() + timeout);
    let action = session.request(|buf| {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(remaining))?;
        stream.read(buf)
    });
    match action {
        Err(status) => {
            let _ = reply(&mut stream, status, b"{}");
        }
        Ok(Action::Page) => {
            let _ = reply(&mut stream, 200, page.as_bytes());
        }
        Ok(Action::Submit(body)) => match submit(project, &body) {
            Err(error) => {
                let response = json!({"error":error.to_string()});
                let _ = reply(&mut stream, 400, response.to_string().as_bytes());
            }
            Ok(dest) => {
                let response = json!({"directory":dest.to_string_lossy(), "commands":instructions(&dest)});
                // The transaction is already committed, even if the browser closes here.
                let _ = reply(&mut stream, 201, response.to_string().as_bytes());
                return Ok(Some(dest));
            }
        },
    }
    Ok(None)
}

pub(super) fn serve(project: &Project, name: &str, open: bool) -> Result<PathBuf> {
    let page = page(
        project,
        name,
        available_port(DB_PORT, &[])?,
        available_port(HTTP_PORT, &[])?,
    )?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let session = Session::new(listener.local_addr()?.port());
    let url = format!("{}{}", session.origin, session.path);
    println!("请在本机打开以下地址选择模块（15 分钟内有效，Ctrl+C 取消）\n{url}");
    io::stdout().flush()?;
    if open {
        thread::spawn(move || {
            let browser = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
            let _ = Command::new(browser)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
    }
    let deadline = Instant::now() + Duration::from_secs(900);
    loop {
        project.check_cancel()?;
        ensure!(Instant::now() < deadline, "页面已过期，请重新运行 init。");
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(dest) = handle(&session, project, &page, stream, deadline)? {
                    return Ok(dest);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(25)),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_origin_host_session_and_request_limits() {
        let session = Session::new(18080);
        let parse = |wire: &str| {
            let mut bytes = wire.as_bytes();
            session.request(|buf| bytes.read(&mut buf[..3.min(bytes.len())]))
        };
        let post = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 2\r\n\r\n{{}}",
            session.path, session.host, session.origin
        );
        assert!(matches!(parse(&post), Ok(Action::Submit(bytes)) if bytes == b"{}"));
        for (from, to, status) in [
            (session.path.as_str(), "/", 403),
            (session.host.as_str(), "localhost:18080", 403),
            ("Origin:", "Other:", 403),
            ("Origin:", "Origin: null\r\nOrigin:", 403),
            ("Host:", "Host: elsewhere\r\nHost:", 403),
            ("application/json", "text/plain", 415),
            ("Content-Length: 2", "Content-Length: 8193", 413),
            ("Content-Length: 2", "Content-Length: 0", 413),
            ("Content-Length: 2", "Content-Length: 3", 400),
            ("Content-Length:", "Content-Length: 2\r\nContent-Length:", 413),
            ("Content-Length:", "Transfer-Encoding: chunked\r\nContent-Length:", 400),
        ] {
            assert_eq!(parse(&post.replacen(from, to, 1)).err(), Some(status), "{from}");
        }
        let get = format!("GET {} HTTP/1.1\r\nHost: {}\r\n\r\n", session.path, session.host);
        assert!(matches!(parse(&get), Ok(Action::Page)));
        assert!(matches!(parse(&get.replace(&session.path, "/")), Err(404)));
        assert!(matches!(
            session.request(|_| Err(io::ErrorKind::TimedOut.into())),
            Err(408)
        ));
    }

    #[test]
    fn configuration_stays_inside_script_and_replies_are_private() -> Result<()> {
        let project = Project {
            parent: PathBuf::from("/tmp/</script><script>injected"),
            core: PathBuf::new(),
            packages: Default::default(),
            interrupted: Default::default(),
        };
        let html = page(&project, "default", DB_PORT, HTTP_PORT)?;
        assert!(!html.contains("__CONFIG__"));
        assert!(!html.contains("</script><script>injected"));
        assert!(html.contains(r#"\u003c/script>\u003cscript>injected"#));
        let mut bytes = Vec::new();
        reply(&mut bytes, 200, html.as_bytes())?;
        let headers = std::str::from_utf8(&bytes)?.split("\r\n\r\n").next().unwrap();
        assert!(headers.contains("Cache-Control: no-store"));
        assert!(headers.contains("Referrer-Policy: no-referrer"));
        assert!(headers.contains("frame-ancestors 'none'"));
        assert!(headers.contains(&format!("Content-Length: {}", html.len())));
        Ok(())
    }
}
