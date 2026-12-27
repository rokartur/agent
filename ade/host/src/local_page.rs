//! Local pages: a folder's files in a browser tab and an MCP App's document in its frame. Both come from `server`
//! on 127.0.0.1, an origin without IPC, so neither reaches the app or the user's permissions, and each sits under a
//! random id that only the window which asked for it learns. The app's own scheme would hand a page the app's IPC.

mod app_document;
mod server;

use std::path::{PathBuf, is_separator};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use crate::shell::{State, Url, Window};

pub use app_document::{McpAppCsp, content_policy};
pub use server::random_id;
use server::{Content, Route, Server};

/// T3 Code's limit on an app's document.
const MAX_DOCUMENT_BYTES: usize = 5 * 1024 * 1024;

/// The preview server, started when a window first asks for a local page.
#[derive(Default)]
pub struct LocalPages(Mutex<Option<Arc<Server>>>);

impl LocalPages {
    fn server(&self) -> Result<Arc<Server>, String> {
        let mut running = self.0.lock().unwrap();
        if let Some(server) = running.as_ref() {
            return Ok(server.clone());
        }
        let server = Arc::new(Server::start()?);
        *running = Some(server.clone());
        Ok(server)
    }

    fn running(&self) -> Option<Arc<Server>> {
        self.0.lock().unwrap().clone()
    }

    /// The address at which `tab` of `window` shows the file at `path`, an absolute path or one under `~`; a folder
    /// shows its index.html. The file's folder is served to that tab, so its relative links work; a folder the tab
    /// opened before keeps its address, so the tab's history still loads.
    pub fn open_file(&self, window: &str, tab: &str, path: &str) -> Result<Url, String> {
        let (folder, name) = local_file(path)?;
        let server = self.server()?;
        let same = |route: &Route| route.window == window && route.tab.as_deref() == Some(tab) && matches!(&route.content, Content::Folder { root } if *root == folder);
        let id = match server.find(same) {
            Some(id) => id,
            None => server.add(Route { content: Content::Folder { root: folder }, window: window.into(), tab: Some(tab.into()) })?,
        };
        let mut url = Url::parse(&format!("http://127.0.0.1:{}/{id}/", server.port())).map_err(|error| error.to_string())?;
        url.path_segments_mut().map_err(|()| "The preview server's address is not a folder.".to_string())?.pop_if_empty().push(&name);
        Ok(url)
    }

    /// The `file://` address of the file a local page shows, for the address bar; None for any other page.
    pub fn display(&self, url: &Url) -> Option<String> {
        let server = self.running()?;
        if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") || url.port() != Some(server.port()) {
            return None;
        }
        let mut segments = url.path_segments()?;
        let mut path = server.folder(segments.next()?)?;
        for segment in segments.filter(|segment| !segment.is_empty()) {
            path.push(server::decode_segment(segment)?);
        }
        let mut shown = Url::from_file_path(&path).ok()?;
        shown.set_query(url.query());
        shown.set_fragment(url.fragment());
        Some(shown.to_string())
    }

    /// Stops serving the folders `tab` of `window` opened.
    pub fn release_tab(&self, window: &str, tab: &str) {
        if let Some(server) = self.running() {
            server.remove_if(|_, route| route.window == window && route.tab.as_deref() == Some(tab));
        }
    }

    /// Stops serving everything `window` asked for.
    pub fn close_window(&self, window: &str) {
        if let Some(server) = self.running() {
            server.remove_if(|_, route| route.window == window);
        }
    }
}

/// The folder to serve and the file's name in it.
fn local_file(path: &str) -> Result<(PathBuf, String), String> {
    let expanded = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(is_separator) => {
            let home = std::env::home_dir().ok_or("Agent cannot find your home folder. Open the file by its full path.")?;
            home.join(rest.trim_start_matches(is_separator))
        }
        _ => PathBuf::from(path),
    };
    if !expanded.is_absolute() {
        return Err("Open a file by its full path, such as /Users/me/site/index.html.".into());
    }
    let found = ade_core::workspace::canonicalize(&expanded).map_err(|_| format!("{} does not exist.", expanded.display()))?;
    let file = if found.is_dir() { found.join("index.html") } else { found };
    let file = ade_core::workspace::canonicalize(&file).ok().filter(|file| file.is_file()).ok_or_else(|| format!("{} has no index.html to show.", expanded.display()))?;
    let name = file.file_name().and_then(|name| name.to_str()).ok_or("Agent cannot show a file whose name is not text.")?.to_string();
    if name.starts_with('.') {
        return Err("Agent does not show hidden files.".into());
    }
    let folder = file.parent().ok_or("Agent cannot show this file.")?.to_path_buf();
    Ok((folder, name))
}

/// The label of the window that asks.
pub fn own_window(window: &Window) -> Result<String, String> {
    Ok(window.label().to_string())
}

/// Where the frame loads a served MCP App document.
#[derive(Serialize, specta::Type)]
pub struct McpAppDocument {
    pub url: String,
}

