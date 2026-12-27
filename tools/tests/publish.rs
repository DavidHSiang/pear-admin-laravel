//! Exercise the installed CLI against a private, loopback-only marketplace.
use anyhow::Result;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PASSWORD: &str = "test-only-password!23";
const LOGIN: &[&str] = &["login", "--email", "user@example.org", "--password-stdin"];
const PUBLISH: &[&str] = &["plugin", "publish", "--driver", "sqlite", "--changelog", "首次提交"];

#[test]
fn login_reuses_the_session_across_plugins_unless_credentials_are_supplied() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", &["plugin", "init", "alpha"], true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.cli("alpha", LOGIN, true)?;

    market.requests.clear();
    assert!(market.cli("demo", &["login", "--force"], false)?.contains("--email"));
    assert!(market.requests.is_empty());
    market.cli("demo", &["login"], true)?;
    assert_eq!(market.requests, ["GET /developer"]);
    market.cli("demo", PUBLISH, true)?;
    assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");

    market.requests.clear();
    market.cli("demo", LOGIN, true)?;
    assert_eq!(market.requests, ["GET /login", "POST /login", "GET /developer"]);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn keychain_requires_https_even_for_loopback_markets() -> Result<()> {
    let mut market = Market::new()?;
    let log = market.cli(".", &["login", "--keychain"], false)?;
    assert!(log.contains("HTTPS"));
    assert!(market.requests.is_empty());
    Ok(())
}

#[test]
fn remember_cookie_restores_short_sessions_before_login_or_publish() -> Result<()> {
    for command in [&["login"][..], PUBLISH] {
        let mut market = Market::new()?;
        market.cli(".", &["plugin", "init", "demo"], true)?;
        market.expire_session = true;
        market.cli(".", LOGIN, true)?;
        market.requests.clear();
        market.cli("demo", command, true)?;
        assert_eq!(market.requests[0], "GET /developer");
        assert!(!market.requests.iter().any(|r| r.ends_with(" /login")));
        assert!(!market.restore_session);
        market.cli("demo", &["login"], true)?;
        market.cli(".", &["logout"], true)?;
        market.requests.clear();
        assert!(market.cli("demo", PUBLISH, false)?.contains("未登录"));
        assert!(market.requests.is_empty());
    }
    Ok(())
}

#[test]
fn login_distinguishes_expired_sessions_from_market_outages() -> Result<()> {
    for (response, message) in [
        ("302 Found\r\nLocation: /login", "登录"),
        ("401 Unauthorized", "登录"),
        ("419 Authentication Timeout", "登录"),
        ("403 Forbidden", "拒绝"),
        ("503 Service Unavailable", "HTTP 503"),
    ] {
        let mut market = Market::new()?;
        market.cli(".", LOGIN, true)?;
        market.requests.clear();
        market.redirect = Some(response);
        let log = market.cli(".", &["login"], false)?;
        assert!(log.contains(message), "{response}: {log}");
        assert_eq!(market.requests, ["GET /developer"]);
    }
    Ok(())
}

#[test]
fn login_and_publish_submit_once_and_require_a_valid_session() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", LOGIN, true)?;
    let config = market.config();
    let session = fs::read_dir(&config)?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with("market-"))
        .expect("missing session");
    #[cfg(unix)]
    {
        assert_eq!(config.metadata()?.permissions().mode() & 0o077, 0);
        assert_eq!(session.metadata()?.permissions().mode() & 0o777, 0o600);
    }
    let contents = fs::read(session.path())?;
    assert!(!contents.windows(PASSWORD.len()).any(|v| v == PASSWORD.as_bytes()));
    #[cfg(windows)]
    assert!(!String::from_utf8_lossy(&contents).contains("private-cookie"));

    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.cli("demo", PUBLISH, true)?;
    assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");
    assert!(market.cli("demo", PUBLISH, true)?.contains("未重复提交"));
    fs::write(market.home.path().join("demo/src/mod.rs"), "// changed")?;
    assert!(market.cli("demo", PUBLISH, false)?.contains("已送审"));
    market.versions[0]["published_revision_id"] = json!(18);
    assert!(market.cli("demo", PUBLISH, false)?.contains("已发布"));
    market.redirect = Some("302 Found\r\nLocation: /login");
    assert!(market.cli("demo", PUBLISH, false)?.contains("login"));
    Ok(())
}

#[test]
fn validation_failure_prevents_submission_and_ready_revision_can_resume() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.fail_validation = true;
    assert!(market.cli("demo", PUBLISH, false)?.contains("缺少依赖"));
    let head = &mut market.versions[0]["revisions"][0];
    assert_eq!(head["state"], "invalid");
    head["state"] = json!("ready");
    head["validation_report"] = json!({"ok": true});
    market.cli("demo", PUBLISH, true)?;
    assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");
    Ok(())
}

#[test]
fn login_rejects_cross_origin_redirects() -> Result<()> {
    let mut market = Market::new()?;
    market.redirect = Some("302 Found\r\nLocation: https://example.invalid/developer");
    assert!(market.cli(".", LOGIN, false)?.contains("跳转"));
    assert_eq!(market.requests.len(), 3);
    Ok(())
}

