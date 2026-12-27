//! What a tab says to the host and hears from it (`browser-ipc.ts`): the commands of `ade_host::browser`, its events,
//! and the line the requests for one native view wait in.

use std::pin::Pin;

use ade_host::browser::automation::{self, AgentBrowserAction, Defaults};
use ade_host::browser::{self as host_browser, BrowserAction, BrowserAddress, BrowserBounds, BrowserOpening, PickedElement, RecentPage, preview};
use gpui_kit::{App, AsyncApp, Task};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::address::Address;
use super::keys::Key;
use super::prefs::{Appearance, Preferences};
use super::viewport::{Extent, Viewport};
use crate::host;

pub const STATE: &str = host_browser::STATE_EVENT;
pub const PICK: &str = host_browser::PICK_EVENT;
pub const KEY: &str = host_browser::KEY_EVENT;

pub type Reply<T> = Task<Result<T, String>>;

/// Why the tab shows a notice: in place of the page when it failed, over it for a blocked address or a download.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Problem {
    Unreachable { url: String },
    Crashed { url: String },
    Blocked { url: String },
    Download { url: String },
}

impl Problem {
    pub fn url(&self) -> &str {
        match self {
            Problem::Unreachable { url } | Problem::Crashed { url } | Problem::Blocked { url } | Problem::Download { url } => url,
        }
    }

    /// Whether it takes the page's place rather than a row over it.
    pub fn replaces_page(&self) -> bool {
        matches!(self, Problem::Unreachable { .. } | Problem::Crashed { .. })
    }
}

/// A tab's page as the host sees it, `browser-state`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub tab: String,
    pub url: String,
    /// The address as the address bar shows it: the file's for a local page.
    pub shown: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    #[serde(deserialize_with = "appearance")]
    pub appearance: Appearance,
    pub picking: bool,
    pub problem: Option<Problem>,
    pub muted: bool,
    /// Whether something of the page plays with sound; muting the tab does not change it.
    pub audible: bool,
    /// The address a new tab opens to show this page again; none for a Page server's, whose token is never handed on.
    pub location: Option<String>,
    pub dev_tools: bool,
}

fn appearance<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Appearance, D::Error> {
    Ok(Appearance::of(&String::deserialize(from)?).unwrap_or_default())
}

/// The element the user picked, with the note the chat gets; or why there is none.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Pick {
    Picked { tab: String, element: Box<PickedElement>, note: String, name: String },
    Failed { tab: String, error: String },
    Cancelled { tab: String },
}

impl Pick {
    pub fn tab(&self) -> &str {
        match self {
            Pick::Picked { tab, .. } | Pick::Failed { tab, .. } | Pick::Cancelled { tab } => tab,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Pressed {
    pub tab: String,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Found {
    pub matches: u32,
    pub active: u32,
}

/// A picture of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub name: String,
    /// The PNG.
    pub data: std::sync::Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub url: String,
}

/// A dialog of an agent's page, which waits for an answer: `alert`, `confirm`, `prompt` or `beforeunload`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    #[serde(rename = "type")]
    pub kind: String,
    pub message: String,
    pub default_value: String,
}

/// What the window knows of an agent's tab beside its `State`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTab {
    pub tab: String,
    pub session: String,
    /// The user opened the tab beside the session's conversation, and its agent has looked at it.
    pub by_user: bool,
    pub profile: String,
    /// The user has the tab: the agent may look but not act.
    pub human: bool,
    pub generation: u64,
    pub dialog: Option<Question>,
    #[serde(deserialize_with = "viewport")]
    pub viewport: Viewport,
}

fn viewport<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Viewport, D::Error> {
    Ok(Viewport::parse(&Value::deserialize(from)?).unwrap_or_default())
}

/// The host's own types say in JSON what they say to a page.
fn read<T: DeserializeOwned>(from: impl serde::Serialize) -> Result<T, String> {
    serde_json::to_value(from).and_then(serde_json::from_value).map_err(|error| error.to_string())
}

fn made<T: DeserializeOwned>(from: Value) -> T {
    serde_json::from_value(from).expect("a value of the host's type")
}

/// How a tab opens a page beside where: the parts of `BrowserOpening` for a view that is new.
pub struct Fresh {
    pub zoom: f64,
    pub appearance: Appearance,
    pub profile: String,
}

pub fn bounds(x: f64, y: f64, size: Extent) -> BrowserBounds {
    BrowserBounds { x, y, width: size.width, height: size.height }
}

/// One of a window's native views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Native {
    pub window: String,
    pub id: String,
}

impl Native {
    /// The label the host names its page by (`policy::tab_label`).
    pub fn label(&self) -> String {
        format!("preview-{}-{}", self.window, self.id)
    }

