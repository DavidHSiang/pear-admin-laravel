use crate::plugins::support::escape;
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};
use url::form_urlencoded;

pub(super) async fn record(req: &Request, uid: i64, success: bool, username: Option<&str>) -> laravel::Result<()> {
    let description = username.map(escape).unwrap_or_else(|| audit_description(req));
    write_entry(req, uid, success, description).await
}

pub(super) async fn delivery_failed(req: &Request, uid: i64, err: &str) -> laravel::Result<()> {
    let reason = escape(&err.chars().take(2048).collect::<String>());
    write_entry(req, uid, false, format!("发送日志失败：{reason}")).await
}

async fn write_entry(req: &Request, uid: i64, success: bool, description: String) -> laravel::Result<()> {
    let method = req.method().as_str().to_owned();
    let path = req.path().to_owned();
    let ip = crate::plugins::client_ip(req).to_string();
    let agent = escape(req.header("user-agent").unwrap_or(""));
    let success = i64::from(success);
    db::query!(
        "INSERT INTO admin_admin_log(method, url, ip, user_agent, `desc`, uid, success, create_time)
         VALUES ({method}, {path}, {ip}, {agent}, {description}, {uid}, {success}, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(())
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
