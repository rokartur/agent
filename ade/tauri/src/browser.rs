//! Browser tabs: a CEF webview of its own over the tab's place in the window, for web pages and local files. A tab's
//! page never gets the app's IPC or the user's permissions: it shows only http and https away from the app's own
//! origins (`policy`), in a profile apart from the app's (`profile`), every permission it asks for is denied and it
//! downloads nothing. A
//! local file comes from `local_page`, an origin without IPC. The tab reaches the window only through this module:
//! its state, the element the user picks, a capture of the page and the keys the window handles while the page has
//! focus. Each tab's CEF callbacks pass what they see to one task, which keeps the state and tells the window.
//!
//! A tab is one native view, named by an id its window made for it alone: no session owns it, and a window may show
//! several at once, each with its own state, sound and local files.

mod agent_page;
pub mod automation;
mod cdp;
mod history;
pub mod import;
pub(crate) mod page;
mod pick;
mod policy;
pub(crate) mod preview;
mod profile;
pub mod recording;
mod scripts;
mod servers;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ade_core::store::{self, Store};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::webview::{DownloadEvent, NewWindowResponse, PermissionResponse, WebviewBuilder};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, Url, Webview, WebviewUrl};
use tauri_runtime_cef::cef::{CefString, ImplBrowser, ImplBrowserHost, ImplPreferenceManager, ImplRequestContext, ImplValue, RequestContext, value_create};
use tauri_runtime_cef::{DevToolsProtocol, FrameEventKind, WebviewBuilderCefExt, WebviewCefExt};

use crate::local_page::{LocalPages, own_window};
use cdp::Cdp;
pub use history::RecentPage;
pub use pick::PickedElement;
pub use policy::BrowserBounds;
use policy::Policy;
use profile::Profile;
pub use scripts::BrowserKey;
use scripts::PageKey;

const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 5.;
/// The longest side a page is laid out at: the largest viewport the window offers, at the largest zoom.
const MAX_VIEWPORT_SIDE: f64 = 3840. * MAX_ZOOM;

/// The window's page hears about its tabs on these events; each payload names its tab.
pub const STATE_EVENT: &str = "browser-state";
pub const PICK_EVENT: &str = "browser-pick";
pub const KEY_EVENT: &str = "browser-key";

/// The protocol events a tab follows; the rest, a page's console included, are dropped where they arrive.
const FOLLOWED: [&str; 3] = ["Runtime.bindingCalled", "Overlay.inspectNodeRequested", "Overlay.inspectModeCanceled"];

/// Every window's browser tabs.
#[derive(Default)]
pub struct Browsers {
    agents: automation::Agents,
    forwards: Mutex<Vec<preview::Forward>>,
    /// By the label of the tab's webview.
    tabs: Mutex<HashMap<String, Arc<Tab>>>,
    /// The user's profiles a tab opened in during this run of the app: Chromium may hold their directories until it
    /// ends. Held while a profile is opened or removed, so neither happens in the middle of the other.
    loaded: Mutex<HashSet<String>>,
    /// Keeps opened profiles loaded, session cookies included. Chromium unloads one with its last view, and on Windows a
    /// tab opened while that still writes `Preferences` cannot read them: an error dialog then blocks the whole app.
    contexts: Mutex<HashMap<Profile, RequestContext>>,
}

impl Browsers {
    pub(crate) fn stop_forwards(&self) {
        self.forwards.lock().unwrap().clear();
    }

    /// CEF shuts down only once nothing holds a context. main.rs calls it on `RunEvent::Exit`.
    pub(crate) fn release_profiles(&self) {
        for (_, context) in self.contexts.lock().unwrap().drain() {
            keep_session_cookies(&context, false);
        }
    }

    fn get(&self, label: &str) -> Option<Arc<Tab>> {
        self.tabs.lock().unwrap().get(label).cloned()
    }
}

struct Tab {
    id: String,
    label: String,
    window: String,
    policy: Policy,
    profile: Profile,
    inner: Mutex<Inner>,
    cdp: Cdp,
    /// What the page said that `follow` has not come to yet.
    events: async_channel::Receiver<TabEvent>,
    /// The agent's session that opened the tab or may look at it, and what it does there. None for a bot's.
    agent: Option<Arc<automation::AgentTab>>,
}

/// What the window's page shows of a tab.
#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserState {
    pub tab: String,
    /// The page's address.
    pub url: String,
    /// The address as the address bar shows it: the file's for a local page.
    pub shown: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    pub appearance: BrowserAppearance,
    pub picking: bool,
    pub problem: Option<BrowserProblem>,
    /// Whether CEF holds the page's sound muted, as the browser itself says.
    pub muted: bool,
    /// Whether a media element of the page's document plays with sound, as its own world reports.
    pub audible: bool,
    /// The address a new tab opens to show this page again: the address bar's form of the page the tab is at, of the
    /// one it was opened for until that commits, or of the address that failed to load. None for a Page server's
    /// address, whose token opens the session's pages and so is never handed on to be kept.
    pub location: Option<String>,
    /// Whether this build opens DevTools for the page.
    pub dev_tools: bool,
}

/// The colour scheme a tab's page sees: the app's, or one the user chose for the tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum BrowserAppearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Why the tab shows a notice in place of the page, or beside it for a download.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserProblem {
    Unreachable {
        url: String,
    },
    Crashed {
        url: String,
    },
    /// The page went to an address the tab does not open: another scheme, or the app itself.
    Blocked {
        url: String,
    },
    Download {
        url: String,
    },
}

/// What `browser-pick` says: the element the user picked, with the note the chat gets and the note's file name, or
/// why there is none.
#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(untagged)]
pub enum BrowserPick {
    Picked {
        tab: String,
        element: Box<PickedElement>,
        note: String,
        name: String,
    },
    /// Always true: the user pressed Escape or the pick ended without an element.
    Cancelled {
        tab: String,
        cancelled: bool,
    },
    Failed {
        tab: String,
        error: String,
    },
}

/// What `browser-key` says: a key the page reported while it had focus.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct BrowserKeyEvent {
    pub tab: String,
    pub key: BrowserKey,
}

struct Inner {
    view: BrowserState,
    /// The address of the navigation under way, whose failure the tab shows.
    pending: Option<String>,
    /// The user stopped the load, so its failure is no failure.
    stopped: bool,
    /// The next page the tab commits was opened by the user and joins the recent pages.
    remember: bool,
    /// The recent page the tab shows, whose title it records.
    remembered: Option<String>,
    /// How much smaller than laid out the page is drawn: a device's size fitted into the tab's place.
    drawn: f64,
}

impl Inner {
    fn new(tab: &str, url: &Url, shown: String, remember: bool) -> Inner {
        Inner {
            view: BrowserState {
                tab: tab.into(),
                url: url.to_string(),
                // A tab that closes before its first page commits opens again for the same page.
                location: location_of(&shown),
                shown,
                title: String::new(),
                loading: true,
                can_go_back: false,
                can_go_forward: false,
                zoom: 1.,
                appearance: BrowserAppearance::System,
                picking: false,
                problem: None,
                muted: false,
                audible: false,
                dev_tools: true,
            },
            pending: None,
            stopped: false,
            remember,
            remembered: None,
            drawn: 1.,
        }
    }

    /// The main frame set out for `url`.
    fn started(&mut self, url: &Url) {
        // CEF can report loading before the main-frame start. A Stop issued in between
        // belongs to this load, even if a redirect or a queued start reaches us later.
        if !self.view.loading {
            self.stopped = false;
        }
        self.pending = Some(url.to_string());
        self.view.loading = true;
        self.view.problem = None;
        // Inspecting ends with the page.
        self.view.picking = false;
    }

    /// The main frame committed the document at `url`, which the address bar shows as `shown`. Says whether the
    /// page joins the recent ones.
    fn committed(&mut self, url: &Url, shown: &str) -> bool {
        // The page is here, so what fails from now on did not keep it away: its process may end while it still loads,
        // and Chromium then reports the load as failed before it reports the process.
        if self.pending.as_deref() == Some(url.as_str()) {
            self.pending = None;
        }
        if matches!(self.view.problem, Some(BrowserProblem::Unreachable { .. })) {
            self.view.problem = None;
        }
        self.view.url = url.to_string();
        self.view.shown = shown.to_string();
        self.view.title = String::new();
        // The document that played is gone; the new one reports for itself.
        self.view.audible = false;
        self.view.location = location_of(shown);
        let remember = std::mem::take(&mut self.remember);
        if remember || self.remembered.as_deref() != Some(shown) {
            self.remembered = remember.then(|| shown.to_string());
        }
        remember
    }

    /// The document changed its own address, as `pushState` and a fragment do.
    fn moved(&mut self, url: &Url, shown: String) {
        self.view.url = url.to_string();
        self.view.location = location_of(&shown);
        self.view.shown = shown;
    }

    fn loading_changed(&mut self, loading: bool) {
        if loading && !self.view.loading {
            self.stopped = false;
        }
        // CEF sends the final loading=false after the frame's load-end/error.
        // A later failure from a dying renderer no longer owns this navigation.
        if !loading {
            self.pending = None;
        }
        self.view.loading = loading;
    }

    fn renderer_terminated(&mut self) {
        // CEF may still report a navigation failure for the dead renderer. Only a
        // new main-frame start can own a failure after this point.
        self.pending = None;
        let url = self.view.shown.clone();
        self.view.problem = Some(BrowserProblem::Crashed { url });
        self.view.loading = false;
        self.view.picking = false;
        self.view.audible = false;
    }

