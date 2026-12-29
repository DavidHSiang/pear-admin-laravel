//! Persistent menu ownership for installed, disabled, and removed plugins.
use std::collections::{HashMap, HashSet};

use laravel::db::{self, Transaction};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::seeders::pear;

#[derive(Deserialize)]
struct Menu {
    #[serde(default)]
    manual: bool,
    powers: Vec<Value>,
    #[serde(default)]
    roles: Vec<Grant>,
}

#[derive(Deserialize)]
struct Grant {
    code: String,
    power_ids: Vec<i64>,
}

/// Seed the core first, then add menus from the installed sources, including disabled plugins.
pub async fn initialize(tx: &mut Transaction<'_>, force: bool) -> laravel::Result<[u64; 4]> {
    let mut core: Value = serde_json::from_str(pear::INITIAL)?;
    pear::lock(tx).await?;
    if !force {
        // Upgraded sites can have operator-assigned IDs at the starter's positions.
        if let Some(powers) = core["powers"].as_array_mut() {
            for prefix in ["system:theme:", "system:plugin:"] {
                let code = format!("{prefix}main");
                if db::query!(tx, "SELECT id FROM admin_power WHERE code={code} LIMIT 1")
                    .select_one()
                    .await?
                    .is_some()
                {
                    powers.retain(|row| !row["code"].as_str().is_some_and(|code| code.starts_with(prefix)));
                }
            }
        }
        // Repeating init must not reinstate a grant that an operator revoked.
        for (group, field, sql) in [
            ("roles", "power_ids", "SELECT id FROM admin_role WHERE id=?"),
            ("users", "role_ids", "SELECT id FROM admin_user WHERE id=?"),
        ] {
            for row in core[group].as_array_mut().into_iter().flatten() {
                if tx
                    .query(sql)
                    .bind(pear::numeric(&row["id"])?)
                    .scalar::<i64>()
                    .await?
                    .is_some()
                {
                    row[field] = json!([]);
                }
            }
        }
    }
    let mut counts = pear::import_counts(tx, &core.to_string(), force).await?;
    for plugin in super::INSTALLED {
        if let Some(menu) = plugin.menu {
            counts[1] += seed(tx, plugin.id, menu).await?;
        }
    }
    Ok(counts)
}

/// Called by a forward-only migration or a plugin's own installer inside its transaction.
pub async fn install(tx: &mut Transaction<'_>, plugin: &str, source: &str) -> laravel::Result<()> {
    seed(tx, plugin, source).await.map(|_| ())
}

// An upgrade can introduce new menu entries after the plugin's menu migration already ran.
pub(super) async fn refresh_menus(ids: &str) -> laravel::Result<()> {
    let mut tx = db::begin().await?;
    for plugin in super::INSTALLED {
        if ids.split(',').any(|id| id == plugin.id)
            && let Some(menu) = plugin.menu
        {
            seed(&mut tx, plugin.id, menu).await?;
        }
    }
    tx.commit().await
}

