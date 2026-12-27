use anyhow::Result;
use serde_json::json;
use std::fs;
use std::path::Path;
#[cfg(unix)]
use {super::Catalog, anyhow::ensure, serde_json::Value};

#[cfg(unix)]
pub(super) fn create(root: &Path, installed: &Catalog, path: &Path, id: &str) -> Result<()> {
    let route = format!("/system/{id}");
    let code = format!("system:{id}:main");
    let seed = root.join("resources/pear/seed.json");
    let menus = installed.values().map(|p| p.path.join("permissions/menu.json"));
    for file in std::iter::once(seed).chain(menus) {
        if !file.is_file() {
            continue;
        }
        let menu: Value = serde_json::from_slice(&fs::read(&file)?)?;
        let Some(powers) = menu["powers"].as_array() else {
            anyhow::bail!("权限数据格式无效 {}", file.display());
        };
        for power in powers {
            ensure!(power.is_object(), "权限数据格式无效 {}", file.display());
            let url = power["url"].as_str().unwrap_or("").trim_end_matches('/');
            ensure!(
                url != route && power["code"] != code,
                "已有同名路由或权限，无法创建插件 {id}。"
            );
        }
    }

    write(path, id, false)
}

pub(super) fn write(path: &Path, id: &str, standalone: bool) -> Result<()> {
    let prefix = if standalone {
        String::new()
    } else {
        format!("plugins/{id}/")
    };
    let layout = if standalone { "standalone = true\n" } else { "" };
    let route = format!("/system/{id}");
    let code = format!("system:{id}:main");
    let views = path.join(format!("resources/views/plugins/{id}"));
    fs::create_dir_all(&views)?;
    fs::create_dir(path.join("src"))?;
    fs::create_dir(path.join("permissions"))?;
    fs::write(
        path.join("plugin.toml"),
        format!(
            r#"[plugin]
id = "{id}"
name = "{id}"
version = "0.1.0"
category = "business"
description = "{id} 示例页面"
default_enabled = true
{layout}
[dependencies]
required = []
optional = []
"#
        ),
    )?;
    let menu = json!({"powers": [{
        "id": 1000 + crc32fast::hash(id.as_bytes()) % 8000,
        "name": id, "type": "1", "code": code, "url": format!("{route}/"),
        "parent_id": 1, "open_type": "_iframe", "icon": "layui-icon layui-icon-list",
        "sort": 20, "enable": 1
    }]});
    fs::write(path.join("permissions/menu.json"), format!("{menu:#}\n"))?;
    fs::write(path.join("src/mod.rs"), HANDLER.replace("__ID__", id))?;
    fs::write(
        views.join("index.html"),
        format!(
            r#"<!doctype html>
<html lang="zh-CN">
<head>
    <meta charset="utf-8">
    <title>{id}</title>
    {{% include 'system.common.header' %}}
</head>
<body class="pear-container">
    <div class="layui-card">
        <div class="layui-card-header">{id}</div>
        <div class="layui-card-body">编辑 {prefix}resources/views/plugins/{id}/index.html 自定义此页面。</div>
    </div>
</body>
</html>
"#
        ),
    )?;
    Ok(())
}

const HANDLER: &str = r#"use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::pear::{Policy, render};
use crate::plugins::Hooks;

const URL: &str = "/system/__ID__/";
const TEMPLATE: &str = "plugins/__ID__/index";

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: &[(
        "GET",
        URL,
        Policy {
            login: true,
            permission: Some("system:__ID__:main"),
            audit: false,
            limit: None,
        },
    )],
    ..Hooks::EMPTY
};

fn routes(route: &mut Router) {
    route.get(URL, index);
}

async fn index(req: Request) -> laravel::Result<Response> {
    render(&req, TEMPLATE, json!({})).await
}
"#;
