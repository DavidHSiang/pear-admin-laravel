use crate::plugins::{INSTALLED, Plugin};
use laravel::config::{Env, Section};
use std::collections::HashSet;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Clone, Section)]
pub struct Pear {
    #[env(with = active_plugins, default = Vec::new())]
    pub active: Vec<&'static Plugin>,
}

#[expect(clippy::unnecessary_wraps, reason = "Section's custom readers must return Option")]
fn active_plugins(env: &Env) -> Option<Vec<&'static Plugin>> {
    let path = std::path::PathBuf::from(env.get::<String>("APP_BASE_PATH").unwrap_or_else(|| ".".into()))
        .join("plugins/enabled.json");
    let mut enabled: HashSet<String> = match std::fs::read(&path) {
        Ok(content) => serde_json::from_slice(&content).expect("plugins/enabled.json must be an array of plugin IDs"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => INSTALLED
            .iter()
            .filter(|p| p.default_enabled)
            .map(|p| p.id.to_owned())
            .collect(),
        Err(e) => panic!("Could not read {}: {e}", path.display()),
    };
    // A deployment may opt in to extra plugins using the original v1 variable.
    let ids = |key| {
        env.get::<String>(key)
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    if env.get::<String>("APP_ENV").as_deref() == Some("testing")
        && env.get::<bool>("PEAR_TEST_DEFAULTS").unwrap_or(false)
    {
        enabled = INSTALLED
            .iter()
            .filter(|p| p.default_enabled)
            .map(|p| p.id.to_owned())
            .collect();
    }
    enabled.extend(ids("PEAR_PLUGINS"));
    for name in ids("PEAR_DISABLED_PLUGINS") {
        enabled.remove(&name);
    }

    let mut active: Vec<&Plugin> = Vec::new();
    let mut policies = HashSet::new();
    for (method, path, _) in crate::http::handlers::pear::ROUTES
        .iter()
        .chain(crate::http::handlers::account_access::ROUTES)
        .chain(crate::accounts::ROUTES)
    {
        policies.insert((*method, *path));
    }
    for p in INSTALLED {
        if !enabled.contains(p.id) {
            continue;
        }
        // INSTALLED is sorted topologically. A disabled prerequisite also disables its dependants.
        if !p.required.iter().all(|dep| active.iter().any(|p| p.id == *dep)) {
            tracing::warn!(plugin = p.id, "Disabled because a required plugin is inactive");
            continue;
        }
        for (method, path, _) in p.hooks.policies {
            assert!(
                policies.insert((*method, *path)),
                "Duplicate route {method} {path} in {}",
                p.id
            );
        }
        active.push(p);
    }
    Some(active)
}
