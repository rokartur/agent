//! Browser tabs own a separate CEF webview beneath the address bar.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ade_core::store::{self, Store};
use base64::Engine as _;
use cef::{CefString, ImplBrowser, ImplBrowserHost};
use serde::{Deserialize, Serialize};
use tauri::{
    Emitter, LogicalPosition, LogicalSize, Manager, Rect, State, Url, Webview, WebviewUrl,
    webview::{NewWindowResponse, WebviewBuilder},
};
use tauri_runtime_cef::{FrameEventKind, WebviewBuilderCefExt};

#[derive(Default)]
pub struct BrowserDesign(Mutex<HashMap<String, Arc<Mutex<Option<String>>>>>);

#[derive(Deserialize)]
struct PickedBox {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize)]
struct DesignPick {
    url: String,
    selector: String,
    html: String,
    styles: BTreeMap<String, String>,
    rect: PickedBox,
}

impl DesignPick {
    fn note(&self) -> String {
        let PickedBox { x, y, width, height } = self.rect;
        let mut note =
            format!("The user picked this element in the browser preview of {}.\n\nSelector: `{}`\nBox: {width:.0} x {height:.0} at {x:.0}, {y:.0}\n\nComputed styles:\n", self.url, self.selector);
        for (property, value) in &self.styles {
            note.push_str(&format!("  {property}: {value}\n"));
        }
        note.push_str(&format!("\nHTML:\n```html\n{}\n```\n", self.html));
        note
    }
}

