use super::*;
use laravel::{config::Section, db};
use lettre::{
    Message, SmtpTransport, Transport, message::header::ContentType, transport::smtp::authentication::Credentials,
};
use std::time::Duration;

pub(super) fn routes(r: &mut Router) {
    r.get("/system/mail/", index);
    r.get("/system/mail/add", create);
    r.get("/system/mail/data", mails);
    r.post("/system/mail/save", send);
    r.delete("/system/mail/remove/{id}", remove);
    r.delete("/system/mail/batchRemove", remove_many);
    r.get("/system/log/", logs);
    r.get("/system/log/loginLog", login_logs);
    r.get("/system/log/operateLog", operation_logs);
}

#[derive(Clone, Section)]
struct PearSmtp {
    #[env("MAIL_HOST", default = "127.0.0.1")]
    host: String,
    #[env("MAIL_PORT", default = 25)]
    port: u16,
    #[env("MAIL_ENCRYPTION", default = "none")]
    encryption: String,
    #[env("MAIL_USERNAME")]
    username: Option<String>,
    #[env("MAIL_PASSWORD")]
    password: Option<String>,
    #[env("MAIL_FROM_ADDRESS", default = "reference@localhost.invalid")]
    sender: String,
}

impl PearSmtp {
    fn deliver(
        &self,
        recipient_list: &str,
        subject: &str,
        body: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut msg = Message::builder().from(self.sender.parse()?).subject(subject);
        for recipient in recipient_list.split(';') {
            msg = msg.to(recipient.trim().parse()?);
        }
        let msg = msg.header(ContentType::TEXT_HTML).body(body.to_owned())?;
        let mut transport = match self.encryption.as_str() {
            "tls" | "starttls" => SmtpTransport::starttls_relay(&self.host)?,
            "ssl" | "smtps" => SmtpTransport::relay(&self.host)?,
            "none" | "" => SmtpTransport::builder_dangerous(&self.host),
            _ => return Err("Unsupported SMTP encryption".into()),
        };
        if let (Some(name), Some(pass)) = (&self.username, &self.password)
            && !name.is_empty()
        {
            transport = transport.credentials(Credentials::new(name.clone(), pass.clone()));
        }
        transport
            .port(self.port)
            .timeout(Some(Duration::from_secs(10)))
            .build()
            .send(&msg)?;
        Ok(())
    }
}

async fn index(req: Request) -> laravel::Result<Response> {
    render(&req, "system/mail/main.html", json!({})).await
}
async fn create(req: Request) -> laravel::Result<Response> {
    render(&req, "system/mail/add.html", json!({})).await
}
async fn logs(req: Request) -> laravel::Result<Response> {
    render(&req, "system/admin_log/main.html", json!({})).await
}

async fn mails(Query(q): Query<Filters>) -> Api {
    let (limit, offset) = (q.limit(), q.offset());
    let receiver = q.receiver.as_deref().map(escape).unwrap_or_default();
    let subject = q.subject.as_deref().map(escape).unwrap_or_default();
    let content = q.content.as_deref().map(escape).unwrap_or_default();
    page(db::query!("SELECT count(*) FROM admin_mail WHERE strpos(lower(coalesce(receiver,'')),lower({receiver}::text))>0
        AND strpos(lower(coalesce(subject,'')),lower({subject}::text))>0 AND ({content}::text='' OR content={content})"),
        db::query!("SELECT row_to_json(t)::text AS item FROM
            (SELECT m.id,m.receiver,m.subject,m.content,u.realname,m.create_at FROM admin_mail m
            LEFT JOIN admin_user u ON u.id=m.user_id WHERE strpos(lower(coalesce(m.receiver,'')),lower({receiver}::text))>0
            AND strpos(lower(coalesce(m.subject,'')),lower({subject}::text))>0 AND ({content}::text='' OR m.content={content})
            ORDER BY m.id LIMIT {limit} OFFSET {offset}) t"),limit).await
}

async fn send(config: Section<PearSmtp>, req: Request) -> Api {
    let input = json_body(&req)?;
    let user = crate::http::handlers::pear_auth::user(&req).await?;
    let Some(id) = user.and_then(|u| u.get("id")?.as_i64()) else {
        return Ok(result(false, "请先登录"));
    };
    let receiver = text_field(&input, "receiver").unwrap_or_default();
    let subject = text_field(&input, "subject").unwrap_or_default();
    let content = text_field(&input, "content").unwrap_or_default();
    let config = (*config).clone();
    let delivery = {
        let (receiver, subject, content) = (receiver.clone(), subject.clone(), content.clone());
        tokio::task::spawn_blocking(move || config.deliver(&receiver, &subject, &content).map_err(|e| e.to_string()))
            .await?
    };
    if let Err(err) = delivery {
        let desc = format!("发送日志失败：{err}");
        let path = req.path().to_owned();
        let ip = req.ip().to_string();
        let ua = req.header("User-Agent").unwrap_or_default().to_owned();
        db::query!(r#"INSERT INTO admin_admin_log(method,uid,url,"desc",ip,success,user_agent,create_time) VALUES('POST',{id},{path},{desc},{ip},0,{ua},localtimestamp)"#).insert().await?;
        return Ok(result(true, "发送失败，请检查日志。"));
    }
    db::query!("INSERT INTO admin_mail(receiver,subject,content,user_id,create_at) VALUES({receiver},{subject},{content},{id},localtimestamp)").insert().await?;
    Ok(result(true, "增加成功"))
}

async fn remove(Params(id): Params<i64>) -> Api {
    let count = db::query!("DELETE FROM admin_mail WHERE id={id}").delete().await?;
    Ok(if count > 0 {
        result(true, "删除成功")
    } else {
        result(false, "删除失败")
    })
}

async fn remove_many(req: Request) -> Api {
    let ids = ids(&req)?;
    if ids.is_empty() {
        return Ok(result(true, "批量删除成功"));
    }
    let expected = ids.len() as i64;
    let count=db::query!("DELETE FROM admin_mail WHERE id IN ({...ids}) AND (SELECT count(*) FROM admin_mail WHERE id IN ({...ids}))={expected}").delete().await?;
    Ok(if count as i64 == expected {
        result(true, "批量删除成功")
    } else {
        result(false, "批量删除失败")
    })
}

async fn login_logs(Query(q): Query<Filters>) -> Api {
    read_logs(q, true).await
}
async fn operation_logs(Query(q): Query<Filters>) -> Api {
    read_logs(q, false).await
}

async fn read_logs(q: Filters, login: bool) -> Api {
    let (limit, offset) = (q.limit(), q.offset());
    page(
        db::query!("SELECT count(*) FROM admin_admin_log WHERE (url='/system/passport/login')={login}"),
        db::query!(
            r#"SELECT row_to_json(t)::text AS item FROM
             (SELECT id, method, uid::text, url, "desc", ip, user_agent, (success<>0) AS success, create_time
              FROM admin_admin_log WHERE (url='/system/passport/login')={login}
              ORDER BY create_time DESC,id DESC LIMIT {limit} OFFSET {offset}) t"#
        ),
        limit,
    )
    .await
}
