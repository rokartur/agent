//! Which hosts a custom frontend's development server may be on, as T3 Code classifies them
//! (`packages/shared/src/hostClassification.ts`): this device, the LAN and a tailnet, never the public internet.

/// A host as the checks below read it: lower case, without IPv6 brackets or trailing dots.
pub fn normalize(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix('[').unwrap_or(&host);
    let host = host.strip_suffix(']').unwrap_or(host);
    host.trim_end_matches('.').to_string()
}

fn ipv4(host: &str) -> Option<[u8; 4]> {
    let mut parts = [0u8; 4];
    let mut count = 0;
    for part in host.split('.') {
        // Decimal digits only: the URL parser has already rewritten the other number forms.
        if count == 4 || part.is_empty() || part.len() > 3 || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        parts[count] = part.parse().ok()?;
        count += 1;
    }
    (count == 4).then_some(parts)
}

fn hextet(part: &str) -> Option<u16> {
    ((1..=4).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| u16::from_str_radix(part, 16).ok()).flatten()
}

fn ipv4_mapped(host: &str) -> Option<[u8; 4]> {
    let suffix = host.strip_prefix("::ffff:")?;
    if let Some(dotted) = ipv4(suffix) {
        return Some(dotted);
    }
    let (high, low) = suffix.split_once(':')?;
    let (high, low) = (hextet(high)?, hextet(low)?);
    Some([(high >> 8) as u8, (high & 0xff) as u8, (low >> 8) as u8, (low & 0xff) as u8])
}

fn ipv6(host: &str) -> Option<[u16; 8]> {
    if !host.contains(':') {
        return None;
    }
    let halves: Vec<&str> = host.split("::").collect();
    if halves.len() > 2 {
        return None;
    }
    let side = |half: &str| -> Option<Vec<u16>> { if half.is_empty() { Some(Vec::new()) } else { half.split(':').map(hextet).collect() } };
    let head = side(halves[0])?;
    let tail = side(halves.get(1).copied().unwrap_or(""))?;
    let missing = 8usize.checked_sub(head.len() + tail.len())?;
    if (halves.len() == 1 && missing != 0) || (halves.len() == 2 && missing < 1) {
        return None;
    }
    let mut address = [0u16; 8];
    address[..head.len()].copy_from_slice(&head);
    address[8 - tail.len()..].copy_from_slice(&tail);
    Some(address)
}

fn private_ipv4(parts: [u8; 4]) -> bool {
    parts[0] == 0
        || parts[0] == 10
        || parts[0] == 127
        || (parts[0] == 100 && (64..=127).contains(&parts[1]))
        || (parts[0] == 172 && (16..=31).contains(&parts[1]))
        || (parts[0] == 192 && parts[1] == 168)
        || (parts[0] == 169 && parts[1] == 254)
        || (parts[0] == 198 && (18..=19).contains(&parts[1]))
}

/// This device: `localhost`, `::1` and 127.0.0.0/8.
pub fn is_loopback(host: &str) -> bool {
    let host = normalize(host);
    host == "localhost" || host == "::1" || ipv4(&host).is_some_and(|parts| parts[0] == 127)
}

/// MagicDNS or fd7a:115c:a1e0::/48 identifies Tailscale; shared 100.64.0.0/10 addresses alone do not.
pub fn is_tailnet(host: &str) -> bool {
    let host = normalize(host);
    host.ends_with(".ts.net") || ipv6(&host).is_some_and(|address| address[..3] == [0xfd7a, 0x115c, 0xa1e0])
}

/// A bind address, not a host a client can reach.
pub fn is_wildcard(host: &str) -> bool {
    matches!(host, "0.0.0.0" | "::" | "[::]")
}

/// A host that is not on the public internet: loopback, a private or link-local address, a single-label name, or a
/// name under `.localhost`, `.local`, `home.arpa` or `.ts.net`.
pub fn is_private_network(host: &str) -> bool {
    let host = normalize(host);
    if host == "::"
        || is_loopback(&host)
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host == "home.arpa"
        || host.ends_with(".home.arpa")
        || (!host.contains('.') && !host.contains(':'))
        || host.ends_with(".ts.net")
    {
        return true;
    }
    if let Some(parts) = ipv4(&host).or_else(|| ipv4_mapped(&host)) {
        return private_ipv4(parts);
    }
    if !host.contains(':') {
        return false;
    }
    // Unique local fc00::/7 and link-local fe80::/10.
    host.split(':').next().and_then(hextet).is_some_and(|first| first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_lan_and_tailnet_hosts_are_private() {
        for host in ["localhost", "LOCALHOST.", "127.0.0.1", "127.8.9.1", "[::1]", "10.0.0.5", "172.16.0.1", "172.31.255.255", "192.168.1.20", "169.254.1.1", "100.64.0.1", "100.127.255.255"] {
            assert!(is_private_network(host), "{host}");
        }
        for host in
            ["studio", "studio.local", "app.localhost", "home.arpa", "nas.home.arpa", "box.tail1234.ts.net", "fd7a:115c:a1e0::1", "[fe80::1]", "fc00::1", "::ffff:192.168.1.1", "::ffff:c0a8:101"]
        {
            assert!(is_private_network(host), "{host}");
        }
    }

    #[test]
    fn public_hosts_are_not_private() {
        for host in ["example.com", "8.8.8.8", "172.32.0.1", "100.128.0.1", "192.169.0.1", "2001:4860:4860::8888", "::ffff:8.8.8.8", "evil.com.", "1.2.3", "1.2.3.4.5", "256.1.1.1"] {
            assert!(!is_private_network(host), "{host}");
        }
    }

    #[test]
    fn loopback_tailnet_and_wildcard_hosts_are_told_apart() {
        assert!(is_loopback("localhost") && is_loopback("127.0.0.1") && is_loopback("[::1]"));
        assert!(!is_loopback("192.168.1.1") && !is_loopback("localhost.evil.com"));
        assert!(is_tailnet("box.tail1234.ts.net") && is_tailnet("[fd7a:115c:a1e0:ab12::1]"));
        // A shared 100.64.0.0/10 address alone does not say Tailscale.
        assert!(!is_tailnet("100.64.0.1") && !is_tailnet("ts.net.evil.com"));
        assert!(is_wildcard("0.0.0.0") && is_wildcard("::") && is_wildcard("[::]") && !is_wildcard("127.0.0.1"));
    }

    #[test]
    fn malformed_ipv6_is_not_an_address() {
        for host in ["1::2::3", "1:2:3:4:5:6:7", "1:2:3:4:5:6:7:8:9", "g::1", "12345::1"] {
            assert_eq!(ipv6(host), None, "{host}");
        }
        assert_eq!(ipv6("fd7a:115c:a1e0::1"), Some([0xfd7a, 0x115c, 0xa1e0, 0, 0, 0, 0, 1]));
        assert_eq!(ipv6("1:2:3:4:5:6:7:8"), Some([1, 2, 3, 4, 5, 6, 7, 8]));
    }
}
