//! The browser an agent's session shares with the user: T3 Code's `preview_*` tools over tabs of the main window. A
//! session gets them as an MCP server (`mcp`) when it starts with "Agent browser access" on, for the device or for its
//! project; turning that off leaves a session that has them alone until it starts again.
//!
//! A tab an agent opened is a browser tab like the user's own, in the user's profile, that one session drives. The
//! window's page shows it and lets the user take it: from then on the session may look and wait but not act, and what
//! it knew of the page is stale. A session reaches its own tabs only, never the user's or another session's.

mod act;
mod dialogs;
pub mod mcp;
pub mod tools;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use ade_core::store::{SessionMeta, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Emitter as _, EventTarget, Manager as _, State, Webview};

use super::cdp::Cdp;
use super::{BrowserBounds, BrowserState, Browsers, own_window, policy};
use crate::linked_hosts::secret;

/// The window whose page shows the tabs.
pub const WINDOW: &str = "main";
/// Every tab an agent has, whenever one changes.
const TABS_EVENT: &str = "agent-browsers";
/// A tab the agent wants the user to see.
const SHOW_EVENT: &str = "agent-browser-show";
/// The window's page starts or ends a recording of a tab.
const RECORD_EVENT: &str = "agent-browser-record";

const DENIED: &str = "This session cannot use the shared browser. Start a new one with Agent browser access on in Settings → Browser.";
const HUMAN: &str = "A human controls this browser tab. Wait until they release control.";
const DIALOG: &str = "A browser dialog is pending. Read preview_status and resolve it with preview_dialog.";
const INTERRUPTED: &str = "Browser control changed. Take a fresh snapshot before trying again.";
const CLOSED: &str = "This browser tab is closed. Call preview_open.";
/// Open tabs a session may have.
const MAX_TABS: usize = 10;
/// Entries of the console, the network and the actions a snapshot reports at most.
const MAX_ENTRIES: usize = 200;

/// The protocol events a tab of an agent follows beside a tab's own.
const HEARD: [&str; 12] = [
    "Page.javascriptDialogOpening",
    "Page.javascriptDialogClosed",
    "Page.fileChooserOpened",
    "Page.frameNavigated",
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
    "Log.entryAdded",
    "Network.requestWillBeSent",
    "Network.responseReceived",
    "Network.loadingFailed",
    "Input.dragIntercepted",
    "Inspector.targetCrashed",
];

/// The tabs agents opened, in the order they did, and what the user chose for new ones.
#[derive(Default)]
pub struct Agents {
    key: OnceLock<String>,
    tabs: Mutex<Vec<Arc<AgentTab>>>,
    defaults: Mutex<Defaults>,
}

/// How the user has new tabs start and the profiles there are, as the window's page keeps them (`browser-prefs.ts`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    viewport: Value,
    zoom: f64,
    appearance: super::BrowserAppearance,
    profiles: Vec<ProfileName>,
    default_profile_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ProfileName {
    id: String,
    name: String,
}

impl Default for Defaults {
    fn default() -> Defaults {
        let profile = |id: &str, name: &str| ProfileName { id: id.into(), name: name.into() };
        Defaults {
            viewport: json!({ "kind": "fill" }),
            zoom: 1.,
            appearance: super::BrowserAppearance::System,
            profiles: vec![profile("default", "Default"), profile("incognito", "Incognito")],
            default_profile_id: "default".into(),
        }
    }
}

/// A dialog of the page, which waits for an answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialog {
    #[serde(rename = "type")]
    kind: String,
    message: String,
    default_value: String,
}

/// The file picker a page opened, which waits for `upload`.
#[derive(Clone, Debug)]
struct Chooser {
    multiple: bool,
    node: Value,
}

struct Recording {
    id: String,
    started: String,
    saved: async_channel::Receiver<Result<(String, u64), String>>,
    done: async_channel::Sender<Result<(String, u64), String>>,
}

/// A tab one session opened.
pub struct AgentTab {
    id: String,
    session: String,
    profile: String,
    inner: Mutex<Inner>,
}

