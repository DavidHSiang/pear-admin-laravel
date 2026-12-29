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
const DOWNLOAD: &[&str] = &["plugin", "download", "demo", "--driver", "sqlite"];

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
fn rejected_short_session_is_retried_with_only_the_remember_cookie() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.requests.clear();
    market.reject_short_session = true;
    market.cli("demo", PUBLISH, true)?;
    assert_eq!(&market.requests[..2], ["GET /developer", "GET /developer"]);
    assert!(!market.requests.iter().any(|request| request.ends_with(" /login")));
    assert_eq!(
        market
            .requests
            .iter()
            .filter(|req| *req == "POST /developer/plugins")
            .count(),
        1
    );
    market.requests.clear();
    market.cli(".", &["login"], true)?;
    assert_eq!(market.requests, ["GET /developer"]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn developer_credentials_cannot_be_sent_to_a_different_market() -> Result<()> {
    let mut market = Market::new()?;
    let log = market.cli(".", &["login", "--credentials-file", "/nonexistent"], false)?;
    assert!(log.contains("仅用于 Pear 官网"));
    assert!(market.requests.is_empty());
    Ok(())
}

#[test]
fn login_distinguishes_expired_sessions_from_market_outages() -> Result<()> {
    for (response, message) in [
        (
            "302 Found\r\nLocation: /login\r\nSet-Cookie: remember_web=; Max-Age=0",
            "登录",
        ),
        (
            "401 Unauthorized\r\nSet-Cookie: remember_web=removed; Max-Age=0",
            "登录",
        ),
        ("419 Authentication Timeout", "HTTP 419"),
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
    market.redirect = Some("302 Found\r\nLocation: /login\r\nSet-Cookie: remember_web=; Max-Age=0");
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

#[test]
fn restricted_publish_needs_server_support_before_creating_or_uploading() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    for version in [None, Some(2)] {
        market.access_version = version;
        for flags in [&["--access", "private"][..], &["--access", "paid", "--price", "19.90"]] {
            market.requests.clear();
            let log = market.cli("demo", &[PUBLISH, flags].concat(), false)?;
            assert!(log.contains("未声明支持"));
            assert_eq!(market.requests, ["GET /developer"]);
            assert!(!market.home.path().join("demo/dist").exists());
        }
    }
    market.requests.clear();
    market.access_version = Some(1);
    market.can_publish_private = Some(json!(true));
    market.discard_access = true;
    let log = market.cli("demo", &[PUBLISH, &["--access", "private"]].concat(), false)?;
    assert!(log.contains("访问类型或价格"));
    assert_eq!(
        market.requests,
        ["GET /developer", "POST /developer/plugins", "GET /developer/plugins/7"]
    );
    Ok(())
}

#[test]
fn private_publication_checks_the_current_official_grant_before_packaging() -> Result<()> {
    let mut market = Market::new()?;
    market.access_version = Some(1);
    market.can_publish_paid = Some(true);
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    let private = [PUBLISH, &["--access", "private"]].concat();
    for (role, grant) in [
        (json!("developer"), None),
        (json!("reviewer"), None),
        (json!("operator"), None),
        (Value::Null, None),
        (json!("official"), Some(json!(false))),
        (json!("official"), Some(Value::Null)),
        (json!("official"), Some(json!("true"))),
    ] {
        market.user["role"] = role;
        market.can_publish_private = grant;
        market.requests.clear();
        assert!(market
            .cli("demo", &private, false)?
            .contains("仅官方账号可发布私有插件"));
        assert_eq!(market.requests, ["GET /developer"]);
        assert!(!market.home.path().join("demo/dist").exists());
    }

    // Original v1 markets identify an official account by role alone.
    market.can_publish_private = None;
    market.can_publish_paid = Some(false);
    market.user["role"] = json!("official");
    market.cli("demo", &private, true)?;
    let archive = market.home.path().join("demo/dist/demo-0.1.0.zip");
    fs::write(&archive, b"keep")?;
    market.can_publish_private = Some(json!(false));
    for args in [PUBLISH, &[PUBLISH, &["--access", "free"]].concat()] {
        market.requests.clear();
        assert!(market.cli("demo", args, false)?.contains("仅官方账号可发布私有插件"));
        assert_eq!(market.requests, ["GET /developer"]);
        assert_eq!(fs::read(&archive)?, b"keep");
    }
    Ok(())
}

#[test]
fn private_permission_is_checked_again_on_the_plugin_detail_before_upload() -> Result<()> {
    let mut market = Market::new()?;
    market.access_version = Some(1);
    market.can_publish_private = Some(json!(true));
    market.detail_private = Some(false);
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.requests.clear();
    let args = [PUBLISH, &["--access", "private"]].concat();
    assert!(market.cli("demo", &args, false)?.contains("仅官方账号可发布私有插件"));
    assert_eq!(
        market.requests,
        ["GET /developer", "POST /developer/plugins", "GET /developer/plugins/7"]
    );
    market.requests.clear();
    assert!(market.cli("demo", PUBLISH, false)?.contains("仅官方账号可发布私有插件"));
    assert_eq!(market.requests, ["GET /developer", "GET /developer/plugins/7"]);
    market.detail_private = Some(true);
    market.discard_access = true;
    market.requests.clear();
    assert!(market.cli("demo", PUBLISH, false)?.contains("访问类型不一致"));
    assert_eq!(market.requests, ["GET /developer", "GET /developer/plugins/7"]);
    market.discard_access = false;
    market.cli("demo", PUBLISH, true)?;
    assert_eq!(market.versions[0]["revisions"][0]["state"], "published");
    Ok(())
}

#[test]
fn paid_plugins_require_official_permission_even_when_republishing_without_flags() -> Result<()> {
    let mut market = Market::new()?;
    market.access_version = Some(1);
    market.can_publish_private = Some(json!(true));
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    market.requests.clear();
    let paid = [PUBLISH, &["--access", "paid", "--price", "19.90"]].concat();
    assert!(market.cli("demo", &paid, false)?.contains("仅官方账号可发布付费插件"));
    assert_eq!(market.requests, ["GET /developer"]);
    assert!(!market.home.path().join("demo/dist").exists());
    market.can_publish_paid = Some(true);
    market.cli("demo", &paid, true)?;
    market.can_publish_paid = Some(false);
    market.requests.clear();
    assert!(market.cli("demo", PUBLISH, false)?.contains("仅官方账号可发布付费插件"));
    assert_eq!(market.requests, ["GET /developer"]);
    Ok(())
}

#[test]
fn access_and_price_only_apply_at_creation_and_are_checked_on_republish() -> Result<()> {
    for (flags, access, price) in [
        (&[][..], "free", 0),
        (&["--access", "private"], "private", 0),
        (&["--access", "paid", "--price", "19.90"], "paid", 1990),
    ] {
        let mut market = Market::new()?;
        market.access_version = Some(1);
        market.can_publish_private = Some(json!(access == "private"));
        market.can_publish_paid = Some(true);
        market.cli(".", LOGIN, true)?;
        market.cli(".", &["plugin", "init", "demo"], true)?;
        let log = market.cli("demo", &[PUBLISH, flags].concat(), true)?;
        assert_eq!(market.profile["access"], access);
        assert_eq!(market.profile["price_cents"], price);
        if access == "private" {
            assert!(log.contains("已存入个人插件库，仅本人可见"));
            assert_eq!(market.versions[0]["revisions"][0]["state"], "published");
        } else {
            assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");
        }
        market.requests.clear();
        assert!(market.cli("demo", PUBLISH, true)?.contains("未重复提交"));
        assert_eq!(market.requests, ["GET /developer", "GET /developer/plugins/7"]);
        market.requests.clear();
        let mismatch = [PUBLISH, &["--access", "paid", "--price", "19.99"]].concat();
        assert!(market.cli("demo", &mismatch, false)?.contains("访问类型或价格"));
        assert_eq!(market.requests, ["GET /developer", "GET /developer/plugins/7"]);
    }
    Ok(())
}

#[test]
fn invalid_prices_are_rejected_before_any_market_request() -> Result<()> {
    let mut market = Market::new()?;
    market.cli(".", &["plugin", "init", "demo"], true)?;
    for flags in [
        &["--access", "paid"][..],
        &["--price", "1.00"],
        &["--access", "free", "--price", "1.00"],
        &["--access", "private", "--price", "1.00"],
    ] {
        assert!(market
            .cli("demo", &[PUBLISH, flags].concat(), false)?
            .contains("--price"));
    }
    for price in [
        "0",
        "0.00",
        "1.101",
        "1e3",
        "1.",
        "+2",
        "1000000",
        "18446744073709551616",
    ] {
        let args = [PUBLISH, &["--access", "paid", "--price", price]].concat();
        assert!(market.cli("demo", &args, false)?.contains("0.01"));
    }
    assert!(market.requests.is_empty());
    Ok(())
}

#[test]
fn library_visibility_is_independent_of_private_publishing_rights() -> Result<()> {
    let mut market = Market::with_library()?;
    market.user["show_library"] = json!(false);
    assert!(market.cli(".", DOWNLOAD, false)?.contains("当前账号没有个人插件库"));
    assert_eq!(market.requests, ["GET /developer"]);
    market.user["show_library"] = json!(true);
    market.can_publish_private = Some(json!(false));
    market.can_publish_paid = Some(false);
    market.library["props"]["plugins"][0]["access"] = json!("paid");
    market.cli(".", DOWNLOAD, true)?;
    assert_eq!(
        fs::read(market.home.path().join("demo-0.1.0-sqlite.zip"))?,
        market.package
    );
    Ok(())
}

#[test]
fn library_download_uses_the_saved_session_and_never_overwrites_a_file() -> Result<()> {
    let mut market = Market::with_library()?;
    let args = [DOWNLOAD, &["--output-dir", "downloads"]].concat();
    market.cli(".", &args, true)?;
    assert_eq!(
        market.requests,
        [
            "GET /developer",
            "GET /developer/library",
            "GET /developer/library/18/sqlite"
        ]
    );
    let path = market.home.path().join("downloads/demo-0.1.0-sqlite.zip");
    assert_eq!(fs::read(&path)?, market.package);
    #[cfg(unix)]
    assert_eq!(path.metadata()?.permissions().mode() & 0o077, 0);
    fs::write(&path, b"keep")?;
    market.requests.clear();
    assert!(market.cli(".", &args, false)?.contains("已存在"));
    assert_eq!(market.requests, ["GET /developer", "GET /developer/library"]);
    assert_eq!(fs::read(&path)?, b"keep");
    Ok(())
}

#[test]
fn library_download_requires_a_matching_account_grant_driver_and_safe_version() -> Result<()> {
    let mut market = Market::with_library()?;
    market.cli(".", &["plugin", "download", "../demo"], false)?;
    assert!(market.requests.is_empty());
    let original = market.library.clone();
    for (field, value) in [
        ("/component", json!("Developer/Workspace")),
        ("/props/user/id", json!(2)),
        ("/props/plugins/0/version", json!("../moved")),
        ("/props/plugins/0/downloads/0/driver", json!("mysql")),
        ("/props/plugins/0/downloads/0/size", json!(64 * 1024 * 1024 + 1)),
        ("/props/plugins", json!([])),
    ] {
        market.library = original.clone();
        *market.library.pointer_mut(field).unwrap() = value;
        market.requests.clear();
        market.cli(".", DOWNLOAD, false)?;
        assert_eq!(market.requests, ["GET /developer", "GET /developer/library"]);
    }
    Ok(())
}

#[test]
fn rejected_redirected_or_corrupt_downloads_leave_no_files() -> Result<()> {
    let mut market = Market::with_library()?;
    let args = [DOWNLOAD, &["--output-dir", "rejected"]].concat();
    for response in [
        "403 Forbidden",
        "302 Found\r\nLocation: /developer",
        "302 Found\r\nLocation: https://example.invalid/archive",
    ] {
        market.download_response = response;
        market.requests.clear();
        market.cli(".", &args, false)?;
        assert_eq!(market.requests.len(), 3);
    }
    market.download_response = "200 OK";
    market.package[0] ^= 1;
    assert!(market.cli(".", &args, false)?.contains("SHA-256"));
    market.package.pop();
    assert!(market.cli(".", &args, false)?.contains("大小"));
    assert!(!market.home.path().join("rejected").exists());
    Ok(())
}

#[test]
fn theme_publish_requires_theme_api_and_uses_one_database_independent_artifact() -> Result<()> {
    let publish = &["plugin", "publish", "--changelog", "首次提交"];
    let mut market = Market::new()?;
    market.cli(".", LOGIN, true)?;
    market.cli(".", &["plugin", "init", "demo", "--kind", "theme"], true)?;
    market.requests.clear();
    assert!(market.cli("demo", PUBLISH, false)?.contains("--driver"));
    assert!(market.requests.is_empty());
    assert!(market.cli("demo", publish, false)?.contains("主题 API"));
    market.theme_api = Some(1);
    market.access_version = Some(1);
    for args in [&["--access", "private"][..], &["--access", "paid", "--price", "18.00"]] {
        let args = [publish.as_slice(), args].concat();
        assert!(market.cli("demo", &args, false)?.contains("官方账号"));
    }
    assert!(market.requests.iter().all(|s| s == "GET /developer"));
    assert!(market.cli("demo", publish, true)?.contains("已提交审核"));
    assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");
    assert_eq!(market.versions[0]["revisions"][0]["variants"][0]["driver"], "universal");
    market.requests.clear();
    assert!(market.cli("demo", publish, true)?.contains("未重复提交"));
    market.profile["kind"] = json!("plugin");
    market.cli("demo", publish, false)?;
    assert!(market.requests.iter().all(|s| s.starts_with("GET ")));
    Ok(())
}

#[test]
fn old_market_must_not_create_a_frontend_or_site_listing() -> Result<()> {
    for target in ["frontend", "both"] {
        let mut market = Market::new()?;
        market.theme_api = Some(1);
        market.cli(".", LOGIN, true)?;
        market.cli(
            ".",
            &["plugin", "init", "demo", "--kind", "theme", "--target", target],
            true,
        )?;
        market.requests.clear();
        assert!(market.cli("demo", &["plugin", "publish"], false)?.contains(target));
        assert_eq!(market.requests, ["GET /developer"]);
    }
    Ok(())
}

#[test]
fn official_theme_access_and_verified_personal_library_download() -> Result<()> {
    for access in ["paid", "private"] {
        let mut market = Market::new()?;
        market.theme_api = Some(1);
        market.access_version = Some(1);
        market.user["role"] = json!("official");
        market.can_publish_private = Some(json!(true));
        market.can_publish_paid = Some(true);
        market.cli(".", LOGIN, true)?;
        market.cli(".", &["plugin", "init", "demo", "--kind", "theme"], true)?;
        let mut args = vec!["plugin", "publish", "--changelog", "首次提交", "--access", access];
        if access == "paid" {
            args.extend(["--price", "18.00"]);
        }
        market.cli("demo", &args, true)?;
        assert_eq!(market.profile["access"], access);
        if access == "paid" {
            assert_eq!(market.profile["price_cents"], 1800);
            assert_eq!(market.versions[0]["revisions"][0]["state"], "submitted");
            continue;
        }
        assert_eq!(market.versions[0]["revisions"][0]["state"], "published");
        assert!(market.cli("demo", &args, true)?.contains("未重复提交"));
        market.package = fs::read(market.home.path().join("demo/dist/demo-0.1.0.zip"))?;
        market.library = json!({
            "component":"Developer/Library",
            "props":{"user":{"id":1,"email":"user@example.org"},"plugins":[{
                "plugin_key":"demo", "kind":"theme","version":"0.2.0","revision_id":18,
                "downloads":market.versions[0]["revisions"][0]["variants"]
            }]}
        });
        let download = &["plugin", "download", "demo"];
        assert!(market.cli(".", DOWNLOAD, false)?.contains("--driver"));
        assert!(market.cli(".", download, false)?.contains("版本不匹配"));
        assert!(!market.home.path().join("demo-0.2.0.zip").exists());
        market.library["props"]["plugins"][0]["version"] = json!("0.1.0");
        market.library["props"]["plugins"][0]["target"] = json!("both");
        assert!(market.cli(".", download, false)?.contains("范围与个人库不一致"));
        assert!(!market.home.path().join("demo-0.1.0.zip").exists());
        market.library["props"]["plugins"][0]["target"] = json!("admin");
        market.cli(".", download, true)?;
        assert!(market
            .requests
            .iter()
            .any(|r| r == "GET /developer/library/18/universal"));
        assert_eq!(fs::read(market.home.path().join("demo-0.1.0.zip"))?, market.package);
    }
    Ok(())
}

struct Market {
    listener: TcpListener,
    home: TempDir,
    profile: Value,
    user: Value,
    access_version: Option<u64>,
    theme_api: Option<u64>,
    can_publish_private: Option<Value>,
    detail_private: Option<bool>,
    can_publish_paid: Option<bool>,
    discard_access: bool,
    library: Value,
    package: Vec<u8>,
    download_response: &'static str,
    versions: Value,
    fail_validation: bool,
    expire_session: bool,
    reject_short_session: bool,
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
            user: json!({"id":1,"email":"user@example.org","name":"Test","role":"developer"}),
            access_version: None,
            theme_api: None,
            can_publish_private: None,
            detail_private: None,
            can_publish_paid: None,
            discard_access: false,
            library: Value::Null,
            package: Vec::new(),
            download_response: "200 OK\r\nContent-Type: application/zip",
            versions: json!([]),
            fail_validation: false,
            expire_session: false,
            reject_short_session: false,
            restore_session: false,
            redirect: None,
            requests: Vec::new(),
        })
    }

    fn config(&self) -> std::path::PathBuf {
        self.home.path().join(".config/pear-admin-laravel")
    }

    fn with_library() -> Result<Self> {
        let mut market = Self::new()?;
        market.cli(".", LOGIN, true)?;
        market.cli(".", &["plugin", "init", "demo"], true)?;
        market.cli("demo", &["plugin", "build"], true)?;
        market.package = fs::read(market.home.path().join("demo/dist/demo-0.1.0.zip"))?;
        market.library = json!({
            "component": "Developer/Library",
            "props": {
                "user": {"id":1, "email":"user@example.org"},
                "plugins": [{
                    "plugin_key":"demo", "version":"0.1.0", "revision_id":18,
                    "downloads":[{
                        "driver":"sqlite", "size":market.package.len(),
                        "sha256":hex::encode(Sha256::digest(&market.package))
                    }]
                }]
            }
        });
        market.requests.clear();
        Ok(market)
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
        let mut data = Vec::new();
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
            "GET /developer" if std::mem::take(&mut self.reject_short_session) => {
                self.restore_session = true;
                "302 Found\r\nLocation: /login"
            }
            "GET /developer" if self.redirect.is_some() => self.redirect.unwrap(),
            "GET /developer/library" => {
                assert_eq!(headers["x-inertia"], "true");
                data = serde_json::to_vec(&self.library)?;
                "200 OK\r\nX-Inertia: true\r\nContent-Type: application/json"
            }
            "GET /developer/library/18/sqlite" | "GET /developer/library/18/universal" => {
                assert_eq!(headers["accept"], "application/zip");
                assert!(!headers.contains_key("x-inertia"));
                data = self.package.clone();
                self.download_response
            }
            "GET /developer" | "GET /developer/plugins/7" => {
                assert_eq!(headers["x-inertia"], "true");
                let detail = request.ends_with("/7");
                let plugins: Vec<_> = self.profile.as_object().into_iter().collect();
                let mut page = json!({
                    "component":"Developer/Workspace", "props":{
                        "user":self.user,
                        "plugins":plugins, "plugin":detail.then_some(&self.profile),
                        "versions":if detail { self.versions.clone() } else { json!([]) }
                    }
                });
                if let Some(version) = self.access_version {
                    page["props"]["access_version"] = json!(version);
                }
                if let Some(api) = self.theme_api {
                    page["props"]["theme_api"] = json!(api);
                }
                if let Some(allowed) = &self.can_publish_private {
                    page["props"]["can_publish_private"] = allowed.clone();
                }
                if detail {
                    if let Some(allowed) = self.detail_private {
                        page["props"]["can_publish_private"] = json!(allowed);
                    }
                    if self.discard_access {
                        let plugin = page["props"]["plugin"].as_object_mut().unwrap();
                        plugin.remove("access");
                        plugin.remove("price_cents");
                    }
                }
                if let Some(allowed) = self.can_publish_paid {
                    page["props"]["can_publish_paid"] = json!(allowed);
                }
                data = serde_json::to_vec(&page)?;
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
            "HTTP/1.1 {response}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            data.len()
        )?;
        stream.write_all(&data)?;
        Ok(())
    }

    fn change(&mut self, request: &str, content_type: &str, body: &[u8]) -> Result<()> {
        match request {
            "POST /developer/plugins" => {
                assert!(self.profile.is_null());
                self.profile = serde_json::from_slice(body)?;
                let mut profile = self.profile.clone();
                if self.access_version == Some(1) {
                    profile.as_object_mut().unwrap().remove("access").unwrap();
                    profile.as_object_mut().unwrap().remove("price_cents").unwrap();
                }
                let expected = if self.theme_api.is_some() {
                    json!({
                        "plugin_key":"demo","kind":"theme","name":"demo","category":"extension","description":"demo 后台主题",
                        "required":[],"optional":[],"default_enabled":false
                    })
                } else {
                    json!({
                        "plugin_key":"demo","name":"demo","category":"business","description":"demo 示例页面",
                        "required":[],"optional":[],"default_enabled":true
                    })
                };
                assert_eq!(profile, expected);
                self.profile["id"] = json!(7);
            }
            "POST /developer/plugins/7/versions" => {
                assert_eq!(self.versions, json!([]));
                assert_eq!(
                    serde_json::from_slice::<Value>(body)?,
                    json!({"version":"0.1.0","changelog":"首次提交"})
                );
                let mut metadata = self.profile.clone();
                metadata.as_object_mut().unwrap().remove("access");
                metadata.as_object_mut().unwrap().remove("price_cents");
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
                let driver = if self.profile["kind"] == "theme" {
                    "universal"
                } else {
                    "sqlite"
                };
                for (field, value) in [("revision_id", "17"), ("driver", driver), ("changelog", "首次提交")] {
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
                        "ok":false, "issues":[], "variants":[{"driver":driver,"issues":[{"reason":"缺少依赖"}]}]
                    });
                }
                ready["variants"] = json!([{
                    "driver":driver,"notes":"","size":zip.len(),"sha256":hex::encode(Sha256::digest(zip))
                }]);
                version["head_revision_id"] = json!(18);
                version["revisions"].as_array_mut().unwrap().insert(0, ready);
            }
            "POST /developer/plugins/7/versions/12/revisions/18/submissions" => {
                let state = &mut self.versions[0]["revisions"][0]["state"];
                assert_eq!(*state, "ready");
                if self.profile["access"] == "private" {
                    *state = json!("published");
                    self.versions[0]["published_revision_id"] = json!(18);
                } else {
                    *state = json!("submitted");
                }
            }
            _ => panic!("unexpected mutation {request}"),
        }
        Ok(())
    }
}
