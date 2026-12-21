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
    fn pages_are_kept_most_recent_first_without_repeats() {
        let root = home("order");
        for (ix, url) in ["https://a.example/", "https://b.example/", "https://a.example/"].iter().enumerate() {
            remember(&root, url, "", ix as u64).unwrap();
        }
        let pages = read(&root).unwrap();
        assert_eq!(pages.iter().map(|page| page.url.as_str()).collect::<Vec<_>>(), ["https://a.example/", "https://b.example/"]);
        assert_eq!(pages[0].visited, 2);
        for ix in 0..20 {
            remember(&root, &format!("https://{ix}.example/"), "", 10 + ix).unwrap();
        }
        assert_eq!(read(&root).unwrap().len(), KEPT);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_title_is_recorded_and_kept_when_the_page_is_opened_again() {
        let root = home("title");
        remember(&root, "https://a.example/", "", 1).unwrap();
        retitle(&root, "https://a.example/", "A").unwrap();
        retitle(&root, "https://missing.example/", "M").unwrap();
        remember(&root, "https://a.example/", "", 2).unwrap();
        assert_eq!(read(&root).unwrap(), vec![RecentPage { url: "https://a.example/".into(), title: "A".into(), visited: 2 }]);
        std::fs::remove_dir_all(root).unwrap();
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

    #[test]
    fn an_earlier_versions_addresses_still_read_and_pages_can_be_forgotten() {
        let root = home("old");
        std::fs::write(root.join(FILE), r#"["https://old.example/", 7, {"url": "https://new.example/", "title": "New", "visited": 3}]"#).unwrap();
        let pages = read(&root).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!((pages[0].url.as_str(), pages[0].visited), ("https://old.example/", 0));
        forget(&root, Some("https://old.example/")).unwrap();
        assert_eq!(read(&root).unwrap().len(), 1);
        forget(&root, None).unwrap();
        assert!(read(&root).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
