//! Exercise the packaged CLI against local, disposable projects only.
use anyhow::{ensure, Result};
use std::{fs, io::Cursor, path::Path, process::Command};

const CLI: &str = env!("CARGO_BIN_EXE_pear-admin-laravel");

fn cli(cwd: &Path, args: &[&str], success: bool) -> Result<String> {
    let out = Command::new(CLI).current_dir(cwd).args(args).output()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    ensure!(out.status.success() == success, "{args:?}: {stdout}{stderr}");
    Ok(if success { stdout } else { stderr }.into_owned())
}

fn create(root: &Path) -> Result<std::path::PathBuf> {
    cli(root, &["plugin", "init", "lagoon", "--kind", "theme"], true)?;
    Ok(root.join("lagoon"))
}

#[test]
fn universal_theme_package_is_deterministic_and_contains_only_declarations_and_images() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let theme = create(root)?;
    cli(root, &["plugin", "init", "Pear", "--kind", "theme"], false)?;
    assert!(!root.join("Pear").exists());
    assert!(!theme.join("src").exists());
    fs::write(theme.join(".env"), "private")?;
    let package = theme.join("dist/lagoon-0.1.0.zip");
    let build = ["plugin", "build"];
    cli(&theme, &build, true)?;
    let original = fs::read(&package)?;
    let archive = zip::ZipArchive::new(Cursor::new(&original))?;
    let mut files: Vec<_> = archive.file_names().collect();
    files.sort_unstable();
    assert_eq!(files, ["plugin.toml", "preview.png", "theme.json"]);
    cli(&theme, &build, true)?;
    assert_eq!(fs::read(&package)?, original);
    for file in ["code.js", "assets/logo.svg", "layout.css", "Cargo.toml"] {
        let path = theme.join(file);
        fs::write(&path, "unexpected")?;
        cli(&theme, &build, false)?;
        fs::remove_file(&path)?;
    }
    fs::write(
        theme.join("theme.json"),
        r#"{"login":{"image":"https://example.invalid/example.png"}}"#,
    )?;
    cli(&theme, &build, false)?;
    assert_eq!(fs::read(package)?, original);
    Ok(())
}

#[cfg(unix)]
mod unix {
    use super::*;
    use anyhow::Context;
    use serde_json::{json, Value};
    use std::{
        io::{Read, Write},
        net::TcpStream,
        process::Child,
        thread,
        time::{Duration, Instant},
    };

    fn list(root: &Path) -> Result<Value> {
        Ok(serde_json::from_str(&cli(root, &["theme", "list", "--json"], true)?)?)
    }

