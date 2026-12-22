use crate::http::handlers::pear;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, page, page_bounds, result};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

mod commands;

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    commands: Some(commands::register),
    ..Hooks::EMPTY
};

fn routes(route: &mut Router) {
    route.get("/system/gift/", index);
    route.get("/system/gift/add", create);
    route.get("/system/gift/data", data);
    route.get("/system/gift/edit/{id}", edit);
    route.post("/system/gift/save", store);
    route.post("/system/gift/update", update);
    route.put("/system/gift/enable", enable);
    route.put("/system/gift/disable", disable);
    route.delete("/system/gift/remove/{id}", destroy);
}

async fn index(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/gift/main", json!({})).await
}

async fn create(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/gift/add", json!({})).await
}

async fn edit(Params(id): Params<i64>, req: Request) -> laravel::Result<Response> {
    let gift = db::query!("SELECT * FROM admin_gift WHERE id={id}")
        .select_one()
        .await?
        .as_ref()
        .map(crate::portable::row)
        .transpose()?;
    pear::render(&req, "system/gift/edit", json!({"gift":gift})).await
}

#[laravel::query]
struct Filters {
    page: Option<i64>,
    limit: Option<i64>,
    key: Option<String>,
}

async fn data(Query(f): Query<Filters>) -> Api {
    let (limit, offset) = page_bounds(f.page, f.limit);
    let search = format!("%{}%", f.key.unwrap_or_default());
    page(
        db::query!("SELECT count(*) FROM admin_gift WHERE lower(`key`) LIKE lower({search})"),
        db::query!(
            "SELECT * FROM admin_gift
             WHERE lower(`key`) LIKE lower({search}) ORDER BY id LIMIT {limit} OFFSET {offset}"
        ),
        limit,
    )
    .await
}

fn id(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

#[derive(serde::Deserialize)]
struct GiftInput {
    id: Option<Value>,
    key: Option<String>,
    content: Option<String>,
    enable: Option<String>,
}

async fn store(req: Request) -> Api {
    let input: GiftInput =
        serde_json::from_slice(req.content().or_abort(400)?).map_err(|err| laravel::Error::new(400, err))?;
    let Some(flag) = input.enable.and_then(|s| s.parse::<u32>().ok()).map(i64::from) else {
        return Ok(result(false, "参数 enable 错误"));
    };
    let (key, content) = (input.key, input.content);
    db::query!("INSERT INTO admin_gift (`key`,content,enable,used) VALUES ({key},{content},{flag},0)")
        .statement()
        .await?;
    Ok(result(true, "添加成功"))
}

async fn update(req: Request) -> Api {
    let input: GiftInput =
        serde_json::from_slice(req.content().or_abort(400)?).map_err(|err| laravel::Error::new(400, err))?;
    let Some(flag) = input.enable.and_then(|s| s.parse::<u32>().ok()).map(i64::from) else {
        return Ok(result(false, "参数 enable 错误"));
    };
    let (key, content, gift_id) = (input.key, input.content, id(&input.id.unwrap_or(Value::Null)));
    db::query!("UPDATE admin_gift SET `key`={key}, content={content}, enable={flag}, used=0 WHERE id={gift_id}")
        .statement()
        .await?;
    Ok(result(true, "编辑成功"))
}

async fn toggle(v: Value, flag: i64) -> Api {
    let gift_id = id(&v["id"]);
    let updated = db::query!("UPDATE admin_gift SET enable={flag} WHERE id={gift_id}")
        .update()
        .await?;
    let found = updated > 0
        || (crate::portable::mysql()
            && db::query!("SELECT id FROM admin_gift WHERE id={gift_id}")
                .scalar::<i64>()
                .await?
                .is_some());
    Ok(result(
        true,
        match (flag, found) {
            (1, true) => "启用成功",
            (1, false) => "启用失败",
            (_, true) => "禁用成功",
            _ => "禁用失败",
        },
    ))
}

async fn enable(Json(v): Json<Value>) -> Api {
    toggle(v, 1).await
}

async fn disable(Json(v): Json<Value>) -> Api {
    toggle(v, 0).await
}

async fn destroy(Params(id): Params<i64>) -> Api {
    let n = db::query!("DELETE FROM admin_gift WHERE id={id}").delete().await?;
    Ok(result(true, if n > 0 { "删除成功" } else { "删除失败" }))
}
