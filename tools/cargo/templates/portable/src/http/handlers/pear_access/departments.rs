use laravel::db;

use super::*;

pub(super) fn routes(route: &mut Router) {
    route.get("/system/dept/", index);
    route.post("/system/dept/data", data);
    route.get("/system/dept/tree", tree);
    route.get("/system/dept/add", create);
    route.post("/system/dept/save", store);
    route.get("/system/dept/edit", edit);
    route.put("/system/dept/update", update);
    route.put("/system/dept/enable", enable);
    route.put("/system/dept/disable", disable);
    route.delete("/system/dept/remove/{id}", destroy);
    route.delete("/system/dept/batchRemove", destroy_many);
}

async fn index(request: Request) -> PageResult {
    render(&request, "system/dept/main.html", json!({})).await
}
async fn create(request: Request) -> PageResult {
    render(&request, "system/dept/add.html", json!({})).await
}

async fn all() -> laravel::Result<Vec<Value>> {
    db::query!("SELECT * FROM admin_dept ORDER BY sort, id")
        .select()
        .await?
        .iter()
        .map(crate::portable::row)
        .collect()
}

async fn data(Query(filters): Query<Filters>) -> ApiResult {
    Ok(filters.table(nested_tree(all().await?), 0, "请求成功"))
}

async fn tree() -> ApiResult {
    Ok(flat_tree(Value::Array(all().await?)))
}

async fn edit(Query(filters): Query<Filters>, request: Request) -> PageResult {
    let id = filters.dept_id.unwrap_or_default();
    let dept = db::query!("SELECT * FROM admin_dept WHERE id={id}")
        .select_one()
        .await?
        .as_ref()
        .map(crate::portable::row)
        .transpose()?;
    render(&request, "system/dept/edit.html", json!({"dept": dept})).await
}

struct Department {
    name: Option<String>,
    sort: Option<i64>,
    leader: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    status: Option<i64>,
    address: Option<String>,
}

impl Department {
    fn from_form(form: &Value) -> Self {
        Self {
            name: text(form, "deptName"),
            sort: integer(form, "sort"),
            leader: text(form, "leader"),
            phone: text(form, "phone"),
            email: text(form, "email"),
            status: integer(form, "status"),
            address: text(form, "address"),
        }
    }
}

async fn store(request: Request) -> ApiResult {
    let form = body(&request)?;
    let parent = integer(&form, "parentId");
    let d = Department::from_form(&form);
    db::query!("INSERT INTO admin_dept (parent_id,dept_name,sort,leader,phone,email,status,address,create_at,update_at)
        VALUES ({parent},{d.name},{d.sort},{d.leader},{d.phone},{d.email},{d.status},{d.address},CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)")
        .insert().await?;
    Ok(message(true, "添加部门成功"))
}

async fn update(request: Request) -> ApiResult {
    let form = body(&request)?;
    let id = integer(&form, "deptId");
    let d = Department::from_form(&form);
    let n = db::query!(
        "UPDATE admin_dept SET dept_name={d.name},sort={d.sort},leader={d.leader},phone={d.phone},
        email={d.email},status={d.status},address={d.address},update_at=CURRENT_TIMESTAMP WHERE id={id}"
    )
    .update()
    .await?;
    updated("admin_dept", id, n, "更新部门成功", "更新部门失败").await
}

async fn set_status(request: Request, status: i64) -> ApiResult {
    let Some(id) = integer(&body(&request)?, "deptId") else {
        return Ok(message(false, "数据错误"));
    };
    let n = db::query!("UPDATE admin_dept SET status={status},update_at=CURRENT_TIMESTAMP WHERE id={id}")
        .update()
        .await?;
    updated(
        "admin_dept",
        id,
        n,
        if status == 1 {
            "启用部门成功"
        } else {
            "禁用部门成功"
        },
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
    remove(vec![id]).await
}

async fn destroy_many(request: Request) -> ApiResult {
    match request.parse::<BatchIds>()?.checked() {
        Ids::Valid(ids) => remove(ids).await,
        Ids::Empty => Ok(message(false, "未提供删除 ID")),
        Ids::Invalid => Ok(message(false, "参数提供错误")),
    }
}

async fn remove(ids: Vec<i64>) -> ApiResult {
    let mut tx = db::begin().await?;
    db::query!(
        tx,
        "UPDATE admin_user SET dept_id=NULL,update_at=CURRENT_TIMESTAMP WHERE dept_id IN ({...ids})"
    )
    .update()
    .await?;
    let n = db::query!(tx, "DELETE FROM admin_dept WHERE id IN ({...ids})")
        .delete()
        .await?;
    if n != ids.len() as u64 {
        tx.rollback().await?;
        return Ok(message(false, "删除部门失败"));
    }
    tx.commit().await?;
    Ok(message(true, "删除部门成功"))
}