    /// Opens a page, in a view of its own when there is none yet.
    pub fn open(&self, address: Address, at: BrowserBounds, remember: bool, muted: bool, fresh: Option<Fresh>, session: Option<String>, cx: &App) -> Reply<()> {
        let Native { window, id } = self.clone();
        let address = match address {
            Address::Web(url) => BrowserAddress::Web { url },
            Address::File(path) => BrowserAddress::File { path },
        };
        let opening = BrowserOpening {
            remember,
            muted: Some(muted),
            zoom: fresh.as_ref().map(|fresh| fresh.zoom),
            appearance: fresh.as_ref().map(|fresh| made(json!(fresh.appearance.id()))),
            profile: fresh.map(|fresh| fresh.profile),
            session,
        };
        host::call(move |app| host_browser::browser_open(app.caller(&window), id, address, at, opening), cx)
    }

    pub fn place(&self, at: Option<BrowserBounds>, cx: &App) -> Reply<()> {
        let Native { window, id } = self.clone();
        host::call(move |app| async move { host_browser::browser_place(app.caller(&window), app.state(), id, at).await }, cx)
    }

    pub fn act(&self, action: BrowserAction, cx: &App) -> Reply<()> {
        let Native { window, id } = self.clone();
        host::call(move |app| async move { host_browser::browser_action(app.caller(&window), app.state(), app.state(), id, action).await }, cx)
    }

    /// What the page lays out at when that is not its view's own size, and how much smaller it is drawn.
    pub fn emulate(&self, size: Option<(Extent, f64)>, cx: &App) -> Reply<()> {
        let viewport = size.map(|(size, scale)| host_browser::BrowserViewport { width: size.width as u32, height: size.height as u32, scale });
        self.act(BrowserAction::Viewport { viewport }, cx)
    }

    pub fn appear(&self, appearance: Appearance, cx: &App) -> Reply<()> {
        self.act(BrowserAction::Appearance { appearance: made(json!(appearance.id())) }, cx)
    }

    pub fn find(&self, query: String, forward: bool, next: bool, cx: &App) -> Reply<Found> {
        let Native { window, id } = self.clone();
        let finding = host::call(move |app| async move { host_browser::browser_find(app.caller(&window), app.state(), id, query, forward, next).await }, cx);
        cx.background_executor().spawn(async move { read(finding.await?) })
    }

    pub fn pick(&self, on: bool, cx: &App) -> Reply<()> {
        let Native { window, id } = self.clone();
        host::call(move |app| async move { host_browser::browser_pick(app.caller(&window), app.state(), id, on).await }, cx)
    }

    pub fn capture(&self, cx: &App) -> Reply<Shot> {
        let Native { window, id } = self.clone();
        host::call(
            move |app| async move {
                use base64::Engine as _;
                let shot = host_browser::browser_capture(app.caller(&window), app.state(), id).await?;
                let data = base64::engine::general_purpose::STANDARD.decode(shot.data).map_err(|error| error.to_string())?;
                Ok(Shot { name: shot.name, data: data.into(), width: shot.width, height: shot.height, url: shot.url })
            },
            cx,
        )
    }

    /// An agent's tab as it stands.
    pub fn state(&self, cx: &App) -> Reply<State> {
        let Native { window, id } = self.clone();
        host::blocking(move |app| read(automation::agent_browser_state(app.caller(&window), app.state(), id)?), cx)
    }

    pub fn for_agent(&self, action: AgentBrowserAction, cx: &App) -> Reply<()> {
        let Native { window, id } = self.clone();
        host::call(move |app| async move { automation::agent_browser_action(app.caller(&window), app.state(), id, action).await }, cx)
    }

    /// Where the pointer is on the page and what it presses, as shares of the page's size.
    pub fn pointer(&self, active: bool, cx: &App) -> Reply<Value> {
        let Native { window, id } = self.clone();
        host::call(move |app| async move { host_browser::recording::browser_record_pointer(app.caller(&window), app.state(), id, active).await }, cx)
    }

    /// Keeps a finished video: for the agent that asked for it, or in Downloads, whose path it then says.
    pub fn save(&self, video: Vec<u8>, for_agent: bool, cx: &App) -> Reply<String> {
        let Native { window, id } = self.clone();
        host::blocking(
            move |app| {
                let window = app.caller(&window);
                if for_agent {
                    return automation::agent_browser_recorded(window, app.state(), id.clone(), &video).map(|()| id);
                }
                host_browser::recording::save_browser_recording(window, &video)
            },
            cx,
        )
    }
}

pub fn reveal(window: String, path: String, cx: &App) -> Reply<()> {
    host::blocking(move |app| host_browser::recording::reveal_browser_recording(app.caller(&window), path), cx)
}

pub fn recent(cx: &App) -> Reply<Vec<RecentPage>> {
    host::blocking(|app| host_browser::browser_recent(app.state()), cx)
}

/// Forgets one page, or every one for none.
pub fn forget(url: Option<String>, cx: &App) -> Reply<()> {
    host::blocking(move |app| host_browser::browser_forget(app.state(), url), cx)
}

/// The tabs agents have, told what new ones start with from now on.
pub fn agents(window: String, preferences: &Preferences, cx: &App) -> Reply<Vec<AgentTab>> {
    let defaults: Defaults = made(agent_defaults(preferences));
    host::blocking(move |app| read(automation::agent_browsers(app.caller(&window), app.state(), defaults)?), cx)
}

