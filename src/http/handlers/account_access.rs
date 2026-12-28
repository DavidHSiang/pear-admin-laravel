//! Manage Pear access without changing the account's login identities or purchased memberships.
use std::collections::{BTreeMap, HashSet};

use laravel::db::{self, col};
use laravel::hash::{Password, PasswordHash};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    pear::{self, Policy},
    pear_auth,
};

const GRANT: &str = "system:user:access:grant";
const POLICY: Policy = Policy {
    login: true,
    permission: Some(GRANT),
    audit: false, // Never send a password-bearing request to a plugin. Audit the change in the transaction.
    limit: None,
};

pub const ROUTES: &[crate::plugins::Route] = &[
    ("GET", "/system/user/access", POLICY),
    ("GET", "/system/user/access/data", POLICY),
    ("GET", "/system/user/access/events/<int:id>", POLICY),
    (
        "PUT",
        "/system/user/access/<int:id>",
        Policy {
            limit: Some("20 per minute"),
            ..POLICY
        },
    ),
];

pub fn routes(route: &mut Router) {
    route.get("/system/user/access", index);
    route.get("/system/user/access/data", data);
    route.get("/system/user/access/events/{id}", events);
    route.put("/system/user/access/{id}", update);
}

fn private(data: Value) -> Response {
    Json(data)
        .into_response()
        .with_header("Cache-Control", "private, no-store")
}

fn refused(status: u16, msg: &str) -> Response {
    private(json!({"success": false, "msg": msg})).with_status(status)
}

async fn index(req: Request) -> laravel::Result<Response> {
    pear::render(&req, "system/user/access.html", json!({})).await
}

#[derive(db::FromRow, PartialEq)]
struct Actor {
    id: i64,
    account_id: i64,
    is_root: i64,
    pear_version: i64,
    access_version: i64,
    password: Option<PasswordHash>,
}

async fn actor(id: i64) -> laravel::Result<Actor> {
    db::query!(
        "SELECT a.id, a.account_id, a.is_root, u.pear_version, a.access_version, u.password
         FROM admin_user a JOIN users u ON u.id=a.account_id
         JOIN pear_active_admins_v1 active ON active.user_id=u.id WHERE a.id={id}"
    )
    .select_one_as::<Actor>()
    .await?
    .or_abort(403)
}

#[derive(db::FromRow, Serialize)]
struct Power {
    id: i64,
    name: String,
    code: String,
    kind: String,
    parent_id: i64,
    #[serde(skip)]
    enabled: i64,
}

#[derive(Serialize)]
struct Role {
    id: i64,
    name: String,
    enabled: bool,
    assignable: bool,
    powers: Vec<i64>,
}

#[derive(Serialize)]
struct Catalog {
    roles: BTreeMap<i64, Role>,
    powers: BTreeMap<i64, Power>,
}

impl Catalog {
    fn may_edit(&self, actor: &Actor, id: i64, root: i64, roles: &[i64]) -> bool {
        id != actor.account_id && root == 0 && (actor.is_root == 1 || self.assignable(roles))
    }

    fn assignable(&self, roles: &[i64]) -> bool {
        roles
            .iter()
            .all(|id| self.roles.get(id).is_some_and(|role| role.assignable))
    }
}