#[test]
fn unverified_login_does_not_persist_credentials() -> Result<()> {
    let mut market = Market::new()?;
    market.redirect = Some("302 Found\r\nLocation: /verify-email");
    assert!(market.cli(".", LOGIN, false)?.contains("verify-email"));
    assert!(!fs::read_dir(market.config())?
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().starts_with("market-")));
    Ok(())
}

#[test]
fn switching_market_origins_requires_a_new_login_before_any_request() -> Result<()> {
    let mut market = Market::new()?;
    assert!(market.cli(".", &["login"], false)?.contains("--email"));
    assert!(market.requests.is_empty());
    market.cli(".", LOGIN, true)?;
    let mut other = Market::new()?;
    other.home = market.home;
    other.cli(".", &["plugin", "init", "demo"], true)?;
    assert!(other.cli("demo", &["login"], false)?.contains("--email"));
    let log = other.cli("demo", PUBLISH, false)?;
    assert!(log.contains("login"));
    assert!(other.requests.is_empty());
    Ok(())
}

struct Market {
    listener: TcpListener,
    home: TempDir,
    profile: Value,
    versions: Value,
    fail_validation: bool,
    expire_session: bool,
    restore_session: bool,
    redirect: Option<&'static str>,
    requests: Vec<String>,
}

