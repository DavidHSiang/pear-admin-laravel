use crate::http::handlers::pear;
use crate::plugins::Hooks;
use laravel::db;
use laravel::prelude::*;
use serde_json::json;

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    announce: Some(|| eprintln!("所有功能初始化之前加载")),
    booted: Some(|| Box::pin(finish())),
    static_prefixes: &["/hello_world/static/"],
    ..Hooks::EMPTY
};

async fn finish() -> laravel::Result<()> {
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
    Ok(())
}

fn routes(route: &mut Router) {
    eprintln!("初始插件初始化视图");
    route.get("/hello_world/", hello);
}

async fn hello(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "helloworld_index", json!({})).await
}