    #[test]
    fn offline_lifecycle_protects_previous_versions_and_leaves_host_sources_untouched() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let theme = create(root)?;
        let host = root.join("host");
        for dir in ["src", "plugins"] {
            fs::create_dir_all(host.join(dir))?;
        }
        fs::write(host.join("pear-project.json"), r#"{"format":2}"#)?;
        fs::write(host.join("src/lib.rs"), "// host")?;
        fs::write(host.join("plugins/enabled.json"), "[]")?;
        cli(&theme, &["plugin", "build"], true)?;
        let install = ["plugin", "install", "--path", "../lagoon/dist/lagoon-0.1.0.zip"];
        let doctor = ["theme", "doctor"];
        assert!(cli(&host, &install, false)?.contains("尚未接入"));
        cli(&host, &doctor, false)?;
        assert!(!host.join("storage/themes").exists());
        fs::write(host.join("src/theme_store.rs"), "// host theme support")?;
        cli(&host, &doctor, true)?;
        assert!(cli(&host, &["theme", "doctor", "--target", "frontend"], false)?.contains("仅支持后台主题"));
        cli(&host, &["plugin", "install", "wrong-id", "--path", "../lagoon"], false)?;
        assert_eq!(list(&host)?["items"].as_array().unwrap().len(), 1);
        cli(&host, &install, true)?;
        assert_eq!(list(&host)?["active"]["id"], "pear");
        cli(&host, &["theme", "use", "lagoon", "--version", "0.1.0"], true)?;
        let state = list(&host)?;
        assert_eq!(state["active"]["id"], "lagoon");
        assert_eq!(state["previous"]["id"], "pear");
        let digest = state["items"][1]["digest"].as_str().context("missing digest")?;
        let preview = host
            .join("storage/themes/lagoon/0.1.0")
            .join(digest)
            .join("preview.png");
        fs::write(&preview, b"corrupt")?;
        cli(&host, &doctor, false)?;
        assert!(list(&host)?["fault"].is_string());
        cli(&host, &install, true)?;
        cli(&host, &doctor, true)?;
        let manifest = theme.join("plugin.toml");
        let text = fs::read_to_string(&manifest)?.replace("后台主题", "新版主题");
        fs::write(&manifest, &text)?;
        let upgrade = ["plugin", "install", "--path", "../lagoon", "--enable"];
        cli(&host, &upgrade, false)?;
        fs::write(&manifest, text.replace("0.1.0", "0.2.0"))?;
        cli(&host, &upgrade, true)?;
        assert_eq!(list(&host)?["active"]["version"], "0.2.0");
        let uninstall = ["theme", "uninstall", "lagoon"];
        cli(&host, &uninstall, false)?;
        cli(&host, &["theme", "uninstall", "lagoon", "--version", "0.1.0"], false)?;
        cli(&host, &["theme", "rollback"], true)?;
        assert_eq!(list(&host)?["active"]["version"], "0.1.0");
        cli(&host, &["theme", "uninstall", "lagoon", "--version", "0.2.0"], true)?;
        cli(&host, &uninstall, false)?;
        cli(&host, &["theme", "reset"], true)?;
        assert_eq!(list(&host)?["active"]["id"], "pear");
        cli(&host, &uninstall, false)?;
        cli(&host, &["theme", "forget-rollback"], false)?;
        cli(&host, &["theme", "forget-rollback", "--yes"], true)?;
        assert!(list(&host)?["previous"].is_null());
        cli(&host, &["theme", "use", "lagoon"], true)?;
        cli(&host, &["theme", "rollback"], true)?;
        cli(&host, &["theme", "uninstall", "lagoon", "--purge"], false)?;
        cli(&host, &["theme", "uninstall", "lagoon", "--purge", "--yes"], true)?;
        assert_eq!(list(&host)?["items"].as_array().unwrap().len(), 1);
        assert!(!preview.exists());
        assert_eq!(fs::read_to_string(host.join("src/lib.rs"))?, "// host");
        assert_eq!(fs::read_to_string(host.join("plugins/enabled.json"))?, "[]");
        assert!(!host.join("plugins/lagoon").exists());
        Ok(())
    }

    #[test]
    fn resetting_frontend_or_site_clears_pear_overrides_but_legacy_reset_recalls_admin_settings() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let host = tmp.path();
        fs::create_dir_all(host.join("src"))?;
        fs::write(host.join("pear-project.json"), r#"{"format":2}"#)?;
        fs::write(host.join("src/lib.rs"), "// host")?;
        fs::write(host.join("src/theme_store.rs"), include_str!("../cargo/theme_store.rs"))?;
        let settings = json!({"admin":{"radius": 9}, "frontend":{"homepage":"compact"}});
        let store = theme_store::Store::new(host);
        store.apply_to("both", "pear", None, Some(settings.clone()), None, "web")?;
        cli(host, &["theme", "reset"], true)?;
        let legacy = list(host)?;
        assert_eq!(legacy["active"]["settings"], settings["admin"]);
        assert_eq!(legacy["frontend"]["enabled"], true);
        cli(host, &["theme", "reset", "--target", "frontend"], true)?;
        let front = list(host)?;
        assert_eq!(front["active"], legacy["active"]);
        assert_eq!(front["frontend"]["enabled"], false);
        assert_eq!(front["frontend"]["active"]["settings"], json!({}));
        assert_eq!(front["items"][0]["frontendSettings"], json!({}));
        cli(host, &["theme", "rollback", "--target", "frontend"], true)?;
        assert_eq!(list(host)?["frontend"]["enabled"], true);
        cli(host, &["theme", "reset", "--target", "both"], true)?;
        let both = list(host)?;
        assert_eq!(both["active"]["settings"], json!({}));
        assert_eq!(both["frontend"]["active"]["settings"], json!({}));
        assert_eq!(both["frontend"]["enabled"], false);
        assert_eq!(both["items"][0]["settings"], json!({}));
        assert_eq!(both["items"][0]["frontendSettings"], json!({}));
        cli(host, &["theme", "use", "pear", "--target", "frontend"], true)?;
        assert_eq!(list(host)?["frontend"]["enabled"], true);
        cli(host, &["theme", "reset", "--target", "frontend"], true)?;
        assert_eq!(list(host)?["frontend"]["enabled"], false);
        assert_eq!(store.snapshot_for("frontend")?["enabled"], false);
        Ok(())
    }

