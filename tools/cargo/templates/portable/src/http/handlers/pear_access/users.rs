async fn data(Query(filters): Query<Filters>) -> ApiResult {
    let username = format!("%{}%", escaped(filters.username.as_deref().unwrap_or("")));
    let realname = format!("%{}%", escaped(filters.realname.as_deref().unwrap_or("")));
    let dept = filters.dept_id.filter(|id| *id != 0);
    let query = db::table("admin_user as u")
        .left_join("admin_dept as d", db::col("d.id").eq(db::col("u.dept_id")))
        .select([
            "u.id",
            "u.username",
            "u.realname",
            "u.enable",
            "u.create_at",
            "u.update_at",
            "d.dept_name",
        ])
        .filter(db::raw!("LOWER(COALESCE(u.username,'')) LIKE LOWER({username})"))
        .filter(db::raw!("LOWER(COALESCE(u.realname,'')) LIKE LOWER({realname})"))
        .when_some(dept, |query, id| query.filter(db::col("u.dept_id").eq(id)))
        .order_by("u.id");
    let (mut items, total) = filters.page(query).await?;
    for item in &mut items {
        for column in ["create_at", "update_at"] {
            if let Some(date) = item[column].as_str() {
                item[column] = Value::String(crate::portable::http_date(date));
            }
        }
    }
    Ok(filters.table(Value::Array(items), total, ""))
}