    /// The load of `url`, shown as `shown`, failed. Says whether the tab shows it: a load the user stopped, one a
    /// newer load replaced and one that became a download did not fail.
    fn failed(&mut self, url: &Url, shown: String) -> bool {
        if self.pending.as_deref() != Some(url.as_str()) {
            return false;
        }
        let ours = !std::mem::take(&mut self.stopped);
        self.pending = None;
        if ours && !matches!(self.view.problem, Some(BrowserProblem::Download { .. })) {
            // Chromium commits an error page for the address: a new tab tries the same address again.
            self.view.location = location_of(&shown);
            self.view.problem = Some(BrowserProblem::Unreachable { url: shown });
        }
        ours
    }
}

/// What `BrowserState::location` says for the page the address bar shows as `shown`.
fn location_of(shown: &str) -> Option<String> {
    (!agent_page::is_agent_page(shown)).then(|| shown.to_string())
}

enum TabEvent {
    Frame(FrameEventKind),
    Title(String),
    Popup(Url),
    Blocked(Url),
    Download(Url),
    /// A dialog of an agent's page opened or closed.
    Agent,
    Protocol {
        method: String,
        params: Vec<u8>,
    },
}

/// Where a tab goes: a web address, or a local file by its path.
#[derive(Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BrowserAddress {
    Web { url: String },
    File { path: String },
}

/// How a tab opens a page, beside where.
#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserOpening {
    /// The page joins the recent ones: the user typed or chose it, rather than an agent sending it.
    pub remember: bool,
    /// Mutes or unmutes the tab in the same call, so a new tab that is to be silent is so before its page can play.
    /// Without it the sound stays as it is.
    #[serde(default)]
    pub muted: Option<bool>,
    /// The zoom a new tab starts at. An open tab keeps its own.
    #[serde(default)]
    pub zoom: Option<f64>,
    /// The colour scheme a new tab's pages see. An open tab keeps its own.
    #[serde(default)]
    pub appearance: Option<BrowserAppearance>,
    /// The profile a new tab keeps its cookies, storage and cache in, by the name the window has for it: "incognito"
    /// for one that keeps nothing, the default profile for none. An open tab stays in the profile it opened in.
    #[serde(default)]
    pub profile: Option<String>,
    /// The session whose conversation the user opened the page beside: its agent may look at the tab.
    #[serde(default)]
    pub session: Option<String>,
}

/// The size a tab's page lays out at when that is not its view's own, as under the window's device toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewport {
    /// In the view's own pixels, which the page's zoom then divides.
    pub width: u32,
    pub height: u32,
    /// How much smaller than that the page is drawn, so that it fits its view: above 0 and at most 1.
    pub scale: f64,
}

impl BrowserViewport {
    /// What Chromium is told. The view keeps the size the window gave it: only the page's layout and its drawing change.
    fn metrics(self) -> Result<Value, String> {
        let side = |side: u32| side >= 1 && f64::from(side) <= MAX_VIEWPORT_SIDE;
        if !side(self.width) || !side(self.height) || !self.scale.is_finite() || self.scale <= 0. || self.scale > 1. {
            return Err("This is not a size a page can have.".into());
        }
        Ok(json!({ "width": self.width, "height": self.height, "deviceScaleFactor": 0, "mobile": false, "scale": self.scale, "dontSetVisibleSize": true }))
    }
}

/// The zoom a tab holds for what the window asked: within what a page can be read at, and 100% for no number at all.
fn zoom_of(scale: f64) -> f64 {
    if scale.is_finite() { scale.clamp(MIN_ZOOM, MAX_ZOOM) } else { 1. }
}

/// The store's folder, where the recent pages and the profiles' directories are kept track of.
fn store_root(app: &AppHandle) -> Option<PathBuf> {
    Some(app.try_state::<Mutex<Store>>()?.lock().unwrap().root.clone())
}

/// Opens tab `id` of the calling window at `address`, or sends the open tab there, as `opening` says.
#[tauri::command]
pub async fn browser_open(webview: Webview, id: String, address: BrowserAddress, bounds: BrowserBounds, opening: BrowserOpening) -> Result<(), String> {
    // Sessions work with the main window's tabs only.
    let agent = (own_window(&webview)? == automation::WINDOW).then(|| {
        let profile = opening.profile.as_deref().unwrap_or("default");
        Arc::new(automation::AgentTab::of_user(&id, opening.session.as_deref(), profile, bounds))
    });
    open_tab(webview, id, address, bounds, opening, agent).await
}

/// The page an agent's tab starts at, before it goes anywhere.
const BLANK: &str = "about:blank";

async fn open_tab(webview: Webview, id: String, address: BrowserAddress, bounds: BrowserBounds, opening: BrowserOpening, agent: Option<Arc<automation::AgentTab>>) -> Result<(), String> {
    let app = webview.app_handle().clone();
    let (browsers, pages) = (app.state::<Browsers>(), app.state::<LocalPages>());
    let BrowserOpening { remember, muted, zoom, appearance, profile, session } = opening;
    let window = own_window(&webview)?;
    let label = policy::tab_label(&window, &id)?;
    let policy = Policy::of(&webview);
    let url = match address {
        BrowserAddress::Web { url } => {
            let url = Url::parse(url.trim()).map_err(|_| "This is not a web address.".to_string())?;
            if !policy.allows(&url) && !(agent.as_ref().is_some_and(|agent| !agent.by_user()) && url.as_str() == BLANK) {
                return Err(policy::refusal(&url));
            }
            url
        }
        BrowserAddress::File { path } => pages.open_file(&window, &id, &path)?,
    };
    if let Some(tab) = browsers.get(&label) {
        tab.inner.lock().unwrap().remember = remember;
        let child = webview.get_webview(&label).ok_or("This tab has closed.")?;
        if let Some(muted) = muted {
            mute(webview.app_handle(), &tab, &child, muted).await?;
        }
        if tab.agent.as_ref().is_some_and(|agent| agent.beside(session.as_deref())) {
            automation::moved(&app, &tab, &child).await?;
        }
        return child.navigate(url).map_err(|error| error.to_string());
    }
    let profile = match Profile::parse(profile.as_deref()).and_then(|profile| load(&app, &browsers, profile)) {
        Ok(profile) => profile,
        Err(error) => {
            pages.release_tab(&window, &id);
            return Err(error);
        }
    };
    let shown = pages.display(&url).unwrap_or_else(|| url.to_string());
    let mut inner = Inner::new(&id, &url, shown, remember);
    // The first page takes it when it commits, as every later one does.
    inner.view.zoom = zoom.map_or(1., zoom_of);
    let (events, receiver) = async_channel::unbounded();
    let tab = Arc::new(Tab { id: id.clone(), label: label.clone(), window: window.clone(), policy: policy.clone(), profile, inner: Mutex::new(inner), cdp: Cdp::default(), events: receiver, agent });
    browsers.tabs.lock().unwrap().insert(label.clone(), tab.clone());
    let created = builder(&label, url, bounds, &policy, &tab.profile, &events).and_then(|made| webview.window().add_child(made).map_err(|error| error.to_string()));
    let child = match created {
        Ok(child) => child,
        Err(error) => {
            browsers.tabs.lock().unwrap().remove(&label);
            pages.release_tab(&window, &id);
            return Err(error);
        }
    };
    if let Err(error) = observe(&tab, &child, events) {
        close_tab(&webview, &browsers, &pages, &label, &window, &id);
        return Err(error);
    }
    locate(&app, &tab.profile, &child).await;
    // First of all, while the page is still on its way: a tab that is to be silent never sounds, so one that cannot
    // be made silent does not open. A new browser plays until it is told otherwise, which leaves nothing to do for
    // the rest.
    if muted == Some(true)
        && let Err(error) = mute(&app, &tab, &child, true).await
    {
        close_tab(&webview, &browsers, &pages, &label, &window, &id);
        return Err(error);
    }
    // The page still shows without it, in the app's colours.
    if let Some(appearance) = appearance.filter(|appearance| *appearance != BrowserAppearance::System)
        && let Err(error) = appear(&tab, &child, appearance).await
    {
        eprintln!("ade: the browser tab's page sees the app's colour scheme: {error}");
    }
    tauri::async_runtime::spawn(follow(app.clone(), tab.clone()));
    // Without these the page still shows; the window's keys and find in page do not reach it.
    if let Err(error) = prepare(&tab, &child).await {
        eprintln!("ade: the browser tab's keys and find in page are off: {error}");
    }
    if let Some(agent) = tab.agent.as_ref().filter(|agent| agent.by_user() && browsers.get(&label).is_some()) {
        automation::opened(&app, agent.clone());
    }
    emit_state(&app, &tab);
    Ok(())
}

/// Mutes or unmutes the tab's page with CEF's own switch, `CefBrowserHost::SetAudioMuted`, which holds across the
/// tab's pages and reloads, and records what the browser then says it holds. An error when that is not what was asked.
async fn mute(app: &AppHandle, tab: &Tab, child: &Webview, muted: bool) -> Result<(), String> {
    let (reply, answer) = async_channel::bounded(1);
    child
        .with_cef_webview(move |view| {
            let held = view.browser().host().map(|host| {
                host.set_audio_muted(i32::from(muted));
                host.is_audio_muted() != 0
            });
            let _ = reply.try_send(held);
        })
        .map_err(|error| error.to_string())?;
    // The closure is dropped unrun when the view is gone, which closes the channel.
    let held = answer.recv().await.map_err(|_| "This tab has closed.".to_string())?.ok_or("This tab has no page to mute.")?;
    let changed = std::mem::replace(&mut tab.inner.lock().unwrap().view.muted, held) != held;
    if changed {
        emit_state(app, tab);
    }
    if held == muted { Ok(()) } else { Err(if muted { "The page's sound could not be muted." } else { "The page's sound could not be turned back on." }.into()) }
}

