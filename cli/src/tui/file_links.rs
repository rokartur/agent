//! Clickable OSC 8 `file://` hyperlinks in the transcript, with URI encoding, SSH/multiplexer hostname
//! policy, and file-type routing (editor vs desktop default app vs file manager reveal).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileLinkMode {
    /// Local terminal: emit `file:///...`.
    Direct,
    /// Forwarded over SSH or a multiplexer: emit `file://<host>/...`.
    WithHost(String),
    /// Legacy or unsupported terminal (e.g. legacy Windows conhost, TERM=dumb): omit OSC 8 file links.
    Suppress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileRoute {
    Editor { path: PathBuf, line: Option<u32> },
    Desktop(PathBuf),
    Reveal(PathBuf),
}

/// Whether `url` is safe to emit in an OSC 8 sequence (`http://`, `https://`, or a validated `file://` without controls/spaces).
pub fn is_osc8_url(url: &str) -> bool {
    if crate::api::oauth::is_web_link(url) {
        return true;
    }
    url.starts_with("file://") && !url.chars().any(|c| c.is_control() || c.is_whitespace()) && validate_file_uri_for_os(url, cfg!(windows)).is_ok()
}

/// Decides whether to emit direct `file:///`, `file://<host>/`, or suppress `file://` links for this terminal.
pub fn link_mode(env: impl Fn(&str) -> Option<String>, is_windows: bool, hostname: Option<&str>) -> FileLinkMode {
    if env("TERM").is_some_and(|t| t == "dumb") {
        return FileLinkMode::Suppress;
    }
    if is_windows && env("WT_SESSION").is_none() && env("WEZTERM_EXECUTABLE").is_none() && env("TERM_PROGRAM").is_none() {
        return FileLinkMode::Suppress;
    }
    let forwarded = env("SSH_CONNECTION").is_some() || env("SSH_TTY").is_some() || env("TMUX").is_some() || env("STY").is_some();
    if forwarded {
        if let Some(host) = hostname.filter(|h| !h.is_empty() && !h.chars().any(|c| c.is_control() || c.is_whitespace())) {
            return FileLinkMode::WithHost(host.to_string());
        }
        return FileLinkMode::Suppress;
    }
    FileLinkMode::Direct
}

/// Formats a local Unix, Windows drive (`C:\...`), or UNC (`\\server\share\...`) path as a percent-encoded `file://` URI.
/// Returns `None` when the target path is unsafe (e.g. Windows reserved device names, NTFS ADS, or UNC `IPC$` shares).
pub fn path_to_file_uri(raw_path: &str, line: Option<u32>, host: Option<&str>) -> Option<String> {
    path_to_file_uri_for_os(raw_path, line, host, cfg!(windows))
}

fn path_to_file_uri_for_os(raw_path: &str, line: Option<u32>, host: Option<&str>, is_windows: bool) -> Option<String> {
    validate_raw_path_for_os(raw_path, is_windows).ok()?;
    let mut uri = String::from("file://");
    // Windows UNC path `\\server\share\...`
    if let Some(unc) = raw_path.strip_prefix("\\\\") {
        let mut parts = unc.split('\\');
        if let Some(server) = parts.next() {
            uri.push_str(server);
            for part in parts {
                uri.push('/');
                percent_encode_segment(part, &mut uri);
            }
        }
    } else if is_windows_drive_path(raw_path) {
        // Windows drive path `C:\Users\Jan Kowalski\a.rs` -> `file:///C:/Users/Jan%20Kowalski/a.rs`
        if let Some(h) = host {
            uri.push_str(h);
        }
        uri.push('/');
        uri.push(raw_path.as_bytes()[0] as char);
        uri.push(':');
        let rest = raw_path[2..].replace('\\', "/");
        for part in rest.split('/') {
            if !part.is_empty() {
                uri.push('/');
                percent_encode_segment(part, &mut uri);
            }
        }
    } else {
        // Unix path
        if let Some(h) = host {
            uri.push_str(h);
        }
        let normalized = raw_path.replace('\\', "/");
        if !normalized.starts_with('/') {
            uri.push('/');
        }
        for (i, part) in normalized.split('/').enumerate() {
            if i > 0 {
                uri.push('/');
            }
            percent_encode_segment(part, &mut uri);
        }
    }
    if let Some(n) = line {
        uri.push_str(&format!("#L{n}"));
    }
    validate_file_uri_for_os(&uri, is_windows).ok()?;
    Some(uri)
}

