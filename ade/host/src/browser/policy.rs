//! What a browser tab may load and where it sits.

use serde::Deserialize;

use crate::shell::Url;
use crate::view::Rect;

/// What a tab may show as its page.
#[derive(Clone, Copy, Debug)]
pub struct Policy;

impl Policy {
    /// Pages of the web and of this computer's servers; no file, script or page of the web view's own.
    pub fn allows(self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
    }
}

/// Why the tab does not open `url`, for the address bar.
pub fn refusal(url: &Url) -> String {
    format!("The preview opens http and https pages, not {}: addresses.", url.scheme())
}

/// The label of tab `id` of `window`. An id is a UUID the window's page made, so a label names nothing else.
pub fn tab_label(window: &str, id: &str) -> Result<String, String> {
    if id.len() != 36 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Err("This is not a browser tab.".into());
    }
    Ok(format!("preview-{window}-{id}"))
}

/// Where a tab's page sits in the window, in logical pixels of the window.
#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
pub struct BrowserBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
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
        Ok(Rect { x: self.x, y: self.y, width: self.width, height: self.height })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_tab_loads_web_pages_and_nothing_else() {
        for allowed in ["https://example.com/", "http://localhost:5173/", "http://127.0.0.1:3000/x", "http://[::1]:8080/"] {
            assert!(Policy.allows(&url(allowed)), "{allowed}");
        }
        for refused in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,hi", "about:blank", "chrome://settings", "agent://new", "ws://example.com"] {
            assert!(!Policy.allows(&url(refused)), "{refused}");
        }
    }

    #[test]
    fn a_refusal_names_the_scheme_but_not_the_address() {
        assert_eq!(refusal(&url("file:///Users/me/secret.txt")), "The preview opens http and https pages, not file: addresses.");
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
