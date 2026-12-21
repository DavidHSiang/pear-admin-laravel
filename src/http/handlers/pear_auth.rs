mod challenge;

use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU32;

use laravel::cookie::Cookie;
use laravel::db;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use ring::{
    digest, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use url::form_urlencoded;

use super::pear;

const LOGIN: &str = "/system/passport/login";
const REMEMBER: &str = "pear_remember";
const SESSION_USER: &str = "pear.user_id";
const SESSION_RIGHTS: &str = "pear.permissions";
const SESSION_CHALLENGE: &str = "pear.challenge";

pub fn routes(routes: &mut Router) {
    routes.get("/", index);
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

fn random_string() -> laravel::Result<String> {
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

fn remember_digest(cookie: &str) -> Option<String> {
    (cookie.len() == 64 && cookie.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| hex(digest::digest(&digest::SHA256, cookie.as_bytes()).as_ref()))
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
    rows.iter().map(|row| row.try_get("code")).collect()
}

pub async fn user(req: &Request) -> laravel::Result<Option<Value>> {
    let session = req.session()?;
    let id = if let Some(id) = session.get::<i64>(SESSION_USER) {
        id
    } else {
        let Some(key) = req.cookie(REMEMBER).as_deref().and_then(remember_digest) else {
            return Ok(None);
        };
        let Some(record) = db::query!(
            "SELECT user_id FROM pear_remember_sessions WHERE token_hash = {key} AND expires_at > CURRENT_TIMESTAMP"
        )
        .select_one()
        .await?
        else {
            return Ok(None);
        };
        let id: i64 = record.try_get("user_id")?;
        session.regenerate()?;
        session.put(SESSION_USER, id);
        session.put(SESSION_RIGHTS, permission_codes(id).await?);
        id
    };
    let Some(record) =
        db::query!("SELECT (to_jsonb(u) - 'password_hash')::text AS document FROM admin_user u WHERE id = {id}")
            .select_one()
            .await?
    else {
        session.forget(SESSION_USER);
        session.forget(SESSION_RIGHTS);
        return Ok(None);
    };
    let mut profile: Value =
        serde_json::from_str(&record.try_get::<String>("document")?).map_err(|_| laravel::abort(500))?;
    profile["permissions"] = json!(session.get::<Vec<String>>(SESSION_RIGHTS).unwrap_or_default());
    Ok(Some(profile))
}

pub async fn allowed(user: &Value, code: &str) -> laravel::Result<bool> {
    Ok(user["username"] == "admin"
        || user["permissions"]
            .as_array()
            .is_some_and(|v| v.iter().any(|p| p == code)))
}

pub async fn permissions(req: &Request) -> laravel::Result<Vec<String>> {
    let Some(user) = user(req).await? else {
        return Ok(vec![]);
    };
    if user["username"] == "admin" {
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

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

fn sensitive(name: &str) -> bool {
    let key = name.to_ascii_lowercase();
    ["password", "passwd", "pass", "token", "secret", "captcha", "cookie"]
        .iter()
        .any(|needle| key.contains(needle))
}

fn redact(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, v) in map {
                if sensitive(k) {
                    *v = Value::String("[已隐藏]".into());
                } else {
                    redact(v);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

fn quote_text(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let value = value
        .replace('\\', "\\\\")
        .replace(quote, &format!("\\{quote}"))
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    format!("{quote}{value}{quote}")
}

fn audit_value(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::String(s) => quote_text(s),
        Value::Number(n) => n.to_string(),
        Value::Array(items) => format!("[{}]", items.iter().map(audit_value).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", quote_text(k), audit_value(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn audit_description(req: &Request) -> String {
    let content_type = req.header("content-type").unwrap_or("").split(';').next().unwrap_or("");
    let mut body = if content_type == "application/json" {
        req.content()
            .and_then(|b| serde_json::from_slice(b).ok())
            .unwrap_or_else(|| json!({}))
    } else {
        let mut form = serde_json::Map::new();
        let fields = req
            .content()
            .filter(|_| content_type == "application/x-www-form-urlencoded");
        for (key, value) in form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
            .chain(fields.into_iter().flat_map(|b| form_urlencoded::parse(b)))
        {
            form.entry(key.into_owned())
                .or_insert_with(|| Value::String(value.into_owned()));
        }
        Value::Object(form)
    };
    redact(&mut body);
    escape(&audit_value(&body).chars().take(2048).collect::<String>())
}

async fn audit(req: &Request, uid: i64, success: bool, description: &str) -> laravel::Result<()> {
    let method = req.method().as_str().to_owned();
    let path = req.path().to_owned();
    let peer = req.ip();
    let ip = if pear::plugin_enabled("realip") && peer.is_loopback() {
        [
            "http_x_forwarded_for",
            "http_client_ip",
            "remote_addr",
            "x-forwarded-for",
        ]
        .into_iter()
        .filter_map(|h| req.header(h))
        .flat_map(|v| v.split(','))
        .find_map(|v| v.trim().parse::<IpAddr>().ok())
        .unwrap_or(peer)
    } else {
        peer
    }
    .to_string();
    let agent = escape(req.header("user-agent").unwrap_or(""));
    let success = i64::from(success);
    db::query!(
        "INSERT INTO admin_admin_log(method, url, ip, user_agent, \"desc\", uid, success, create_time)
         VALUES ({method}, {path}, {ip}, {agent}, {description}, {uid}, {success}, LOCALTIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(())
}

#[middleware]
pub async fn guard(mut req: Request, next: Next) -> laravel::Result<Response> {
    if req.path() == "/" && matches!(req.method().as_str(), "GET" | "HEAD") && pear::plugin_enabled("replacePage") {
        return Ok(next.run(req).await);
    }
    let Some(policy) = pear::policy(req.method().as_str(), req.path()) else {
        return Ok(next.run(req).await);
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
        return if policy.login || policy.permission.is_some() {
            Ok(login_redirect(&req))
        } else {
            Ok(next.run(req).await)
        };
    };
    let granted = match policy.permission {
        Some(code) => allowed(&profile, code).await?,
        None => true,
    };
    if policy.audit {
        req.load_input().await?;
        audit(
            &req,
            profile["id"].as_i64().or_abort(500)?,
            granted,
            &audit_description(&req),
        )
        .await?;
    }
    if !granted {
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
    if user(&req).await?.is_some() {
        return Ok(Redirect::to("/").with_status(302));
    }
    pear::render(&req, "system/login.html", json!({})).await
}

async fn authenticate(mut req: Request) -> laravel::Result<Response> {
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
    let Some(account) =
        db::query!("SELECT id, username, enable, password_hash FROM admin_user WHERE username = {username}")
            .select_one()
            .await?
    else {
        return Ok(result(false, "不存在的用户"));
    };
    if account.try_get::<i64>("enable")? == 0 {
        return Ok(result(false, "用户被暂停使用"));
    }
    let id: i64 = account.try_get("id")?;
    let encoded: String = account.try_get("password_hash")?;
    let plain = password.to_owned();
    let valid = tokio::task::spawn_blocking(move || verify_password(&encoded, &plain))
        .await
        .map_err(|_| laravel::abort(500))?;
    audit(&req, id, valid, &escape(username)).await?;
    if !valid {
        return Ok(result(false, "用户名或密码错误"));
    }
    session.regenerate()?;
    session.put(SESSION_USER, id);
    session.put(SESSION_RIGHTS, permission_codes(id).await?);
    let response = result(true, "登录成功");
    forget_remembered(&req).await?;
    if value("remember-me").is_empty() {
        return Ok(response.without_cookie(REMEMBER));
    }
    let token = random_string()?;
    let key = remember_digest(&token).expect("generated token");
    db::query!(
        "INSERT INTO pear_remember_sessions (token_hash, user_id, expires_at)
                VALUES ({key}, {id}, CURRENT_TIMESTAMP + interval '365 days')"
    )
    .insert()
    .await?;
    Ok(response.with_cookie(Cookie::new(REMEMBER, token).max_age(365.days())))
}

async fn forget_remembered(req: &Request) -> laravel::Result<()> {
    if let Some(key) = req.cookie(REMEMBER).as_deref().and_then(remember_digest) {
        db::query!("DELETE FROM pear_remember_sessions WHERE token_hash = {key}")
            .delete()
            .await?;
    }
    Ok(())
}

async fn logout(req: Request) -> laravel::Result<Response> {
    if user(&req).await?.is_none() {
        return Ok(login_redirect(&req));
    }
    forget_remembered(&req).await?;
    req.session()?.invalidate()?;
    Ok(result(true, "注销成功").without_cookie(REMEMBER))
}

async fn index(req: Request) -> laravel::Result<Response> {
    if let Some(response) = pear::replacement_page(&req).await? {
        return Ok(response);
    }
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
    let admin = user["username"] == "admin";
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
    let mut branches: HashMap<i64, Vec<Value>> = HashMap::new();
    for row in rows {
        let mut node: Value =
            serde_json::from_str(&row.try_get::<String>("document")?).map_err(|_| laravel::abort(500))?;
        let id = node["id"].as_i64().or_abort(500)?;
        let parent = node["parent_id"].as_i64().or_abort(500)?;
        if let Some(mut children) = branches.remove(&id) {
            children.sort_by_key(|item| item["sort"].as_i64().unwrap_or(0));
            node["children"] = Value::Array(children);
        }
        branches.entry(parent).or_default().push(node);
    }
    let Some(mut roots) = branches.remove(&0) else {
        return error_page(&req, 500).await;
    };
    roots.sort_by_key(|node| node["sort"].as_i64().unwrap_or(0));
    Ok(Json(roots).into_response())
}
