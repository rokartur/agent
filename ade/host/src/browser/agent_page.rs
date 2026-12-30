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
