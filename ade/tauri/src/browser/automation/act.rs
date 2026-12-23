//! What each tool of an agent's browser does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};
use tauri::async_runtime::block_on;
use tauri::{AppHandle, Emitter as _, EventTarget, Manager as _, Url};

use super::super::page::{self, Page};
use super::super::{
    BLANK, BrowserAddress, BrowserAppearance, BrowserBounds, BrowserOpening, BrowserProblem, BrowserState, Browsers, Tab, agent_page, appear, cdp, open_tab, policy, store_root, tab_of,
};
use super::{AgentTab, CLOSED, DIALOG, INTERRUPTED, MAX_TABS, RECORD_EVENT, Recording, SHOW_EVENT, WINDOW, agents, now, push, tools};

/// The functions the tools call in a page.
const PAGE: &str = include_str!("page.js");
const WORLD: &str = "ade-agent";
/// The longest page text and tree a snapshot gives.
const MAX_TEXT: usize = 20_000;
const MAX_TREE: usize = 60_000;
const MAX_VALUE: usize = 64 << 10;
/// The widest picture an agent is shown.
const MAX_PICTURE: f64 = 1280.;
const POLL: Duration = Duration::from_millis(100);
/// How long the window's page has to write a recording.
const SAVE: Duration = Duration::from_secs(120);

const STALE: &str = "This element ref is stale. Navigation, handoffs, and new snapshots replace refs; take a fresh snapshot and use its refs.";
const NO_TAB: &str = "No browser tab is open in this session. Call preview_open.";
const REQUIRED: &str = "Multiple browser tabs belong to this session. Pass a tabId from preview_open or from the tabs listed by preview_status.";
const MISMATCH: &str = "This browser tab belongs to another agent session. Open your own tab.";
const UNCLAIMED: &str = "This tab has no agent owner. Ask the user to close it in the browser panel.";
const LIMIT: &str = "Too many browser tabs are open. Close one with agent_preview_close, or reuse a tabId from preview_status tabs.";

pub fn run(app: &AppHandle, session: &str, tool: &str, input: &Value) -> Result<Value, String> {
    match tool {
        "preview_open" => return open(app, session, input),
        tools::LIST => return list(app, session, input),
        "preview_status" => {
            // Without a tab, and without saying which of several, it is the one used last.
            return Ok(match target(app, session, input).or_else(|error| latest(app, session).filter(|_| input["tabId"].is_null()).ok_or(error)) {
                Ok(tab) => {
                    follow(app, &tab)?;
                    status(app, &tab)
                }
                Err(_) if input["tabId"].is_null() => {
                    json!({ "available": true, "visible": false, "tabId": null, "url": null, "title": null, "loading": false, "tabs": [], "profiles": profiles(app).0, "defaultProfileId": profiles(app).1 })
                }
                Err(error) => return Err(error),
            });
        }
        _ => {}
    }
    let tab = target(app, session, input)?;
    if tool == tools::CLOSE && tab.by_user {
        return Err(UNCLAIMED.into());
    }
    follow(app, &tab)?;
    tab.inner.lock().unwrap().used = Instant::now();
    let hand = Hand { app, page: Page::new(app, tab.id.clone(), WORLD), tab, input };
    match tool {
        "preview_dialog" => hand.dialog(),
        "preview_snapshot" => hand.snapshot(),
        "preview_wait_for" => hand.wait_for(),
        "preview_navigate" => hand.logged("navigate", |hand| hand.navigate()),
        "preview_resize" => hand.logged("resize", |hand| hand.resize()),
        "preview_set_appearance" => hand.logged("setColorScheme", |hand| hand.appearance()),
        "preview_act" => hand.logged(input["action"].as_str().unwrap_or_default(), |hand| hand.act()),
        "preview_evaluate" => hand.logged("evaluate", |hand| hand.evaluate()),
        "preview_recording_start" => hand.record(),
        "preview_recording_stop" => hand.stop_recording(),
        tools::CLOSE => {
            // A dialog does not keep a tab open.
            if hand.tab.inner.lock().unwrap().human {
                return Err(super::HUMAN.into());
            }
            close(app, &hand.tab.id)?;
            Ok(json!({}))
        }
        other => Err(format!("No tool {other}.")),
    }
}

/// The tabs the session opened, and those the user opened beside its conversation.
fn of_session(app: &AppHandle, session: &str) -> Vec<Arc<AgentTab>> {
    agents(app).tabs.lock().unwrap().iter().filter(|tab| tab.inner.lock().unwrap().session == session).cloned().collect()
}

fn own(app: &AppHandle, session: &str) -> Vec<Arc<AgentTab>> {
    of_session(app, session).into_iter().filter(|tab| !tab.by_user).collect()
}

fn latest(app: &AppHandle, session: &str) -> Option<Arc<AgentTab>> {
    own(app, session).into_iter().max_by_key(|tab| tab.inner.lock().unwrap().used)
}

