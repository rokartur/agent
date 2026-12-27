//! The addresses a client may use. A device reaches the listener on 127.0.0.1 only through a route the owner made:
//! Tailscale HTTPS to the port, an `ssh -L` forward, a proxy of their own. The owner declares each such address; a
//! request under any other name is refused, which is what stops a web page that points its own name at 127.0.0.1 (DNS
//! rebinding), and a request from another site's page is refused by its `Origin`. A listener on a local network
//! (`network`) answers under the address it is bound to and no other name.

use std::net::{IpAddr, Ipv4Addr};

use crate::shell::Url;

/// An origin the owner declared: scheme, host and port, nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub https: bool,
    /// Lower case; an IPv6 literal in brackets.
    pub host: String,
    /// None for the scheme's own port.
    pub port: Option<u16>,
}

impl Address {
    /// The address in `text`, or what is wrong with it in words the settings page shows.
    pub fn parse(text: &str) -> Result<Address, String> {
        let text = text.trim();
        let url = Url::parse(text).map_err(|_| "Enter an address such as https://my-mac.example.ts.net.".to_string())?;
        let https = match url.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err("An address starts with https:// or http://.".into()),
        };
        if !url.username().is_empty() || url.password().is_some() {
            return Err("An address carries no user name or password.".into());
        }
        if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
            return Err("Enter the address alone, without a path. The pairing link adds /pair itself.".into());
        }
        let host = url.host_str().filter(|host| !host.is_empty()).ok_or("The address has no host name.")?.to_ascii_lowercase();
        let address = Address { https, host, port: url.port() };
        if is_loopback(&address.host) {
            return Err("This computer's own address always works. Add the address other devices use.".into());
        }
        if !https && !is_private(&address.host) {
            return Err("Use https:// for an address outside your own network: over http:// anyone on the way reads the traffic.".into());
        }
        Ok(address)
    }

    /// What a browser on this address sends as `Host`.
    pub fn authority(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    pub fn origin(&self) -> String {
        format!("{}://{}", if self.https { "https" } else { "http" }, self.authority())
    }
}

/// This computer's own address for `port`.
pub fn loopback(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// The host of an authority, without its port.
fn host_of(authority: &str) -> &str {
    if authority.starts_with('[') {
        return authority.split_once(']').map_or(authority, |(host, _)| &authority[..host.len() + 1]);
    }
    authority.rsplit_once(':').map_or(authority, |(host, _)| host)
}

fn ip_of(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[').trim_end_matches(']').parse().ok()
}

/// Whether `host` names this computer itself in a way no other site can claim.
fn is_loopback(host: &str) -> bool {
    host == "localhost" || ip_of(host).is_some_and(|ip| ip.is_loopback())
}

/// A host on the owner's own network or tailnet, where plain http is theirs to choose.
fn is_private(host: &str) -> bool {
    if let Some(ip) = ip_of(host) {
        return match ip {
            // 100.64.0.0/10 is what Tailscale gives its devices.
            IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || (ip.octets()[0] == 100 && ip.octets()[1] & 0xC0 == 64),
            IpAddr::V6(ip) => ip.segments()[0] & 0xFE00 == 0xFC00 || ip.segments()[0] & 0xFFC0 == 0xFE80,
        };
    }
    !host.contains('.') || [".local", ".lan", ".internal", ".home.arpa", ".ts.net"].iter().any(|suffix| host.ends_with(suffix))
}

/// An address this computer has on a private network, with that network's prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lan {
    pub ip: Ipv4Addr,
    pub prefix: u8,
}

impl Lan {
    fn part(&self, ip: Ipv4Addr) -> u32 {
        ip.to_bits() & u32::MAX.checked_shl(32 - u32::from(self.prefix)).unwrap_or(0)
    }

    /// The network's range as `192.168.1.0/24`. Many networks have the same one; `Interface::network` tells them apart.
    pub fn range(&self) -> String {
        format!("{}/{}", Ipv4Addr::from_bits(self.part(self.ip)), self.prefix)
    }

    /// Whether `peer` is this computer itself or a private address in this network's range. What a router forwards
    /// from elsewhere under the sender's own address is neither. A router that puts its own address in its place
    /// passes for a device of the network.
    pub fn holds(&self, peer: IpAddr) -> bool {
        matches!(peer, IpAddr::V4(peer) if peer == self.ip || (peer.is_private() && self.part(peer) == self.part(self.ip)))
    }
}