    #[test]
    fn frontend_and_whole_site_share_packages_but_keep_selections_independent() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let host = root.join("host");
        fs::create_dir_all(host.join("src"))?;
        fs::write(host.join("pear-project.json"), r#"{"format":2}"#)?;
        fs::write(host.join("src/lib.rs"), "// host")?;
        fs::write(host.join("src/theme_store.rs"), include_str!("../cargo/theme_store.rs"))?;
        cli(root, &["plugin", "init", "ordinary", "--target", "frontend"], false)?;
        assert!(!root.join("ordinary").exists());
        for (id, target) in [("sky", "frontend"), ("ocean", "both")] {
            cli(
                root,
                &["plugin", "init", id, "--kind", "theme", "--target", target],
                true,
            )?;
            let path = root.join(id);
            cli(&path, &["plugin", "build"], true)?;
            let file = path.join(format!("dist/{id}-0.1.0.zip"));
            let pkg = theme_package::parse(&fs::read(&file)?)?;
            assert_eq!(pkg.target, target);
            assert_eq!(pkg.theme["frontend"]["layout"]["homepage"], "hero");
            assert_eq!(pkg.theme["login"].is_object(), target == "both");
            cli(&host, &["plugin", "install", "--path", file.to_str().unwrap()], true)?;
        }
        cli(&host, &["theme", "use", "sky"], false)?;
        cli(&host, &["theme", "use", "sky", "--target", "both"], false)?;
        assert_eq!(list(&host)?["active"]["id"], "pear");
        cli(&host, &["theme", "use", "sky", "--target", "frontend"], true)?;
        let front: Value =
            serde_json::from_str(&cli(&host, &["theme", "list", "--target", "frontend", "--json"], true)?)?;
        assert_eq!(front["active"]["id"], "sky");
        assert_eq!(list(&host)?["active"]["id"], "pear");
        cli(&host, &["theme", "use", "ocean", "--target", "both"], true)?;
        let site = list(&host)?;
        assert_eq!(site["active"]["id"], "ocean");
        assert_eq!(site["frontend"]["active"]["id"], "ocean");
        assert_eq!(site["frontend"]["previous"]["id"], "sky");
        assert_eq!(site["revision"].as_u64(), front["revision"].as_u64().map(|n| n + 1));
        cli(&host, &["theme", "doctor", "--target", "both"], true)?;
        cli(&host, &["theme", "rollback", "--target", "frontend"], true)?;
        assert_eq!(list(&host)?["active"]["id"], "ocean");
        assert_eq!(list(&host)?["frontend"]["active"]["id"], "sky");
        cli(&host, &["theme", "reset", "--target", "both"], true)?;
        cli(&host, &["theme", "uninstall", "sky"], false)?;
        cli(
            &host,
            &["theme", "forget-rollback", "--target", "frontend", "--yes"],
            true,
        )?;
        cli(&host, &["theme", "uninstall", "sky"], true)?;
        cli(&host, &["theme", "rollback"], true)?;
        assert_eq!(list(&host)?["active"]["id"], "ocean");
        assert_eq!(list(&host)?["frontend"]["active"]["id"], "pear");
        Ok(())
    }

