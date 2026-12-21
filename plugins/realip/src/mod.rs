use crate::plugins::Hooks;
use laravel::prelude::Request;
use std::net::IpAddr;

pub const HOOKS: Hooks = Hooks {
    trust_loopback: true,
    client_ip: Some(client_ip),
    ..Hooks::EMPTY
};

fn client_ip(req: &Request) -> IpAddr {
    let forwarded = [
        "http_x_forwarded_for",
        "http_client_ip",
        "remote_addr",
        "x-forwarded-for",
    ]
    .into_iter()
    .filter_map(|h| req.header(h));
    resolve(req.ip(), forwarded)
}

fn resolve<'a>(peer: IpAddr, forwarded: impl IntoIterator<Item = &'a str>) -> IpAddr {
    if !peer.is_loopback() {
        return peer;
    }
    forwarded
        .into_iter()
        .flat_map(|v| v.split(','))
        .find_map(|v| v.trim().parse::<IpAddr>().ok())
        .unwrap_or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_address_requires_a_trusted_peer_and_valid_ip() {
        let trusted = IpAddr::from([127, 0, 0, 1]);
        let external = IpAddr::from([192, 0, 2, 18]);
        let forwarded = ["unknown", " 203.0.113.41, 203.0.113.42"];
        assert_eq!(resolve(trusted, forwarded), IpAddr::from([203, 0, 113, 41]));
        assert_eq!(resolve(trusted, ["malformed"]), trusted);
        assert_eq!(resolve(external, forwarded), external);
    }
}
