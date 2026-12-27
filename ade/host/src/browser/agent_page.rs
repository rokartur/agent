//! The pages the CLI's Page tool serves, `http://<ip>:<port>/<token>/<number>` (cli/src/tools/page.rs). Whoever has
//! the token can load the session's pages and answer them, so the browser never keeps such an address and never
//! repeats its token: not among the recent pages, not in a picked element's note and not with a capture.

use crate::shell::Url;

/// What stands for a token the browser does not repeat.
pub const HIDDEN: &str = "…";

/// The token in `url` when `url` is under a Page server's token: an http address whose path starts with 32 hex
/// digits and either goes on with a page number, as every page does, or sits on a server named by its IP address or
/// as localhost, as the CLI's servers are.
pub fn token(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let mut segments = url.path_segments()?;
    let token = segments.next().filter(|segment| segment.len() == 32 && segment.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
    let numbered = segments.next().is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    (numbered || named_locally(&url)).then(|| token.to_string())
}

/// Whether `url` is under a Page server's token.
pub fn is_agent_page(url: &str) -> bool {
    token(url).is_some()
}

/// `url` with a Page server's token hidden; any other address as it is.
pub fn without_token(url: &str) -> String {
    match token(url) {
        Some(token) => url.replace(&token, HIDDEN),
        None => url.to_string(),
    }
}

/// A server named by an IP address, or as localhost.
fn named_locally(url: &Url) -> bool {
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<std::net::IpAddr>().is_ok() || host == "localhost" || host.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_page_servers_addresses_are_known_by_their_token() {
        for url in [
            format!("http://127.0.0.1:41000/{TOKEN}/1"),
            format!("http://100.64.0.2:41000/{TOKEN}/12?x=1#top"),
            format!("http://[fd7a:115c:a1e0::1]:41000/{TOKEN}/2"),
            format!("http://localhost:41000/{TOKEN}/3"),
            format!("https://studio.tail1234.ts.net:41000/{TOKEN}/4"),
            format!("http://127.0.0.1:41000/{TOKEN}"),
            format!("http://127.0.0.1:41000/{TOKEN}/"),
        ] {
            assert_eq!(token(&url).as_deref(), Some(TOKEN), "{url}");
            assert!(is_agent_page(&url), "{url}");
        }
        for url in [
            format!("https://gist.github.com/{TOKEN}"),
            format!("https://example.com/{TOKEN}/notes"),
            format!("http://127.0.0.1:41000/{}/1", &TOKEN[1..]),
            format!("http://127.0.0.1:41000/x{TOKEN}/1"),
            format!("file:///tmp/{TOKEN}/1"),
            "http://127.0.0.1:3000/".into(),
            "not an address".into(),
        ] {
            assert_eq!(token(&url), None, "{url}");
        }
    }

    #[test]
    fn the_token_is_hidden_and_any_other_address_kept() {
        assert_eq!(without_token(&format!("http://127.0.0.1:41000/{TOKEN}/1")), "http://127.0.0.1:41000/…/1");
        assert_eq!(without_token(&format!("http://[::1]:41000/{TOKEN}/2?from={TOKEN}")), "http://[::1]:41000/…/2?from=…");
        assert_eq!(without_token("https://example.com/a?b=c"), "https://example.com/a?b=c");
        assert_eq!(without_token("file:///Users/me/site/index.html"), "file:///Users/me/site/index.html");
    }
}