    struct Server(Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn request(addr: &str, path: &str, host: &str, status: u16) -> Result<Vec<u8>> {
        let mut s = TcpStream::connect(addr)?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")?;
        let mut out = Vec::new();
        s.read_to_end(&mut out)?;
        let end = out.windows(4).position(|w| w == b"\r\n\r\n").context("no response")?;
        let headers = std::str::from_utf8(&out[..end])?;
        ensure!(headers.starts_with(&format!("HTTP/1.1 {status} ")), "{headers}");
        ensure!(headers.contains("frame-ancestors 'none'"));
        Ok(out[end + 4..].to_owned())
    }

    fn wait<T>(mut poll: impl FnMut() -> Result<Option<T>>) -> Result<T> {
        let start = Instant::now();
        loop {
            if let Some(v) = poll()? {
                return Ok(v);
            }
            ensure!(start.elapsed() < Duration::from_secs(10), "timeout");
            thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn watch_only_serves_validated_theme_data_and_recovers_after_edits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let theme = create(tmp.path())?;
        let log = tmp.path().join("preview.log");
        let mut server = Server(
            Command::new(CLI)
                .current_dir(&theme)
                .args(["plugin", "dev", "--watch", "--no-open"])
                .stdout(fs::File::create(&log)?)
                .spawn()?,
        );
        let url = wait(|| {
            ensure!(server.0.try_wait()?.is_none(), "preview exited");
            Ok(fs::read_to_string(&log)?
                .lines()
                .find_map(|line| line.strip_prefix("http://127.0.0.1:").map(|_| line.to_owned())))
        })?;
        let (addr, prefix) = url["http://".len()..].split_once('/').context("preview URL")?;
        let get = |name: &str| request(addr, &format!("{prefix}{name}"), addr, 200);
        assert!(String::from_utf8(get("")?)?.contains("preview.js"));
        assert!(String::from_utf8(get("preview.js")?)?.contains("PearThemePreview"));
        assert!(String::from_utf8(get("client.js")?)?.contains("PearThemePreview.render"));
        request(addr, &format!("{prefix}state.json"), "wrong.invalid", 404)?;
        request(addr, "state.json", addr, 404)?;
        request(addr, &format!("{prefix}plugin.toml"), addr, 404)?;
        let state = || -> Result<Value> { Ok(serde_json::from_slice(&get("state.json")?)?) };
        let first = state()?;
        assert_eq!(first["watch"], true);
        let path = theme.join("theme.json");
        fs::write(&path, "{")?;
        let warning = wait(|| {
            let v = state()?;
            Ok(v["error"].is_string().then_some(v))
        })?;
        assert_eq!(warning["theme"], first["theme"]);
        assert_eq!(warning["revision"], first["revision"]);
        let mut next = first["theme"].clone();
        next["layout"]["radius"] = json!(13);
        next["login"]["image"] = json!("assets/cover.png");
        fs::copy(theme.join("preview.png"), theme.join("assets/cover.png"))?;
        fs::write(path, serde_json::to_vec(&next)?)?;
        let valid = wait(|| {
            let v = state()?;
            Ok((v["theme"] == next).then_some(v))
        })?;
        assert!(valid["error"].is_null());
        assert_ne!(valid["revision"], first["revision"]);
        let image = valid["image"].as_str().context("login URL")?.trim_start_matches('/');
        assert!(request(addr, image, addr, 200)?.starts_with(b"\x89PNG"));
        assert!(!theme.join(".pear-dev").exists());
        Ok(())
    }
}

#[path = "../cargo/theme_catalog.rs"]
mod theme_catalog;
#[path = "../cargo/theme_package.rs"]
mod theme_package;
#[cfg(unix)]
#[path = "../cargo/theme_store.rs"]
pub mod theme_store;

#[test]
fn market_catalog_pins_paths_version_size_digest_and_manifest_before_install() -> Result<()> {
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };

    for address in [
        "http://example.org/marketplace/",
        "http://127.0.0.1@elsewhere/marketplace/",
        "https://example.org/marketplace/../other",
        "https://example.org/marketplace/%2f",
        "https://example.org/marketplace/?private=true",
        "https://example.org/marketplace/#fragment",
    ] {
        assert!(theme_catalog::list(address).is_err());
    }
    let tmp = tempfile::tempdir()?;
    let theme = create(tmp.path())?;
    cli(&theme, &["plugin", "build"], true)?;
    let bytes = fs::read(theme.join("dist/lagoon-0.1.0.zip"))?;
    let pkg = theme_package::parse(&bytes)?;
    assert!(pkg.preview.starts_with(b"\x89PNG") && pkg.login.is_none());
    assert_eq!(pkg.theme["layout"]["navigation"], "side-light");
    let digest = hex::encode(Sha256::digest(&bytes));
    let file = format!("themes/lagoon-{digest}.zip");
    let preview = format!("themes/lagoon-{digest}.png");
    let entry = json!({
        "api":1,"id":pkg.id,"name":pkg.name,"description":pkg.description,"author":pkg.author,
        "version":pkg.version,"file":file,"preview":preview,"sha256":digest,"size":bytes.len()
    });
    let legacy = json!({"format":1,"themes":[entry]});
    let mut catalog = json!({"format":2,"themes":[entry]});
    catalog["themes"][0]["target"] = json!("admin");
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}/marketplace/", listener.local_addr()?);
    let mut replies = Vec::new();
    let mut reply = |file: &str, data: Vec<u8>| replies.push((file.to_owned(), data));
    reply("themes-v2.json", Vec::new());
    reply("themes.json", serde_json::to_vec(&legacy)?);
    for _ in 0..4 {
        reply("themes-v2.json", serde_json::to_vec(&catalog)?);
    }
    for (field, value) in [
        ("api", json!(2)),
        ("target", json!("mobile")),
        ("file", json!("../outside.zip")),
        ("preview", json!("https://example.org/preview.png")),
        ("size", json!(8 * 1024 * 1024 + 1)),
    ] {
        let mut bad = catalog.clone();
        bad["themes"][0][field] = value;
        reply("themes-v2.json", serde_json::to_vec(&bad)?);
    }
    reply("themes-v2.json", serde_json::to_vec(&legacy)?);
    reply("themes-v2.json", serde_json::to_vec(&catalog)?);
    reply("themes-v2.json", serde_json::to_vec(&catalog)?);
    reply(&file, vec![0; bytes.len()]);
    for (field, value) in [("name", "mismatched"), ("target", "both")] {
        let mut wrong = catalog.clone();
        wrong["themes"][0][field] = json!(value);
        reply("themes-v2.json", serde_json::to_vec(&wrong)?);
        reply(&file, bytes.clone());
    }
    reply("themes-v2.json", serde_json::to_vec(&catalog)?);
    reply(&file, bytes.clone());
    reply("themes-v2.json", b"redirect".to_vec());