/// Makes the tab's pages see `appearance`, from the one it has on.
async fn appear(tab: &Tab, child: &Webview, appearance: BrowserAppearance) -> Result<(), String> {
    let value = match appearance {
        BrowserAppearance::System => "",
        BrowserAppearance::Light => "light",
        BrowserAppearance::Dark => "dark",
    };
    let media = json!({ "features": [{ "name": "prefers-color-scheme", "value": value }] });
    tab.cdp.call(child, "Emulation.setEmulatedMedia", media).await?;
    tab.inner.lock().unwrap().view.appearance = appearance;
    Ok(())
}

/// Takes `profile` for a tab about to open in it. One of the user's is counted among those Chromium may hold from now
/// on, and is refused once it was removed; the directories of removed ones that are not held go first.
fn load(app: &AppHandle, browsers: &Browsers, profile: Profile) -> Result<Profile, String> {
    let Some(root) = store_root(app) else {
        return if profile.name().is_none() { Ok(profile) } else { Err("Agent's store is not open.".into()) };
    };
    let mut loaded = browsers.loaded.lock().unwrap();
    if let Err(error) = profile::sweep(&root, &loaded) {
        eprintln!("ade: {error}");
    }
    if let Some(name) = profile.name() {
        if profile::is_removed(&root, name)? {
            return Err("This browser profile was removed.".into());
        }
        loaded.insert(name.into());
    }
    Ok(profile)
}

/// Keeps `profile`, which `child` opened in, loaded, and notes where CEF keeps it, so that clearing or removing it finds
/// it without a tab.
async fn locate(app: &AppHandle, profile: &Profile, child: &Webview) {
    let Some(root) = store_root(app).filter(|_| *profile != Profile::Incognito) else { return };
    let (reply, answer) = async_channel::bounded(1);
    let (holder, held) = (app.clone(), profile.clone());
    let asked = child.with_cef_webview(move |view| {
        let context = view.browser().host().and_then(|host| host.request_context());
        let directory = context.as_ref().map(|context| CefString::from(&context.cache_path()).to_string());
        if let Some(context) = context {
            keep_session_cookies(&context, true);
            holder.state::<Browsers>().contexts.lock().unwrap().insert(held, context);
        }
        let _ = reply.try_send(directory);
    });
    let directory = match asked {
        Ok(()) => answer.recv().await.ok().flatten().filter(|directory| !directory.is_empty()),
        Err(_) => None,
    };
    let noted = match directory {
        Some(directory) => profile::located(&root, profile, Path::new(&directory)),
        None => Err("CEF did not say where the browser profile is kept.".into()),
    };
    if let Err(error) = noted {
        eprintln!("ade: {error}");
    }
}

/// Linux and Windows delete a profile's session cookies with its last view unless it restores its last session. Restoring
/// would also reopen its old tabs, but the runtime sets 5 again right before it creates each view.
fn keep_session_cookies(context: &RequestContext, keep: bool) {
    let Some(mut value) = value_create() else { return };
    value.set_int(if keep { 1 } else { 5 });
    // CEF refuses the call without a place for its error.
    let mut error = CefString::from("");
    if context.set_preference(Some(&"session.restore_on_startup".into()), Some(&mut value), Some(&mut error)) != 1 {
        eprintln!("ade: the browser's session cookies: {error}");
    }
}

fn builder(label: &str, url: Url, bounds: BrowserBounds, policy: &Policy, profile: &Profile, events: &async_channel::Sender<TabEvent>) -> Result<WebviewBuilder<tauri::DynRuntime>, String> {
    let (navigation, popups, downloads, titles, frames) = (events.clone(), events.clone(), events.clone(), events.clone(), events.clone());
    let policy = policy.clone();
    let blank = url.as_str() == BLANK;
    let made = WebviewBuilder::new(label, WebviewUrl::External(url)).bounds(bounds.rect()?);
    // Beside the app's own in CEF's cache, or nowhere: a page's cookies and storage never meet the app's.
    let made = match profile.directory() {
        Some(directory) => made.data_directory(PathBuf::from(directory)),
        None => made.incognito(true),
    };
    Ok(made
        .devtools(true)
        // The window zooms the tab itself, so its indicator follows.
        .zoom_hotkeys_enabled(false)
        // The main frame's every navigation, redirects included: another scheme or the app is refused.
        .on_navigation(move |url| {
            let allowed = policy.allows(url) || (blank && url.as_str() == BLANK);
            if !allowed {
                let _ = navigation.try_send(TabEvent::Blocked(url.clone()));
            }
            allowed
        })
        // A new window opens in the tab itself, if the tab may show it.
        .on_new_window(move |url, _| {
            let _ = popups.try_send(TabEvent::Popup(url));
            NewWindowResponse::Deny
        })
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_download(move |_, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                let _ = downloads.try_send(TabEvent::Download(url));
            }
            false
        })
        .on_document_title_changed(move |_, title| {
            let _ = titles.try_send(TabEvent::Title(title));
        })
        // CEF's UI thread calls these, so they only pass the event on. A browser-wide event has no frame id.
        .on_frame_event(move |event| {
            if event.is_main || event.frame_id.is_empty() {
                let _ = frames.try_send(TabEvent::Frame(event.kind));
            }
        }))
}

/// Hands the tab's protocol results to its requests and the events it follows to its task.
fn observe(tab: &Arc<Tab>, child: &Webview, events: async_channel::Sender<TabEvent>) -> Result<(), String> {
    let tab = tab.clone();
    child
        .on_dev_tools_protocol(move |message| match message {
            DevToolsProtocol::MethodResult { message_id, success, result } => tab.cdp.resolve(message_id, success, &result),
            DevToolsProtocol::Event { method, params } if FOLLOWED.contains(&method.as_str()) => {
                let _ = events.try_send(TabEvent::Protocol { method, params });
            }
            DevToolsProtocol::Event { method, params } if tab.agent.as_ref().is_some_and(|agent| agent.heard(&method, &params, &tab.cdp)) => {
                let _ = events.try_send(TabEvent::Agent);
            }
            _ => {}
        })
        .map_err(|error| error.to_string())
}

/// The isolated world's key script, for every document the tab loads and the one it has, and its binding in the one it
/// has; `follow` binds each document the tab commits after it. Neither enables the Runtime domain, which a page could
/// notice.
async fn prepare(tab: &Tab, child: &Webview) -> Result<(), String> {
    for source in [scripts::KEYS_SCRIPT, scripts::AUDIO_SCRIPT] {
        let script = json!({ "source": source, "worldName": scripts::WORLD, "runImmediately": true });
        tab.cdp.call(child, "Page.addScriptToEvaluateOnNewDocument", script).await?;
    }
    bind_keys(tab, child).await
}

/// Gives the `ade` world of the tab's current document the binding its key script reports through. Chromium puts a
/// binding named for a world into the worlds that exist when it is added, and into later ones only once the session
/// turns the Runtime domain on; each document has a world of its own, so the binding is added again for each, once its
/// world exists. The page's own world never gets it.
async fn bind_keys(tab: &Tab, child: &Webview) -> Result<(), String> {
    let tree = tab.cdp.call(child, "Page.getFrameTree", json!({})).await?;
    let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or("The page has no frame.")?.to_string();
    let world = tab.cdp.call(child, "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": scripts::WORLD })).await?;
    // Adding a name the session already has changes nothing, so it goes first.
    tab.cdp.call(child, "Runtime.removeBinding", json!({ "name": scripts::BINDING })).await?;
    tab.cdp.call(child, "Runtime.addBinding", json!({ "name": scripts::BINDING, "executionContextName": scripts::WORLD })).await?;
    // A page that began to play before its world had the binding says so now.
    if let Some(context) = world["executionContextId"].as_i64() {
        let _ = tab.cdp.call(child, "Runtime.evaluate", json!({ "expression": scripts::AUDIO_REPORT, "contextId": context })).await;
    }
    Ok(())
}

/// Where a tab's history stands with the one entry that is not the tab's own. tauri-runtime-cef opens every view at a
/// blank page of its own and only then at the tab's address, so that page is what Back leads to from the tab's first
/// one: nothing to see, under an address bar that still shows the first page.
#[derive(Debug, PartialEq, Eq)]
enum Opening {
    /// The view is still at it, so it cannot go yet.
    Current,
    /// The tab is past it.
    Behind,
    /// The history begins with a page of the tab's own.
    Gone,
}

/// Reads `Page.getNavigationHistory`'s answer. A tab's own pages are http and https ones, as its policy has it, so
/// the runtime's page is told by not being one, whatever the runtime makes it of.
fn opening(history: &Value) -> Option<Opening> {
    let first = history["entries"].as_array()?.first()?["url"].as_str()?;
    let current = history["currentIndex"].as_u64()?;
    let own = Url::parse(first).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    Some(if own {
        Opening::Gone
    } else if current == 0 {
        Opening::Current
    } else {
        Opening::Behind
    })
}

// CEF can report stale back/forward flags after resetting the runtime's initial page,
// especially when the first load failed. Use the same history snapshot for both buttons.
fn directions(history: &Value) -> Option<(bool, bool)> {
    let count = history["entries"].as_array()?.len();
    let current = usize::try_from(history["currentIndex"].as_u64()?).ok()?;
    (current < count).then(|| (current > 0, current + 1 < count))
}

