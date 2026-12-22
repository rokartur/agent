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

/// Makes `agent://` links start `exe` with `args` and the link after them, for this Windows user; macOS reads the scheme
/// from Info.plist. An ADE that already runs gets the link from that start (`instance::hand_off`).
#[cfg(windows)]
pub fn register(exe: &std::path::Path, args: &[String]) -> Result<(), String> {
    register_scheme("agent", exe, args)
}

#[cfg(windows)]
fn register_scheme(name: &str, exe: &std::path::Path, args: &[String]) -> Result<(), String> {
    let args: String = args.iter().map(|arg| format!("{arg} ")).collect();
    let written = windows_registry::CURRENT_USER.create(format!(r"Software\Classes\{name}")).and_then(|scheme| {
        scheme.set_string("", "URL:Agent")?;
        scheme.set_string("URL Protocol", "")?;
        scheme.create(r"shell\open\command")?.set_string("", format!("\"{}\" {args}\"%1\"", exe.display()))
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

    #[cfg(windows)]
    #[test]
    fn windows_starts_the_app_with_the_link_and_follows_it_when_it_moves() {
        use windows_registry::CURRENT_USER;
        // A scheme of the test's own: the user's agent:// links stay as they are.
        let name = format!("agent-test-{}", std::process::id());
        let key = format!(r"Software\Classes\{name}");
        let command = || CURRENT_USER.open(format!(r"{key}\shell\open\command")).unwrap().get_string("").unwrap();
        super::register_scheme(&name, std::path::Path::new(r"C:\Program Files\ADE\ade-tauri.exe"), &[]).unwrap();
        assert_eq!(command(), r#""C:\Program Files\ADE\ade-tauri.exe" "%1""#);
        assert_eq!(CURRENT_USER.open(&key).unwrap().get_string("URL Protocol").unwrap(), "", "what makes the class a scheme");
        super::register_scheme(&name, std::path::Path::new(r"D:\ADE\ade-tauri.exe"), &["--remote-debugging-port=9333".into()]).unwrap();
        assert_eq!(command(), r#""D:\ADE\ade-tauri.exe" --remote-debugging-port=9333 "%1""#);
        CURRENT_USER.remove_tree(&key).unwrap();
    }
}
