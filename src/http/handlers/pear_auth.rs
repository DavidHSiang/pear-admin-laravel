mod challenge;

use std::collections::HashMap;
use std::num::NonZeroU32;

use crate::{accounts, models::User};
use laravel::auth::Auth;
use laravel::db;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use url::form_urlencoded;

use super::pear;

const LOGIN: &str = "/system/passport/login";
const SESSION_USER: &str = "pear.user_id";
const SESSION_RIGHTS: &str = "pear.permissions";
const SESSION_CHALLENGE: &str = "pear.challenge";

pub fn routes(routes: &mut Router) {
    routes.get("/", index);
    routes.get("/system/dashboard", dashboard);
    routes.get(LOGIN, login);
    routes.post(LOGIN, authenticate);
    routes.post("/system/passport/logout", logout);
    routes.get("/system/passport/getCaptcha", captcha);
    routes.get("/system/rights/configs", config);
    routes.get("/system/rights/message", messages);
    routes.get("/system/rights/menu", menu);
    routes.get("/system/rights/welcome", welcome);
}

fn result(success: bool, message: &str) -> Response {
    Json(json!({"success": success, "msg": message})).into_response()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(output, "{byte:02x}").expect("write to String");
    }
    output
}

pub(crate) fn random_string() -> laravel::Result<String> {
    let mut buffer = [0; 32];
    SystemRandom::new().fill(&mut buffer).map_err(|_| laravel::abort(500))?;
    Ok(hex(&buffer))
}

pub fn hash_password(plain: &str) -> laravel::Result<String> {
    let salt = random_string()?;
    let rounds = NonZeroU32::new(600_000).unwrap();
    let mut derived = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        salt.as_bytes(),
        plain.as_bytes(),
        &mut derived,
    );
    Ok(format!("pbkdf2:sha256:{rounds}${salt}${}", hex(&derived)))
}

pub fn verify_password(hashed: &str, plain: &str) -> bool {
    let mut fields = hashed.split('$');
    let (Some(method), Some(salt), Some(digest), None) = (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    let Some(rounds) = method
        .strip_prefix("pbkdf2:sha256:")
        .and_then(|s| s.parse::<NonZeroU32>().ok())
    else {
        return false;
    };
    if rounds.get() > 5_000_000 || salt.is_empty() || digest.len() != 64 || !digest.is_ascii() {
        return false;
    }
    let mut expected = [0u8; 32];
    for (i, byte) in expected.iter_mut().enumerate() {
        let Ok(value) = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16) else {
            return false;
        };
        *byte = value;
    }
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        salt.as_bytes(),
        plain.as_bytes(),
        &expected,
    )
    .is_ok()
}

async fn permission_codes(id: i64) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "SELECT DISTINCT p.code FROM admin_user_role ur
         JOIN admin_role r ON r.id = ur.role_id
         JOIN admin_role_power rp ON rp.role_id = r.id
         JOIN admin_power p ON p.id = rp.power_id
         WHERE ur.user_id = {id} AND r.enable = 1 AND p.enable = 1 AND p.code IS NOT NULL"
    )
    .select()
    .await?;
    let hidden = crate::plugins::data::hidden_codes().await?;
    let mut codes: Vec<String> = rows
        .iter()
        .map(|row| row.try_get("code"))
        .collect::<laravel::Result<_>>()?;
    codes.retain(|code| !hidden.contains(code));
    Ok(codes)
}

pub async fn user(req: &Request) -> laravel::Result<Option<Value>> {
    let session = req.session()?;
    let Some(id) = accounts::admin_id(req).await? else {
        session.forget(SESSION_USER);
        session.forget(SESSION_RIGHTS);
        return Ok(None);
    };
    let mut profile = accounts::profile(id).await?;
    let permissions = permission_codes(id).await?;
    session.put(SESSION_USER, id);
    session.put(SESSION_RIGHTS, &permissions);
    profile["permissions"] = json!(permissions);
    Ok(Some(profile))
}