async fn catalog(actor: &Actor) -> laravel::Result<Catalog> {
    let hidden: HashSet<_> = crate::plugins::data::hidden_power_ids().await?.into_iter().collect();
    let powers: BTreeMap<_, _> = db::query!(
        "SELECT id, COALESCE(name,'') AS name, COALESCE(code,'') AS code, COALESCE(type,'') AS kind,
         COALESCE(parent_id,0) AS parent_id, COALESCE(enable,0) AS enabled FROM admin_power"
    )
    .select_as::<Power>()
    .await?
    .into_iter()
    .filter(|p| p.enabled == 1 && !hidden.contains(&p.id))
    .map(|p| (p.id, p))
    .collect();
    let owned: HashSet<i64> = db::query!(
        "SELECT DISTINCT rp.power_id FROM admin_user_role ur
         JOIN admin_role r ON ur.role_id=r.id JOIN admin_role_power rp ON rp.role_id=r.id
         WHERE ur.user_id={actor.id} AND r.enable=1"
    )
    .select_as::<i64>()
    .await?
    .into_iter()
    .collect();
    let root = actor.is_root == 1;
    if !root && !owned.iter().any(|id| powers.get(id).is_some_and(|p| p.code == GRANT)) {
        return Err(laravel::abort(403));
    }
    let mut roles = BTreeMap::new();
    for row in db::query!(
        "SELECT r.id, COALESCE(r.name,'') AS name, COALESCE(r.enable,0) AS enabled, rp.power_id
         FROM admin_role r LEFT JOIN admin_role_power rp ON r.id=rp.role_id ORDER BY r.id, rp.power_id"
    )
    .select()
    .await?
    {
        let id = row.try_get::<i64>("id")?;
        let enabled = row.try_get::<i64>("enabled")? == 1;
        let role = roles.entry(id).or_insert(Role {
            id,
            name: row.try_get("name")?,
            enabled,
            assignable: enabled,
            powers: vec![],
        });
        if let Some(power_id) = row.try_get::<Option<i64>>("power_id")? {
            // A delegated role may not contain dormant powers or further delegation rights.
            if let Some(power) = powers.get(&power_id) {
                role.powers.push(power_id);
                role.assignable &= root || (owned.contains(&power_id) && power.code != GRANT);
            } else {
                role.assignable &= root;
            }
        }
    }
    Ok(Catalog { roles, powers })
}

#[laravel::query]
struct Filters {
    q: Option<String>,
    page: Option<i64>,
    state: Option<String>,
}

#[derive(db::FromRow, Serialize)]
struct Account {
    id: i64,
    name: String,
    email: Option<String>,
    version: i64,
    enabled: i64,
    access_version: i64,
    granted: i64,
    is_root: i64,
    granted_at: Option<i64>,
    #[serde(skip)]
    total: i64,
}

const PAGE_SIZE: i64 = 15;

async fn data(Query(filters): Query<Filters>, req: Request) -> laravel::Result<Response> {
    let user = pear_auth::user(&req).await?.or_abort(403)?;
    let actor = actor(user["id"].as_i64().or_abort(403)?).await?;
    let catalog = catalog(&actor).await?;
    let q = filters.q.as_deref().unwrap_or("").trim();
    let state = filters.state.as_deref().unwrap_or("");
    if q.len() > 1024 || !matches!(state, "" | "admin" | "front" | "disabled") {
        return Err(laravel::abort(422));
    }
    let id = q.parse::<i64>().unwrap_or(-1);
    let pattern = format!("%{}%", q.replace('!', "!!").replace('%', "!%").replace('_', "!_"));
    let page = filters.page.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(PAGE_SIZE);
    let accounts = db::query!(
        "WITH accounts AS (
            SELECT u.id, u.name, u.pear_enabled AS enabled, u.pear_version AS version,
               CASE WHEN u.email_verified_at IS NOT NULL AND LOWER(u.email) NOT LIKE '%@accounts.invalid'
                  THEN u.email END AS email,
               COALESCE(a.access_version,0) AS access_version, COALESCE(a.enable,0) AS granted,
               COALESCE(a.is_root,0) AS is_root, active.granted_at
            FROM users u LEFT JOIN admin_user a ON u.id=a.account_id
            LEFT JOIN pear_active_admins_v1 active ON u.id=active.user_id
         )
         SELECT *, COUNT(*) OVER() AS total FROM accounts
         WHERE ({q}='' OR id={id} OR LOWER(name) LIKE LOWER({pattern}) ESCAPE '!'
                OR LOWER(email) LIKE LOWER({pattern}) ESCAPE '!')
           AND ({state}='' OR ({state}='admin' AND granted_at IS NOT NULL)
                OR ({state}='front' AND granted_at IS NULL AND enabled=1)
                OR ({state}='disabled' AND enabled<>1))
         ORDER BY id DESC LIMIT {PAGE_SIZE} OFFSET {offset}"
    )
    .select_as::<Account>()
    .await?;
    let count = accounts.first().map_or(0, |a| a.total);
    let ids: Vec<_> = accounts.iter().map(|a| a.id).collect();
    let mut assigned: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    if !ids.is_empty() {
        for row in db::query!(
            "SELECT a.account_id, r.role_id FROM admin_user a JOIN admin_user_role r ON a.id=r.user_id
             WHERE a.account_id IN ({...ids}) ORDER BY r.role_id"
        )
        .select()
        .await?
        {
            assigned
                .entry(row.try_get("account_id")?)
                .or_default()
                .push(row.try_get("role_id")?);
        }
    }
    let items: Vec<_> = accounts
        .iter()
        .map(|account| {
            let roles = assigned.remove(&account.id).unwrap_or_default();
            let editable = catalog.may_edit(&actor, account.id, account.is_root, &roles);
            json!({"account":account,"roles":roles,"editable":editable,"self":account.id==actor.account_id})
        })
        .collect();
    Ok(private(
        json!({"items":items, "count":count,"page":page,"limit":PAGE_SIZE,"catalog":catalog}),
    ))
}

