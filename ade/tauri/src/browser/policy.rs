//! What a browser tab may load and where it sits. A tab's page is never the app: under CEF the app's page, IPC and
//! assets are http origins on `*.localhost`, and in a debug build its page comes from the dev server, which Tauri
//! trusts with IPC as well.

use serde::Deserialize;
use tauri::{LogicalPosition, LogicalSize, Rect, Url, Webview};

/// The app's own origins under CEF, by host, for http and https alike.
const APP_HOSTS: [&str; 3] = ["tauri.localhost", "ipc.localhost", "asset.localhost"];

/// What the tabs of one window may show as their page.
#[derive(Clone, Debug)]
pub struct Policy {
    /// The origin of the window's own page, the dev server's in a debug build.
    app: Option<String>,
}

impl Policy {
    pub fn of(page: &Webview) -> Policy {
        Policy::for_app(page.url().ok().as_ref())
    }

    pub fn for_app(page: Option<&Url>) -> Policy {
        Policy { app: page.map(|url| url.origin().ascii_serialization()).filter(|origin| origin != "null") }
    }

    /// http and https, but not the app's own origins.
    pub fn allows(&self, url: &Url) -> bool {
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let Some(host) = url.host_str() else { return false };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if APP_HOSTS.contains(&host.as_str()) {
            return false;
        }
        self.app.as_deref() != Some(url.origin().ascii_serialization().as_str())
    }
}

/// Why the tab does not open `url`, for the address bar.
pub fn refusal(url: &Url) -> String {
    if matches!(url.scheme(), "http" | "https") { "The preview does not open Agent's own pages.".into() } else { format!("The preview opens http and https pages, not {}: addresses.", url.scheme()) }
}

/// The label of tab `id` of `window`. An id is a UUID the window's page made, so a label names nothing else.
pub fn tab_label(window: &str, id: &str) -> Result<String, String> {
    if id.len() != 36 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Err("This is not a browser tab.".into());
    }
    Ok(format!("preview-{window}-{id}"))
}

/// Where a tab's page sits in the window, in CSS pixels of the window's page.
#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
pub struct BrowserBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl BrowserBounds {
    /// A page of a common size out of the window's sight.
    pub fn beside() -> BrowserBounds {
        BrowserBounds { x: -10_000., y: 0., width: 1280., height: 800. }
    }

    /// The same size out of the window's sight.
    pub fn out_of_sight(self) -> BrowserBounds {
        BrowserBounds { x: BrowserBounds::beside().x, ..self }
    }

    pub fn rect(self) -> Result<Rect, String> {
        let finite = [self.x, self.y, self.width, self.height].iter().all(|value| value.is_finite());
        if !finite || self.width < 1. || self.height < 1. {
            return Err("The preview has no room to show the page.".into());
        }
        Ok(Rect { position: LogicalPosition::new(self.x, self.y).into(), size: LogicalSize::new(self.width, self.height).into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_tab_loads_web_pages_but_never_the_app() {
        let release = Policy::for_app(Some(&url("http://tauri.localhost/index.html")));
        for allowed in ["https://example.com/", "http://localhost:5173/", "http://127.0.0.1:3000/x", "http://[::1]:8080/"] {
            assert!(release.allows(&url(allowed)), "{allowed}");
        }
        for refused in [
            "http://tauri.localhost/",
            "https://tauri.localhost/",
            "http://TAURI.localhost./x",
            "http://ipc.localhost/plugin:x",
            "http://asset.localhost/etc/passwd",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "about:blank",
            "chrome://settings",
            "tauri://localhost",
            "ws://example.com",
        ] {
            assert!(!release.allows(&url(refused)), "{refused}");
        }
        let debug = Policy::for_app(Some(&url("http://localhost:5173/")));
        assert!(!debug.allows(&url("http://localhost:5173/settings")), "the dev server is the app in a debug build");
        assert!(debug.allows(&url("http://localhost:5174/")));
        assert!(Policy::for_app(None).allows(&url("http://localhost:5173/")));
        assert!(Policy::for_app(Some(&url("about:blank"))).allows(&url("https://example.com")));
    }

    #[test]
    fn a_refusal_names_the_scheme_but_not_the_address() {
        assert_eq!(refusal(&url("file:///Users/me/secret.txt")), "The preview opens http and https pages, not file: addresses.");
        assert_eq!(refusal(&url("http://tauri.localhost/")), "The preview does not open Agent's own pages.");
    }

    #[test]
    fn only_a_uuid_names_a_tab() {
        assert_eq!(tab_label("main", "0f8fad5b-d9cb-469f-a165-70867728950e").unwrap(), "preview-main-0f8fad5b-d9cb-469f-a165-70867728950e");
        for id in ["", "x", "../main", "0f8fad5b-d9cb-469f-a165-70867728950e0", "0f8fad5b d9cb-469f-a165-70867728950", "zf8fad5b-d9cb-469f-a165-70867728950e"] {
            assert!(tab_label("main", id).is_err(), "{id}");
        }
    }

    #[test]
    fn bounds_need_room_and_numbers() {
        let bounds = |x: f64, y: f64, width: f64, height: f64| BrowserBounds { x, y, width, height };
        assert!(bounds(0., 40., 800., 600.).rect().is_ok());
        for bad in [bounds(0., 0., 0., 600.), bounds(0., 0., 800., 0.5), bounds(f64::NAN, 0., 10., 10.), bounds(0., f64::INFINITY, 10., 10.)] {
            assert!(bad.rect().is_err(), "{bad:?}");
        }
    }
}