pub async fn allowed(user: &Value, code: &str) -> laravel::Result<bool> {
    Ok(user["is_root"] == 1
        || user["permissions"]
            .as_array()
            .is_some_and(|v| v.iter().any(|p| p == code)))
}

pub async fn permissions(req: &Request) -> laravel::Result<Vec<String>> {
    let Some(user) = user(req).await? else {
        return Ok(vec![]);
    };
    if user["is_root"] == 1 {
        return Ok(vec!["*".into()]);
    }
    Ok(req.session()?.get(SESSION_RIGHTS).unwrap_or_default())
}

fn login_redirect(req: &Request) -> Response {
    let destination = req.uri().path_and_query().map_or("/", |p| p.as_str());
    let next = form_urlencoded::Serializer::new(String::new())
        .append_pair("next", destination)
        .finish();
    Redirect::to(format!("{LOGIN}?{next}")).with_status(302)
}

pub async fn error_page(req: &Request, status: u16) -> laravel::Result<Response> {
    let (template, status) = match status {
        403 => ("errors/403.html", 403),
        404 | 405 => ("errors/404.html", 404),
        _ => ("errors/500.html", 500),
    };
    Ok(pear::render(req, template, json!({})).await?.with_status(status))
}

#[middleware]
pub async fn guard(req: Request, next: Next) -> laravel::Result<Response> {
    let page =
        req.method().as_str() == "GET" && (!req.path().starts_with("/system/") || req.path().contains("/preview"));
    let response = authorize(req, next).await?;
    if page {
        return super::frontend::decorate(response).await;
    }
    Ok(response)
}

async fn authorize(mut req: Request, next: Next) -> laravel::Result<Response> {
    let account = accounts::current(&req).await?;
    if req.path() == "/" && matches!(req.method().as_str(), "GET" | "HEAD") {
        if crate::plugins::homepage().is_some() {
            return Ok(next.run(req).await);
        }
        if super::themes::frontend_enabled().await {
            return super::frontend::home().await;
        }
    }
    let Some(policy) = pear::policy(req.method().as_str(), req.path()) else {
        return pear::missing(req).await;
    };
    if !policy.login && policy.limit.is_none() && !policy.audit && policy.permission.is_none() {
        return Ok(next.run(req).await);
    }
    let profile = user(&req).await?;
    if let Some(limit) = policy.limit {
        let n = limit
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(60);
        let actor = profile
            .as_ref()
            .and_then(|u| u["id"].as_i64())
            .map(|id| id.to_string())
            .unwrap_or_else(|| req.ip().to_string());
        let key = format!("pear:{}:{actor}", req.path());
        if rate_limit::attempt(&key, Limit::per_minute(n)).await?.is_err() {
            return Ok(result(false, "请求频率超限，请稍后再试。"));
        }
    }
    let Some(profile) = profile else {
        if account.is_some() && (policy.login || policy.permission.is_some()) {
            return match req.path() {
                "/" => Ok(Redirect::to("/account").with_status(302)),
                "/system/passport/logout" => Ok(next.run(req).await),
                _ if req.method().as_str() == "GET" => error_page(&req, 403).await,
                _ => Ok(result(false, "无后台访问权限").with_status(403)),
            };
        }
        return if policy.login || policy.permission.is_some() {
            Ok(login_redirect(&req))
        } else {
            Ok(next.run(req).await)
        };
    };
    let path = req.path();
    let legacy_admin_write = !matches!(req.method().as_str(), "GET" | "HEAD")
        && (path.starts_with("/system/role/")
            || path.starts_with("/system/power/")
            || (path.starts_with("/system/user/")
                && !path.starts_with("/system/user/access/")
                && policy.permission.is_some()));
    let granted = if legacy_admin_write {
        profile["is_root"] == 1
    } else {
        match policy.permission {
            Some(code) if req.path() == "/system/theme/forget-rollback" => {
                allowed(&profile, code).await? && allowed(&profile, "system:theme:remove").await?
            }
            Some(code) => allowed(&profile, code).await?,
            None => true,
        }
    };
    if policy.audit && crate::plugins::active().any(|p| p.hooks.audit.is_some()) {
        req.load_input().await?;
        crate::plugins::audit(&req, profile["id"].as_i64().or_abort(500)?, granted, None).await?;
    }
    if !granted {
        if req.path().starts_with("/system/theme/") && req.path() != "/system/theme/" {
            return Ok(result(false, "权限不足").with_status(403));
        }
        return if req.method().as_str() == "GET" {
            error_page(&req, 403).await
        } else {
            Ok(result(false, "权限不足!"))
        };
    }
    Ok(next.run(req).await)
}

