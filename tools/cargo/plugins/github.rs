//! Download a public repository snapshot without running Git or checking out its working tree.
use super::{archive, Plugin};
use anyhow::{ensure, Context, Result};
use std::io::Cursor;
use std::path::Path;

const MAX_DOWNLOAD: usize = 32 * 1024 * 1024;

fn archive_url(url: &str, rev: Option<&str>) -> Result<String> {
    const FORMAT: &str = "请使用公开仓库地址 https://github.com/OWNER/REPO，可带 .git 后缀。";
    let url = url.strip_suffix('/').unwrap_or(url);
    let (owner, repo) = url
        .strip_prefix("https://github.com/")
        .and_then(|path| path.split_once('/'))
        .context(FORMAT)?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    ensure!(
        (1..=39).contains(&owner.len())
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && (1..=100).contains(&repo.len())
            && !matches!(repo, "." | "..")
            && repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')),
        FORMAT
    );
    let rev = rev.unwrap_or("HEAD");
    ensure!(
        rev.len() <= 255
            && !rev.contains("..")
            && !rev.ends_with('.')
            && rev.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with(".lock")
                    && part
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
            }),
        "--rev 请指定有效的 GitHub 分支、标签或提交哈希。"
    );
    let rev = rev.split('/').map(urlencoding::encode).collect::<Vec<_>>().join("/");
    Ok(format!("https://codeload.github.com/{owner}/{repo}/zip/{rev}"))
}

fn plugin_directory(dir: &Path) -> Result<&Path> {
    let path = dir.to_str().context("--subdir 须为 UTF-8 路径。")?;
    let dir = Path::new(path.strip_suffix('/').unwrap_or(path));
    archive::validate_path(dir).context("--subdir 请指定相对于仓库根目录的插件路径，例如 plugins/article。")?;
    Ok(dir)
}

pub(super) fn fetch(url: &str, rev: Option<&str>, subdir: Option<&Path>, dest: &Path) -> Result<Plugin> {
    let url = archive_url(url, rev)?;
    let subdir = subdir.map(plugin_directory).transpose()?;
    let data = crate::release::download(&url, MAX_DOWNLOAD)
        .context("无法下载 GitHub 插件，请确认仓库公开、版本存在且压缩包不超过 32 MiB。")?;
    archive::unpack(Cursor::new(data), dest, subdir)
        .context("无法读取 GitHub 插件，请检查 plugin.toml 所在目录和 --subdir。")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "https://github.com/Pear-Admin/demo_plugin";

    #[test]
    fn repository_snapshots_use_the_default_branch_or_explicit_revision() -> Result<()> {
        let base = "https://codeload.github.com/Pear-Admin/demo_plugin/zip";
        for suffix in ["", "/", ".git", ".git/"] {
            assert_eq!(archive_url(&format!("{REPO}{suffix}"), None)?, format!("{base}/HEAD"));
        }
        for rev in ["v2.1.3", "feature/new-page", "9638fbc4aa64e65173c8d34a2cba5dee1cfaa573"] {
            assert_eq!(archive_url(REPO, Some(rev))?, format!("{base}/{rev}"));
        }
        assert_eq!(archive_url(REPO, Some("v2+extra"))?, format!("{base}/v2%2Bextra"));
        Ok(())
    }

    #[test]
    fn only_public_github_repository_urls_are_accepted() {
        for url in [
            "http://github.com/team/article",
            "https://github.com.example/team/article",
            "https://github.com@elsewhere.example/team/article",
            "https://user:secret@github.com/team/article",
            "git@github.com:team/article.git",
            "file:///tmp/article",
            "https://github.com/team",
            "https://github.com//article",
            "https://github.com/team/.git",
            "https://github.com/team/..",
            "https://github.com/team/a%2Fb",
            "https://github.com/team/article/tree/main",
            "https://github.com/team/article?token=abc",
            "https://github.com/team/article#dev",
        ] {
            assert!(archive_url(url, None).is_err(), "{url}");
        }
    }

    #[test]
    fn invalid_revisions_and_directories_fail_before_download() {
        for rev in [
            "",
            "../main",
            "/branch",
            "a//b",
            "main#foo",
            "a%2fb",
            "a?b",
            "a\\b",
            ".hidden",
            "main.lock",
        ] {
            assert!(archive_url(REPO, Some(rev)).is_err(), "{rev}");
        }
        for path in ["", "../article", "/tmp/a", "foo/../bar", "plugins\\article", "C:/abc"] {
            assert!(plugin_directory(Path::new(path)).is_err(), "{path}");
        }
        assert_eq!(
            plugin_directory(Path::new("plugins/article/")).unwrap(),
            Path::new("plugins/article")
        );
    }
}