/// Resolves a workspace-relative or absolute path string against `cwd` without touching the filesystem.
/// Returns `None` if the resolved target is rejected by path safety validation.
pub fn resolve_to_uri(path: &str, cwd: &Path, line: Option<u32>, host: Option<&str>) -> Option<String> {
    validate_raw_path_for_os(path, cfg!(windows)).ok()?;
    let p = Path::new(path);
    let abs = if p.is_absolute() || is_windows_drive_path(path) || path.starts_with("\\\\") { path.to_string() } else { cwd.join(p).display().to_string() };
    path_to_file_uri(&abs, line, host)
}

/// Parses a `file://` URI and routes it by file type and line anchor.
pub fn route_file_link(uri: &str) -> Result<FileRoute, String> {
    route_file_link_for_os(uri, cfg!(windows))
}

fn route_file_link_for_os(uri: &str, is_windows: bool) -> Result<FileRoute, String> {
    validate_file_uri_for_os(uri, is_windows)?;
    let rest = uri.strip_prefix("file://").ok_or_else(|| format!("Not a file link: {uri}"))?;
    let (without_frag, fragment) = match rest.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (rest, None),
    };
    let line_from_frag = fragment.and_then(|f| f.strip_prefix('L').or(Some(f))).and_then(|n| n.split('-').next()).and_then(|n| n.parse::<u32>().ok());
    // Strip authority (empty for `file:///...`, or `host` for `file://host/...`).
    let path_part = if let Some(after_slash) = without_frag.strip_prefix('/') {
        format!("/{after_slash}")
    } else if let Some((_, path_after_host)) = without_frag.split_once('/') {
        format!("/{path_after_host}")
    } else {
        return Err(format!("Malformed file link: {uri}"));
    };
    let mut decoded = percent_decode(&path_part);
    // Windows drive URI `/C:/...` -> `C:/...`
    if decoded.len() >= 3 && decoded.as_bytes()[0] == b'/' && decoded.as_bytes()[1].is_ascii_alphabetic() && decoded.as_bytes()[2] == b':' {
        decoded.remove(0);
    }
    let (clean_path, line_from_colon) = split_trailing_line(&decoded);
    let line = line_from_frag.or(line_from_colon);
    let path = PathBuf::from(clean_path);

    // Any explicit line anchor always opens in the editor/reader at that line (e.g. `report.html#L12`).
    if line.is_some() {
        return Ok(FileRoute::Editor { path, line });
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if matches!(ext.as_str(), "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "7z" | "rar" | "dmg" | "pkg" | "msi" | "exe" | "deb" | "rpm" | "appimage") {
        return Ok(FileRoute::Reveal(path));
    }
    if matches!(ext.as_str(), "html" | "htm" | "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "mp4" | "mov" | "mp3" | "wav" | "webm" | "mkv" | "docx" | "xlsx" | "pptx") {
        return Ok(FileRoute::Desktop(path));
    }
    Ok(FileRoute::Editor { path, line: None })
}

fn is_windows_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_reserved_windows_device_name(component: &str) -> bool {
    let trimmed = component.trim_end_matches([' ', '.']);
    let stem = trimmed.split('.').next().unwrap_or("");
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
            | "CONIN$"
            | "CONOUT$"
    )
}

