//! Separate the original department tables, seed, and permissions from the required account tables.
use super::edit;
use crate::settings::Driver;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};

const SCHEMA: &str = "database/pear/schema.sql";
const SEEDER: &str = "database/seeders/pear.rs";
const CONSOLE: &str = "src/console/pear_admin.rs";
const CREATE: &str = "database/migrations/2026_12_13_000000_create_pear_admin.rs";
const MYSQL_SEED: &str = "database/migrations/2026_12_13_000001_seed_pear_admin.rs";
const SEED: &str = "database/migrations/2026_12_13_000004_seed_pear_admin.rs";
const ADD_COLUMN: &str = "database/migrations/2026_12_13_000002_add_user_dept.sql";

pub(super) fn extract(core: &Path, plugin: &Path) -> Result<()> {
    for path in ["permissions", "database/migrations", "src"] {
        fs::create_dir_all(plugin.join(path))?;
    }
    split_seed(core, plugin)?;
    let schema = fs::read_to_string(core.join(SCHEMA))?;
    let table = department_table(&schema)?;
    fs::write(
        plugin.join("database/migrations/2026_12_13_000001_create_dept_table.sql"),
        table.replacen("CREATE TABLE ", "CREATE TABLE IF NOT EXISTS ", 1),
    )?;
    fs::write(
        plugin.join(ADD_COLUMN),
        "ALTER TABLE admin_user ADD COLUMN IF NOT EXISTS dept_id BIGINT;\n",
    )?;
    write_data(plugin, &fs::read_to_string(core.join(SEEDER))?, Driver::Postgres)
}

fn department_table(schema: &str) -> Result<&str> {
    let (table, _) = schema
        .split_once("CREATE TABLE admin_power (")
        .context("缺少核心权限表。")?;
    ensure!(table.starts_with("CREATE TABLE admin_dept ("), "找不到部门表。");
    Ok(table)
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}

fn split_seed(root: &Path, plugin: &Path) -> Result<()> {
    let file = root.join("resources/pear/seed.json");
    let mut seed: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let depts = seed
        .as_object_mut()
        .and_then(|s| s.remove("depts"))
        .context("模板缺少部门初始数据。")?;
    let mut assignments = json!({});
    for user in seed["users"].as_array_mut().context("模板缺少用户。")? {
        let key = user["id"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| user["id"].to_string());
        if let Some(id) = user.as_object_mut().and_then(|u| u.remove("dept_id")) {
            assignments[key] = id;
        }
    }
    write_json(
        &plugin.join("database/seed.json"),
        &json!({"depts":depts,"assignments":assignments}),
    )?;

    let (powers, others): (Vec<_>, Vec<_>) = seed["powers"]
        .take()
        .as_array()
        .context("模板缺少初始权限。")?
        .iter()
        .cloned()
        .partition(|p| p["code"].as_str().is_some_and(|code| code.starts_with("system:dept:")));
    let ids: BTreeSet<_> = powers.iter().filter_map(|p| p["id"].as_i64()).collect();
    ensure!(ids.len() == 4, "部门初始权限与模板不符。");
    seed["powers"] = Value::Array(others);
    let mut grants = Vec::new();
    for role in seed["roles"].as_array_mut().context("模板缺少初始角色。")? {
        let (managed, core): (Vec<_>, Vec<_>) = role["power_ids"]
            .take()
            .as_array()
            .context("角色缺少权限列表。")?
            .iter()
            .cloned()
            .partition(|v| v.as_i64().is_some_and(|id| ids.contains(&id)));
        if !managed.is_empty() {
            grants.push(json!({"code":role["code"],"power_ids":managed}));
        }
        role["power_ids"] = Value::Array(core);
    }
    write_json(
        &plugin.join("permissions/menu.json"),
        &json!({"powers":powers,"roles":grants}),
    )?;
    write_json(&file, &seed)
}

pub(super) fn plugin(root: &Path, driver: Driver) -> Result<()> {
    // Older projects already own this column. SQLite and MySQL lack ADD COLUMN IF NOT EXISTS.
    let exists = match driver {
        Driver::Postgres => return Ok(()),
        Driver::Sqlite => "SELECT 1 FROM pragma_table_info('admin_user') WHERE name='dept_id'\n",
        Driver::Mysql => "SELECT 1 FROM information_schema.columns WHERE table_schema=DATABASE() AND table_name='admin_user' AND column_name='dept_id'\n",
    };
    fs::write(root.join(ADD_COLUMN).with_extension("exists"), exists)?;
    edit(root, ADD_COLUMN, &[("ADD COLUMN IF NOT EXISTS ", "ADD COLUMN ", 1)])?;
    write_data(root, include_str!("portable/database/seeders/pear.rs"), driver)
}

fn entity_fields<'a>(seeder: &'a str, table: &str) -> Result<&'a str> {
    seeder
        .split_once(&format!("\"{table}\",\n        \""))
        .and_then(|(_, rest)| rest.split_once('"').map(|(fields, _)| fields))
        .context("找不到系统数据的导入字段。")
}

