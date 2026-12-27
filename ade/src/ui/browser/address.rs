//! What the address bar opens: a page, a file on this computer, or a search (`browser-address.ts`, after T3 Code's
//! resolveAddressBarInput; license in web/public/licenses/t3-code-MIT.txt).

use std::fmt;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use url::Url;

/// A web page, or a file of this computer: an absolute path, `~/…` or a `file:` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    Web(String),
    File(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
    Brave,
    Kagi,
    Ecosia,
    Custom,
}

impl Engine {
    /// In the order Settings lists them.
    pub const ALL: [Engine; 7] = [Engine::DuckDuckGo, Engine::Google, Engine::Bing, Engine::Brave, Engine::Kagi, Engine::Ecosia, Engine::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "duckduckgo",
            Engine::Google => "google",
            Engine::Bing => "bing",
            Engine::Brave => "brave",
            Engine::Kagi => "kagi",
            Engine::Ecosia => "ecosia",
            Engine::Custom => "custom",
        }
    }

    pub fn of(id: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|engine| engine.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Google => "Google",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave Search",
            Engine::Kagi => "Kagi",
            Engine::Ecosia => "Ecosia",
            Engine::Custom => "Custom",
        }
    }

    fn template(self) -> &'static str {
        match self {
            Engine::DuckDuckGo | Engine::Custom => "https://duckduckgo.com/?q=%s",
            Engine::Google => "https://www.google.com/search?q=%s",
            Engine::Bing => "https://www.bing.com/search?q=%s",
            Engine::Brave => "https://search.brave.com/search?q=%s",
            Engine::Kagi => "https://kagi.com/search?q=%s",
            Engine::Ecosia => "https://www.ecosia.org/search?q=%s",
        }
    }
}

/// An address the tab cannot open. The message never repeats what was typed, which may hold a password or a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    Parse,
    Protocol(Option<String>),
}

impl fmt::Display for AddressError {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AddressError::Empty => to.write_str("Type an address or a search."),
            AddressError::Parse => to.write_str("This is not a web address."),
            AddressError::Protocol(protocol) => write!(to, "The browser opens http and https pages and files on this computer, not {} links.", protocol.as_deref().unwrap_or("this")),
        }
    }
}

const KNOWN_NON_WEB: [&str; 14] = ["about:", "blob:", "chrome:", "data:", "file:", "ftp:", "javascript:", "mailto:", "sms:", "ssh:", "tel:", "view-source:", "ws:", "wss:"];

/// `encodeURIComponent`.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

fn encode(text: &str) -> String {
    utf8_percent_encode(text, COMPONENT).to_string()
}

fn fill(template: &str, query: &str) -> String {
    template.replace("%s", &encode(query))
}

/// The scheme something starts with, with its colon, in small letters.
fn protocol_of(raw: &str) -> Option<String> {
    let (scheme, _) = raw.split_once(':')?;
    let known = scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    known.then(|| format!("{}:", scheme.to_ascii_lowercase()))
}

/// `scheme://`, or `http:/` with a slash forgotten.
fn has_authority(text: &str) -> bool {
    let Some(protocol) = protocol_of(text) else { return false };
    let rest = &text[protocol.len()..];
    rest.starts_with("//") || (rest.starts_with('/') && (protocol == "http:" || protocol == "https:"))
}

