use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::console::{Commands, Console, clap};
use laravel::db;
use serde_json::{Value, json};

use crate::config::services::Pear;
use crate::seeders::pear;

pub(crate) fn register(commands: &mut Commands, config: &laravel::config::Config) {
    commands.add::<Admin>().add::<Check>();
    for register in config.section::<Pear>().active.iter().filter_map(|p| p.hooks.commands) {
        register(commands);
    }
}

/// 系统数据初始化、导入和导出
#[derive(clap::Parser)]
#[command(name = "admin")]
struct Admin {
    #[command(subcommand)]
    action: AdminAction,
}

#[derive(clap::Subcommand)]
enum AdminAction {
    /// 读取上游的初始数据
    Init {
        /// 清空部门、权限、角色和用户后再导入
        #[arg(long)]
        force: bool,
    },
    /// 将部门、权限、角色、用户及授权关系保存为 JSON
    Export {
        /// 文件名，无需 .json 后缀
        #[arg(long)]
        name: Option<String>,
    },
    /// 从指定路径或数据目录内的文件恢复数据
    Import {
        #[arg(long)]
        file: PathBuf,
        /// 清空部门、权限、角色和用户后再导入
        #[arg(long)]
        force: bool,
    },
}

fn invalid(message: &str) -> laravel::Error {
    laravel::Error::new(422, std::io::Error::other(message.to_owned()))
}

fn data_dir() -> PathBuf {
    laravel::config().app.storage_path("app/pear-data")
}

#[laravel::console::command]
impl Admin {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        match self.action {
            AdminAction::Init { force } => import(None, force, console).await,
            AdminAction::Export { name } => export(name, console).await,
            AdminAction::Import { file, force } => {
                let path = if file.components().count() == 1 {
                    data_dir().join(file)
                } else {
                    file
                };
                console.line(format!("正在读取文件 {}", path.display()));
                import(Some(&fs::read_to_string(path)?), force, console).await
            }
        }
    }
}

async fn import(source: Option<&str>, force: bool, console: &mut Console) -> laravel::Result<()> {
    let mut tx = db::begin().await?;
    let result = async {
        let counts = match source {
            Some(source) => pear::import_counts(&mut tx, source, force).await?,
            None => crate::plugins::data::initialize(&mut tx, force).await?,
        };
        crate::seeders::themes::ensure_permissions(&mut tx).await?;
        Ok(counts)
    }
    .await;
    let counts = match result {
        Ok(counts) => counts,
        Err(error) => {
            tx.rollback().await?;
            return Err(error);
        }
    };
    tx.commit().await?;
    let [depts, powers, roles, users] = counts;
    console.line(format!(
        "导入成功! 新增: 部门{depts}, 权限{powers}, 角色{roles}, 用户{users}"
    ));
    Ok(())
}

async fn export(name: Option<String>, console: &mut Console) -> laravel::Result<()> {
    let name = match name {
        Some(name) => {
            if name.is_empty() || Path::new(&name).file_name().and_then(|n| n.to_str()) != Some(&name) {
                return Err(invalid("--name 必须为文件名"));
            }
            name
        }
        None => format!("data_{}", laravel::now().strftime("%Y%m%d_%H%M%S")),
    };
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
    let path = data_dir().join(format!("{name}.json"));
    save_private(&path, &data)?;
    console.line(format!("导出成功！ {}", path.display()));
    Ok(())
}

fn save_private(path: &Path, data: &Value) -> laravel::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or_else(|| invalid("缺少导出目录"))?;
    let mut dir = fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(parent)?;
    let temp = parent.join(format!(
        ".export-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temp)?;
    let result: laravel::Result<()> = (|| {
        serde_json::to_writer_pretty(&mut file, data)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// 检查路由鉴权
#[derive(clap::Parser)]
#[command(name = "check")]
struct Check {
    #[command(subcommand)]
    action: CheckAction,
}

#[derive(clap::Subcommand)]
enum CheckAction {
    /// 检查已启用的 Pear 路由是否要求登录和授权
    Auth,
}

#[laravel::console::command]
impl Check {
    async fn handle(self, console: &mut Console) {
        console.line("Pear Admin 路由鉴权检查报告");
        console.line("HTTP    URL Rule                                  @login_required    @authorize(...)");
        for &(method, rule, policy) in crate::plugins::routes() {
            let login = if policy.login { "Yes" } else { "No" };
            console.line(format!(
                "{method:7} {rule:41} {login:18} {}",
                policy.permission.unwrap_or("N/A")
            ));
        }
    }
}
