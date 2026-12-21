use crate::http::handlers::pear::render;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, Pagination, page_bounds, result, table};
use laravel::prelude::*;
use laravel::time::{Timestamp, tz::TimeZone};
use serde_json::{Value, json};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::System;

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    ..Hooks::EMPTY
};

fn routes(r: &mut Router) {
    r.get("/system/monitor/", index);
    r.get("/system/monitor/polling", poll);
    r.get("/system/monitor/kill", close_notice);
}

fn basic_info() -> Value {
    let zone = TimeZone::system();
    let boot = Timestamp::from_second(System::boot_time() as i64)
        .ok()
        .map(|t| t.to_zoned_datetime(zone).strftime("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default();
    let up = System::uptime();
    let (d, h, m, s) = (up / 86400, (up / 3600) % 24, (up / 60) % 60, up % 60);
    let duration = if d == 0 {
        format!("{h} 小时 {m:02} 分钟 {s:02} 秒")
    } else {
        format!("{d} 天 {h} 小时 {m:02} 分钟 {s:02} 秒")
    };
    json!({
        "hostname":System::host_name().unwrap_or_default(),
        "system_version":System::long_os_version().unwrap_or_default(),
        "python_version":format!("Laravel for Rust {}",laravel::VERSION),
        "boot_time":boot, "up_time_format":duration
    })
}

fn clock() -> String {
    laravel::now()
        .with_time_zone(TimeZone::system())
        .strftime("%H:%M:%S")
        .to_string()
}

async fn index(req: Request) -> laravel::Result<Response> {
    let mut data = basic_info();
    data["time_now"] = json!(clock());
    render(&req, "system/monitor.html", data).await
}

fn tenth(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

// Linux reports iowait in scheduler ticks. Other supported hosts don't publish this metric.
fn io_ticks() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let ticks: Vec<u64> = stat
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .take(8)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    Some((ticks.iter().sum(), *ticks.get(4)?))
}

#[cfg(not(target_os = "macos"))]
fn disk_partitions() -> Vec<Value> {
    sysinfo::Disks::new_with_refreshed_list()
        .iter()
        .map(|disk| {
            let total = disk.total_space();
            let free = disk.available_space();
            let used = total.saturating_sub(free);
            json!({"device":disk.name().to_string_lossy(),"fstype":disk.file_system().to_string_lossy(),
            "total":total,"free":free,"used":used,"percent":tenth(100.0*used as f64/total.max(1) as f64)})
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn disk_partitions() -> Vec<Value> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    fn string_bytes(field: &[libc::c_char]) -> Vec<u8> {
        field.iter().copied().take_while(|c| *c != 0).map(|c| c as u8).collect()
    }
    // A null buffer queries the kernel's current mount count. The caller owns the second buffer.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    let slots = count as usize + 4;
    let Ok(bytes) = i32::try_from(slots.saturating_mul(std::mem::size_of::<libc::statfs>())) else {
        return Vec::new();
    };
    let mut records = Vec::<libc::statfs>::with_capacity(slots);
    // getfsstat initializes at most 'slots' complete structures and returns the number copied.
    let copied = unsafe { libc::getfsstat(records.as_mut_ptr(), bytes, libc::MNT_WAIT) };
    if copied <= 0 {
        return Vec::new();
    }
    unsafe {
        records.set_len((copied as usize).min(slots));
    }
    records.iter().filter_map(|disk| {
        let device = string_bytes(&disk.f_mntfromname);
        let device = Path::new(OsStr::from_bytes(&device));
        // psutil includes every existing absolute device, including non-browsable APFS volumes.
        if !device.is_absolute() || !device.exists() { return None; }
        let block_size = u64::from(disk.f_bsize);
        let total = disk.f_blocks.saturating_mul(block_size);
        let used = disk.f_blocks.saturating_sub(disk.f_bfree).saturating_mul(block_size);
        let free = disk.f_bavail.saturating_mul(block_size);
        let filesystem = string_bytes(&disk.f_fstypename);
        Some(json!({"device":device.to_string_lossy(),"fstype":String::from_utf8_lossy(&filesystem),
            "total":total,"free":free,"used":used,"percent":tenth(100.0 * used as f64 / used.saturating_add(free).max(1) as f64)}))
    }).collect()
}

fn sample() -> Value {
    static CACHE: OnceLock<Mutex<Option<(Instant, Value)>>> = OnceLock::new();
    let mut latest = CACHE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some((when, data)) = latest.as_ref()
        && when.elapsed() < Duration::from_secs(5)
    {
        return data.clone();
    }
    let mut sys = System::new();
    sys.refresh_cpu_usage();
    let first = io_ticks();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    let last = io_ticks();
    sys.refresh_memory();
    let busy = tenth(f64::from(sys.global_cpu_usage()));
    let cpus = sys
        .cpus()
        .iter()
        .enumerate()
        .map(|(i, cpu)| json!([i, tenth(f64::from(cpu.cpu_usage()))]))
        .collect::<Vec<_>>();
    let wait = first.zip(last).and_then(|((t1, w1), (t2, w2))| {
        let dt = t2.saturating_sub(t1);
        (dt > 0).then(|| tenth(100.0 * w2.saturating_sub(w1) as f64 / dt as f64))
    });
    let total = sys.total_memory();
    let data = json!({
        "cpu_count":cpus.len(),"cpus_percent":busy,
        "cpu_idle_percent":tenth((100.0-busy-wait.unwrap_or_default()).max(0.0)),
        "cpu_wait_percent":wait.map(|n|json!(n)).unwrap_or_else(||json!("-")),
        "cpu_percent_per_core":cpus,"memory_used":sys.used_memory(),"memory_total":total,"memory_free":sys.free_memory(),
        "memory_usage":tenth(100.0*sys.used_memory() as f64/total.max(1) as f64),
        "disk_partitions_list":disk_partitions(), "basic_info":basic_info()
    });
    *latest = Some((Instant::now(), data.clone()));
    data
}

async fn poll(Query(q): Query<Pagination>) -> Api {
    let mut data = tokio::task::spawn_blocking(sample).await?;
    data["time_now"] = json!(clock());
    let (limit, _) = page_bounds(q.page, q.limit);
    Ok(table(data, 0, limit, "请求成功"))
}

async fn close_notice() -> Json<Value> {
    result(true, "关闭命令已发送，请修改代码以生效。")
}