async fn events(Params(id): Params<i64>) -> laravel::Result<Response> {
    let rows = db::query!(
        "SELECT e.id, e.actor_id, e.action, e.detail, e.created_at, a.realname
         FROM pear_access_events e LEFT JOIN admin_user a ON a.id=e.actor_id
         WHERE e.account_id={id} ORDER BY e.id DESC LIMIT 20"
    )
    .select()
    .await?;
    let mut events = Vec::new();
    for row in rows {
        let detail: Value = serde_json::from_str(&row.try_get::<String>("detail")?).unwrap_or(Value::Null);
        events.push(json!({
            "id":row.try_get::<i64>("id")?, "action":row.try_get::<String>("action")?,
            "actor_id":row.try_get::<i64>("actor_id")?, "actor":row.try_get::<Option<String>>("realname")?,
            "created_at":row.try_get::<i64>("created_at")?, "detail":detail
        }));
    }
    Ok(private(json!({"events":events})))
}

#[laravel::input]
#[validate(authenticated)]
struct Change {
    #[validate(required, one_of("grant", "revoke", "disable", "enable"))]
    action: String,
    #[validate(required, min_value(1))]
    version: i64,
    #[validate(required, min_value(0))]
    access_version: i64,
    #[validate(max_items(50), distinct, each(min_value(1)))]
    #[serde(default)]
    roles: Vec<i64>,
    #[validate(required, max_length(240))]
    reason: String,
    #[validate(required)]
    password: Password,
}

async fn update(Params(id): Params<i64>, input: ValidRequest<Change>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    if form.reason.trim().is_empty() || (form.action == "grant") == form.roles.is_empty() {
        return Ok(refused(422, "请核对操作、角色和变更原因"));
    }
    let profile = pear_auth::user(&req).await?.or_abort(403)?;
    let who = actor(profile["id"].as_i64().or_abort(403)?).await?;
    if profile["account_id"] != who.account_id || profile["access_version"] != who.access_version {
        return Ok(refused(403, "操作权限已变更，请重新登录"));
    }
    let key = format!("pear:access-confirm:{}", who.id);
    if rate_limit::attempt(&key, Limit::per_minute(5)).await?.is_err() {
        return Ok(refused(429, "验证次数过多，请稍后再试"));
    }
    if !crate::accounts::verify_password(who.account_id, form.password.as_str()).await? {
        return Ok(refused(403, "本人密码验证失败，请核对本站密码"));
    }
    rate_limit::clear(&key).await?;
    db::transaction(async |_| change(&who, id, &form).await).await
}

#[derive(db::FromRow)]
struct Target {
    name: String,
    enabled: i64,
    version: i64,
    admin_id: Option<i64>,
    is_root: i64,
    granted: i64,
    access_version: i64,
}

async fn lock_access(who: &Actor, id: i64) -> laravel::Result<()> {
    // Acquire the same first lock as membership consumption, in a stable order on both drivers.
    for key in [id.min(who.account_id), id.max(who.account_id)] {
        db::query!("UPDATE users SET pear_enabled=pear_enabled WHERE id={key}")
            .update()
            .await?;
    }
    db::table("admin_user")
        .select(["id"])
        .filter(col("account_id").is_in([id, who.account_id]))
        .order_by("id")
        .lock_for_update()
        .get::<i64>()
        .await?;
    db::table("admin_role")
        .select(["id"])
        .order_by("id")
        .shared_lock()
        .get::<i64>()
        .await?;
    db::table("admin_power")
        .select(["id"])
        .order_by("id")
        .shared_lock()
        .get::<i64>()
        .await?;
    Ok(())
}

