use super::pear;
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

pub fn announce(plugins: &crate::config::services::Pear) {
    for name in plugins.plugins.as_deref().unwrap_or_default().split(',').map(str::trim) {
        if matches!(name, "helloworld" | "realip" | "giftManager" | "replacePage") {
            eprintln!(" * Plugin: Loaded plugin: {name} .");
        }
    }
    if plugins.enabled("helloworld") {
        eprintln!("所有功能初始化之前加载");
    }
}

pub async fn finish() {
    if !pear::plugin_enabled("helloworld") {
        return;
    }
    eprintln!("所有初始化完毕");
    eprintln!("第一个请求来之前加载");
    // The example plugin inspects the department tree at startup, including CLI boots before migration.
    let initialized = db::query!("SELECT to_regclass('admin_dept') IS NOT NULL")
        .scalar::<bool>()
        .await;
    if matches!(initialized, Ok(Some(true)))
        && db::query!("SELECT id FROM admin_dept ORDER BY sort")
            .select()
            .await
            .is_err()
    {
        tracing::warn!("示例插件未能读取部门信息");
    }
}

pub fn routes(route: &mut Router, plugins: &crate::config::services::Pear) {
    if plugins.enabled("helloworld") {
        eprintln!("初始插件初始化视图");
        route.get("/hello_world/", hello);
    }
    if plugins.enabled("giftManager") {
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
}

async fn hello(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "helloworld_index", json!({})).await
}
async fn index(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/gift/main", json!({})).await
}
async fn create(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/gift/add", json!({})).await
}
async fn edit(Params(id): Params<i64>, req: Request) -> laravel::Result<Response> {
    let row = db::query!("SELECT row_to_json(g)::text FROM admin_gift g WHERE id={id}")
        .scalar::<String>()
        .await?;
    let gift: Option<Value> = row.and_then(|value| serde_json::from_str(&value).ok());
    pear::render(&req, "system/gift/edit", json!({"gift":gift})).await
}
#[laravel::query]
struct Filters {
    page: Option<String>,
    limit: Option<String>,
    key: Option<String>,
}
async fn data(Query(f): Query<Filters>) -> laravel::Result<Json<Value>> {
    let page = f.page.and_then(|s| s.parse::<i64>().ok()).unwrap_or(1).max(1);
    let limit = f.limit.and_then(|s| s.parse::<i64>().ok()).unwrap_or(10).clamp(1, 90);
    let offset = (page - 1).saturating_mul(limit);
    let search = format!("%{}%", f.key.unwrap_or_default());
    let count = db::query!("SELECT COUNT(*) FROM admin_gift WHERE key ILIKE {search}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let rows=db::query!("SELECT COALESCE(json_agg(g), '[]')::text FROM (SELECT * FROM admin_gift WHERE key ILIKE {search} ORDER BY id LIMIT {limit} OFFSET {offset}) g").scalar::<String>().await?.unwrap_or_default();
    Ok(Json(
        json!({"msg":"","code":0,"count":count,"data":serde_json::from_str::<Value>(&rows).unwrap_or(json!([])),"limit":limit}),
    ))
}
fn result(msg: &str, success: bool) -> Json<Value> {
    Json(json!({"msg":msg,"success":success}))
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
async fn store(req: Request) -> laravel::Result<Json<Value>> {
    let input: GiftInput =
        serde_json::from_slice(req.content().or_abort(400)?).map_err(|err| laravel::Error::new(400, err))?;
    let Some(flag) = input.enable.and_then(|s| s.parse::<u32>().ok()).map(i64::from) else {
        return Ok(result("参数 enable 错误", false));
    };
    let (key, content) = (input.key, input.content);
    db::query!("INSERT INTO admin_gift (key,content,enable,used) VALUES ({key},{content},{flag},0)")
        .statement()
        .await?;
    Ok(result("添加成功", true))
}
async fn update(req: Request) -> laravel::Result<Json<Value>> {
    let input: GiftInput =
        serde_json::from_slice(req.content().or_abort(400)?).map_err(|err| laravel::Error::new(400, err))?;
    let Some(flag) = input.enable.and_then(|s| s.parse::<u32>().ok()).map(i64::from) else {
        return Ok(result("参数 enable 错误", false));
    };
    let (key, content, gift_id) = (input.key, input.content, id(&input.id.unwrap_or(Value::Null)));
    db::query!("UPDATE admin_gift SET key={key}, content={content}, enable={flag}, used=0 WHERE id={gift_id}")
        .statement()
        .await?;
    Ok(result("编辑成功", true))
}
async fn toggle(v: Value, flag: i64) -> laravel::Result<Json<Value>> {
    let gift_id = id(&v["id"]);
    let updated = db::query!("UPDATE admin_gift SET enable={flag} WHERE id={gift_id}")
        .update()
        .await?;
    Ok(result(
        match (flag, updated > 0) {
            (1, true) => "启用成功",
            (1, false) => "启用失败",
            (_, true) => "禁用成功",
            _ => "禁用失败",
        },
        true,
    ))
}
async fn enable(Json(v): Json<Value>) -> laravel::Result<Json<Value>> {
    toggle(v, 1).await
}
async fn disable(Json(v): Json<Value>) -> laravel::Result<Json<Value>> {
    toggle(v, 0).await
}
async fn destroy(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let n = db::query!("DELETE FROM admin_gift WHERE id={id}").delete().await?;
    Ok(result(if n > 0 { "删除成功" } else { "删除失败" }, true))
}
