//! Does what the host asks of a window (`ade_host::shell::Request`), in the order it asks.

use ade_host::shell::{AppHandle as Host, Edit, Request, WindowAct};
use tauri::{AppHandle, Emitter as _, LogicalPosition, Manager as _, WebviewWindow};

use crate::chooser::Ask;

/// Takes `requests` from now on, for as long as the app runs.
pub fn serve(app: &AppHandle, requests: async_channel::Receiver<Request>) {
    let app = app.clone();
    let work = move || {
        while let Ok(request) = requests.recv_blocking() {
            // An event needs no main thread, but it must not pass what was asked before it.
            let handle = app.clone();
            if app.run_on_main_thread(move || answer(&handle, request)).is_err() {
                return;
            }
        }
    };
    std::thread::Builder::new().name("ade-window".into()).spawn(work).expect("a thread for the window");
}

pub fn host(app: &AppHandle) -> Host {
    app.state::<Host>().inner().clone()
}

fn said(result: tauri::Result<()>) {
    if let Err(error) = result {
        eprintln!("ade: the window: {error}");
    }
}

fn answer(app: &AppHandle, request: Request) {
    match request {
        Request::Run(run) => run(),
        Request::Event(event) => said(match &event.window {
            Some(window) => app.emit_to(window.as_str(), &event.name, event.payload),
            None => app.emit(&event.name, event.payload),
        }),
        Request::Window(label, act) => {
            if let Some(window) = app.get_webview_window(&label) {
                said(perform(app, &window, act));
            }
        }
        Request::Badge(count) => crate::badge::set(count, app),
        #[cfg(windows)]
        Request::Notify { .. } => unreachable!("the host posts its own toasts on Windows"),
        #[cfg(not(windows))]
        Request::Notify { key, title, body } => crate::notices::show(app, key, &title, &body),
        Request::Menu => {
            crate::menu::set(app);
            crate::tray::refresh(app);
        }
        Request::Pick { window, folder, start, answer } => {
            if let Some(window) = app.get_webview_window(&window) {
                let ask = if folder { Ask::Folder } else { Ask::File };
                crate::chooser::pick(start, ask, answer, &window);
            }
        }
        Request::Page(spec, answer) => crate::pages::open(app, *spec, &answer),
        Request::View(label, act) => crate::pages::act(&label, act),
        Request::ForgetProfile(folder) => crate::pages::forget_profile(&folder),
        Request::Exit(code) => app.exit(code),
    }
}

fn perform(app: &AppHandle, window: &WebviewWindow, act: WindowAct) -> tauri::Result<()> {
    match act {
        WindowAct::Raise => {
            crate::window::wanted();
            #[cfg(target_os = "macos")]
            app.show()?;
            window.show()?;
            window.unminimize()?;
            window.set_focus()
        }
        WindowAct::Focus => AsRef::<tauri::Webview>::as_ref(window).set_focus(),
        #[cfg(target_os = "macos")]
        WindowAct::Hide => app.hide(),
        #[cfg(not(target_os = "macos"))]
        WindowAct::Hide => window.hide(),
        WindowAct::Close => window.close(),
        WindowAct::Minimize => window.minimize(),
        WindowAct::Fullscreen(on) => window.set_fullscreen(on),
        WindowAct::Zoom(scale) => {
            crate::pages::interface(app, scale);
            window.set_zoom(scale)
        }
        WindowAct::Reload => window.reload(),
        WindowAct::Edit(edit) => editing(window, edit),
        WindowAct::Menu(x, y) => {
            let scale = crate::pages::scale();
            crate::menu::popup(app, window, LogicalPosition::new(x * scale, y * scale))
        }
    }
}

/// To whatever has the keyboard in the window, a web page over it included.
#[cfg(target_os = "macos")]
fn editing(window: &WebviewWindow, edit: Edit) -> tauri::Result<()> {
    use objc2::sel;
    let action = match edit {
        Edit::Undo => sel!(undo:),
        Edit::Redo => sel!(redo:),
        Edit::Cut => sel!(cut:),
        Edit::Copy => sel!(copy:),
        Edit::Paste => sel!(paste:),
        Edit::PasteAndMatchStyle => sel!(pasteAsPlainText:),
        Edit::Delete => sel!(delete:),
        Edit::SelectAll => sel!(selectAll:),
    };
    // SAFETY: the open window's own NSWindow, on the main thread, where requests are served.
    let window = unsafe { window.ns_window()?.cast::<objc2_app_kit::NSWindow>().as_ref() };
    if let Some(focused) = window.and_then(|window| window.firstResponder()) {
        // SAFETY: an editing action takes its sender, which may be nil.
        unsafe { focused.tryToPerform_with(action, None) };
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn editing(window: &WebviewWindow, edit: Edit) -> tauri::Result<()> {
    use webkit2gtk::WebViewExt as _;
    let command = match edit {
        Edit::Undo => "Undo",
        Edit::Redo => "Redo",
        Edit::Cut => "Cut",
        Edit::Copy => "Copy",
        Edit::Paste => "Paste",
        Edit::PasteAndMatchStyle => "PasteAsPlainText",
        Edit::Delete => "Delete",
        Edit::SelectAll => "SelectAll",
    };
    window.with_webview(move |webview| {
        if let Some(webview) = webview.downcast_ref::<tauri_runtime_wry::Webview>() {
            webview.inner().execute_editing_command(command);
        }
    })
}

#[cfg(windows)]
fn editing(window: &WebviewWindow, edit: Edit) -> tauri::Result<()> {
    let command = match edit {
        Edit::Undo => "undo",
        Edit::Redo => "redo",
        Edit::Cut => "cut",
        Edit::Copy => "copy",
        Edit::Paste => "paste",
        Edit::PasteAndMatchStyle => "pasteAndMatchStyle",
        Edit::Delete => "delete",
        Edit::SelectAll => "selectAll",
    };
    // WebView2 has no call for these; the protocol's key event carries the editor's own commands.
    let press = serde_json::json!({ "type": "keyDown", "commands": [command] }).to_string();
    window.with_webview(move |webview| {
        let Some(webview) = webview.downcast_ref::<tauri_runtime_wry::Webview>() else { return };
        let done = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: on the web view's own thread, with texts that outlive the call.
        let pressed = unsafe {
            webview.controller().CoreWebView2().and_then(|view| view.CallDevToolsProtocolMethod(&windows::core::HSTRING::from("Input.dispatchKeyEvent"), &windows::core::HSTRING::from(press), &done))
        };
        if let Err(error) = pressed {
            eprintln!("ade: the editing command {command}: {error}");
        }
    })
}