struct Inner {
    /// The user has the tab.
    human: bool,
    /// Counts the times the tab changed hands.
    generation: u64,
    /// Counts what makes the refs of a snapshot stale: a new document and a change of hands.
    seq: u64,
    dialog: Option<Dialog>,
    chooser: Option<Chooser>,
    /// What a drag under way carries, once the page started one.
    drag: Option<Value>,
    viewport: Value,
    /// Where the window's page shows the tab, or where it last did.
    bounds: BrowserBounds,
    shown: bool,
    console: VecDeque<Value>,
    network: VecDeque<(String, Value)>,
    /// Why the page's own document did not load.
    failure: Option<String>,
    actions: VecDeque<Value>,
    recording: Option<Recording>,
    /// When the session last used the tab, for the one it means without saying which.
    used: std::time::Instant,
}

/// What the window's page knows of an agent's tab beside its `BrowserState`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentBrowser {
    tab: String,
    session: String,
    profile: String,
    human: bool,
    generation: u64,
    dialog: Option<Dialog>,
    viewport: Value,
}

/// Keeps the newest `MAX_ENTRIES`.
fn push<T>(entries: &mut VecDeque<T>, entry: T) {
    if entries.len() == MAX_ENTRIES {
        entries.pop_front();
    }
    entries.push_back(entry);
}

fn now() -> String {
    jiff::Timestamp::now().round(jiff::Unit::Millisecond).unwrap_or_default().to_string()
}

/// A page may write megabytes to its console, or load them from a `data:` address.
fn cut(text: &str, most: usize) -> String {
    if text.starts_with("data:") {
        return text.split(',').next().unwrap_or("data:").chars().take(100).collect();
    }
    if text.len() <= most { text.to_string() } else { format!("{}…", &text[..text.floor_char_boundary(most)]) }
}

impl AgentTab {
    pub(super) fn new(id: &str, session: &str, profile: &str, viewport: Value) -> AgentTab {
        AgentTab {
            id: id.into(),
            session: session.into(),
            profile: profile.into(),
            inner: Mutex::new(Inner {
                human: false,
                generation: 0,
                seq: 0,
                dialog: None,
                chooser: None,
                drag: None,
                viewport,
                bounds: BrowserBounds::beside(),
                shown: false,
                console: VecDeque::new(),
                network: VecDeque::new(),
                failure: None,
                actions: VecDeque::new(),
                recording: None,
                used: std::time::Instant::now(),
            }),
        }
    }

    fn view(&self) -> AgentBrowser {
        let inner = self.inner.lock().unwrap();
        AgentBrowser {
            tab: self.id.clone(),
            session: self.session.clone(),
            profile: self.profile.clone(),
            human: inner.human,
            generation: inner.generation,
            dialog: inner.dialog.clone(),
            viewport: inner.viewport.clone(),
        }
    }