/// What an agent's new tab starts with: the settings of this device (`agentDefaults`).
fn agent_defaults(preferences: &Preferences) -> Value {
    let profiles: Vec<Value> = preferences.all_profiles().into_iter().map(|profile| json!({ "id": profile.id, "name": profile.name })).collect();
    json!({
        "viewport": preferences.viewport.to_value(),
        "zoom": preferences.zoom,
        "appearance": preferences.appearance.id(),
        "profiles": profiles,
        "defaultProfileId": preferences.default_profile,
    })
}

/// Deletes the cookies and empties the cache of a profile; with `remove` it goes for good.
pub fn clear_profile(window: String, profile: String, remove: bool, cx: &App) -> Reply<()> {
    host::call(move |app| async move { host_browser::browser_profile_clear(app.caller(&window), app.state(), profile, remove).await }, cx)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Port {
    pub port: u16,
    pub local: u16,
}

/// The ports of another computer this one forwards for a session, or why it cannot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Ports {
    pub reason: Option<String>,
    pub items: Vec<Port>,
}

pub async fn list_ports(app: ade_host::shell::AppHandle, window: String, session: String) -> Result<Ports, String> {
    let list = move || read(preview::browser_forward(app.caller(&window), app.state(), app.state(), app.state(), session, "list".into(), None)?);
    ade_host::shell::task::spawn_blocking(list).await.map_err(|error| error.to_string())?
}

type Job = Box<dyn FnOnce(AsyncApp) -> Pin<Box<dyn Future<Output = ()>>>>;

/// The line of requests for one native view: opening, placing, navigating and closing it stay in order even while one
/// is still under way. What is in it is still done after the last hold on it went.
#[derive(Clone)]
pub struct Queue(async_channel::Sender<Job>);

impl Queue {
    pub fn new(cx: &App) -> Queue {
        let (add, jobs) = async_channel::unbounded::<Job>();
        cx.spawn(async move |cx| {
            while let Ok(job) = jobs.recv().await {
                job(cx.clone()).await;
            }
        })
        .detach();
        Queue(add)
    }

    pub fn add<F: Future<Output = ()> + 'static>(&self, job: impl FnOnce(AsyncApp) -> F + 'static) {
        let _ = self.0.try_send(Box::new(move |cx| Box::pin(job(cx))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::browser::prefs::Profile;

    #[test]
    fn what_the_host_says_reads_back() {
        let state: State = serde_json::from_value(json!({
            "tab": "t", "url": "http://127.0.0.1:9/", "shown": "file:///tmp/a.html", "title": "A", "loading": false, "canGoBack": true, "canGoForward": false,
            "zoom": 1.25, "appearance": "dark", "picking": false, "problem": { "kind": "download", "url": "https://example.com/a.zip" }, "muted": false,
            "audible": false, "location": null, "devTools": true
        }))
        .unwrap();
        assert_eq!((state.appearance, state.can_go_back, state.location), (Appearance::Dark, true, None));
        assert!(state.problem.is_some_and(|problem| !problem.replaces_page() && problem.url() == "https://example.com/a.zip"));
        let picked = |value: Value| serde_json::from_value::<Pick>(value).unwrap();
        assert!(matches!(picked(json!({ "tab": "t", "cancelled": true })), Pick::Cancelled { .. }));
        assert!(matches!(picked(json!({ "tab": "t", "error": "gone" })), Pick::Failed { .. }));
        assert!(matches!(picked(json!({ "tab": "t", "element": { "tag": "a" }, "note": "n", "name": "x.md" })), Pick::Picked { element, .. } if element.tag == "a"));
        let agent: AgentTab = serde_json::from_value(json!({
            "tab": "t", "session": "s", "byUser": false, "profile": "default", "human": true, "generation": 2,
            "dialog": { "type": "prompt", "message": "Name?", "defaultValue": "Ann" }, "viewport": { "kind": "freeform", "width": 800, "height": 600 }
        }))
        .unwrap();
        assert_eq!(agent.viewport, Viewport::Free(super::super::viewport::extent(800., 600.)));
        assert_eq!(agent.dialog.unwrap().default_value, "Ann");
    }

    #[test]
    fn agents_tabs_start_as_the_settings_say_in_any_profile() {
        let work = Profile { id: "profile-work".into(), name: "Work".into() };
        let preferences = Preferences { zoom: 1.5, default_profile: work.id.clone(), profiles: vec![work], ..Preferences::default() };
        assert_eq!(
            agent_defaults(&preferences),
            json!({
                "viewport": { "kind": "fill" },
                "zoom": 1.5,
                "appearance": "system",
                "profiles": [{ "id": "default", "name": "Default" }, { "id": "incognito", "name": "Incognito" }, { "id": "profile-work", "name": "Work" }],
                "defaultProfileId": "profile-work",
            })
        );
    }

    #[test]
    fn the_host_takes_a_native_views_label() {
        let native = Native { window: "main".into(), id: super::super::uuid() };
        assert_eq!(native.id.len(), 36);
        assert_eq!(native.label(), format!("preview-main-{}", native.id));
        assert_ne!(native.id, super::super::uuid());
    }
}
