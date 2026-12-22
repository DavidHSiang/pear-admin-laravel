use super::*;
use laravel::db;
use std::collections::HashSet;

pub(super) fn routes(route: &mut Router) {
    route.get("/system/role/", index);
    route.get("/system/role/data", data);
    route.get("/system/role/add", create);
    route.post("/system/role/save", store);
    route.get("/system/role/power/{id}", grant_page);
    route.get("/system/role/getRolePower/{id}", grants);
    route.put("/system/role/saveRolePower", save_grants);
    route.get("/system/role/edit/{id}", edit);
    route.put("/system/role/update", update);
    route.put("/system/role/enable", enable);
    route.put("/system/role/disable", disable);
    route.delete("/system/role/remove/{id}", destroy);
}
async fn index(request: Request) -> PageResult {
    render(&request, "system/role/main.html", json!({})).await
}
async fn create(request: Request) -> PageResult {
    render(&request, "system/role/add.html", json!({})).await
}
async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    let role = db::query!("SELECT * FROM admin_role WHERE id={id}")
        .select_one()
        .await?
        .as_ref()
        .map(crate::portable::row)
        .transpose()?;
    render(&request, "system/role/edit.html", json!({"role":role})).await
}
async fn grant_page(Params(id): Params<i64>, request: Request) -> PageResult {
    render(&request, "system/role/power.html", json!({"id":id})).await
}
async fn data(Query(filters): Query<Filters>) -> ApiResult {
    let name = format!("%{}%", escaped(filters.role_name.as_deref().unwrap_or("")));
    let code = format!("%{}%", escaped(filters.role_code.as_deref().unwrap_or("")));
    let query = db::table("admin_role")
        .filter(db::raw!("LOWER(COALESCE(name,'')) LIKE LOWER({name})"))
        .filter(db::raw!("LOWER(COALESCE(code,'')) LIKE LOWER({code})"))
        .order_by("id");
    let (items, total) = filters.page(query).await?;
    Ok(filters.table(Value::Array(items), total, ""))
}

async fn store(request: Request) -> ApiResult {
    let form = body(&request)?;
    let (name, code, details) = (text(&form, "roleName"), text(&form, "roleCode"), text(&form, "details"));
    if name.is_none() || code.is_none() || field(&form, "sort").is_none() || field(&form, "enable").is_none() {
        return Ok(message(false, "参数不足"));
    }
    let Some(sort) = nonnegative(&form, "sort") else {
        return Ok(message(false, "参数 sort 需为整数"));
    };
    let Some(enabled) = integer(&form, "enable") else {
        return Ok(message(false, "参数 enable 需为整数"));
    };
    db::query!(
        "INSERT INTO admin_role (name,code,details,enable,sort,create_time,update_time)
        VALUES ({name},{code},{details},{enabled},{sort},CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)"
    )
    .insert()
    .await?;
    Ok(message(true, "添加角色成功"))
}
async fn update(request: Request) -> ApiResult {
    let form = body(&request)?;
    let Some(enabled) = nonnegative(&form, "enable") else {
        return Ok(message(false, "参数 enable 需为整数"));
    };
    let Some(sort) = nonnegative(&form, "sort") else {
        return Ok(message(false, "参数 sort 需为整数"));
    };
    let (name, code, details, id) = (
        text(&form, "roleName"),
        text(&form, "roleCode"),
        text(&form, "details"),
        integer(&form, "roleId"),
    );
    let n = db::query!(
        "UPDATE admin_role SET name={name},code={code},details={details},enable={enabled},sort={sort},
        update_time=CURRENT_TIMESTAMP WHERE id={id}"
    )
    .update()
    .await?;
    updated("admin_role", id, n, "更新角色成功", "更新角色失败").await
}
async fn grants(Params(id): Params<i64>) -> ApiResult {
    let ids: HashSet<i64> = db::query!("SELECT power_id FROM admin_role_power WHERE role_id={id}")
        .select()
        .await?
        .into_iter()
        .map(|r| r.try_get("power_id"))
        .collect::<laravel::Result<_>>()?;
    let mut rows = powers::selection().await?;
    for row in &mut rows {
        let checked = row["powerId"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .is_some_and(|id| ids.contains(&id));
        row["checkArr"] = json!(if checked { "1" } else { "0" });
    }
    Ok(flat_tree(Value::Array(rows)))
}
#[laravel::input]
struct GrantsForm {
    #[serde(rename = "roleId")]
    role_id: String,
    #[serde(rename = "powerIds", default)]
    power_ids: Option<String>,
}
async fn save_grants(request: Request) -> ApiResult {
    let form = request.parse::<GrantsForm>()?;
    let id = form.role_id.parse::<i64>().ok();
    let hidden = crate::plugins::data::hidden_power_ids().await?;
    let mut ids = csv_ids(form.power_ids.as_deref().unwrap_or(""));
    ids.retain(|power| !hidden.contains(power));
    let mut tx = db::begin().await?;
    let exists = if crate::portable::mysql() {
        db::query!(tx, "SELECT id FROM admin_role WHERE id={id} FOR UPDATE")
            .scalar::<i64>()
            .await?
            .is_some()
    } else {
        // Acquire SQLite's writer lock before reading the existing grants.
        db::query!(tx, "UPDATE admin_role SET id=id WHERE id={id}")
            .update()
            .await?
            > 0
    };
    if !exists {
        return Ok(message(false, "角色不存在"));
    }
    if !hidden.is_empty() {
        for row in db::query!(
            tx,
            "SELECT power_id FROM admin_role_power WHERE role_id={id} AND power_id IN ({...hidden})"
        )
        .select()
        .await?
        {
            ids.push(row.try_get("power_id")?);
        }
    }
    db::query!(tx, "DELETE FROM admin_role_power WHERE role_id={id}")
        .delete()
        .await?;
    if !ids.is_empty() {
        db::query!(
            tx,
            "INSERT INTO admin_role_power (role_id,power_id) SELECT {id},id FROM admin_power WHERE id IN ({...ids})"
        )
        .insert()
        .await?;
    }
    tx.commit().await?;
    Ok(message(true, "授权成功"))
}
async fn set_status(request: Request, enabled: i64) -> ApiResult {
    let Some(id) = integer(&body(&request)?, "roleId") else {
        return Ok(message(false, "数据错误"));
    };
    let n = db::query!("UPDATE admin_role SET enable={enabled},update_time=CURRENT_TIMESTAMP WHERE id={id}")
        .update()
        .await?;
    updated(
        "admin_role",
        id,
        n,
        if enabled == 1 { "启动成功" } else { "禁用成功" },
        "出错啦",
    )
    .await
}
async fn enable(request: Request) -> ApiResult {
    set_status(request, 1).await
}
async fn disable(request: Request) -> ApiResult {
    set_status(request, 0).await
}
async fn destroy(Params(id): Params<i64>) -> ApiResult {
    let mut tx = db::begin().await?;
    db::query!(tx, "DELETE FROM admin_role_power WHERE role_id={id}")
        .delete()
        .await?;
    db::query!(tx, "DELETE FROM admin_user_role WHERE role_id={id}")
        .delete()
        .await?;
    let n = db::query!(tx, "DELETE FROM admin_role WHERE id={id}").delete().await?;
    tx.commit().await?;
    Ok(changed(n, "角色删除成功", "角色不存在"))
}
