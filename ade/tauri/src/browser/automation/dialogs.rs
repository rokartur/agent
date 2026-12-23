//! The dialogs of a page an agent drives: `alert`, `confirm`, `prompt` and the question before a page is left. CEF would
//! show each as a system alert, which an answer over DevTools leaves standing over the app. Here nothing shows: the page
//! waits, the window's page asks beside the tab, and the agent or the user answers through DevTools.

use std::collections::HashMap;
use std::os::raw::c_int;
use std::sync::{LazyLock, Mutex};

use tauri::Webview;
use tauri_runtime_cef::WebviewCefExt as _;
use tauri_runtime_cef::cef::{self, sys};
#[allow(unused_imports, reason = "the macro names some of them")]
use tauri_runtime_cef::cef::{
    Browser, CefString, ImplBrowser as _, ImplBrowserHost as _, ImplClient as _, ImplJsdialogHandler, JsdialogCallback, JsdialogHandler, JsdialogType, WrapJsdialogHandler, rc::Rc as _,
};

/// CEF's side of each browser's open dialog. Letting go of one dismisses its dialog, unless it was answered.
static HELD: LazyLock<Mutex<HashMap<c_int, JsdialogCallback>>> = LazyLock::new(Mutex::default);

/// Keeps the page waiting. Zero would have CEF show its own dialog.
fn hold(browser: Option<&mut Browser>, callback: Option<&mut JsdialogCallback>) -> c_int {
    let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
    let before = HELD.lock().unwrap().insert(browser.identifier(), callback.clone());
    drop(before);
    1
}

cef::wrap_jsdialog_handler! {
    struct Quiet {}

    impl JsdialogHandler {
        fn on_jsdialog(&self, browser: Option<&mut Browser>, _origin: Option<&CefString>, _kind: JsdialogType, _message: Option<&CefString>, _default: Option<&CefString>, callback: Option<&mut JsdialogCallback>, _suppress: Option<&mut c_int>) -> c_int {
            hold(browser, callback)
        }

        fn on_before_unload_dialog(&self, browser: Option<&mut Browser>, _message: Option<&CefString>, _is_reload: c_int, callback: Option<&mut JsdialogCallback>) -> c_int {
            hold(browser, callback)
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            let gone = browser.and_then(|browser| HELD.lock().unwrap().remove(&browser.identifier()));
            drop(gone);
        }
    }
}

extern "C" fn handler(_client: *mut sys::_cef_client_t) -> *mut sys::_cef_jsdialog_handler_t {
    Quiet::new().into()
}

/// Keeps CEF from showing the dialogs of `child`'s pages. tauri-runtime-cef gives no say in them.
pub fn quiet(child: &Webview) -> Result<(), String> {
    child
        .with_cef_webview(|view| {
            if let Some(client) = view.browser().host().and_then(|host| host.client()) {
                // SAFETY: this is the struct the runtime made for this one view and keeps for as long as the view is
                // there; CEF reads the member anew for each dialog, on this same thread.
                unsafe { (*client.get_raw()).get_jsdialog_handler = Some(handler) };
            }
        })
        .map_err(|error| error.to_string())
}
