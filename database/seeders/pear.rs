use laravel::db::Transaction;
use serde_json::{Value, json};

pub const INITIAL: &str = include_str!("../../resources/pear/seed.json");

const ENTITIES: &[(&str, &str, &str)] = &[
    (
        "depts",
        "admin_dept",
        "INSERT INTO admin_dept (id, parent_id, dept_name, sort, leader, phone, email, status, remark, address, create_at, update_at) SELECT id, parent_id, dept_name, sort, leader, phone, email, status, remark, address, create_at, update_at FROM jsonb_populate_recordset(NULL::admin_dept, $1::text::jsonb) ON CONFLICT (id) DO NOTHING",
    ),
    (
        "powers",
        "admin_power",
        "INSERT INTO admin_power (id, name, type, code, url, open_type, parent_id, icon, sort, create_time, update_time, enable) SELECT id, name, type, code, url, open_type, parent_id, icon, sort, create_time, update_time, enable FROM jsonb_populate_recordset(NULL::admin_power, $1::text::jsonb) ON CONFLICT (id) DO NOTHING",
    ),
    (
        "roles",
        "admin_role",
        "INSERT INTO admin_role (id, name, code, enable, remark, details, sort, create_time, update_time) SELECT id, name, code, enable, remark, details, sort, create_time, update_time FROM jsonb_populate_recordset(NULL::admin_role, $1::text::jsonb) ON CONFLICT (id) DO NOTHING",
    ),
    (
        "users",
        "admin_user",
        "INSERT INTO admin_user (id, username, realname, avatar, remark, password_hash, enable, dept_id, create_at, update_at) SELECT id, username, realname, avatar, remark, password_hash, enable, dept_id, create_at, update_at FROM jsonb_populate_recordset(NULL::admin_user, $1::text::jsonb) ON CONFLICT (id) DO NOTHING",
    ),
];

pub async fn import(tx: &mut Transaction<'_>, source: &str, force: bool) -> laravel::Result<()> {
    import_counts(tx, source, force).await.map(|_| ())
}

pub(crate) async fn lock(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("LOCK TABLE admin_dept, admin_power, admin_role, admin_user, admin_role_power, admin_user_role IN SHARE ROW EXCLUSIVE MODE").statement().await?;
    Ok(())
}

pub async fn import_counts(tx: &mut Transaction<'_>, source: &str, force: bool) -> laravel::Result<[u64; 4]> {
    let mut data: Value = serde_json::from_str(source).map_err(|error| laravel::Error::new(422, error))?;
    if !data.is_object() || !ENTITIES.iter().any(|(name, _, _)| data.get(*name).is_some()) {
        return Err(invalid("文件缺少系统数据列表"));
    }
    let now = tx
        .query("SELECT to_char(localtimestamp, 'YYYY-MM-DD HH24:MI:SS')")
        .scalar::<String>()
        .await?
        .ok_or_else(|| invalid("无法取得数据库时间"))?;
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
                fields
                    .entry("avatar")
                    .or_insert_with(|| json!("/static/system/admin/images/avatar.jpg"));
                fields.entry("enable").or_insert_with(|| json!(0));
            }
        }
    }
    lock(tx).await?;
    if force {
        tx.query("DELETE FROM pear_remember_sessions; DELETE FROM admin_user_role; DELETE FROM admin_role_power; DELETE FROM admin_user; DELETE FROM admin_role; DELETE FROM admin_power; DELETE FROM admin_dept").unprepared().await?;
    }
    let mut counts = [0; 4];
    for (i, &(name, _, sql)) in ENTITIES.iter().enumerate() {
        counts[i] = tx
            .query(sql)
            .bind(data[name].to_string())
            .insert()
            .await?
            .rows_affected();
    }
    if force {
        crate::plugins::data::restore(tx, &data).await?;
    }
    for (entities, relations, remove, insert) in [
        (
            "users",
            "role_ids",
            "DELETE FROM admin_user_role WHERE user_id=$1",
            "INSERT INTO admin_user_role (user_id,role_id) SELECT $1,id FROM admin_role WHERE id=$2 ON CONFLICT DO NOTHING",
        ),
        (
            "roles",
            "power_ids",
            "DELETE FROM admin_role_power WHERE role_id=$1",
            "INSERT INTO admin_role_power (role_id,power_id) SELECT $1,id FROM admin_power WHERE id=$2 ON CONFLICT DO NOTHING",
        ),
    ] {
        for row in data[entities].as_array().into_iter().flatten() {
            let id = numeric(&row["id"])?;
            if let Some(ids) = row[relations].as_array().filter(|ids| !ids.is_empty()) {
                tx.query(remove).bind(id).statement().await?;
                for related in ids {
                    tx.query(insert).bind(id).bind(numeric(related)?).statement().await?;
                }
            }
        }
    }
    // ALTER SEQUENCE participates in rollback; setval would survive a failed restore.
    tx.query(
        "DO $$ DECLARE name text; sequence_id regclass; required bigint; next_value bigint; BEGIN
        FOREACH name IN ARRAY ARRAY['admin_dept','admin_power','admin_role','admin_user'] LOOP
            sequence_id := pg_get_serial_sequence(name, 'id')::regclass;
            EXECUTE format('SELECT COALESCE(MAX(id),0)+1 FROM %I',name) INTO required;
            EXECUTE format('SELECT last_value + is_called::int FROM %s',sequence_id) INTO next_value;
            IF required > next_value THEN
                EXECUTE format('ALTER SEQUENCE %s RESTART WITH %s',sequence_id,required);
            END IF;
        END LOOP; END $$",
    )
    .statement()
    .await?;
    Ok(counts)
}

fn invalid(message: &str) -> laravel::Error {
    laravel::Error::new(422, std::io::Error::other(message.to_owned()))
}

fn numeric(value: &Value) -> laravel::Result<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| invalid("ID 必须为整数"))
}