/// The tab a call means: the one it names, or the session's only one. A session without a tab of its own means the
/// user's, the one on screen first.
fn target(app: &AppHandle, session: &str, input: &Value) -> Result<Arc<AgentTab>, String> {
    if let Some(id) = input["tabId"].as_str() {
        let mine = of_session(app, session).into_iter().find(|tab| tab.id == id);
        let others = || policy::tab_label(WINDOW, id).is_ok_and(|label| app.state::<Browsers>().get(&label).is_some());
        return mine.ok_or_else(|| if others() { MISMATCH.into() } else { CLOSED.into() });
    }
    let mut mine = own(app, session);
    match mine.len() {
        0 => {
            let seen = |tab: &Arc<AgentTab>| {
                let inner = tab.inner.lock().unwrap();
                (inner.shown, inner.used)
            };
            of_session(app, session).into_iter().max_by_key(seen).ok_or_else(|| NO_TAB.into())
        }
        1 => Ok(mine.remove(0)),
        _ => Err(REQUIRED.into()),
    }
}

fn native(app: &AppHandle, id: &str) -> Result<(Arc<Tab>, tauri::Webview), String> {
    let window = app.get_webview(WINDOW).ok_or("The main window is closed. The browser needs it.")?;
    tab_of(&window, &app.state::<Browsers>(), id).map_err(|_| CLOSED.into())
}

fn view(app: &AppHandle, id: &str) -> Option<BrowserState> {
    native(app, id).ok().map(|(tab, _)| tab.inner.lock().unwrap().view.clone())
}

fn close(app: &AppHandle, id: &str) -> Result<(), String> {
    let window = app.get_webview(WINDOW).ok_or(CLOSED)?;
    let label = policy::tab_label(WINDOW, id)?;
    super::super::close_tab(&window, &app.state::<Browsers>(), &app.state(), &label, WINDOW, id);
    Ok(())
}

fn profiles(app: &AppHandle) -> (Vec<Value>, String) {
    let defaults = agents(app).defaults.lock().unwrap();
    let named = defaults.profiles.iter().map(|profile| {
        let mut named = json!({ "id": profile.id, "name": profile.name });
        if profile.id == "incognito" {
            named["incognito"] = json!(true);
        }
        named
    });
    (named.collect(), defaults.default_profile_id.clone())
}

fn owner(tab: &AgentTab) -> &'static str {
    match (tab.inner.lock().unwrap().human, tab.by_user) {
        (true, _) => "human",
        (false, true) => "unclaimed",
        (false, false) => "agent",
    }
}

/// An agent looks at a tab the user opened: from now on the tab says so and is followed as an agent's own.
fn follow(app: &AppHandle, tab: &AgentTab) -> Result<(), String> {
    if std::mem::replace(&mut tab.inner.lock().unwrap().followed, true) {
        return Ok(());
    }
    let begun = native(app, &tab.id).and_then(|(native, child)| {
        block_on(hear(&native, &child))?;
        // A hidden view draws nothing.
        let away = {
            let inner = tab.inner.lock().unwrap();
            (!inner.shown).then(|| inner.bounds.out_of_sight())
        };
        away.map_or(Ok(()), |away| child.set_bounds(away.rect()?).and_then(|()| child.show()).map_err(|error| error.to_string()))
    });
    if begun.is_err() {
        tab.inner.lock().unwrap().followed = false;
    }
    super::emit(app);
    begun
}

/// Turns on what an agent hears of a tab's page.
async fn hear(tab: &Tab, child: &tauri::Webview) -> Result<(), String> {
    super::dialogs::quiet(child)?;
    for domain in ["Page.enable", "Runtime.enable", "Network.enable", "Log.enable"] {
        tab.cdp.call(child, domain, json!({})).await?;
    }
    Ok(())
}

fn status(app: &AppHandle, tab: &AgentTab) -> Value {
    let state = view(app, &tab.id);
    // Read before the page is asked: its events take the same lock on the thread that sends the request.
    let seq = tab.seq();
    let size = if tab.held() { None } else { Page::new(app, tab.id.clone(), WORLD).run(PAGE, &[json!(seq), json!("size")]).ok() };
    let (named, default) = profiles(app);
    let session = tab.inner.lock().unwrap().session.clone();
    let tabs: Vec<Value> = of_session(app, &session)
        .iter()
        .map(|tab| {
            let url = view(app, &tab.id).as_ref().map(address);
            json!({ "tabId": tab.id, "url": url, "owner": owner(tab), "ownedByCaller": !tab.by_user, "visible": tab.inner.lock().unwrap().shown, "profileId": tab.profile })
        })
        .collect();
    let owner = owner(tab);
    let inner = tab.inner.lock().unwrap();
    let mut status = json!({
        "available": true,
        "visible": inner.shown,
        "tabId": tab.id,
        "url": state.as_ref().map(address),
        "title": state.as_ref().map(|state| &state.title),
        "loading": state.as_ref().is_some_and(|state| state.loading),
        "control": { "owner": owner, "ownedByCaller": !tab.by_user, "generation": inner.generation },
        "dialog": inner.dialog,
        "viewportSetting": inner.viewport,
        "fileChooser": inner.chooser.as_ref().map(|chooser| json!({ "multiple": chooser.multiple })),
        "tabs": tabs,
        "profiles": named,
        "defaultProfileId": default,
    });
    if !inner.shown {
        status["notVisibleReason"] = json!("The tab is in the background. The user can open it in the right panel of this session.");
    }
    if let Some(size) = size {
        status["viewport"] = json!({ "width": size["width"], "height": size["height"] });
    }
    if let Some(error) = state.as_ref().and_then(|state| load_error(state, inner.failure.as_deref())) {
        status["loadError"] = error;
    }
    status
}

