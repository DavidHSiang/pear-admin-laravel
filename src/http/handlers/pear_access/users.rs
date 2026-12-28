use super::*;
use crate::http::handlers::pear_auth::user;
use crate::models::User;
use laravel::db;
use laravel::{auth::Auth, hash::Password};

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
    db::query!("SELECT to_jsonb(r) AS item FROM admin_role r ORDER BY id")
        .select()
        .await?
        .into_iter()
        .map(|r| r.try_get("item"))
        .collect()
}
async fn create(request: Request) -> PageResult {
    render(&request, "system/user/add.html", json!({"roles":all_roles().await?})).await
}
async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    let record = crate::accounts::profile(id).await?;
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
    let username = escaped(filters.username.as_deref().unwrap_or(""));
    let realname = escaped(filters.realname.as_deref().unwrap_or(""));
    let dept = filters.dept_id.filter(|id| *id != 0);
    let (limit, offset) = filters.page();
    let row = db::query!(
        r#"WITH matching AS (
        SELECT u.id,u.username,u.realname,u.enable,
            to_char(u.create_at,'Dy, DD Mon YYYY HH24:MI:SS "GMT"') AS create_at,
            to_char(u.update_at,'Dy, DD Mon YYYY HH24:MI:SS "GMT"') AS update_at,d.dept_name
        FROM admin_user u LEFT JOIN admin_dept d ON d.id=u.dept_id
        WHERE ({username}::text='' OR u.username ILIKE '%' || {username} || '%')
            AND ({realname}::text='' OR u.realname ILIKE '%' || {realname} || '%')
            AND ({dept}::bigint IS NULL OR u.dept_id={dept})),
        page AS (SELECT * FROM matching ORDER BY id LIMIT {limit} OFFSET {offset})
        SELECT (SELECT count(*) FROM matching) AS total,
        COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY id) FROM page p),'[]'::jsonb) AS items"#
    )
    .select_one()
    .await?
    .or_abort(500)?;
    Ok(filters.table(row.try_get("items")?, row.try_get("total")?, ""))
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
    if password.is_empty() || password.len() > 72 || username.contains('@') || username.starts_with("pear_") {
        return Ok(message(false, "用户名或密码不符合要求"));
    }
    let encoded = String::new();
    let password_hash = laravel::hash::make(&Password::from(password)).await?.into_string();
    let mut tx = db::begin().await?;
    let id=db::query!(tx,"INSERT INTO admin_user (username,realname,password_hash,enable,dept_id,avatar,create_at,update_at)
        VALUES ({username},{realname},{encoded},1,{dept},'/static/system/admin/images/avatar.jpg',localtimestamp,localtimestamp)
        ON CONFLICT (username) DO NOTHING RETURNING id").scalar::<i64>().await?;
    let Some(id) = id else {
        return Ok(message(false, "用户已经存在"));
    };
    crate::accounts::provision(&mut tx, id, &realname, &password_hash).await?;
    replace_roles(&mut tx, id, &roles).await?;
    tx.commit().await?;
    Ok(message(true, "增加成功"))
}

