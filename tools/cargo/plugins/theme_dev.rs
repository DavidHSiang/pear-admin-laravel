//! Local preview uses the same isolated sample renderer as the admin UI.
use super::{read_source, source_excluded, standalone, theme};
use crate::theme_package::Package;
use anyhow::{ensure, Result};
use serde_json::json;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const PAGE: &str = r#"<!doctype html>
<html lang="zh-CN"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>主题预览 · Pear Admin</title>
<style>
html{color-scheme:light dark}body{font:14px/1.5 system-ui,sans-serif;max-width:1100px;margin:auto;padding:clamp(12px,4vw,48px)}
header{display:flex;align-items:baseline;gap:12px;flex-wrap:wrap;margin-bottom:12px}
h1{font-size:20px;overflow-wrap:anywhere;margin:0}small{opacity:.75}output{display:block;overflow-wrap:anywhere}
output:not(:empty){padding:12px;background:light-dark(#fff2d9,#563700);margin-bottom:12px;border-radius:6px}
select{font:inherit;border:1px solid color-mix(in srgb,currentColor 20%,transparent);border-radius:7px;padding:8px 12px;margin-inline-start:auto}
</style></head>
<body><header><h1>主题预览</h1><small></small>
<select hidden aria-label="预览范围"><option value="admin">后台</option><option value="frontend">前台</option></select>
</header><output role="alert"></output>
<main></main><script src="preview.js"></script><script src="client.js"></script></body></html>"#;

const CLIENT: &str = r#"
const warning = document.querySelector('output');
let revision;
async function update() {
  try {
    const response = await fetch('state.json');
    if (!response.ok) throw new Error();
    const state = await response.json();
    warning.textContent = state.error || '';
    if (state.revision !== revision) {
      document.querySelector('h1').textContent = state.name;
      document.querySelector('small').textContent = state.version + (state.watch ? ' · 正在监听' : '');
      const selector = document.querySelector('select');
      selector.hidden = state.target !== 'both';
      if (selector.hidden) selector.value = state.target;
      selector.onchange = () => window.PearThemePreview.render(document.querySelector('main'), {
        ...state, target: selector.value,
      });
      selector.onchange();
      revision = state.revision;
    }
    if (!state.watch) return;
  } catch {
    warning.textContent = '预览连接已断开，正在重试…';
  }
  setTimeout(update, 750);
}
update();
"#;

struct Preview {
    host: String,
    prefix: String,
    watch: bool,
    revision: u64,
    package: Package,
    warning: Option<String>,
}

impl Preview {
    fn refresh(&mut self, root: &Path) {
        match read_source(root).and_then(|plugin| theme::encode(&plugin)) {
            Ok((_, next)) => {
                self.package = next;
                self.revision += 1;
                self.warning = None;
                println!("已更新主题预览 #{}", self.revision);
            }
            Err(error) => {
                let text = format!("配置无效，保留上次预览。{error:#}");
                eprintln!("{text}");
                self.warning = Some(text);
            }
        }
    }

    fn respond(&self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut buffer = [0; 8192];
        let mut used = 0;
        let path = loop {
            let n = stream.read(&mut buffer[used..])?;
            if n == 0 {
                return Ok(());
            }
            used += n;
            let mut headers = [httparse::EMPTY_HEADER; 48];
            let mut request = httparse::Request::new(&mut headers);
            match request.parse(&buffer[..used]) {
                Ok(httparse::Status::Partial) if used < buffer.len() => continue,
                Ok(httparse::Status::Complete(_)) => {
                    let mut hosts = request.headers.iter().filter(|h| h.name.eq_ignore_ascii_case("host"));
                    let valid = request.method == Some("GET")
                        && hosts.next().is_some_and(|h| h.value == self.host.as_bytes())
                        && hosts.next().is_none();
                    break request
                        .path
                        .filter(|_| valid)
                        .and_then(|s| s.strip_prefix(&self.prefix));
                }
                _ => return reply(&mut stream, "400 Bad Request", "text/plain", &[]),
            }
        };
        let data;
        let (mime, bytes): (&str, &[u8]) = match path {
            Some("") => ("text/html; charset=utf-8", PAGE.as_bytes()),
            Some("preview.js") => ("text/javascript; charset=utf-8", include_bytes!("theme-preview.js")),
            Some("client.js") => ("text/javascript; charset=utf-8", CLIENT.as_bytes()),
            Some("state.json") => {
                let package = &self.package;
                data = serde_json::to_vec(&json!({
                    "name":package.name, "version":package.version, "theme":package.theme,
                    "target":package.target, "mode":"light",
                    "revision":self.revision,"error":self.warning,"watch":self.watch,
                    "settings":{}, "image":package.login.as_ref().map(|_| format!("{}login-{}.png",self.prefix,self.revision))
                }))?;
                ("application/json", &data)
            }
            Some(image) if self.package.login.is_some() && image == format!("login-{}.png", self.revision) => {
                ("image/png", self.package.login.as_deref().unwrap())
            }
            _ => return reply(&mut stream, "404 Not Found", "text/plain", &[]),
        };
        reply(&mut stream, "200 OK", mime, bytes)
    }
}

fn reply(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8]) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; \
         connect-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

pub(super) fn serve(root: &Path, port: Option<u16>, watch: bool, open: bool) -> Result<()> {
    let sources = || standalone::sources(root, |path| !source_excluded(path));
    let mut last = sources()?;
    let (_, package) = theme::encode(&read_source(root)?)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port.unwrap_or_default()))?;
    listener.set_nonblocking(true)?;
    let mut preview = Preview {
        host: listener.local_addr()?.to_string(),
        prefix: format!("/{:032x}/", rand::random::<u128>()),
        watch,
        revision: 1,
        package,
        warning: None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    let url = format!("http://{}{}", preview.host, preview.prefix);
    println!("主题预览仅限本机访问，Ctrl+C 停止\n{url}");
    io::stdout().flush()?;
    if watch && open {
        crate::open_browser(url);
    }
    let mut check = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if watch && check.elapsed() >= Duration::from_millis(500) {
            check = Instant::now();
            match sources() {
                Ok(next) if next != last => {
                    last = next;
                    preview.refresh(root);
                }
                Err(error) => preview.warning = Some(format!("读取主题失败。{error}")),
                _ => (),
            }
        }
        match listener.accept() {
            Ok((stream, addr)) => {
                ensure!(addr.ip().is_loopback(), "主题预览只接受本地访问。");
                let _ = preview.respond(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(25)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
