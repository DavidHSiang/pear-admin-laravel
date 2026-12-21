use laravel::{http::client::Attachment, testing::prelude::*};
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    time::{Duration, Instant},
};

fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
}

#[laravel::test]
async fn dictionary_forms_crud_and_batch_rollback(app: Application) {
    let form = app.get("/system/dict/dictType/add").with_session(admin()).await;
    form.assert_ok().assert_see("字典增加");
    let form_html = form.text();
    let token = form_html
        .split_once("name=\"_token\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let mut payload = json!({"typeName":"验收字典","typeCode":"ops_mode","enable":"1","description":"测试"});
    app.post("/system/dict/dictType/save")
        .with_cookies_from(&form)
        .json(&payload)
        .await
        .assert_json(json!({"success":false,"msg":"非法请求"}));
    payload["_token"] = json!(token);
    app.post("/system/dict/dictType/save")
        .with_cookies_from(&form)
        .json(&payload)
        .await
        .assert_ok()
        .assert_json_path("msg", "增加成功");
    let types = app
        .get("/system/dict/dictType/data?typeName=%E9%AA%8C%E6%94%B6%E5%AD%97%E5%85%B8&limit=5&page=1")
        .with_session(admin())
        .await;
    types.assert_json(json!({"data":[{"typeName":"验收字典","enable":"1"}],"count":1,"limit":5}));
    let types = types.json();
    let id = types["data"][0]["id"].as_str().unwrap();
    app.get(format!("/system/dict/dictType/edit?dictTypeId={id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("ops_mode");
    payload["id"] = json!(id);
    payload["description"] = json!("更新说明");
    app.put("/system/dict/dictType/update")
        .with_session(admin())
        .json(&payload)
        .await
        .assert_json_path("msg", "更新成功");
    app.get(format!("/system/dict/dictType/edit?dictTypeId={id}"))
        .with_session(admin())
        .await
        .assert_see("更新说明");
    app.put("/system/dict/dictType/disable")
        .with_session(admin())
        .json(json!({"id":id}))
        .await
        .assert_json_path("msg", "禁用成功");
    app.post("/system/dict/dictData/save")
        .with_session(admin())
        .json(json!({"dataLabel":"排班","dataValue":"scheduled","enable":"1","typeCode":"ops_mode"}))
        .await
        .assert_json_path("msg", "增加成功");
    let data = app
        .get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await;
    data.assert_json(json!({"count":1,"data":[{"dataLabel":"排班","dataValue":"scheduled"}]}));
    let data = data.json();
    let data_id = data["data"][0]["dataId"].as_str().unwrap();
    app.get(format!("/system/dict/dictData/edit?dataId={data_id}"))
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("排班");
    app.put("/system/dict/dictData/update")
        .with_session(admin())
        .json(json!({"dataId":data_id,"dataLabel":"轮班","dataValue":"rotation","typeCode":"ops_mode","enable":"0"}))
        .await
        .assert_json_path("msg", "更新成功");
    app.put("/system/dict/dictData/enable")
        .with_session(admin())
        .json(json!({"dataId":data_id}))
        .await
        .assert_json_path("msg", "启动成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json(json!({"data":[{"dataLabel":"轮班","dataValue":"rotation","enable":"1"}]}));
    app.delete("/system/dict/dictData/batchRemoveDictData")
        .with_session(admin())
        .form([("ids[]", data_id), ("ids[]", "99999999")])
        .await
        .assert_json_path("success", false);
    app.delete(format!("/system/dict/dictType/remove/{id}"))
        .with_session(admin())
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json_path("count", 1);
    app.delete("/system/dict/dictData/batchRemoveDictData")
        .with_session(admin())
        .form([("ids[]", data_id)])
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/dict/dictData/data?typeCode=ops_mode")
        .with_session(admin())
        .await
        .assert_json_path("count", 0);
}

#[laravel::test]
async fn photo_upload_preview_and_removal(app: Application) {
    let upload = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach("file", Attachment::fake_image("pear-operations-preview.png", 4, 4))
        .await;
    upload
        .assert_ok()
        .assert_json(json!({"success":true,"code":0,"msg":"上传成功"}));
    let upload = upload.json();
    let src = upload["data"]["src"].as_str().unwrap();
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let id = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    app.post("/system/file/delete")
        .with_session(admin())
        .form([("id", id.to_string())])
        .await
        .assert_json_path("msg", "删除成功");
    app.get(src).await.assert_status(404);
    let cropped = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach(
            "file",
            Attachment::fake_image("crop.png", 4, 4)
                .named("1700000000000.jpg")
                .mime("image/png"),
        )
        .await;
    cropped.assert_ok().assert_json_path("msg", "上传成功");
    let cropped = cropped.json();
    let src = cropped["data"]["src"].as_str().unwrap();
    assert!(src.ends_with(".jpg"));
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap();
    assert_eq!(row["mime"], "image/png");
    app.post("/system/file/delete")
        .with_session(admin())
        .form([("id", row["id"].to_string())])
        .await
        .assert_json_path("success", true);
    let svg = app
        .post("/system/file/upload")
        .with_session(admin())
        .attach(
            "file",
            Attachment::from_data(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle r="2"/></svg>"#.as_slice(),
                "pear-operations-vector.svg",
            ),
        )
        .await;
    svg.assert_ok().assert_json_path("msg", "上传成功");
    let svg = svg.json();
    let src = svg["data"]["src"].as_str().unwrap();
    app.get(src)
        .await
        .assert_ok()
        .assert_header("content-type", "image/svg+xml")
        .assert_header_contains("content-security-policy", "sandbox");
    let list = app.get("/system/file/table").with_session(admin()).await.json();
    let id = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["href"] == src)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    app.post("/system/file/batchRemove")
        .with_session(admin())
        .form([("ids[]", id.to_string())])
        .await
        .assert_json_path("msg", "删除成功");
    app.get(src).await.assert_status(404);
}

type Mailbox = Mutex<Option<TcpListener>>;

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
async fn smtp_delivery_failure_and_operation_logs(app: Application) {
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
    let logs = app.get("/system/log/operateLog").with_session(admin()).await.json();
    assert!(
        logs["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["url"] == "/system/mail/save"
                && r["success"] == false
                && r["desc"].as_str().unwrap().contains("发送日志失败"))
    );
    let logins = app.get("/system/log/loginLog").with_session(admin()).await.json();
    assert!(
        logins["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["url"] == "/system/passport/login")
    );
    app.delete(format!("/system/mail/remove/{id}"))
        .with_session(admin())
        .await
        .assert_json_path("msg", "删除成功");
    app.get("/system/mail/data?subject=roundtrip")
        .with_session(admin())
        .await
        .assert_json_path("count", 0);
}

#[laravel::test]
async fn monitoring_samples_and_shutdown_notice(app: Application) {
    app.get("/system/monitor/")
        .with_session(admin())
        .await
        .assert_ok()
        .assert_see("主机监控");
    let poll = app.get("/system/monitor/polling").with_session(admin()).await;
    poll.assert_ok().assert_json_path("msg", "请求成功");
    let poll = poll.json();
    let info = &poll["data"];
    assert!(info["cpu_count"].as_u64().unwrap() > 0);
    assert_eq!(
        info["cpu_percent_per_core"].as_array().unwrap().len() as u64,
        info["cpu_count"].as_u64().unwrap()
    );
    assert!(info["memory_total"].as_u64().unwrap() > 0);
    #[cfg(target_os = "macos")]
    {
        let mounts = std::process::Command::new("/sbin/mount").output().unwrap();
        assert!(mounts.status.success());
        let listing = String::from_utf8(mounts.stdout).unwrap();
        let devices: Vec<_> = listing
            .lines()
            .filter_map(|s| s.split_once(" on ").map(|(disk, _)| disk))
            .filter(|disk| std::path::Path::new(disk).is_absolute() && std::path::Path::new(disk).exists())
            .collect();
        let visible: Vec<_> = info["disk_partitions_list"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["device"].as_str().unwrap())
            .collect();
        assert_eq!(visible, devices);
    }
    app.get("/system/monitor/kill")
        .with_session(admin())
        .await
        .assert_json(json!({"success":true,"msg":"关闭命令已发送，请修改代码以生效。"}));
    app.get("/system/monitor/polling")
        .with_session(admin())
        .await
        .assert_json_path("msg", "请求成功");
}
