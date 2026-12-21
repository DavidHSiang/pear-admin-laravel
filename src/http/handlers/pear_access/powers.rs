use crate::plugins::data::hidden_power_ids;
use laravel::db;

use super::*;

pub(super) fn routes(route: &mut Router) {
    route.get("/system/power/", index);
    route.post("/system/power/data", data);
    route.get("/system/power/add", create);
    route.get("/system/power/selectParent", select_parent);
    route.post("/system/power/save", store);
    route.get("/system/power/edit/{id}", edit);
    route.put("/system/power/update", update);
    route.put("/system/power/enable", enable);
    route.put("/system/power/disable", disable);
    route.delete("/system/power/remove/{id}", destroy);
    route.delete("/system/power/batchRemove", destroy_many);
}

async fn index(request: Request) -> PageResult {
    render(&request, "system/power/main.html", json!({})).await
}
async fn create(request: Request) -> PageResult {
    render(&request, "system/power/add.html", json!({})).await
}

async fn data(Query(filters): Query<Filters>) -> ApiResult {
    let mut rows: Vec<Value> = db::query!("SELECT to_jsonb(p) AS item FROM admin_power p ORDER BY id")
        .select()
        .await?
        .into_iter()
        .map(|row| row.try_get("item"))
        .collect::<laravel::Result<_>>()?;
    let hidden = hidden_power_ids().await?;
    rows.retain(|row| row["id"].as_i64().is_none_or(|id| !hidden.contains(&id)));
    Ok(filters.table(nested_tree(rows), 0, "请求成功"))
}

pub(super) async fn selection() -> laravel::Result<Vec<Value>> {
    let mut rows: Vec<Value> = db::query!(
        r#"SELECT row_to_json(node) AS item FROM (
        SELECT id::text AS "powerId",name AS "powerName",type AS "powerType",url AS "powerUrl",
        open_type AS "openType",parent_id::text AS "parentId",icon,sort,create_time,update_time,enable
        FROM admin_power ORDER BY id) node"#
    )
    .select()
    .await?
    .into_iter()
    .map(|row| row.try_get("item"))
    .collect::<laravel::Result<_>>()?;
    let hidden = hidden_power_ids().await?;
    rows.retain(|row| {
        row["powerId"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .is_none_or(|id| !hidden.contains(&id))
    });
    Ok(rows)
}

async fn select_parent() -> ApiResult {
    let mut rows = selection().await?;
    rows.push(json!({"powerId":0,"powerName":"顶级权限","parentId":-1}));
    Ok(flat_tree(Value::Array(rows)))
}

async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    if hidden_power_ids().await?.contains(&id) {
        return Err(laravel::abort(404));
    }
    let power = db::query!("SELECT to_jsonb(p) FROM admin_power p WHERE id={id}")
        .scalar::<Value>()
        .await?
        .or_abort(404)?;
    let parts: Vec<_> = power["icon"].as_str().unwrap_or_default().split_whitespace().collect();
    let icon = if parts.len() == 2 { Some(parts[1]) } else { None };
    render(&request, "system/power/edit.html", json!({"power":power,"icon":icon})).await
}

struct Power {
    icon: Option<String>,
    open_type: Option<String>,
    parent: Option<i64>,
    code: Option<String>,
    name: Option<String>,
    kind: Option<String>,
    url: Option<String>,
}
impl Power {
    fn from_form(form: &Value) -> Self {
        Self {
            icon: text(form, "icon"),
            open_type: text(form, "openType"),
            parent: integer(form, "parentId"),
            code: text(form, "powerCode"),
            name: text(form, "powerName"),
            kind: text(form, "powerType"),
            url: text(form, "powerUrl"),
        }
    }
}

async fn store(request: Request) -> ApiResult {
    let form = body(&request)?;
    let Some(sort) = nonnegative(&form, "sort") else {
        return Ok(message(false, "参数 sort 需为整数"));
    };
    let p = Power::from_form(&form);
    db::query!("INSERT INTO admin_power (icon,open_type,parent_id,code,name,type,url,sort,create_time,update_time)
        VALUES ({p.icon},{p.open_type},{p.parent},{p.code},{p.name},{p.kind},{p.url},{sort},localtimestamp,localtimestamp)")
        .insert().await?;
    Ok(message(true, "权限添加成功"))
}
async fn update(request: Request) -> ApiResult {
    let form = body(&request)?;
    let Some(sort) = nonnegative(&form, "sort") else {
        return Ok(message(false, "参数 sort 需为整数"));
    };
    let hidden = hidden_power_ids().await?;
    let id = integer(&form, "powerId");
    if id.is_some_and(|id| hidden.contains(&id)) {
        return Err(laravel::abort(404));
    }
    let p = Power::from_form(&form);
    let n = db::query!(
        "UPDATE admin_power SET icon={p.icon},open_type={p.open_type},parent_id={p.parent},code={p.code},
        name={p.name},type={p.kind},url={p.url},sort={sort},update_time=localtimestamp WHERE id={id}"
    )
    .update()
    .await?;
    Ok(changed(n, "更新权限成功", "更新权限失败"))
}
async fn set_status(request: Request, enabled: i64) -> ApiResult {
    let id = integer(&body(&request)?, "powerId");
    if id.is_none() && enabled == 1 {
        return Ok(message(false, "数据错误"));
    }
    let n = db::query!("UPDATE admin_power SET enable={enabled},update_time=localtimestamp WHERE id={id}")
        .update()
        .await?;
    Ok(changed(n, if enabled == 1 { "启用成功" } else { "禁用成功" }, "出错啦"))
}
async fn enable(request: Request) -> ApiResult {
    set_status(request, 1).await
}
async fn disable(request: Request) -> ApiResult {
    set_status(request, 0).await
}

async fn remove(ids: Vec<i64>) -> laravel::Result<u64> {
    let hidden = hidden_power_ids().await?;
    if ids.iter().any(|id| hidden.contains(id)) {
        return Err(laravel::abort(404));
    }
    let mut tx = db::begin().await?;
    db::query!(tx, "DELETE FROM admin_role_power WHERE power_id IN ({...ids})")
        .delete()
        .await?;
    let n = db::query!(tx, "DELETE FROM admin_power WHERE id IN ({...ids})")
        .delete()
        .await?;
    tx.commit().await?;
    Ok(n)
}
async fn destroy(Params(id): Params<i64>) -> ApiResult {
    Ok(changed(remove(vec![id]).await?, "删除成功", "删除失败"))
}
async fn destroy_many(request: Request) -> ApiResult {
    match request.parse::<BatchIds>()?.checked() {
        Ids::Valid(ids) => {
            remove(ids).await?;
            Ok(message(true, "批量删除成功"))
        }
        Ids::Empty => Ok(message(false, "未提供删除 ID")),
        Ids::Invalid => Ok(message(false, "参数提供错误")),
    }
}
