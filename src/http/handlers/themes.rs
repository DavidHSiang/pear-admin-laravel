use super::{pear, pear_auth};
use crate::{theme_catalog, theme_store::Store};
use laravel::validation::ValidRequest;
use laravel::{config::Section, http::UploadedFile, prelude::*};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub fn routes(router: &mut Router) {
    router.get("/frontend/theme/current.js", frontend_js);
    router.get("/frontend/theme/current.json", frontend_json);
    router.get("/system/theme/current.js", current_js);
    router.get("/system/theme/current.json", current_json);
    router.get("/system/theme/image/{digest}", image);
    router.get("/system/theme/", index);
    router.get("/system/theme/list", list);
    router.get("/system/theme/market", market);
    router.get("/system/theme/preview.js", preview);
    router.get("/system/theme/thumbnail/{digest}", thumbnail);
    router.get("/system/theme/illustration/{digest}", illustration);
    router.post("/system/theme/install", install);
    router.post("/system/theme/apply", apply);
    router.post("/system/theme/rollback", rollback);
    router.post("/system/theme/forget-rollback", forget_rollback);
    router.post("/system/theme/remove", remove);
}

#[derive(Clone, Section)]
struct Themes {
    #[env("PEAR_THEME_FORCE_DEFAULT", default = false)]
    fallback: bool,
    #[env("PEAR_FRONTEND_THEME_FORCE_DEFAULT", default = false)]
    frontend_fallback: bool,
    #[env("PEAR_ADMIN_THEME_FORCE_DEFAULT", default = false)]
    admin_fallback: bool,
    #[env("PEAR_THEME_MARKETPLACE_URL", default = "")]
    catalog: String,
    #[env("PEAR_MARKETPLACE_URL", default = "")]
    shared: String,
    #[env("PEAR_TEST_THEME_PROJECT", default = "")]
    test_project: String,
    #[env("APP_ENV", default = "production")]
    env: String,
}

fn store() -> Store {
    let config = laravel::config();
    let options = config.section::<Themes>();
    if options.env == "testing" && !options.test_project.is_empty() {
        return Store::new(std::path::Path::new(&options.test_project));
    }
    Store::new(&config.app.base_path)
}

