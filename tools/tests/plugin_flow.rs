//! Run from a full checkout with PostgreSQL (or PEAR_PG_BIN), Cargo and rustfmt.
//! cargo test --manifest-path tools/Cargo.toml --test plugin_flow -- --ignored
#![cfg(pear_checkout)]

use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SITE: &str = "extension-site";
const ADMIN_USER: &str = "运营负责人";
const ADMIN_PASSWORD: &str = " 临时+测试&2026! ";
const CHANGED_PASSWORD: &str = "flow-changed-密码";

fn run(cmd: &mut Command) -> Result<String> {
    // Never print the command environment, which includes disposable credentials.
    let program = cmd.get_program().to_string_lossy().into_owned();
    let output = cmd.output().with_context(|| format!("failed to run {program}"))?;
    ensure!(
        output.status.success(),
        "{program} {:?} failed ({}):\n{}\n{}",
        cmd.get_args().collect::<Vec<_>>(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn pg_bin(root: &Path) -> Option<PathBuf> {
    if let Some(path) = env::var_os("PEAR_PG_BIN").filter(|v| !v.is_empty()) {
        return Some(path.into());
    }
    fs::read_dir(root.join("target/reference-tools"))
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("postgresql-"))
        .map(|entry| entry.path().join("bin"))
        .filter(|dir| dir.join("postgres").is_file() && dir.join("psql").is_file())
        .max()
}

struct Site {
    project: PathBuf,
    cli: PathBuf,
    target: PathBuf,
    build: PathBuf,
    pg_bin: Option<PathBuf>,
    port: u16,
    password: String,
    key: String,
}

impl Site {
    fn create(work: &Path) -> Result<Self> {
        let tools = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = tools.parent().unwrap();
        let site = Self {
            project: work.join(SITE),
            cli: work.join("bin/pear-admin-laravel"),
            target: work.join("target"),
            build: root.join("target"),
            pg_bin: pg_bin(root),
            port: TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port(),
            password: String::new(),
            key: String::new(),
        };
        run(site
            .command(env!("CARGO_BIN_EXE_pear-admin-laravel"))
            .current_dir(work)
            .args(["install", "--bin-dir", "bin"]))?;
        let mut init = site
            .command(&site.cli)
            .current_dir(work)
            .args([
                "init",
                SITE,
                "--display-name",
                "Test Admin 1.0",
                "--minimal",
                "--db-mode",
                "local",
                "--db-port",
                &site.port.to_string(),
                "--admin-user",
                ADMIN_USER,
                "--admin-password-stdin",
            ])
            .stdin(Stdio::piped())
            .spawn()?;
        writeln!(init.stdin.take().unwrap(), "{ADMIN_PASSWORD}")?;
        ensure!(init.wait()?.success(), "project creation failed");
        fs::copy(
            tools.join("scaffold/integration/lifecycle.rs"),
            site.project.join("tests/lifecycle.rs"),
        )?;
        run(site.command(&site.cli).arg("db"))?;
        let instance: Value =
            serde_json::from_slice(&fs::read(site.project.join("storage/pear-local/instance.json"))?)?;
        let mut site = site;
        site.password = instance["db_secret"]
            .as_str()
            .context("missing random database password")?
            .into();
        site.key = instance["key"].as_str().context("missing app key")?.into();
        ensure!(
            !site.password.is_empty() && !site.key.is_empty(),
            "empty instance credentials"
        );
        Ok(site)
    }

    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        for (key, _) in env::vars_os() {
            if ["PG", "PEAR_", "APP_", "DB_", "DATABASE_", "MAIL_", "SESSION_"]
                .iter()
                .any(|prefix| key.to_string_lossy().starts_with(prefix))
            {
                cmd.env_remove(key);
            }
        }
        if let Some(bin) = &self.pg_bin {
            cmd.env("PEAR_PG_BIN", bin);
        }
        // Share only dependency artifacts. Executables and all project data live under work.
        cmd.current_dir(&self.project)
            .env("CARGO_BUILD_BUILD_DIR", &self.build)
            .env("CARGO_TARGET_DIR", &self.target)
            .env("CARGO_INCREMENTAL", "0")
            .env_remove("CARGO_BUILD_TARGET");
        cmd
    }

    fn app(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = self.command(program);
        cmd.env("APP_BASE_PATH", &self.project)
            .env("APP_ENV", "local")
            .env("APP_DEBUG", "false")
            .env("APP_KEY", &self.key)
            .env("APP_URL", "http://localhost")
            .env("SESSION_DRIVER", "database")
            .env("DB_CONNECTION", "postgres")
            .env(
                "DATABASE_URL",
                format!(
                    "postgres://pear_local:{}@127.0.0.1:{}/pear_app",
                    self.password, self.port
                ),
            );
        cmd
    }

    fn sql(&self, sql: &str) -> Result<String> {
        let exe = self.pg_bin.clone().unwrap_or_default().join("psql");
        run(self.command(exe).env("PGPASSWORD", &self.password).args([
            "-XwqAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-h",
            "127.0.0.1",
            "-p",
            &self.port.to_string(),
            "-U",
            "pear_local",
            "-d",
            "pear_app",
            "-c",
            sql,
        ]))
    }

    fn plugin(&self, args: &[&str]) -> Result<String> {
        run(self.command(&self.cli).arg("plugin").args(args))
    }

    fn artisan(&self, args: &[&str]) -> Result<String> {
        run(self.app(self.target.join("debug").join(SITE)).args(args))
    }

    fn build(&self) -> Result<()> {
        run(self.app("cargo").args(["fmt", "--check"]))?;
        run(self.app("cargo").args(["build", "--locked", "--quiet"]))?;
        self.artisan(&["migrate", "--force"])?;
        Ok(())
    }

    fn verify(&self, expected: &[&str], password: &str) -> Result<()> {
        let states: Vec<Value> = serde_json::from_str(&self.plugin(&["list", "--json"])?)?;
        let active: Vec<_> = states
            .iter()
            .filter(|p| p["enabled"] == true)
            .map(|p| p["id"].as_str().unwrap())
            .collect();
        assert_eq!(active, expected);
        let auth = self.artisan(&["check", "auth"])?;
        for id in ["article", "dept", "dict"] {
            assert_eq!(auth.contains(&format!("/system/{id}/")), expected.contains(&id));
        }
        run(self
            .app("cargo")
            .env("PEAR_FLOW_USER", ADMIN_USER)
            .env("PEAR_FLOW_PASSWORD", password)
            .env("PEAR_EXPECT", expected.join(","))
            .args([
                "test",
                "--locked",
                "--test",
                "lifecycle",
                "--quiet",
                "--",
                "--nocapture",
            ]))?;
        Ok(())
    }

    fn verify_login(&self, test: &str) -> Result<()> {
        let output = run(self
            .app("cargo")
            .env("PEAR_FLOW_USER", ADMIN_USER)
            .env("PEAR_FLOW_PASSWORD", ADMIN_PASSWORD)
            .env("PEAR_FLOW_CHANGED_PASSWORD", CHANGED_PASSWORD)
            .args([
                "test",
                "--locked",
                "--test",
                "lifecycle",
                "--quiet",
                "--",
                "--ignored",
                "--exact",
                test,
            ]))?;
        ensure!(output.contains("1 passed"), "login test {test} did not run");
        Ok(())
    }

    fn stop(&self) -> Result<()> {
        run(self.command(&self.cli).args(["stop", "--all"]))?;
        ensure!(
            !self.project.join("storage/pear-local/pgdata/postmaster.pid").exists(),
            "PostgreSQL still running"
        );
        Ok(())
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        if self.project.join("storage/pear-local/pgdata/postmaster.pid").exists() {
            if let Err(err) = self.stop() {
                eprintln!("Could not stop temporary PostgreSQL: {err:#}");
            }
        }
    }
}

#[test]
#[ignore = "Builds a generated Laravel app and starts a disposable PostgreSQL cluster"]
fn lifecycle_preserves_grants_and_data_across_reinstallation() -> Result<()> {
    let work = tempfile::Builder::new().prefix("pear-flow-").tempdir()?;
    let site = Site::create(&work.path().canonicalize()?)?;
    site.build()?;
    assert_eq!(site.sql("SELECT to_regclass('admin_dict_type') IS NULL")?, "t");
    assert_eq!(site.sql("SELECT to_regclass('admin_dept') IS NULL")?, "t");
    assert_eq!(
        site.sql(
            "SELECT count(*) FROM information_schema.columns WHERE table_name='admin_user' AND column_name='dept_id'"
        )?,
        "0"
    );
    site.verify(&[], ADMIN_PASSWORD)?;
    site.plugin(&["install", "dict"])?;
    site.plugin(&["make", "article"])?;
    site.build()?;
    site.verify(&["article"], ADMIN_PASSWORD)?;
    site.verify_login("configured_admin_can_sign_in_and_change_password")?;

    let menu = site.project.join("plugins/article/permissions/menu.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&menu)?)?;
    let mut edit = data["powers"][0].clone();
    edit["parent_id"] = edit["id"].clone();
    edit["id"] = 9901.into();
    edit["name"] = "Edit".into();
    edit["code"] = "system:article:edit".into();
    edit["type"] = "2".into();
    edit["url"] = "".into();
    data["powers"].as_array_mut().unwrap().push(edit);
    fs::write(menu, serde_json::to_vec(&data)?)?;
    site.plugin(&["sync"])?;
    site.build()?;
    for _ in 0..2 {
        site.artisan(&["admin", "init"])?;
    }
    assert_eq!(
        site.sql(
            "SELECT count(*) FROM admin_power p
        JOIN pear_plugin_powers o ON p.id=o.power_id
        WHERE o.plugin_id='article' AND p.code='system:article:edit'"
        )?,
        "1"
    );

    site.sql("INSERT INTO admin_dict_type(type_name,type_code,enable) VALUES ('Preserve','v2',1)")?;
    site.plugin(&["install", "dept", "--enable"])?;
    site.build()?;
    site.verify(&["article", "dept"], CHANGED_PASSWORD)?;
    assert_eq!(
        site.sql("SELECT count(*) FROM admin_user WHERE dept_id IS NOT NULL")?,
        "0"
    );
    assert_eq!(site.sql("SELECT count(*) FROM admin_dept")?, "5");
    site.sql("INSERT INTO admin_dept(dept_name) VALUES ('Preserve')")?;
    site.sql("UPDATE admin_user SET dept_id=(SELECT id FROM admin_dept WHERE dept_name='Preserve') WHERE id=1")?;
    site.plugin(&["disable", "dept"])?;
    site.plugin(&["enable", "dict"])?;
    site.verify(&["article", "dict"], CHANGED_PASSWORD)?;
    site.verify_login("changed_password_survives_reinit_and_restart")?;
    site.plugin(&["disable", "dict"])?;
    site.verify(&["article"], CHANGED_PASSWORD)?;
    for id in ["dict", "article", "dept"] {
        site.plugin(&["uninstall", id, "--backup-dir", "../backups"])?;
        assert!(!site.project.join("plugins").join(id).exists());
    }
    site.build()?;
    site.verify(&[], CHANGED_PASSWORD)?;
    let saved_department =
        "SELECT count(*) FROM admin_dept d JOIN admin_user u ON u.dept_id=d.id WHERE u.id=1 AND d.dept_name='Preserve'";
    assert_eq!(site.sql(saved_department)?, "1");
    let existing = "SELECT count(*) FROM admin_dict_type WHERE type_code='v2'";
    assert_eq!(site.sql(existing)?, "1");
    let backup = fs::read_dir(work.path().join("backups"))?
        .map(|entry| entry.map(|e| e.path().join("article")))
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .find(|dir| dir.is_dir())
        .context("missing article backup")?;
    site.plugin(&["install", "dict"])?;
    site.plugin(&["install", "dept", "--enable"])?;
    run(site
        .command(&site.cli)
        .args(["plugin", "install", "--path"])
        .arg(backup))?;
    site.plugin(&["enable", "article"])?;
    site.plugin(&["enable", "dict"])?;
    site.build()?;
    site.verify(&["article", "dept", "dict"], CHANGED_PASSWORD)?;
    assert_eq!(site.sql(saved_department)?, "1");
    assert_eq!(site.sql(existing)?, "1");
    assert_eq!(
        site.sql("SELECT count(*) FROM admin_power WHERE code='system:article:main'")?,
        "1"
    );
    run(site.app("cargo").args([
        "test",
        "--locked",
        "--test",
        "pear_access",
        "--quiet",
        "--",
        "--test-threads=1",
    ]))?;
    site.stop()
}