async fn seed(tx: &mut Transaction<'_>, plugin: &str, source: &str) -> laravel::Result<u64> {
    let mut menu: Menu = serde_json::from_str(source).map_err(|error| laravel::Error::new(422, error))?;
    // A console install must not grant the package's suggested permissions to existing roles.
    if std::env::var("PEAR_PANEL_INSTALL").is_ok_and(|ids| ids.split(',').any(|id| id == plugin)) {
        menu.roles.clear();
    }
    pear::lock(tx).await?;
    let reserved = reserved_keys()?;
    let mut seen = HashSet::new();
    let mut assigned = HashMap::new();
    let mut owners = Vec::new();
    let mut new_ids = HashSet::new();
    let mut occupied = tx
        .query("SELECT id FROM admin_power")
        .select()
        .await?
        .into_iter()
        .map(|row| row.try_get::<i64>("id"))
        .collect::<laravel::Result<HashSet<_>>>()?;
    let mut last = occupied
        .iter()
        .copied()
        .chain(menu.powers.iter().filter_map(|row| row["id"].as_i64()))
        .max()
        .unwrap_or(0);

    for row in &mut menu.powers {
        let key = key(row)?;
        if reserved.contains(&key) || !seen.insert(key.clone()) {
            return Err(invalid("插件权限与核心权限或同一清单中的权限重复"));
        }
        let mut id = existing(tx, plugin, &key).await?;
        if !menu.manual {
            let requested = row["id"]
                .as_i64()
                .filter(|id| *id > 0)
                .ok_or_else(|| invalid("插件权限缺少正整数 ID"))?;
            if id.is_none() {
                let available = if occupied.contains(&requested) {
                    last = last.checked_add(1).ok_or_else(|| invalid("权限 ID 超出范围"))?;
                    last
                } else {
                    requested
                };
                occupied.insert(available);
                new_ids.insert(available);
                id = Some(available);
            }
            let resolved = id.ok_or_else(|| invalid("无法绑定权限"))?;
            if assigned.insert(requested, resolved).is_some() {
                return Err(invalid("插件权限 ID 重复"));
            }
            row["id"] = json!(resolved);
        }
        owners.push((key, id));
    }

    let mut count = 0;
    if !menu.manual {
        for row in &mut menu.powers {
            let parent = row["parent_id"]
                .as_i64()
                .or_else(|| row["parent_id"].as_str()?.parse().ok())
                .ok_or_else(|| invalid("插件权限缺少有效的父级 ID"))?;
            let resolved = assigned.get(&parent).copied().unwrap_or(parent);
            if row["id"] == resolved || (resolved != 0 && !occupied.contains(&resolved)) {
                return Err(invalid("插件权限父级无效"));
            }
            row["parent_id"] = json!(resolved);
        }
        let data = json!({"powers":menu.powers});
        count = pear::import_counts(tx, &data.to_string(), false).await?[1];
        let mut granted = HashSet::new();
        for role in menu.roles {
            let code = role.code.as_str();
            let role_id = db::query!(tx, "SELECT id FROM admin_role WHERE code={code} ORDER BY id LIMIT 1")
                .scalar::<i64>()
                .await?;
            for requested in role.power_ids {
                let id = *assigned
                    .get(&requested)
                    .ok_or_else(|| invalid("插件角色引用了未声明的权限"))?;
                if let Some(role_id) = role_id
                    && new_ids.contains(&id)
                    && granted.insert((role_id, id))
                {
                    db::query!(
                        tx,
                        "INSERT INTO admin_role_power(role_id,power_id) VALUES ({role_id},{id})"
                    )
                    .insert()
                    .await?;
                }
            }
        }
    }
    for (key, id) in owners {
        bind(tx, plugin, &key, id).await?;
    }
    Ok(count)
}

