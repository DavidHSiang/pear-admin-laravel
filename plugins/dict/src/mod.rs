use crate::http::handlers::pear::render;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, escape, ids, json_body, page, page_bounds, result, text_field};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    ..Hooks::EMPTY
};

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
}

fn integer(input: &Value, key: &str) -> Option<i64> {
    let value = input.get(key)?;
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn routes(r: &mut Router) {
    r.get("/system/dict/", index);
    r.get("/system/dict/dictType/data", types);
    r.get("/system/dict/dictType/add", type_form);
    r.post("/system/dict/dictType/save", create_type);
    r.get("/system/dict/dictType/edit", edit_type);
    r.put("/system/dict/dictType/update", update_type);
    r.put("/system/dict/dictType/enable", enable_type);
    r.put("/system/dict/dictType/disable", disable_type);
    r.delete("/system/dict/dictType/remove/{id}", delete_type);
    r.get("/system/dict/dictData/data", entries);
    r.get("/system/dict/dictData/add", entry_form);
    r.post("/system/dict/dictData/save", create_entry);
    r.get("/system/dict/dictData/edit", edit_entry);
    r.put("/system/dict/dictData/update", update_entry);
    r.put("/system/dict/dictData/enable", enable_entry);
    r.put("/system/dict/dictData/disable", disable_entry);
    r.delete("/system/dict/dictData/remove/{id}", delete_entry);
    r.delete("/system/dict/dictData/batchRemoveDictType", delete_types);
    r.delete("/system/dict/dictData/batchRemoveDictData", delete_entries);
}

async fn index(req: Request) -> laravel::Result<Response> {
    render(&req, "system/dict/main.html", json!({})).await
}

async fn types(Query(q): Query<Filters>) -> Api {
    let search = escape(q.type_name.as_deref().unwrap_or_default());
    let (limit, offset) = page_bounds(q.page, q.limit);
    page(
        db::query!(
            "SELECT count(*) FROM admin_dict_type WHERE strpos(lower(coalesce(type_name,'')),lower({search}::text))>0"
        ),
        db::query!(
            r#"SELECT row_to_json(t)::text AS item FROM
            (SELECT id::text AS id, type_name AS "typeName", type_code AS "typeCode", description,
             create_time::text AS "createTime", update_time::text AS "updateName", enable::text AS enable
             FROM admin_dict_type WHERE strpos(lower(coalesce(type_name,'')),lower({search}::text))>0
             ORDER BY admin_dict_type.id LIMIT {limit} OFFSET {offset}) t"#
        ),
        limit,
    )
    .await
}

async fn type_form(req: Request) -> laravel::Result<Response> {
    render(&req, "system/dict/add.html", json!({})).await
}

async fn edit_type(Query(q): Query<Filters>, req: Request) -> laravel::Result<Response> {
    let id = q.dict_type_id;
    let row = db::query!("SELECT row_to_json(t)::text FROM admin_dict_type t WHERE id={id}")
        .scalar::<String>()
        .await?;
    let item: Value = serde_json::from_str(row.as_deref().unwrap_or("null"))?;
    render(&req, "system/dict/edit.html", json!({"dict_type": item})).await
}

async fn entry_form(Query(q): Query<Filters>, req: Request) -> laravel::Result<Response> {
    render(&req, "system/dict/data/add.html", json!({"type_code": q.type_code})).await
}

async fn edit_entry(Query(q): Query<Filters>, req: Request) -> laravel::Result<Response> {
    let id = q.data_id;
    let row = db::query!("SELECT row_to_json(t)::text FROM admin_dict_data t WHERE id={id}")
        .scalar::<String>()
        .await?;
    let item: Value = serde_json::from_str(row.as_deref().unwrap_or("null"))?;
    render(&req, "system/dict/data/edit.html", json!({"dict_data":item})).await
}

async fn create_type(req: Request) -> Api {
    let input = json_body(&req)?;
    let token = input
        .get("csrf_token")
        .or_else(|| input.get("_token"))
        .and_then(Value::as_str);
    if token != Some(laravel::session::csrf_token()?.as_str()) {
        return Ok(result(false, "非法请求"));
    }
    let (Some(name), Some(code), Some(enable)) = (
        text_field(&input, "typeName"),
        text_field(&input, "typeCode"),
        integer(&input, "enable"),
    ) else {
        return Ok(result(false, "参数提供不足"));
    };
    let description = text_field(&input, "description");
    // SQLite reuses a deleted highest ROWID. Serialize allocation with this table's writes.
    let mut tx = db::begin().await?;
    db::query!(tx, "LOCK TABLE admin_dict_type IN SHARE ROW EXCLUSIVE MODE")
        .statement()
        .await?;
    db::query!(
        tx,
        "INSERT INTO admin_dict_type(id,type_name,type_code,description,enable,create_time,update_time)
         SELECT setval('admin_dict_type_id_seq', COALESCE(MAX(id), 0) + 1),
                {name},{code},{description},{enable},localtimestamp,localtimestamp
         FROM admin_dict_type"
    )
    .insert()
    .await?;
    tx.commit().await?;
    Ok(result(true, "增加成功"))
}

async fn update_type(req: Request) -> Api {
    let input = json_body(&req)?;
    let Some(id) = integer(&input, "id") else {
        return Ok(result(false, "字典类型不存在"));
    };
    let (Some(name), Some(code), Some(enable)) = (
        text_field(&input, "typeName"),
        text_field(&input, "typeCode"),
        integer(&input, "enable"),
    ) else {
        return Ok(result(false, "参数提供不足"));
    };
    let description = text_field(&input, "description");
    db::query!(
        "UPDATE admin_dict_type SET type_name={name},type_code={code},enable={enable},
            description={description},update_time=localtimestamp WHERE id={id}"
    )
    .update()
    .await?;
    Ok(result(true, "更新成功"))
}

async fn entries(Query(q): Query<Filters>) -> Api {
    let code = q.type_code.as_deref().map(escape);
    let (limit, offset) = page_bounds(q.page, q.limit);
    page(
        db::query!("SELECT count(*) FROM admin_dict_data WHERE type_code IS NOT DISTINCT FROM {code}::text"),
        db::query!(
            r#"SELECT row_to_json(t)::text AS item FROM
             (SELECT id::text AS "dataId", data_label AS "dataLabel",data_value AS "dataValue",remark,
                     enable::text AS enable
              FROM admin_dict_data WHERE type_code IS NOT DISTINCT FROM {code}::text
              ORDER BY id LIMIT {limit} OFFSET {offset}) t"#
        ),
        limit,
    )
    .await
}

async fn create_entry(req: Request) -> Api {
    let input = json_body(&req)?;
    let (label, value, enabled, remark, code) = (
        text_field(&input, "dataLabel"),
        text_field(&input, "dataValue"),
        integer(&input, "enable"),
        text_field(&input, "remark"),
        text_field(&input, "typeCode"),
    );
    // SQLite reuses a deleted highest ROWID. Serialize allocation with this table's writes.
    let mut tx = db::begin().await?;
    db::query!(tx, "LOCK TABLE admin_dict_data IN SHARE ROW EXCLUSIVE MODE")
        .statement()
        .await?;
    db::query!(
        tx,
        "INSERT INTO admin_dict_data(id,data_label,data_value,enable,remark,type_code,create_time,update_time)
         SELECT setval('admin_dict_data_id_seq', COALESCE(MAX(id), 0) + 1),
                {label},{value},{enabled},{remark},{code},localtimestamp,localtimestamp
         FROM admin_dict_data"
    )
    .insert()
    .await?;
    tx.commit().await?;
    Ok(result(true, "增加成功"))
}

async fn update_entry(req: Request) -> Api {
    let input = json_body(&req)?;
    let (id, label, value, enabled, remark, code) = (
        integer(&input, "dataId"),
        text_field(&input, "dataLabel"),
        text_field(&input, "dataValue"),
        integer(&input, "enable"),
        text_field(&input, "remark"),
        text_field(&input, "typeCode"),
    );
    db::query!(
        "UPDATE admin_dict_data SET data_label={label},data_value={value},enable={enabled},
            remark={remark},type_code={code},update_time=localtimestamp WHERE id={id}"
    )
    .update()
    .await?;
    Ok(result(true, "更新成功"))
}

async fn set_enabled(req: Request, entry: bool, flag: i64) -> Api {
    let input = json_body(&req)?;
    let Some(id) = integer(&input, if entry { "dataId" } else { "id" }).filter(|n| *n != 0) else {
        return Ok(result(false, "数据错误"));
    };
    let updated = if entry {
        db::query!("UPDATE admin_dict_data SET enable={flag},update_time=localtimestamp WHERE id={id}")
            .update()
            .await?
    } else {
        db::query!("UPDATE admin_dict_type SET enable={flag},update_time=localtimestamp WHERE id={id}")
            .update()
            .await?
    };
    let msg = match (updated, flag, entry) {
        (0, _, _) => "出错啦",
        (_, 0, _) => "禁用成功",
        (_, _, true) => "启动成功",
        _ => "启用成功",
    };
    Ok(result(updated > 0, msg))
}

async fn enable_entry(req: Request) -> Api {
    set_enabled(req, true, 1).await
}

async fn disable_entry(req: Request) -> Api {
    set_enabled(req, true, 0).await
}

async fn enable_type(req: Request) -> Api {
    set_enabled(req, false, 1).await
}

async fn disable_type(req: Request) -> Api {
    set_enabled(req, false, 0).await
}

async fn delete_type(Params(id): Params<i64>) -> Api {
    let count = db::query!("DELETE FROM admin_dict_type WHERE id={id}").delete().await?;
    Ok(if count > 0 {
        result(true, "删除成功")
    } else {
        result(false, "删除失败")
    })
}

async fn delete_entry(Params(id): Params<i64>) -> Api {
    let count = db::query!("DELETE FROM admin_dict_data WHERE id={id}").delete().await?;
    Ok(if count > 0 {
        result(true, "删除成功")
    } else {
        result(false, "删除失败")
    })
}

async fn delete_types(req: Request) -> Api {
    delete_selection(ids(&req)?, false).await
}

async fn delete_entries(req: Request) -> Api {
    delete_selection(ids(&req)?, true).await
}

async fn delete_selection(ids: Vec<i64>, entries: bool) -> Api {
    if ids.is_empty() {
        return Ok(result(true, "删除成功"));
    }
    let expected = ids.len() as i64;
    // Check the complete selection in the same statement as deletion.
    let deleted = if entries {
        db::query!(
            "DELETE FROM admin_dict_data WHERE id IN ({...ids}) AND
                 (SELECT count(*) FROM admin_dict_data WHERE id IN ({...ids}))={expected}"
        )
        .delete()
        .await?
    } else {
        db::query!(
            "DELETE FROM admin_dict_type WHERE id IN ({...ids}) AND
                 (SELECT count(*) FROM admin_dict_type WHERE id IN ({...ids}))={expected}"
        )
        .delete()
        .await?
    };
    Ok(if deleted as i64 == expected {
        result(true, "删除成功")
    } else {
        result(false, "删除失败，请重试")
    })
}
