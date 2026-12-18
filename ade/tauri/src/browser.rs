//! Browser tabs own a separate CEF webview beneath the address bar.
use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::store::{self, Store};
use cef::{CefString, ImplBrowser, ImplBrowserHost};
use serde::{Deserialize, Serialize};
use tauri::{
    Emitter, LogicalPosition, LogicalSize, Manager, Rect, State, Url, Webview, WebviewUrl,
    webview::{NewWindowResponse, WebviewBuilder},
};
use tauri_runtime_cef::{FrameEventKind, WebviewBuilderCefExt};

#[derive(Serialize)]
pub struct LocalServer {
    port: u16,
    command: String,
}

#[tauri::command]
pub async fn browser_servers(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<LocalServer>, String> {
    let session = store.lock().unwrap().session(&id).ok_or("Unknown session")?;
    if ade_core::agents::attaches(&session.command) && ade_core::agents::attach::host(&session.command).is_some() {
        return Ok(Vec::new());
    }
    let dir = session.cwd;
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(dir);
        let path = path.canonicalize().unwrap_or(path);
        ade_core::ports::listening(&path).into_iter().filter(|server| server.pid != std::process::id()).map(|server| LocalServer { port: server.port, command: server.command }).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_recent(store: State<Mutex<Store>>) -> Result<Vec<String>, String> {
    Ok(store::read_json(&store.lock().unwrap().root.join("browser.json"))?.unwrap_or_default())
}

fn remember(store: &Mutex<Store>, address: &str) -> Result<(), String> {
    let store = store.lock().unwrap();
    let file = store.root.join("browser.json");
    let mut recent: Vec<String> = store::read_json(&file)?.unwrap_or_default();
    if recent.first().is_some_and(|first| first == address) {
        return Ok(());
    }
    recent.retain(|url| url != address);
    recent.insert(0, address.to_owned());
    recent.truncate(12);
    store::write_json(&file, &serde_json::json!(recent))
}

#[derive(Deserialize)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    fn rect(self) -> Result<Rect, String> {
        if ![self.x, self.y, self.width, self.height].iter().all(|n| n.is_finite()) || self.width < 1. || self.height < 1. {
            return Err("Invalid preview bounds".into());
        }
        Ok(Rect { position: LogicalPosition::new(self.x, self.y).into(), size: LogicalSize::new(self.width, self.height).into() })
    }
}

fn label(parent: &Webview, id: &str) -> Result<String, String> {
    if parent.label() != parent.window().label() || id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err("Unknown browser tab".into());
    }
    Ok(format!("preview-{}-{id}", parent.label()))
}

fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !matches!(host.trim_end_matches('.'), "tauri.localhost" | "ipc.localhost" | "asset.localhost"))
}

#[tauri::command]
pub async fn browser_open(webview: Webview, id: String, address: String, bounds: Bounds) -> Result<(), String> {
    let label = label(&webview, &id)?;
    let pages = webview.state::<crate::local_page::LocalPages>();
    let url = match pages.open(webview.window().label(), &label, &address)? {
        Some(local) => local,
        None => {
            let url = Url::parse(&address).map_err(|e| e.to_string())?;
            if crate::local_page::is_local(&url) {
                return Err("Enter the path to the local file".into());
            }
            url
        }
    };
    if !allowed(&url) {
        return Err("Enter an HTTP or HTTPS address".into());
    }
    if let Some(child) = webview.get_webview(&label) {
        return child.navigate(url).map_err(|e| e.to_string());
    }
    let parent = webview.window();
    let (events, receiver) = async_channel::unbounded::<(&'static str, String)>();
    let app = webview.app_handle().clone();
    let target = tauri::EventTarget::webview(webview.label());
    // Frame callbacks run on CEF's UI thread. Deliver notifications in order off that thread.
    let tab = label.clone();
    tauri::async_runtime::spawn(async move {
        while let Ok((kind, url)) = receiver.recv().await {
            let url = if let Ok(local) = Url::parse(&url)
                && crate::local_page::is_local(&local)
            {
                let Some(address) = app.state::<crate::local_page::LocalPages>().address(&tab, &local) else { continue };
                address
            } else {
                url
            };
            if kind == "committed"
                && let Err(error) = remember(&app.state::<Mutex<Store>>(), &url)
            {
                eprintln!("ade: {error}");
            }
            let _ = app.emit_to(target.clone(), "browser-location", (&id, kind, url));
        }
    });
    let child = WebviewBuilder::new(label, WebviewUrl::External(url)).bounds(bounds.rect()?).on_navigation(allowed).on_new_window(|_, _| NewWindowResponse::Deny).on_frame_event(move |event| {
        if !event.is_main {
            return;
        }
        let (kind, url) = match event.kind {
            FrameEventKind::DocumentCommitted { url } => ("committed", url),
            FrameEventKind::NavigationFailed { url } => ("failed", url),
            FrameEventKind::NavigationStarted { url } => ("started", url),
            FrameEventKind::AddressChanged { url } => ("address", url),
            _ => return,
        };
        if allowed(&url) {
            let _ = events.try_send((kind, url.to_string()));
        }
    });
    parent.add_child(child).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_place(webview: Webview, id: String, bounds: Option<Bounds>) -> Result<(), String> {
    let Some(child) = webview.get_webview(&label(&webview, &id)?) else { return Ok(()) };
    if let Some(bounds) = bounds { child.set_bounds(bounds.rect()?).and_then(|_| child.show()) } else { child.hide() }.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Back,
    Forward,
    Reload,
    Close,
    Zoom(f64),
    Find { text: String, forward: bool, next: bool },
}

#[tauri::command]
pub async fn browser_action(webview: Webview, id: String, action: Action) -> Result<(), String> {
    let tab = label(&webview, &id)?;
    if matches!(action, Action::Close) {
        webview.state::<crate::local_page::LocalPages>().close(&tab);
    }
    let Some(child) = webview.get_webview(&tab) else { return Ok(()) };
    match action {
        Action::Back => child.go_back(),
        Action::Forward => child.go_forward(),
        Action::Reload => child.reload(),
        Action::Close => child.close(),
        Action::Find { text, forward, next } => child.with_webview(move |platform| {
            if let Some(host) = platform.downcast_ref::<tauri_runtime_cef::Webview>().and_then(|view| view.browser().host()) {
                if text.is_empty() {
                    host.stop_finding(1);
                } else {
                    host.find(Some(&CefString::from(text.as_str())), forward.into(), 0, next.into());
                }
            }
        }),
        Action::Zoom(scale) => child.set_zoom(scale.clamp(0.5, 2.)),
    }
    .map_err(|e| e.to_string())
}