async fn captcha(req: Request) -> laravel::Result<Response> {
    let (image, answer) = tokio::task::spawn_blocking(challenge::generate).await??;
    req.session()?.put(SESSION_CHALLENGE, (random_string()?, answer));
    Ok(Response::new(image)
        .with_header("content-type", "image/png")
        .with_header("cache-control", "no-store"))
}

async fn login(req: Request) -> laravel::Result<Response> {
    if accounts::current(&req).await?.is_some() {
        return Ok(Redirect::to(accounts::destination(&req).await?).with_status(302));
    }
    pear::render(&req, "system/login.html", json!({})).await
}

async fn authenticate(auth: Auth<User>, mut req: Request) -> laravel::Result<Response> {
    req.load_input().await?;
    let form = form_urlencoded::parse(req.content().map_or(&[][..], |b| b.as_ref())).collect::<HashMap<_, _>>();
    let value = |key: &str| form.get(key).map(|v| v.as_ref()).unwrap_or("");
    let username = value("username");
    let password = value("password");
    let captcha = form.get("captcha").map(|v| v.as_ref());
    if username.is_empty() || password.is_empty() || captcha == Some("") {
        return Ok(result(false, "用户名或密码没有输入"));
    }
    let session = req.session()?;
    let Some((id, expected)) = session.pull::<(String, String)>(SESSION_CHALLENGE) else {
        return Ok(result(false, "参数错误"));
    };
    if !laravel::cache::add(&format!("pear:challenge:used:{id}"), true, 7.days()).await? {
        return Ok(result(false, "参数错误"));
    }
    if !captcha.is_some_and(|s| s.eq_ignore_ascii_case(&expected)) {
        return Ok(result(false, "验证码错误"));
    }
    if rate_limit::attempt(&format!("pear:login:{}", req.ip()), Limit::per_minute(15))
        .await?
        .is_err()
    {
        return Ok(result(false, "请求频率超限，请稍后再试。"));
    }
    let account = accounts::authenticate(username.trim(), password, None).await?;
    if let Some(id) = db::query!("SELECT id FROM admin_user WHERE username={username}")
        .scalar::<i64>()
        .await?
    {
        crate::plugins::audit(&req, id, account.is_some(), Some(username)).await?;
    }
    let Some(account) = account else {
        return Ok(result(false, "用户名或密码错误"));
    };
    accounts::sign_in(&req, &auth, &account, !value("remember-me").is_empty()).await?;
    user(&req).await?;
    let destination = accounts::destination(&req).await?;
    Ok(Json(json!({"success":true,"msg":"登录成功","redirect":destination}))
        .into_response()
        .without_cookie("pear_remember"))
}

async fn logout(auth: Auth<User>) -> laravel::Result<Response> {
    auth.logout().await?;
    Ok(result(true, "注销成功").without_cookie("pear_remember"))
}

async fn index(req: Request) -> laravel::Result<Response> {
    if let Some(template) = crate::plugins::homepage() {
        return pear::render(&req, template, json!({})).await;
    }
    dashboard(req).await
}

