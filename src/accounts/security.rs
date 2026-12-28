use super::*;
use crate::http::handlers::pear::Policy;
use laravel::{
    auth::Passwords,
    mail::{self, Message},
    validation::{ValidRequest, invalid},
};

const PUBLIC: Policy = Policy {
    login: false,
    permission: None,
    audit: false,
    limit: None,
};
const SECURITY: &str = "/account/security";
const LOGIN: &str = "/system/passport/login";
pub const ROUTES: &[crate::plugins::Route] = &[
    ("GET", "/account", PUBLIC),
    ("GET", SECURITY, PUBLIC),
    ("GET", "/account/forgot", PUBLIC),
    ("POST", "/account/forgot", PUBLIC),
    ("GET", "/account/reset", PUBLIC),
    ("POST", "/account/reset", PUBLIC),
    ("POST", "/account/logout", PUBLIC),
    ("POST", "/account/email", PUBLIC),
    ("POST", "/account/email/verify", PUBLIC),
    ("POST", "/account/password", PUBLIC),
    ("POST", "/account/claim", PUBLIC),
];

pub fn routes(route: &mut Router) {
    use laravel::http::middleware::Throttle;
    route.get("/account", show);
    route.get(SECURITY, show);
    route.get("/account/forgot", forgot);
    route
        .post("/account/forgot", send_reset)
        .middleware(Throttle::per_minute(3).bucket("account-recovery"));
    route.get("/account/reset", reset_page);
    route
        .post("/account/reset", reset)
        .middleware(Throttle::per_minute(5).bucket("account-reset"));
    route.post("/account/logout", logout);
    route
        .post("/account/email", send)
        .middleware(Throttle::per_minute(2).bucket("account-email"));
    route
        .post("/account/email/verify", verify)
        .middleware(Throttle::per_minute(5).bucket("account-verify"));
    route
        .post("/account/password", password)
        .middleware(Throttle::per_minute(5).bucket("account-password"));
    route
        .post("/account/claim", link)
        .middleware(Throttle::per_minute(4).bucket("account-claim"));
}

async fn show(req: Request) -> laravel::Result<Response> {
    let Some(user) = current(&req).await? else {
        return Ok(Redirect::to(LOGIN).with_status(302));
    };
    let pages = crate::plugins::active()
        .filter_map(|p| p.hooks.account_page)
        .collect::<Vec<_>>();
    let (_, access) = versions(user.id).await?;
    let uid = i64::try_from(user.id)?;
    let alias = db::query!("SELECT username FROM admin_user WHERE account_id={uid}")
        .scalar::<String>()
        .await?;
    let data = json!({
        "name":user.name, "uid":user.id,"security":req.path()==SECURITY, "admin":access.is_some(),
        "dashboard":admin_id(&req).await?.is_some(), "alias":alias,"pages":pages,
        "membership":crate::plugins::active().any(|p|p.id=="membership"),
        "email":(!placeholder(&user.email)).then_some(&user.email),"verified":user.email_verified_at.is_some(),
        "password":user.password.is_some(),"recent":recent(&req,user.id)?,
        "pending":req.session()?.get::<Value>("account.challenge").is_some(),
        "notice":req.session()?.pull::<String>("account.notice")
    });
    Ok(view("account.index", data)
        .render()?
        .into_response()
        .with_header("Cache-Control", "private, no-store"))
}
async fn logout(auth: Auth<User>) -> laravel::Result<Response> {
    auth.logout().await?;
    Ok(Redirect::to(LOGIN).with_status(303))
}

fn notice(req: &Request, msg: &str) -> laravel::Result<Response> {
    req.session()?.put("account.notice", msg);
    Ok(Redirect::to(SECURITY).with_status(303))
}

#[laravel::input]
#[validate(anyone)]
struct Email {
    #[transform(lowercase)]
    #[validate(required, email, max_length(254))]
    email: String,
    current_password: Option<Password>,
}

