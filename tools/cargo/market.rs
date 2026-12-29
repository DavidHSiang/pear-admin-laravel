//! Catalog downloads and developer sessions share the market's transport rules.
mod cookies;
#[cfg(target_os = "macos")]
mod keychain;
mod session;

use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use session::{Session, Store};
use std::io::{self, IsTerminal, Write};
use std::time::Duration;
use ureq::http::{Response, Uri};
use ureq::{config::ConfigBuilder, typestate::AgentScope, Agent, Body};

pub(crate) fn connection(url: &str) -> Result<(Uri, ConfigBuilder<AgentScope>)> {
    let (uri, config, _loopback) = crate::theme_catalog::connection(url)?;
    #[cfg(all(debug_assertions, feature = "marketplace-test-ca"))]
    if _loopback && uri.scheme_str() == Some("https") {
        if let Some(path) = std::env::var_os("PEAR_MARKETPLACE_TEST_CA_FILE") {
            use ureq::tls::{Certificate, RootCerts, TlsConfig};
            let pem = std::fs::read(path).context("无法读取回环市场测试 CA")?;
            let ca = Certificate::from_pem(&pem).context("回环市场测试 CA 格式错误")?;
            let tls = TlsConfig::builder().root_certs(RootCerts::from([ca])).build();
            return Ok((uri, config.tls_config(tls)));
        }
    }
    Ok((uri, config))
}

#[derive(Args)]
pub struct MarketArgs {
    /// 市场网址，默认使用 PEAR_MARKETPLACE_URL 或 Pear 官网
    #[arg(long, value_name = "URL")]
    marketplace_url: Option<String>,
}

#[derive(Args)]
pub struct LoginArgs {
    #[command(flatten)]
    market: MarketArgs,
    /// 指定已验证的市场邮箱，重新登录该账号
    #[arg(long)]
    email: Option<String>,
    /// 忽略已保存的会话，重新输入账号和密码
    #[arg(long)]
    force: bool,
    /// 兼容未支持长期登录的 HTTPS 市场，允许将密码存入本机钥匙串
    #[cfg(target_os = "macos")]
    #[arg(long)]
    keychain: bool,
    /// 仅为 Pear 官网使用已有的私有 JSON 文件，长期登录失效时自动重新认证
    #[cfg(unix)]
    #[arg(long, value_name = "PATH", conflicts_with_all = ["email", "force"])]
    #[cfg_attr(target_os = "macos", arg(conflicts_with = "keychain"))]
    credentials_file: Option<std::path::PathBuf>,
    /// 从标准输入读取一行密码，适合自动化登录
    #[arg(long, requires = "email")]
    password_stdin: bool,
}

impl MarketArgs {
    fn connect(self) -> Result<Client> {
        let url = match self.marketplace_url {
            Some(url) => url,
            None => match std::env::var_os("PEAR_MARKETPLACE_URL") {
                Some(url) => url.into_string().map_err(|_| anyhow::anyhow!("市场地址须为 UTF-8。"))?,
                None => option_env!("PEAR_DEFAULT_MARKETPLACE_URL")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("https://pear.davidhsiang.top")
                    .to_owned(),
            },
        };
        let (uri, config) = connection(&url)?;
        let origin = format!(
            "{}://{}",
            uri.scheme_str().unwrap(),
            uri.authority().unwrap().as_str().to_ascii_lowercase()
        );
        let store = Store::open(&origin)?;
        let session = Session::new(origin.clone(), String::new());
        let agent = config
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .new_agent();
        Ok(Client {
            origin,
            session,
            store,
            agent,
            version: None,
        })
    }

    pub fn authenticated<T: DeserializeOwned>(self) -> Result<(Client, T)> {
        let mut client = self.connect()?;
        let workspace = client
            .resume()?
            .with_context(|| format!("未登录 {}，请先运行 pear-admin-laravel login。", client.origin))?;
        Ok((client, workspace))
    }
}

