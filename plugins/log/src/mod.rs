use crate::http::handlers::pear::render;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, Pagination, page, page_bounds};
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
    page(
        db::query!("SELECT count(*) FROM admin_admin_log WHERE (url='/system/passport/login')={login}"),
        db::query!(
            r#"SELECT row_to_json(t)::text AS item FROM
             (SELECT id, method, uid::text, url, "desc", ip, user_agent, (success<>0) AS success, create_time
              FROM admin_admin_log WHERE (url='/system/passport/login')={login}
              ORDER BY create_time DESC,id DESC LIMIT {limit} OFFSET {offset}) t"#
        ),
        limit,
    )
    .await
}

async fn profile(id: i64) -> laravel::Result<Value> {
    let logs: Vec<Value> = db::query!(
        "SELECT to_jsonb(l) AS item FROM
         (SELECT url,create_time FROM admin_admin_log
          WHERE uid={id} AND url IN ('/passport/login','/system/passport/login')
          ORDER BY create_time DESC,id DESC LIMIT 10) l"
    )
    .select()
    .await?
    .into_iter()
    .map(|r| r.try_get("item"))
    .collect::<laravel::Result<_>>()?;
    Ok(json!({"user_logs":logs}))
}
