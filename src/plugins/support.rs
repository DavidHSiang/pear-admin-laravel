//! HTTP helpers shared by Pear plug-ins.
use laravel::prelude::*;
use serde_json::{Value, json};

#[laravel::query]
pub struct Pagination {
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

pub fn page_bounds(page: Option<i64>, limit: Option<i64>) -> (i64, i64) {
    let limit = limit.unwrap_or(10).clamp(1, 90);
    let offset = page.unwrap_or(1).max(1).saturating_sub(1).saturating_mul(limit);
    (limit, offset)
}

pub type Api = laravel::Result<Json<Value>>;

pub fn result(success: bool, msg: &str) -> Json<Value> {
    Json(json!({ "success": success, "msg": msg }))
}

pub fn table(data: Value, count: i64, limit: i64, message: &str) -> Json<Value> {
    Json(json!({ "code": 0, "msg": message, "count": count, "data": data, "limit": limit }))
}

pub async fn page(count: laravel::db::Query<'_>, rows: laravel::db::Query<'_>, limit: i64) -> Api {
    let count = count.scalar::<i64>().await?.unwrap_or(0);
    let mut data = Vec::new();
    for row in rows.select().await? {
        let value: String = row.try_get("item")?;
        data.push(serde_json::from_str::<Value>(&value)?);
    }
    Ok(table(Value::Array(data), count, limit, ""))
}

pub fn json_body(req: &Request) -> laravel::Result<Value> {
    serde_json::from_slice(req.content().map(|b| b.as_ref()).unwrap_or_default())
        .map_err(|err| laravel::Error::new(400, err))
}

pub fn text_field(input: &Value, key: &str) -> Option<String> {
    let text = match input.get(key)? {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) if n.as_i64() != Some(0) => n.to_string(),
        _ => return None,
    };
    Some(escape(&text))
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

#[laravel::input]
pub struct Selection {
    #[serde(default)]
    ids: Vec<i64>,
    pub id: Option<i64>,
}

pub fn ids(req: &Request) -> laravel::Result<Vec<i64>> {
    Ok(req.parse::<Selection>()?.ids)
}
