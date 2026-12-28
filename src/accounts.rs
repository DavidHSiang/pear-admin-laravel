//! The only login identity is users.id. The admin projection is never an authentication credential.
mod maintenance;
mod security;
pub use maintenance::{ensure_menu, restore, stamp};
pub use security::{ROUTES, routes};

use crate::{http::handlers::pear_auth, models::User};
use laravel::{
    auth::Auth,
    db,
    hash::{self, Password},
    model::create,
    prelude::*,
};
use serde_json::{Value, json};

pub fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

pub fn placeholder(email: &str) -> bool {
    email.trim().to_ascii_lowercase().ends_with("@accounts.invalid")
}

pub async fn profile(id: i64) -> laravel::Result<Value> {
    let row = db::query!("SELECT id, username, realname, avatar, remark, enable, dept_id, account_id, is_root, access_version FROM admin_user WHERE id={id}")
        .select_one().await?.or_abort(404)?;
    Ok(json!({
        "id":id,"username":row.try_get::<Option<String>>("username")?,
        "realname":row.try_get::<Option<String>>("realname")?,
        "avatar":row.try_get::<Option<String>>("avatar")?, "remark":row.try_get::<Option<String>>("remark")?,
        "enable":row.try_get::<Option<i64>>("enable")?, "dept_id":row.try_get::<Option<i64>>("dept_id")?,
        "account_id":row.try_get::<Option<i64>>("account_id")?, "is_root":row.try_get::<i64>("is_root")?,
        "access_version":row.try_get::<i64>("access_version")?,
    }))
}

pub async fn verify_password(id: i64, plain: &str) -> laravel::Result<bool> {
    let hash = db::query!("SELECT password FROM users WHERE id={id} AND pear_enabled=1 AND password IS NOT NULL")
        .scalar::<String>()
        .await?;
    Ok(match hash {
        Some(hash) if !plain.is_empty() => hash::check(&Password::from(plain), &hash).await,
        _ => false,
    })
}

pub async fn register(name: &str) -> laravel::Result<User> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(laravel::abort(422));
    }
    let email = format!("{}@accounts.invalid", pear_auth::random_string()?);
    create!(User {
        name: name,
        email: &email
    })
    .await
}

pub async fn enabled(id: u64) -> laravel::Result<bool> {
    let id = i64::try_from(id)?;
    Ok(db::query!("SELECT pear_enabled FROM users WHERE id={id}")
        .scalar::<i64>()
        .await?
        == Some(1))
}
async fn versions(id: u64) -> laravel::Result<(i64, Option<(i64, i64)>)> {
    let id = i64::try_from(id)?;
    let row = db::query!(
        "SELECT u.pear_version, a.id AS admin_id, a.access_version FROM users u
        LEFT JOIN pear_active_admins_v1 live ON live.user_id=u.id
        LEFT JOIN admin_user a ON a.account_id=live.user_id WHERE u.id={id} AND u.pear_enabled=1"
    )
    .select_one()
    .await?
    .or_abort(403)?;
    Ok((
        row.try_get("pear_version")?,
        row.try_get::<Option<i64>>("admin_id")?
            .zip(row.try_get("access_version")?),
    ))
}

pub async fn signed_in(req: &Request, id: u64) -> laravel::Result<()> {
    let (version, access) = versions(id).await?;
    let session = req.session()?;
    session.put("account.version", (id, version));
    session.put("account.access", access);
    session.put("account.verified", (id, now()));
    session.forget("account.challenge");
    Ok(())
}

pub fn recent(req: &Request, id: u64) -> laravel::Result<bool> {
    Ok(req
        .session()?
        .get::<(u64, i64)>("account.verified")
        .is_some_and(|(who, at)| who == id && (0..600).contains(&(now() - at))))
}

pub async fn sign_in(req: &Request, auth: &Auth<User>, user: &User, remember: bool) -> laravel::Result<()> {
    if !enabled(user.id).await? {
        return Err(laravel::abort(403));
    }
    auth.login(user).remember(remember).await?;
    signed_in(req, user.id).await
}

pub async fn current(req: &Request) -> laravel::Result<Option<User>> {
    let Some(user) = req.user::<User>().await? else {
        return Ok(None);
    };
    let id = i64::try_from(user.id)?;
    let version = db::query!("SELECT pear_version FROM users WHERE id={id} AND pear_enabled=1")
        .scalar::<i64>()
        .await?;
    let session = req.session()?;
    let saved = session.get::<(u64, i64)>("account.version");
    if version.is_none() || saved.is_some_and(|(who, v)| who != user.id || Some(v) != version) {
        session.invalidate()?;
        return Err(laravel::abort(401));
    }
    if saved.is_none() {
        let (version, access) = versions(user.id).await?;
        session.put("account.version", (user.id, version));
        session.put("account.access", access);
    }
    Ok(Some(user))
}

