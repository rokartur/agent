//! The policy an MCP App's document is served with. ade/web/src/mcp-app.ts puts the same policy in the document as a
//! meta tag; the header repeats it with what a meta tag cannot carry, the sandbox and the one page that may frame the
//! document. The origins the app declares are filtered again here with the same rules, so the header never allows
//! more than the document's own policy.

use serde::Deserialize;

const MAX_DOMAINS: usize = 32;
const MAX_DOMAIN_LENGTH: usize = 256;
/// Names that reach this computer or its networks rather than the internet.
const PRIVATE_SUFFIXES: [&str; 7] = [".localhost", ".local", ".internal", ".lan", ".home.arpa", ".ts.net", ".intranet"];

/// The origins an app declares in `_meta.ui.csp`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct McpAppCsp {
    pub connect_domains: Vec<String>,
    pub resource_domains: Vec<String>,
    pub frame_domains: Vec<String>,
    pub base_uri_domains: Vec<String>,
}

impl McpAppCsp {
    /// Only public origins without paths, at most 32 of each kind.
    pub fn filtered(&self) -> McpAppCsp {
        let keep = |domains: &[String]| domains.iter().filter(|domain| public_origin(domain)).take(MAX_DOMAINS).cloned().collect();
        McpAppCsp {
            connect_domains: keep(&self.connect_domains),
            resource_domains: keep(&self.resource_domains),
            frame_domains: keep(&self.frame_domains),
            base_uri_domains: keep(&self.base_uri_domains),
        }
    }
}

/// `scheme://host[:port]` or `scheme://*.host[:port]` for http, https, ws and wss, as T3 Code's pattern has it, and
/// only for a host on the internet: two labels at least, not an address, not a private name.
fn public_origin(domain: &str) -> bool {
    if domain.len() > MAX_DOMAIN_LENGTH {
        return false;
    }
    let domain = domain.to_ascii_lowercase();
    let Some((scheme, rest)) = domain.split_once("://") else { return false };
    if !matches!(scheme, "http" | "https" | "ws" | "wss") {
        return false;
    }
    let rest = rest.strip_prefix("*.").unwrap_or(rest);
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    if port.is_some_and(|port| port.is_empty() || port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit())) {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    let plain = |label: &&str| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if labels.len() < 2 || !labels.iter().all(plain) {
        return false;
    }
    if labels.iter().all(|label| label.bytes().all(|byte| byte.is_ascii_digit())) {
        return false;
    }
    let dotted = format!(".{host}");
    !PRIVATE_SUFFIXES.iter().any(|suffix| dotted.ends_with(suffix))
}

/// The document's own policy, as `mcpAppContentSecurityPolicy` builds it: every undeclared origin is blocked, the
/// document's own included.
pub fn content_policy(csp: &McpAppCsp) -> String {
    let resources = csp.resource_domains.join(" ");
    let list = |domains: &[String], fallback: &str| if domains.is_empty() { fallback.to_string() } else { domains.join(" ") };
    let with = |directive: &str| directive.trim_end().to_string();
    [
        "default-src 'none'".to_string(),
        with(&format!("script-src 'unsafe-inline' {resources}")),
        with(&format!("style-src 'unsafe-inline' {resources}")),
        with(&format!("img-src data: blob: {resources}")),
        with(&format!("font-src data: {resources}")),
        with(&format!("media-src data: blob: {resources}")),
        format!("connect-src {}", list(&csp.connect_domains, "'none'")),
        with(&format!("frame-src blob: {}", csp.frame_domains.join(" "))),
        "object-src 'none'".to_string(),
        format!("base-uri {}", list(&csp.base_uri_domains, "'none'")),
        "form-action 'none'".to_string(),
    ]
    .join("; ")
}

/// The header: the frame's sandbox, the document's policy and the app's page as the only one that may frame it.
/// `ancestor` is an origin, `scheme://host[:port]`; anything else is refused.
pub fn policy(csp: Option<&McpAppCsp>, ancestor: &str) -> Result<String, String> {
    let Some((scheme, host)) = ancestor.split_once("://") else { return Err("This page cannot show an app.".into()) };
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']');
    if !matches!(scheme, "http" | "https") || host.is_empty() || !host.bytes().all(plain) {
        return Err("This page cannot show an app.".into());
    }
    let csp = csp.map(McpAppCsp::filtered).unwrap_or_default();
    Ok(format!("sandbox allow-scripts allow-forms; {}; frame-ancestors {ancestor}", content_policy(&csp)))
}