/// The listener a request arrived at. What the request says of itself does not change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Door {
    /// The one on 127.0.0.1.
    Loopback,
    /// One on an address of a local network, at `port`. `network` is that network as the owner allowed it.
    Network { lan: Lan, network: String, port: u16 },
}

/// How a request arrived, for the client's row in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Via {
    /// Under this computer's own name: a local browser or an `ssh -L` forward.
    Loopback,
    /// Under a declared address, given as its origin.
    Declared(String),
    /// At the listener on the local network `network`: plain HTTP that others on that network can read.
    Network { origin: String, network: String },
}

impl Via {
    /// Only the local listener and declared Tailscale addresses support large resumable uploads.
    pub fn large_uploads(&self) -> bool {
        let origin = match self {
            Self::Loopback => return true,
            Self::Network { .. } => return false,
            Self::Declared(origin) => origin,
        };
        let Ok(address) = Address::parse(origin) else { return false };
        address.host.ends_with(".ts.net")
            || match ip_of(&address.host) {
                Some(IpAddr::V4(ip)) => matches!(ip.octets(), [100, 64..=127, _, _]),
                Some(IpAddr::V6(ip)) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
                None => false,
            }
    }

    pub fn sealed(&self) -> bool {
        matches!(self, Self::Loopback) || matches!(self, Self::Declared(origin) if origin.starts_with("https://"))
    }

    /// The local network it came over, if it did.
    pub fn network(&self) -> Option<&str> {
        match self {
            Self::Network { network, .. } => Some(network),
            _ => None,
        }
    }

    pub fn shown(&self) -> String {
        match self {
            Via::Loopback => "this computer".into(),
            Via::Declared(origin) | Via::Network { origin, .. } => origin.clone(),
        }
    }
}

/// Why a request is not answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No `Host`, two of them, or a name the owner did not declare.
    Host,
    /// Another site's page sent it.
    Origin,
}

/// Admits a request at `door`. At the listener on a local network `Host` is that listener's own address and port, and
/// `Origin`, when there is one, the same: a name that points here, this computer's own name for itself and a declared
/// address are all refused.
pub fn admit_at(door: &Door, hosts: &[&str], origin: Option<&str>, declared: &[Address]) -> Result<Via, Refused> {
    let Door::Network { lan, network, port } = door else { return admit(hosts, origin, declared) };
    let own = format!("{}:{port}", lan.ip);
    if hosts != [own.as_str()] {
        return Err(Refused::Host);
    }
    let own = format!("http://{own}");
    if origin.is_some_and(|origin| !origin.eq_ignore_ascii_case(&own)) { Err(Refused::Origin) } else { Ok(Via::Network { origin: own, network: network.clone() }) }
}