async fn recheck(req: &Request, user: &User, auth: &Auth<User>, password: Option<&Password>) -> laravel::Result<()> {
    if user.password.is_some() {
        let Some(old) = password else {
            invalid!(current_password => "请填写当前密码")
        };
        if !auth.check_password(old).await? {
            invalid!(current_password => "当前密码不正确")
        }
    } else if !recent(req, user.id)? {
        invalid!(current_password => "请退出后通过第三方重新登录，再继续操作")
    }
    Ok(())
}

type Challenge = (u64, String, String, String, i64);
async fn send(auth: Auth<User>, input: ValidRequest<Email>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    let user = current(&req).await?.or_abort(401)?;
    recheck(&req, &user, &auth, form.current_password.as_ref()).await?;
    let email = form.email;
    let uid = i64::try_from(user.id)?;
    if placeholder(&email)
        || db::query!("SELECT id FROM users WHERE lower(email)={email} AND id<>{uid} LIMIT 1")
            .scalar::<i64>()
            .await?
            .is_some()
    {
        invalid!(email => "邮箱不可用，请检查地址或登录原有账号")
    }
    let code = pear_auth::random_string()?[..10].to_string();
    let nonce = pear_auth::random_string()?;
    mail::to(&email)
        .send(
            Message::new()
                .subject("验证账号邮箱")
                .text(format!("验证码 {code}，请在 10 分钟内输入。如非本人操作，请忽略。")),
        )
        .await?;
    req.session()?
        .put("account.challenge", (user.id, email, code, nonce, now() + 600));
    notice(&req, "已发送验证码，请在 10 分钟内完成验证。")
}

#[laravel::input]
#[validate(anyone)]
struct Verification {
    #[validate(required, max_length(16))]
    code: String,
}

async fn verify(input: ValidRequest<Verification>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    let user = current(&req).await?.or_abort(401)?;
    let Some((id, email, code, nonce, until)) = req.session()?.get::<Challenge>("account.challenge") else {
        invalid!(code => "请重新发送验证码")
    };
    if id != user.id
        || until <= now()
        || code != form.code
        || !laravel::cache::add(&format!("pear:email:{nonce}"), true, 10.minutes()).await?
    {
        invalid!(code => "验证码错误或已过期")
    }
    req.session()?.forget("account.challenge");
    let id = i64::try_from(id)?;
    let result = db::query!(
        "UPDATE users SET email={email},email_verified_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP,
        pear_version=pear_version+1,remember_token=NULL WHERE id={id} AND email={user.email} AND pear_enabled=1"
    )
    .update()
    .await;
    match result {
        Ok(1) => {
            let (version, _) = versions(user.id).await?;
            req.session()?.put("account.version", (user.id, version));
        }
        Err(e) if !db::is_unique_violation(&e) => return Err(e),
        _ => invalid!(email => "邮箱不可用，请刷新后重试"),
    }
    notice(&req, "邮箱已验证。")
}

#[laravel::input]
#[validate(anyone)]
struct Change {
    current_password: Option<Password>,
    #[validate(required, password, confirmed)]
    password: Password,
}
async fn password(auth: Auth<User>, input: ValidRequest<Change>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    let user = current(&req).await?.or_abort(401)?;
    recheck(&req, &user, &auth, form.current_password.as_ref()).await?;
    if user.password.is_none() && (user.email_verified_at.is_none() || placeholder(&user.email)) {
        invalid!(password => "首次设密前请先验证真实邮箱")
    }
    auth.update_password(&form.password).await?;
    signed_in(&req, user.id).await?;
    notice(&req, "密码已更新。其他设备需要重新登录。")
}

