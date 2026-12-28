//! Split the verified user and organization templates into a standalone account
//! editor and an optional plugin. Both editors use the same write transaction.
use super::edit;
use crate::settings::Driver;
use anyhow::{Context, Result};
use std::{fs, path::Path};

const ACCESS: &str = "src/http/handlers/pear_access.rs";
const DEPARTMENTS: &str = "src/http/handlers/pear_access/departments.rs";
const USERS: &str = "src/http/handlers/pear_access/users.rs";
const USER_STYLE: &str = "public/static/system/admin/css/other/user.css";
const DEPT_STYLE: &str = "public/static/system/admin/css/other/dept.css";
const USER_VIEW: &str = "resources/views/system/user";
const DEPT_VIEW: &str = "resources/views/system/dept";
const PORTABLE_DATA: &str = include_str!("portable/src/http/handlers/pear_access/users.rs");

pub(super) fn extract(core: &Path, plugin: &Path) -> Result<()> {
    fs::create_dir_all(plugin.join("src"))?;
    fs::write(plugin.join("src/mod.rs"), include_str!("accounts/entry.rs"))?;
    handlers(
        plugin,
        &fs::read_to_string(core.join(DEPARTMENTS))?,
        section(
            &fs::read_to_string(core.join(USERS))?,
            "async fn data(",
            "async fn store(",
        )?,
    )?;
    let views = plugin.join(DEPT_VIEW);
    fs::create_dir_all(views.join("user"))?;
    for page in ["main.html", "add.html", "edit.html"] {
        fs::copy(core.join(DEPT_VIEW).join(page), views.join(page))?;
        fs::copy(core.join(USER_VIEW).join(page), views.join("user").join(page))?;
    }
    fs::create_dir_all(plugin.join("public/static/system/admin/css/other"))?;
    fs::copy(core.join(USER_STYLE), plugin.join(DEPT_STYLE))?;
    edit(
        &views,
        "user/main.html",
        &[("css/other/user.css", "css/other/dept.css", 1)],
    )
}

pub(super) fn plugin(root: &Path, driver: Driver) -> Result<()> {
    if driver != Driver::Postgres {
        handlers(
            root,
            include_str!("portable/src/http/handlers/pear_access/departments.rs"),
            PORTABLE_DATA,
        )?;
    }
    Ok(())
}

fn handlers(plugin: &Path, departments: &str, data: &str) -> Result<()> {
    let departments = departments.replace(
        "async fn edit(Query(filters): Query<Filters>",
        "async fn edit(Query(filters): Query<DepartmentFilter>",
    );
    fs::write(plugin.join("src/departments.rs"), departments)?;
    let data = data
        .replace(
            "Query<Filters>)",
            "Query<Filters>, Query(scope): Query<DepartmentFilter>)",
        )
        .replace("filters.dept_id", "scope.dept_id");
    fs::write(
        plugin.join("src/users.rs"),
        format!("{}\n{}\n", include_str!("accounts/users.rs"), data.trim_end()),
    )?;
    Ok(())
}

fn section<'a>(source: &'a str, from: &str, until: &str) -> Result<&'a str> {
    let (_, block) = source.split_at(source.find(from).with_context(|| format!("用户模板缺少 {from}"))?);
    let (content, _) = block
        .split_once(until)
        .with_context(|| format!("用户模板缺少 {until}"))?;
    Ok(content)
}

// Reuse the host's session checks, access rules and account writes. The portable
// template only supplies SQL and row conversions that differ from PostgreSQL.
pub(super) fn portable(root: &Path) -> Result<()> {
    portable_export(root)?;
    portable_menu(root)?;
    portable_users(root)
}

fn portable_export(root: &Path) -> Result<()> {
    let console = "src/console/pear_admin.rs";
    let command = fs::read_to_string(root.join(console))?;
    edit(
        root,
        console,
        &[
            ("use std::fs;", "use std::collections::HashMap;\nuse std::fs;", 1),
            ("use serde_json::Value;", "use serde_json::{Value, json};", 1),
            (
                "async fn export(",
                concat!(include_str!("portable/src/console/pear_admin.rs"), "\nasync fn export("),
                1,
            ),
            (
                section(
                    &command,
                    "        None => db::query!(\"SELECT 'data_'",
                    "    let path = data_dir().join(format!",
                )?,
                r#"        None => format!("data_{}", laravel::now().strftime("%Y%m%d_%H%M%S")),
    };
    let mut data = export_data().await?;
"#,
                1,
            ),
        ],
    )
}