pub async fn admin_id(req: &Request) -> laravel::Result<Option<i64>> {
    let Some(user) = current(req).await? else {
        return Ok(None);
    };
    let (_, access) = versions(user.id).await?;
    let expected = req.session()?.get::<(i64, i64)>("account.access");
    Ok(access.filter(|&v| Some(v) == expected).map(|v| v.0))
}

pub async fn destination(req: &Request) -> laravel::Result<&'static str> {
    Ok(if admin_id(req).await?.is_some() {
        if crate::plugins::homepage().is_some() || crate::http::handlers::themes::frontend_enabled().await {
            "/system/dashboard"
        } else {
            "/"
        }
    } else {
        "/account"
    })
}
async fn claim(
    id: i64,
    encoded: &str,
    plain: &str,
    name: &str,
    existing: Option<u64>,
) -> laravel::Result<Option<User>> {
    let (old, secret) = (encoded.to_owned(), plain.to_owned());
    if !tokio::task::spawn_blocking(move || pear_auth::verify_password(&old, &secret)).await? {
        return Ok(None);
    }
    if existing.is_none() && plain.len() > 72 {
        return Err(laravel::Error::new(
            422,
            std::io::Error::other("原密码超过 72 字节。请登录已验证的前台账号，从账号中心关联旧后台档案。"),
        ));
    }
    let hash = if existing.is_none() {
        Some(hash::make(&Password::from(plain)).await?.into_string())
    } else {
        None
    };
    let now = now();
    let uid = db::transaction(async |_| {
        let uid = match existing {
            Some(uid) => i64::try_from(uid)?,
            None => {
                let email = format!("{}@accounts.invalid", pear_auth::random_string()?);
                let account = create!(User {
                    name: name,
                    email: &email
                })
                .await?;
                let uid = i64::try_from(account.id)?;
                db::query!("UPDATE users SET password={hash} WHERE id={uid}")
                    .update()
                    .await?;
                uid
            }
        };
        let affected = db::query!(
            "UPDATE admin_user SET account_id={uid},password_hash=NULL,granted_at={now}
            WHERE id={id} AND account_id IS NULL AND enable=1 AND password_hash={encoded}
            AND EXISTS(SELECT 1 FROM users WHERE id={uid} AND pear_enabled=1)"
        )
        .update()
        .await?;
        if affected != 1 {
            return Err(laravel::abort(409));
        }
        let detail = "{}";
        db::query!(
            "INSERT INTO pear_access_events(actor_id,account_id,action,detail,created_at)
          VALUES({id},{uid},'claim',{detail},{now})"
        )
        .insert()
        .await?;
        Ok(u64::try_from(uid)?)
    })
    .await?;
    Ok(Some(User::find_or_fail(uid).await?))
}

pub async fn authenticate(login: &str, plain: &str, link: Option<u64>) -> laravel::Result<Option<User>> {
    if login.is_empty() || plain.is_empty() || placeholder(login) {
        return Ok(None);
    }
    let admin = db::query!("SELECT id,account_id,realname,password_hash,enable FROM admin_user WHERE username={login}")
        .select_one()
        .await?;
    let id = if let Some(row) = admin {
        if let Some(uid) = row.try_get::<Option<i64>>("account_id")? {
            Some(uid)
        } else {
            let Some(encoded) = row.try_get::<Option<String>>("password_hash")? else {
                return Ok(None);
            };
            if row.try_get::<Option<i64>>("enable")? != Some(1) {
                return Ok(None);
            }
            let name = row
                .try_get::<Option<String>>("realname")?
                .filter(|n| !n.trim().is_empty());
            return claim(
                row.try_get("id")?,
                &encoded,
                plain,
                name.as_deref().unwrap_or(login),
                link,
            )
            .await;
        }
    } else {
        let email = login.to_lowercase();
        db::query!("SELECT min(id) FROM users WHERE lower(email)={email} HAVING count(*)=1")
            .scalar::<i64>()
            .await?
    };
    if link.is_some() {
        return Ok(None);
    }
    if let Some(id) = id
        && verify_password(id, plain).await?
    {
        return Ok(Some(User::find_or_fail(u64::try_from(id)?).await?));
    }
    Ok(None)
}

pub async fn editable(id: i64) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT id FROM admin_user WHERE id={id} AND is_root=0 AND account_id IS NULL")
            .scalar::<i64>()
            .await?
            .is_some(),
    )
}

pub async fn provision(tx: &mut db::Transaction<'_>, id: i64, name: &str, hash: &str) -> laravel::Result<()> {
    let email = format!("{}@accounts.invalid", pear_auth::random_string()?);
    let now = now();
    db::query!(tx,"INSERT INTO users(name,email,password,created_at,updated_at) VALUES({name},{email},{hash},CURRENT_TIMESTAMP,CURRENT_TIMESTAMP)").insert().await?;
    db::query!(tx,"UPDATE admin_user SET password_hash=NULL,granted_at={now},account_id=(SELECT id FROM users WHERE email={email}) WHERE id={id}").update().await?;
    Ok(())
}
