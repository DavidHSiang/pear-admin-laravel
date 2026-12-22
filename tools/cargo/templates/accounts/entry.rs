use crate::http::handlers::{pear::render, pear_access::*};
use crate::plugins::Hooks;
use laravel::prelude::*;
use serde_json::{Value, json};

mod data;
mod departments;
#[path = "../routes/policy.rs"]
mod policy;
mod users;

pub const HOOKS: Hooks = Hooks {
    routes: Some(departments::routes),
    policies: policy::ROUTES,
    user_routes: Some(users::routes),
    user_saved: Some(users::save),
    admin_data: Some(&data::ADMIN_DATA),
    ..Hooks::EMPTY
};

#[laravel::query]
struct DepartmentFilter {
    #[serde(rename = "deptId")]
    dept_id: Option<i64>,
}