fn reserved_keys() -> laravel::Result<HashSet<String>> {
    let core: Value = serde_json::from_str(pear::INITIAL)?;
    let mut keys: HashSet<String> = core["powers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(key)
        .collect::<laravel::Result<_>>()?;
    keys.insert("code:system:user:access:grant".into());
    Ok(keys)
}

async fn bind(tx: &mut Transaction<'_>, plugin: &str, key: &str, id: Option<i64>) -> laravel::Result<()> {
    let owner = db::query!(
        tx,
        "SELECT plugin_id FROM pear_plugin_powers WHERE permission_key={key}"
    )
    .scalar::<String>()
    .await?;
    if let Some(owner) = owner {
        if owner != plugin {
            return Err(invalid("插件权限归属冲突"));
        }
        db::query!(
            tx,
            "UPDATE pear_plugin_powers SET power_id={id} WHERE permission_key={key} AND plugin_id={plugin}"
        )
        .update()
        .await?;
    } else {
        db::query!(
            tx,
            "INSERT INTO pear_plugin_powers(plugin_id,permission_key,power_id) VALUES ({plugin},{key},{id})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner<'a> {
    plugin_id: &'a str,
    permission_key: &'a str,
    power_id: i64,
}

impl Owner<'_> {
    fn validate(&self) -> bool {
        let id = self.plugin_id.as_bytes();
        self.power_id > 0
            && id.len() <= 64
            && id.first().is_some_and(u8::is_ascii_alphabetic)
            && id.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            && self
                .permission_key
                .split_once(':')
                .is_some_and(|(kind, value)| matches!(kind, "code" | "group") && !value.trim().is_empty())
    }
}

pub(crate) async fn restore(tx: &mut Transaction<'_>, data: &Value) -> laravel::Result<()> {
    if let Some(owners) = data.get("plugin_powers") {
        let reserved = reserved_keys()?;
        let powers = data["powers"].as_array().ok_or_else(|| invalid("缺少权限列表"))?;
        let by_id: HashMap<_, _> = powers.iter().filter_map(|p| Some((p["id"].as_i64()?, p))).collect();
        let mut keys = HashSet::new();
        let mut ids = HashSet::new();
        let owners = Vec::<Owner>::deserialize(owners).map_err(|e| laravel::Error::new(422, e))?;
        for owner in owners {
            let power = by_id.get(&owner.power_id).ok_or_else(|| invalid("插件引用未知权限"))?;
            if !owner.validate()
                || reserved.contains(owner.permission_key)
                || key(power).is_ok_and(|k| reserved.contains(&k))
                || !keys.insert(owner.permission_key)
                || !ids.insert(owner.power_id)
            {
                return Err(invalid("插件权限绑定无效"));
            }
            bind(tx, owner.plugin_id, owner.permission_key, Some(owner.power_id)).await?;
        }
    }
    // A v1 export contains no ownership metadata. Recover it by the stable permission key.
    let unbound = tx
        .query("SELECT permission_key FROM pear_plugin_powers WHERE power_id IS NULL")
        .select_as::<String>()
        .await?;
    for key in unbound {
        if let Some(id) = find_power(tx, &key).await? {
            db::query!(
                tx,
                "UPDATE pear_plugin_powers SET power_id={id} WHERE permission_key={key} AND power_id IS NULL"
            )
            .update()
            .await?;
        }
    }
    Ok(())
}

fn key(row: &Value) -> laravel::Result<String> {
    if let Some(code) = row["code"].as_str().filter(|s| !s.trim().is_empty()) {
        return Ok(format!("code:{code}"));
    }
    if row["type"] == "0"
        && let Some(name) = row["name"].as_str().filter(|s| !s.trim().is_empty())
    {
        return Ok(format!("group:{name}"));
    }
    Err(invalid("插件权限需要非空权限码或菜单组名称"))
}

async fn existing(tx: &mut Transaction<'_>, plugin: &str, key: &str) -> laravel::Result<Option<i64>> {
    if let Some(row) = db::query!(
        tx,
        "SELECT plugin_id,power_id FROM pear_plugin_powers WHERE permission_key={key}"
    )
    .select_one()
    .await?
    {
        if row.try_get::<String>("plugin_id")? != plugin {
            return Err(invalid("插件权限归属冲突"));
        }
        if let Some(id) = row.try_get::<Option<i64>>("power_id")? {
            return Ok(Some(id));
        }
    }
    // Pre-v2 databases already contain menu entries, possibly with operator-assigned IDs.
    find_power(tx, key).await
}

async fn find_power(tx: &mut Transaction<'_>, key: &str) -> laravel::Result<Option<i64>> {
    let rows = match key.split_once(':') {
        Some(("code", code)) => {
            db::query!(tx, "SELECT id FROM admin_power WHERE code={code}")
                .select()
                .await?
        }
        Some(("group", name)) => {
            db::query!(
                tx,
                "SELECT id FROM admin_power WHERE type='0' AND coalesce(code,'')='' AND name={name}"
            )
            .select()
            .await?
        }
        _ => return Err(invalid("插件权限键无效")),
    };
    if rows.len() > 1 {
        return Err(invalid("现有权限码或分组名称不唯一"));
    }
    rows.first().map(|row| row.try_get("id")).transpose()
}

fn invalid(message: &'static str) -> laravel::Error {
    laravel::Error::new(422, std::io::Error::other(message))
}

pub async fn hidden_power_ids() -> laravel::Result<Vec<i64>> {
    Ok(hidden().await?.into_iter().map(|(id, _)| id).collect())
}

pub async fn hidden_codes() -> laravel::Result<Vec<String>> {
    Ok(hidden()
        .await?
        .into_iter()
        .filter_map(|(_, code)| code.filter(|s| !s.is_empty()))
        .collect())
}

async fn hidden() -> laravel::Result<Vec<(i64, Option<String>)>> {
    // Plugin IDs are never empty. The sentinel also handles installations without active plugins.
    let active: Vec<_> = super::active().map(|p| p.id).chain([""]).collect();
    db::query!(
        "WITH RECURSIVE hidden(id) AS (
            SELECT p.id FROM pear_plugin_powers r JOIN admin_power p
              ON p.id=r.power_id OR (r.power_id IS NULL AND
                ((substr(r.permission_key,1,5)='code:' AND substr(r.permission_key,6)=p.code) OR
                 (p.type='0' AND coalesce(p.code,'')='' AND substr(r.permission_key,1,6)='group:'
                    AND substr(r.permission_key,7)=p.name)))
            WHERE r.plugin_id NOT IN ({...active})
            UNION SELECT p.id FROM admin_power p JOIN hidden h ON p.parent_id=h.id
         ) SELECT p.id,p.code FROM hidden h JOIN admin_power p ON p.id=h.id"
    )
    .select()
    .await?
    .into_iter()
    .map(|row| Ok((row.try_get("id")?, row.try_get("code")?)))
    .collect()
}