fn validate_windows_component(component: &str) -> Result<(), String> {
    if component.is_empty() {
        return Ok(());
    }
    if component.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':' | '\\' | '/')) {
        return Err(format!("Unsafe Windows path component: {component}"));
    }
    if component != "." && component != ".." && (component.ends_with('.') || component.ends_with(' ')) {
        return Err(format!("Invalid trailing dot or space in Windows path component: {component}"));
    }
    if is_reserved_windows_device_name(component) {
        return Err(format!("Reserved Windows device name: {component}"));
    }
    Ok(())
}

/// Validates a raw filesystem path before turning it into a `file://` URI.
fn validate_raw_path_for_os(raw_path: &str, is_windows: bool) -> Result<(), String> {
    if raw_path.is_empty() || raw_path.contains('\0') {
        return Err("Empty or NUL-containing path".into());
    }
    if raw_path.starts_with(r"\\.\") || raw_path.starts_with(r"\\?\") || raw_path.starts_with("//./") || raw_path.starts_with("//?/") {
        return Err(format!("Windows device namespace path rejected: {raw_path}"));
    }
    if let Some(unc) = raw_path.strip_prefix("\\\\") {
        let mut parts = unc.split(['\\', '/']);
        let server = percent_decode(parts.next().unwrap_or(""));
        let share = percent_decode(parts.next().unwrap_or(""));
        if server.is_empty() || share.is_empty() || server == "." || server == "?" {
            return Err(format!("Malformed UNC path: {raw_path}"));
        }
        validate_windows_component(&server)?;
        if share.eq_ignore_ascii_case("IPC$") {
            return Err(format!("UNC IPC$ share rejected: {raw_path}"));
        }
        validate_windows_component(&share)?;
        for part in parts.filter(|p| !p.is_empty()) {
            validate_windows_component(&percent_decode(part))?;
        }
        return Ok(());
    }
    if is_windows_drive_path(raw_path) {
        for part in raw_path[2..].split(['\\', '/']).filter(|p| !p.is_empty()) {
            validate_windows_component(&percent_decode(part))?;
        }
        return Ok(());
    }
    if is_windows {
        for part in raw_path.split(['\\', '/']).filter(|p| !p.is_empty()) {
            validate_windows_component(&percent_decode(part))?;
        }
    }
    Ok(())
}

/// Validates a `file://` URI before emitting it in OSC 8 or opening it via `route_file_link`.
fn validate_file_uri_for_os(uri: &str, is_windows: bool) -> Result<(), String> {
    let rest = uri.strip_prefix("file://").ok_or_else(|| format!("Not a file link: {uri}"))?;
    let (without_frag, _) = match rest.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (rest, None),
    };
    let (authority, path_raw) = if let Some(after_slash) = without_frag.strip_prefix('/') {
        ("", after_slash)
    } else if let Some((auth, path_after_host)) = without_frag.split_once('/') {
        (auth, path_after_host)
    } else {
        return Err(format!("Malformed file link: {uri}"));
    };

    let decoded_auth = percent_decode(authority);
    if decoded_auth.chars().any(|c| c.is_control()) {
        return Err(format!("Control character in file URI authority: {uri}"));
    }
    if !decoded_auth.is_empty() {
        if decoded_auth == "." || decoded_auth == "?" {
            return Err(format!("Windows device namespace URI rejected: {uri}"));
        }
        let first_seg = path_raw.split(['/', '\\']).find(|s| !s.is_empty()).map(percent_decode).unwrap_or_default();
        if first_seg.eq_ignore_ascii_case("IPC$") {
            return Err(format!("UNC IPC$ share URI rejected: {uri}"));
        }
        if is_windows {
            if first_seg.is_empty() {
                return Err(format!("Malformed UNC URI without share: {uri}"));
            }
            validate_windows_component(&decoded_auth)?;
        }
    }

    let raw_segments: Vec<&str> = path_raw.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let first_decoded = raw_segments.first().map(|s| percent_decode(s)).unwrap_or_default();
    let is_drive_uri = is_windows_drive_path(&first_decoded) && first_decoded.len() == 2;
    let check_windows = is_windows || is_drive_uri || (!decoded_auth.is_empty() && raw_segments.first().is_some_and(|s| percent_decode(s).eq_ignore_ascii_case("IPC$")));

    let start_idx = usize::from(is_drive_uri);
    for (idx, seg) in raw_segments.iter().enumerate().skip(start_idx) {
        let is_last = idx + 1 == raw_segments.len();
        // Allow an unencoded trailing `:line` anchor on the final segment, but never `%3A`.
        let seg_for_decode = if is_last { split_trailing_line(seg).0 } else { seg };
        let decoded = percent_decode(seg_for_decode);
        if decoded.contains('\0') || decoded.chars().any(|c| c.is_control()) {
            return Err(format!("Control character in file URI path: {uri}"));
        }
        if check_windows {
            validate_windows_component(&decoded)?;
        }
    }
    Ok(())
}