pub fn login(args: LoginArgs) -> Result<()> {
    let mut client = args.market.connect()?;
    #[cfg(unix)]
    if let Some(path) = args.credentials_file {
        client.sign_in_from_file::<serde::de::IgnoredAny>(path)?;
        println!(
            "已登录 Pear 官网，已启用开发者凭据自动恢复。\n{}/developer",
            client.origin
        );
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let use_keychain = args.keychain;
    #[cfg(not(target_os = "macos"))]
    let use_keychain = false;
    if args.email.is_none() && !args.force && !use_keychain {
        match client.resume::<serde::de::IgnoredAny>() {
            Ok(Some(_)) => {
                println!("已登录，已复用本机市场会话。\n{}/developer", client.origin);
                return Ok(());
            }
            Ok(None) => (),
            Err(err) if err.is::<Expired>() && io::stdin().is_terminal() => (),
            Err(err) => return Err(err),
        }
    }
    ensure!(
        !use_keychain || client.origin.starts_with("https://"),
        "仅 HTTPS 市场可使用钥匙串。"
    );
    eprintln!("登录市场 {}", client.origin);
    let email = match args.email {
        Some(value) => value,
        None => {
            ensure!(
                io::stdin().is_terminal(),
                "非交互登录请指定 --email 和 --password-stdin。"
            );
            eprint!("市场邮箱：");
            io::stderr().flush()?;
            let mut value = String::new();
            io::stdin().read_line(&mut value)?;
            value
        }
    };
    let email = email.trim().to_lowercase();
    ensure!(
        email.contains('@') && !email.chars().any(|c| c.is_control() || c.is_whitespace()),
        "请填写有效的市场邮箱。"
    );
    let password = if args.password_stdin {
        crate::read_password(io::stdin().lock(), "市场")?
    } else {
        ensure!(io::stdin().is_terminal(), "非交互登录请使用 --password-stdin。");
        rpassword::prompt_password("市场密码：")?
    };
    client.sign_in::<serde::de::IgnoredAny>(email, &password)?;
    #[cfg(target_os = "macos")]
    if use_keychain && !client.session.remembered() {
        keychain::save(&client.session, &password)?;
        client.session.keychain = true;
    }
    client.store.save(&client.session)?;
    if !client.session.remembered() && !client.session.keychain {
        eprintln!("市场未返回长期登录凭据，当前会话过期后需要重新登录。");
    }
    println!("已登录市场。\n{}/developer", client.origin);
    Ok(())
}

pub fn logout(args: MarketArgs) -> Result<()> {
    let client = args.connect()?;
    client.store.forget()?;
    println!("已清除本机登录状态。\n{}", client.origin);
    Ok(())
}

#[derive(Debug)]
struct Expired;

impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("登录已失效，请重新运行 pear-admin-laravel login。")
    }
}

impl std::error::Error for Expired {}

pub struct Client {
    pub origin: String,
    session: Session,
    store: Store,
    agent: Agent,
    version: Option<String>,
}

fn header<'a>(response: &'a Response<Body>, key: &str) -> Option<&'a str> {
    response.headers().get(key)?.to_str().ok()
}

impl Client {
    fn sign_in<T: DeserializeOwned>(&mut self, email: String, password: &str) -> Result<T> {
        ensure!(!password.is_empty(), "市场密码不能为空。");
        self.session = Session::new(self.origin.clone(), email);
        self.version = None;
        ensure!(
            self.get("/login", "text/html", false)?.status() == 200,
            "无法打开市场登录页。"
        );
        let target = self.post(
            "/login",
            &json!({"email": self.session.email, "password": password, "remember": true}),
        )?;
        ensure!(target == "/developer", "市场未接受登录，请检查邮箱和密码。");
        self.workspace("/developer")
    }

    #[cfg(unix)]
    fn sign_in_from_file<T: DeserializeOwned>(&mut self, path: std::path::PathBuf) -> Result<T> {
        let credentials = session::Credentials::read(&path, &self.origin)?;
        let user_id = self.session.user_id;
        if user_id.is_some() {
            ensure!(
                credentials.email == self.session.email,
                "开发者账号已变化，请重新登录。"
            );
        }
        let workspace = self.sign_in(credentials.email, &credentials.password)?;
        ensure!(
            user_id.is_none() || user_id == self.session.user_id,
            "开发者账号已变化，请重新登录。"
        );
        self.session.credentials_file = Some(path);
        self.store.save(&self.session)?;
        Ok(workspace)
    }