fn catalog_url() -> String {
    let config = laravel::config();
    let options = config.section::<Themes>();
    [
        options.catalog.as_str(),
        options.shared.as_str(),
        option_env!("PEAR_DEFAULT_MARKETPLACE_URL").unwrap_or(""),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or("https://pear.davidhsiang.top/marketplace/")
    .to_owned()
}

async fn index(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/theme/main.html", json!({})).await
}

fn private(response: Response) -> Response {
    response
        .with_header("Cache-Control", "private, no-store")
        .with_header("Cross-Origin-Resource-Policy", "same-origin")
        .with_header("X-Content-Type-Options", "nosniff")
}

fn script(source: impl Into<String>) -> Response {
    private(Response::new(source.into()).with_header("Content-Type", "application/javascript; charset=utf-8"))
}

async fn preview() -> Response {
    script(include_str!("../../../tools/cargo/plugins/theme-preview.js"))
}

fn forced(target: &str) -> bool {
    let config = laravel::config();
    let options = config.section::<Themes>();
    options.fallback
        || if target == "frontend" {
            options.frontend_fallback
        } else {
            options.admin_fallback
        }
}

async fn active(target: &'static str) -> Option<Value> {
    if forced(target) {
        return None;
    }
    let store = store();
    tokio::task::spawn_blocking(move || store.snapshot_for(target))
        .await
        .ok()?
        .ok()
}

pub(crate) async fn frontend_enabled() -> bool {
    active("frontend").await.is_some_and(|s| s["enabled"] == true)
}

async fn frontend(req: Request) -> laravel::Result<Value> {
    let mut value = active("frontend").await.unwrap_or_else(
        || json!({"id":"pear", "version":"1.0.0", "settings":{}, "theme":{}, "revision":0, "enabled":false}),
    );

    value["scope"] = if let Some(user) = crate::accounts::current(&req).await? {
        let project = format!("frontend:{}:{}", laravel::config().app.base_path.display(), user.id);
        json!(&hex::encode(Sha256::digest(project))[..24])
    } else {
        json!("anonymous")
    };
    Ok(value)
}

async fn frontend_js(req: Request) -> laravel::Result<Response> {
    let data = frontend(req).await?;
    Ok(script(format!("window.PearFrontendSnapshot={data};")))
}

async fn frontend_json(req: Request) -> laravel::Result<Response> {
    Ok(private(Json(frontend(req).await?).into_response()))
}

async fn snapshot(req: Request) -> laravel::Result<Value> {
    let config = laravel::config();
    let scope = match crate::accounts::admin_id(&req).await? {
        Some(user) => {
            let project = format!("{}:{}:{user}", config.app.base_path.display(), config.app.name);
            hex::encode(Sha256::digest(project))[..24].to_owned()
        }
        None => "anonymous".to_owned(),
    };
    let current = active("admin").await;
    let mut value = current.unwrap_or_else(|| {
        json!({
            "id":"pear", "version":"1.0.0", "settings":{}, "theme":{}, "revision":0, "loginImage":null
        })
    });
    value["scope"] = json!(scope);
    Ok(value)
}

async fn current_js(req: Request) -> laravel::Result<Response> {
    let data = snapshot(req).await?;
    Ok(script(format!("window.PearThemeSnapshot={data};")))
}

async fn current_json(req: Request) -> laravel::Result<Response> {
    Ok(private(Json(snapshot(req).await?).into_response()))
}

async fn asset(digest: String, login: bool, public: bool) -> laravel::Result<Response> {
    if public && forced("admin") {
        return Err(laravel::abort(404));
    }
    let store = store();
    let bytes = tokio::task::spawn_blocking(move || store.image(&digest, login, public))
        .await?
        .map_err(|_| laravel::abort(404))?;
    Ok(private(Response::new(bytes).with_header("Content-Type", "image/png")))
}

async fn image(Params(digest): Params<String>) -> laravel::Result<Response> {
    asset(digest, true, true).await
}

async fn thumbnail(Params(digest): Params<String>) -> laravel::Result<Response> {
    asset(digest, false, false).await
}

async fn illustration(Params(digest): Params<String>) -> laravel::Result<Response> {
    asset(digest, true, false).await
}

fn error(status: u16, msg: &str) -> Response {
    private(Json(json!({"msg":msg})).into_response().with_status(status))
}

async fn market() -> laravel::Result<Response> {
    let url = catalog_url();
    Ok(
        match tokio::task::spawn_blocking(move || theme_catalog::list(&url)).await? {
            Ok(value) => private(Json(value).into_response()),
            Err(_) => error(502, "主题市场暂不可用，可上传本地主题包"),
        },
    )
}

async fn manage(
    req: Request,
    command: impl FnOnce(Store, String) -> anyhow::Result<Value> + Send + 'static,
) -> laravel::Result<Response> {
    let rights = pear_auth::permissions(&req).await?;
    let has = |name: &str| {
        rights
            .iter()
            .any(|code| code == "*" || code.strip_prefix("system:theme:") == Some(name))
    };
    let actor = format!("user:{}", crate::accounts::admin_id(&req).await?.or_abort(403)?);
    let store = store();
    let mut data = match tokio::task::spawn_blocking(move || command(store, actor)).await? {
        Ok(data) => data,
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("主题状态已变更") {
                return Ok(error(409, &msg));
            }
            if e.downcast_ref::<std::io::Error>().is_some() {
                return Ok(error(500, "无法访问主题存储，请检查文件和权限"));
            }
            return Ok(error(422, &msg));
        }
    };
    if !has("main") {
        return Ok(private(Json(json!({"success":true})).into_response()));
    }
    if forced("admin") {
        data["fault"] = json!("后台已强制使用梨青。取消强制设置并重启宿主后可恢复。");
    }
    if forced("frontend") {
        data["frontend"]["fault"] = json!("前台已强制保持原样。取消强制设置并重启宿主后可恢复。");
    }
    let allowed: Vec<_> = ["preview", "install", "apply", "remove"]
        .into_iter()
        .filter(|name| has(name))
        .collect();
    data["permissions"] = json!(allowed);
    if !has("preview") {
        for item in data["items"].as_array_mut().into_iter().flatten() {
            for key in ["settings", "frontendSettings", "theme", "loginImage"] {
                item[key] = Value::Null;
            }
        }
        for key in ["active", "previous"] {
            if data["frontend"][key].is_object() {
                data["frontend"][key]["settings"] = Value::Null;
            }
            if data[key].is_object() {
                data[key]["settings"] = Value::Null;
            }
        }
    }
    Ok(private(Json(data).into_response()))
}

