use crate::http::handlers::pear::Policy;
use crate::plugins::Hooks;
use laravel::config::Section;
use laravel::prelude::*;
use url::{Host, Url};

const ROUTE: &str = "/system/marketplace/";
const LOCAL: &str = "/marketplace/index.html";
pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: &[(
        "GET",
        ROUTE,
        Policy {
            login: true,
            permission: Some("system:marketplace:main"),
            audit: false,
            limit: None,
        },
    )],
    ..Hooks::EMPTY
};

fn routes(router: &mut Router) {
    router.get(ROUTE, index);
}

#[derive(Clone, Section)]
struct Marketplace {
    #[env("PEAR_ADMIN_MARKETPLACE_URL", default = "")]
    admin: String,
    #[env("PEAR_MARKETPLACE_URL", default = "")]
    shared: String,
}

async fn index(market: Section<Marketplace>) -> laravel::Result<Response> {
    let config = laravel::config();
    let location = market
        .destination(&config.database.default, option_env!("PEAR_DEFAULT_MARKETPLACE_URL"))
        .ok_or_else(|| laravel::abort(500))?;
    Ok(Redirect::to(location)
        .with_status(302)
        .with_header("Cache-Control", "no-store")
        .with_header("Referrer-Policy", "no-referrer"))
}

impl Marketplace {
    fn destination(&self, driver: &str, default: Option<&str>) -> Option<String> {
        if !matches!(driver, "postgres" | "mysql" | "sqlite") {
            return None;
        }
        let base = if self.admin == "local" {
            LOCAL.to_owned()
        } else if !self.admin.is_empty() {
            entry_url(&self.admin)?.to_string()
        } else if !self.shared.is_empty() {
            entry_url(&self.shared)?.to_string()
        } else if let Some(value) = default.filter(|v| !v.is_empty()) {
            let url = entry_url(value)?;
            if url.scheme() != "https" || !url.path().ends_with("/index.html") {
                return None;
            }
            url.to_string()
        } else {
            LOCAL.to_owned()
        };
        Some(format!("{base}?db={driver}&embed=1"))
    }
}

fn entry_url(value: &str) -> Option<Url> {
    let (scheme, rest) = value.split_once("://")?;
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || authority.contains(['@', '%'])
        || authority.ends_with(':')
        || value.contains(['\\', '?', '#'])
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    if !url.scheme().eq_ignore_ascii_case(scheme) || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let loopback = match url.host()? {
        Host::Domain(name) => name == "localhost",
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    };
    (url.scheme() == "https" || (url.scheme() == "http" && loopback)).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marketplace_preserves_the_driver_and_only_accepts_an_https_homepage_by_default() {
        let market = Marketplace {
            admin: String::new(),
            shared: String::new(),
        };
        let homepage = "https://market.example.org/pear/index.html";
        for driver in ["postgres", "mysql", "sqlite"] {
            assert_eq!(
                market.destination(driver, Some(homepage)),
                Some(format!("{homepage}?db={driver}&embed=1"))
            );
            assert_eq!(
                market.destination(driver, None),
                Some(format!("{LOCAL}?db={driver}&embed=1"))
            );
        }
        assert_eq!(market.destination("unknown", None), None);
        for invalid in [
            "http://127.0.0.1/index.html",
            "https://market.example.org/",
            "https://market.example.org/catalog.json",
            "https://market.example.org/other-index.html",
        ] {
            assert_eq!(market.destination("mysql", Some(invalid)), None);
        }
    }

    #[test]
    fn marketplace_rejects_unsafe_or_ambiguous_addresses() {
        for invalid in [
            "javascript:alert(1)",
            "//example.org/index.html",
            "http://untrusted.example.org/index.html",
            "https:////example.org/index.html",
            "https://@example.org/index.html",
            "https://admin:password@example.org/index.html",
            "https://example.org/index.html?db=mysql",
            "https://example.org/index.html#fragment",
            "https://example.org\\other/index.html",
            "https://example.org/\r\nindex.html",
            "https://example.org:65536/index.html",
            "https:user@example.org/path://other/index.html",
        ] {
            assert!(entry_url(invalid).is_none(), "{invalid}");
        }
        assert!(entry_url("http://[::1]:8080/index.html").is_some());
        assert!(entry_url("http://localhost:18082/legacy/").is_some());
    }
}
