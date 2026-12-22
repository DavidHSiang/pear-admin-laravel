type Entity = (&'static str, &'static str, &'static str);

pub struct AdminData {
    pub label: &'static str,
    pub seed: &'static str,
    pub installed: &'static str,
    pub entity: Entity,
    pub user_key: &'static str,
    pub user_fields: &'static str,
    pub clear: &'static str,
    pub export: &'static str,
}

// Include installed sources even when the corresponding menu is disabled, so backups stay complete.
pub(crate) fn extension() -> Option<&'static AdminData> {
    crate::plugins::INSTALLED.iter().find_map(|p| p.hooks.admin_data)
}

pub(crate) fn initial(include_rows: bool) -> laravel::Result<Value> {
    let mut data: Value = serde_json::from_str(INITIAL)?;
    if let Some(extra) = extension() {
        let mut supplement: Value = serde_json::from_str(extra.seed)?;
        if include_rows {
            let group = extra.entity.0;
            data[group] = supplement[group].take();
        }
        for user in data["users"].as_array_mut().into_iter().flatten() {
            let id = numeric(&user["id"])?.to_string();
            if let Some(value) = supplement["assignments"].get(&id) {
                user[extra.user_key] = value.clone();
            }
        }
    }
    Ok(data)
}