async fn replace_grant(id: i64, target: &Target, next_roles: &[i64], now: i64) -> laravel::Result<()> {
    let granted = i64::from(!next_roles.is_empty());
    db::query!("UPDATE users SET remember_token=NULL WHERE id={id}")
        .update()
        .await?;
    let admin_id = if let Some(admin_id) = target.admin_id {
        db::query!(
            "UPDATE admin_user SET granted_at=CASE WHEN {granted}=0 THEN 0
                        WHEN enable=1 THEN granted_at ELSE {now} END,
                    enable={granted}, access_version=access_version+1, update_at=CURRENT_TIMESTAMP WHERE id={admin_id}"
        )
        .update()
        .await?;
        db::query!("DELETE FROM admin_user_role WHERE user_id={admin_id}")
            .delete()
            .await?;
        admin_id
    } else {
        let alias = format!("pear_{}", &pear_auth::random_string()?[..32]);
        db::query!(
            "INSERT INTO admin_user(account_id, username, realname, enable, granted_at)
                 VALUES ({id}, {alias}, {target.name}, 1, {now})"
        )
        .insert()
        .await?;
        db::query!("SELECT id FROM admin_user WHERE account_id={id}")
            .scalar::<i64>()
            .await?
            .or_abort(500)?
    };
    if !next_roles.is_empty() {
        db::query!(
            "INSERT INTO admin_user_role (user_id,role_id)
                 SELECT {admin_id}, id FROM admin_role WHERE id IN ({...next_roles})"
        )
        .insert()
        .await?;
    }

    Ok(())
}

async fn change(who: &Actor, id: i64, form: &Change) -> laravel::Result<Response> {
    lock_access(who, id).await?;
    if actor(who.id).await? != *who {
        return Ok(refused(403, "操作权限已变更，请重新登录"));
    }
    let catalog = catalog(who).await?;
    let target = db::query!(
        "SELECT u.name, u.pear_enabled AS enabled, u.pear_version AS version,
            a.id AS admin_id, COALESCE(a.is_root,0) AS is_root, COALESCE(a.enable,0) AS granted,
            COALESCE(a.access_version,0) AS access_version
         FROM users u LEFT JOIN admin_user a ON a.account_id=u.id WHERE u.id={id}"
    )
    .select_one_as::<Target>()
    .await?
    .or_abort(404)?;
    let roles = db::query!("SELECT role_id FROM admin_user_role WHERE user_id={target.admin_id} ORDER BY role_id")
        .select_as::<i64>()
        .await?;
    if !catalog.may_edit(who, id, target.is_root, &roles) {
        return Ok(refused(403, "不能更改本人、超级管理员或超出委派范围的用户"));
    }
    if (target.version, target.access_version) != (form.version, form.access_version) {
        return Ok(refused(409, "账号或授权已变更，请刷新后重新确认"));
    }
    let now = crate::accounts::now();
    let (action, enabled, granted, next_roles) = match form.action.as_str() {
        "grant" if target.enabled == 1 => {
            if !catalog.assignable(&form.roles) {
                return Ok(refused(403, "角色已停用、不存在或不在委派范围内"));
            }
            let action = if target.granted == 1 { "roles" } else { "grant" };
            (action, 1_i64, 1_i64, form.roles.as_slice())
        }
        "revoke" if target.granted == 1 => ("revoke", target.enabled, 0, &[][..]),
        "enable" if target.enabled == 0 => ("enable", 1, target.granted, roles.as_slice()),
        "disable" if target.enabled == 1 => ("disable", 0, target.granted, roles.as_slice()),
        _ => return Ok(refused(409, "当前账号状态不允许此操作")),
    };
    if target.enabled != enabled {
        db::query!(
            "UPDATE users SET pear_enabled={enabled}, pear_version=pear_version+1,
                   remember_token=NULL, updated_at=CURRENT_TIMESTAMP WHERE id={id}"
        )
        .update()
        .await?;
    } else {
        replace_grant(id, &target, next_roles, now).await?;
    }
    let detail = json!({
        "reason":form.reason.trim(),
        "before":{"enabled":target.enabled,"granted":target.granted,"roles":roles},
        "after":{"enabled":enabled,"granted":granted,"roles":next_roles}
    })
    .to_string();
    db::query!(
        "INSERT INTO pear_access_events(actor_id, account_id, action, detail, created_at)
         VALUES ({who.id}, {id}, {action}, {detail}, {now})"
    )
    .insert()
    .await?;
    Ok(private(json!({"success":true, "action":action})))
}
