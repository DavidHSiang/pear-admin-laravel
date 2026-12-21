use laravel::testing::prelude::*;
use serde_json::Value;

fn admin() -> Value {
    json!({"pear":{"user_id":1, "permissions":[]}})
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
