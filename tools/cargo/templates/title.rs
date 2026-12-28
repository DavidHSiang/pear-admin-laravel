//! Keep the generated application's name as data, outside executable code and HTML.
use super::edit;
use anyhow::Result;
use std::path::Path;

pub(super) fn core(root: &Path) -> Result<()> {
    edit(
        root,
        "src/app.rs",
        &[(
            "    Application::configure()",
            r#"    Application::configure()
        .with_config(|config, env| {
            if env.get::<String>("APP_NAME").is_none_or(|name| name.trim().is_empty()) {
                let project: serde_json::Value =
                    serde_json::from_str(include_str!("../pear-project.json")).expect("invalid pear-project.json");
                config.app.name = project["display_name"]
                    .as_str()
                    .unwrap_or(env!("CARGO_PKG_NAME"))
                    .into();
            }
        })"#,
            1,
        )],
    )?;
    edit(
        root,
        ".env.example",
        &[(
            "APP_NAME=Laravel",
            "# Defaults to display_name in pear-project.json\n# APP_NAME=\"My Admin\"",
            1,
        )],
    )?;

    // Inertia already shares the Laravel application name as the "name" prop.
    edit(
        root,
        "resources/views/app.html",
        &[("<title>登录</title>", "<title>{{ page.props.name }}</title>", 1)],
    )?;
    edit(
        root,
        "resources/js/pages/PearLogin.tsx",
        &[
            ("interface LoginProps {", "interface LoginProps {\n    name: string;", 1),
            (
                "function PearLogin({ loginOptions",
                "function PearLogin({ name, loginOptions",
                1,
            ),
            (r#"<Head title="登录" />"#, "<Head title={name} />", 1),
            ("<span>Pear Admin 4.0</span>", "<span title={name}>{name}</span>", 1),
        ],
    )?;
    edit(root, "public/static/system/admin/css/other/login.css", &[
        (".top-log {\n\twidth: 50px;", ".top-log {\n\tflex-shrink: 0;\n\twidth: clamp(36px, 11vw, 50px);", 1),
        ("margin-right: 20px;\n\theight: 50px;", "margin-right: clamp(10px, 3vw, 20px);\n\theight: auto;", 1),
        (".top-log-title span {\n\tfont-size: 32px;", ".top-log-title span {\n\tfont-size: clamp(20px, 6vw, 32px);\n\tmin-width: 0;\n\twhite-space: nowrap;\n\toverflow: hidden;\n\ttext-overflow: ellipsis;", 1),
    ])?;

    edit(
        root,
        "src/http/handlers/pear.rs",
        &[(
            r#"    data["permissions"] ="#,
            "    data[\"display_name\"] = json!(laravel::config().app.name);\n    data[\"permissions\"] =",
            1,
        )],
    )?;
    edit(
        root,
        "src/http/handlers/pear_auth.rs",
        &[(
            r#""logo":{"title":"Pear Admin","#,
            r#""logo":{"title":laravel::config().app.name,"#,
            1,
        )],
    )?;
    edit(
        root,
        "resources/views/system/index.html",
        &[
            (
                "<title>Pear Admin Flask</title>",
                "<title>{{ display_name }}</title>",
                1,
            ),
            (
                r#"<span class="title"></span>"#,
                r#"<span class="title" title="{{ display_name }}">{{ display_name }}</span>"#,
                2,
            ),
        ],
    )?;
    for (file, label) in [("login", "Pear Admin 4.0"), ("login_old", "Pear Admin")] {
        edit(
            root,
            &format!("resources/views/system/{file}.html"),
            &[
                ("<title>登录</title>", "<title>{{ display_name }}</title>", 1),
                (label, "{{ display_name }}", 1),
            ],
        )?;
    }
    edit(
        root,
        "public/static/system/component/pear/module/admin.js",
        &[(
            ".html(param.logo.title);",
            r#".text(param.logo.title).attr("title", param.logo.title);"#,
            1,
        )],
    )?;
    edit(root, "public/static/system/admin/css/admin.css", &[(
        ".pear-admin .layui-logo .title {\n\tfont-size: 21px;",
        ".pear-admin .layui-logo .title {\n\tdisplay: inline-block;\n\tmax-width: calc(100% - 56px);\n\tvertical-align: middle;\n\toverflow: hidden;\n\twhite-space: nowrap;\n\ttext-overflow: ellipsis;\n\tfont-size: 21px;",
        1,
    )])
}

pub(super) fn plugins(root: &Path) -> Result<()> {
    for id in ["helloworld", "replacePage"] {
        edit(
            root,
            &format!("{id}/resources/views/{id}_index.html"),
            &[("pear-admin-flask", "{{ display_name|default('pear-admin-flask') }}", 2)],
        )?;
    }
    Ok(())
}
