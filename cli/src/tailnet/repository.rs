//! Sidebar hints for an attached window. Resolve on the machine owning the folder.
//! Never send a config value, local remote path or URL credentials to the picker.

use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

fn origin(config: &str) -> Option<String> {
    let mut selected = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            selected = line.eq_ignore_ascii_case("[remote \"origin\"]");
        } else if selected
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            let url = value.trim().trim_matches('"').split(['?', '#']).next()?;
            let (authority, path) = if let Some((scheme, rest)) = url.split_once("://") {
                if !matches!(scheme, "http" | "https" | "git" | "ssh") {
                    return None;
                }
                rest.split_once('/')?
            } else {
                url.split_once(':')?
            };
            let host = authority.rsplit('@').next()?.split(':').next()?;
            if host.len() < 2 || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)) {
                return None;
            }
            let path = path.trim_matches('/');
            let path = path.strip_suffix(".git").unwrap_or(path);
            if !path.contains('/') || path.split('/').any(|p| matches!(p, "" | "." | "..") || !p.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))) {
                return None;
            }
            return Some(format!("{host}/{path}").to_ascii_lowercase());
        }
    }
    None
}

pub(super) fn identity(cwd: &str) -> Option<Value> {
    let dir = Path::new(cwd);
    if !dir.is_absolute() || !dir.is_dir() {
        return None;
    }
    let root = dir.ancestors().find(|p| p.join(".git").exists())?;
    let config = root.join(".git/config");
    let meta = config.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 262144 {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(config).ok()?.take(262145).read_to_string(&mut text).ok()?;
    let key = origin(&text)?;
    let relative = dir.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
    Some(json!({"key":key,"relative":relative}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_network_repository_name_survives() {
        for url in ["https://user:pass@Example.org/Org/Repo.git?token=hidden", "git@example.org:org/repo.git", "ssh://user@example.org:22/org/repo"] {
            assert_eq!(origin(&format!("[remote \"origin\"]\n url = {url}")).as_deref(), Some("example.org/org/repo"));
        }
        for url in ["file:///path/to/repo", "/path/to/repo", "C:/path/to/repo", "https://example.org/a/../b"] {
            assert_eq!(origin(&format!("[remote \"origin\"]\nurl = {url}")), None);
        }
    }
}