    /// Hands the tab to the user or back to the session. Says whether that changed anything.
    fn hand(&self, human: bool) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if inner.human == human {
            return false;
        }
        inner.human = human;
        inner.generation += 1;
        inner.seq += 1;
        inner.chooser = None;
        true
    }

    /// What a session may do now: nothing while the user has the tab or a dialog holds the page.
    fn free(&self) -> Result<u64, String> {
        let inner = self.inner.lock().unwrap();
        if inner.human {
            return Err(HUMAN.into());
        }
        if inner.dialog.is_some() {
            return Err(DIALOG.into());
        }
        Ok(inner.generation)
    }

    /// A dialog holds the page.
    pub(super) fn held(&self) -> bool {
        self.inner.lock().unwrap().dialog.is_some()
    }

    /// The window's page placed the tab, or took it off the screen: then it goes on out of sight, since a hidden view
    /// draws nothing and the agent would see nothing.
    pub(super) fn place(&self, bounds: Option<BrowserBounds>) -> BrowserBounds {
        let mut inner = self.inner.lock().unwrap();
        inner.shown = bounds.is_some();
        if let Some(bounds) = bounds {
            inner.bounds = bounds;
            return bounds;
        }
        inner.bounds.out_of_sight()
    }

    /// One of the tab's protocol events, on CEF's thread. Says whether the window's page has something new to show.
    pub(super) fn heard(&self, method: &str, params: &[u8], cdp: &Cdp) -> bool {
        if !HEARD.contains(&method) {
            return false;
        }
        let Ok(params) = serde_json::from_slice::<Value>(params) else { return false };
        let mut inner = self.inner.lock().unwrap();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        match method {
            "Page.javascriptDialogOpening" => {
                let message = cut(&text(&params["message"]), 4_000);
                inner.dialog = Some(Dialog { kind: text(&params["type"]), message, default_value: text(&params["defaultPrompt"]) });
                drop(inner);
                // The page answers nothing until the dialog is gone, the click that opened it included.
                cdp.interrupt(DIALOG);
                return true;
            }
            "Page.javascriptDialogClosed" => return inner.dialog.take().is_some(),
            "Page.fileChooserOpened" => {
                inner.chooser = Some(Chooser { multiple: params["mode"] == "selectMultiple", node: params["backendNodeId"].clone() });
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                inner.seq += 1;
                inner.chooser = None;
                if params["frame"]["unreachableUrl"].is_null() {
                    inner.failure = None;
                }
            }
            "Runtime.consoleAPICalled" => {
                let said: Vec<String> = params["args"].as_array().into_iter().flatten().map(spoken).collect();
                let entry = json!({ "level": params["type"], "text": cut(&said.join(" "), 2_000), "timestamp": now(), "source": "console" });
                push(&mut inner.console, entry);
            }
            "Runtime.exceptionThrown" => {
                let detail = &params["exceptionDetails"];
                let said = detail["exception"]["description"].as_str().or_else(|| detail["text"].as_str()).unwrap_or("Uncaught error");
                push(&mut inner.console, json!({ "level": "error", "text": cut(said, 2_000), "timestamp": now(), "source": "exception" }));
            }
            "Log.entryAdded" => {
                let entry = &params["entry"];
                push(&mut inner.console, json!({ "level": entry["level"], "text": cut(&text(&entry["text"]), 2_000), "timestamp": now(), "source": entry["source"] }));
            }
            "Network.requestWillBeSent" => {
                let entry = json!({ "url": cut(&text(&params["request"]["url"]), 2_000), "method": params["request"]["method"], "status": null, "failed": false, "timestamp": now() });
                push(&mut inner.network, (text(&params["requestId"]), entry));
            }
            "Network.responseReceived" => {
                let id = text(&params["requestId"]);
                if let Some((_, entry)) = inner.network.iter_mut().rev().find(|(known, _)| *known == id) {
                    let status = params["response"]["status"].as_u64().unwrap_or_default();
                    entry["status"] = json!(status);
                    entry["failed"] = json!(status >= 400);
                }
            }
            "Network.loadingFailed" => {
                let id = text(&params["requestId"]);
                if params["type"] == "Document" && params["canceled"] != true {
                    inner.failure = Some(text(&params["errorText"]));
                }
                if let Some((_, entry)) = inner.network.iter_mut().rev().find(|(known, _)| *known == id) {
                    entry["failed"] = json!(true);
                    entry["errorText"] = params["errorText"].clone();
                }
            }
            "Input.dragIntercepted" => inner.drag = Some(params["data"].clone()),
            "Inspector.targetCrashed" => return inner.dialog.take().is_some(),
            _ => {}
        }
        false
    }
}

/// A console argument as the console prints it.
fn spoken(argument: &Value) -> String {
    match &argument["value"] {
        Value::String(text) => text.clone(),
        Value::Null => argument["unserializableValue"].as_str().or_else(|| argument["description"].as_str()).unwrap_or(argument["type"].as_str().unwrap_or("null")).to_string(),
        value => value.to_string(),
    }
}

fn agents(app: &AppHandle) -> &Agents {
    &app.state::<Browsers>().inner().agents
}

fn emit(app: &AppHandle) {
    let all: Vec<AgentBrowser> = agents(app).tabs.lock().unwrap().iter().map(|tab| tab.view()).collect();
    let _ = app.emit_to(EventTarget::webview(WINDOW), TABS_EVENT, all);
}

/// The tab changed on its own: a dialog opened or closed.
pub(super) fn changed(app: &AppHandle) {
    emit(app);
}

