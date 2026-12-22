use super::*;
use crate::http::handlers::pear_auth::{hash_password, profile, user, verify_password};
use laravel::db;

pub(super) fn routes(route: &mut Router) {
    route.get("/system/user/", index);
    route.get("/system/user/data", data);
    route.get("/system/user/add", create);
    route.post("/system/user/save", store);
    route.delete("/system/user/remove/{id}", destroy);
    route.get("/system/user/edit/{id}", edit);
    route.put("/system/user/update", update);
    route.get("/system/user/center", center);
    route.put("/system/user/updateInfo", update_info);
    route.get("/system/user/editPassword", edit_password);
    route.put("/system/user/editPassword", change_password);
    route.put("/system/user/enable", enable);
    route.put("/system/user/disable", disable);
}
async fn index(request: Request) -> PageResult {
    render(&request, "system/user/main.html", json!({})).await
}
async fn all_roles() -> laravel::Result<Vec<Value>> {
    db::query!("SELECT * FROM admin_role ORDER BY id")
        .select()
        .await?
        .iter()
        .map(crate::portable::row)
        .collect()
}
async fn create(request: Request) -> PageResult {
    render(&request, "system/user/add.html", json!({"roles":all_roles().await?})).await
}
async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    let record = profile(id).await?.or_abort(404)?;
    let checked_roles: Vec<i64> = db::query!("SELECT role_id FROM admin_user_role WHERE user_id={id} ORDER BY role_id")
        .select()
        .await?
        .into_iter()
        .map(|r| r.try_get("role_id"))
        .collect::<laravel::Result<_>>()?;
    render(
        &request,
        "system/user/edit.html",
        json!({"user":record,"checked_roles":checked_roles,"roles":all_roles().await?}),
    )
    .await
}
async fn data(Query(filters): Query<Filters>) -> ApiResult {
    let username = format!("%{}%", escaped(filters.username.as_deref().unwrap_or("")));
    let realname = format!("%{}%", escaped(filters.realname.as_deref().unwrap_or("")));
    let dept = filters.dept_id.filter(|id| *id != 0);
    let query = db::table("admin_user as u")
        .left_join("admin_dept as d", db::col("d.id").eq(db::col("u.dept_id")))
        .select([
            "u.id",
            "u.username",
            "u.realname",
            "u.enable",
            "u.create_at",
            "u.update_at",
            "d.dept_name",
        ])
        .filter(db::raw!("LOWER(COALESCE(u.username,'')) LIKE LOWER({username})"))
        .filter(db::raw!("LOWER(COALESCE(u.realname,'')) LIKE LOWER({realname})"))
        .when_some(dept, |query, id| query.filter(db::col("u.dept_id").eq(id)))
        .order_by("u.id");
    let (mut items, total) = filters.page(query).await?;
    for item in &mut items {
        for column in ["create_at", "update_at"] {
            if let Some(date) = item[column].as_str() {
                item[column] = Value::String(crate::portable::http_date(date));
            }
        }
    }
    Ok(filters.table(Value::Array(items), total, ""))
}

async fn store(request: Request) -> ApiResult {
    let form = body(&request)?;
    let (Some(username), Some(realname), Some(password)) = (
        text(&form, "username"),
        text(&form, "realName"),
        text(&form, "password"),
    ) else {
        return Ok(message(false, "账号姓名密码不得为空"));
    };
    let dept = integer(&form, "deptId");
    let roles = csv_ids(&field(&form, "roleIds").unwrap_or_default());
    let encoded = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .ok()
        .or_abort(500)??;
    let mut tx = db::begin().await?;
    let inserted = db::query!(
        tx,
        "INSERT INTO admin_user (username,realname,password_hash,enable,dept_id,avatar,create_at,update_at)
         VALUES ({username},{realname},{encoded},1,{dept},'/static/system/admin/images/avatar.jpg',CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)"
    ).insert().await;
    if let Err(error) = inserted {
        if db::is_unique_violation(&error) {
            return Ok(message(false, "用户已经存在"));
        }
        return Err(error);
    }
    let id = db::query!(tx, "SELECT id FROM admin_user WHERE username={username}")
        .scalar::<i64>()
        .await?
        .or_abort(500)?;
    replace_roles(&mut tx, id, &roles).await?;
    tx.commit().await?;
    Ok(message(true, "增加成功"))
}