#[laravel::input]
#[validate(anyone)]
struct Claim {
    #[validate(required, max_length(255))]
    username: String,
    #[validate(required)]
    current_password: Password,
    #[validate(required)]
    password: Password,
}
async fn link(auth: Auth<User>, input: ValidRequest<Claim>) -> laravel::Result<Response> {
    let (form, req) = input.into_parts();
    let user = current(&req).await?.or_abort(401)?;
    if user.password.is_none() || user.email_verified_at.is_none() || placeholder(&user.email) {
        invalid!(username => "请先验证邮箱并设置本站密码")
    }
    recheck(&req, &user, &auth, Some(&form.current_password)).await?;
    let uid = i64::try_from(user.id)?;
    if db::query!("SELECT id FROM admin_user WHERE account_id={uid}")
        .scalar::<i64>()
        .await?
        .is_some()
        || authenticate(&form.username, form.password.as_str(), Some(user.id))
            .await?
            .is_none()
    {
        invalid!(username => "无法认领，请核对旧账号、密码和认领状态")
    }
    sign_in(&req, &auth, &user, false).await?;
    notice(&req, "旧后台档案已关联。请使用本站密码登录。")
}

fn recover(data: Value) -> laravel::Result<Response> {
    Ok(view("account.recovery", data)
        .render()?
        .into_response()
        .with_header("Cache-Control", "private, no-store")
        .with_header("Referrer-Policy", "no-referrer"))
}
async fn forgot(session: Session) -> laravel::Result<Response> {
    recover(json!({"sent":session.pull::<bool>("account.recovery_sent").unwrap_or(false)}))
}

#[laravel::input]
#[validate(anyone)]
struct Recovery {
    #[validate(required, email, max_length(254))]
    email: String,
}

async fn recoverable(email: &str) -> laravel::Result<Option<String>> {
    if placeholder(email) {
        return Ok(None);
    }
    let rows = db::query!(
        "SELECT email FROM users WHERE lower(email)=lower({email}) AND pear_enabled=1
        AND email_verified_at IS NOT NULL AND password IS NOT NULL LIMIT 2"
    )
    .select()
    .await?;
    match rows.as_slice() {
        [row] => Ok(Some(row.try_get("email")?)),
        _ => Ok(None),
    }
}

async fn send_reset(
    passwords: Passwords<User>,
    session: Session,
    Valid(form): Valid<Recovery>,
) -> laravel::Result<Response> {
    if let Some(email) = recoverable(&form.email).await? {
        passwords
            .send_reset_link_with(&email, async |user, token| {
                let link = route!(reset_page, email = &user.email, token = &token)?;
                mail::to(&user.email)
                    .queue(
                        Message::new()
                            .subject("重置本站密码")
                            .text(format!("请使用以下链接重置密码。若非本人操作，请忽略。\n\n{link}")),
                    )
                    .await
            })
            .await?;
    }
    session.put("account.recovery_sent", true);
    Ok(Redirect::to("/account/forgot").with_status(303))
}

#[laravel::query]
struct ResetLink {
    email: String,
    token: String,
}
async fn reset_page(passwords: Passwords<User>, Query(link): Query<ResetLink>) -> laravel::Result<Response> {
    if recoverable(&link.email).await?.as_deref() != Some(&link.email)
        || passwords.validate(&link.email, &link.token).await?.is_none()
    {
        return Ok(recover(json!({"expired":true}))?.with_status(403));
    }
    recover(json!({"email":link.email,"token":link.token}))
}

#[laravel::input]
#[validate(anyone)]
struct ResetPassword {
    #[validate(required, email, max_length(254))]
    email: String,
    #[validate(required, max_length(256))]
    token: String,
    #[validate(required, password, confirmed)]
    password: Password,
}
async fn reset(passwords: Passwords<User>, Valid(form): Valid<ResetPassword>) -> laravel::Result<Response> {
    if recoverable(&form.email).await?.as_deref() != Some(&form.email) {
        return Err(laravel::abort(403));
    }
    passwords.reset(&form.email, &form.token, &form.password).await?;
    Ok(Redirect::to(LOGIN).with_status(303))
}
