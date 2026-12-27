//! A route to a linked computer: the origin of its client access listener, as the owner of that computer made it
//! reachable (Tailscale HTTPS, an `ssh -L` forward, a proxy of their own). Only `https://` carries a link's token
//! across a network; plain `http://` only to this computer itself or inside a tailnet, as T3 Code allows. A route is
//! kept and shown as its origin alone: a path, a user name or a password typed with it is refused and never echoed.

use std::net::IpAddr;
use std::time::Duration;

use crate::shell::Url;

/// How long a route on this computer may take to answer, and one elsewhere.
pub const LOOPBACK_TIMEOUT: Duration = Duration::from_secs(3);
pub const REMOTE_TIMEOUT: Duration = Duration::from_secs(10);

/// A route's parts, for a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub https: bool,
    /// Lower case, an IPv6 literal without its brackets.
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// What `Host` says: the name and the port unless it is the scheme's own.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.https { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }

    pub fn origin(&self) -> String {
        format!("{}://{}", if self.https { "https" } else { "http" }, self.authority())
    }

    pub fn loopback(&self) -> bool {
        is_loopback(&self.host)
    }

    /// How long this route may take to answer.
    pub fn timeout(&self) -> Duration {
        if self.loopback() { LOOPBACK_TIMEOUT } else { REMOTE_TIMEOUT }
    }
}

/// The route in `text` as its origin, or what is wrong with it in words the settings show. The text itself is never
/// repeated: it may hold a password.
pub fn parse(text: &str) -> Result<Origin, String> {
    let url = Url::parse(text.trim()).map_err(|_| "That is not an address. Enter one such as https://box.example.ts.net.".to_string())?;
    let https = match url.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err("An address starts with https:// or http://.".into()),
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err("An address carries no user name or password. Enter it without them.".into());
    }
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err("Enter the address alone, such as https://box.example.ts.net, without a path.".into());
    }
    let host = url.host_str().filter(|host| !host.is_empty()).ok_or("The address has no host name.")?;
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    let origin = Origin { https, port: url.port_or_known_default().unwrap_or(if https { 443 } else { 80 }), host };
    if !https && !is_loopback(&origin.host) && !is_tailnet(&origin.host) {
        return Err(format!("{} is plain http, which would send the link's credentials unencrypted. Use its https address, or its Tailscale address.", origin.origin()));
    }
    Ok(origin)
}

/// The route in `text` as an origin string, for keeping.
pub fn normalize(text: &str) -> Result<String, String> {
    parse(text).map(|origin| origin.origin())
}

fn ip_of(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[').trim_end_matches(']').parse().ok()
}

/// This computer, by a name no other site can claim.
pub fn is_loopback(host: &str) -> bool {
    host == "localhost" || ip_of(host).is_some_and(|ip| ip.is_loopback())
}

/// A tailnet address: Tailscale's 100.64.0.0/10 and fd7a:115c:a1e0::/48, or a MagicDNS name under `.ts.net`.
pub fn is_tailnet(host: &str) -> bool {
    match ip_of(host) {
        Some(IpAddr::V4(ip)) => ip.octets()[0] == 100 && ip.octets()[1] & 0xC0 == 64,
        Some(IpAddr::V6(ip)) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        None => host.ends_with(".ts.net") && host.len() > ".ts.net".len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_anywhere_and_plain_http_only_here_or_in_a_tailnet() {
        assert_eq!(normalize("https://Box.Example.TS.net/").unwrap(), "https://box.example.ts.net");
        assert_eq!(normalize(" https://vps.example.com:8443 ").unwrap(), "https://vps.example.com:8443");
        assert_eq!(normalize("https://vps.example.com:443").unwrap(), "https://vps.example.com");
        assert_eq!(normalize("http://127.0.0.1:41234").unwrap(), "http://127.0.0.1:41234");
        assert_eq!(normalize("http://localhost:41234").unwrap(), "http://localhost:41234");
        assert_eq!(normalize("http://[::1]:41234").unwrap(), "http://[::1]:41234");
        assert_eq!(normalize("http://100.101.102.103:41234").unwrap(), "http://100.101.102.103:41234");
        assert_eq!(normalize("http://[fd7a:115c:a1e0::1]:41234").unwrap(), "http://[fd7a:115c:a1e0::1]:41234");
        assert_eq!(normalize("http://studio.tail1234.ts.net").unwrap(), "http://studio.tail1234.ts.net");
        let refused = normalize("http://vps.example.com:8080").unwrap_err();
        assert_eq!(refused, "http://vps.example.com:8080 is plain http, which would send the link's credentials unencrypted. Use its https address, or its Tailscale address.");
        // A private network is not a tailnet: the link's token would cross it in the clear.
        assert!(normalize("http://192.168.1.20:41234").is_err());
        assert!(normalize("http://100.128.0.1").is_err(), "outside 100.64.0.0/10");
        assert!(normalize("http://ts.net").is_err());
    }

    #[test]
    fn a_route_is_an_origin_and_what_was_typed_is_never_repeated() {
        for (typed, secret) in [
            ("https://me:hunter2@box.example.ts.net", "hunter2"),
            ("https://box.example.ts.net/client/v1/pair#token=ABCD-EFGH-JKLM", "ABCD"),
            ("https://box.example.ts.net/?token=s3cret", "s3cret"),
            ("ftp://box.example.ts.net", "ftp"),
            ("not an address s3cret", "s3cret"),
        ] {
            let refused = normalize(typed).unwrap_err();
            assert!(!refused.contains(secret), "{refused}");
        }
        assert!(normalize("").is_err());
    }

    #[test]
    fn a_route_says_its_authority_and_how_long_it_may_take() {
        let origin = parse("https://box.example.ts.net").unwrap();
        assert_eq!((origin.authority().as_str(), origin.port, origin.https), ("box.example.ts.net", 443, true));
        assert_eq!(origin.timeout(), REMOTE_TIMEOUT);
        let local = parse("http://127.0.0.1:4000").unwrap();
        assert_eq!((local.authority().as_str(), local.loopback(), local.timeout()), ("127.0.0.1:4000", true, LOOPBACK_TIMEOUT));
        assert_eq!(parse("http://[::1]:4000").unwrap().authority(), "[::1]:4000");
    }
}
