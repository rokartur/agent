//! Which local files a link may open: the guard between an agent's link and the system's opener.

use std::path::{Path, PathBuf};

/// The file a link names, when it is a path that exists: absolute, `file://`, or relative to the session's directory,
/// with an optional `:line` suffix.
pub fn local_file(url: &str, cwd: &str) -> Option<PathBuf> {
    if url.contains("://") && !url.starts_with("file://") {
        return None;
    }
    let path = url.strip_prefix("file://").unwrap_or(url);
    let path = match path.rsplit_once(':') {
        Some((path, line)) if !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()) => path,
        _ => path,
    };
    // Links use `/` everywhere. Rebuilt from its parts, the path is written the way this system writes it.
    let path: PathBuf = Path::new(cwd).join(path).components().collect();
    path.exists().then_some(path)
}

/// A file safe to open in its default app: a text, code, image or PDF file, not executable.
pub fn is_document(path: &Path) -> bool {
    const DOCUMENTS: [&str; 33] = [
        "md", "txt", "rs", "toml", "json", "jsonl", "yaml", "yml", "ts", "tsx", "js", "jsx", "css", "py", "go", "swift", "c", "h", "cpp", "java", "kt", "rb", "lock", "log", "csv", "png", "jpg",
        "jpeg", "gif", "webp", "svg", "pdf", "diff",
    ];
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if executable(path) {
        return false;
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    meta.is_file() && DOCUMENTS.contains(&extension.as_str())
}

/// What Windows runs, or hands to an interpreter that runs it, when opened: PATHEXT's kinds, Windows Script Host's,
/// PowerShell and Python scripts, installers, control panel items and shortcuts.
#[cfg(windows)]
const RUNS_ON_WINDOWS: [&str; 30] = [
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "py",
    "pyw",
    "msc",
    "msi",
    "msp",
    "msix",
    "appx",
    "appinstaller",
    "scr",
    "cpl",
    "lnk",
    "pif",
    "reg",
    "url",
    "scf",
    "application",
    "appref-ms",
];

/// Whether the system runs `file` when opened, beyond `RUNS_WHEN_OPENED`: its execute bits on Unix, its kind on Windows.
#[cfg(unix)]
pub fn executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(file).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
pub fn executable(file: &Path) -> bool {
    let kind = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    RUNS_ON_WINDOWS.contains(&kind.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_documents_open_from_a_link() {
        let dir = std::env::temp_dir().join(format!("ade-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Evil.app")).unwrap();
        // Unix runs a file for its execute bits, Windows for its kind.
        let script = if cfg!(windows) { "script.js" } else { "script.md" };
        for name in ["notes.md", "run.command", script] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        #[cfg(unix)]
        std::fs::set_permissions(dir.join(script), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(is_document(&dir.join("notes.md")));
        assert!(!is_document(&dir.join("run.command")));
        assert!(!is_document(&dir.join("Evil.app")));
        assert!(!is_document(&dir.join(script)));
    }
}