fn portable_menu(root: &Path) -> Result<()> {
    edit(
        root,
        "src/http/handlers/pear_auth.rs",
        &[
            (
                "SELECT to_jsonb(m)::text AS document FROM (\n            SELECT",
                "SELECT",
                1,
            ),
            (r#"p.open_type AS \"openType\""#, "p.open_type AS openType", 1),
            ("p.id DESC\n         ) AS m", "p.id DESC", 1),
            (
                r#"let mut node: Value =
            serde_json::from_str(&row.try_get::<String>("document")?).map_err(|_| laravel::abort(500))?;"#,
                "let mut node = crate::portable::row(&row)?;",
                1,
            ),
        ],
    )
}

fn portable_users(root: &Path) -> Result<()> {
    let source = fs::read_to_string(root.join(USERS))?;
    edit(
        root,
        USERS,
        &[
            (
                "SELECT to_jsonb(r) AS item FROM admin_role r",
                "SELECT * FROM admin_role",
                1,
            ),
            (
                ".into_iter()\n        .map(|r| r.try_get(\"item\"))",
                ".iter()\n        .map(crate::portable::row)",
                1,
            ),
            (
                section(&source, "async fn data(", "async fn store(")?.trim_end(),
                PORTABLE_DATA.trim_end(),
                1,
            ),
            (
                r#"    let id=db::query!(tx,"INSERT INTO admin_user (username,realname,password_hash,enable,dept_id,avatar,create_at,update_at)
        VALUES ({username},{realname},{encoded},1,{dept},'/static/system/admin/images/avatar.jpg',localtimestamp,localtimestamp)
        ON CONFLICT (username) DO NOTHING RETURNING id").scalar::<i64>().await?;
    let Some(id) = id else {
        return Ok(message(false, "用户已经存在"));
    };"#,
                r#"    let inserted = db::query!(
        tx,
        "INSERT INTO admin_user (username,realname,password_hash,enable,dept_id,avatar,create_at,update_at)
         VALUES ({username},{realname},{encoded},1,{dept},'/static/system/admin/images/avatar.jpg',CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)"
    ).insert().await;
    if let Err(error) = inserted {
        if db::is_unique_violation(&error) {
            return Ok(message(false, "用户已经存在"));
        }
        return Err(error);
    }
    let id = db::query!(tx, "SELECT id FROM admin_user WHERE username={username}")
        .scalar::<i64>()
        .await?
        .or_abort(500)?;"#,
                1,
            ),
            (
                r#"db::query!(tx,"INSERT INTO admin_user_role(user_id,role_id) SELECT {id}::bigint,id FROM admin_role WHERE id IN ({...roles})").insert().await?;"#,
                r#"db::query!(
            tx,
            "INSERT INTO admin_user_role(user_id,role_id) SELECT {id},id FROM admin_role WHERE id IN ({...roles})"
        )
        .insert()
        .await?;"#,
                1,
            ),
            ("update_at=localtimestamp", "update_at=CURRENT_TIMESTAMP", 3),
            (
                r#"    let n = db::query!("UPDATE admin_user SET realname={name},remark={details},update_at=CURRENT_TIMESTAMP WHERE id={id}")
        .update()
        .await?;"#,
                r#"    let n =
        db::query!("UPDATE admin_user SET realname={name},remark={details},update_at=CURRENT_TIMESTAMP WHERE id={id}")
            .update()
            .await?;"#,
                1,
            ),
            (
                r#"    if n == 0 {
        return Ok(message(false, "数据错误"));"#,
                r#"    // MySQL returns zero when only the role links changed.
    if n == 0
        && db::query!(
            tx,
            "SELECT id FROM admin_user WHERE id={id} AND is_root=0 AND account_id IS NULL"
        )
        .scalar::<i64>()
        .await?
        .is_none()
    {
        return Ok(message(false, "数据错误"));"#,
                1,
            ),
            (
                r#"Ok(changed(n, if enabled == 1 { "启动成功" } else { "禁用成功" }, "出错啦"))"#,
                r#"updated(
        "admin_user",
        id,
        n,
        if enabled == 1 { "启动成功" } else { "禁用成功" },
        "出错啦",
    )
    .await"#,
                1,
            ),
            (
                r#"Ok(changed(n, "更新成功", "出错啦"))"#,
                r#"updated("admin_user", id, n, "更新成功", "出错啦").await"#,
                1,
            ),
        ],
    )
}