async fn history_buttons(tab: &Tab, child: &Webview, own: &mut bool) -> Result<(), String> {
    let history = tab.cdp.call(child, "Page.getNavigationHistory", json!({})).await?;
    let (mut back, mut forward) = directions(&history).ok_or("The page did not say where it has been.")?;
    if !*own {
        match opening(&history).ok_or("The page did not identify its first address.")? {
            Opening::Current => return Ok(()),
            Opening::Gone => {}
            Opening::Behind => {
                tab.cdp.call(child, "Page.resetNavigationHistory", json!({})).await?;
                (back, forward) = (false, false);
            }
        }
        *own = true;
    }
    let mut inner = tab.inner.lock().unwrap();
    inner.view.can_go_back = back;
    inner.view.can_go_forward = forward;
    Ok(())
}

/// Keeps the tab's state as its callbacks report, and tells the window.
async fn follow(app: AppHandle, tab: Arc<Tab>) {
    // Whether the history holds only the tab's own pages; until then each commit is a chance to make it so.
    let mut own = false;
    while let Ok(event) = tab.events.recv().await {
        let Some(child) = app.get_webview(&tab.label) else { break };
        let committed = matches!(event, TabEvent::Frame(FrameEventKind::DocumentCommitted { .. }));
        // A dialog a page opened while it loaded kept it from taking its keys.
        let released = matches!(event, TabEvent::Agent) && tab.agent.as_ref().is_some_and(|agent| !agent.held());
        let refresh = committed || matches!(event, TabEvent::Frame(FrameEventKind::AddressChanged { .. } | FrameEventKind::LoadingStateChanged { is_loading: false }));
        if refresh && let Err(error) = history_buttons(&tab, &child, &mut own).await {
            eprintln!("ade: cannot update the browser tab's history: {error}");
        }
        let changed = match event {
            TabEvent::Frame(kind) => frame(&app, &tab, &child, kind),
            TabEvent::Title(title) => titled(&app, &tab, title),
            TabEvent::Popup(url) => {
                if tab.policy.allows(&url) {
                    let _ = child.navigate(url);
                }
                false
            }
            TabEvent::Blocked(url) => notice(&tab, BrowserProblem::Blocked { url: url.to_string() }),
            TabEvent::Download(url) => notice(&tab, BrowserProblem::Download { url: url.to_string() }),
            TabEvent::Agent => {
                automation::changed(&app);
                false
            }
            TabEvent::Protocol { method, params } => protocol(&app, &tab, &child, &method, &params).await,
        };
        if changed || refresh {
            emit_state(&app, &tab);
        }
        if (committed || released)
            && let Err(error) = bind_keys(&tab, &child).await
        {
            eprintln!("ade: the page's keys do not reach the browser tab: {error}");
        }
        if released && let Err(error) = automation::pickers(&tab, &child).await {
            eprintln!("ade: the browser tab's file picker is not whose the tab is: {error}");
        }
    }
}

fn notice(tab: &Tab, problem: BrowserProblem) -> bool {
    tab.inner.lock().unwrap().view.problem = Some(problem);
    true
}

/// The address bar's form of `url`: the file's path for a local page.
fn shown(app: &AppHandle, url: &Url) -> String {
    app.try_state::<LocalPages>().and_then(|pages| pages.display(url)).unwrap_or_else(|| url.to_string())
}

fn frame(app: &AppHandle, tab: &Tab, child: &Webview, kind: FrameEventKind) -> bool {
    match kind {
        FrameEventKind::NavigationStarted { url } => {
            tab.inner.lock().unwrap().started(&url);
            true
        }
        FrameEventKind::DocumentCommitted { url } => {
            // An error page commits under its own scheme; the tab keeps the address that failed.
            if !matches!(url.scheme(), "http" | "https") {
                return false;
            }
            let shown = shown(app, &url);
            let (zoom, remember) = {
                let mut inner = tab.inner.lock().unwrap();
                let remember = inner.committed(&url, &shown);
                (inner.view.zoom, remember)
            };
            // Chromium keeps a zoom per site; the tab keeps its own across sites.
            let _ = child.set_zoom(zoom);
            if remember {
                record(app, |root| history::remember(root, &shown, "", store::now_ms()));
            }
            true
        }
        FrameEventKind::AddressChanged { url } => {
            if !matches!(url.scheme(), "http" | "https") {
                return false;
            }
            let shown = shown(app, &url);
            tab.inner.lock().unwrap().moved(&url, shown);
            true
        }
        FrameEventKind::NavigationFailed { url } => {
            let failed = shown(app, &url);
            tab.inner.lock().unwrap().failed(&url, failed)
        }
        FrameEventKind::LoadingStateChanged { is_loading } => {
            tab.inner.lock().unwrap().loading_changed(is_loading);
            true
        }
        FrameEventKind::RendererTerminated => {
            let mut inner = tab.inner.lock().unwrap();
            inner.renderer_terminated();
            true
        }
        _ => false,
    }
}

fn titled(app: &AppHandle, tab: &Tab, title: String) -> bool {
    let remembered = {
        let mut inner = tab.inner.lock().unwrap();
        inner.view.title = title.clone();
        inner.remembered.clone().filter(|url| *url == inner.view.shown)
    };
    if let Some(url) = remembered {
        record(app, |root| history::retitle(root, &url, &title));
    }
    true
}

/// Changes the recent pages in the store's folder.
fn record(app: &AppHandle, change: impl FnOnce(&Path) -> Result<(), String>) {
    let Some(root) = store_root(app) else { return };
    if let Err(error) = change(&root) {
        eprintln!("ade: {error}");
    }
}

async fn protocol(app: &AppHandle, tab: &Tab, child: &Webview, method: &str, params: &[u8]) -> bool {
    let params: Value = serde_json::from_slice(params).unwrap_or(Value::Null);
    match method {
        "Runtime.bindingCalled" if params["name"] == scripts::BINDING => {
            let Ok(key) = serde_json::from_str::<Value>(params["payload"].as_str().unwrap_or_default()) else { return false };
            if let Some(audible) = key["audible"].as_bool() {
                return std::mem::replace(&mut tab.inner.lock().unwrap().view.audible, audible) != audible;
            }
            match scripts::page_key(key["key"].as_str().unwrap_or_default()) {
                Some(PageKey::Escape) => {
                    if !tab.inner.lock().unwrap().view.picking {
                        return false;
                    }
                    stop_picking(tab, child).await;
                    emit_pick(app, tab, BrowserPick::Cancelled { tab: tab.id.clone(), cancelled: true });
                    true
                }
                Some(PageKey::Command(key)) => {
                    // The page holds the keyboard until the window's own webview takes it back.
                    if key.leaves_page()
                        && let Some(window) = app.get_webview(&tab.window)
                    {
                        let _ = window.set_focus();
                    }
                    let _ = app.emit_to(EventTarget::webview(&tab.window), KEY_EVENT, BrowserKeyEvent { tab: tab.id.clone(), key });
                    false
                }
                None => false,
            }
        }
        "Overlay.inspectNodeRequested" => {
            stop_picking(tab, child).await;
            let picked = match params["backendNodeId"].as_i64() {
                Some(node) => describe(app, tab, child, node).await,
                None => Err("The page did not say which element was picked.".into()),
            };
            match picked {
                Ok(element) => {
                    let note = element.note();
                    let name = element.file_name(store::now_ms());
                    emit_pick(app, tab, BrowserPick::Picked { tab: tab.id.clone(), element: Box::new(element), note, name });
                }
                Err(error) => emit_pick(app, tab, BrowserPick::Failed { tab: tab.id.clone(), error }),
            }
            true
        }
        "Overlay.inspectModeCanceled" => {
            let picking = std::mem::take(&mut tab.inner.lock().unwrap().view.picking);
            if picking {
                emit_pick(app, tab, BrowserPick::Cancelled { tab: tab.id.clone(), cancelled: true });
            }
            picking
        }
        _ => false,
    }
}

/// The element the user picked, read in its page's world: the page's own scripts could change what it says about
/// itself, but nothing more.
async fn describe(app: &AppHandle, tab: &Tab, child: &Webview, node: i64) -> Result<PickedElement, String> {
    const GROUP: &str = "ade-pick";
    let resolved = tab.cdp.call(child, "DOM.resolveNode", json!({ "backendNodeId": node, "objectGroup": GROUP })).await?;
    let object = resolved["object"]["objectId"].as_str().ok_or("The picked element is gone.")?.to_string();
    let call = json!({ "objectId": object, "functionDeclaration": scripts::DESCRIBE_FUNCTION, "returnByValue": true });
    let described = tab.cdp.call(child, "Runtime.callFunctionOn", call).await;
    let _ = tab.cdp.call(child, "Runtime.releaseObjectGroup", json!({ "objectGroup": GROUP })).await;
    let described = described?;
    if described.get("exceptionDetails").is_some() {
        return Err("The page did not describe the element.".into());
    }
    let mut element: PickedElement = serde_json::from_value(described["result"]["value"].clone()).map_err(|_| "The page described the element in a way Agent cannot read.".to_string())?;
    if let Ok(url) = Url::parse(&element.url) {
        element.url = shown(app, &url);
    }
    // A Page server's token stays out of the note, whatever address the page claims.
    let page = tab.inner.lock().unwrap().view.url.clone();
    for token in [agent_page::token(&page), agent_page::token(&element.url)].into_iter().flatten() {
        element = element.hiding(&token);
    }
    Ok(element.bounded())
}

async fn stop_picking(tab: &Tab, child: &Webview) {
    tab.inner.lock().unwrap().view.picking = false;
    let _ = tab.cdp.call(child, "Overlay.setInspectMode", json!({ "mode": "none" })).await;
}

fn emit_state(app: &AppHandle, tab: &Tab) {
    let view = tab.inner.lock().unwrap().view.clone();
    let _ = app.emit_to(EventTarget::webview(&tab.window), STATE_EVENT, view);
}