/// The tab closed, whoever closed it. Its recording ends with what it has.
pub(super) fn closed(app: &AppHandle, id: &str) {
    let gone = {
        let mut tabs = agents(app).tabs.lock().unwrap();
        tabs.iter().position(|tab| tab.id == id).map(|at| tabs.remove(at))
    };
    if gone.is_some() {
        emit(app);
    }
}

/// The main window closed with every tab in it.
pub(super) fn forget_window(browsers: &Browsers, window: &str) {
    if window == WINDOW {
        browsers.agents.tabs.lock().unwrap().clear();
    }
}

/// Which sessions may have the shared browser at all: one on this computer that is not private, and no bot, which has a
/// browser to itself.
fn eligible(meta: &SessionMeta) -> bool {
    !meta.private && !meta.archived && meta.bot.is_empty() && meta.remote_host().is_none()
}

/// "Agent browser access" for the project of `meta`.
pub fn access(store: &Store, meta: &SessionMeta) -> bool {
    store.settings(Some(meta.project())).enable_agent_browser_access
}

/// The secret this store's sessions are known by. It outlives the app, as an Agent CLI session's server does.
fn key(root: &Path) -> Result<String, String> {
    let path = root.join("browser-key");
    if let Ok(kept) = std::fs::read_to_string(&path)
        && secret::Token::presented(&kept).is_some()
    {
        return Ok(kept);
    }
    let made = secret::token()?;
    crate::environments::config::write_private(&path, made.expose())?;
    Ok(made.expose().to_string())
}

/// What a session shows to be itself: its id and a proof only this app can make.
fn token(key: &str, session: &str) -> String {
    format!("{session}.{}", secret::proof(&secret::digest(key), &format!("agent-browser:{session}")))
}

fn session_of(key: &str, token: &str) -> Option<String> {
    let (session, _) = token.rsplit_once('.')?;
    secret::same(&self::token(key, session), token).then(|| session.to_string())
}

/// The MCP server a starting session gets, when it may have the browser. The store is the caller's: it may hold its lock.
pub fn agent_mcp_server(app: &AppHandle, store: &Store, meta: &SessionMeta) -> Option<Value> {
    if !eligible(meta) || !access(store, meta) {
        return None;
    }
    let key = app.try_state::<Browsers>()?.inner().agents.key.get()?.clone();
    let exe = std::env::current_exe().ok()?;
    Some(mcp::server(&exe, &mcp::socket_path(&store.root), &token(&key, &meta.id)))
}

/// Answers the bridges of the sessions. Called once, from setup.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let root = super::store_root(app).ok_or("Agent's store is not open.")?;
    let key = key(&root)?;
    let handle = app.clone();
    crate::linked_hosts::mcp::listen(&mcp::socket_path(&root), move |token, tool, input| call(&handle, &token, &tool, &input)).map_err(|error| error.to_string())?;
    let _ = agents(app).key.set(key);
    Ok(())
}

fn call(app: &AppHandle, token: &str, tool: &str, input: &Value) -> Result<Value, String> {
    let session = agents(app).key.get().and_then(|key| session_of(key, token)).ok_or(DENIED)?;
    let meta = app.state::<Mutex<Store>>().lock().unwrap().session(&session).ok_or(DENIED)?;
    if !eligible(&meta) {
        return Err(DENIED.into());
    }
    tools::check(tool, input)?;
    act::run(app, &session, tool, input)
}

/// What the window's page does with an agent's tab.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AgentBrowserAction {
    /// The user takes the tab, or hands it back.
    Control { human: bool },
    /// The user answers the page's dialog.
    #[serde(rename_all = "camelCase")]
    Dialog { accept: bool, prompt_text: Option<String> },
    /// The user gave the page another size.
    Viewport { setting: Value },
    /// A recording ended without a file.
    Unrecorded { error: String },
}

/// The tabs agents have, and what new ones start with from now on.
#[tauri::command]
pub fn agent_browsers(webview: Webview, browsers: State<Browsers>, defaults: Defaults) -> Result<Vec<AgentBrowser>, String> {
    own_window(&webview)?;
    *browsers.agents.defaults.lock().unwrap() = defaults;
    Ok(browsers.agents.tabs.lock().unwrap().iter().map(|tab| tab.view()).collect())
}

