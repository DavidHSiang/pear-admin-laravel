use super::*;
use crate::http::handlers::pear_access::users as accounts;
use laravel::db;

pub(super) fn routes(route: &mut Router) {
    route.get("/system/user/", index);
    route.get("/system/user/data", data);
    route.get("/system/user/add", create);
    route.get("/system/user/edit/{id}", edit);
}

async fn index(request: Request) -> PageResult {
    render(&request, "system/dept/user/main.html", json!({})).await
}

async fn create(request: Request) -> PageResult {
    let roles = accounts::all_roles().await?;
    render(&request, "system/dept/user/add.html", json!({"roles":roles})).await
}

async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    let mut data = accounts::editor(id).await?;
    let dept_id = db::query!("SELECT dept_id FROM admin_user WHERE id={id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    data["user"]["dept_id"] = json!(dept_id);
    render(&request, "system/dept/user/edit.html", data).await
}

pub(super) fn save<'a>(tx: &'a mut db::Transaction<'_>, id: i64, form: &'a Value) -> crate::plugins::Task<'a, ()> {
    Box::pin(async move {
        let dept = integer(form, "deptId");
        db::query!(tx, "UPDATE admin_user SET dept_id={dept} WHERE id={id}")
            .update()
            .await?;
        Ok(())
    })
}