pub(super) fn core(root: &Path, driver: Driver) -> Result<()> {
    fs::remove_file(root.join(DEPARTMENTS))?;
    edit(
        root,
        "src/routes/web.rs",
        &[("pear_access::routes(route);", "pear_access::routes(route, plugins);", 1)],
    )?;
    edit(
        root,
        ACCESS,
        &[
            ("organization, account,", "account", 1),
            ("mod departments;\n", "", 1),
            ("mod users;", "pub(crate) mod users;", 1),
            ("type PageResult", "pub(crate) type PageResult", 1),
            ("type ApiResult", "pub(crate) type ApiResult", 1),
            (
                "pub fn routes(route: &mut Router) {\n    departments::routes(route);",
                "pub fn routes(route: &mut Router, plugins: &crate::config::services::Pear) {",
                1,
            ),
            (
                "    users::routes(route);",
                "    let views = plugins.active.iter().find_map(|p| p.hooks.user_routes);\n    users::routes(route, views);",
                1,
            ),
            ("    #[serde(rename = \"deptId\")]\n    dept_id: Option<i64>,\n", "", 1),
            ("struct Filters {", "pub(crate) struct Filters {", 1),
            ("    realname:", "    pub(crate) realname:", 1),
            ("    username:", "    pub(crate) username:", 1),
            ("    fn table(", "    pub(crate) fn table(", 1),
            ("struct BatchIds {", "pub(crate) struct BatchIds {", 1),
            ("enum Ids {", "pub(crate) enum Ids {", 1),
            ("    fn checked(", "    pub(crate) fn checked(", 1),
            ("fn message(", "pub(crate) fn message(", 1),
            ("fn changed(", "pub(crate) fn changed(", 1),
            ("fn body(", "pub(crate) fn body(", 1),
            ("fn escaped(", "pub(crate) fn escaped(", 1),
            ("fn text(", "pub(crate) fn text(", 1),
            ("fn integer(", "pub(crate) fn integer(", 1),
            ("fn flat_tree(", "pub(crate) fn flat_tree(", 1),
            ("fn nested_tree(", "pub(crate) fn nested_tree(", 1),
        ],
    )?;
    if driver == Driver::Postgres {
        edit(root, ACCESS, &[("    fn page(", "    pub(crate) fn page(", 1)])?;
        edit(
            root,
            USERS,
            &[
                (",d.dept_name", "", 1),
                (" LEFT JOIN admin_dept d ON d.id=u.dept_id", "", 1),
                ("\n            AND ({dept}::bigint IS NULL OR u.dept_id={dept})", "", 1),
            ],
        )?;
    } else {
        edit(
            root,
            ACCESS,
            &[
                ("    async fn page(", "    pub(crate) async fn page(", 1),
                ("async fn updated(", "pub(crate) async fn updated(", 1),
            ],
        )?;
        let source = fs::read_to_string(root.join(USERS))?;
        edit(
            root,
            USERS,
            &[
                (section(&source, "        .left_join(", "        .select(")?, "", 1),
                ("            \"d.dept_name\",\n", "", 1),
                (
                    section(&source, "        .when_some(dept,", "        .order_by(")?,
                    "",
                    1,
                ),
            ],
        )?;
    }
    user_handlers(root)?;
    user_views(root)
}

fn user_handlers(root: &Path) -> Result<()> {
    let source = fs::read_to_string(root.join(USERS))?;
    let update = source
        .find("UPDATE admin_user SET realname={realname},dept_id={dept},update_at=CURRENT_TIMESTAMP")
        .context("缺少已关联账号资料更新。")?;
    let from = source[..update]
        .rfind("        db::query!(")
        .context("缺少资料更新语句。")?;
    let end = source[update..].find(".await?;").context("缺少资料更新结果。")?;
    let profile = &source[from..update + end + ".await?;".len()];
    edit(
        root,
        USERS,
        &[
            (
                section(
                    &source,
                    "pub(super) fn routes(",
                    "    route.put(\"/system/user/update\"",
                )?,
                r#"pub(super) fn routes(route: &mut Router, views: Option<fn(&mut Router)>) {
    if let Some(register) = views {
        register(route);
    } else {
        route.get("/system/user/", index);
        route.get("/system/user/data", data);
        route.get("/system/user/add", create);
        route.get("/system/user/edit/{id}", edit);
    }
    route.post("/system/user/save", store);
    route.delete("/system/user/remove/{id}", destroy);
"#,
                1,
            ),
            ("async fn all_roles(", "pub(crate) async fn all_roles(", 1),
            (
                "async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {",
                r#"async fn edit(Params(id): Params<i64>, request: Request) -> PageResult {
    render(&request, "system/user/edit.html", editor(id).await?).await
}

pub(crate) async fn editor(id: i64) -> laravel::Result<Value> {"#,
                1,
            ),
            (
                section(
                    &source,
                    "    render(\n        &request,\n        \"system/user/edit.html\"",
                    "async fn data(",
                )?,
                "    Ok(json!({\"user\":record,\"checked_roles\":checked_roles,\"roles\":all_roles().await?}))\n}\n\n",
                1,
            ),
            ("    let dept = filters.dept_id.filter(|id| *id != 0);\n", "", 1),
            ("    let dept = integer(&form, \"deptId\");\n", "", 2),
            ("enable,dept_id,avatar", "enable,avatar", 1),
            ("{encoded},1,{dept},", "{encoded},1,", 1),
            (
                profile,
                r#"        let mut tx = db::begin().await?;
        db::query!(
            tx,
            "UPDATE admin_user SET realname={realname},update_at=CURRENT_TIMESTAMP WHERE id={id}"
        )
        .update()
        .await?;
        save_extensions(&mut tx, id, &form).await?;
        tx.commit().await?;"#,
                1,
            ),
            ("dept_id={dept},", "", 1),
            (
                "    replace_roles(&mut tx, id, &roles).await?;",
                "    replace_roles(&mut tx, id, &roles).await?;\n    save_extensions(&mut tx, id, &form).await?;",
                2,
            ),
            (
                "async fn replace_roles(",
                r#"async fn save_extensions(tx: &mut db::Transaction<'_>, id: i64, form: &Value) -> laravel::Result<()> {
    for save in crate::plugins::active().filter_map(|p| p.hooks.user_saved) {
        save(tx, id, form).await?;
    }
    Ok(())
}

async fn replace_roles("#,
                1,
            ),
        ],
    )
}