    let server = thread::spawn(move || -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(20);
        for (path, body) in replies {
            let mut conn = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            // Accepted sockets inherit O_NONBLOCK on macOS.
            conn.set_nonblocking(false)?;
            conn.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut request = BufReader::new(&conn).lines();
            let url = request.next().unwrap()?;
            assert_eq!(url, format!("GET /marketplace/{path} HTTP/1.1"));
            for line in request {
                if line?.is_empty() {
                    break;
                }
            }
            if body.is_empty() {
                write!(
                    conn,
                    "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                )?;
            } else if body == b"redirect" {
                write!(
                    conn,
                    "HTTP/1.1 302 Found\r\nLocation: /unexpected\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                )?;
            } else {
                write!(
                    conn,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )?;
                conn.write_all(&body)?;
            }
        }
        Ok(())
    });

    for suffix in ["index.html", "catalog.json", "themes.json", "themes-v2.json", ""] {
        let value = theme_catalog::list(&format!("{base}{suffix}"))?;
        assert_eq!(value["themes"][0]["preview"], format!("{base}{preview}"));
        assert_eq!(value["themes"][0]["target"], "admin");
    }
    for _ in 0..6 {
        assert!(theme_catalog::list(&base).is_err());
    }
    let get = |version: &str| theme_catalog::download(&base, "lagoon", version, &digest);
    assert!(get("0.1.1").unwrap_err().to_string().contains("已变更"));
    assert!(get("0.1.0").unwrap_err().to_string().contains("SHA-256"));
    for _ in 0..2 {
        assert!(get("0.1.0").unwrap_err().to_string().contains("内容与市场目录不一致"));
    }
    assert_eq!(get("0.1.0")?, bytes);
    assert!(theme_catalog::list(&base).is_err());
    server.join().unwrap()?;
    Ok(())
}
