//! Links in a reply, `transcript-links.ts`: what a click opens and what a link's menu offers. The window opens a web or
//! mail link in the browser and a session link in itself; a path resolves against the session's folder, where a document
//! opens in its app and any other file only shows in Finder. A script or data link opens nothing.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Web,
    Mail,
    Session,
    File,
    App,
    Anchor,
    Blocked,
}

/// What a link points at. Control characters and spaces a parser would drop count for nothing, so `java\nscript:` is a
/// script link too.
pub fn kind(href: &str) -> Kind {
    let compact: String = href.chars().filter(|char| !char.is_ascii_whitespace() && !char.is_control()).collect::<String>().to_lowercase();
    if compact.is_empty() {
        return Kind::Blocked;
    }
    if compact.starts_with('#') {
        return Kind::Anchor;
    }
    let scheme = compact.split_once(':').filter(|(scheme, _)| {
        scheme.starts_with(|char: char| char.is_ascii_alphabetic()) && scheme.chars().all(|char| char.is_ascii_alphanumeric() || "+.-".contains(char))
    });
    match scheme {
        // A drive letter is a Windows path, not a scheme.
        Some((drive, rest)) if drive.len() == 1 && rest.starts_with(['/', '\\']) => Kind::File,
        Some(("javascript" | "vbscript" | "data" | "blob", _)) => Kind::Blocked,
        Some(("http" | "https", _)) => Kind::Web,
        Some(("mailto", _)) => Kind::Mail,
        Some(("file", _)) => Kind::File,
        Some(("ade", rest)) if rest.starts_with("//session/") => Kind::Session,
        Some(_) => Kind::App,
        None if compact.starts_with("//") => Kind::Web,
        None => Kind::File,
    }
}

/// What a click on `href` opens, or None. An anchor stays in the reply.
pub fn target(href: &str) -> Option<String> {
    let trimmed = href.trim();
    match kind(href) {
        Kind::Blocked | Kind::Anchor => None,
        Kind::Web if trimmed.starts_with("//") => Some(format!("https:{trimmed}")),
        _ => Some(trimmed.into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenInBrowser,
    OpenExternal,
    Copy,
}

/// The menu of a link, which only a web link has; the integrated browser is in it only when the window has one.
pub fn menu(href: &str, integrated: bool) -> &'static [(Action, &'static str)] {
    const ITEMS: &[(Action, &str)] = &[(Action::OpenInBrowser, "Open in integrated browser"), (Action::OpenExternal, "Open in system browser"), (Action::Copy, "Copy Link")];
    match kind(href) {
        Kind::Web => &ITEMS[usize::from(!integrated)..],
        _ => &[],
    }
}

/// The web addresses in a command's plain output, each with where it starts, ended as the terminal ends them: without
/// the punctuation after it, but with a parenthesis that has its pair in it.
pub fn in_text(text: &str) -> Vec<(usize, &str)> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("http").map(|at| from + at) {
        let raw = &text[at..];
        let raw = &raw[..raw.find(|char: char| char.is_whitespace() || "<>\"'`".contains(char)).unwrap_or(raw.len())];
        let Some(rest) = raw.strip_prefix("https://").or_else(|| raw.strip_prefix("http://")).filter(|rest| !rest.is_empty()) else {
            from = at + 4;
            continue;
        };
        let mut closing = raw.matches(')').count() as isize - raw.matches('(').count() as isize;
        let url = raw.trim_end_matches(|char: char| {
            let unpaired = char == ')' && closing > 0;
            closing -= isize::from(unpaired);
            unpaired || ".,;:!?".contains(char)
        });
        let host = url[(raw.len() - rest.len()).min(url.len())..].split(['/', '?', '#']).next().unwrap_or_default();
        if host.contains(|char: char| char.is_alphanumeric()) {
            links.push((at, url));
        }
        from = at + raw.len();
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_or_data_link_is_blocked_and_the_rest_have_their_kinds() {
        for (href, of) in [
            ("https://example.com/a", Kind::Web),
            ("//example.com", Kind::Web),
            ("mailto:me@example.com", Kind::Mail),
            ("ade://session/s1", Kind::Session),
            ("src/main.rs:42", Kind::File),
            ("../notes.md", Kind::File),
            ("/Users/me/a.pdf", Kind::File),
            ("C:\\work\\a.txt", Kind::File),
            ("file:///tmp/a.txt", Kind::File),
            ("vscode://file/a", Kind::App),
            ("#usage", Kind::Anchor),
            ("javascript:alert(1)", Kind::Blocked),
            (" JaVa\nScRiPt:alert(1)", Kind::Blocked),
            ("data:text/html,<b>x</b>", Kind::Blocked),
            ("", Kind::Blocked),
        ] {
            assert_eq!(kind(href), of, "{href}");
        }
    }

    #[test]
    fn a_click_opens_a_relative_path_as_written() {
        assert_eq!(target("src/main.rs:42").as_deref(), Some("src/main.rs:42"));
        assert_eq!(target("//example.com/x").as_deref(), Some("https://example.com/x"));
        assert_eq!(target("ade://session/s1").as_deref(), Some("ade://session/s1"));
        assert_eq!(target("javascript:alert(1)"), None);
        assert_eq!(target("#usage"), None);
    }

    #[test]
    fn only_a_web_link_has_the_menu() {
        let labels = |href, integrated| menu(href, integrated).iter().map(|(_, label)| *label).collect::<Vec<_>>();
        assert_eq!(labels("https://example.com", true), ["Open in integrated browser", "Open in system browser", "Copy Link"]);
        assert_eq!(labels("https://example.com", false), ["Open in system browser", "Copy Link"]);
        for href in ["javascript:alert(1)", "mailto:me@example.com", "src/a.ts"] {
            assert!(menu(href, true).is_empty(), "{href}");
        }
    }

    #[test]
    fn links_in_output_keep_paired_parentheses_and_leave_punctuation_outside() {
        let text = "read (https://a.test/p_(q)).\n<http://b.test/path?x=3>, javascript:foo file:///tmp/a https://.";
        assert_eq!(in_text(text), [(6, "https://a.test/p_(q)"), (text.find("http:").unwrap(), "http://b.test/path?x=3")]);
    }
}