impl Market {
    fn new() -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            home: tempfile::tempdir()?,
            profile: Value::Null,
            versions: json!([]),
            fail_validation: false,
            expire_session: false,
            restore_session: false,
            redirect: None,
            requests: Vec::new(),
        })
    }

    fn config(&self) -> std::path::PathBuf {
        self.home.path().join(".config/pear-admin-laravel")
    }

    fn cli(&mut self, cwd: &str, args: &[&str], success: bool) -> Result<String> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_pear-admin-laravel"));
        cmd.env_clear();
        #[cfg(windows)]
        cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap())
            .env("LOCALAPPDATA", self.home.path().join(".config"))
            .env("TEMP", self.home.path())
            .env("TMP", self.home.path());
        let mut child = cmd
            .env("HOME", self.home.path())
            .env(
                "PEAR_MARKETPLACE_URL",
                format!("http://{}/marketplace/", self.listener.local_addr()?),
            )
            .current_dir(self.home.path().join(cwd))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        if args.contains(&"--password-stdin") {
            writeln!(stdin, "{PASSWORD}")?;
        }
        drop(stdin);
        let deadline = Instant::now() + Duration::from_secs(20);
        while child.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                panic!("CLI timed out: {args:?}");
            }
            match self.listener.accept() {
                Ok((stream, _)) => self.serve(stream)?,
                Err(err) if err.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                Err(err) => return Err(err.into()),
            }
        }
        let output = child.wait_with_output()?;
        let log = String::from_utf8([output.stdout, output.stderr].concat())?;
        for secret in [PASSWORD, "private-cookie", "persistent-cookie", "first%3D", "second%3D"] {
            assert!(!log.contains(secret));
        }
        assert_eq!(output.status.success(), success, "{args:?}: {log}");
        Ok(log)
    }

    fn serve(&mut self, mut stream: TcpStream) -> Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut reader = BufReader::new(&stream);
        let mut lines = reader.by_ref().lines();
        let line = lines.next().unwrap()?;
        let request = line.strip_suffix(" HTTP/1.1").unwrap();
        self.requests.push(request.to_owned());
        let mut headers = HashMap::new();
        for line in lines {
            let line = line?;
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').unwrap();
            headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
        }
        let mut body = vec![0; headers.get("content-length").map_or(0, |s| s.parse().unwrap())];
        reader.read_exact(&mut body)?;
        if request.starts_with("POST ") {
            let token = if request == "POST /login" { "first=" } else { "second=" };
            assert_eq!(headers["x-xsrf-token"], token);
        }
        if !request.ends_with(" /login") {
            assert!(headers["cookie"].contains("remember_web=persistent-cookie"));
            if self.restore_session {
                assert_eq!(request, "GET /developer");
                assert_eq!(headers["cookie"], "remember_web=persistent-cookie");
            } else {
                assert!(headers["cookie"].contains("laravel_session=private-cookie"));
            }
        }
        let mut data = String::new();
        let response = match request {
            "GET /login" => concat!(
                "200 OK\r\nSet-Cookie: XSRF-TOKEN=first%3D; Path=/\r\n",
                "Set-Cookie: laravel_session=guest; Path=/; HttpOnly"
            ),
            "POST /login" => {
                assert!(headers["cookie"].contains("laravel_session=guest"));
                let login: Value = serde_json::from_slice(&body)?;
                assert_eq!(
                    login,
                    json!({"email":"user@example.org","password":PASSWORD,"remember":true})
                );
                concat!(
                    "302 Found\r\nLocation: /developer\r\n",
                    "Set-Cookie: remember_web=persistent-cookie; Path=/; Max-Age=34560000; HttpOnly\r\n",
                    "Set-Cookie: laravel_session=private-cookie; Path=/; HttpOnly\r\n",
                    "Set-Cookie: XSRF-TOKEN=second%3D; Path=/"
                )
            }
            "GET /developer" if self.redirect.is_some() => self.redirect.unwrap(),
            "GET /developer" | "GET /developer/plugins/7" => {
                assert_eq!(headers["x-inertia"], "true");
                let detail = request.ends_with("/7");
                let plugins: Vec<_> = self.profile.as_object().into_iter().collect();
                data = json!({
                    "component":"Developer/Workspace", "props":{
                        "user":{"id":1,"email":"user@example.org","name":"Test","role":"developer"},
                        "plugins":plugins, "plugin":detail.then_some(&self.profile),
                        "versions":if detail { self.versions.clone() } else { json!([]) }
                    }
                })
                .to_string();
                if std::mem::take(&mut self.expire_session) {
                    self.restore_session = true;
                    concat!(
                        "200 OK\r\nSet-Cookie: laravel_session=removed; Max-Age=0\r\n",
                        "Set-Cookie: XSRF-TOKEN=removed; Max-Age=0"
                    )
                } else if std::mem::take(&mut self.restore_session) {
                    concat!(
                        "200 OK\r\nSet-Cookie: laravel_session=private-cookie; Path=/; HttpOnly\r\n",
                        "Set-Cookie: XSRF-TOKEN=second%3D; Path=/"
                    )
                } else {
                    "200 OK\r\nX-Inertia: true\r\nContent-Type: application/json"
                }
            }
            _ if request.starts_with("POST ") && self.redirect.is_none() => {
                self.change(request, &headers["content-type"], &body)?;
                "302 Found\r\nLocation: /developer/plugins/7"
            }
            _ => panic!("unexpected market operation {request}"),
        };
        write!(
            stream,
            "HTTP/1.1 {response}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
            data.len()
        )?;
        Ok(())
    }

    fn change(&mut self, request: &str, content_type: &str, body: &[u8]) -> Result<()> {
        match request {
            "POST /developer/plugins" => {
                assert!(self.profile.is_null());
                self.profile = serde_json::from_slice(body)?;
                assert_eq!(
                    self.profile,
                    json!({
                        "plugin_key":"demo","name":"demo","category":"business","description":"demo 示例页面",
                        "required":[],"optional":[],"default_enabled":true
                    })
                );
                self.profile["id"] = json!(7);
            }
            "POST /developer/plugins/7/versions" => {
                assert_eq!(self.versions, json!([]));
                assert_eq!(
                    serde_json::from_slice::<Value>(body)?,
                    json!({"version":"0.1.0","changelog":"首次提交"})
                );
                let mut metadata = self.profile.clone();
                metadata["id"] = metadata.as_object_mut().unwrap().remove("plugin_key").unwrap();
                self.versions = json!([{
                    "id":12,"version":"0.1.0","head_revision_id":17,"published_revision_id":null,
                    "revisions":[{"id":17,"version_id":12,"revision_no":1,"parent_revision_id":null,
                        "author_id":1,"state":"draft","metadata":metadata,"changelog":"首次提交","variants":[]}]
                }]);
            }
            "POST /developer/plugins/7/versions/12/revisions" => {
                let version = &mut self.versions[0];
                assert_eq!(version["head_revision_id"], 17);
                assert!(content_type.starts_with("multipart/form-data; boundary="));
                let parts = String::from_utf8_lossy(body);
                for (field, value) in [("revision_id", "17"), ("driver", "sqlite"), ("changelog", "首次提交")] {
                    assert!(parts.contains(&format!("name=\"{field}\"\r\n\r\n{value}\r\n")));
                }
                assert!(parts.contains("name=\"package\"; filename=\"demo-0.1.0.zip\""));
                let zip = fs::read(self.home.path().join("demo/dist/demo-0.1.0.zip"))?;
                assert!(body.windows(zip.len()).any(|chunk| chunk == zip));
                let mut ready = version["revisions"][0].clone();
                ready["id"] = json!(18);
                ready["parent_revision_id"] = json!(17);
                ready["revision_no"] = json!(2);
                ready["state"] = json!("ready");
                if self.fail_validation {
                    ready["state"] = json!("invalid");
                    ready["validation_report"] = json!({
                        "ok":false, "issues":[], "variants":[{"driver":"sqlite","issues":[{"reason":"缺少依赖"}]}]
                    });
                }
                ready["variants"] = json!([{
                    "driver":"sqlite","notes":"","size":zip.len(),"sha256":hex::encode(Sha256::digest(zip))
                }]);
                version["head_revision_id"] = json!(18);
                version["revisions"].as_array_mut().unwrap().insert(0, ready);
            }
            "POST /developer/plugins/7/versions/12/revisions/18/submissions" => {
                let state = &mut self.versions[0]["revisions"][0]["state"];
                assert_eq!(*state, "ready");
                *state = json!("submitted");
            }
            _ => panic!("unexpected mutation {request}"),
        }
        Ok(())
    }
}
