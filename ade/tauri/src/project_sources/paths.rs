//! A typed project path made absolute the way T3 Code does it: `~` is the home folder, a relative path is under the
//! active project, and `.` and `..` fold away without touching the disk (no canonicalizing: on macOS it would turn
//! `/tmp` into `/private/tmp`, and on Windows it gives a `\\?\` path, neither of which matches a session's folder).

use std::path::{Component, Path, PathBuf};

pub const ENTER_PATH: &str = "Enter a project path.";
pub const WINDOWS_ONLY: &str = "Windows-style paths are only supported on Windows.";
pub const RELATIVE_NEEDS_PROJECT: &str = "Relative paths require an active project.";

/// The user's home folder.
pub fn home() -> Result<PathBuf, String> {
    std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| "Agent cannot find your home folder. Enter the folder's full path.".to_string())
}

/// `text` as an absolute path: `~` and `~/x` under `home`, a relative path under `cwd`, `.` and `..` folded.
pub fn resolve(text: &str, home: &Path, cwd: Option<&Path>) -> Result<PathBuf, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ENTER_PATH.into());
    }
    if !cfg!(windows) && is_windows_style(text) {
        return Err(WINDOWS_ONLY.into());
    }
    let path = if text == "~" {
        home.to_path_buf()
    } else if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\").filter(|_| cfg!(windows))) {
        home.join(rest)
    } else if Path::new(text).is_absolute() {
        PathBuf::from(text)
    } else {
        match cwd.filter(|cwd| cwd.is_absolute()) {
            Some(cwd) => cwd.join(text),
            None => return Err(RELATIVE_NEEDS_PROJECT.into()),
        }
    };
    Ok(fold(&path))
}

/// `C:\x`, `C:/x`, `\\server\share`: paths only Windows reads.
pub fn is_windows_style(text: &str) -> bool {
    let bytes = text.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/');
    drive || text.starts_with("\\\\")
}

/// `path` with `.` dropped and `..` taking off the folder before it; never above the root.
pub fn fold(path: &Path) -> PathBuf {
    let mut folded = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if folded.parent().is_some() {
                    folded.pop();
                }
            }
            other => folded.push(other.as_os_str()),
        }
    }
    folded
}

/// The text a project is stored under: no trailing separator (the root keeps its own).
pub fn display(path: &Path) -> String {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() || trimmed.ends_with(':') { text.into_owned() } else { trimmed.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn typed_paths_resolve_like_t3() {
        let home = Path::new("/home/a");
        let cwd = Path::new("/work/app");
        assert_eq!(resolve("~", home, None).unwrap(), PathBuf::from("/home/a"));
        assert_eq!(resolve("  ~/code/x/ ", home, None).unwrap(), PathBuf::from("/home/a/code/x"));
        assert_eq!(resolve("/srv/./a/../b", home, None).unwrap(), PathBuf::from("/srv/b"));
        assert_eq!(resolve("../lib", home, Some(cwd)).unwrap(), PathBuf::from("/work/lib"));
        assert_eq!(resolve("./x", home, Some(cwd)).unwrap(), PathBuf::from("/work/app/x"));
        assert_eq!(resolve("/../..", home, None).unwrap(), PathBuf::from("/"));
        assert_eq!(resolve("~user/x", home, Some(cwd)).unwrap(), PathBuf::from("/work/app/~user/x"));
    }

    #[cfg(unix)]
    #[test]
    fn unusable_paths_say_why() {
        let home = Path::new("/home/a");
        assert_eq!(resolve("   ", home, None).unwrap_err(), ENTER_PATH);
        assert_eq!(resolve("C:\\code", home, None).unwrap_err(), WINDOWS_ONLY);
        assert_eq!(resolve("d:/code", home, None).unwrap_err(), WINDOWS_ONLY);
        assert_eq!(resolve("\\\\server\\share", home, None).unwrap_err(), WINDOWS_ONLY);
        assert_eq!(resolve("code/x", home, None).unwrap_err(), RELATIVE_NEEDS_PROJECT);
        assert_eq!(resolve("code/x", home, Some(Path::new("relative"))).unwrap_err(), RELATIVE_NEEDS_PROJECT);
    }

    #[test]
    fn stored_paths_lose_the_trailing_separator() {
        assert_eq!(display(Path::new("/a/b/")), "/a/b");
        assert_eq!(display(Path::new("/")), "/");
        assert!(is_windows_style("C:"));
        assert!(!is_windows_style("c-drive"));
    }
}