async fn dashboard(req: Request) -> laravel::Result<Response> {
    let Some(user) = user(&req).await? else {
        return Ok(login_redirect(&req));
    };
    pear::render(&req, "system/index.html", json!({"user":user})).await
}

async fn welcome(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/analysis/main.html", json!({})).await
}

async fn messages() -> Json<Value> {
    Json(serde_json::from_str(include_str!("../../../resources/pear/auth/messages.json")).expect("bundled messages"))
}

async fn config() -> Json<Value> {
    Json(json!({
        "logo":{"title":"Pear Admin","image":"/static/system/admin/images/logo.png"},
        "menu":{"data":"/system/rights/menu","collaspe":false,"accordion":true,"method":"GET","control":false,
            "controlWidth":500,"select":"0","async":true},
        "tab":{"enable":true,"keepState":true,"session":true,"preload":false,"max":30,
            "index":{"id":"10","href":"/system/rights/welcome","title":"首页"}},
        "theme":{"defaultColor":"2","defaultMenu":"dark-theme","allowCustom":true},
        "colors":[{"id":"1","color":"#2d8cf0"},{"id":"2","color":"#5FB878"},{"id":"3","color":"#1E9FFF"},
            {"id":"4","color":"#FFB800"},{"id":"5","color":"darkgray"}],
        "links":[{"icon":"layui-icon layui-icon-auz","title":"官方网站","href":"http://www.pearadmin.com"},
            {"icon":"layui-icon layui-icon-auz","title":"开发文档","href":"http://www.pearadmin.com"},
            {"icon":"layui-icon layui-icon-auz","title":"开源地址","href":"https://gitee.com/Jmysy/Pear-Admin-Layui"}],
        "other":{"keepLoad":0,"autoHead":false},"header":{"message":"/system/rights/message"}
    }))
}

async fn menu(req: Request) -> laravel::Result<Response> {
    let Some(user) = user(&req).await? else {
        return Ok(login_redirect(&req));
    };
    let admin = user["is_root"] == 1;
    let id = user["id"].as_i64().or_abort(500)?;
    let rows = db::query!(
        "SELECT to_jsonb(m)::text AS document FROM (
            SELECT p.id, p.name AS title, p.type, p.code, p.url AS href, p.open_type AS \"openType\",
                   p.parent_id, p.icon, p.sort, p.create_time, p.update_time, p.enable
            FROM admin_power p WHERE p.enable = 1 AND ({admin} OR (p.type IN ('0','1') AND EXISTS (
                SELECT 1 FROM admin_role_power rp JOIN admin_role r ON rp.role_id = r.id
                JOIN admin_user_role ur ON ur.role_id = r.id WHERE rp.power_id = p.id AND ur.user_id = {id} AND r.enable = 1
            ))) ORDER BY p.parent_id DESC, p.id DESC
         ) AS m"
    ).select().await?;
    let hidden = crate::plugins::data::hidden_power_ids().await?;
    let mut branches: HashMap<i64, Vec<Value>> = HashMap::new();
    for row in rows {
        let mut node: Value =
            serde_json::from_str(&row.try_get::<String>("document")?).map_err(|_| laravel::abort(500))?;
        let id = node["id"].as_i64().or_abort(500)?;
        if hidden.contains(&id) {
            continue;
        }
        let parent = node["parent_id"].as_i64().or_abort(500)?;
        if let Some(mut children) = branches.remove(&id) {
            children.sort_by_key(|item| item["sort"].as_i64().unwrap_or(0));
            node["children"] = Value::Array(children);
        }
        branches.entry(parent).or_default().push(node);
    }
    let Some(mut roots) = branches.remove(&0) else {
        return Ok(Json(Vec::<Value>::new()).into_response());
    };
    roots.sort_by_key(|node| node["sort"].as_i64().unwrap_or(0));
    Ok(Json(roots).into_response())
}
