use anyhow::{ensure, Context, Result};
use std::fs::File;
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::{http::Uri, Agent};

pub(super) enum Source {
    Local(PathBuf),
    Remote { base: String, host: String, agent: Agent },
}

impl Source {
    pub(super) fn open(url: Option<&str>) -> Result<Option<Self>> {
        if let Some(url) = url {
            return Self::remote(url).map(Some);
        }
        if cfg!(all(pear_checkout, debug_assertions)) {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name("public/marketplace");
            if dir.join("catalog.json").try_exists()? {
                return Ok(Some(Self::Local(dir)));
            }
        }
        Ok(None)
    }

    fn remote(url: &str) -> Result<Self> {
        const INVALID: &str = "请提供有效的插件市场地址，不能包含账号、密码、查询参数或片段。";
        ensure!(!url.contains(['?', '#', '\\']), INVALID);
        let uri: Uri = url.parse().context(INVALID)?;
        let authority = uri.authority().context(INVALID)?;
        let host = authority.host();
        ensure!(
            !host.is_empty()
                && !authority.as_str().contains('@')
                && (authority.as_str() == host || authority.port_u16().is_some()),
            INVALID
        );
        let loopback = host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let scheme = uri.scheme_str().context(INVALID)?;
        ensure!(
            scheme == "https" || (scheme == "http" && loopback),
            "插件市场须使用 HTTPS，本机调试可使用 HTTP。"
        );
        let path = uri.path();
        let dir = path
            .strip_suffix("/index.html")
            .or_else(|| path.strip_suffix("/catalog.json"))
            .unwrap_or(path);
        let base = format!("{scheme}://{authority}{}/", dir.trim_end_matches('/'));
        let mut config = Agent::config_builder()
            .https_only(!loopback)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(concat!("pear-admin-laravel/", env!("CARGO_PKG_VERSION")));
        if loopback {
            config = config.proxy(None);
            #[cfg(all(debug_assertions, feature = "marketplace-test-ca"))]
            if scheme == "https" {
                if let Some(path) = std::env::var_os("PEAR_MARKETPLACE_TEST_CA_FILE") {
                    use ureq::tls::{Certificate, RootCerts, TlsConfig};
                    let pem = std::fs::read(path).context("无法读取回环市场测试 CA")?;
                    let ca = Certificate::from_pem(&pem).context("回环市场测试 CA 格式错误")?;
                    let tls = TlsConfig::builder().root_certs(RootCerts::from([ca])).build();
                    config = config.tls_config(tls);
                }
            }
        }
        Ok(Self::Remote {
            base,
            host: authority.to_string(),
            agent: config.build().new_agent(),
        })
    }

    pub(super) fn label(&self) -> &str {
        match self {
            Self::Local(_) => "本地市场",
            Self::Remote { host, .. } => host,
        }
    }

    pub(super) fn read(&self, relative: &str, limit: usize) -> Result<Vec<u8>> {
        ensure!(
            relative == "catalog.json"
                || (relative.starts_with("packages/")
                    && relative.ends_with(".zip")
                    && relative.split('/').all(|part| {
                        !part.is_empty()
                            && !part.starts_with('.')
                            && part.bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
                    })),
            "无效的插件市场文件路径。"
        );
        match self {
            Self::Local(root) => {
                let path = root.join(relative);
                ensure!(path.canonicalize()? == path && path.is_file(), "市场文件须为普通文件。");
                read_limited(File::open(path)?, limit)
            }
            Self::Remote { base, agent, .. } => {
                let response = agent.get(format!("{base}{relative}")).call()?;
                ensure!(response.status() == 200, "市场文件下载失败，需直接访问文件。");
                read_limited(response.into_body().into_reader(), limit)
            }
        }
    }
}

fn read_limited(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit.saturating_add(1) as u64).read_to_end(&mut bytes)?;
    ensure!(!bytes.is_empty() && bytes.len() <= limit, "市场文件大小异常。");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn site_and_catalog_urls_resolve_to_the_same_directory() -> Result<()> {
        for origin in [
            "https://example.org",
            "http://localhost:3000",
            "http://127.0.0.1",
            "http://[::1]:80",
        ] {
            for suffix in ["", "/", "/index.html", "/catalog.json"] {
                let source = Source::open(Some(&format!("{origin}/store{suffix}")))?.unwrap();
                assert_eq!(source.label(), origin.split_once("://").unwrap().1);
                let Source::Remote { base, .. } = source else { panic!() };
                assert_eq!(base, format!("{origin}/store/"));
            }
        }
        for invalid in [
            "//example.org",
            "file:///store",
            "http://localhost.example.org",
            "http://example.org",
            "https://user:pw@example.org",
            "https://example.org?key=x",
            "https://example.org/#fragment",
            "http://127.0.0.1:99999",
            "http://127.0.0.1@elsewhere",
        ] {
            assert!(Source::open(Some(invalid)).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn market_reads_only_bounded_regular_files_in_the_catalog() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        fs::create_dir(root.join("packages"))?;
        fs::write(root.join("catalog.json"), b"{}")?;
        fs::write(root.join("samples.zip"), b"data")?;
        symlink(root.join("samples.zip"), root.join("packages/link.zip"))?;
        let source = Source::Local(root);
        assert_eq!(source.read("catalog.json", 2)?, b"{}");
        assert!(source.read("catalog.json", 1).is_err());
        for path in ["samples.zip", "packages/../samples.zip", "packages/link.zip"] {
            assert!(source.read(path, 10).is_err());
        }
        Ok(())
    }
}