/// A page's address as an agent hears it: a file by its path, and no token of another agent's Page.
fn address(state: &BrowserState) -> String {
    agent_page::without_token(&state.shown)
}

fn load_error(state: &BrowserState, failure: Option<&str>) -> Option<Value> {
    let (url, description) = match state.problem.as_ref()? {
        BrowserProblem::Unreachable { url } => (url, failure.unwrap_or("The page could not be reached.")),
        BrowserProblem::Crashed { url } => (url, "The page stopped working."),
        BrowserProblem::Blocked { url } => (url, "The browser does not open this address."),
        BrowserProblem::Download { url } => (url, "The page started a download, which the browser refused."),
    };
    Some(json!({ "url": url, "description": description }))
}

fn list(app: &AppHandle, session: &str, input: &Value) -> Result<Value, String> {
    let all = of_session(app, session);
    let cursor = input["cursor"].as_u64().unwrap_or(0) as usize;
    let limit = input["limit"].as_u64().unwrap_or(20) as usize;
    let sessions: Vec<Value> = all
        .iter()
        .skip(cursor)
        .take(limit)
        .map(|tab| {
            let state = view(app, &tab.id);
            json!({
                "threadId": session,
                "tabId": tab.id,
                "url": state.as_ref().map(address),
                "title": state.as_ref().map(|state| &state.title),
                "loading": state.as_ref().is_some_and(|state| state.loading),
                "owner": owner(tab),
                "visible": tab.inner.lock().unwrap().shown,
                "profileId": tab.profile,
            })
        })
        .collect();
    let next = cursor + sessions.len();
    Ok(json!({ "sessions": sessions, "nextCursor": (next < all.len() && !sessions.is_empty()).then_some(next) }))
}

fn open(app: &AppHandle, session: &str, input: &Value) -> Result<Value, String> {
    let address = tools::address(input)?;
    let (named, default) = profiles(app);
    let profile = match input["profileId"].as_str() {
        Some(asked) => {
            let known = named.iter().find(|profile| profile["id"] == asked).or_else(|| named.iter().find(|profile| profile["name"] == asked));
            known.and_then(|profile| profile["id"].as_str()).ok_or("No browser profile has this id or name. Read them with preview_status.")?.to_string()
        }
        None => default,
    };
    let reuse = input["reuseExistingTab"] != false;
    let existing = if input["tabId"].is_string() {
        Some(target(app, session, input)?)
    } else if reuse {
        // A tab keeps its profile, so one asked for by name may need a tab of its own.
        latest(app, session).filter(|tab| input["profileId"].is_null() || tab.profile == profile)
    } else {
        None
    };
    let tab = match existing {
        Some(tab) => {
            follow(app, &tab)?;
            tab.free()?;
            tab
        }
        None => create(app, session, &profile)?,
    };
    tab.inner.lock().unwrap().used = Instant::now();
    let hand = Hand { app, page: Page::new(app, tab.id.clone(), WORLD), tab: tab.clone(), input };
    let shown = input["open"].as_bool().or_else(|| input["show"].as_bool());
    // The user's own tab stays where the user put it.
    if shown != Some(false) && !tab.by_user {
        let _ = app.emit_to(EventTarget::webview(WINDOW), SHOW_EVENT, json!({ "tab": tab.id, "session": session, "profile": tab.profile }));
    }
    if let Some(url) = address {
        // A page that takes long is the agent's to wait for: the tab is open.
        hand.logged("open", |hand| match hand.go(url, "load", Duration::from_millis(tools::TIMEOUT_MS)) {
            Err(error) if error.starts_with(SLOW) => Ok(Value::Null),
            other => other,
        })?;
    }
    Ok(status(app, &tab))
}

/// A new tab at a blank page, which already follows its console, network, dialogs and file pickers when the first page
/// arrives.
fn create(app: &AppHandle, session: &str, profile: &str) -> Result<Arc<AgentTab>, String> {
    if own(app, session).len() >= MAX_TABS {
        return Err(LIMIT.into());
    }
    let window = app.get_webview(WINDOW).ok_or("The main window is closed. The browser needs it.")?;
    let random = crate::linked_hosts::secret::id()?;
    let id = format!("{}-{}-{}-{}-{}", &random[..8], &random[8..12], &random[12..16], &random[16..20], &random[20..]);
    let defaults = agents(app).defaults.lock().unwrap().clone();
    let tab = Arc::new(AgentTab::new(&id, session, profile, defaults.viewport.clone()));
    let opening = BrowserOpening { remember: false, muted: Some(true), zoom: Some(defaults.zoom), appearance: Some(defaults.appearance), profile: Some(profile.into()), session: None };
    agents(app).tabs.lock().unwrap().push(tab.clone());
    let made = block_on(async {
        open_tab(window, id.clone(), BrowserAddress::Web { url: BLANK.into() }, BrowserBounds::beside(), opening, Some(tab.clone())).await?;
        let (native, child) = native(app, &id)?;
        hear(&native, &child).await?;
        super::pickers(&native, &child).await?;
        measure(&native, &child, &defaults.viewport).await
    });
    if let Err(error) = made {
        let _ = close(app, &id);
        super::closed(app, &id);
        return Err(error);
    }
    super::emit(app);
    Ok(tab)
}

