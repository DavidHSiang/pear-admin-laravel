use laravel::testing::prelude::*;
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tracing::{Event, Level, Metadata, Subscriber, instrument::WithSubscriber, span};

fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
}

type Mailbox = Mutex<Option<TcpListener>>;

#[derive(Default)]
struct DeliveryWarnings(AtomicUsize);

impl Subscriber for DeliveryWarnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event() && metadata.target() == "pear::mail" && *metadata.level() == Level::WARN
    }

    fn event(&self, event: &Event<'_>) {
        if self.enabled(event.metadata()) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

#[laravel::test]
async fn invalid_recipient_warns_once_without_saving_a_delivery(app: Application) {
    let warnings = Arc::new(DeliveryWarnings::default());
    let request = app
        .post("/system/mail/save")
        .with_session(admin())
        .json(json!({"receiver":"invalid","subject":"unsent","content":"test"}));
    request
        .into_future()
        .with_subscriber(warnings.clone())
        .await
        .assert_ok()
        .assert_json_path("msg", "发送失败，请检查日志。");
    assert_eq!(warnings.0.load(Ordering::Relaxed), 1);
    app.assert_database_count("admin_mail", 0).await;
}

fn app_with_local_mailbox() -> Application {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = app::testing::configure()
        .with_envs([
            ("MAIL_HOST", "127.0.0.1"),
            ("MAIL_FROM_ADDRESS", "pear@localhost.invalid"),
            ("MAIL_ENCRYPTION", "none"),
            ("MAIL_USERNAME", ""),
            ("MAIL_PASSWORD", ""),
        ])
        .with_env("MAIL_PORT", port.to_string())
        .create();
    app.swap(Mailbox::new(Some(listener)));
    app
}

fn accept_smtp(socket: TcpListener, timeout: Duration) -> io::Result<TcpStream> {
    socket.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match socket.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                return Ok(stream);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "no SMTP client connected"))
}

#[laravel::test]
fn smtp_listener_times_out_without_a_client() {
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (sender, result) = std::sync::mpsc::channel();
    let capture = std::thread::spawn(move || {
        let error = accept_smtp(socket, Duration::from_millis(30)).unwrap_err();
        sender.send(error.kind()).unwrap();
    });
    let kind = result
        .recv_timeout(Duration::from_secs(2))
        .expect("SMTP listener stalled");
    assert_eq!(kind, io::ErrorKind::TimedOut);
    capture.join().unwrap();
}

fn receive_one_mail(socket: TcpListener) -> String {
    let mut stream = accept_smtp(socket, Duration::from_secs(10)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    stream.write_all(b"220 localhost SMTP test\r\n").unwrap();
    let mut transcript = String::new();
    let mut body = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        transcript.push_str(&line);
        let reply = match line.trim_end() {
            "." if body => {
                body = false;
                "250 stored"
            }
            _ if body => continue,
            "DATA" => {
                body = true;
                "354 enter mail"
            }
            "QUIT" => {
                stream.write_all(b"221 done\r\n").unwrap();
                break;
            }
            _ => "250 localhost",
        };
        write!(stream, "{reply}\r\n").unwrap();
    }
    transcript
}

#[laravel::test(app = app_with_local_mailbox)]
async fn single_recipient_gets_one_delivery_and_one_record(app: Application) {
    let login = app
        .post("/system/passport/login")
        .with_session(json!({"pear":{"challenge":["mail-single","demo"]}}))
        .form([("username", "admin"), ("password", "123456"), ("captcha", "demo")])
        .await;
    login.assert_ok().assert_json(json!({"success":true,"msg":"登录成功"}));
    let socket = app.resolve::<Mailbox>().await.lock().unwrap().take().unwrap();
    let capture = std::thread::spawn(move || receive_one_mail(socket));
    let mail =
        json!({"receiver":"single@localhost.invalid","subject":"pear single delivery","content":"one test message"});
    app.post("/system/mail/save")
        .with_cookies_from(&login)
        .json(&mail)
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"增加成功"}));
    let transcript = capture.join().unwrap();
    let recipients: Vec<_> = transcript.lines().filter(|line| line.starts_with("RCPT TO:")).collect();
    assert_eq!(recipients, ["RCPT TO:<single@localhost.invalid>"]);
    assert_eq!(transcript.lines().filter(|line| *line == "DATA").count(), 1);
    assert!(transcript.contains("Subject: pear single delivery"));
    assert!(transcript.contains("one test message"));
    app.get("/system/mail/data?subject=single")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_json(json!({"count":1,"data":[mail]}));
}

#[laravel::test(app = app_with_local_mailbox)]
async fn smtp_delivery_failure_and_batch_removal(app: Application) {
    let socket = app.resolve::<Mailbox>().await.lock().unwrap().take().unwrap();
    let second_mailbox = socket.try_clone().unwrap();
    let capture = std::thread::spawn(move || receive_one_mail(socket));
    let mail = json!({"receiver":"one@localhost.invalid;two@localhost.invalid","subject":"pear smtp roundtrip","content":"test body"});
    app.post("/system/mail/save")
        .with_session(admin())
        .json(&mail)
        .await
        .assert_ok()
        .assert_json_path("msg", "增加成功");
    let transcript = capture.join().unwrap();
    for fragment in [
        "RCPT TO:<one@localhost.invalid>",
        "RCPT TO:<two@localhost.invalid>",
        "Subject: pear smtp roundtrip",
        "test body",
    ] {
        assert!(transcript.contains(fragment), "missing {fragment:?}");
    }
    let sent = app
        .get("/system/mail/data?subject=roundtrip")
        .with_session(admin())
        .await;
    sent.assert_json(json!({"count":1,"data":[{"subject":"pear smtp roundtrip","content":"test body"}]}));
    let id = sent.json()["data"][0]["id"].as_i64().unwrap();
    let capture = std::thread::spawn(move || receive_one_mail(second_mailbox));
    let mut second = mail.clone();
    second["subject"] = json!("batch removal");
    app.post("/system/mail/save")
        .with_session(admin())
        .json(second)
        .await
        .assert_json_path("msg", "增加成功");
    assert!(capture.join().unwrap().contains("Subject: batch removal"));
    let second = app
        .get("/system/mail/data?subject=batch%20removal")
        .with_session(admin())
        .await
        .json();
    let second_id = second["data"][0]["id"].as_i64().unwrap().to_string();
    app.delete("/system/mail/batchRemove")
        .with_session(admin())
        .form([("ids[]", second_id.as_str()), ("ids[]", "999999")])
        .await
        .assert_json_path("msg", "批量删除失败");
    app.delete("/system/mail/batchRemove")
        .with_session(admin())
        .form([("ids[]", second_id)])
        .await
        .assert_json_path("msg", "批量删除成功");
    app.post("/system/mail/save")
        .with_session(admin())
        .json(&mail)
        .await
        .assert_ok()
        .assert_json(json!({"success":true,"msg":"发送失败，请检查日志。"}));
    app.get("/system/mail/data?subject=roundtrip")
        .with_session(admin())
        .await
        .assert_json_path("count", 1);
    app.delete(format!("/system/mail/remove/{id}"))
        .with_session(admin())
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/mail/data?subject=roundtrip")
        .with_session(admin())
        .await
        .assert_json_path("count", 0);
}