    // Only the initial read can trigger reauthentication. Never replay a publish request.
    fn resume<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        let Some(saved) = self.store.load(&self.origin)? else {
            return Ok(None);
        };
        let can_refresh = saved.remembered() && saved.has_short_session();
        self.session = saved;
        let mut result = self.workspace("/developer");
        // A stale session can mask a valid remember cookie. Respect any server-side removal.
        if can_refresh && result.as_ref().is_err_and(|err| err.is::<Expired>()) && self.session.remembered() {
            self.session.keep_remember_cookie();
            self.version = None;
            result = self.workspace("/developer");
        }
        #[cfg(unix)]
        if result.as_ref().is_err_and(|err| err.is::<Expired>()) {
            if let Some(path) = self.session.credentials_file.clone() {
                return self.sign_in_from_file(path).map(Some);
            }
        }
        match result {
            #[cfg(target_os = "macos")]
            Err(err) if err.is::<Expired>() && self.session.keychain => {
                let user_id = self.session.user_id;
                let password = keychain::read(&self.session)?;
                let workspace = self
                    .sign_in(self.session.email.clone(), &password)
                    .context("自动登录失败，请运行 pear-admin-laravel login --force 重新登录。")?;
                ensure!(self.session.user_id == user_id, "开发者账号已变化，请重新登录。");
                self.session.keychain = !self.session.remembered();
                self.store.save(&self.session)?;
                Ok(Some(workspace))
            }
            result => result.map(Some),
        }
    }

    fn receive(&mut self, mut response: Response<Body>, login: bool) -> Result<Response<Body>> {
        if self.session.update(response.headers())? && self.session.user_id.is_some() {
            self.store.save(&self.session)?;
        }
        let code = response.status().as_u16();
        match code {
            200 | 409 => (),
            302 | 303 => {
                let location = header(&response, "location").context("市场未返回跳转地址。")?;
                let path = location.strip_prefix(&self.origin).unwrap_or(location);
                ensure!(
                    path.starts_with('/') && !path.starts_with("//") && !path.contains(['\\', '?', '#']),
                    "已拒绝非预期市场跳转。"
                );
                match path {
                    "/login" => bail!(Expired),
                    "/verify-email" => bail!("请先在 {}/verify-email 完成邮箱验证，再重新登录。", self.origin),
                    _ => (),
                }
            }
            401 | 403 | 422 if login => bail!("登录失败，请检查市场邮箱和密码。"),
            401 => bail!(Expired),
            419 => bail!("市场登录会话校验失败（HTTP 419）。请核对工作台后重试。"),
            403 => bail!("市场拒绝了请求，请检查邮箱验证及账号权限，或重新运行 pear-admin-laravel login。"),
            413 => bail!("上传内容超过市场大小限制。"),
            422 => {
                let error: Value =
                    serde_json::from_slice(&response.body_mut().with_config().limit(65536).read_to_vec()?)?;
                let detail = error["errors"]
                    .as_object()
                    .and_then(|fields| fields.values().next())
                    .and_then(|v| v[0].as_str().or_else(|| v.as_str()))
                    .unwrap_or("请检查清单、版本与当前修订。");
                bail!("市场未接受提交。{}", plain(detail))
            }
            429 => bail!("请求过于频繁，请稍后重试。"),
            _ => bail!("市场请求未成功（HTTP {code}）。"),
        }
        Ok(response)
    }

    fn get(&mut self, path: &str, accept: &str, inertia: bool) -> Result<Response<Body>> {
        let mut req = self
            .agent
            .get(format!("{}{path}", self.origin))
            .header("Accept", accept);
        let cookies = self.session.header();
        if !cookies.is_empty() {
            req = req.header("Cookie", cookies);
        }
        if inertia {
            req = req.header("X-Inertia", "true");
            if let Some(version) = &self.version {
                req = req.header("X-Inertia-Version", version);
            }
        }
        let response = req.call().context("无法连接插件市场。")?;
        ensure!(response.status() != 422, "市场拒绝了读取请求。");
        self.receive(response, false)
    }

    pub fn workspace<T: DeserializeOwned>(&mut self, path: &str) -> Result<T> {
        self.page(path, "Developer/Workspace")
    }

    pub fn page<T: DeserializeOwned>(&mut self, path: &str, component: &str) -> Result<T> {
        let mut response = self.get(path, "text/html", true)?;
        if response.status() == 409 {
            self.version = Some(
                header(&response, "x-inertia-version")
                    .context("市场未提供页面版本。")?
                    .into(),
            );
            response = self.get(path, "text/html", true)?;
        }
        ensure!(
            response.status() == 200,
            "无法读取市场开发者工作台，请重新运行 pear-admin-laravel login。"
        );
        let mut page: Value = serde_json::from_slice(
            &response
                .body_mut()
                .with_config()
                .limit(16 * 1024 * 1024)
                .read_to_vec()?,
        )
        .context("市场未返回工作台数据，请检查市场地址。")?;
        ensure!(page["component"] == component, "市场未返回预期的开发者页面。");
        let user = &page["props"]["user"];
        let id = user["id"].as_u64().context("市场未返回用户编号。")?;
        ensure!(
            user["email"].as_str() == Some(&self.session.email) && self.session.user_id.is_none_or(|uid| uid == id),
            "当前市场账号不匹配，请运行 pear-admin-laravel login --force。"
        );
        self.session.user_id = Some(id);
        serde_json::from_value(page["props"].take()).context("开发者工作台数据格式异常。")
    }

    pub fn download(&mut self, path: &str, size: u64) -> Result<Vec<u8>> {
        let mut response = self.get(path, "application/zip", false)?;
        ensure!(response.status() == 200, "市场未直接返回插件包，已停止下载。");
        let bytes = response.body_mut().with_config().limit(size + 1).read_to_vec()?;
        ensure!(bytes.len() as u64 == size, "插件包大小与个人库记录不符。");
        Ok(bytes)
    }

    pub fn post(&mut self, path: &str, data: &Value) -> Result<String> {
        self.write("POST", path, "application/json", &serde_json::to_vec(data)?)
    }

    pub fn write(&mut self, method: &str, path: &str, content_type: &str, data: &[u8]) -> Result<String> {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.origin))
            .header("Origin", &self.origin)
            .header("Accept", "application/json")
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Cookie", self.session.header())
            .header("X-XSRF-TOKEN", self.session.csrf()?)
            .header("Content-Type", content_type)
            .body(data)?;
        let response = self
            .agent
            .run(request)
            .context("市场请求中断，请到工作台核对进度后重试。")?;
        let response = self.receive(response, path == "/login")?;
        ensure!(
            matches!(response.status().as_u16(), 302 | 303),
            "市场未确认此操作，请到工作台核对进度。"
        );
        let target = header(&response, "location").context("市场未返回跳转地址。")?;
        Ok(target.strip_prefix(&self.origin).unwrap_or(target).into())
    }
}

pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(400).collect()
}