/// `host:1234`, then the end or a path, query or fragment.
fn is_host_and_port(text: &str) -> bool {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let Some((host, port)) = text[..end].split_once(':') else { return false };
    !host.is_empty() && !host.contains('@') && !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_localhost(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let Some(front) = host.strip_suffix("localhost") else { return false };
    let label = |label: &str| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    front.is_empty() || front.strip_suffix('.').is_some_and(|front| front.split('.').all(label))
}

/// Four numbers of up to three digits, whatever their size.
fn is_dotted(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|part| (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A name of this computer or an IP address.
fn is_address_host(host: &str) -> bool {
    let bracketed = host.strip_prefix('[').and_then(|host| host.strip_suffix(']'));
    is_localhost(host) || is_dotted(host) || bracketed.is_some_and(|inside| !inside.is_empty() && inside.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.'))
}

fn starts_on_loopback(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "[::]"].iter().any(|name| lower.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/'])))
}

fn is_loopback(host: &str) -> bool {
    let name = host.to_ascii_lowercase();
    let name = name.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    if name == "localhost" || name.ends_with(".localhost") || matches!(name, "::1" | "0.0.0.0" | "::") {
        return true;
    }
    name.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.octets()[0] == 127)
}

/// A custom search address: http or https with `%s` where the query goes, never in the host or the sign-in.
pub fn is_search_template(template: &str) -> bool {
    let authority = |query: &str| {
        Url::parse(&fill(template, query)).ok().map(|url| (url.scheme().to_string(), url.username().to_string(), url.password().map(str::to_string), url.host_str().map(str::to_string), url.port()))
    };
    let (Some(one), Some(other)) = (authority("a"), authority("b")) else { return false };
    template.contains("%s") && (one.0 == "http" || one.0 == "https") && one == other
}

/// Where a query goes for the engine. A custom address nothing can be searched with falls back to DuckDuckGo.
pub fn search_template(engine: Engine, custom: &str) -> String {
    let custom = custom.trim();
    if engine == Engine::Custom && is_search_template(custom) { custom.into() } else { engine.template().into() }
}

/// An http or https address from what was typed: http for the names of this computer, https for the rest.
pub fn web_address(raw: &str) -> Result<String, AddressError> {
    let typed = raw.trim();
    if typed.is_empty() {
        return Err(AddressError::Empty);
    }
    let explicit = protocol_of(typed);
    if let Some(protocol) = explicit.as_ref().filter(|protocol| KNOWN_NON_WEB.contains(&protocol.as_str())) {
        return Err(AddressError::Protocol(Some(protocol.clone())));
    }
    let http = starts_on_loopback(typed);
    let web = matches!(explicit.as_deref(), Some("http:" | "https:"));
    let schemed = has_authority(typed) || (web && !is_host_and_port(typed));
    let candidate = if schemed { typed.to_string() } else { format!("{}://{typed}", if http { "http" } else { "https" }) };
    let parsed = Url::parse(&candidate).map_err(|_| AddressError::Parse)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AddressError::Protocol(Some(format!("{}:", parsed.scheme()))));
    }
    // Every *.localhost name stays on this computer (RFC 6761); read again, so that an explicit :443 is a port of http.
    if !schemed && !http && parsed.host_str().is_some_and(is_loopback) {
        return Url::parse(&format!("http://{typed}")).map(Into::into).map_err(|_| AddressError::Parse);
    }
    Ok(parsed.into())
}

/// `C:\…` or `C:/…`.
fn is_drive_path(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

fn file_address(typed: &str) -> Result<Option<Address>, AddressError> {
    let plain = typed.starts_with("~/") || typed.starts_with("~\\") || is_drive_path(typed) || (typed.starts_with('/') && !typed.starts_with("//"));
    if plain {
        return Ok(Some(Address::File(typed.into())));
    }
    if protocol_of(typed).as_deref() != Some("file:") {
        return Ok(None);
    }
    let url = Url::parse(typed).map_err(|_| AddressError::Parse)?;
    // A file address with a host names another computer's share.
    if url.host_str().is_some_and(|host| !host.is_empty() && host != "localhost") {
        return Err(AddressError::Protocol(Some("file:".into())));
    }
    let path = percent_decode_str(url.path()).decode_utf8().map_err(|_| AddressError::Parse)?;
    // `file:///C:/site/a.html` names `C:/site/a.html`.
    let path = path.strip_prefix('/').filter(|path| is_drive_path(path)).map_or(path.to_string(), str::to_string);
    Ok(Some(Address::File(path)))
}

/// What `input` opens: a page, a file, or a search with `template`.
pub fn resolve(input: &str, template: &str) -> Result<Address, AddressError> {
    let typed = input.trim();
    if typed.is_empty() {
        return Err(AddressError::Empty);
    }
    if let Some(file) = file_address(typed)? {
        return Ok(file);
    }
    let search = || Ok(Address::Web(fill(template, typed)));
    if has_authority(typed) {
        return web_address(typed).map(Address::Web);
    }
    let relative = typed.strip_prefix("//").filter(|rest| rest.starts_with(|c: char| !matches!(c, '/' | '?' | '#' | '\\') && !c.is_whitespace()));
    let address = relative.unwrap_or(typed);
    if address.contains(char::is_whitespace) {
        // Text with spaces is a search unless it starts with a name of this computer, or an IP address and a port, then
        // a path, query or fragment: "10.0.0.0/8 vs 172.16.0.0/12" and "16:9/4:3 ratio" are text.
        if let Some(end) = address.find(['/', '?', '#']) {
            let start = &address[..end];
            let split = if start.starts_with('[') { start.find("]:").map(|at| at + 1) } else { start.find(':') };
            let (host, port) = split.map_or((start, None), |at| (&start[..at], Some(&start[at + 1..])));
            let ported = port.is_some_and(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
            let known = if port.is_none() { is_localhost(host) } else { ported && is_address_host(host) };
            if known && let Ok(url) = web_address(typed) {
                return Ok(Address::Web(url));
            }
        }
        return search();
    }
    // A scheme somebody wrote is refused before the text is read as an address with a sign-in: mailto:me@example.com.
    if let Some(protocol) = protocol_of(typed) {
        let known = KNOWN_NON_WEB.contains(&protocol.as_str());
        if known || !is_host_and_port(typed) {
            if protocol == "http:" || protocol == "https:" {
                return web_address(typed).map(Address::Web);
            }
            // An unknown one, as in "std::vector" or "re:invent", is text.
            return if known { Err(AddressError::Protocol(Some(protocol))) } else { search() };
        }
    }
    let authority = address.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.split_once('@').map_or(authority, |(_, host)| host);
    let host = authority.rsplit_once(':').filter(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())).map_or(authority, |(host, _)| host);
    let dotted = {
        let parts: Vec<&str> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
        parts.len() > 1 && parts.iter().all(|part| !part.is_empty())
    };
    if (host.len() < authority.len() || is_address_host(host) || dotted)
        && let Ok(url) = web_address(typed)
    {
        return Ok(Address::Web(url));
    }
    search()
}

/// The address bar's text for an address: a file by its `file:` address.
pub fn shown(address: &Address) -> String {
    let encoded = |path: &str| path.split(['/']).map(encode).collect::<Vec<_>>().join("/");
    match address {
        Address::Web(url) => url.clone(),
        Address::File(path) if is_drive_path(path) => format!("file:///{}{}", &path[..2], encoded(&path[2..].replace('\\', "/"))),
        Address::File(path) => format!("file://{}", encoded(path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default(input: &str) -> Result<Address, AddressError> {
        resolve(input, Engine::DuckDuckGo.template())
    }

    fn opens(input: &str, url: &str) {
        assert_eq!(default(input), Ok(Address::Web(url.into())), "{input}");
    }

    fn searches(input: &str) {
        opens(input, &format!("https://duckduckgo.com/?q={}", encode(input)));
    }

    #[test]
    fn what_users_type_as_an_address_opens() {
        for (input, url) in [
            ("localhost:3000/?next=https://example.com", "http://localhost:3000/?next=https://example.com"),
            ("//127.0.0.1:44605/health", "http://127.0.0.1:44605/health"),
            ("//example.com/docs", "https://example.com/docs"),
            ("localhost:5173", "http://localhost:5173/"),
            ("127.0.0.1:3000/path", "http://127.0.0.1:3000/path"),
            ("my-box.tailnet.ts.net", "https://my-box.tailnet.ts.net/"),
            ("cnn.com", "https://cnn.com/"),
            ("devbox:8080", "https://devbox:8080/"),
            (" https://example.com/a b ", "https://example.com/a%20b"),
            ("localhost:3000?q=a b", "http://localhost:3000/?q=a%20b"),
            ("127.0.0.1:3000#a b", "http://127.0.0.1:3000/#a%20b"),
            ("example.com:8080", "https://example.com:8080/"),
            ("[::1]:3000", "http://[::1]:3000/"),
            ("app.localhost:5173", "http://app.localhost:5173/"),
            ("app.localhost:5173/hello world", "http://app.localhost:5173/hello%20world"),
            ("api.dev.localhost:3000#my section", "http://api.dev.localhost:3000/#my%20section"),
            ("app.localhost/hello world", "http://app.localhost/hello%20world"),
            ("localhost?q=a b", "http://localhost/?q=a%20b"),
            ("localhost./health", "http://localhost./health"),
            ("localhost.?debug=1", "http://localhost./?debug=1"),
            ("192.168.1.5:3000", "https://192.168.1.5:3000/"),
            ("c:8080", "https://c:8080/"),
        ] {
            opens(input, url);
        }
    }

    #[test]
    fn text_that_is_no_address_is_searched_for() {
        for input in [
            "localhost:3000 is not responding",
            "-a.localhost:3000/hello world",
            "10.0.0.0/8 vs 172.16.0.0/12",
            "16:9/4:3 ratio",
            "weather",
            "//eslint-disable-next-line",
            "how to center a div",
            "what is cnn.com",
            "what is https://example.com",
            "what is 10:30",
            "std::vector",
            "re:invent",
            "note: buy milk",
        ] {
            searches(input);
        }
    }

    #[test]
    fn a_scheme_no_page_has_is_refused_without_repeating_what_was_typed() {
        for (input, protocol) in [
            ("mailto:alice@example.com", "mailto:"),
            ("javascript:alert(1)", "javascript:"),
            ("data:text/html,<b>x</b>", "data:"),
            ("about:blank", "about:"),
            ("chrome://settings", "chrome:"),
            ("view-source:https://example.com", "view-source:"),
            ("file://server/share/page.html", "file:"),
        ] {
            let error = default(input).unwrap_err();
            assert_eq!(error, AddressError::Protocol(Some(protocol.into())), "{input}");
            assert!(!error.to_string().contains(input));
        }
        assert_eq!(default("   "), Err(AddressError::Empty));
        let error = web_address("https://user:password@example.com:bad/path?access_token=secret#fragment").unwrap_err();
        assert_eq!((error.clone(), error.to_string().as_str()), (AddressError::Parse, "This is not a web address."));
    }

    #[test]
    fn a_file_opens_by_its_path_or_its_address() {
        for (input, path) in [
            ("/Users/me/site/index.html", "/Users/me/site/index.html"),
            (" /Users/me/My Site/a b.html ", "/Users/me/My Site/a b.html"),
            ("~/site/index.html", "~/site/index.html"),
            ("file:///Users/me/My%20Site/z%C5%82o%C5%BC.html", "/Users/me/My Site/złoż.html"),
            ("file://localhost/tmp/a.html", "/tmp/a.html"),
            ("C:\\Users\\me\\My Site\\a.html", "C:\\Users\\me\\My Site\\a.html"),
            ("d:/site/a.html", "d:/site/a.html"),
            ("~\\site\\a.html", "~\\site\\a.html"),
            ("file:///C:/Users/me/My%20Site/a.html", "C:/Users/me/My Site/a.html"),
        ] {
            assert_eq!(default(input), Ok(Address::File(path.into())), "{input}");
        }
        assert_eq!(shown(&Address::File("/Users/me/My Site/a.html".into())), "file:///Users/me/My%20Site/a.html");
        for path in ["C:\\Users\\me\\My Site\\a.html", "C:/Users/me/My Site/a.html"] {
            assert_eq!(shown(&Address::File(path.into())), "file:///C:/Users/me/My%20Site/a.html");
        }
        assert_eq!(shown(&Address::Web("https://example.com/".into())), "https://example.com/");
    }

    #[test]
    fn a_search_goes_to_the_chosen_engine() {
        let google = search_template(Engine::Google, "");
        assert_eq!(resolve("how to center a div", &google), Ok(Address::Web("https://www.google.com/search?q=how%20to%20center%20a%20div".into())));
        assert_eq!(resolve("cnn.com", &google), Ok(Address::Web("https://cnn.com/".into())));
        assert_eq!(resolve("a&b", "https://search.example/?q=%s&lang=en"), Ok(Address::Web("https://search.example/?q=a%26b&lang=en".into())));
        assert_eq!(search_template(Engine::Custom, " https://search.example/?q=%s "), "https://search.example/?q=%s");
        for custom in ["https://search.example/?q=", "javascript:alert('%s')", "https://%s.example.com/", "https://%s@search.example/?q=%s"] {
            assert!(!is_search_template(custom), "{custom}");
            assert_eq!(search_template(Engine::Custom, custom), "https://duckduckgo.com/?q=%s");
        }
        assert_eq!(search_template(Engine::Kagi, ""), "https://kagi.com/search?q=%s");
    }

    #[test]
    fn a_name_of_this_computer_opens_without_encryption() {
        for (input, url) in [
            ("127.0.0.2:3000/path", "http://127.0.0.2:3000/path"),
            ("127.0.0.2.example.com:3000", "https://127.0.0.2.example.com:3000/"),
            ("app.localhost:5173", "http://app.localhost:5173/"),
            ("0.0.0.0?debug=1", "http://0.0.0.0/?debug=1"),
        ] {
            assert_eq!(web_address(input).as_deref(), Ok(url), "{input}");
        }
    }
}
