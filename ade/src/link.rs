//! Prompt links: `agent://new?prompt=<text>` opens a new session with `<text>` as its draft. A link only ever fills a
//! draft; it never sends, since any web page can open one.

/// The draft an `agent://new` link carries; `None` for any other link.
pub fn draft(url: &str) -> Option<String> {
    let rest = url.strip_prefix("agent://new")?;
    let query = match rest.strip_prefix('/').unwrap_or(rest) {
        "" => "",
        rest => rest.strip_prefix('?')?,
    };
    let prompt = query.split('&').find_map(|pair| pair.strip_prefix("prompt=")).unwrap_or_default();
    Some(decode(prompt))
}

/// Makes `agent://` links start `exe` with the link as its argument, for this Windows user; macOS reads the scheme from
/// Info.plist.
// shortcut: a link starts a second window when ADE runs already; pass it to the first over ade.sock if that bothers.
#[cfg(windows)]
pub fn register(exe: &std::path::Path) -> Result<(), String> {
    let classes = windows_registry::CURRENT_USER;
    let written = classes.create(r"Software\Classes\agent").and_then(|scheme| {
        scheme.set_string("", "URL:Agent")?;
        scheme.set_string("URL Protocol", "")?;
        scheme.create(r"shell\open\command")?.set_string("", format!("\"{}\" \"%1\"", exe.display()))
    });
    written.map_err(|error| format!("Cannot register agent:// links: {error}"))
}

/// Percent-decoding with `+` as a space, as a browser's URLSearchParams writes a query.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::draft;

    #[test]
    fn a_new_link_carries_its_decoded_prompt() {
        assert_eq!(draft("agent://new?prompt=hi").as_deref(), Some("hi"));
        assert_eq!(draft("agent://new/?prompt=fix+the%20build%0Anow&from=web").as_deref(), Some("fix the build\nnow"));
        assert_eq!(draft("agent://new?prompt=za%C5%BC%C3%B3%C5%82%C4%87%2B100%").as_deref(), Some("zażółć+100%"));
        assert_eq!(draft("agent://new").as_deref(), Some(""));
        assert_eq!(draft("agent://newer?prompt=hi"), None);
        assert_eq!(draft("agent://settings?prompt=hi"), None);
    }
}