async fn list(req: Request) -> laravel::Result<Response> {
    manage(req, |store, _| store.list()).await
}

#[laravel::input]
#[validate(anyone)] // The Pear route guard has already checked system:theme:install.
struct Upload {
    #[validate(file)]
    file: Option<UploadedFile>,
    id: Option<String>,
    version: Option<String>,
    sha256: Option<String>,
}

async fn install(request: ValidRequest<Upload>) -> laravel::Result<Response> {
    let (upload, req) = request.into_parts();
    match (upload.file, upload.id, upload.version, upload.sha256) {
        (Some(file), None, None, None) => {
            let bytes = file.bytes().await?;
            manage(req, move |store, actor| store.install(&bytes, "upload", &actor)).await
        }
        (None, Some(id), Some(version), Some(sha)) => {
            let url = catalog_url();
            manage(req, move |store, actor| {
                let bytes = theme_catalog::download(&url, &id, &version, &sha)
                    .map_err(|_| anyhow::anyhow!("未能验证市场主题，请刷新目录后重试"))?;
                store.install(&bytes, "marketplace", &actor)
            })
            .await
        }
        _ => Ok(error(422, "请选择一个主题包或市场版本")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    #[serde(default = "admin")]
    target: String,
    revision: u64,
    id: String,
    version: String,
    settings: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    revision: u64,
    id: String,
    version: String,
    #[serde(default)]
    purge: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rollback {
    #[serde(default = "admin")]
    target: String,
    revision: u64,
}

fn admin() -> String {
    "admin".to_owned()
}

async fn change<T: serde::de::DeserializeOwned + Send + 'static>(
    mut req: Request,
    run: impl FnOnce(Store, String, T) -> anyhow::Result<Value> + Send + 'static,
) -> laravel::Result<Response> {
    req.load_input().await?;
    let Ok(input) = serde_json::from_slice(req.content().map(|body| body.as_ref()).unwrap_or_default()) else {
        return Ok(error(422, "需要有效的主题参数和修订号"));
    };
    manage(req, move |store, actor| run(store, actor, input)).await
}

async fn apply(req: Request) -> laravel::Result<Response> {
    change(req, |store, actor, data: Apply| {
        store.apply_to(
            &data.target,
            &data.id,
            Some(&data.version),
            data.settings,
            Some(data.revision),
            &actor,
        )
    })
    .await
}

async fn rollback(req: Request) -> laravel::Result<Response> {
    change(req, |store, actor, data: Rollback| {
        store.rollback_for(&data.target, Some(data.revision), &actor)
    })
    .await
}

async fn forget_rollback(req: Request) -> laravel::Result<Response> {
    change(req, |store, actor, data: Rollback| {
        store.forget_rollback_for(&data.target, Some(data.revision), &actor)
    })
    .await
}

async fn remove(req: Request) -> laravel::Result<Response> {
    change(req, |store, actor, data: Remove| {
        store.remove(&data.id, &data.version, data.purge, Some(data.revision), &actor)
    })
    .await
}
