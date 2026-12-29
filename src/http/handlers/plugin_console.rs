//! The CLI owns package validation and lifecycle. The host authorizes every web request.
use super::pear::render;
use crate::{http::handlers::pear_auth, models::User, plugins};
use laravel::{
    auth::Auth,
    hash::Password,
    http::{
        UploadedFile,
        middleware::{LimitUploads, Timeout},
    },
    prelude::*,
    validation::ValidRequest,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    process::{Command, Stdio},
};

type PageResult = laravel::Result<Response>;

pub fn routes(route: &mut Router) {
    route.get("/system/plugins/", index);
    route.get("/system/plugins/data", data);
    route.get("/system/plugins/status", status);
    route.post("/system/plugins/change", store);
    route
        .post("/system/plugins/upload", preview)
        .middleware(LimitUploads::megabytes(65))
        .middleware(Timeout::after(std::time::Duration::from_secs(150)));
    route.post("/system/plugins/upload/discard", discard);
}

pub(crate) async fn can_manage(actor: &Value) -> laravel::Result<bool> {
    Ok(pear_auth::allowed(actor, "system:plugin:main").await?
        && pear_auth::allowed(actor, "system:plugin:manage").await?)
}

async fn index(req: Request) -> PageResult {
    let actor = pear_auth::user(&req).await?.or_abort(403)?;
    let writable = can_manage(&actor).await?;
    let updates = plugins::routes().any(|&(method, path, _)| method == "GET" && path == "/system/app-store/updates")
        && pear_auth::allowed(&actor, "system:appstore:main").await?;
    Ok(render(
        &req,
        "system/plugins/main.html",
        json!({"can_manage":writable,"can_update":updates}),
    )
    .await?
    .with_header("Cache-Control", "private, no-store"))
}

pub(crate) fn reply(code: u16, response: Value) -> Response {
    Json(response)
        .into_response()
        .with_status(code)
        .with_header("Cache-Control", "private, no-store")
}

pub(crate) fn denied(code: u16, msg: &str) -> Response {
    reply(code, json!({"success":false,"msg":msg}))
}

async fn data() -> Response {
    manager(json!({"op":"list"})).await
}

async fn status() -> Response {
    manager(json!({"op":"status"})).await
}

pub(crate) async fn operator(req: &Request) -> laravel::Result<Option<i64>> {
    let actor = pear_auth::user(req).await?.or_abort(403)?;
    if !can_manage(&actor).await? || req.header("X-CSRF-TOKEN") != Some(req.session()?.token().as_str()) {
        return Ok(None);
    }
    Ok(actor["id"].as_i64())
}

