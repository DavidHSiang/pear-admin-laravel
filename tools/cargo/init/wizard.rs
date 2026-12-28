//! One project per short-lived, same-origin loopback session.

use super::{instructions, Admin, Project};
use crate::plugins;
use crate::settings::{available_port, Settings, DB_PORT, HTTP_PORT};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

const WIZARD: &str = include_str!("../../scaffold/wizard.html");
const MAX_HEADERS: usize = 16 * 1024;
const MAX_BODY: usize = 8192;

fn page(project: &Project, name: &str, display_name: &str, db_port: u16, http_port: u16) -> Result<String> {
    let active = plugins::defaults(&project.packages)?;
    let mut config = json!({
        "parent": project.parent.to_string_lossy(),
        "name": name,
        "displayName": display_name,
        "features": {},
        "plugins": {},
        "required": {},
        "market": project.market.as_ref().map(|m| m.label()),
        "marketFailure": project.confirm_builtin,
        "themeMarket": project.theme_url.is_some(),
        "info": {},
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
        config["info"][id] = json!({
            "version": plugin.version,
            "category": plugin.category,
            "sizes": project.market.as_ref().and_then(|m| m.sizes(id)),
        });
    }
    // A path or plugin name can contain e.g. </script>; keep it inside the JSON literal.
    let payload = config.to_string().replace('<', "\\u003c");
    Ok(WIZARD.replace("__CONFIG__", &payload))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Validate,
    #[default]
    Create,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Form {
    #[serde(default)]
    action: Operation,
    #[serde(default)]
    use_builtin: bool,
    name: String,
    #[serde(default)]
    display_name: String,
    settings: Option<Value>,
    modules: Option<BTreeSet<String>>,
    admin: Option<AdminForm>,
    theme: Option<super::theme::Choice>,
    frontend_theme: Option<super::theme::Choice>,
}

#[derive(Deserialize)]
struct AdminForm {
    username: String,
    password: String,
    confirm_password: String,
}

fn submit(project: &Project, body: &[u8]) -> Result<Option<PathBuf>, Value> {
    let first_step = |error: anyhow::Error| json!({"error":error.to_string(),"step":1});
    let form: Form = serde_json::from_slice(body)
        .map_err(|_| json!({"error":"请填写项目目录名、管理员账号和密码，并选择有效模块。"}))?;
    if project.confirm_builtin != form.use_builtin {
        return Err(json!({"error":"请确认是否使用内置插件，或重新运行 init。"}));
    }
    let display_name = super::display_name(&form.display_name).map_err(first_step)?;
    let settings = form.settings.map(Settings::parse).transpose().map_err(first_step)?;
    if matches!(form.action, Operation::Validate) {
        if settings.is_none() {
            return Err(json!({"error":"请填写数据库设置。","step":1}));
        }
        project.checked_destination(&form.name).map_err(first_step)?;
        return Ok(None);
    }
    let admin = form
        .admin
        .ok_or_else(|| json!({"error":"请填写管理员账号和密码。","step":2}))?;
    let modules = form.modules.ok_or_else(|| json!({"error":"请选择有效模块。"}))?;
    let admin = Admin::confirmed(admin.username, &admin.password, &admin.confirm_password)
        .map_err(|error| json!({"error":error.to_string(),"step":2}))?;
    let theme = super::theme::Bundle::market(form.theme, form.frontend_theme, project.theme_url.as_deref())
        .map_err(|error| json!({"error":error.to_string()}))?;
    project
        .create(&form.name, display_name, &modules, settings, Some(&admin), theme)
        .map(Some)
        .map_err(|error| match project.checked_destination(&form.name) {
            // A competing project can claim the directory even during the final rename.
            Err(conflict) => first_step(conflict),
            Ok(_) => json!({"error":error.to_string()}),
        })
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

fn reply(stream: &mut impl Write, status: u16, mime: &str, body: &[u8]) -> io::Result<()> {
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
        connect-src 'self'; img-src https: http://localhost:* http://127.0.0.1:*; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn post(project: &Project, body: &[u8], stream: &mut impl Write) -> Option<PathBuf> {
    // Query only after the user explicitly opens the gallery. Older markets
    // have no theme catalog; their source plugins remain available.
    if serde_json::from_slice::<Value>(body).ok() == Some(json!({"action":"themes"})) {
        let data = project
            .theme_url
            .as_deref()
            .and_then(|url| crate::theme_catalog::list(url).ok());
        let status = if data.is_some() { 200 } else { 400 };
        let value = data.unwrap_or_else(|| json!({"error":"主题市场暂不可用"}));
        let _ = reply(stream, status, "application/json", value.to_string().as_bytes());
        return None;
    }
    let (status, response, dest) = match submit(project, body) {
        Err(error) => (400, error, None),
        Ok(None) => (200, json!({"ok":true}), None),
        Ok(Some(dest)) => {
            let response = json!({"directory":dest.to_string_lossy(), "commands":instructions(&dest)});
            (201, response, Some(dest))
        }
    };
    // A committed project ends the session even if the browser closes before reading the response.
    let _ = reply(stream, status, "application/json", response.to_string().as_bytes());
    dest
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
            let _ = reply(&mut stream, status, "application/json", b"{}");
        }
        Ok(Action::Page) => {
            let _ = reply(&mut stream, 200, "text/html", page.as_bytes());
        }
        Ok(Action::Submit(body)) => return Ok(post(project, &body, &mut stream)),
    }
    Ok(None)
}

pub(super) fn serve(project: &Project, name: &str, display_name: &str, open: bool) -> Result<PathBuf> {
    let page = page(
        project,
        name,
        display_name,
        available_port(DB_PORT, &[])?,
        available_port(HTTP_PORT, &[])?,
    )?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let session = Session::new(listener.local_addr()?.port());
    let url = format!("{}{}", session.origin, session.path);
    println!("请在本机打开以下地址配置数据库、设置管理员并选择插件（15 分钟内有效，Ctrl+C 取消）\n{url}");
    io::stdout().flush()?;
    if open {
        crate::open_browser(url);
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
    fn marketplace_fallback_requires_consent_before_validation_or_creation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = Project {
            parent: dir.path().to_owned(),
            core: PathBuf::new(),
            packages: Default::default(),
            market: None,
            theme_url: None,
            confirm_builtin: true,
            interrupted: Default::default(),
        };
        let html = page(&project, "demo", "", DB_PORT, HTTP_PORT)?;
        assert!(html.contains(r#""marketFailure":true"#));
        let mut form = json!({"name":"demo","settings":{"driver":"sqlite"}});
        for action in ["create", "validate"] {
            form["action"] = json!(action);
            let error = submit(&project, &serde_json::to_vec(&form)?).unwrap_err();
            assert!(error["error"].as_str().unwrap().contains("使用内置插件"));
        }
        form["use_builtin"] = json!(true);
        assert_eq!(submit(&project, &serde_json::to_vec(&form)?), Ok(None));
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn validation_checks_the_destination_and_database_without_creating_a_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = Project {
            parent: dir.path().to_owned(),
            core: PathBuf::new(),
            packages: Default::default(),
            market: None,
            theme_url: None,
            confirm_builtin: false,
            interrupted: Default::default(),
        };
        let secret = "private-db-secret";
        let settings = json!({"mode":"external","host":"db.example.invalid","password":secret});
        let validate = |name: &str, settings: &Value, status: u16| -> Result<Value> {
            let body = json!({"action":"validate","name":name,"settings":settings});
            let mut bytes = Vec::new();
            assert!(post(&project, &serde_json::to_vec(&body)?, &mut bytes).is_none());
            let text = std::str::from_utf8(&bytes)?;
            assert!(text.starts_with(&format!("HTTP/1.1 {status} ")));
            assert!(text.contains("Content-Type: application/json"));
            assert!(!text.contains(secret));
            Ok(serde_json::from_str(text.split_once("\r\n\r\n").unwrap().1)?)
        };
        assert_eq!(validate("demo", &settings, 200)?, json!({"ok":true}));
        for action in ["validate", "create"] {
            let body = json!({"action":action,"name":"demo","settings":settings,"display_name":"<b>Admin</b>"});
            let error = submit(&project, &serde_json::to_vec(&body)?).unwrap_err();
            assert_eq!(error["step"], 1);
            assert!(error["error"].as_str().unwrap().contains("系统显示名称"));
            assert!(!dir.path().join("demo").exists());
        }
        for invalid in [
            json!(null),
            json!({"mode":"external"}),
            json!({"database":"template1","password":secret}),
        ] {
            assert_eq!(validate("demo", &invalid, 400)?["step"], 1);
        }
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        std::fs::write(dir.path().join("demo"), "occupied")?;
        std::fs::create_dir(dir.path().join("folder"))?;
        std::os::unix::fs::symlink("missing", dir.path().join("link"))?;
        for name in ["../invalid", "build", "demo", "folder", "link"] {
            let result = validate(name, &settings, 400)?;
            assert_eq!(result["step"], 1);
            assert!(result["error"].is_string());
        }
        let form = json!({"name":"demo","settings":settings,"modules":[],
            "admin":{"username":"owner","password":"temporary","confirm_password":"temporary"}});
        let err = submit(&project, &serde_json::to_vec(&form)?).unwrap_err();
        assert_eq!(err["step"], 1);
        assert!(!err.to_string().contains(secret));
        assert_eq!(std::fs::read_to_string(dir.path().join("demo"))?, "occupied");
        Ok(())
    }

    #[test]
    fn post_requires_valid_confirmed_admin_without_disclosing_input() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = Project {
            parent: dir.path().to_owned(),
            core: PathBuf::new(),
            packages: Default::default(),
            market: None,
            theme_url: None,
            confirm_builtin: false,
            interrupted: Default::default(),
        };
        let password = "sensitive text";
        let mut body = json!({"name":"demo", "modules":[]});
        assert!(submit(&project, &serde_json::to_vec(&body)?)
            .unwrap_err()
            .to_string()
            .contains("管理员"));
        for (name, confirm, expected) in [("two names", password, "空白"), ("owner", "mismatch", "不一致")] {
            body["admin"] = json!({"username":name,"password":password,"confirm_password":confirm});
            let err = submit(&project, &serde_json::to_vec(&body)?).unwrap_err();
            assert!(!err.to_string().contains(password));
            assert_eq!(err["step"], 2);
            assert!(err.to_string().contains(expected));
        }
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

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
        let limit = post
            .replace("Content-Length: 2", &format!("Content-Length: {MAX_BODY}"))
            .replace("{}", &" ".repeat(MAX_BODY));
        assert!(matches!(parse(&limit), Ok(Action::Submit(bytes)) if bytes.len() == MAX_BODY));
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
            market: None,
            theme_url: None,
            confirm_builtin: false,
            interrupted: Default::default(),
        };
        let html = page(&project, "default", "Test Admin 1.0", DB_PORT, HTTP_PORT)?;
        assert!(!html.contains("__CONFIG__"));
        assert!(!html.contains("</script><script>injected"));
        assert!(html.contains(r#"\u003c/script>\u003cscript>injected"#));
        let mut bytes = Vec::new();
        reply(&mut bytes, 200, "text/html", html.as_bytes())?;
        let headers = std::str::from_utf8(&bytes)?.split("\r\n\r\n").next().unwrap();
        assert!(headers.contains("Cache-Control: no-store"));
        assert!(headers.contains("Referrer-Policy: no-referrer"));
        assert!(headers.contains("frame-ancestors 'none'"));
        assert!(headers.contains(&format!("Content-Length: {}", html.len())));
        Ok(())
    }
}
