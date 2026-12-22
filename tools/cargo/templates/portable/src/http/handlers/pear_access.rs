//! Pear's organization, account, and authorization management endpoints.
use std::collections::HashMap;

use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::pear::render;

mod departments;
mod powers;
mod roles;
mod users;

type PageResult = laravel::Result<Response>;
type ApiResult = laravel::Result<Json<Value>>;

pub fn routes(route: &mut Router) {
    departments::routes(route);
    powers::routes(route);
    roles::routes(route);
    users::routes(route);
}

fn message(success: bool, msg: &str) -> Json<Value> {
    Json(json!({ "success": success, "msg": msg }))
}

fn changed(rows: u64, success: &str, failure: &str) -> Json<Value> {
    message(rows > 0, if rows > 0 { success } else { failure })
}

async fn updated(
    table: &'static str,
    id: impl Into<Option<i64>>,
    rows: u64,
    success: &str,
    failure: &str,
) -> ApiResult {
    // On MySQL, saving unchanged fields can affect zero rows even when the record exists.
    if rows == 0
        && crate::portable::mysql()
        && let Some(id) = id.into()
    {
        let found = db::table(table).filter(db::col("id").eq(id)).exists().await?;
        return Ok(changed(u64::from(found), success, failure));
    }
    Ok(changed(rows, success, failure))
}

struct TableItem(Value);

impl db::FromRow for TableItem {
    fn from_row(row: &db::Row) -> laravel::Result<Self> {
        crate::portable::row(row).map(Self)
    }
}

#[laravel::query]
struct Filters {
    page: Option<i64>,
    limit: Option<i64>,
    realname: Option<String>,
    username: Option<String>,
    #[serde(rename = "deptId")]
    dept_id: Option<i64>,
    #[serde(rename = "roleName")]
    role_name: Option<String>,
    #[serde(rename = "roleCode")]
    role_code: Option<String>,
}

impl Filters {
    fn limit(&self) -> i64 {
        self.limit.unwrap_or(10).min(90)
    }

    async fn page(&self, query: db::Builder) -> laravel::Result<(Vec<Value>, i64)> {
        let limit = if self.limit() < 1 { 20 } else { self.limit() };
        let offset = (self.page.unwrap_or(1).max(1) - 1).saturating_mul(limit);
        let total = query.count().await?;
        let items = query
            .limit(limit as u64)
            .offset(offset as u64)
            .get::<TableItem>()
            .await?;
        Ok((items.into_iter().map(|item| item.0).collect(), total as i64))
    }

    fn table(&self, rows: Value, count: i64, msg: &str) -> Json<Value> {
        Json(json!({ "data": rows, "count": count, "msg": msg, "code": 0, "limit": self.limit() }))
    }
}

fn body(request: &Request) -> laravel::Result<Value> {
    serde_json::from_slice(request.content().or_abort(400)?)
        .ok()
        .filter(Value::is_object)
        .or_abort(400)
}

// The original JSON forms send integers both as strings and numbers.
fn field(body: &Value, key: &str) -> Option<String> {
    match &body[key] {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

fn text(body: &Value, key: &str) -> Option<String> {
    field(body, key).map(|value| escaped(&value))
}

fn integer(body: &Value, key: &str) -> Option<i64> {
    field(body, key).and_then(|v| v.parse().ok())
}

fn nonnegative(body: &Value, key: &str) -> Option<i64> {
    let value = field(body, key)?;
    value
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| value.parse().ok())
        .flatten()
}

fn csv_ids(value: &str) -> Vec<i64> {
    value.split(',').filter_map(|s| s.trim().parse().ok()).collect()
}

#[laravel::input]
struct BatchIds {
    #[serde(default)]
    ids: Vec<String>,
}

enum Ids {
    Valid(Vec<i64>),
    Empty,
    Invalid,
}

impl BatchIds {
    fn checked(self) -> Ids {
        if self.ids.is_empty() {
            return Ids::Empty;
        }
        let ids: Option<Vec<i64>> = self
            .ids
            .iter()
            .map(|s| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten())
            .collect();
        ids.map_or(Ids::Invalid, Ids::Valid)
    }
}

fn flat_tree(rows: Value) -> Json<Value> {
    Json(json!({ "status": { "code": 200, "message": "默认" }, "data": rows }))
}

// Only descendants of top-level nodes are displayed. Orphans in the source
// database remain accessible through the flat selector, as in Pear.
fn nested_tree(rows: Vec<Value>) -> Value {
    let mut children: HashMap<i64, Vec<Value>> = HashMap::new();
    for row in rows {
        children
            .entry(row["parent_id"].as_i64().unwrap_or(0))
            .or_default()
            .push(row);
    }
    fn attach(parent: i64, children: &mut HashMap<i64, Vec<Value>>) -> Vec<Value> {
        children
            .remove(&parent)
            .unwrap_or_default()
            .into_iter()
            .map(|mut row| {
                let id = row["id"].as_i64().expect("database id");
                row["children"] = Value::Array(attach(id, children));
                row
            })
            .collect()
    }
    Value::Array(attach(0, &mut children))
}
