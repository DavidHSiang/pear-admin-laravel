use laravel::prelude::*;
use serde_json::{Value, json};

mod dictionary;
mod files;
mod mail_logs;
mod monitor;

pub fn routes(route: &mut Router) {
    dictionary::routes(route);
    files::routes(route);
    mail_logs::routes(route);
    monitor::routes(route);
}

#[laravel::query]
struct Filters {
    page: Option<i64>,
    limit: Option<i64>,
    #[serde(rename = "typeName")]
    type_name: Option<String>,
    #[serde(rename = "typeCode")]
    type_code: Option<String>,
    #[serde(rename = "dictTypeId")]
    dict_type_id: Option<i64>,
    #[serde(rename = "dataId")]
    data_id: Option<i64>,
    receiver: Option<String>,
    subject: Option<String>,
    content: Option<String>,
}

impl Filters {
    fn limit(&self) -> i64 {
        self.limit.unwrap_or(10).clamp(1, 90)
    }

    fn offset(&self) -> i64 {
        self.page
            .unwrap_or(1)
            .max(1)
            .saturating_sub(1)
            .saturating_mul(self.limit())
    }
}

type Api = laravel::Result<Json<Value>>;

fn result(success: bool, msg: &str) -> Json<Value> {
    Json(json!({ "success": success, "msg": msg }))
}

fn table(data: Value, count: i64, limit: i64, message: &str) -> Json<Value> {
    Json(json!({ "code": 0, "msg": message, "count": count, "data": data, "limit": limit }))
}

async fn page(count: laravel::db::Query<'_>, rows: laravel::db::Query<'_>, limit: i64) -> Api {
    let count = count.scalar::<i64>().await?.unwrap_or(0);
    let mut data = Vec::new();
    for row in rows.select().await? {
        let value: String = row.try_get("item")?;
        data.push(serde_json::from_str::<Value>(&value)?);
    }
    Ok(table(Value::Array(data), count, limit, ""))
}

fn json_body(req: &Request) -> laravel::Result<Value> {
    serde_json::from_slice(req.content().map(|b| b.as_ref()).unwrap_or_default())
        .map_err(|err| laravel::Error::new(400, err))
}

fn text_field(input: &Value, key: &str) -> Option<String> {
    let text = match input.get(key)? {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) if n.as_i64() != Some(0) => n.to_string(),
        _ => return None,
    };
    Some(escape(&text))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

fn integer(input: &Value, key: &str) -> Option<i64> {
    let value = input.get(key)?;
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

#[laravel::input]
struct Selection {
    #[serde(default)]
    ids: Vec<i64>,
    id: Option<i64>,
}

fn ids(req: &Request) -> laravel::Result<Vec<i64>> {
    Ok(req.parse::<Selection>()?.ids)
}

use super::pear::render;
