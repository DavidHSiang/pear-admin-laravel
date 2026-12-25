//! The development host serves one small, same-origin revision file per watch session.
use super::sync;
use anyhow::{ensure, Context, Result};
use std::path::Path;
use tempfile::{Builder, TempPath};

pub(super) struct Reload {
    file: TempPath,
    revision: u64,
}

impl Reload {
    pub(super) fn new(host: &Path) -> Result<Self> {
        let public = host.join("public");
        ensure!(
            public.is_dir() && !public.is_symlink(),
            "开发后台缺少有效的 public 目录。"
        );
        let file = Builder::new()
            .prefix("pear-watch-")
            .suffix(".txt")
            .tempfile_in(public)?
            .into_temp_path();
        prepare_renderer(host)?;
        Ok(Self { file, revision: 0 })
    }

    pub(super) fn next(&self) -> String {
        format!(
            "{}:{}",
            self.file.file_name().unwrap().to_string_lossy(),
            self.revision + 1
        )
    }

    pub(super) fn ready(&mut self) -> Result<()> {
        let next = self.revision + 1;
        sync::put(&self.file, Some(next.to_string().as_bytes()))?;
        self.revision = next;
        Ok(())
    }
}

// Existing .pear-dev hosts predate watch support. Leave managed copies of plugin views untouched.
fn prepare_renderer(host: &Path) -> Result<()> {
    const ORIGINAL: &str = "Ok(view(name, data).render()?.into_response())";
    let file = host.join("src/http/handlers/pear.rs");
    let bytes = sync::contents(&file)?.context("找不到开发后台的页面渲染器。")?;
    let source = std::str::from_utf8(&bytes)?;
    if source.contains(RENDER) {
        return Ok(());
    }
    ensure!(
        source.matches(ORIGINAL).count() == 1,
        "开发后台的页面渲染器与当前模板不匹配，未修改文件。可用 plugin dev 单独启动。"
    );
    sync::put(&file, Some(source.replace(ORIGINAL, RENDER).as_bytes()))
}

const RENDER: &str = r##"let page = view(name, data).render()?;
    let Ok(stamp) = std::env::var("PEAR_DEV_RELOAD") else {
        return Ok(page.into_response());
    };
    if !stamp.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':')) {
        return Ok(page.into_response());
    }
    let script = r#"<script>
if (window === window.top) {
    const [file, revision] = "__PEAR_STAMP__".split(":");
    let failures = 0;
    async function check() {
        try {
            const res = await fetch("/" + file, {
                cache: "no-store", credentials: "omit", redirect: "error", mode: "same-origin"
            });
            if (res.status === 404) return;
            if (!res.ok) throw new Error();
            if (Number(await res.text()) > Number(revision)) {
                location.reload();
                return;
            }
            failures = 0;
        } catch {
            // Allow a restart, but stop polling after the watcher has shut down.
            if (++failures > 8) return;
        }
        setTimeout(check, Math.min(800 * 2 ** failures, 8000));
    }
    setTimeout(check, 800);
}
</script>"#.replace("__PEAR_STAMP__", &stamp);
    let mut html = page.into_string();
    html.insert_str(html.rfind("</body>").unwrap_or(html.len()), &script);
    Ok(laravel::view::Html::raw(html).into_response())"##;

#[cfg(all(test, pear_checkout))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn watch_publishes_only_ready_revisions_and_cleans_up() -> Result<()> {
        let host = tempfile::tempdir()?;
        let renderer = host.path().join("src/http/handlers/pear.rs");
        fs::create_dir_all(renderer.parent().unwrap())?;
        fs::create_dir(host.path().join("public"))?;
        fs::write(&renderer, include_str!("../../../src/http/handlers/pear.rs"))?;
        let mut reload = Reload::new(host.path())?;
        let marker = reload.file.to_path_buf();
        assert!(reload.next().ends_with(":1"));
        reload.ready()?;
        let pending = reload.next();
        assert!(pending.ends_with(":2"));
        assert_eq!(fs::read_to_string(&marker)?, "1");
        assert_eq!(reload.next(), pending);
        reload.ready()?;
        assert_eq!(fs::read_to_string(&marker)?, "2");
        drop(reload);
        assert!(!marker.exists());
        let next = Reload::new(host.path())?;
        assert_ne!(next.file.to_path_buf(), marker);
        assert_eq!(fs::read_to_string(&renderer)?.matches(RENDER).count(), 1);
        Ok(())
    }

    #[test]
    fn incompatible_renderer_is_never_overwritten() -> Result<()> {
        let host = tempfile::tempdir()?;
        let renderer = host.path().join("src/http/handlers/pear.rs");
        fs::create_dir_all(renderer.parent().unwrap())?;
        let public = host.path().join("public");
        fs::create_dir(&public)?;
        fs::write(&renderer, "custom renderer")?;
        assert!(Reload::new(host.path()).is_err());
        assert_eq!(fs::read_to_string(&renderer)?, "custom renderer");
        assert!(fs::read_dir(public)?.next().is_none());
        Ok(())
    }
}