/// Serves an MCP App's document, as ade/web/src/mcp-app.ts built it with its policy and bootstraps, to a frame of the
/// window that asks. The header repeats the policy with the sandbox and lets only the window's page frame it.
pub async fn mcp_app_document(webview: Window, pages: State<'_, LocalPages>, html: String, csp: Option<McpAppCsp>) -> Result<McpAppDocument, String> {
    let window = own_window(&webview)?;
    if html.len() > MAX_DOCUMENT_BYTES {
        return Err("This app's page is larger than 5 MB, so Agent does not show it.".into());
    }
    let server = pages.server()?;
    // The page around it comes from the same server.
    let policy = app_document::policy(csp.as_ref(), &format!("http://127.0.0.1:{}", server.port()))?;
    let body: Arc<[u8]> = Arc::from(html.into_bytes());
    let id = server.add(Route { content: Content::Document { body, policy }, window, tab: None })?;
    Ok(McpAppDocument { url: format!("http://127.0.0.1:{}/{id}", server.port()) })
}

/// Serves Agent's own page around such a document: it runs only what is in it and frames only what this server serves.
pub async fn mcp_app_page(webview: Window, pages: State<'_, LocalPages>, html: String) -> Result<McpAppDocument, String> {
    let window = own_window(&webview)?;
    let server = pages.server()?;
    let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".to_string();
    let id = server.add(Route { content: Content::Page { body: Arc::from(html.into_bytes()), policy }, window, tab: None })?;
    Ok(McpAppDocument { url: format!("http://127.0.0.1:{}/{id}", server.port()) })
}

/// Stops serving a document `mcp_app_document` or `mcp_app_page` gave the window.
pub async fn mcp_app_release(webview: Window, pages: State<'_, LocalPages>, url: String) -> Result<(), String> {
    let window = own_window(&webview)?;
    let Some(server) = pages.running() else { return Ok(()) };
    let Some(id) = document_id(&url, server.port()) else { return Ok(()) };
    server.remove_if(|route_id, route| route_id == id && route.window == window && route.tab.is_none());
    Ok(())
}

/// The route id in a document's address.
fn document_id(url: &str, port: u16) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if url.host_str() != Some("127.0.0.1") || url.port() != Some(port) {
        return None;
    }
    let mut segments = url.path_segments()?;
    let id = segments.next().filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
    segments.next().is_none().then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a page in it, under the system's temporary folder.
    fn site(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ade-t3-6517-browser-local-{}-{name}", std::process::id()));
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(root.join("index.html"), "<p>home</p>").unwrap();
        std::fs::write(root.join("docs/Read me.html"), "<p>docs</p>").unwrap();
        std::fs::write(root.join(".hidden.html"), "<p>no</p>").unwrap();
        ade_core::workspace::canonicalize(&root).unwrap()
    }

    #[test]
    fn a_file_is_served_from_its_folder_and_shown_by_its_path() {
        let root = site("open");
        let pages = LocalPages::default();
        let page = pages.open_file("main", "tab", &root.join("docs/Read me.html").to_string_lossy()).unwrap();
        assert_eq!(page.host_str(), Some("127.0.0.1"));
        assert!(page.path().ends_with("/Read%20me.html"), "{page}");
        let shown = pages.display(&page).unwrap();
        assert_eq!(ade_core::workspace::canonicalize(Url::parse(&shown).unwrap().to_file_path().unwrap()).unwrap(), root.join("docs/Read me.html"));
        // The same folder keeps its address for the tab, so the tab's history still loads.
        assert_eq!(pages.open_file("main", "tab", &root.join("docs/Read me.html").to_string_lossy()).unwrap(), page);
        let index = pages.open_file("main", "tab", &root.to_string_lossy()).unwrap();
        assert!(index.path().ends_with("/index.html"));
        assert_eq!(ade_core::workspace::canonicalize(Url::parse(&pages.display(&index).unwrap()).unwrap().to_file_path().unwrap()).unwrap(), root.join("index.html"));
        pages.release_tab("main", "tab");
        assert_eq!(pages.display(&page), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_relative_missing_or_hidden_file_is_refused() {
        let root = site("refuse");
        let pages = LocalPages::default();
        for path in ["index.html", "./index.html", "~bob/index.html"] {
            assert!(pages.open_file("main", "tab", path).is_err(), "{path}");
        }
        assert!(pages.open_file("main", "tab", &root.join("missing.html").to_string_lossy()).is_err());
        assert!(pages.open_file("main", "tab", &root.join("docs").to_string_lossy()).is_err(), "a folder without index.html");
        assert!(pages.open_file("main", "tab", &root.join(".hidden.html").to_string_lossy()).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_window_releases_its_routes_and_no_one_elses() {
        let root = site("release");
        let pages = LocalPages::default();
        let mine = pages.open_file("main", "a", &root.join("index.html").to_string_lossy()).unwrap();
        let other = pages.open_file("other", "a", &root.join("index.html").to_string_lossy()).unwrap();
        assert_ne!(mine, other, "each window has its own address");
        pages.close_window("main");
        assert_eq!(pages.display(&mine), None);
        assert!(pages.display(&other).is_some());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_document_address_of_this_server_names_a_route() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(document_id(&format!("http://127.0.0.1:4000/{id}"), 4000), Some(id.to_string()));
        for url in
            [format!("http://127.0.0.1:4001/{id}"), format!("http://localhost:4000/{id}"), format!("http://127.0.0.1:4000/{id}/x"), "http://127.0.0.1:4000/short".to_string(), "not a url".to_string()]
        {
            assert_eq!(document_id(&url, 4000), None, "{url}");
        }
    }
}