fn emit_pick(app: &AppHandle, tab: &Tab, pick: BrowserPick) {
    let _ = app.emit_to(EventTarget::webview(&tab.window), PICK_EVENT, pick);
}

/// The calling window's tab `id` and its webview.
fn tab_of(webview: &Webview, browsers: &Browsers, id: &str) -> Result<(Arc<Tab>, Webview), String> {
    let label = policy::tab_label(&own_window(webview)?, id)?;
    let tab = browsers.get(&label).ok_or("This tab has closed.")?;
    let child = webview.get_webview(&label).ok_or("This tab has closed.")?;
    Ok((tab, child))
}

/// The tab a bot works in, for `bots::computer`. It belongs to the main window, whose page places it while the bot's
/// page is open; `profile` keeps the bot's sign-ins apart from the user's and from every other bot's.
pub(crate) async fn open_for_bot(app: &AppHandle, id: &str, url: String, profile: String) -> Result<(), String> {
    let webview = app.get_webview("main").ok_or("The main window is closed. The browser needs it.")?;
    // Beside the window until the page places it: a hidden view draws nothing, and a picture of it would be empty.
    let bounds = BrowserBounds::beside();
    let opening = BrowserOpening { remember: false, muted: Some(true), zoom: None, appearance: None, profile: Some(profile), session: None };
    open_tab(webview, id.into(), BrowserAddress::Web { url }, bounds, opening, None).await
}

pub(crate) fn has_bot_tab(app: &AppHandle, id: &str) -> bool {
    app.get_webview("main").is_some_and(|webview| tab_of(&webview, &app.state::<Browsers>(), id).is_ok())
}

/// One DevTools call to the page of a tab an agent works in.
async fn call_page(app: &AppHandle, id: &str, method: &str, params: Value, limit: std::time::Duration) -> Result<Value, String> {
    let webview = app.get_webview("main").ok_or("The main window is closed. The browser needs it.")?;
    let (tab, child) = tab_of(&webview, &app.state::<Browsers>(), id)?;
    tab.cdp.call_within(&child, method, params, limit).await
}

/// How much smaller than laid out the page of tab `id` is drawn.
fn drawn(app: &AppHandle, id: &str) -> f64 {
    let tab = app.get_webview("main").and_then(|webview| tab_of(&webview, &app.state::<Browsers>(), id).ok());
    tab.map_or(1., |(tab, _)| tab.inner.lock().unwrap().drawn)
}

/// Shows tab `id` at `bounds`, or hides it while something covers its place.
#[tauri::command]
pub async fn browser_place(webview: Webview, browsers: State<'_, Browsers>, id: String, bounds: Option<BrowserBounds>) -> Result<(), String> {
    let window = own_window(&webview)?;
    let label = policy::tab_label(&window, &id)?;
    let Some(child) = webview.get_webview(&label) else { return Ok(()) };
    let agent = browsers.get(&label).and_then(|tab| tab.agent.clone());
    match agent.map_or(bounds, |agent| agent.place(bounds)) {
        Some(bounds) => child.set_bounds(bounds.rect()?).and_then(|()| child.show()),
        None => child.hide(),
    }
    .map_err(|error| error.to_string())
}

/// What the window asks of a tab beside opening it.
#[derive(Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserAction {
    Back,
    Forward,
    Reload,
    /// Reloads without the cache.
    HardReload,
    Stop,
    Close,
    /// Gives the page the keyboard.
    Focus,
    Zoom {
        scale: f64,
    },
    /// The colour scheme the page sees.
    Appearance {
        appearance: BrowserAppearance,
    },
    /// Mutes the page's sound, or turns it back on.
    Mute {
        muted: bool,
    },
    /// Lays the page out at a size of its own, or at its view's again for none.
    Viewport {
        viewport: Option<BrowserViewport>,
    },
    /// Deletes the cookies of the tab's profile, which every tab in that profile shares.
    ClearCookies,
    /// Empties the cache of the tab's profile.
    ClearCache,
    DevTools,
}

#[tauri::command]
pub async fn browser_action(webview: Webview, browsers: State<'_, Browsers>, pages: State<'_, LocalPages>, id: String, action: BrowserAction) -> Result<(), String> {
    if let BrowserAction::Close = action {
        let window = own_window(&webview)?;
        let label = policy::tab_label(&window, &id)?;
        close_tab(&webview, &browsers, &pages, &label, &window, &id);
        return Ok(());
    }
    let (tab, child) = tab_of(&webview, &browsers, &id)?;
    let failed = |error: tauri::Error| error.to_string();
    match action {
        BrowserAction::Back => child.go_back().map_err(failed)?,
        BrowserAction::Forward => child.go_forward().map_err(failed)?,
        BrowserAction::Reload => child.reload().map_err(failed)?,
        BrowserAction::HardReload => {
            tab.cdp.call(&child, "Page.reload", json!({ "ignoreCache": true })).await?;
        }
        BrowserAction::Stop => {
            tab.inner.lock().unwrap().stopped = true;
            tab.cdp.call(&child, "Page.stopLoading", json!({})).await?;
        }
        BrowserAction::Focus => child.set_focus().map_err(failed)?,
        BrowserAction::Zoom { scale } => {
            let scale = zoom_of(scale);
            child.set_zoom(scale).map_err(failed)?;
            tab.inner.lock().unwrap().view.zoom = scale;
            emit_state(webview.app_handle(), &tab);
        }
        BrowserAction::Appearance { appearance } => {
            appear(&tab, &child, appearance).await?;
            emit_state(webview.app_handle(), &tab);
        }
        BrowserAction::Mute { muted } => mute(webview.app_handle(), &tab, &child, muted).await?,
        BrowserAction::Viewport { viewport } => {
            let drawn = viewport.as_ref().map_or(1., |viewport| viewport.scale);
            match viewport {
                Some(viewport) => tab.cdp.call(&child, "Emulation.setDeviceMetricsOverride", viewport.metrics()?).await?,
                None => tab.cdp.call(&child, "Emulation.clearDeviceMetricsOverride", json!({})).await?,
            };
            tab.inner.lock().unwrap().drawn = drawn;
        }
        BrowserAction::ClearCookies => clear_cookies(&tab, &child).await?,
        BrowserAction::ClearCache => clear_cache(&tab, &child).await?,
        BrowserAction::DevTools => child.open_devtools(),
        BrowserAction::Close => {}
    }
    Ok(())
}

async fn clear_cookies(tab: &Tab, child: &Webview) -> Result<(), String> {
    tab.cdp.call(child, "Network.clearBrowserCookies", json!({})).await.map(drop)
}

async fn clear_cache(tab: &Tab, child: &Webview) -> Result<(), String> {
    tab.cdp.call(child, "Network.clearBrowserCache", json!({})).await.map(drop)
}

/// An empty page in `profile` that nobody sees: what reaches a profile no tab is open in. A standalone CEF context can
/// still be initializing when it is asked for something. It stays until it is closed.
fn hidden_view(owner: &Webview, profile: &Profile) -> Result<Webview, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let label = format!("browser-hidden-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let directory = profile.directory().ok_or("An incognito tab keeps nothing once it is closed.")?;
    let bounds = tauri::Rect { position: tauri::LogicalPosition::new(-2., -2.).into(), size: tauri::LogicalSize::new(1., 1.).into() };
    let builder = WebviewBuilder::new(label, WebviewUrl::External(Url::parse("about:blank").unwrap()))
        .bounds(bounds)
        .data_directory(PathBuf::from(directory))
        .on_navigation(|url| url.as_str() == "about:blank")
        .on_permission_request(|_, _| PermissionResponse::Deny);
    let child = owner.window().add_child(builder).map_err(|error| error.to_string())?;
    if let Err(error) = child.hide() {
        let _ = child.close();
        return Err(error.to_string());
    }
    Ok(child)
}

/// The same browser-backed CDP operations as an open tab uses. Both replies come before the view closes.
async fn clear_closed_profile(owner: &Webview, profile: &Profile) -> Result<(), String> {
    let child = hidden_view(owner, profile)?;
    locate(owner.app_handle(), profile, &child).await;
    let result = async {
        let cdp = Arc::new(Cdp::default());
        let observer = cdp.clone();
        child
            .on_dev_tools_protocol(move |message| {
                if let DevToolsProtocol::MethodResult { message_id, success, result } = message {
                    observer.resolve(message_id, success, &result);
                }
            })
            .map_err(|error| error.to_string())?;
        cdp.call(&child, "Network.clearBrowserCookies", json!({})).await?;
        cdp.call(&child, "Network.clearBrowserCache", json!({})).await?;
        Ok(())
    }
    .await;
    result.and(child.close().map_err(|error| error.to_string()))
}

