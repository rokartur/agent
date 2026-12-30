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