async fn replace_roles(tx: &mut db::Transaction<'_>, id: i64, roles: &[i64]) -> laravel::Result<()> {
    db::query!(tx, "DELETE FROM admin_user_role WHERE user_id={id}")
        .delete()
        .await?;
    if !roles.is_empty() {
        db::query!(
            tx,
            "INSERT INTO admin_user_role(user_id,role_id) SELECT {id},id FROM admin_role WHERE id IN ({...roles})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

async fn update(request: Request) -> ApiResult {
    let form = body(&request)?;
    let Some(id) = integer(&form, "userId") else {
        return Ok(message(false, "数据错误"));
    };
    let username = text(&form, "username");
    let realname = text(&form, "realName");
    let dept = integer(&form, "deptId");
    let roles = csv_ids(&field(&form, "roleIds").unwrap_or_default());
    let mut tx = db::begin().await?;
    let n=db::query!(tx,"UPDATE admin_user SET username={username},realname={realname},dept_id={dept},update_at=CURRENT_TIMESTAMP WHERE id={id}").update().await?;
    // MySQL returns zero when only the role links changed.
    if n == 0
        && db::query!(tx, "SELECT id FROM admin_user WHERE id={id}")
            .scalar::<i64>()
            .await?
            .is_none()
    {
        return Ok(message(false, "数据错误"));
    }
    replace_roles(&mut tx, id, &roles).await?;
    tx.commit().await?;
    Ok(message(true, "更新成功"))
}

async fn destroy(Params(id): Params<i64>) -> ApiResult {
    let mut tx = db::begin().await?;
    db::query!(tx, "DELETE FROM admin_user_role WHERE user_id={id}")
        .delete()
        .await?;
    let n = db::query!(tx, "DELETE FROM admin_user WHERE id={id}").delete().await?;
    tx.commit().await?;
    Ok(changed(n, "删除成功", "删除失败"))
}
async fn set_status(request: Request, enabled: i64) -> ApiResult {
    let Some(id) = integer(&body(&request)?, "userId") else {
        return Ok(message(false, "数据错误"));
    };
    let n = db::query!("UPDATE admin_user SET enable={enabled},update_at=CURRENT_TIMESTAMP WHERE id={id}")
        .update()
        .await?;
    updated(
        "admin_user",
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

async fn current_id(request: &Request) -> laravel::Result<i64> {
    user(request).await?.and_then(|u| u["id"].as_i64()).or_abort(401)
}

async fn center(request: Request) -> PageResult {
    let id = current_id(&request).await?;
    let record = profile(id).await?.or_abort(401)?;
    let data = crate::plugins::profile(id, json!({"user_info":record})).await?;
    render(&request, "system/user/center.html", data).await
}
async fn edit_password(request: Request) -> PageResult {
    render(&request, "system/user/edit_password.html", json!({})).await
}

async fn update_info(request: Request) -> ApiResult {
    let id = current_id(&request).await?;
    let form = body(&request)?;
    let name = form["realName"].as_str();
    let details = form["details"].as_str();
    let n =
        db::query!("UPDATE admin_user SET realname={name},remark={details},update_at=CURRENT_TIMESTAMP WHERE id={id}")
            .update()
            .await?;
    updated("admin_user", id, n, "更新成功", "出错啦").await
}
async fn change_password(request: Request) -> ApiResult {
    let id = current_id(&request).await?;
    let form = body(&request)?;
    let password = field(&form, "newPassword").unwrap_or_default();
    if password.is_empty() {
        return Ok(message(false, "新密码不得为空"));
    }
    if form["confirmPassword"].as_str() != Some(password.as_str()) {
        return Ok(message(false, "两次密码不一样"));
    }
    let old = field(&form, "oldPassword").unwrap_or_default();
    let stored = db::query!("SELECT password_hash FROM admin_user WHERE id={id}")
        .scalar::<String>()
        .await?
        .or_abort(401)?;
    let original = stored.clone();
    let next = tokio::task::spawn_blocking(move || {
        if verify_password(&stored, &old) {
            hash_password(&password).map(Some)
        } else {
            Ok(None)
        }
    })
    .await
    .ok()
    .or_abort(500)??;
    let Some(encoded) = next else {
        return Ok(message(false, "旧密码错误"));
    };
    let n=db::query!("UPDATE admin_user SET password_hash={encoded},update_at=CURRENT_TIMESTAMP WHERE id={id} AND password_hash={original}").update().await?;
    Ok(changed(n, "更改成功", "旧密码错误"))
}
