async fn export_data() -> laravel::Result<Value> {
    let mut tx = db::begin().await?;
    let mut data = json!({});
    for (name, sql) in [
        (
            "plugin_powers",
            "SELECT * FROM pear_plugin_powers WHERE power_id IS NOT NULL ORDER BY power_id",
        ),
        ("depts", "SELECT * FROM admin_dept ORDER BY id"),
        ("powers", "SELECT * FROM admin_power ORDER BY id"),
        ("roles", "SELECT * FROM admin_role ORDER BY id"),
        ("users", "SELECT * FROM admin_user ORDER BY id"),
    ] {
        data[name] = Value::Array(
            tx.query(sql)
                .select()
                .await?
                .iter()
                .map(crate::portable::row)
                .collect::<laravel::Result<Vec<_>>>()?,
        );
    }
    for (name, field, sql) in [
        (
            "roles",
            "power_ids",
            "SELECT role_id, power_id FROM admin_role_power ORDER BY role_id, power_id",
        ),
        (
            "users",
            "role_ids",
            "SELECT user_id, role_id FROM admin_user_role ORDER BY user_id, role_id",
        ),
    ] {
        let mut relations: HashMap<i64, Vec<i64>> = HashMap::new();
        for (id, related) in tx.query(sql).select_as::<(i64, i64)>().await? {
            relations.entry(id).or_default().push(related);
        }
        for row in data[name].as_array_mut().into_iter().flatten() {
            let id = pear::numeric(&row["id"])?;
            row[field] = json!(relations.remove(&id).unwrap_or_default());
        }
    }
    tx.commit().await?;
    Ok(data)
}
