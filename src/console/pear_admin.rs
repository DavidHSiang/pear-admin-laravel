use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::console::{Commands, Console, clap};
use laravel::db;
use serde_json::Value;

use crate::config::services::Pear;
use crate::http::handlers::pear::ROUTES;
use crate::seeders::pear;

pub(crate) fn register(commands: &mut Commands, config: &laravel::config::Config) {
    commands.add::<Admin>().add::<Check>();
    if config.section::<Pear>().enabled("giftManager") {
        commands.add::<Gift>();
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
            AdminAction::Init { force } => import(pear::INITIAL, force, console).await,
            AdminAction::Export { name } => export(name, console).await,
            AdminAction::Import { file, force } => {
                let path = if file.components().count() == 1 {
                    data_dir().join(file)
                } else {
                    file
                };
                console.line(format!("正在读取文件 {}", path.display()));
                import(&fs::read_to_string(path)?, force, console).await
            }
        }
    }
}

async fn import(source: &str, force: bool, console: &mut Console) -> laravel::Result<()> {
    let mut tx = db::begin().await?;
    let counts = pear::import_counts(&mut tx, source, force).await?;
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
        None => db::query!("SELECT 'data_' || to_char(localtimestamp, 'YYYYMMDD_HH24MISS')")
            .scalar::<String>()
            .await?
            .ok_or_else(|| invalid("无法生成文件名"))?,
    };
    let mut data = db::query!("SELECT jsonb_build_object(
        'depts', coalesce((SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM admin_dept d),'[]'::jsonb),
        'powers', coalesce((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM admin_power p),'[]'::jsonb),
        'roles', coalesce((SELECT jsonb_agg(to_jsonb(r) || jsonb_build_object('power_ids',
            coalesce((SELECT jsonb_agg(power_id ORDER BY power_id) FROM admin_role_power WHERE role_id=r.id),'[]'::jsonb))
            ORDER BY r.id) FROM admin_role r),'[]'::jsonb),
        'users', coalesce((SELECT jsonb_agg(to_jsonb(u) || jsonb_build_object('role_ids',
            coalesce((SELECT jsonb_agg(role_id ORDER BY role_id) FROM admin_user_role WHERE user_id=u.id),'[]'::jsonb))
            ORDER BY u.id) FROM admin_user u),'[]'::jsonb))").scalar::<Value>().await?
        .ok_or_else(|| invalid("无法读取系统数据"))?;
    for group in ["depts", "powers", "roles", "users"] {
        for row in data[group].as_array_mut().into_iter().flatten() {
            for field in ["create_at", "update_at", "create_time", "update_time"] {
                if let Some(Value::String(date)) = row.get_mut(field) {
                    date.truncate(19);
                    *date = date.replace('T', " ");
                }
            }
        }
    }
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
        let config = laravel::config();
        let plugins = config.section::<Pear>();
        console.line("Pear Admin 路由鉴权检查报告");
        console.line("HTTP    URL Rule                                  @login_required    @authorize(...)");
        for &(method, rule, policy) in ROUTES {
            if (rule.starts_with("/system/gift/") && !plugins.enabled("giftManager"))
                || (rule == "/hello_world/" && !plugins.enabled("helloworld"))
            {
                continue;
            }
            let login = if policy.login { "Yes" } else { "No" };
            console.line(format!(
                "{method:7} {rule:41} {login:18} {}",
                policy.permission.unwrap_or("N/A")
            ));
        }
        console.line("GET     /_uploads/photos/<name>                   No                 N/A");
    }
}

/// 初始化兑换码管理插件
#[derive(clap::Parser)]
#[command(name = "gift")]
struct Gift {
    #[command(subcommand)]
    action: GiftAction,
}

#[derive(clap::Subcommand)]
enum GiftAction {
    /// 安装兑换码菜单、权限以及两条示例数据
    Init,
}

#[laravel::console::command]
impl Gift {
    async fn handle(self, console: &mut Console) -> laravel::Result<()> {
        let mut tx = db::begin().await?;
        tx.query("LOCK TABLE admin_power, admin_gift IN SHARE ROW EXCLUSIVE MODE")
            .statement()
            .await?;
        let existing = tx
            .query("SELECT id FROM admin_power WHERE code='system:gift:main' ORDER BY id LIMIT 1")
            .scalar::<i64>()
            .await?;
        let menu = match existing {
            Some(id) => id,
            None => tx
                .query(
                    "INSERT INTO admin_power (name,type,code,url,open_type,parent_id,icon,sort,enable)
                VALUES ('兑换码管理','1','system:gift:main','/system/gift/','_iframe',1,
                'layui-icon layui-icon layui-icon layui-icon-diamond',8,1) RETURNING id",
                )
                .scalar::<i64>()
                .await?
                .ok_or_else(|| invalid("无法添加兑换码菜单"))?,
        };
        for (name, code) in [
            ("兑换码添加", "system:gift:add"),
            ("兑换码删除", "system:gift:remove"),
            ("兑换码编辑", "system:gift:edit"),
        ] {
            db::query!(
                tx,
                "INSERT INTO admin_power (name,type,code,url,open_type,parent_id,icon,sort,enable)
                SELECT {name}::text,'2',{code}::text,'','',{menu}::bigint,'',0,1
                WHERE NOT EXISTS (SELECT 1 FROM admin_power WHERE code={code})"
            )
            .statement()
            .await?;
        }
        tx.query(
            "INSERT INTO admin_gift (id,key,content,enable,used)
            VALUES (0,'myTestCode','8折优惠',1,0),(1,'DisableCode','1折优惠',0,0) ON CONFLICT(id) DO NOTHING",
        )
        .statement()
        .await?;
        tx.query(
            "DO $$ DECLARE next_id BIGINT; BEGIN
            SELECT COALESCE(MAX(id),0)+1 INTO next_id FROM admin_gift;
            IF (SELECT last_value + is_called::int FROM admin_gift_id_seq) < next_id THEN
                EXECUTE format('ALTER SEQUENCE admin_gift_id_seq RESTART WITH %s',next_id);
            END IF; END $$",
        )
        .statement()
        .await?;
        tx.commit().await?;
        console.line("存入兑换码管理页面数据");
        Ok(())
    }
}
