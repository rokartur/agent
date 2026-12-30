//! The pages the user opened in a browser tab, most recent first, for the start page's Recently used. Only addresses
//! the user typed or chose are kept, never the pages an agent sent or a page went on to, and never a Page server's
//! address, whose token opens the session's pages (`agent_page`), even when the user typed it.

use std::path::Path;

use ade_core::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::agent_page;

const FILE: &str = "browser.json";
const KEPT: usize = 12;

/// A page the user opened, for the start page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecentPage {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// Milliseconds since the epoch; 0 for an address an earlier version kept.
    #[serde(default)]
    pub visited: u64,
}

/// An entry as the file holds it: a page, or the bare address an earlier version wrote.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Page(RecentPage),
    Address(String),
}

pub fn read(root: &Path) -> Result<Vec<RecentPage>, String> {
    let entries: Vec<Value> = store::read_json(&root.join(FILE))?.unwrap_or_default();
    Ok(entries
        .into_iter()
        .filter_map(|entry| match serde_json::from_value(entry).ok()? {
            Stored::Page(page) => Some(page),
            Stored::Address(url) => Some(RecentPage { url, title: String::new(), visited: 0 }),
        })
        .filter(|page| !agent_page::is_agent_page(&page.url))
        .collect())
}

fn write(root: &Path, pages: &[RecentPage]) -> Result<(), String> {
    store::write_json(&root.join(FILE), &serde_json::to_value(pages).map_err(|error| error.to_string())?)
}

/// Puts `url` first.
pub fn remember(root: &Path, url: &str, title: &str, now: u64) -> Result<(), String> {
    if agent_page::is_agent_page(url) {
        return Ok(());
    }
    let mut pages = read(root)?;
    // A page opened again keeps the title it had until its new one loads.
    let kept = pages.iter().find(|page| page.url == url).map(|page| page.title.clone()).unwrap_or_default();
    let title = if title.is_empty() { kept } else { title.to_string() };
    pages.retain(|page| page.url != url);
    pages.insert(0, RecentPage { url: url.into(), title, visited: now });
    pages.truncate(KEPT);
    write(root, &pages)
}

/// Records the title a kept page has once it loads.
pub fn retitle(root: &Path, url: &str, title: &str) -> Result<(), String> {
    let mut pages = read(root)?;
    let Some(page) = pages.iter_mut().find(|page| page.url == url) else { return Ok(()) };
    if page.title == title {
        return Ok(());
    }
    page.title = title.into();
    write(root, &pages)
}

/// Forgets `url`, or every page.
pub fn forget(root: &Path, url: Option<&str>) -> Result<(), String> {
    let mut pages = read(root)?;
    match url {
        Some(url) => pages.retain(|page| page.url != url),
        None => pages.clear(),
    }
    write(root, &pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("ade-t3-6517-browser-history-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_page_servers_address_is_never_kept_even_when_typed_or_kept_before() {
        let root = home("agent");
        let token = "0123456789abcdef0123456789abcdef";
        let typed = format!("http://127.0.0.1:41000/{token}/1");
        remember(&root, &typed, "Plan", 1).unwrap();
        assert!(!root.join(FILE).exists());
        let kept = format!(r#"[{{"url": "http://100.64.0.2:41000/{token}/2", "title": "Old", "visited": 1}}, "https://kept.example/"]"#);
        std::fs::write(root.join(FILE), kept).unwrap();
        assert_eq!(read(&root).unwrap().iter().map(|page| page.url.as_str()).collect::<Vec<_>>(), ["https://kept.example/"]);
        remember(&root, "https://new.example/", "", 2).unwrap();
        assert!(!std::fs::read_to_string(root.join(FILE)).unwrap().contains(token));
        std::fs::remove_dir_all(root).unwrap();
    }
}
