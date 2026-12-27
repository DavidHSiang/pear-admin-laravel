use anyhow::{ensure, Result};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use ureq::Agent;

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
        let (uri, config) = crate::market::connection(url)?;
        let scheme = uri.scheme_str().unwrap();
        let authority = uri.authority().unwrap();
        let path = uri.path();
        let dir = path
            .strip_suffix("/index.html")
            .or_else(|| path.strip_suffix("/catalog.json"))
            .unwrap_or(path);
        let base = format!("{scheme}://{authority}{}/", dir.trim_end_matches('/'));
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
