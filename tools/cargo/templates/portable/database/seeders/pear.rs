use std::collections::HashSet;

use laravel::db::{AssertSqlSafe, Transaction};
use laravel::time::civil::DateTime;
use serde_json::{Value, json};

pub const INITIAL: &str = include_str!("../../resources/pear/seed.json");

const ENTITIES: &[(&str, &str, &str)] = &[
    (
        "depts",
        "admin_dept",
        "id, parent_id, dept_name, sort, leader, phone, email, status, remark, address, create_at, update_at",
    ),
    (
        "powers",
        "admin_power",
        "id, name, type, code, url, open_type, parent_id, icon, sort, create_time, update_time, enable",
    ),
    (
        "roles",
        "admin_role",
        "id, name, code, enable, remark, details, sort, create_time, update_time",
    ),
    (
        "users",
        "admin_user",
        "id, username, realname, avatar, remark, password_hash, enable, dept_id, create_at, update_at",
    ),
];

pub async fn import(tx: &mut Transaction<'_>, source: &str, force: bool) -> laravel::Result<()> {
    import_counts(tx, source, force).await.map(|_| ())
}

pub(crate) async fn lock(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if crate::portable::mysql() {
        tx.query("SELECT id FROM admin_power ORDER BY id LIMIT 1 FOR UPDATE")
            .select_one()
            .await?;
    } else {
        // Acquire SQLite's write lock before reading IDs for an incremental import.
        tx.query("UPDATE admin_power SET id=id WHERE 1=0").update().await?;
    }
    Ok(())
}

pub async fn import_counts(tx: &mut Transaction<'_>, source: &str, force: bool) -> laravel::Result<[u64; 4]> {
    let mut data: Value = serde_json::from_str(source).map_err(|error| laravel::Error::new(422, error))?;
    if !data.is_object() || !ENTITIES.iter().any(|(name, _, _)| data.get(*name).is_some()) {
        return Err(invalid("文件缺少系统数据列表"));
    }
    let now = laravel::now().strftime("%Y-%m-%d %H:%M:%S").to_string();
    for &(name, _, _) in ENTITIES {
        if data.get(name).is_none() {
            data[name] = json!([]);
        }
        let rows = data[name]
            .as_array_mut()
            .ok_or_else(|| invalid("系统数据列表格式无效"))?;
        let (created, updated) = if matches!(name, "roles" | "powers") {
            ("create_time", "update_time")
        } else {
            ("create_at", "update_at")
        };
        for row in rows {
            numeric(&row["id"])?;
            let fields = row.as_object_mut().ok_or_else(|| invalid("数据行格式无效"))?;
            fields.entry(created).or_insert_with(|| json!(now));
            fields.entry(updated).or_insert_with(|| json!(now));
            if name == "users" {
                if fields.remove("initial_admin") == Some(json!(true)) {
                    super::initial_admin::fill(fields)?;
                }
                fields
                    .entry("avatar")
                    .or_insert_with(|| json!("/static/system/admin/images/avatar.jpg"));
                fields.entry("enable").or_insert_with(|| json!(0));
            }
        }
    }
    lock(tx).await?;
    if force {
        for sql in [
            "DELETE FROM pear_remember_sessions",
            "DELETE FROM admin_user_role",
            "DELETE FROM admin_role_power",
            "DELETE FROM admin_user",
            "DELETE FROM admin_role",
            "DELETE FROM admin_power",
            "DELETE FROM admin_dept",
        ] {
            tx.query(sql).delete().await?;
        }
    }
    let mut counts = [0; 4];
    for (i, &(name, table, columns)) in ENTITIES.iter().enumerate() {
        let Some(rows) = data[name].as_array().filter(|rows| !rows.is_empty()) else {
            continue;
        };
        // Table and column names come exclusively from ENTITIES. All imported values are bound.
        let mut ids: HashSet<_> = tx
            .query(AssertSqlSafe(format!("SELECT id FROM {table}")))
            .select_as::<i64>()
            .await?
            .into_iter()
            .collect();
        let fields: Vec<_> = columns.split(", ").collect();
        let placeholders = vec!["?"; fields.len()].join(",");
        let sql = format!("INSERT INTO {table} ({columns}) VALUES ({placeholders})");
        for row in rows {
            if !ids.insert(numeric(&row["id"])?) {
                continue;
            }
            let mut query = tx.query(AssertSqlSafe(sql.as_str()));
            for &field in &fields {
                let value = &row[field];
                query = match field {
                    _ if value.is_null() => query.bind(None::<i64>),
                    "id" | "parent_id" | "sort" | "status" | "enable" | "dept_id" => query.bind(numeric(value)?),
                    "create_at" | "update_at" | "create_time" | "update_time" => {
                        let date = value
                            .as_str()
                            .and_then(|v| v.parse::<DateTime>().ok())
                            .ok_or_else(|| invalid("日期格式无效"))?;
                        query.bind(date.strftime("%Y-%m-%d %H:%M:%S").to_string())
                    }
                    _ => query.bind(value.as_str().ok_or_else(|| invalid("文本字段格式无效"))?),
                };
            }
            counts[i] += query.insert().await?.rows_affected();
        }
    }
    if force {
        crate::plugins::data::restore(tx, &data).await?;
    }
    for (entities, relations, remove, insert) in [
        (
            "users",
            "role_ids",
            "DELETE FROM admin_user_role WHERE user_id=?",
            "INSERT INTO admin_user_role (user_id,role_id) SELECT ?,id FROM admin_role WHERE id=?",
        ),
        (
            "roles",
            "power_ids",
            "DELETE FROM admin_role_power WHERE role_id=?",
            "INSERT INTO admin_role_power (role_id,power_id) SELECT ?,id FROM admin_power WHERE id=?",
        ),
    ] {
        for row in data[entities].as_array().into_iter().flatten() {
            let id = numeric(&row["id"])?;
            if let Some(ids) = row[relations].as_array().filter(|ids| !ids.is_empty()) {
                tx.query(remove).bind(id).delete().await?;
                let mut seen = HashSet::new();
                for related in ids {
                    let related = numeric(related)?;
                    if seen.insert(related) {
                        tx.query(insert).bind(id).bind(related).insert().await?;
                    }
                }
            }
        }
    }
    Ok(counts)
}

fn invalid(message: &str) -> laravel::Error {
    laravel::Error::new(422, std::io::Error::other(message.to_owned()))
}

pub(crate) fn numeric(value: &Value) -> laravel::Result<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| invalid("ID 必须为整数"))
}