fn split_trailing_line(path: &str) -> (&str, Option<u32>) {
    if let Some((head, tail)) = path.rsplit_once(':')
        && !head.is_empty()
        && !(head.len() == 1 && head.as_bytes()[0].is_ascii_alphabetic())
        && let Ok(n) = tail.parse::<u32>()
    {
        return (head, Some(n));
    }
    (path, None)
}

fn percent_encode_segment(segment: &str, out: &mut String) {
    for &byte in segment.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_unix_windows_drive_and_unc_file_uris_with_escaping() {
        assert_eq!(path_to_file_uri_for_os("/Users/alice/my file #1.rs", Some(42), None, false).as_deref(), Some("file:///Users/alice/my%20file%20%231.rs#L42"));
        assert_eq!(path_to_file_uri_for_os("/home/jan/zażółć.txt", None, Some("devbox"), false).as_deref(), Some("file://devbox/home/jan/za%C5%BC%C3%B3%C5%82%C4%87.txt"));
        assert_eq!(path_to_file_uri_for_os("C:\\Users\\Jan Kowalski\\app.rs", None, None, false).as_deref(), Some("file:///C:/Users/Jan%20Kowalski/app.rs"));
        assert_eq!(path_to_file_uri_for_os("\\\\fileserver\\share\\my doc.pdf", None, None, false).as_deref(), Some("file://fileserver/share/my%20doc.pdf"));
    }

    #[test]
    fn rejects_unsafe_windows_targets_and_preserves_unix_colon_paths() {
        // Reserved device names, ADS, UNC IPC$, device namespaces, invalid chars, percent-encoded variants.
        for bad in [
            "C:\\foo\\CON",
            "C:\\foo\\NUL.txt",
            "C:\\foo\\com1.log",
            "C:\\foo\\LPT9",
            "C:\\foo\\%43%4f%4e",
            "C:\\foo\\bar.txt:ads",
            "C:\\foo\\bar%3aads",
            "C:\\foo\\bad<name>.txt",
            "C:\\foo\\trailing.",
            "C:\\foo\\trailing ",
            "\\\\server\\IPC$\\x",
            "\\\\server\\ipc$\\pipe",
            "\\\\server",
            "\\\\.\\PhysicalDrive0",
            "\\\\?\\C:\\Windows\\win.ini",
        ] {
            assert!(path_to_file_uri_for_os(bad, None, None, false).is_none(), "expected rejection on Unix for {bad}");
            assert!(path_to_file_uri_for_os(bad, None, None, true).is_none(), "expected rejection on Windows for {bad}");
        }
        // Bare/relative dangerous names on Windows.
        for bad in ["CON", "NUL.txt", "foo%3abar", "%43%4f%4e"] {
            assert!(path_to_file_uri_for_os(bad, None, None, true).is_none(), "expected Windows rejection for {bad}");
        }
        // URI-level validation and routing rejection.
        for bad_uri in [
            "file:///C:/foo/CON",
            "file:///C:/foo/NUL.txt",
            "file:///C:/foo/%43%4f%4e",
            "file:///C:/foo/bar.txt:ads",
            "file:///C:/foo/bar%3aads",
            "file://server/IPC$/x",
            "file://./pipe/foo",
            "file://?/C:/foo",
        ] {
            assert!(validate_file_uri_for_os(bad_uri, false).is_err(), "expected URI rejection on Unix for {bad_uri}");
            assert!(route_file_link_for_os(bad_uri, false).is_err(), "expected route rejection on Unix for {bad_uri}");
            assert!(route_file_link_for_os(bad_uri, true).is_err(), "expected route rejection on Windows for {bad_uri}");
        }
        assert!(route_file_link_for_os("file:///CON", true).is_err());
        assert!(route_file_link_for_os("file:///foo%3abar", true).is_err());

        // Valid Unix filenames with colons still work on Linux/macOS, including trailing :line anchors.
        let unix_colon = path_to_file_uri_for_os("/tmp/a:b.log", None, None, false).expect("valid unix colon path");
        assert_eq!(unix_colon, "file:///tmp/a:b.log");
        assert_eq!(route_file_link_for_os(&unix_colon, false).unwrap(), FileRoute::Editor { path: PathBuf::from("/tmp/a:b.log"), line: None });
        assert_eq!(route_file_link_for_os("file:///tmp/a:b.log:12", false).unwrap(), FileRoute::Editor { path: PathBuf::from("/tmp/a:b.log"), line: Some(12) });
        // Valid Windows drive path with trailing :line anchor still routes to Editor.
        assert_eq!(route_file_link_for_os("file:///C:/Users/Jan/main.rs:7", true).unwrap(), FileRoute::Editor { path: PathBuf::from("C:/Users/Jan/main.rs"), line: Some(7) });
    }

    #[test]
    fn routes_by_file_type_and_line_anchor() {
        assert_eq!(route_file_link("file:///repo/report.html").unwrap(), FileRoute::Desktop(PathBuf::from("/repo/report.html")));
        assert_eq!(route_file_link("file:///repo/report.html#L12").unwrap(), FileRoute::Editor { path: PathBuf::from("/repo/report.html"), line: Some(12) });
        assert_eq!(route_file_link("file:///repo/manual.pdf").unwrap(), FileRoute::Desktop(PathBuf::from("/repo/manual.pdf")));
        assert_eq!(route_file_link("file:///repo/release.zip").unwrap(), FileRoute::Reveal(PathBuf::from("/repo/release.zip")));
        assert_eq!(route_file_link("file:///repo/installer.dmg").unwrap(), FileRoute::Reveal(PathBuf::from("/repo/installer.dmg")));
        assert_eq!(route_file_link("file:///C:/Users/Jan%20Kowalski/main.rs#L7").unwrap(), FileRoute::Editor { path: PathBuf::from("C:/Users/Jan Kowalski/main.rs"), line: Some(7) });
    }

    #[test]
    fn selects_hostname_policy_for_direct_ssh_and_legacy_conhost() {
        let env = |pairs: &[(&str, &str)]| {
            let map: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            move |name: &str| map.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        };
        assert_eq!(link_mode(env(&[("TERM", "xterm-256color")]), false, Some("mac")), FileLinkMode::Direct);
        assert_eq!(link_mode(env(&[("SSH_CONNECTION", "1 2 3 4")]), false, Some("mac")), FileLinkMode::WithHost("mac".into()));
        assert_eq!(link_mode(env(&[("TMUX", "/tmp/tmux")]), false, Some("mac")), FileLinkMode::WithHost("mac".into()));
        assert_eq!(link_mode(env(&[]), true, Some("win")), FileLinkMode::Suppress);
        assert_eq!(link_mode(env(&[("WT_SESSION", "abc")]), true, Some("win")), FileLinkMode::Direct);
    }
}