/// Deletes the cookies and empties the cache of profile `profile`, by the name the window has for it; with `remove` the
/// profile is one of the user's and goes for good: no tab opens in it again, and its directory is deleted, at once when
/// no tab opened in it during this run of the app and the next time the app runs otherwise. Tabs open in it stay as
/// they are until the window closes them.
#[tauri::command]
pub async fn browser_profile_clear(webview: Webview, browsers: State<'_, Browsers>, profile: String, remove: bool) -> Result<(), String> {
    own_window(&webview)?;
    let app = webview.app_handle().clone();
    let profile = Profile::parse(Some(&profile))?;
    if profile == Profile::Incognito {
        return Err("An incognito tab keeps nothing once it is closed.".into());
    }
    if remove && profile.name().is_none() {
        return Err("The default profile cannot be removed.".into());
    }
    let root = store_root(&app).ok_or("Agent's store is not open.")?;
    // No tab opens in a removed profile from here on, so what is cleared below stays cleared.
    if remove && let Some(name) = profile.name() {
        let _held = browsers.loaded.lock().unwrap();
        profile::remove(&root, name)?;
    }
    let open = browsers.tabs.lock().unwrap().values().find(|tab| tab.profile == profile).cloned();
    let child = open.as_ref().and_then(|tab| app.get_webview(&tab.label));
    let directory = profile::directory(&root, &profile)?;
    let held = profile.name().is_none_or(|name| browsers.loaded.lock().unwrap().contains(name));
    match (open, child) {
        // Any tab of the profile reaches all of it.
        (Some(tab), Some(child)) => {
            clear_cookies(&tab, &child).await?;
            clear_cache(&tab, &child).await?;
        }
        // Chromium may hold what the profile's tabs left, or the profile is one that is not deleted whole: the default
        // one, or one that stays.
        _ if held || !remove => {
            // No tab ever opened in it, so nothing is kept there.
            if directory.is_none() {
                return swept(&root, &browsers);
            }
            if let Some(name) = profile.name() {
                browsers.loaded.lock().unwrap().insert(name.into());
            }
            clear_closed_profile(&webview, &profile).await?;
        }
        // Removed, and Chromium does not hold it: its directory goes whole.
        _ => {}
    }
    if remove {
        browsers.contexts.lock().unwrap().remove(&profile);
    }
    swept(&root, &browsers)
}

/// Deletes the directories of removed profiles that Chromium does not hold.
fn swept(root: &Path, browsers: &Browsers) -> Result<(), String> {
    let loaded = browsers.loaded.lock().unwrap();
    profile::sweep(root, &loaded).map(drop)
}

#[cfg(any(target_os = "linux", windows))]
pub fn sweep_before_cef(root: &Path, cache: &Path) {
    if let Err(error) = profile::forget_startup_profile(cache).and_then(|()| profile::sweep(root, &HashSet::new())) {
        eprintln!("ade: {error}");
    }
}

/// Deletes what removed profiles left, for those no tab has opened in since the app started. main.rs may call it once
/// the store is open; opening a tab does the same.
pub fn sweep_profiles(app: &AppHandle) {
    let (Some(root), Some(browsers)) = (store_root(app), app.try_state::<Browsers>()) else { return };
    if let Err(error) = swept(&root, &browsers) {
        eprintln!("ade: {error}");
    }
    import::forget_copies(&root);
}

fn close_tab(webview: &Webview, browsers: &Browsers, pages: &LocalPages, label: &str, window: &str, id: &str) {
    let tab = browsers.tabs.lock().unwrap().remove(label);
    if let Some(child) = webview.get_webview(label) {
        // `follow` may still wait for a busy page to answer. What the page said until now counts all the same: without
        // it a page the user left early stays among the recent ones without its title.
        if let Some(tab) = tab {
            while let Ok(event) = tab.events.try_recv() {
                match event {
                    TabEvent::Frame(kind) => frame(webview.app_handle(), &tab, &child, kind),
                    TabEvent::Title(title) => titled(webview.app_handle(), &tab, title),
                    _ => false,
                };
            }
        }
        let _ = child.close();
    }
    pages.release_tab(window, id);
    automation::closed(webview.app_handle(), id);
}

/// Closes the tabs of a window that closed and stops serving what it asked for. main.rs calls it on the window's
/// `Destroyed` event.
pub fn forget_window(app: &AppHandle, window: &str) {
    let labels: Vec<String> = match app.try_state::<Browsers>() {
        Some(browsers) => {
            automation::forget_window(&browsers, window);
            browsers.forwards.lock().unwrap().retain(|forward| forward.window != window);
            let mut tabs = browsers.tabs.lock().unwrap();
            let labels = tabs.values().filter(|tab| tab.window == window).map(|tab| tab.label.clone()).collect::<Vec<_>>();
            tabs.retain(|_, tab| tab.window != window);
            labels
        }
        None => Vec::new(),
    };
    for label in labels {
        if let Some(child) = app.get_webview(&label) {
            let _ = child.close();
        }
    }
    if let Some(pages) = app.try_state::<LocalPages>() {
        pages.close_window(window);
    }
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    pub matches: u32,
    /// The current match, from 1; 0 with none.
    pub active: u32,
}

/// Finds `query` in tab `id`'s page and marks the matches; `next` moves to the next one, or the previous one
/// without `forward`. An empty query clears the marks.
#[tauri::command]
pub async fn browser_find(webview: Webview, browsers: State<'_, Browsers>, id: String, query: String, forward: bool, next: bool) -> Result<FindResult, String> {
    let (tab, child) = tab_of(&webview, &browsers, &id)?;
    let query: String = query.chars().take(500).collect();
    let tree = tab.cdp.call(&child, "Page.getFrameTree", json!({})).await?;
    let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or("The page has no frame to search.")?.to_string();
    let world = tab.cdp.call(&child, "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": scripts::WORLD })).await?;
    let context = world["executionContextId"].as_i64().ok_or("The page cannot be searched.")?;
    let call = json!({
        "functionDeclaration": scripts::FIND_FUNCTION,
        "executionContextId": context,
        "arguments": [{ "value": query }, { "value": forward }, { "value": next }],
        "returnByValue": true,
    });
    let found = tab.cdp.call(&child, "Runtime.callFunctionOn", call).await?;
    let value = &found["result"]["value"];
    let count = |key: &str| value[key].as_u64().map_or(0, |count| count.min(u64::from(u32::MAX)) as u32);
    Ok(FindResult { matches: count("matches"), active: count("active") })
}

/// Starts or stops picking an element in tab `id`. The element comes back on `browser-pick`.
#[tauri::command]
pub async fn browser_pick(webview: Webview, browsers: State<'_, Browsers>, id: String, on: bool) -> Result<(), String> {
    let (tab, child) = tab_of(&webview, &browsers, &id)?;
    if !on {
        stop_picking(&tab, &child).await;
        emit_state(webview.app_handle(), &tab);
        return Ok(());
    }
    tab.cdp.call(&child, "DOM.enable", json!({})).await?;
    tab.cdp.call(&child, "Overlay.enable", json!({})).await?;
    tab.cdp.call(&child, "Overlay.setInspectMode", json!({ "mode": "searchForNode", "highlightConfig": scripts::inspect_highlight() })).await?;
    tab.inner.lock().unwrap().view.picking = true;
    emit_state(webview.app_handle(), &tab);
    // The page takes the pointer for the pick and the keyboard for Escape.
    let _ = child.set_focus();
    Ok(())
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCapture {
    pub name: String,
    /// The PNG, in base64.
    pub data: String,
    pub width: u32,
    pub height: u32,
    /// The page's address, as the address bar shows it, with a Page server's token hidden.
    pub url: String,
}

/// A picture of what tab `id` shows.
#[tauri::command]
pub async fn browser_capture(webview: Webview, browsers: State<'_, Browsers>, id: String) -> Result<BrowserCapture, String> {
    let (tab, child) = tab_of(&webview, &browsers, &id)?;
    let shot = tab.cdp.call(&child, "Page.captureScreenshot", json!({ "format": "png", "fromSurface": true })).await?;
    let data = shot["data"].as_str().ok_or("The page gave no picture.")?.to_string();
    let bytes = base64::engine::general_purpose::STANDARD.decode(&data).map_err(|error| error.to_string())?;
    let (width, height) = cdp::png_size(&bytes).ok_or("The page's picture is not a PNG.")?;
    let url = agent_page::without_token(&tab.inner.lock().unwrap().view.shown);
    Ok(BrowserCapture { name: format!("browser-{}.png", store::now_ms()), data, width, height, url })
}

/// A server listening in a session's folder, by the command that runs it.
#[derive(Debug, Serialize, specta::Type)]
pub struct LocalServer {
    pub port: u16,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<u64>,
}

fn server_folder(store: &Mutex<Store>, id: &str) -> Result<Option<PathBuf>, String> {
    let session = store.lock().unwrap().session(id).ok_or("This session is closed.")?;
    if ade_core::agents::attaches(&session.command) && ade_core::agents::attach::host(&session.command).is_some() {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(session.cwd)))
}