fn design_script(nonce: &str) -> String {
    format!(
        r##"(() => {{
  const NONCE = {nonce_json};
  const PROPERTIES = [
    "display", "position", "top", "right", "bottom", "left", "width", "height", "margin", "padding", "border",
    "border-radius", "box-sizing", "color", "background-color", "background-image", "font-family", "font-size",
    "font-weight", "line-height", "letter-spacing", "text-align", "opacity", "z-index", "overflow", "flex-direction",
    "justify-content", "align-items", "gap", "grid-template-columns", "box-shadow", "transform",
  ];
  const toBase64Url = (text) => {{
    const bytes = new TextEncoder().encode(text);
    let binary = "";
    for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
    return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }};
  if (window.__adeDesign) window.__adeDesign.stop();
  const outline = document.createElement("div");
  outline.style.cssText =
    "position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #3b82f6;background:rgba(59,130,246,.12);display:none";
  const selector = (element) => {{
    const parts = [];
    while (element && element.nodeType === 1 && element !== document.documentElement) {{
      if (element.id) {{
        parts.unshift("#" + CSS.escape(element.id));
        break;
      }}
      let part = element.tagName.toLowerCase();
      const same = Array.from(element.parentNode.children).filter((child) => child.tagName === element.tagName);
      if (same.length > 1) part += `:nth-of-type(${{same.indexOf(element) + 1}})`;
      parts.unshift(part);
      element = element.parentElement;
    }}
    return parts.join(" > ");
  }};
  const over = (event) => {{
    const box = event.target.getBoundingClientRect();
    Object.assign(outline.style, {{ display: "block", left: `${{box.left}}px`, top: `${{box.top}}px`, width: `${{box.width}}px`, height: `${{box.height}}px` }});
  }};
  const click = (event) => {{
    event.preventDefault();
    event.stopPropagation();
    const element = event.target;
    const box = element.getBoundingClientRect();
    const computed = getComputedStyle(element);
    const styles = {{}};
    for (const property of PROPERTIES) styles[property] = computed.getPropertyValue(property);
    stop();
    const design = {{
      url: location.href,
      selector: selector(element),
      html: element.outerHTML.slice(0, 4000),
      styles,
      rect: {{ x: box.left, y: box.top, width: box.width, height: box.height }},
    }};
    const link = document.createElement("a");
    link.href = `https://ade-design.invalid/${{NONCE}}#${{toBase64Url(JSON.stringify(design))}}`;
    link.click();
  }};
  const start = () => {{
    document.documentElement.appendChild(outline);
    addEventListener("mouseover", over, true);
    addEventListener("click", click, true);
  }};
  const stop = () => {{
    outline.remove();
    removeEventListener("mouseover", over, true);
    removeEventListener("click", click, true);
  }};
  window.__adeDesign = {{ start, stop }};
  start();
}})();"##,
        nonce_json = serde_json::to_string(nonce).unwrap()
    )
}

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
    let nonce = Arc::new(Mutex::new(None::<String>));
    webview.state::<BrowserDesign>().0.lock().unwrap().insert(label.clone(), nonce.clone());
    // Frame callbacks run on CEF's UI thread. Deliver notifications in order off that thread.
    let tab = label.clone();
    let emit_app = app.clone();
    let emit_target = target.clone();
    let emit_id = id.clone();
    tauri::async_runtime::spawn(async move {
        while let Ok((kind, url)) = receiver.recv().await {
            let url = if let Ok(local) = Url::parse(&url)
                && crate::local_page::is_local(&local)
            {
                let Some(address) = emit_app.state::<crate::local_page::LocalPages>().address(&tab, &local) else { continue };
                address
            } else {
                url
            };
            if kind == "committed"
                && let Err(error) = remember(&emit_app.state::<Mutex<Store>>(), &url)
            {
                eprintln!("ade: {error}");
            }
            let _ = emit_app.emit_to(emit_target.clone(), "browser-location", (&emit_id, kind, url));
        }
    });
    let nav_tab = label.clone();
    let child = WebviewBuilder::new(label, WebviewUrl::External(url))
        .bounds(bounds.rect()?)
        .on_navigation(move |url| {
            if url.host_str() == Some("ade-design.invalid") {
                let expected = nonce.lock().unwrap().clone();
                if let Some(expected) = expected
                    && url.path().strip_prefix('/') == Some(expected.as_str())
                    && let Some(fragment) = url.fragment()
                    && let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(fragment)
                    && let Ok(mut pick) = serde_json::from_slice::<DesignPick>(&bytes)
                {
                    *nonce.lock().unwrap() = None;
                    if let Ok(local) = Url::parse(&pick.url)
                        && crate::local_page::is_local(&local)
                        && let Some(address) = app.state::<crate::local_page::LocalPages>().address(&nav_tab, &local)
                    {
                        pick.url = address;
                    }
                    let note = pick.note();
                    let name = format!("design-{}.md", store::now_ms());
                    let encoded = base64::engine::general_purpose::STANDARD.encode(note.as_bytes());
                    let _ = app.emit_to(target.clone(), "browser-design-pick", (&id, pick.selector, name, encoded));
                }
                return false;
            }
            allowed(url)
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_frame_event(move |event| {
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
    Design(bool),
    Find { text: String, forward: bool, next: bool },
}

#[tauri::command]
pub async fn browser_action(webview: Webview, id: String, action: Action) -> Result<(), String> {
    let tab = label(&webview, &id)?;
    if matches!(action, Action::Close) {
        webview.state::<crate::local_page::LocalPages>().close(&tab);
        webview.state::<BrowserDesign>().0.lock().unwrap().remove(&tab);
    }
    let Some(child) = webview.get_webview(&tab) else { return Ok(()) };
    match action {
        Action::Back => child.go_back(),
        Action::Forward => child.go_forward(),
        Action::Reload => child.reload(),
        Action::Close => child.close(),
        Action::Design(on) => {
            let slot = webview.state::<BrowserDesign>().0.lock().unwrap().get(&tab).cloned();
            if on {
                let token = uuid::Uuid::new_v4().simple().to_string();
                if let Some(slot) = slot {
                    *slot.lock().unwrap() = Some(token.clone());
                }
                child.eval(&design_script(&token))
            } else {
                if let Some(slot) = slot {
                    *slot.lock().unwrap() = None;
                }
                child.eval("window.__adeDesign && window.__adeDesign.stop()")
            }
        }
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
