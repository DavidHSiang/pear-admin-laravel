use laravel::console::{Commands, Console, clap};
use laravel::db;

pub(super) fn register(commands: &mut Commands) {
    commands.add::<Gift>();
}

fn invalid(message: &str) -> laravel::Error {
    laravel::Error::new(422, std::io::Error::other(message.to_owned()))
}

async fn permission_id(tx: &mut db::Transaction<'_>, code: &str) -> laravel::Result<Option<i64>> {
    // Operators may rename a permission. Only legacy rows lack a stable owner.
    let owner_key = format!("code:{code}");
    db::query!(
        tx,
        "SELECT p.id FROM admin_power p
         LEFT JOIN pear_plugin_powers o ON o.power_id=p.id
         WHERE (o.plugin_id='giftManager' AND o.permission_key={owner_key})
            OR (o.power_id IS NULL AND p.code={code})
         ORDER BY o.power_id IS NULL,p.id LIMIT 1"
    )
    .scalar::<i64>()
    .await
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
        crate::seeders::pear::lock(&mut tx).await?;
        let menu = match permission_id(&mut tx, "system:gift:main").await? {
            Some(id) => id,
            None => {
                tx.query(
                    "INSERT INTO admin_power (name,type,code,url,open_type,parent_id,icon,sort,enable)
                     VALUES ('兑换码管理','1','system:gift:main','/system/gift/','_iframe',1,
                     'layui-icon layui-icon layui-icon layui-icon-diamond',8,1)",
                )
                .insert()
                .await?;
                permission_id(&mut tx, "system:gift:main")
                    .await?
                    .ok_or_else(|| invalid("无法添加兑换码菜单"))?
            }
        };
        for (name, code) in [
            ("兑换码添加", "system:gift:add"),
            ("兑换码删除", "system:gift:remove"),
            ("兑换码编辑", "system:gift:edit"),
        ] {
            if permission_id(&mut tx, code).await?.is_some() {
                continue;
            }
            db::query!(
                tx,
                "INSERT INTO admin_power (name,type,code,url,open_type,parent_id,icon,sort,enable)
                VALUES ({name},'2',{code},'','',{menu},'',0,1)"
            )
            .statement()
            .await?;
        }
        for (id, key, content, enable) in [
            (0_i64, "myTestCode", "8折优惠", 1_i64),
            (1, "DisableCode", "1折优惠", 0),
        ] {
            if db::query!(tx, "SELECT id FROM admin_gift WHERE id={id}")
                .scalar::<i64>()
                .await?
                .is_none()
            {
                db::query!(
                    tx,
                    "INSERT INTO admin_gift (id,`key`,content,enable,used)
                     VALUES ({id},{key},{content},{enable},0)"
                )
                .insert()
                .await?;
            }
        }
        crate::plugins::data::install(&mut tx, "giftManager", include_str!("../permissions/menu.json")).await?;
        tx.commit().await?;
        console.line("存入兑换码管理页面数据");
        Ok(())
    }
}
