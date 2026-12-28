//! Render only trusted host templates. Plugin data and plugin page caches stay independent of the selected theme.
use http_body::Body;
use http_body_util::BodyExt;
use laravel::prelude::*;
use serde_json::json;

pub(super) async fn home() -> laravel::Result<Response> {
    let mut links = Vec::new();
    let mut entries = vec![
        ("/blog", "文章"),
        ("/cinema/", "影厅"),
        ("/membership/plans", "会员中心"),
    ];
    for link in crate::plugins::active().filter_map(|p| p.hooks.frontend_link) {
        if let Some((url, name)) = link().await? {
            entries.push((url, name));
        }
    }
    for (url, name) in entries {
        if super::pear::policy("GET", url).is_some_and(|p| !p.login && p.permission.is_none()) {
            links.push(json!({"url":url,"name":name}));
        }
    }
    Ok(view(
        "frontend.home",
        json!({"name": laravel::config().app.name, "links":links}),
    )
    .render()?
    .into_response()
    .with_header("Cache-Control", "private, no-store"))
}

const RESOURCES: &str = r#"<script src="/frontend/theme/current.js"></script>
<link rel="stylesheet" href="/static/system/frontend/theme.css">
<script src="/static/system/frontend/theme.js"></script>
"#;

// Existing source plugins ship complete HTML documents, sometimes cached by the plugin.
// Recognize only their trusted head resources, never markers embedded in article content.
fn opted_in(head: &str) -> bool {
    if head
        .split_once("<html")
        .and_then(|(_, rest)| rest.split_once('>'))
        .is_some_and(|(tag, _)| tag.contains("data-pear-page="))
    {
        return true;
    }
    let styles = [
        "/static/system/admin/css/account.css",
        "/static/plugins/content/blog.css",
        "/static/plugins/docs/reader.css",
        "/static/plugins/membership/accounts.css",
        "/static/plugins/membership/frontend.css",
        "/static/plugins/oauth2/account.css",
        "/static/cinema/portal.css",
    ];
    head.split("<link ")
        .skip(1)
        .filter_map(|t| t.split_once('>'))
        .any(|(link, _)| styles.iter().any(|path| link.contains(path)))
}

pub(super) async fn decorate(mut response: Response) -> laravel::Result<Response> {
    let headers = response.headers();
    if response.status() != 200
        || !headers
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("text/html"))
            })
        || ["content-disposition", "content-encoding", "content-range"]
            .iter()
            .any(|key| headers.contains_key(*key))
        || response.body().size_hint().exact().is_none_or(|n| n > 8 * 1024 * 1024)
    {
        return Ok(response);
    }
    let bytes = std::mem::take(response.body_mut()).collect().await?.to_bytes();
    if let Ok(source) = std::str::from_utf8(&bytes)
        && let Some((head, _)) = source.split_once("</head>")
        && head.contains("<html")
        && opted_in(head)
        && !head.contains("/frontend/theme/current.js")
        && !head.contains("/system/theme/current.js")
    {
        let mut page = String::with_capacity(source.len() + RESOURCES.len());
        page.push_str(head);
        page.push_str(RESOURCES);
        page.push_str(&source[head.len()..]);
        *response.body_mut() = page.into();
        for header in ["content-length", "etag", "content-md5", "digest"] {
            response.headers_mut().remove(header);
        }
    } else {
        *response.body_mut() = bytes.into();
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cached_html_gets_one_runtime_without_modifying_downloads_or_other_documents() -> laravel::Result<()> {
        let page = "<html data-pear-page=\"list\"><head></head><body>内容</body></html>";
        let html =
            |source: &str| Response::new(source.to_owned()).with_header("content-type", "text/html; charset=utf-8");
        let page = decorate(
            html(page)
                .with_header("etag", "old")
                .with_header("content-security-policy", "script-src 'self'"),
        )
        .await?;
        assert!(!page.headers().contains_key("etag"));
        assert_eq!(page.headers()["content-security-policy"], "script-src 'self'");
        let twice = decorate(page).await?;
        let bytes = twice.into_http().into_body().collect().await?.to_bytes();
        let text = std::str::from_utf8(&bytes)?;
        assert_eq!(text.matches("/frontend/theme/current.js").count(), 1);
        assert!(text.contains("<body>内容</body>"));
        for source in [
            "<html><head><title>data-pear-page=home</title></head><body>test</body></html>",
            "<html><head></head><body><a href='/static/plugins/content/blog.css'>test</a></body></html>",
            "<html data-pear-page='list'><head><script src='/system/theme/current.js'></script></head></html>",
        ] {
            let out = decorate(html(source)).await?;
            assert_eq!(out.into_http().into_body().collect().await?.to_bytes(), source);
        }
        let download = decorate(
            html(text)
                .with_header("content-disposition", "attachment")
                .with_header("etag", "download"),
        )
        .await?;
        assert_eq!(download.headers()["etag"], "download");
        Ok(())
    }
}
