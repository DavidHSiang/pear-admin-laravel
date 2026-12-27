//! Catalog downloads and developer sessions share the market's transport rules.
mod session;

use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use session::{Session, Store};
use std::io::{self, IsTerminal, Write};
use std::net::IpAddr;
use std::time::Duration;
use ureq::http::{Response, Uri};
use ureq::{config::ConfigBuilder, typestate::AgentScope, Agent, Body};

pub(crate) fn connection(url: &str) -> Result<(Uri, ConfigBuilder<AgentScope>)> {
    const INVALID: &str = "请提供有效的插件市场地址，不能包含账号、密码、查询参数或片段。";
    ensure!(!url.contains(['?', '#', '\\']), INVALID);
    let uri: Uri = url.parse().context(INVALID)?;
    let authority = uri.authority().context(INVALID)?;
    let host = authority.host();
    ensure!(
        !host.is_empty()
            && !authority.as_str().contains('@')
            && (authority.as_str() == host || authority.port_u16().is_some()),
        INVALID
    );
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    let scheme = uri.scheme_str().context(INVALID)?;
    ensure!(
        scheme == "https" || (scheme == "http" && loopback),
        "插件市场须使用 HTTPS，本机调试可使用 HTTP。"
    );
    let mut config = Agent::config_builder()
        .https_only(!loopback)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("pear-admin-laravel/", env!("CARGO_PKG_VERSION")));
    if loopback {
        config = config.proxy(None);
        #[cfg(all(debug_assertions, feature = "marketplace-test-ca"))]
        if scheme == "https" {
            if let Some(path) = std::env::var_os("PEAR_MARKETPLACE_TEST_CA_FILE") {
                use ureq::tls::{Certificate, RootCerts, TlsConfig};
                let pem = std::fs::read(path).context("无法读取回环市场测试 CA")?;
                let ca = Certificate::from_pem(&pem).context("回环市场测试 CA 格式错误")?;
                let tls = TlsConfig::builder().root_certs(RootCerts::from([ca])).build();
                config = config.tls_config(tls);
            }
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
    /// 已通过邮箱验证的市场账号，省略时在终端询问
    #[arg(long)]
    email: Option<String>,
    /// 从标准输入读取一行密码，适合自动化登录
    #[arg(long, requires = "email")]
    password_stdin: bool,
}

impl MarketArgs {
    fn connect(self, login: Option<String>) -> Result<Client> {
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
        let session = match login {
            Some(email) => Session::new(origin.clone(), email),
            None => store.load(&origin)?,
        };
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

    pub fn authenticated(self) -> Result<Client> {
        self.connect(None)
    }
}

pub fn login(args: LoginArgs) -> Result<()> {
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
    let mut client = args.market.connect(Some(email.clone()))?;
    eprintln!("登录市场 {}", client.origin);
    ensure!(client.get("/login", false)?.status() == 200, "无法打开市场登录页。");
    client.session.csrf()?;
    let password = if args.password_stdin {
        crate::init::read_password(io::stdin().lock(), "市场")?
    } else {
        ensure!(io::stdin().is_terminal(), "非交互登录请使用 --password-stdin。");
        rpassword::prompt_password("市场密码：")?
    };
    ensure!(!password.is_empty(), "市场密码不能为空。");
    let target = client.post("/login", &json!({"email": email, "password": password}))?;
    ensure!(target == "/developer", "市场未接受登录，请检查邮箱和密码。");
    client.workspace::<serde::de::IgnoredAny>("/developer")?;
    client.store.save(&client.session)?;
    println!("已登录 {email}\n{}/developer", client.origin);
    Ok(())
}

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
                    "/login" => bail!("登录已失效，请重新运行 pear-admin-laravel login。"),
                    "/verify-email" => bail!("请先在 {}/verify-email 完成邮箱验证，再重新登录。", self.origin),
                    _ => (),
                }
            }
            401 | 403 | 422 if login => bail!("登录失败，请检查市场邮箱和密码。"),
            401 | 419 => bail!("登录已失效，请重新运行 pear-admin-laravel login。"),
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

    fn get(&mut self, path: &str, inertia: bool) -> Result<Response<Body>> {
        let mut req = self
            .agent
            .get(format!("{}{path}", self.origin))
            .header("Accept", "text/html");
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
        self.receive(req.call().context("无法连接插件市场。")?, false)
    }

    pub fn workspace<T: DeserializeOwned>(&mut self, path: &str) -> Result<T> {
        let mut response = self.get(path, true)?;
        if response.status() == 409 {
            self.version = Some(
                header(&response, "x-inertia-version")
                    .context("市场未提供页面版本。")?
                    .into(),
            );
            response = self.get(path, true)?;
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
        ensure!(page["component"] == "Developer/Workspace", "未能进入开发者工作台。");
        let user = &page["props"]["user"];
        let id = user["id"].as_u64().context("市场未返回用户编号。")?;
        ensure!(
            user["email"].as_str() == Some(&self.session.email) && self.session.user_id.is_none_or(|uid| uid == id),
            "当前市场账号不匹配，请重新运行 pear-admin-laravel login。"
        );
        self.session.user_id = Some(id);
        serde_json::from_value(page["props"].take()).context("开发者工作台数据格式异常。")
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