/// Lays the page out at `viewport`, or at its view's size.
async fn measure(tab: &Tab, child: &tauri::Webview, viewport: &Value) -> Result<(), String> {
    tab.inner.lock().unwrap().drawn = 1.;
    match tools::size(viewport) {
        Some((width, height)) => {
            let metrics = json!({ "width": width, "height": height, "deviceScaleFactor": 0, "mobile": false, "scale": 1, "dontSetVisibleSize": true });
            tab.cdp.call(child, "Emulation.setDeviceMetricsOverride", metrics).await
        }
        None => tab.cdp.call(child, "Emulation.clearDeviceMetricsOverride", json!({})).await,
    }
    .map(drop)
}

/// The start of what a wait that ran out says.
const SLOW: &str = "The page did not";

/// The folder of what the tools write for an agent to read.
pub fn artifacts(root: &Path) -> Result<PathBuf, String> {
    let folder = root.join("browser-artifacts");
    std::fs::create_dir_all(&folder).map_err(|error| format!("Cannot make {}: {error}", folder.display()))?;
    #[cfg(unix)]
    std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(|error| error.to_string())?;
    Ok(folder)
}

/// One call on one tab.
struct Hand<'a> {
    app: &'a AppHandle,
    page: Page<'a>,
    tab: Arc<AgentTab>,
    input: &'a Value,
}