fn write_data(root: &Path, seeder: &str, driver: Driver) -> Result<()> {
    let fields = entity_fields(seeder, "admin_dept")?;
    let user_fields = entity_fields(seeder, "admin_user")?;
    let export = if driver == Driver::Postgres {
        "SELECT coalesce(jsonb_agg(to_jsonb(d) ORDER BY d.id),'[]'::jsonb) FROM admin_dept d"
    } else {
        "SELECT * FROM admin_dept ORDER BY id"
    };
    let pg = if driver == Driver::Postgres {
        r#"
    lock: "LOCK TABLE admin_dept IN SHARE ROW EXCLUSIVE MODE",
    sequence: "DO $$ DECLARE required bigint; next_value bigint; BEGIN
        SELECT COALESCE(MAX(id),0)+1 INTO required FROM admin_dept;
        SELECT last_value + is_called::int INTO next_value FROM admin_dept_id_seq;
        IF required > next_value THEN
            EXECUTE format('ALTER SEQUENCE admin_dept_id_seq RESTART WITH %s',required);
        END IF;
    END $$","#
    } else {
        ""
    };
    fs::write(
        root.join("src/data.rs"),
        format!(
            r#"use crate::seeders::pear::AdminData;

pub(super) static ADMIN_DATA: AdminData = AdminData {{
    label: "部门",
    seed: include_str!("../database/seed.json"),
    installed: "SELECT id FROM admin_dept UNION ALL SELECT id FROM admin_power WHERE code='system:dept:main' LIMIT 1",
    entity: (
        "depts",
        "admin_dept",
        "{fields}",
    ),
    user_key: "dept_id",
    user_fields: "{user_fields}",
    clear: "DELETE FROM admin_dept",
    export: "{export}",{pg}
}};
"#
        ),
    )?;
    Ok(())
}

pub(super) fn core(root: &Path, driver: Driver) -> Result<()> {
    let schema = fs::read_to_string(root.join(SCHEMA))?;
    let column = if driver == Driver::Sqlite {
        "    dept_id INTEGER,\n"
    } else {
        "    dept_id BIGINT,\n"
    };
    edit(root, SCHEMA, &[(department_table(&schema)?, "", 1), (column, "", 1)])?;
    // The optional department editor loads this field through its own hook.
    edit(
        root,
        "src/accounts.rs",
        &[
            ("enable, dept_id, account_id", "enable, account_id", 1),
            (r#", "dept_id":row.try_get::<Option<i64>>("dept_id")?"#, "", 1),
        ],
    )?;
    split_migration(root, driver)?;
    seeder(root, driver)?;
    console(root, driver)?;
    edit(
        root,
        "src/plugins/data.rs",
        &[
            (
                "let mut core: Value = serde_json::from_str(pear::INITIAL)?;",
                "let mut core = pear::initial(true)?;",
                1,
            ),
            (
                "    seed(tx, plugin, source).await.map(|_| ())",
                r#"    if let Some(extra) = super::INSTALLED
        .iter()
        .find(|p| p.id == plugin)
        .and_then(|p| p.hooks.admin_data)
        && tx.query(extra.installed).select_one().await?.is_none()
    {
        pear::import(tx, extra.seed, false).await?;
    }
    seed(tx, plugin, source).await.map(|_| ())"#,
                1,
            ),
        ],
    )
}

// The plugin DDL runs between the user table and the first insert. Installing later never reassigns existing users.
fn split_migration(root: &Path, driver: Driver) -> Result<()> {
    if driver == Driver::Mysql {
        fs::remove_file(root.join(MYSQL_SEED))?;
    } else {
        edit(
            root,
            CREATE,
            &[(
                "crate::seeders::pear::import(tx, crate::seeders::pear::INITIAL, false).await",
                "Ok(())",
                1,
            )],
        )?;
    }
    fs::write(
        root.join(SEED),
        r#"use crate::seeders::pear;
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Earlier versions already seeded in the table migration. Preserve any later edits and revocations.
    if tx
        .query("SELECT id FROM admin_power UNION ALL SELECT id FROM admin_role UNION ALL SELECT id FROM admin_user LIMIT 1")
        .select_one()
        .await?
        .is_some()
    {
        return Ok(());
    }
    pear::import(tx, &pear::initial(false)?.to_string(), false).await
}
"#,
    )?;
    Ok(())
}