async fn replace_roles(tx: &mut db::Transaction<'_>, id: i64, roles: &[i64]) -> laravel::Result<()> {
    db::query!(tx, "DELETE FROM admin_user_role WHERE user_id={id}")
        .delete()
        .await?;
    if !roles.is_empty() {
        db::query!(tx,"INSERT INTO admin_user_role(user_id,role_id) SELECT {id}::bigint,id FROM admin_role WHERE id IN ({...roles})").insert().await?;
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
    if !crate::accounts::editable(id).await? {
        let current = crate::accounts::profile(id).await?;
        let expected = db::query!("SELECT role_id FROM admin_user_role WHERE user_id={id} ORDER BY role_id")
            .select()
            .await?
            .into_iter()
            .map(|row| row.try_get::<i64>("role_id"))
            .collect::<laravel::Result<Vec<_>>>()?;
        let mut requested = roles.clone();
        requested.sort_unstable();
        if username.as_deref() != current["username"].as_str() || expected != requested {
            return Ok(message(false, "请通过账号与后台访问管理已关联的账号"));
        }
        db::query!(
            "UPDATE admin_user SET realname={realname},dept_id={dept},update_at=CURRENT_TIMESTAMP WHERE id={id}"
        )
        .update()
        .await?;
        return Ok(message(true, "更新成功"));
    }
    if username
        .as_ref()
        .is_none_or(|v| v.contains('@') || v.starts_with("pear_"))
    {
        return Ok(message(false, "用户名不可用"));
    }
    let mut tx = db::begin().await?;
    let n=db::query!(tx,"UPDATE admin_user SET username={username},realname={realname},dept_id={dept},update_at=localtimestamp WHERE id={id} AND is_root=0 AND account_id IS NULL").update().await?;
    if n == 0 {
        return Ok(message(false, "数据错误"));
    }
    replace_roles(&mut tx, id, &roles).await?;
    tx.commit().await?;
    Ok(message(true, "更新成功"))
}

async fn destroy(Params(id): Params<i64>) -> ApiResult {
    if !crate::accounts::editable(id).await? {
        return Ok(message(false, "请通过账号与后台访问撤销权限"));
    }
    let mut tx = db::begin().await?;
    db::query!(tx, "DELETE FROM admin_user_role WHERE user_id={id}")
        .delete()
        .await?;
    let n = db::query!(
        tx,
        "DELETE FROM admin_user WHERE id={id} AND is_root=0 AND account_id IS NULL"
    )
    .delete()
    .await?;
    if n == 0 {
        tx.rollback().await?;
        return Ok(message(false, "删除失败"));
    }
    tx.commit().await?;
    Ok(changed(n, "删除成功", "删除失败"))
}
async fn set_status(request: Request, enabled: i64) -> ApiResult {
    let Some(id) = integer(&body(&request)?, "userId") else {
        return Ok(message(false, "数据错误"));
    };
    if !crate::accounts::editable(id).await? {
        return Ok(message(false, "请通过账号与后台访问更改状态"));
    }
    let n = db::query!("UPDATE admin_user SET enable={enabled},update_at=localtimestamp WHERE id={id} AND is_root=0 AND account_id IS NULL")
        .update()
        .await?;
    Ok(changed(n, if enabled == 1 { "启动成功" } else { "禁用成功" }, "出错啦"))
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
    let record = crate::accounts::profile(id).await?;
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
    let n = db::query!("UPDATE admin_user SET realname={name},remark={details},update_at=localtimestamp WHERE id={id}")
        .update()
        .await?;
    if let Some(name) = name.filter(|v| !v.trim().is_empty()) {
        db::query!("UPDATE users SET name={name},updated_at=CURRENT_TIMESTAMP WHERE id=(SELECT account_id FROM admin_user WHERE id={id})").update().await?;
    }
    Ok(changed(n, "更新成功", "出错啦"))
}
async fn change_password(auth: Auth<User>, request: Request) -> ApiResult {
    let account = crate::accounts::current(&request).await?.or_abort(401)?;
    let form = body(&request)?;
    let password = field(&form, "newPassword").unwrap_or_default();
    if password.is_empty() {
        return Ok(message(false, "新密码不得为空"));
    }
    if form["confirmPassword"].as_str() != Some(password.as_str()) {
        return Ok(message(false, "两次密码不一样"));
    }
    let old = field(&form, "oldPassword").unwrap_or_default();
    if !auth.check_password(&Password::from(old)).await? {
        return Ok(message(false, "旧密码错误"));
    }
    if password.chars().count() < 8 || password.len() > 72 {
        return Ok(message(false, "新密码至少 8 个字符，最多 72 字节"));
    }
    auth.update_password(&Password::from(password)).await?;
    crate::accounts::signed_in(&request, account.id).await?;
    Ok(message(true, "更改成功"))
}
