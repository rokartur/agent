//! Lets the app's own page show frames from this computer.
//!
//! The custom frontend and an MCP App's document sit in frames served from 127.0.0.1. Chromium counts a frame there
//! as access to the loopback network and holds its request until the page has the permission for it. The app's window
//! has no prompt to ask with, so on Linux the frame stayed empty and its server never heard from it.
//!
//! Only the app's origin gets the permission, and only as the top page: a browser tab's site still has none, and a
//! frame inside the app does not inherit it. What the page may frame or fetch stays with the policy in
//! `tauri.conf.json`.

use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{Manager, Url, Webview};
use tauri_runtime_cef::WebviewCefExt;
use tauri_runtime_cef::cef::{CefString, ContentSettingTypes, ContentSettingValues, ImplBrowser, ImplBrowserHost, ImplRequestContext};

/// Runs as each page of each web view starts to load, before its scripts ask for a frame.
pub fn on_page_load(webview: &Webview, payload: &PageLoadPayload<'_>) {
    if payload.event() != PageLoadEvent::Started || !crate::desktop::is_app_page(webview.label()) {
        return;
    }
    let dev = webview.config().build.dev_url.as_ref().filter(|_| tauri::is_dev());
    let Some(origin) = app_origin(payload.url(), dev) else { return };
    let allowed = webview.with_cef_webview(move |view| {
        let Some(context) = view.browser().host().and_then(|host| host.request_context()) else { return };
        let origin = CefString::from(origin.as_str());
        context.set_content_setting(Some(&origin), Some(&origin), ContentSettingTypes::LOOPBACK_NETWORK, ContentSettingValues::ALLOW);
    });
    if let Err(error) = allowed {
        eprintln!("ade: frames from this computer may stay empty: {error}");
    }
}

/// The origin of `url` when it is the app's own page: the bundled one, or the development server's in a debug build.
/// Never empty, since CEF takes a missing address to mean every site.
fn app_origin(url: &Url, dev: Option<&Url>) -> Option<String> {
    let bundled = matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost") && url.port().is_none();
    let development = dev.is_some_and(|dev| url.origin().is_tuple() && dev.origin() == url.origin());
    (bundled || development).then(|| url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(url: &str, dev: Option<&str>) -> Option<String> {
        let dev = dev.map(|dev| Url::parse(dev).unwrap());
        app_origin(&Url::parse(url).unwrap(), dev.as_ref())
    }

    #[test]
    fn only_the_apps_own_page_may_frame_this_computer() {
        assert_eq!(origin("http://tauri.localhost/index.html?pop=1", None).as_deref(), Some("http://tauri.localhost"));
        let dev = Some("http://localhost:5173");
        assert_eq!(origin("http://localhost:5173/", dev).as_deref(), Some("http://localhost:5173"));
        for (page, dev) in [
            ("http://localhost:5173/", None),
            ("http://localhost:5174/", dev),
            ("http://127.0.0.1:4100/", dev),
            ("http://tauri.localhost:8080/", dev),
            ("http://tauri.localhost.example.com/", dev),
            ("https://example.com/", dev),
            ("about:blank", dev),
            ("data:text/html,hi", Some("data:text/html,hi")),
        ] {
            assert_eq!(origin(page, dev), None, "{page}");
        }
    }
}
