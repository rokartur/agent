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

/// Whether `url` is safe to emit in an OSC 8 sequence (`http://`, `https://`, or `file://` without controls/spaces).
pub fn is_osc8_url(url: &str) -> bool {
    if crate::api::oauth::is_web_link(url) {
        return true;
    }
    url.starts_with("file://") && !url.chars().any(|c| c.is_control() || c.is_whitespace())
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
pub fn path_to_file_uri(raw_path: &str, line: Option<u32>, host: Option<&str>) -> String {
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
    } else if raw_path.len() >= 2 && raw_path.as_bytes()[0].is_ascii_alphabetic() && raw_path.as_bytes()[1] == b':' {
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
    uri
}

/// Resolves a workspace-relative or absolute path string against `cwd` without touching the filesystem.
pub fn resolve_to_uri(path: &str, cwd: &Path, line: Option<u32>, host: Option<&str>) -> String {
    let p = Path::new(path);
    let abs = if p.is_absolute() || (path.len() >= 2 && path.as_bytes()[0].is_ascii_alphabetic() && path.as_bytes()[1] == b':') || path.starts_with("\\\\") {
        path.to_string()
    } else {
        cwd.join(p).display().to_string()
    };
    path_to_file_uri(&abs, line, host)
}

/// Parses a `file://` URI and routes it by file type and line anchor.
pub fn route_file_link(uri: &str) -> Result<FileRoute, String> {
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
        assert_eq!(path_to_file_uri("/Users/alice/my file #1.rs", Some(42), None), "file:///Users/alice/my%20file%20%231.rs#L42");
        assert_eq!(path_to_file_uri("/home/jan/zażółć.txt", None, Some("devbox")), "file://devbox/home/jan/za%C5%BC%C3%B3%C5%82%C4%87.txt");
        assert_eq!(path_to_file_uri("C:\\Users\\Jan Kowalski\\app.rs", None, None), "file:///C:/Users/Jan%20Kowalski/app.rs");
        assert_eq!(path_to_file_uri("\\\\fileserver\\share\\my doc.pdf", None, None), "file://fileserver/share/my%20doc.pdf");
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
