//! Links to a web server on this computer, which for a session on another one means a server there
//! (`preview-ports.tsx`).

/// The port of a link to this computer, and the link; None for any other, and for one with a name in it.
pub fn loopback(raw: &str) -> Option<(u16, url::Url)> {
    let url = url::Url::parse(raw).ok()?;
    let here = matches!(url.scheme(), "http" | "https") && matches!(url.host_str()?, "localhost" | "127.0.0.1" | "[::1]");
    let port = url.port_or_known_default().filter(|port| *port > 0)?;
    (here && url.username().is_empty() && url.password().is_none()).then_some((port, url))
}

/// Where a page of a forwarded port shows on this computer: the path of `asked` when that is the port it asked for.
pub fn local(asked: Option<&str>, port: u16, local: u16) -> String {
    let asked = asked.and_then(loopback).filter(|(asked, _)| *asked == port).map(|(_, url)| url);
    let mut url = asked.unwrap_or_else(|| url::Url::parse("http://127.0.0.1/").expect("a fixed address"));
    let _ = url.set_host(Some("127.0.0.1"));
    let _ = url.set_port(Some(local));
    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_to_this_computer_keeps_its_path_and_says_its_port() {
        let port = |raw| loopback(raw).map(|(port, _)| port);
        assert_eq!([port("http://localhost/"), port("https://[::1]/"), port("http://127.0.0.1:8080/a%20b?q=2#id")], [Some(80), Some(443), Some(8080)]);
        for raw in ["bad", "ws://localhost:1234", "http://localhost.example:443", "https://u:p@localhost:443", "http://localhost:0", "http://localhost:65536", "http://192.168.1.1:3000"] {
            assert_eq!(port(raw), None, "{raw}");
        }
        assert_eq!(local(Some("http://localhost:8080/a?q=2"), 8080, 5000), "http://127.0.0.1:5000/a?q=2");
        assert_eq!(local(Some("http://localhost:8080/a"), 3000, 5000), "http://127.0.0.1:5000/");
    }
}