fn tab(browsers: &Browsers, id: &str) -> Result<Arc<AgentTab>, String> {
    browsers.agents.tabs.lock().unwrap().iter().find(|tab| tab.id == id).cloned().ok_or_else(|| "This tab has closed.".into())
}

/// An agent's tab as the window's page finds it: the tab opened before the page heard of it.
#[tauri::command]
pub fn agent_browser_state(webview: Webview, browsers: State<Browsers>, id: String) -> Result<BrowserState, String> {
    let known = browsers.get(&policy::tab_label(&own_window(&webview)?, &id)?).ok_or("This tab has closed.")?;
    let view = known.inner.lock().unwrap().view.clone();
    Ok(view)
}

#[tauri::command]
pub async fn agent_browser_action(webview: Webview, browsers: State<'_, Browsers>, id: String, action: AgentBrowserAction) -> Result<(), String> {
    let (native, child) = super::tab_of(&webview, &browsers, &id)?;
    let agent = tab(&browsers, &id)?;
    let app = webview.app_handle();
    match action {
        AgentBrowserAction::Control { human } => {
            if !agent.hand(human) {
                return Ok(());
            }
            // Whatever the session was doing stops here.
            native.cdp.interrupt(INTERRUPTED);
            // While the user has the tab its file picker is the system's own.
            let picker = json!({ "enabled": !human });
            native.cdp.call(&child, "Page.setInterceptFileChooserDialog", picker).await?;
        }
        AgentBrowserAction::Dialog { accept, prompt_text } => {
            native.cdp.call(&child, "Page.handleJavaScriptDialog", json!({ "accept": accept, "promptText": prompt_text.unwrap_or_default() })).await?;
        }
        AgentBrowserAction::Viewport { setting } => agent.inner.lock().unwrap().viewport = setting,
        AgentBrowserAction::Unrecorded { error } => {
            if let Some(recording) = &agent.inner.lock().unwrap().recording {
                let _ = recording.done.try_send(Err(error));
            }
            return Ok(());
        }
    }
    emit(app);
    Ok(())
}