/// Admits a request by its `Host` headers and its `Origin`, if it has one. `Host` is a loopback literal with any port
/// (a forward may listen on another) or a declared address. `Origin` is the page the request came from: the same
/// authority as `Host`, or a declared address when a proxy rewrote `Host`.
fn admit(hosts: &[&str], origin: Option<&str>, declared: &[Address]) -> Result<Via, Refused> {
    let [host] = hosts else { return Err(Refused::Host) };
    let host = host.to_ascii_lowercase();
    let by_host = if is_loopback(host_of(&host)) {
        Via::Loopback
    } else {
        // A browser leaves the scheme's own port out of `Host`; one that spells it is still the same address.
        let named = |address: &&Address| address.authority() == host || (address.port.is_none() && format!("{}:{}", address.host, if address.https { 443 } else { 80 }) == host);
        Via::Declared(declared.iter().find(named).ok_or(Refused::Host)?.origin())
    };
    let Some(origin) = origin else { return Ok(by_host) };
    let origin = origin.to_ascii_lowercase();
    if let Some(address) = declared.iter().find(|address| address.origin() == origin) {
        return Ok(Via::Declared(address.origin()));
    }
    let same = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")).is_some_and(|authority| authority == host);
    if same && by_host == Via::Loopback { Ok(by_host) } else { Err(Refused::Origin) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(texts: &[&str]) -> Vec<Address> {
        texts.iter().map(|text| Address::parse(text).unwrap()).collect()
    }

    #[test]
    fn an_address_is_an_origin_and_nothing_else() {
        let address = Address::parse(" HTTPS://My-Mac.Example.ts.net/ ").unwrap();
        assert_eq!((address.origin().as_str(), address.authority().as_str()), ("https://my-mac.example.ts.net", "my-mac.example.ts.net"));
        assert_eq!(Address::parse("https://my-mac.example.ts.net:8443").unwrap().origin(), "https://my-mac.example.ts.net:8443");
        assert_eq!(Address::parse("https://my-mac.example.ts.net:443").unwrap().origin(), "https://my-mac.example.ts.net", "the scheme's own port is left out");
        assert_eq!(Address::parse("http://192.168.1.20:8080").unwrap().origin(), "http://192.168.1.20:8080");
        assert_eq!(Address::parse("http://100.101.102.103:8080").unwrap().origin(), "http://100.101.102.103:8080");
        assert_eq!(Address::parse("http://[fd7a:115c:a1e0::1]:8080").unwrap().authority(), "[fd7a:115c:a1e0::1]:8080");
        assert_eq!(Address::parse("http://studio:8080").unwrap().origin(), "http://studio:8080");
        assert_eq!(Address::parse("http://studio.local").unwrap().origin(), "http://studio.local");
        for (text, why) in [
            ("", "such as"),
            ("my-mac.example.ts.net", "such as"),
            ("ftp://my-mac.example.ts.net", "https:// or http://"),
            ("https://user:pass@my-mac.example.ts.net", "user name"),
            ("https://my-mac.example.ts.net/pair", "without a path"),
            ("https://my-mac.example.ts.net/?a=1", "without a path"),
            ("https://my-mac.example.ts.net/#token=ABCD", "without a path"),
            ("http://127.0.0.1:4000", "always works"),
            ("http://localhost:4000", "always works"),
            ("https://[::1]:4000", "always works"),
            ("http://example.com", "Use https://"),
            ("http://8.8.8.8:8080", "Use https://"),
            ("http://100.128.0.1:8080", "Use https://"),
        ] {
            let refused = Address::parse(text).unwrap_err();
            assert!(refused.contains(why), "{text}: {refused}");
        }
    }

    #[test]
    fn a_request_under_this_computers_own_name_is_admitted_on_any_port() {
        for host in ["127.0.0.1:4000", "localhost:4000", "LOCALHOST:8080", "[::1]:4000", "127.0.0.1", "127.0.0.2:9"] {
            assert_eq!(admit(&[host], None, &[]), Ok(Via::Loopback), "{host}");
        }
        assert_eq!(admit(&["localhost:8080"], Some("http://localhost:8080"), &[]), Ok(Via::Loopback));
    }

    #[test]
    fn a_name_the_owner_did_not_declare_is_refused() {
        let known = declared(&["https://my-mac.example.ts.net", "http://192.168.1.20:8080"]);
        // DNS rebinding: the page's own name resolves to 127.0.0.1, and the browser still sends that name.
        for host in ["evil.example:4000", "evil.example", "127.0.0.1.evil.example:4000", "localhost.evil.example", "my-mac.example.ts.net.evil.example", "192.168.1.20:8081", "192.168.1.21:8080", ""] {
            assert_eq!(admit(&[host], None, &known), Err(Refused::Host), "{host}");
        }
        assert_eq!(admit(&[], None, &known), Err(Refused::Host));
        assert_eq!(admit(&["127.0.0.1:4000", "evil.example"], None, &known), Err(Refused::Host), "two Host headers");
        assert_eq!(admit(&["my-mac.example.ts.net"], None, &[]), Err(Refused::Host), "nothing is declared at first");
    }

    #[test]
    fn a_declared_address_is_admitted_with_or_without_its_default_port() {
        let known = declared(&["https://my-mac.example.ts.net", "http://192.168.1.20:8080"]);
        let tailnet = Via::Declared("https://my-mac.example.ts.net".into());
        assert_eq!(admit(&["my-mac.example.ts.net"], None, &known), Ok(tailnet.clone()));
        assert_eq!(admit(&["My-Mac.Example.ts.net:443"], None, &known), Ok(tailnet.clone()));
        assert_eq!(admit(&["my-mac.example.ts.net"], Some("https://my-mac.example.ts.net"), &known), Ok(tailnet.clone()));
        assert_eq!(admit(&["192.168.1.20:8080"], Some("http://192.168.1.20:8080"), &known), Ok(Via::Declared("http://192.168.1.20:8080".into())));
        // A proxy that rewrites Host to its upstream: the page's origin is still a declared one.
        assert_eq!(admit(&["127.0.0.1:4000"], Some("https://my-mac.example.ts.net"), &known), Ok(tailnet));
    }

    #[test]
    fn a_listener_on_the_network_answers_under_its_own_address_alone() {
        let known = declared(&["https://my-mac.example.ts.net", "http://studio.local:4000", "http://192.168.1.21:4000"]);
        let door = &Door::Network { lan: Lan { ip: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 }, network: "home".into(), port: 4000 };
        let own = Via::Network { origin: "http://192.168.1.20:4000".into(), network: "home".into() };
        assert_eq!(admit_at(door, &["192.168.1.20:4000"], None, &known), Ok(own.clone()));
        assert_eq!(admit_at(door, &["192.168.1.20:4000"], Some("http://192.168.1.20:4000"), &known), Ok(own.clone()));
        assert!(!own.sealed() && !own.large_uploads());
        assert_eq!((own.network(), Via::Loopback.network()), (Some("home"), None));
        // A device on the network may write any `Host`: neither this computer's own name nor a declared address lets
        // it pass for a request that came the other way.
        for host in [
            "127.0.0.1:4000",
            "localhost:4000",
            "[::1]:4000",
            "my-mac.example.ts.net",
            "studio.local:4000",
            "192.168.1.21:4000",
            "192.168.1.20",
            "192.168.1.20:4001",
            "203.0.113.7:4000",
            "evil.example:4000",
            "",
        ] {
            assert_eq!(admit_at(door, &[host], None, &known), Err(Refused::Host), "{host}");
        }
        assert_eq!(admit_at(door, &[], None, &known), Err(Refused::Host));
        assert_eq!(admit_at(door, &["192.168.1.20:4000", "192.168.1.20:4000"], None, &known), Err(Refused::Host), "two Host headers");
        for origin in ["https://my-mac.example.ts.net", "http://studio.local:4000", "https://192.168.1.20:4000", "http://192.168.1.20:8080", "http://127.0.0.1:4000", "http://evil.example", "null"] {
            assert_eq!(admit_at(door, &["192.168.1.20:4000"], Some(origin), &known), Err(Refused::Origin), "{origin}");
        }
        // The other way round, the listener on 127.0.0.1 does not answer under the network address.
        assert_eq!(admit_at(&Door::Loopback, &["192.168.1.20:4000"], None, &known), Err(Refused::Host));
        assert_eq!(admit_at(&Door::Loopback, &["127.0.0.1:4000"], None, &known), Ok(Via::Loopback));
    }

    #[test]
    fn a_network_holds_its_own_private_addresses_only() {
        let lan = Lan { ip: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 };
        assert_eq!(lan.range(), "192.168.1.0/24");
        assert!(lan.holds(Ipv4Addr::new(192, 168, 1, 255).into()) && lan.holds(lan.ip.into()));
        for peer in ["192.168.2.20", "10.0.0.1", "203.0.113.7", "100.64.0.1", "::1", "::ffff:192.168.1.21"] {
            assert!(!lan.holds(peer.parse().unwrap()), "{peer}");
        }
        let wide = Lan { ip: Ipv4Addr::new(10, 20, 30, 40), prefix: 8 };
        assert_eq!(wide.range(), "10.0.0.0/8");
        assert!(wide.holds(Ipv4Addr::new(10, 255, 0, 1).into()));
        // A mask wider than the private range does not let the rest of the internet in.
        assert!(!Lan { ip: Ipv4Addr::new(192, 168, 1, 20), prefix: 8 }.holds(Ipv4Addr::new(192, 0, 78, 9).into()));
        assert!(!Lan { ip: Ipv4Addr::new(203, 0, 113, 7), prefix: 24 }.holds(Ipv4Addr::new(203, 0, 113, 8).into()), "a public network is no local one");
    }

    #[test]
    fn a_request_from_another_sites_page_is_refused() {
        let known = declared(&["https://my-mac.example.ts.net"]);
        for (host, origin) in [
            ("127.0.0.1:4000", "https://evil.example"),
            ("127.0.0.1:4000", "http://localhost:3000"),
            ("127.0.0.1:4000", "http://127.0.0.1:4001"),
            ("127.0.0.1:4000", "null"),
            ("my-mac.example.ts.net", "https://evil.example"),
            ("my-mac.example.ts.net", "http://my-mac.example.ts.net"),
            ("my-mac.example.ts.net", "https://other.example.ts.net"),
            ("my-mac.example.ts.net", "null"),
        ] {
            assert_eq!(admit(&[host], Some(origin), &known), Err(Refused::Origin), "{host} from {origin}");
        }
    }
}