/// Remote worktrees cannot own a listener on this computer.
#[tauri::command]
pub async fn browser_servers(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<LocalServer>, String> {
    let Some(folder) = server_folder(&store, &id)? else { return Ok(Vec::new()) };
    tauri::async_runtime::spawn_blocking(move || servers::list(&folder)).await.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn stop_browser_server(store: State<'_, Mutex<Store>>, id: String, port: u16, pid: u32, started: u64) -> Result<(), String> {
    let folder = server_folder(&store, &id)?.ok_or("Cannot stop a remote server.")?;
    tauri::async_runtime::spawn_blocking(move || servers::stop(&folder, port, pid, started)).await.map_err(|error| error.to_string())?
}

/// The recent pages, most recent first.
#[tauri::command]
pub fn browser_recent(store: State<Mutex<Store>>) -> Result<Vec<RecentPage>, String> {
    history::read(&store.lock().unwrap().root)
}

/// Forgets recent page `url`, or every page.
#[tauri::command]
pub fn browser_forget(store: State<Mutex<Store>>, url: Option<String>) -> Result<(), String> {
    history::forget(&store.lock().unwrap().root, url.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The types the window's page sends and hears, registered as `ipc.rs` registers its own for `bindings.ts`: each
    /// exports under a name of its own.
    #[test]
    fn the_ipc_types_export_to_typescript() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<BrowserAddress>()
                .register::<BrowserOpening>()
                .register::<BrowserBounds>()
                .register::<BrowserAction>()
                .register::<BrowserState>()
                .register::<BrowserPick>()
                .register::<BrowserKeyEvent>()
                .register::<FindResult>()
                .register::<BrowserCapture>()
                .register::<LocalServer>()
                .register::<RecentPage>()
                .register::<import::BrowserImportSources>()
                .register::<import::BrowserImportOutcome>()
                .register::<crate::local_page::McpAppCsp>()
                .register::<crate::local_page::McpAppDocument>(),
        );
        let bindings = specta_typescript::Typescript::default().export(&types, specta_serde::PhasesFormat).unwrap();
        let names = [
            "BrowserAddress",
            "BrowserOpening",
            "BrowserBounds",
            "BrowserAction",
            "BrowserViewport",
            "BrowserAppearance",
            "BrowserState",
            "BrowserProblem",
            "BrowserPick",
            "PickedElement",
            "PickedBox",
            "BrowserKeyEvent",
            "BrowserKey",
            "FindResult",
            "BrowserCapture",
            "LocalServer",
            "RecentPage",
            "BrowserImportSourceId",
            "BrowserImportFailure",
            "BrowserImportSourceProfile",
            "BrowserImportSource",
            "BrowserImportSources",
            "BrowserImportOutcome",
            "McpAppCsp",
            "McpAppDocument",
        ];
        for name in names {
            assert!(bindings.contains(&format!("export type {name}")), "{name} is missing from:\n{bindings}");
        }
    }

    #[test]
    fn the_events_carry_their_tab_and_the_names_the_web_reads() {
        let key = BrowserKeyEvent { tab: "t".into(), key: BrowserKey::FocusNext };
        assert_eq!(serde_json::to_value(key).unwrap(), json!({ "tab": "t", "key": "focusNext" }));
        let cancelled = BrowserPick::Cancelled { tab: "t".into(), cancelled: true };
        assert_eq!(serde_json::to_value(cancelled).unwrap(), json!({ "tab": "t", "cancelled": true }));
        let failed = BrowserPick::Failed { tab: "t".into(), error: "gone".into() };
        assert_eq!(serde_json::to_value(failed).unwrap(), json!({ "tab": "t", "error": "gone" }));
        let picked = BrowserPick::Picked { tab: "t".into(), element: Box::default(), note: "n".into(), name: "e.md".into() };
        let picked = serde_json::to_value(picked).unwrap();
        assert_eq!((picked["tab"].as_str(), picked["note"].as_str(), picked["name"].as_str()), (Some("t"), Some("n"), Some("e.md")));
        assert_eq!(picked["element"]["rect"], json!({ "x": 0.0, "y": 0.0, "width": 0.0, "height": 0.0 }));
        let problem = BrowserProblem::Download { url: "https://example.com/a.zip".into() };
        assert_eq!(serde_json::to_value(problem).unwrap(), json!({ "kind": "download", "url": "https://example.com/a.zip" }));
        let action: BrowserAction = serde_json::from_value(json!({ "kind": "appearance", "appearance": "dark" })).unwrap();
        assert!(matches!(action, BrowserAction::Appearance { appearance: BrowserAppearance::Dark }));
        let address: BrowserAddress = serde_json::from_value(json!({ "kind": "file", "path": "/tmp/a.html" })).unwrap();
        assert!(matches!(address, BrowserAddress::File { path } if path == "/tmp/a.html"));
        for muted in [true, false] {
            let action: BrowserAction = serde_json::from_value(json!({ "kind": "mute", "muted": muted })).unwrap();
            assert!(matches!(action, BrowserAction::Mute { muted: asked } if asked == muted));
        }
        // Whether to mute is said outright: the action has no default to fall back on.
        assert!(serde_json::from_value::<BrowserAction>(json!({ "kind": "mute" })).is_err());
        // Opening says nothing of the sound unless asked to, and always whether the page is the user's choice.
        let opening: BrowserOpening = serde_json::from_value(json!({ "remember": true })).unwrap();
        assert_eq!((opening.remember, opening.muted), (true, None));
        let opening: BrowserOpening = serde_json::from_value(json!({ "remember": false, "muted": null })).unwrap();
        assert_eq!((opening.remember, opening.muted), (false, None));
        let opening: BrowserOpening = serde_json::from_value(json!({ "remember": false, "muted": true })).unwrap();
        assert_eq!((opening.remember, opening.muted), (false, Some(true)));
        assert!(serde_json::from_value::<BrowserOpening>(json!({ "muted": true })).is_err());
    }

    #[test]
    fn a_tab_opens_with_the_zoom_the_colours_and_the_profile_it_is_given() {
        let opening: BrowserOpening = serde_json::from_value(json!({ "remember": true })).unwrap();
        assert_eq!((opening.zoom, opening.appearance, opening.profile), (None, None, None));
        let asked = json!({ "remember": false, "zoom": 1.25, "appearance": "dark", "profile": "incognito" });
        let opening: BrowserOpening = serde_json::from_value(asked).unwrap();
        assert_eq!((opening.zoom, opening.appearance, opening.profile.as_deref()), (Some(1.25), Some(BrowserAppearance::Dark), Some("incognito")));
        // A zoom is one a page can be read at, whoever asks.
        assert_eq!((zoom_of(0.01), zoom_of(1.1), zoom_of(40.), zoom_of(f64::NAN)), (MIN_ZOOM, 1.1, MAX_ZOOM, 1.));
        // The window names a profile; what is not a name of the app's making opens nothing.
        assert_eq!(Profile::parse(opening.profile.as_deref()), Ok(Profile::Incognito));
        assert!(Profile::parse(Some("../Default")).is_err());
    }

    #[test]
    fn a_viewport_is_a_size_the_page_lays_out_at_while_its_view_keeps_its_own() {
        let asked = json!({ "kind": "viewport", "viewport": { "width": 375, "height": 667, "scale": 0.5 } });
        let BrowserAction::Viewport { viewport: Some(viewport) } = serde_json::from_value(asked).unwrap() else { panic!("not a viewport") };
        let metrics = json!({ "width": 375, "height": 667, "deviceScaleFactor": 0, "mobile": false, "scale": 0.5, "dontSetVisibleSize": true });
        assert_eq!(viewport.metrics().unwrap(), metrics);
        // None is the view's own size again, said or left out.
        for cleared in [json!({ "kind": "viewport", "viewport": null }), json!({ "kind": "viewport" })] {
            assert!(matches!(serde_json::from_value::<BrowserAction>(cleared).unwrap(), BrowserAction::Viewport { viewport: None }));
        }
        let sized = |width, height, scale| BrowserViewport { width, height, scale }.metrics();
        assert!(sized(19_200, 19_200, 1.).is_ok());
        for refused in
            [sized(0, 667, 1.), sized(375, 0, 1.), sized(19_201, 667, 1.), sized(375, 667, 0.), sized(375, 667, -0.5), sized(375, 667, 1.01), sized(375, 667, f64::NAN), sized(375, 667, f64::INFINITY)]
        {
            assert!(refused.is_err());
        }
        // A size is whole pixels, and there are none below nothing.
        for size in [json!(375.5), json!(-1)] {
            let asked = json!({ "kind": "viewport", "viewport": { "width": size, "height": 667, "scale": 1 } });
            assert!(serde_json::from_value::<BrowserAction>(asked).is_err());
        }
    }

    #[test]
    fn the_page_a_view_opened_at_goes_from_the_history_once_the_tab_is_past_it() {
        // What tauri-runtime-cef 3.0.0-alpha.8 opens a view at, cut short.
        let blank = "data:text/html;charset=utf-8,%3C!doctype%20html%3E%3Chtml%20data-tauri-cef-internal%3D%22initial-load%22%3E";
        let history =
            |current: u64, addresses: &[&str]| json!({ "currentIndex": current, "entries": addresses.iter().map(|address| json!({ "id": 1, "url": address, "title": "" })).collect::<Vec<_>>() });
        assert_eq!(opening(&history(0, &[blank])), Some(Opening::Current));
        assert_eq!(opening(&history(1, &[blank, "http://localhost:3000/"])), Some(Opening::Behind));
        // A page that failed to load is an entry under the address that failed.
        assert_eq!(opening(&history(1, &["about:blank", "https://example.test/"])), Some(Opening::Behind));
        assert_eq!(opening(&history(2, &[blank, "http://localhost:3000/", "http://localhost:3000/two"])), Some(Opening::Behind));
        assert_eq!(opening(&history(0, &["http://localhost:3000/"])), Some(Opening::Gone));
        assert_eq!(opening(&history(1, &["https://example.test/", "https://example.test/two"])), Some(Opening::Gone));
        assert_eq!(directions(&history(0, &["https://example.test/"])), Some((false, false)));
        assert_eq!(directions(&history(0, &["https://example.test/", "https://example.test/two"])), Some((false, true)));
        assert_eq!(directions(&history(1, &["https://example.test/", "https://example.test/two"])), Some((true, false)));
        assert_eq!(directions(&history(2, &[blank])), None);
        // An answer that says nothing is no reason to drop anything.
        for unread in [json!({}), json!({ "currentIndex": 0, "entries": [] }), json!({ "entries": [{ "url": blank }] }), json!({ "currentIndex": 0, "entries": [{ "title": "" }] })] {
            assert_eq!(opening(&unread), None);
        }
    }

    const PAGE: &str = "http://127.0.0.1:41000/0123456789abcdef0123456789abcdef/1";

    fn url(address: &str) -> Url {
        Url::parse(address).unwrap()
    }

    /// A tab opened at `address`, before its page commits.
    fn opened(address: &str) -> Inner {
        Inner::new("t", &url(address), address.into(), false)
    }

    /// The tab after its main frame set out for `address` and committed it, shown as `shown`.
    fn at(inner: &mut Inner, address: &str, shown: &str) -> bool {
        inner.started(&url(address));
        inner.committed(&url(address), shown)
    }

    #[test]
    fn a_new_tabs_state_names_its_sound_and_the_page_it_was_opened_for() {
        let state = serde_json::to_value(opened("https://example.com/").view).unwrap();
        assert_eq!(state["tab"], "t");
        assert_eq!(state["muted"], false);
        assert_eq!(state["audible"], false);
        // The window offers DevTools only where this build opens them.
        assert_eq!(state["devTools"], true);
        // Before the page commits: a tab closed now opens again for the same page.
        assert_eq!(state["location"], "https://example.com/");
        // A local file's tab is shown as the file from the start.
        let file = Inner::new("t", &url("http://127.0.0.1:40123/0123456789abcdef0123456789abcdef/index.html"), "file:///tmp/site/index.html".into(), false);
        assert_eq!(file.view.location.as_deref(), Some("file:///tmp/site/index.html"));
        // A Page server's address is not handed on even then, and the state says so with a null, not by silence.
        let page = serde_json::to_value(opened(PAGE).view).unwrap();
        assert_eq!(page["location"], Value::Null);
        assert!(page.as_object().unwrap().contains_key("location"));
    }

    #[test]
    fn the_location_is_the_committed_page_as_the_address_bar_shows_it() {
        let mut inner = opened("https://example.com/");
        at(&mut inner, "https://example.com/", "https://example.com/");
        assert_eq!(inner.view.location.as_deref(), Some("https://example.com/"));
        // A redirect commits where it ended.
        inner.started(&url("https://example.com/old"));
        inner.committed(&url("https://example.com/new"), "https://example.com/new");
        assert_eq!(inner.view.location.as_deref(), Some("https://example.com/new"));
        // The page moves itself: pushState, a fragment.
        inner.moved(&url("https://example.com/new#part"), "https://example.com/new#part".into());
        assert_eq!((inner.view.shown.as_str(), inner.view.location.as_deref()), ("https://example.com/new#part", Some("https://example.com/new#part")));
        // A local file is served from an address of this tab's own; the location is the file, which any tab opens.
        at(&mut inner, "http://127.0.0.1:40123/0123456789abcdef0123456789abcdef/index.html", "file:///tmp/site/index.html");
        assert_eq!(inner.view.location.as_deref(), Some("file:///tmp/site/index.html"));
        assert_eq!(serde_json::to_value(&inner.view).unwrap()["location"], "file:///tmp/site/index.html");
    }

    #[test]
    fn a_page_servers_address_is_never_the_location() {
        let mut inner = opened("https://example.com/");
        at(&mut inner, "https://example.com/", "https://example.com/");
        at(&mut inner, PAGE, PAGE);
        assert_eq!(inner.view.location, None);
        inner.moved(&url(&format!("{PAGE}#answer")), format!("{PAGE}#answer"));
        assert_eq!(inner.view.location, None);
        // Nor when the Page server is gone and the address fails.
        inner.started(&url(PAGE));
        assert!(inner.failed(&url(PAGE), PAGE.into()));
        assert_eq!(inner.view.location, None);
        assert!(!serde_json::to_string(&inner.view.location).unwrap().contains("0123456789abcdef"));
        at(&mut inner, "https://example.com/next", "https://example.com/next");
        assert_eq!(inner.view.location.as_deref(), Some("https://example.com/next"));
    }

    #[test]
    fn a_finished_page_cannot_become_unreachable_while_its_renderer_exits() {
        let address = "https://example.com/";
        let mut inner = opened(address);
        at(&mut inner, address, address);
        inner.loading_changed(false);
        assert!(!inner.failed(&url(address), address.into()));
        assert_eq!(inner.view.problem, None);
        inner.renderer_terminated();
        assert_eq!(inner.view.problem, Some(BrowserProblem::Crashed { url: address.into() }));
        inner.started(&url(address));
        assert!(inner.failed(&url(address), address.into()));
        inner.loading_changed(false);
        assert_eq!(inner.view.problem, Some(BrowserProblem::Unreachable { url: address.into() }));
    }

    #[test]
    fn a_failed_load_names_the_address_to_try_again() {
        let mut inner = opened("http://127.0.0.1:9/");
        inner.started(&url("http://127.0.0.1:9/"));
        assert!(inner.failed(&url("http://127.0.0.1:9/"), "http://127.0.0.1:9/".into()));
        assert_eq!(inner.view.problem, Some(BrowserProblem::Unreachable { url: "http://127.0.0.1:9/".into() }));
        assert_eq!(inner.view.location.as_deref(), Some("http://127.0.0.1:9/"));
        // Setting out again clears the notice; the location stays until a page commits or fails.
        inner.started(&url("https://example.com/"));
        assert_eq!((inner.view.problem.clone(), inner.view.location.as_deref()), (None, Some("http://127.0.0.1:9/")));
        inner.committed(&url("https://example.com/"), "https://example.com/");
        assert_eq!(inner.view.location.as_deref(), Some("https://example.com/"));
    }

    #[test]
    fn stop_before_the_frame_starts_and_late_errors_from_replaced_loads() {
        let mut inner = opened("https://example.com/");
        let slow = url("https://example.com/slow");
        inner.stopped = true;
        inner.started(&slow);
        assert!(!inner.failed(&slow, slow.to_string()));
        assert!(inner.view.problem.is_none());
        let next = url("https://example.com/next");
        inner.started(&slow);
        inner.started(&next);
        assert!(!inner.failed(&slow, slow.to_string()));
        assert!(inner.failed(&next, next.to_string()));
        assert_eq!(inner.view.problem, Some(BrowserProblem::Unreachable { url: next.to_string() }));
    }

    #[test]
    fn late_failure_after_renderer_termination_preserves_recovery() {
        let address = "https://example.com/";
        let mut inner = opened(address);
        let page = url(address);
        inner.started(&page);
        inner.committed(&page, address);
        inner.renderer_terminated();
        assert!(!inner.failed(&page, address.into()));
        assert_eq!(inner.view.problem, Some(BrowserProblem::Crashed { url: address.into() }));
        inner.started(&page);
        assert!(inner.failed(&page, address.into()));
        assert_eq!(inner.view.problem, Some(BrowserProblem::Unreachable { url: address.into() }));
    }

    #[test]
    fn a_page_that_arrived_is_not_unreachable_when_its_process_ends_while_it_loads() {
        let address = "https://example.com/";
        let mut inner = opened(address);
        let page = url(address);
        inner.started(&page);
        inner.committed(&page, address);
        assert!(!inner.failed(&page, address.into()));
        inner.renderer_terminated();
        assert_eq!(inner.view.problem, Some(BrowserProblem::Crashed { url: address.into() }));
        // The failure of the load that a second one for the same address replaced can arrive after the second started.
        inner.started(&page);
        assert!(inner.failed(&page, address.into()));
        inner.committed(&page, address);
        assert_eq!(inner.view.problem, None);
    }

    #[test]
    fn a_load_that_did_not_fail_keeps_the_location() {
        let mut inner = opened("https://example.com/");
        at(&mut inner, "https://example.com/", "https://example.com/");
        // The user stopped it.
        inner.started(&url("https://example.com/slow"));
        inner.stopped = true;
        assert!(!inner.failed(&url("https://example.com/slow"), "https://example.com/slow".into()));
        // A newer load replaced it.
        inner.started(&url("https://example.com/first"));
        inner.started(&url("https://example.com/second"));
        assert!(!inner.failed(&url("https://example.com/first"), "https://example.com/first".into()));
        assert_eq!((inner.view.problem.clone(), inner.view.location.as_deref()), (None, Some("https://example.com/")));
        // It became a download: the tab says so, and stays where it was.
        inner.started(&url("https://example.com/a.zip"));
        inner.view.problem = Some(BrowserProblem::Download { url: "https://example.com/a.zip".into() });
        inner.failed(&url("https://example.com/a.zip"), "https://example.com/a.zip".into());
        assert_eq!(inner.view.problem, Some(BrowserProblem::Download { url: "https://example.com/a.zip".into() }));
        assert_eq!(inner.view.location.as_deref(), Some("https://example.com/"));
    }

    #[test]
    fn a_new_document_is_silent_until_it_says_otherwise_and_the_mute_stays() {
        let mut inner = opened("https://example.com/");
        at(&mut inner, "https://example.com/", "https://example.com/");
        inner.view.muted = true;
        inner.view.audible = true;
        inner.view.title = "Song".into();
        at(&mut inner, "https://example.com/next", "https://example.com/next");
        // CEF's mute is the browser's, not the document's.
        assert!(inner.view.muted);
        assert!(!inner.view.audible);
        assert_eq!(inner.view.title, "");
    }

    #[test]
    fn only_a_page_the_user_opened_joins_the_recent_ones() {
        let mut inner = Inner::new("t", &url("https://example.com/"), "https://example.com/".into(), true);
        assert!(at(&mut inner, "https://example.com/", "https://example.com/"));
        assert_eq!(inner.remembered.as_deref(), Some("https://example.com/"));
        // A link the page followed is not the user's choice.
        assert!(!at(&mut inner, "https://example.com/linked", "https://example.com/linked"));
        assert_eq!(inner.remembered, None);
    }

    #[test]
    fn the_audio_script_reports_only_what_the_tab_reads() {
        assert!(scripts::AUDIO_SCRIPT.contains(scripts::BINDING));
        assert!(scripts::AUDIO_SCRIPT.contains("JSON.stringify({ audible })"));
        assert!(scripts::AUDIO_SCRIPT.contains("globalThis.__adeAudio = send"));
        assert!(scripts::AUDIO_REPORT.contains("__adeAudio"));
        // The report is a boolean under `audible`; the key reports never carry it.
        assert!(!scripts::KEYS_SCRIPT.contains("audible"));
    }
}