impl Hand<'_> {
    fn limit(&self) -> Duration {
        Duration::from_millis(self.input["timeoutMs"].as_u64().unwrap_or(tools::TIMEOUT_MS))
    }

    /// Runs what changes the tab, if the session may, and keeps it for the snapshots' timeline. A change of hands
    /// while it runs ends it: nothing more reaches the page, however long the work waited for it.
    fn logged(&self, action: &str, work: impl FnOnce(&Self) -> Result<Value, String>) -> Result<Value, String> {
        let generation = self.tab.free()?;
        let started = now();
        let id = crate::ipc::new_id();
        push(&mut self.tab.inner.lock().unwrap().actions, json!({ "id": id, "action": action, "status": "running", "startedAt": started }));
        let tab = self.tab.clone();
        let page = Page::new(self.app, tab.id.clone(), WORLD).guarded(move || tab.still(generation));
        let result = work(&Hand { app: self.app, page, tab: self.tab.clone(), input: self.input });
        let mut inner = self.tab.inner.lock().unwrap();
        let result = if inner.generation == generation { result } else { Err(INTERRUPTED.into()) };
        if let Some(entry) = inner.actions.iter_mut().rev().find(|entry| entry["id"] == *id) {
            entry["completedAt"] = json!(now());
            entry["status"] = json!(match &result {
                Ok(_) => "succeeded",
                Err(error) if error == INTERRUPTED => "interrupted",
                Err(_) => "failed",
            });
            if let Err(error) = &result {
                entry["error"] = json!(error);
            }
        }
        result
    }

    fn ask(&self, op: &str, arguments: Value) -> Result<Value, String> {
        let seq = self.tab.seq();
        self.page.run(PAGE, &[json!(seq), json!(op), arguments])
    }

    /// Asks the page again until it answers `done`, or says what it last waited for once `limit` is over.
    fn until(&self, limit: Duration, mut look: impl FnMut() -> Result<Result<Value, String>, String>) -> Result<Value, String> {
        let end = Instant::now() + limit;
        loop {
            self.page.allowed()?;
            // A page on its way to another one answers nothing for a moment.
            let waiting = match look() {
                Ok(Ok(done)) => return Ok(done),
                Ok(Err(waiting)) => waiting,
                Err(error) if [DIALOG, INTERRUPTED, CLOSED].contains(&error.as_str()) => return Err(error),
                Err(error) => error,
            };
            if Instant::now() >= end {
                return Err(waiting);
            }
            std::thread::sleep(POLL);
        }
    }

    /// The target a call names, as `page.js` finds it; None for coordinates and for no target.
    fn locator(&self, key: &str) -> Result<Option<String>, String> {
        let text = self.input[key].as_str().map(str::trim);
        if text == Some("") {
            return Err(format!("Provide a {key}."));
        }
        // `selector` is CSS, whatever it looks like.
        Ok(text.map(|text| if key == "selector" { format!("css={text}") } else { text.to_string() }))
    }

    fn named(&self) -> Result<Option<String>, String> {
        Ok(self.locator("locator")?.or(self.locator("selector")?))
    }

    /// Why the page has no element to act on yet; an error where waiting would not help.
    fn missing(&self, at: &Value) -> Result<Option<String>, String> {
        if at["stale"] == true {
            return Err(STALE.into());
        }
        if at["invalid"] == true {
            return Err("This is not a locator the browser reads. Use aria-ref=<ref> from the latest snapshot, role=button[name=\"Save\"] or text=Save in locator, and CSS in selector.".into());
        }
        if let Some(many) = at["many"].as_u64() {
            return Err(format!("{many} elements match. Use a ref from preview_snapshot, or a narrower locator."));
        }
        Ok(if at["missing"] == true {
            Some("No element matches.".into())
        } else if at["hidden"] == true {
            Some("The element is not visible.".into())
        } else if at["disabled"] == true {
            Some("The element is disabled.".into())
        } else {
            at["covered"].as_str().map(|cover| format!("Another element covers it: {cover}."))
        })
    }

    /// Where an element is once it is in sight, still, and, with `open`, on top.
    fn find(&self, locator: &str, open: bool) -> Result<Value, String> {
        let mut last = Value::Null;
        self.until(self.limit(), || {
            let at = self.ask("point", json!({ "locator": locator, "enabled": open, "open": open }))?;
            if let Some(waiting) = match self.missing(&at) {
                Ok(waiting) => waiting,
                Err(error) => return Ok(Ok(json!({ "error": error }))),
            } {
                return Ok(Err(waiting));
            }
            let still = std::mem::replace(&mut last, at.clone()) == at;
            Ok(if still { Ok(at) } else { Err("The element keeps moving.".into()) })
        })
        .and_then(|at| at["error"].as_str().map_or(Ok(at.clone()), |error| Err(error.to_string())))
    }

    /// The point a pointer action means.
    fn point(&self) -> Result<Value, String> {
        match self.named()? {
            Some(locator) => self.find(&locator, true),
            None => Ok(json!({ "x": self.input["x"], "y": self.input["y"] })),
        }
    }

    fn navigate(&self) -> Result<Value, String> {
        let url = tools::address(self.input)?.ok_or("Provide exactly one of url or target.")?;
        let readiness = self.input["readiness"].as_str().unwrap_or("load");
        self.go(url, readiness, self.limit())?;
        Ok(status(self.app, &self.tab))
    }

    fn go(&self, url: Url, readiness: &str, limit: Duration) -> Result<Value, String> {
        let (native, child) = native(self.app, &self.tab.id)?;
        if !native.policy.allows(&url) {
            return Err(policy::refusal(&url));
        }
        let before = self.tab.inner.lock().unwrap().seq;
        native.inner.lock().unwrap().view.problem = None;
        self.page.allowed()?;
        child.navigate(url).map_err(|error| error.to_string())?;
        if readiness == "none" {
            return Ok(Value::Null);
        }
        let begun = Instant::now();
        self.until(limit, || {
            self.tab.free()?;
            let state = native.inner.lock().unwrap().view.clone();
            // A page that failed, or one that became a download, has nothing more to load.
            if !state.loading && state.problem.is_some() {
                return Ok(Ok(Value::Null));
            }
            // Within a page an address changes without a load.
            let arrived = self.tab.inner.lock().unwrap().seq != before || begun.elapsed() > Duration::from_millis(500);
            let ready = if readiness == "load" { !state.loading } else { !state.loading || self.ask("ready", Value::Null).is_ok_and(|ready| ready != "loading") };
            Ok(if arrived && ready { Ok(Value::Null) } else { Err(format!("{SLOW} finish loading within {} ms. Read it with preview_snapshot, or wait with preview_wait_for.", limit.as_millis())) })
        })
    }

    fn dialog(&self) -> Result<Value, String> {
        {
            let inner = self.tab.inner.lock().unwrap();
            if inner.human {
                return Err(super::HUMAN.into());
            }
            if inner.dialog.is_none() {
                return Err("No browser dialog is open.".into());
            }
        }
        let mut answer = json!({ "accept": self.input["accept"] });
        if let Some(text) = self.input["promptText"].as_str() {
            answer["promptText"] = json!(text);
        } else if self.input["accept"] == true {
            // Accepting a prompt without an answer of its own takes the one it offers.
            answer["promptText"] = json!(self.tab.inner.lock().unwrap().dialog.as_ref().map(|dialog| dialog.default_value.clone()).unwrap_or_default());
        }
        self.page.cdp("Page.handleJavaScriptDialog", answer)?;
        let end = Instant::now() + Duration::from_secs(2);
        while self.tab.held() && Instant::now() < end {
            std::thread::sleep(POLL);
        }
        Ok(status(self.app, &self.tab))
    }

    fn resize(&self) -> Result<Value, String> {
        let setting = tools::viewport(self.input)?;
        let shown = {
            let mut inner = self.tab.inner.lock().unwrap();
            inner.viewport = setting.clone();
            inner.shown
        };
        super::emit(self.app);
        let (native, child) = native(self.app, &self.tab.id)?;
        // The window's page fits a size of its own into the tab's place; out of its sight nothing does.
        if !shown {
            block_on(measure(&native, &child, &setting))?;
        }
        let size = tools::size(&setting);
        let zoom = native.inner.lock().unwrap().view.zoom;
        let fits = |side: &Value, wanted: u32| (side.as_f64().unwrap_or_default() - f64::from(wanted) / zoom).abs() <= 1.5;
        let measured = self.until(self.limit(), || {
            let now = self.ask("size", Value::Null)?;
            Ok(if size.is_none_or(|(width, height)| fits(&now["width"], width) && fits(&now["height"], height)) { Ok(now) } else { Err("The page did not take this size in time.".into()) })
        })?;
        Ok(json!({ "tabId": self.tab.id, "setting": setting, "viewport": { "width": measured["width"], "height": measured["height"] } }))
    }

    fn appearance(&self) -> Result<Value, String> {
        let scheme = &self.input["colorScheme"];
        let appearance: BrowserAppearance = serde_json::from_value(scheme.clone()).map_err(|error| error.to_string())?;
        let (native, child) = native(self.app, &self.tab.id)?;
        block_on(appear(&native, &child, appearance))?;
        super::super::emit_state(self.app, &native);
        Ok(json!({ "tabId": self.tab.id, "colorScheme": scheme }))
    }

    /// The page as a PNG: as it is, or no wider than `MAX_PICTURE`.
    fn picture(&self, seen: &Value, whole: bool) -> Result<(String, Vec<u8>), String> {
        let side = |key: &str| seen[key].as_f64().unwrap_or(1.);
        let mut options = json!({ "format": "png", "fromSurface": true });
        let scale = MAX_PICTURE / (side("width") * side("scale"));
        if !whole && scale < 1. {
            options["clip"] = json!({ "x": 0, "y": 0, "width": side("width"), "height": side("height"), "scale": scale });
        }
        let shot = self.page.cdp("Page.captureScreenshot", options)?;
        let data = shot["data"].as_str().ok_or("The page gave no picture.")?.to_string();
        let bytes = base64::engine::general_purpose::STANDARD.decode(&data).map_err(|error| error.to_string())?;
        Ok((data, bytes))
    }

    fn snapshot(&self) -> Result<Value, String> {
        if self.tab.held() {
            return Err(DIALOG.into());
        }
        // Refs of the snapshot before this one die with it: `page.js` starts its list anew.
        let seen = self.until(Duration::from_secs(5), || Ok(Ok(self.ask("snapshot", Value::Null)?)))?;
        let cut = |key: &str, most: usize| {
            let text = seen[key].as_str().unwrap_or_default();
            if text.len() <= most { text.to_string() } else { format!("{}\n[cut]", &text[..text.floor_char_boundary(most)]) }
        };
        let state = view(self.app, &self.tab.id).ok_or(CLOSED)?;
        let (data, bytes) = self.picture(&seen, false)?;
        let (width, height) = cdp::png_size(&bytes).ok_or("The page's picture is not a PNG.")?;
        let inner = self.tab.inner.lock().unwrap();
        let network: Vec<&Value> = inner.network.iter().map(|(_, entry)| entry).collect();
        let mut snapshot = json!({
            "tabId": self.tab.id,
            "url": super::cut(&agent_page::without_token(seen["url"].as_str().unwrap_or_default()), 2_000),
            "title": seen["title"],
            "loading": state.loading,
            "visibleText": cut("text", MAX_TEXT),
            "accessibilityTree": cut("tree", MAX_TREE),
            "consoleEntries": inner.console,
            "networkEntries": network,
            "actionTimeline": inner.actions,
            "screenshot": { "width": width, "height": height },
        });
        if let Some(error) = load_error(&state, inner.failure.as_deref()) {
            snapshot["loadError"] = error;
        }
        drop(inner);
        if self.input["save"] == true {
            let whole = self.picture(&seen, true)?.1;
            let root = store_root(self.app).ok_or("Agent's store is not open.")?;
            let path = artifacts(&root)?.join(format!("browser-{}.png", crate::ipc::new_id()));
            std::fs::write(&path, whole).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
            snapshot["screenshotPath"] = json!(path);
        }
        if self.input["includeImage"] == true {
            snapshot["image"] = json!({ "data": data, "mimeType": "image/png" });
        }
        Ok(snapshot)
    }

    fn wait_for(&self) -> Result<Value, String> {
        let wanted = json!({ "locator": self.named()?, "text": self.input["text"], "url": self.input["urlIncludes"] });
        let limit = self.limit();
        let found = self.until(limit, || {
            if self.tab.held() {
                return Err(DIALOG.into());
            }
            let now = self.ask("matches", wanted.clone())?;
            if now == true {
                return Ok(Ok(json!({})));
            }
            Ok(match self.missing(&now) {
                Err(error) => Ok(json!({ "error": error })),
                Ok(_) => Err(format!("{SLOW} match within {} ms.", limit.as_millis())),
            })
        })?;
        found["error"].as_str().map_or(Ok(json!({})), |error| Err(error.to_string()))
    }

    fn act(&self) -> Result<Value, String> {
        let done = match self.input["action"].as_str().unwrap_or_default() {
            "click" => self.click(),
            "hover" => self.point().and_then(|at| self.page.hover(&at)).map(|()| json!({})),
            "type" => self.write(),
            "select" => self.select(),
            "drag" => self.drag(),
            "upload" => self.upload(),
            "press" => self.press(),
            _ => self.scroll(),
        };
        // The dialog an action opened is what came of it.
        match done {
            Err(error) if error == DIALOG => Ok(json!({ "dialog": self.tab.inner.lock().unwrap().dialog })),
            other => other,
        }
    }

    fn click(&self) -> Result<Value, String> {
        let at = self.point()?;
        let button = self.input["button"].as_str().unwrap_or("left");
        if button == "right" {
            self.ask("quiet", Value::Null)?;
        }
        self.page.click(&at, button, self.input["clickCount"].as_u64().unwrap_or(1))?;
        Ok(json!({}))
    }

    fn write(&self) -> Result<Value, String> {
        let text = self.input["text"].as_str().unwrap_or_default();
        let clear = self.input["clear"] == true;
        let locator = self.named()?;
        let refused = |at: &Value| {
            if at["uneditable"] == true {
                return Some(if locator.is_some() { "This element takes no text." } else { "No element that takes text has the focus. Click one, or name it." });
            }
            (at["refused"] == true).then_some("The field does not take this value. A date is written 2026-12-31, a time 23:59.")
        };
        let at = self.until(self.limit(), || {
            let at = self.ask("edit", json!({ "locator": locator, "text": text, "clear": clear }))?;
            if let Some(error) = refused(&at) {
                return Ok(Ok(json!({ "error": error })));
            }
            Ok(match self.missing(&at) {
                Err(error) => Ok(json!({ "error": error })),
                Ok(Some(waiting)) => Err(waiting),
                Ok(None) => Ok(at),
            })
        })?;
        if let Some(error) = at["error"].as_str() {
            return Err(error.into());
        }
        if at["done"] == true {
            return Ok(json!({}));
        }
        if !text.is_empty() {
            self.page.cdp("Input.insertText", json!({ "text": text }))?;
        } else if clear && at["empty"] != true {
            self.page.key("Backspace", 0)?;
        }
        Ok(json!({}))
    }

    fn select(&self) -> Result<Value, String> {
        let locator = self.named()?.ok_or("Provide exactly one of selector or locator.")?;
        let chosen = self.until(self.limit(), || {
            let chosen = self.ask("select", json!({ "locator": locator, "values": self.input["values"] }))?;
            Ok(match self.missing(&chosen) {
                Err(error) => Ok(json!({ "error": error })),
                Ok(Some(waiting)) => Err(waiting),
                Ok(None) => Ok(chosen),
            })
        })?;
        if let Some(error) = chosen["error"].as_str() {
            return Err(error.into());
        }
        if chosen["unlisted"] == true {
            return Err("This is not a native <select>. Click it open, then click the option.".into());
        }
        if chosen["single"] == true {
            return Err("This list takes one value.".into());
        }
        if let Some(lost) = chosen["lost"].as_str() {
            return Err(format!("The list has no {lost:?}. It has: {}.", chosen["options"]));
        }
        Ok(chosen)
    }

    fn drag(&self) -> Result<Value, String> {
        let source = self.locator("source")?.ok_or("`drag` needs source.")?;
        let target = self.locator("target")?.ok_or("`drag` needs target.")?;
        let from = self.find(&source, true)?;
        // A native drag would take the user's own pointer; the page's drag events are sent here instead.
        self.page.cdp("Input.setInterceptDrags", json!({ "enabled": true }))?;
        self.tab.inner.lock().unwrap().drag = None;
        let dragged = self.carry(&from, &target);
        let _ = self.page.settling("Input.setInterceptDrags", json!({ "enabled": false }));
        dragged.map(|()| json!({}))
    }

    fn carry(&self, from: &Value, target: &str) -> Result<(), String> {
        let middle = |a: &Value, b: &Value, part: f64| {
            let at = |key: &str| a[key].as_f64().unwrap_or_default() * (1. - part) + b[key].as_f64().unwrap_or_default() * part;
            json!({ "x": at("x"), "y": at("y") })
        };
        self.page.hover(from)?;
        self.page.allowed()?;
        let pressed = self.page.mouse("mousePressed", from, "left", 1, 1);
        if pressed.is_err() {
            return self.page.let_go(pressed, || self.page.release(from, "left", 1));
        }
        let moved = (|| {
            let near = json!({ "x": from["x"].as_f64().unwrap_or_default() + 6., "y": from["y"].as_f64().unwrap_or_default() + 6. });
            self.page.mouse("mouseMoved", &near, "left", 1, 0)?;
            // Only now does what is dropped onto have to be there: some pages show it when a drag begins.
            let to = self.find(target, false)?;
            for step in 1..=5 {
                self.page.mouse("mouseMoved", &middle(from, &to, f64::from(step) / 5.), "left", 1, 0)?;
            }
            let data = self.tab.inner.lock().unwrap().drag.take();
            for kind in data.iter().flat_map(|_| ["dragEnter", "dragOver", "drop"]) {
                self.page.cdp("Input.dispatchDragEvent", json!({ "type": kind, "x": to["x"], "y": to["y"], "data": data }))?;
            }
            Ok::<Value, String>(to)
        })();
        // A page a dialog holds takes no more of the pointer.
        if self.tab.held() {
            return moved.map(drop);
        }
        let released = self.page.release(moved.as_ref().unwrap_or(from), "left", 1);
        moved.map(drop).and(released)
    }

    fn upload(&self) -> Result<Value, String> {
        let paths: Vec<&str> = self.input["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        for path in &paths {
            if !Path::new(path).is_absolute() {
                return Err(format!("{path} is not an absolute path."));
            }
            if !Path::new(path).is_file() {
                return Err(format!("There is no file {path}."));
            }
        }
        if let Some(locator) = self.named()? {
            let seq = self.tab.seq();
            let found = self.page.object(PAGE, &[json!(seq), json!("file"), json!({ "locator": locator })])?;
            let object = found.ok_or("This is not one <input type=file>. Click what opens the file picker instead, then answer it.")?;
            self.page.cdp("DOM.setFileInputFiles", json!({ "files": paths, "objectId": object }))?;
            self.tab.inner.lock().unwrap().chooser = None;
            return Ok(json!({}));
        }
        // A click opens the picker a moment later.
        let chooser = self.until(self.limit().min(Duration::from_secs(5)), || {
            let inner = self.tab.inner.lock().unwrap();
            Ok(inner
                .chooser
                .as_ref()
                .map(|chooser| json!({ "multiple": chooser.multiple, "node": chooser.node }))
                .ok_or_else(|| "No file picker is open. Click what opens it, or name an <input type=file> with locator.".to_string()))
        })?;
        if paths.len() > 1 && chooser["multiple"] != true {
            return Err("This file picker takes one file.".into());
        }
        if paths.is_empty() {
            let node = self.page.cdp("DOM.resolveNode", json!({ "backendNodeId": chooser["node"] }))?;
            let cancel = json!({ "objectId": node["object"]["objectId"], "functionDeclaration": "function () { this.dispatchEvent(new Event('cancel', { bubbles: true })); }" });
            self.page.cdp("Runtime.callFunctionOn", cancel)?;
        } else {
            self.page.cdp("DOM.setFileInputFiles", json!({ "files": paths, "backendNodeId": chooser["node"] }))?;
        }
        self.tab.inner.lock().unwrap().chooser = None;
        Ok(json!({}))
    }

    fn press(&self) -> Result<Value, String> {
        let held = self.input["modifiers"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let modifiers = held.fold(0, |held, key| {
            held | match key {
                "Alt" => page::ALT,
                "Control" => page::CONTROL,
                "Meta" => page::META,
                _ => page::SHIFT,
            }
        });
        self.page.key(self.input["key"].as_str().unwrap_or_default(), modifiers)?;
        Ok(json!({}))
    }

    fn scroll(&self) -> Result<Value, String> {
        let by = |key: &str| self.input[key].as_f64().unwrap_or_default();
        let wanted = json!({ "locator": self.named()?, "x": by("deltaX"), "y": by("deltaY") });
        let moved = self.ask("scroll", wanted)?;
        if let Some(missing) = self.missing(&moved)? {
            return Err(missing);
        }
        Ok(moved)
    }

    fn evaluate(&self) -> Result<Value, String> {
        let expression = self.input["expression"].as_str().unwrap_or_default();
        let call = json!({ "expression": expression, "awaitPromise": self.input["awaitPromise"] != false, "returnByValue": true, "userGesture": true });
        let done = self.page.cdp_within("Runtime.evaluate", call, Duration::from_secs(60))?;
        if let Some(thrown) = done.get("exceptionDetails") {
            let said = thrown["exception"]["description"].as_str().map(str::to_string).or_else(|| thrown["exception"].get("value").map(Value::to_string));
            return Err(super::cut(&said.unwrap_or_else(|| "The expression failed.".into()), 4_000));
        }
        let value = match &done["result"]["unserializableValue"] {
            Value::Null => done["result"]["value"].clone(),
            text => text.clone(),
        };
        if value.to_string().len() > MAX_VALUE {
            return Err(format!("The value is larger than {MAX_VALUE} bytes. Return less of it."));
        }
        Ok(json!({ "value": value }))
    }

    fn record(&self) -> Result<Value, String> {
        self.tab.free()?;
        let started = now();
        let (done, saved) = async_channel::bounded(1);
        {
            let mut inner = self.tab.inner.lock().unwrap();
            if inner.recording.is_some() {
                return Err("This tab is being recorded.".into());
            }
            inner.recording = Some(Recording { id: crate::ipc::new_id(), started: started.clone(), saved, done });
        }
        let _ = self.app.emit_to(EventTarget::webview(WINDOW), RECORD_EVENT, json!({ "tab": self.tab.id, "on": true, "limit": tools::MAX_RECORDING }));
        Ok(json!({ "tabId": self.tab.id, "recording": true, "startedAt": started, "maxSizeBytes": tools::MAX_RECORDING }))
    }

    fn stop_recording(&self) -> Result<Value, String> {
        let saved = self.tab.inner.lock().unwrap().recording.as_ref().map(|recording| recording.saved.clone()).ok_or("No recording is active for this tab.")?;
        let _ = self.app.emit_to(EventTarget::webview(WINDOW), RECORD_EVENT, json!({ "tab": self.tab.id, "on": false }));
        let end = Instant::now() + SAVE;
        let result = loop {
            match saved.try_recv() {
                Ok(result) => break result,
                Err(_) if Instant::now() >= end => break Err("The recording was not written in time.".into()),
                Err(_) => std::thread::sleep(POLL),
            }
        };
        let recording = self.tab.inner.lock().unwrap().recording.take().ok_or("No recording is active for this tab.")?;
        let (path, bytes) = result?;
        Ok(json!({ "id": recording.id, "tabId": self.tab.id, "path": path, "mimeType": "video/webm", "sizeBytes": bytes, "createdAt": recording.started }))
    }
}