fn seeder(root: &Path, driver: Driver) -> Result<()> {
    let seeder = fs::read_to_string(root.join(SEEDER))?;
    let (preamble, rest) = seeder.split_once("const ENTITIES:").context("找不到系统数据列表。")?;
    let (_, powers) = rest.split_once("        \"powers\",").context("找不到权限字段。")?;
    let mut extension = include_str!("organization/extension.rs").to_string();
    if driver == Driver::Postgres {
        extension = extension.replace(
            "    pub export: &'static str,",
            "    pub export: &'static str,\n    pub lock: &'static str,\n    pub sequence: &'static str,",
        );
    }
    let source = format!("{preamble}{extension}\nconst ENTITIES: &[Entity] = &[\n    (\n        \"powers\",{powers}");
    fs::write(root.join(SEEDER), source)?;
    edit(
        root,
        SEEDER,
        &[
            (
                "enable, dept_id, create_at",
                "enable, create_at",
                if driver == Driver::Postgres { 2 } else { 1 },
            ),
            (
                "    if !data.is_object() || !ENTITIES.iter()",
                r#"    let mut entities = ENTITIES.to_vec();
    if let Some(extra) = extension() {
        let users = entities
            .iter_mut()
            .find(|row| row.0 == "users")
            .ok_or_else(|| invalid("缺少用户字段"))?;
        users.2 = extra.user_fields;
        entities.insert(0, extra.entity);
    }
    if !data.is_object() || !entities.iter()"#,
                1,
            ),
            (" in ENTITIES {", " in &entities {", 1),
            (" in ENTITIES.iter().enumerate()", " in entities.iter().enumerate()", 1),
            (
                "    let mut counts = [0; 4];",
                r#"    if let Some(extra) = extension().filter(|_| force) {
        tx.query(extra.clear).delete().await?;
    }
    let mut counts = [0; 4];
    let offset = counts.len() - entities.len();"#,
                1,
            ),
            ("counts[i]", "counts[offset + i]", 1),
        ],
    )?;
    if driver == Driver::Postgres {
        edit(
            root,
            SEEDER,
            &[
                (
                    r#"    tx.query("LOCK TABLE admin_dept, admin_power, admin_role, admin_user, admin_role_power, admin_user_role IN SHARE ROW EXCLUSIVE MODE").statement().await?;"#,
                    r#"    if let Some(extra) = extension() {
        tx.query(extra.lock).statement().await?;
    }
    tx.query(
        "LOCK TABLE admin_power, admin_role, admin_user, admin_role_power, admin_user_role IN SHARE ROW EXCLUSIVE MODE",
    )
    .statement()
    .await?;"#,
                    1,
                ),
                ("; DELETE FROM admin_dept", "", 1),
                ("'admin_dept','admin_power'", "'admin_power'", 1),
                (
                    "    Ok(counts)",
                    r#"    if let Some(extra) = extension() {
        tx.query(extra.sequence).statement().await?;
    }
    Ok(counts)"#,
                    1,
                ),
            ],
        )
    } else {
        edit(
            root,
            SEEDER,
            &[
                ("            \"DELETE FROM admin_dept\",\n", "", 1),
                (
                    "Table and column names come exclusively from ENTITIES.",
                    "Table and column names come only from compiled core and plugin definitions.",
                    1,
                ),
                (
                    "\"enable\" | \"dept_id\" => query.bind(numeric(value)?),",
                    r#""enable" => query.bind(numeric(value)?),
                    _ if extension().is_some_and(|extra| field == extra.user_key) => query.bind(numeric(value)?),"#,
                    1,
                ),
            ],
        )
    }
}

fn console(root: &Path, driver: Driver) -> Result<()> {
    edit(
        root,
        CONSOLE,
        &[
            ("部门、权限", "权限", 3),
            (
                r#"    let [depts, powers, roles, users] = counts;
    console.line(format!(
        "导入成功! 新增: 部门{depts}, 权限{powers}, 角色{roles}, 用户{users}"
    ));"#,
                r#"    let [additional, powers, roles, users] = counts;
    let extra = pear::extension()
        .map(|data| format!("{}{additional}, ", data.label))
        .unwrap_or_default();
    console.line(format!("导入成功! 新增: {extra}权限{powers}, 角色{roles}, 用户{users}"));"#,
                1,
            ),
        ],
    )?;
    if driver == Driver::Postgres {
        edit(root, CONSOLE, &[
            ("        'depts', coalesce((SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM admin_dept d),'[]'::jsonb),\n", "", 1),
            (r#"    for group in ["depts", "powers", "roles", "users"] {"#, r#"    if let Some(extra) = pear::extension() {
        data[extra.entity.0] = db::default_connection()?
            .query(extra.export)
            .scalar::<Value>()
            .await?
            .ok_or_else(|| invalid("无法读取插件数据"))?;
    }
    for group in pear::extension()
        .map(|extra| extra.entity.0)
        .into_iter()
        .chain(["powers", "roles", "users"])
    {"#, 1),
        ])
    } else {
        edit(
            root,
            CONSOLE,
            &[
                (
                    "        (\"depts\", \"SELECT * FROM admin_dept ORDER BY id\"),\n",
                    "",
                    1,
                ),
                (
                    r#"    ] {
        data[name] = Value::Array("#,
                    r#"    ]
    .into_iter()
    .chain(pear::extension().map(|extra| (extra.entity.0, extra.export)))
    {
        data[name] = Value::Array("#,
                    1,
                ),
            ],
        )
    }
}