fn user_views(root: &Path) -> Result<()> {
    let forms = root.join(USER_VIEW);
    for page in ["add.html", "edit.html", "main.html"] {
        fs::remove_file(root.join(DEPT_VIEW).join(page))?;
    }
    fs::remove_dir(root.join(DEPT_VIEW))?;
    // The mail list also loads the account table stylesheet.
    fs::write(root.join(USER_STYLE), ".user-main {\n    width: 100%;\n}\n")?;
    let main = fs::read_to_string(forms.join("main.html"))?;
    edit(
        &forms,
        "main.html",
        &[
            (section(&main, "<div class=\"user-left", "{# 用户表格 #}")?, "", 1),
            ("user-main user-collasped", "user-main", 1),
            (
                section(
                    &main,
                    "    <button class=\"layui-btn layui-btn-sm\" lay-event=\"collasped\"",
                    "</script>",
                )?,
                "",
                1,
            ),
            ("'table', 'dtree',", "'table',", 1),
            ("        let dtree = layui.dtree\n", "", 1),
            (
                "                {title: '部门', field: 'dept_name', align: 'center'},\n",
                "",
                1,
            ),
            (
                section(
                    &main,
                    "        // 公司部门树状图菜单",
                    "        table.on('tool(user-table)'",
                )?,
                "",
                1,
            ),
            (
                section(&main, " else if (obj.event === 'collasped')", "\n        })")?.trim_end(),
                "",
                1,
            ),
        ],
    )?;
    for page in ["add.html", "edit.html"] {
        let form = fs::read_to_string(forms.join(page))?;
        edit(
            &forms,
            page,
            &[
                (
                    section(
                        &form,
                        "                <div class=\"layui-form-item\">\n                    <label class=\"layui-form-label\">部门",
                        "                <div class=\"layui-form-item\">\n                    <label class=\"layui-form-label\">角色",
                    )?,
                    "",
                    1,
                ),
                ("'jquery', 'dtree'", "'jquery'", 1),
                (section(&form, "let dtree = layui.dtree", "form.on('submit(")?, "", 1),
            ],
        )?;
    }
    Ok(())
}

#[cfg(all(test, pear_checkout))]
#[test]
fn account_forms_only_request_the_tree_in_the_plugin() -> Result<()> {
    let library = super::load(true)?;
    let project = library.path().join("core");
    let package = library.path().join("plugins/dept");
    user_views(&project)?;
    for page in ["main.html", "add.html", "edit.html"] {
        let core_form = fs::read_to_string(project.join(USER_VIEW).join(page))?;
        let plugin_form = fs::read_to_string(package.join(DEPT_VIEW).join("user").join(page))?;
        for marker in ["dept", "部门", "dtree", "collasped", "高级"] {
            assert!(!core_form.contains(marker), "{page} still contains {marker}");
        }
        assert!(core_form.contains("username"));
        assert!(core_form.contains(if page == "main.html" { "user-query" } else { "roleIds" }));
        assert!(plugin_form.contains("/system/dept/tree"));
    }
    assert!(!fs::read_to_string(project.join(USER_STYLE))?.contains("dept-tree"));
    assert!(fs::read_to_string(package.join(DEPT_STYLE))?.contains("dept-tree"));
    Ok(())
}