// Only an irreversible session binding is passed to the local runner.
pub(crate) fn scope(req: &Request) -> laravel::Result<String> {
    let token = req.session()?.token();
    let hash = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    Ok(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(crate) fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[laravel::input]
#[validate(authenticated)]
struct Upload {
    #[validate(required, max_kilobytes(65536))]
    archive: UploadedFile,
}

async fn preview(input: ValidRequest<Upload>) -> PageResult {
    let (form, req) = input.into_parts();
    let Some(actor) = operator(&req).await? else {
        return Ok(denied(403, "无操作权限或会话已失效"));
    };
    let file = form.archive;
    if !file.client_name().to_ascii_lowercase().ends_with(".zip") || !(1..=64 * 1024 * 1024).contains(&file.size()) {
        return Ok(denied(422, "请选择不超过 64 MiB 的 ZIP 插件包"));
    }
    let response = manager(json!({
        "op":"preview", "actor":actor, "scope":scope(&req)?, "file":file.path()
    }))
    .await;
    drop(file);
    Ok(response)
}

#[laravel::input]
#[validate(authenticated)]
struct Discard {
    #[validate(required, max_length(64))]
    upload: String,
}

async fn discard(input: ValidRequest<Discard>) -> PageResult {
    let (form, req) = input.into_parts();
    let Some(actor) = operator(&req).await? else {
        return Ok(denied(403, "无操作权限或会话已失效"));
    };
    Ok(manager(json!({
        "op":"discard", "actor":actor, "scope":scope(&req)?, "upload":form.upload
    }))
    .await)
}

#[laravel::input]
#[validate(authenticated)]
struct Change {
    #[validate(required, max_length(64))]
    plugin: String,
    #[validate(required, max_length(16))]
    action: String,
    #[validate(required, max_length(64))]
    revision: String,
    #[validate(max_length(64))]
    upload: Option<String>,
    #[validate(required)]
    password: Password,
}

async fn store(auth: Auth<User>, input: ValidRequest<Change>) -> PageResult {
    let (form, req) = input.into_parts();
    let Some(actor) = operator(&req).await? else {
        return Ok(denied(403, "无操作权限或会话已失效"));
    };
    if !matches!(form.action.as_str(), "install" | "enable" | "disable" | "uninstall")
        || !valid_id(&form.plugin)
        || form
            .upload
            .as_ref()
            .is_some_and(|upload| form.action != "install" || !valid_digest(upload))
        || !valid_digest(&form.revision)
    {
        return Ok(denied(422, "插件操作无效"));
    }
    if !check_password(&auth, &form.password).await? {
        return Ok(denied(403, "当前密码不正确"));
    }
    let mut request = json!({
        "op":"change","actor":actor, "action":form.action,
        "plugin":form.plugin, "revision":form.revision,
    });
    if let Some(upload) = form.upload {
        request["scope"] = json!(scope(&req)?);
        request["upload"] = json!(upload);
    }
    Ok(manager(request).await)
}

// Match the startup check in active_plugins before a conflicting plugin can force a restart.
fn activation_conflicts(active: &[&str]) -> HashMap<&'static str, String> {
    let occupied: HashSet<_> = plugins::routes().map(|&(method, path, _)| (method, path)).collect();
    plugins::INSTALLED
        .iter()
        .filter(|p| !active.contains(&p.id))
        .filter_map(|p| {
            p.hooks
                .policies
                .iter()
                .find(|&&(method, path, _)| occupied.contains(&(method, path)))
                .map(|&(method, path, _)| (p.id, format!("路由冲突 · {method} {path}")))
        })
        .collect()
}

pub(crate) async fn check_password(auth: &Auth<User>, password: &Password) -> laravel::Result<bool> {
    auth.check_password(password).await
}

pub(crate) async fn manager(request: Value) -> Response {
    match query(request).await {
        Ok(data) => reply(200, json!({"success":true,"data":data})),
        Err(error) => error,
    }
}

// Only trusted, server-side handlers may construct commands. Paths never come from web input.
pub(crate) async fn query(mut request: Value) -> Result<Value, Response> {
    if !matches!(request["op"].as_str(), Some("status" | "discard")) {
        let active: Vec<_> = plugins::active().map(|p| p.id).collect();
        request["conflicts"] = json!(activation_conflicts(&active));
        request["active"] = json!(active);
        request["installed"] = json!(plugins::INSTALLED.iter().map(|p| p.id).collect::<Vec<_>>());
    }
    let root = laravel::config().app.base_path.clone();
    let result = tokio::task::spawn_blocking(move || -> Option<Value> {
        let cli = std::env::var_os("PEAR_ADMIN_CLI").unwrap_or_else(|| "pear-admin-laravel".into());
        let mut process = Command::new(cli)
            .args(["plugin", "console"])
            .current_dir(root)
            .env_remove("PEAR_PANEL_INSTALL")
            .env_remove("PEAR_PANEL_VERIFY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        process.stdin.take()?.write_all(request.to_string().as_bytes()).ok()?;
        let output = process.wait_with_output().ok()?;
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice(&output.stdout).ok()
    })
    .await;
    match result {
        Ok(Some(mut body)) if body["success"] == true => Ok(body["data"].take()),
        Ok(Some(body)) if body["invalid"] == true => Err(reply(422, body)),
        Ok(Some(body)) => Err(reply(409, body)),
        _ => Err(denied(503, "请使用支持插件管理的 Pear CLI 启动项目")),
    }
}
