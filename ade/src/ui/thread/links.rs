//! Links in a reply (`transcript-links.ts`). A click hands the link to the host's `open_link`: a web or mail link opens
//! in the browser, a session link in the window, and a path resolves against the session's folder there, where a document
//! opens in its app and any other file only shows in Finder. A script or data link opens nothing.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Web,
    Mail,
    Session,
    File,
    App,
    Anchor,
    Blocked,
}

pub const SESSION: &str = "ade://session/";

/// What a link in a reply points at. Control characters and spaces a parser would drop count for nothing, so
/// `java\nscript:` is a script link too.
pub fn link_kind(href: &str) -> LinkKind {
    let compact: String = href.chars().filter(|char| !char.is_control() && *char != ' ').collect();
    if compact.is_empty() {
        return LinkKind::Blocked;
    }
    if compact.starts_with('#') {
        return LinkKind::Anchor;
    }
    let bytes = compact.as_bytes();
    // A drive letter is a Windows path, not a scheme.
    if bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/') {
        return LinkKind::File;
    }
    let scheme = compact
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase())
        .filter(|scheme| scheme.starts_with(|char: char| char.is_ascii_alphabetic()) && scheme.chars().all(|char| char.is_ascii_alphanumeric() || "+.-".contains(char)));
    match scheme.as_deref() {
        None if compact.starts_with("//") => LinkKind::Web,
        None | Some("file") => LinkKind::File,
        Some("javascript" | "vbscript" | "data" | "blob") => LinkKind::Blocked,
        Some("http" | "https") => LinkKind::Web,
        Some("mailto") => LinkKind::Mail,
        Some(_) if compact.to_ascii_lowercase().starts_with(SESSION) => LinkKind::Session,
        Some(_) => LinkKind::App,
    }
}

/// The URL a web link opens: a scheme-relative one on https, as T3 Code's link menu reads it.
pub fn web_url(href: &str) -> String {
    let href = href.trim();
    if href.starts_with("//") { format!("https:{href}") } else { href.into() }
}

/// The port of a page this computer serves itself, None for any other address (`loopbackLink`). On a session elsewhere
/// it is that computer's.
pub fn loopback_port(href: &str) -> Option<u16> {
    let (scheme, rest) = href.trim().split_once("://")?;
    let standard = if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 };
    if standard == 80 && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let port = ["localhost", "127.0.0.1", "[::1]"].iter().find_map(|name| {
        let (named, port) = host.split_at_checked(name.len())?;
        named.eq_ignore_ascii_case(name).then_some(port)
    })?;
    match port.strip_prefix(':') {
        None | Some("") => (port.len() < 2).then_some(standard),
        Some(port) => port.parse().ok().filter(|port| *port > 0),
    }
}

/// What a click on `href` opens, or None when it opens nothing. An anchor stays in the reply.
pub fn click_target(href: &str) -> Option<String> {
    match link_kind(href) {
        LinkKind::Blocked | LinkKind::Anchor => None,
        LinkKind::Web => Some(web_url(href)),
        _ => Some(href.trim().into()),
    }
}

/// The web links of plain command output, which keeps all punctuation: where each starts, and its address. They match
/// the terminal's `split_link` boundaries.
pub fn panel_links(text: &str) -> Vec<(usize, &str)> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(start) = ["http://", "https://"].iter().filter_map(|scheme| text[from..].find(scheme)).min().map(|at| from + at) {
        let rest = &text[start..];
        let raw = &rest[..rest.find(|char: char| char.is_whitespace() || "<>\"'`".contains(char)).unwrap_or(rest.len())];
        let mut closing = raw.matches(')').count() as isize - raw.matches('(').count() as isize;
        let mut url = raw;
        while let Some(last) = url.chars().next_back() {
            if last == ')' && closing > 0 {
                closing -= 1;
            } else if !".,;:!?".contains(last) {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        if url.split_once("://").is_some_and(|(_, host)| host.starts_with(|char: char| char.is_alphanumeric() || "[%_~".contains(char))) {
            links.push((start, url));
        }
        from = start + raw.len();
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_a_web_mail_session_file_app_or_anchor_link_and_a_script_or_data_link_is_blocked() {
        for (href, kind) in [
            ("https://example.com/a", LinkKind::Web),
            ("//example.com", LinkKind::Web),
            ("mailto:me@example.com", LinkKind::Mail),
            ("ade://session/s1", LinkKind::Session),
            ("src/main.rs:42", LinkKind::File),
            ("../notes.md", LinkKind::File),
            ("/Users/me/a.pdf", LinkKind::File),
            ("C:\\work\\a.txt", LinkKind::File),
            ("file:///tmp/a.txt", LinkKind::File),
            ("vscode://file/a", LinkKind::App),
            ("#usage", LinkKind::Anchor),
            ("javascript:alert(1)", LinkKind::Blocked),
            (" JaVa\nScRiPt:alert(1)", LinkKind::Blocked),
            ("data:text/html,<b>x</b>", LinkKind::Blocked),
            ("", LinkKind::Blocked),
        ] {
            assert_eq!(link_kind(href), kind, "{href}");
        }
    }

    #[test]
    fn a_click_opens_a_relative_path_as_written_for_the_host_to_resolve_in_the_sessions_folder() {
        assert_eq!(click_target("src/main.rs:42").as_deref(), Some("src/main.rs:42"));
        assert_eq!(click_target("//example.com/x").as_deref(), Some("https://example.com/x"));
        assert_eq!(click_target("ade://session/s1").as_deref(), Some("ade://session/s1"));
        assert_eq!((click_target("javascript:alert(1)"), click_target("#usage")), (None, None));
    }

    #[test]
    fn only_a_page_of_the_computer_itself_has_a_port_to_forward() {
        let ports = [
            "http://localhost:5173/a",
            "https://127.0.0.1",
            "http://[::1]:80?x",
            "HTTP://LOCALHOST/",
            "http://localhost.evil.test:1/",
            "http://me@localhost:3/",
            "ftp://localhost",
            "http://localhost:0",
        ]
        .map(loopback_port);
        assert_eq!(ports, [Some(5173), Some(443), Some(80), Some(80), None, None, None, None]);
    }

    #[test]
    fn links_in_plain_command_replies_keep_paired_parentheses_and_leave_trailing_punctuation_outside() {
        let text = "read (https://a.test/p_(q)).\n<http://b.test/path?x=3>, javascript:foo file:///tmp/a https://.";
        assert_eq!(panel_links(text), [(6, "https://a.test/p_(q)"), (text.find("http:").unwrap(), "http://b.test/path?x=3")]);
    }
}