/// Keeps the recording the window's page made of an agent's tab, for the session to read. The header names the tab.
#[tauri::command(async)]
pub fn agent_browser_recorded(webview: Webview, browsers: State<Browsers>, request: Request) -> Result<(), String> {
    own_window(&webview)?;
    let agent = tab(&browsers, request.headers().get("tab").and_then(|tab| tab.to_str().ok()).unwrap_or_default())?;
    let InvokeBody::Raw(bytes) = request.body() else { return Err("The recording must contain video data.".into()) };
    let root = super::store_root(webview.app_handle()).ok_or("Agent's store is not open.")?;
    let saved = act::artifacts(&root).and_then(|folder| super::recording::save(&folder, bytes)).map(|path| (path, bytes.len() as u64));
    if let Some(recording) = &agent.inner.lock().unwrap().recording {
        let _ = recording.done.try_send(saved);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> AgentTab {
        AgentTab::new("t", "s", "default", json!({ "kind": "fill" }))
    }

    fn hear(tab: &AgentTab, method: &str, params: Value) -> bool {
        tab.heard(method, params.to_string().as_bytes(), &Cdp::default())
    }

    #[test]
    fn a_token_is_one_sessions_and_outlives_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let secret = key(dir.path()).unwrap();
        assert_eq!(key(dir.path()).unwrap(), secret, "a second start of the app knows the sessions of the first");
        let mine = token(&secret, "one.two");
        assert_eq!(session_of(&secret, &mine).as_deref(), Some("one.two"));
        let proof = mine.rsplit_once('.').unwrap().1;
        assert_eq!(session_of(&secret, &format!("other.{proof}")), None, "a proof names its session");
        assert_eq!(session_of("another key", &mine), None);
        assert_eq!(session_of(&secret, ""), None);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join("browser-key")).unwrap().permissions()) & 0o777, 0o600);
    }

    #[test]
    fn a_session_acts_until_the_user_takes_the_tab_and_its_refs_do_not_come_back() {
        let tab = tab();
        assert_eq!(tab.free(), Ok(0));
        let before = tab.inner.lock().unwrap().seq;
        assert!(tab.hand(true) && !tab.hand(true));
        assert_eq!(tab.free(), Err(HUMAN.into()));
        assert!(tab.hand(false));
        assert_eq!(tab.free(), Ok(2));
        assert!(tab.inner.lock().unwrap().seq > before);
        let seq = tab.inner.lock().unwrap().seq;
        hear(&tab, "Page.frameNavigated", json!({ "frame": { "id": "f", "parentId": "main" } }));
        assert_eq!(tab.inner.lock().unwrap().seq, seq, "a frame's page keeps the main one's refs");
        hear(&tab, "Page.frameNavigated", json!({ "frame": { "id": "main" } }));
        assert_eq!(tab.inner.lock().unwrap().seq, seq + 1);
    }

    #[test]
    fn a_dialog_holds_the_tab_until_it_closes() {
        let tab = tab();
        assert!(hear(&tab, "Page.javascriptDialogOpening", json!({ "type": "prompt", "message": "Name?", "defaultPrompt": "Ana" })));
        assert_eq!(tab.free(), Err(DIALOG.into()));
        assert_eq!(serde_json::to_value(tab.view().dialog).unwrap(), json!({ "type": "prompt", "message": "Name?", "defaultValue": "Ana" }));
        assert!(hear(&tab, "Page.javascriptDialogClosed", json!({ "result": true })));
        assert_eq!(tab.free(), Ok(0));
        assert!(!hear(&tab, "Page.javascriptDialogClosed", json!({ "result": true })));
    }

    #[test]
    fn the_console_and_the_network_are_kept_short_and_without_data_addresses() {
        let tab = tab();
        for at in 0..MAX_ENTRIES + 5 {
            hear(&tab, "Runtime.consoleAPICalled", json!({ "type": "log", "args": [{ "type": "string", "value": "n" }, { "type": "number", "value": at }] }));
        }
        hear(&tab, "Network.requestWillBeSent", json!({ "requestId": "1", "request": { "url": "https://a.test/", "method": "GET" } }));
        hear(&tab, "Network.responseReceived", json!({ "requestId": "1", "response": { "status": 404 } }));
        hear(&tab, "Network.requestWillBeSent", json!({ "requestId": "2", "request": { "url": "data:image/png;base64,AAAA", "method": "GET" } }));
        hear(&tab, "Network.loadingFailed", json!({ "requestId": "2", "type": "Document", "errorText": "net::ERR_FAILED" }));
        let inner = tab.inner.lock().unwrap();
        assert_eq!((inner.console.len(), inner.console.back().unwrap()["text"].clone()), (MAX_ENTRIES, json!(format!("n {}", MAX_ENTRIES + 4))));
        assert_eq!((inner.network[0].1["status"].clone(), inner.network[0].1["failed"].clone()), (json!(404), json!(true)));
        assert_eq!(inner.network[1].1["url"], "data:image/png;base64");
        assert_eq!(inner.failure.as_deref(), Some("net::ERR_FAILED"));
    }

    #[test]
    fn a_tab_out_of_sight_keeps_the_size_it_was_shown_at() {
        let tab = tab();
        let place: BrowserBounds = serde_json::from_value(json!({ "x": 500, "y": 80, "width": 640, "height": 480 })).unwrap();
        tab.place(Some(place));
        assert!(tab.inner.lock().unwrap().shown);
        let away = format!("{:?}", tab.place(None));
        assert!(away.contains("width: 640") && away.contains("x: -10000"), "{away}");
        assert!(!tab.inner.lock().unwrap().shown);
    }

    #[test]
    fn a_private_a_remote_an_archived_and_a_bots_session_have_no_shared_browser() {
        let meta = |change: fn(&mut SessionMeta)| {
            let mut meta = SessionMeta { id: "a".into(), cwd: "/tmp".into(), command: vec!["codex".into()], ..SessionMeta::default() };
            change(&mut meta);
            eligible(&meta)
        };
        assert!(meta(|_| {}));
        assert!(!meta(|meta| meta.private = true));
        assert!(!meta(|meta| meta.archived = true));
        assert!(!meta(|meta| meta.bot = "one".into()));
        assert!(!meta(|meta| meta.command = ["agent", "serve", "--on", "lab"].map(String::from).to_vec()));
    }
}
