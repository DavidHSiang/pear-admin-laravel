use crate::http::handlers::pear::render;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, Pagination, page_bounds, table};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

mod audit;

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    profile: Some(|id| Box::pin(profile(id))),
    audit: Some(|req, id, success, username| Box::pin(audit::record(req, id, success, username))),
    delivery_failed: Some(|req, id, err| Box::pin(audit::delivery_failed(req, id, err))),
    ..Hooks::EMPTY
};

fn routes(r: &mut Router) {
    r.get("/system/log/", logs);
    r.get("/system/log/loginLog", login_logs);
    r.get("/system/log/operateLog", operation_logs);
}

async fn logs(req: Request) -> laravel::Result<Response> {
    render(&req, "system/admin_log/main.html", json!({})).await
}

async fn login_logs(Query(q): Query<Pagination>) -> Api {
    read_logs(q, true).await
}

async fn operation_logs(Query(q): Query<Pagination>) -> Api {
    read_logs(q, false).await
}

async fn read_logs(q: Pagination, login: bool) -> Api {
    let (limit, offset) = page_bounds(q.page, q.limit);
    let count = db::query!("SELECT count(*) FROM admin_admin_log WHERE (url='/system/passport/login')={login}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let mut data = Vec::new();
    for row in db::query!(
        "SELECT id, method, CAST(uid AS CHAR) AS uid, url, `desc`, ip, user_agent, success, create_time
         FROM admin_admin_log WHERE (url='/system/passport/login')={login}
         ORDER BY create_time DESC,id DESC LIMIT {limit} OFFSET {offset}"
    )
    .select()
    .await?
    {
        let mut entry = crate::portable::row(&row)?;
        if let Some(flag) = entry["success"].as_i64() {
            entry["success"] = Value::Bool(flag != 0);
        }
        data.push(entry);
    }
    Ok(table(Value::Array(data), count, limit, ""))
}

async fn profile(id: i64) -> laravel::Result<Value> {
    let logs: Vec<Value> = db::query!(
        "SELECT url,create_time FROM admin_admin_log
          WHERE uid={id} AND url IN ('/passport/login','/system/passport/login')
          ORDER BY create_time DESC,id DESC LIMIT 10"
    )
    .select()
    .await?
    .iter()
    .map(crate::portable::row)
    .collect::<laravel::Result<_>>()?;
    Ok(json!({"user_logs":logs}))
}
