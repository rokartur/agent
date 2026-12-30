//! The browser tab (`browser-tab.tsx`): T3 Code's preview as a tab of the session's dock (license in
//! web/public/licenses/t3-code-MIT.txt). The page is a native view that ade/host/src/browser.rs opens in a profile of
//! its own and with no way into the app; this is its address bar, its buttons and what shows while there is no page.
//!
//! A panel may show several of these at once, one in front. Each has a native view, a state and a sound of its own, and
//! none belongs to a session: its status says what outlives it, where it was and whether it is muted.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::layout::Tab;
use ade_host::browser::automation::AgentBrowserAction;
use ade_host::browser::{BrowserAction, RecentPage};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncApp, Bounds, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, SharedString, Subscription, Task,
    WeakEntity, Window, canvas, div, point, px,
};

use super::address::{self, Address};
use super::agents::{self, Agents};
use super::api::{self, AgentTab, Found, Fresh, Native, Pick, Pressed, Problem, Queue, State};
use super::capture::{self, Attachment};
use super::comment;
use super::device_bar::{self, Rails, Toolbar};
use super::keys::{self, Key, Recovery};
use super::menu::{self, Action};
use super::prefs::{self, Appearance};
use super::recording::Bar;
use super::servers::Servers;
use super::strip::Strip;
use super::viewport::{self, Direction, Extent, Viewport, extent};
use super::views::{self, Ask as Start, Notice, Picking};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::dock::layout::agent_tab_id;
use crate::ui::files::annotate;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::{Align, Menu};
use crate::ui::kit::overlay;
use crate::ui::nav::{self, Shown};
use crate::ui::tabs::{Ask, Status, TabContent};
use crate::ui::terminal::find::{Find, FindBar, in_small, keyed_tool, tool};
use crate::{host, pages};

const NOTICE: Duration = Duration::from_secs(4);
/// How long a page that was started again has to show itself before the tab says it stopped working.
const RECOVERY_SETTLE: Duration = Duration::from_secs(5);
/// How long the arrow keys' steps wait for another before the page takes the new size.
const STEPS_REST: Duration = Duration::from_millis(150);
const MAC: bool = cfg!(target_os = "macos");
/// The recent pages the start page lists.
const RECENT: &str = "browser-recent";

/// The size a page lays out at when that is not its view's own, and how much smaller it is drawn.
type Emulation = Option<(Extent, f64)>;

/// Where the native view is and what it lays out at, and where it goes next.
#[derive(Default)]
struct Placing {
    /// None is not known.
    placed: Option<Option<Bounds<Pixels>>>,
    emulated: Option<Emulation>,
    /// A drag passes through many; only the last counts.
    wanted: Option<(Option<Bounds<Pixels>>, Option<Emulation>)>,
}

/// A rail held by the pointer or stepped with the keys.
struct Resizing {
    direction: Direction,
    size: Extent,
    held: Option<Grip>,
    /// Commits the steps once the keys rest.
    rest: Option<Task<()>>,
}

/// What a drag started from.
struct Grip {
    origin: Point<Pixels>,
    start: Extent,
    room: Extent,
    scale: f64,
}

struct Finding {
    bar: FindBar,
    found: Option<Found>,
}

/// The browser tab, one an agent opened included.
pub struct Browser {
    /// The agent whose native view this shows: it was there before, and stays when this goes.
    agent: Option<String>,
    native: Native,
    /// The session it was opened for; a tab of the dock follows the one in front.
    session: Option<String>,
    floats: bool,
    shown: Entity<Shown>,
    focus: FocusHandle,
    status: Entity<Status>,
    queue: Queue,
    /// Whether the tab has a native page, from the first address opened until it goes back to its start page.
    opened: bool,
    /// A first page is on its way to a native view that does not exist yet.
    arriving: bool,
    /// The page is closing on the way back to the start page. A busy one takes its time, and the user may type meanwhile.
    leaving: bool,
    /// The address asked for while the last page was closing.
    next: Option<(Address, bool)>,
    /// A page to open once the tab is in front and has a place.
    request: Option<(String, bool)>,
    state: Option<State>,
    address: Entity<InputState>,
    /// Whether the user typed in the address field since they last left a page.
    typed: bool,
    /// What the field was last given, to know what the user writes from it.
    given: String,
    error: SharedString,
    /// What the tab last attached to the message, for a few seconds.
    attached: SharedString,
    finding: Option<Finding>,
    /// Counts the times a field of the tab was given the keyboard by a key or the menu.
    fields_asked: usize,
    /// The notice over the page the user closed; a new one shows again.
    dismissed: Option<Problem>,
    commenting: bool,
    /// The session a pick is for.
    pick_owner: Option<String>,
    capturing: bool,
    /// A dialog over the page: a comment or a drawing.
    zoom: f64,
    zoom_shown: bool,
    /// The size the page lays out at: the tab's own, or one of its own under the device toolbar.
    viewport: Viewport,
    /// The shape the device toolbar holds the page to, as width over height.
    ratio: Option<f64>,
    toolbar: Entity<Toolbar>,
    resizing: Option<Resizing>,
    /// The tab's place for the page, in the window, as the last frame had it.
    stage: Option<Bounds<Pixels>>,
    placing: Rc<std::cell::RefCell<Placing>>,
    /// The profile the tab's pages keep their cookies, storage and cache in; this device's default when none.
    profile: Option<String>,
    /// The profile the native view opened in.
    view_profile: Option<String>,
    /// A page whose process ended is being started again; the tab says nothing of it until this.
    manual_reload: bool,
    crashed: bool,
    recovery: Recovery,
    /// Whether the page's sound should be off.
    silent: bool,
    /// What the native view was last made to hold of its sound; none without a view.
    sound: Option<bool>,
    /// It is the tab its panel shows in front.
    front: bool,
    strip: Option<Entity<Strip>>,
    /// The size the agent that works with the tab last said or heard.
    said_viewport: Option<Viewport>,
    recording: Entity<Bar>,
    recent: Option<(Held<Vec<RecentPage>>, Subscription)>,
    servers: Option<Entity<Servers>>,
    _notice: Option<Task<()>>,
    _zoomed: Option<Task<()>>,
    _recovering: Option<Task<()>>,
    _changes: Vec<Subscription>,
}

impl Focusable for Browser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Where the native page goes in the tab's place for it, and what it is told to lay out at.
fn page_placement(place: Bounds<Pixels>, device: Viewport, zoom: f64) -> (Bounds<Pixels>, Emulation) {
    if device == Viewport::Fill {
        return (place, None);
    }
    let layout = viewport::device_layout(extent_of(place), device, zoom);
    (layout.bounds(place.origin), viewport::emulation(device, layout, zoom))
}

type Pressing = Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>;

/// Asks the tab's page for `action`.
fn does(action: fn() -> BrowserAction, cx: &mut Context<Browser>) -> Pressing {
    Box::new(cx.listener(move |this: &mut Browser, _, _, cx| this.act(action(), cx)))
}

fn extent_of(bounds: Bounds<Pixels>) -> Extent {
    extent(f32::from(bounds.size.width).into(), f32::from(bounds.size.height).into())
}

fn rect(bounds: Bounds<Pixels>) -> ade_host::browser::BrowserBounds {
    api::bounds(f32::from(bounds.origin.x).into(), f32::from(bounds.origin.y).into(), extent_of(bounds))
}

/// The find bar's count, as other find bars in the app show it.
fn find_count(query: &str, found: Option<Found>) -> SharedString {
    match found.filter(|_| !query.is_empty()) {
        None => SharedString::default(),
        Some(Found { matches: 0, .. }) => "No matches".into(),
        Some(Found { matches, active }) => format!("{active} of {matches}").into(),
    }
}

impl Browser {
    /// The tab `tab` of the dock.
    pub fn new(tab: Tab, session: Option<String>, window: &mut Window, cx: &mut Context<Browser>) -> Browser {
        let agent = agent_tab_id(&tab).map(str::to_string);
        let profile = match tab {
            Tab::Browser { profile, .. } => profile,
            _ => None,
        };
        Browser::of(agent, profile, session, false, window, cx)
    }

    /// The page of the floating preview: an agent's tab, or `url` in a view of its own.
    pub fn floating(session: String, url: String, agent: Option<String>, window: &mut Window, cx: &mut Context<Browser>) -> Browser {
        let mut browser = Browser::of(agent.clone(), None, Some(session), true, window, cx);
        browser.front = true;
        browser.request = agent.is_none().then_some((url, false));
        browser
    }

    fn of(agent: Option<String>, profile: Option<String>, session: Option<String>, floats: bool, window: &mut Window, cx: &mut Context<Browser>) -> Browser {
        let native = Native { window: host::label(window, cx), id: agent.clone().unwrap_or_else(super::uuid) };
        let queue = match &agent {
            Some(agent) => agents::queue(agent, cx),
            None => Queue::new(cx),
        };
        let placeholder = tr("Search, or type an address or a file path", cx);
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let shown = nav::shown(window, cx);
        let known = agent.as_deref().and_then(|agent| agents::tab(agent, cx));
        let this = cx.weak_entity();
        #[cfg(feature = "driver")]
        cx.default_global::<Known>().0.push(this.clone());
        let toolbar = {
            let this = this.clone();
            cx.new(|cx| {
                Toolbar::new(
                    move |viewport, ratio, _, cx| {
                        let _ = this.update(cx, |browser, cx| browser.set_viewport(viewport, ratio, cx));
                    },
                    window,
                    cx,
                )
            })
        };
        let recording = {
            let fail = move |error: String, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |browser, cx| browser.fail(error, cx));
            };
            cx.new(|_| Bar::new(native.clone(), fail))
        };
        let changes = vec![
            host::on_in(api::STATE, window, cx, |this: &mut Browser, state: State, window, cx| {
                if state.tab == this.native.id {
                    this.hear(state, window, cx);
                }
            }),
            host::on_in(api::PICK, window, cx, |this, pick: Pick, window, cx| {
                if pick.tab() == this.native.id {
                    this.picked(pick, window, cx);
                }
            }),
            host::on_in(api::KEY, window, cx, |this, Pressed { tab, key }, window, cx| {
                if tab == this.native.id {
                    this.press(key, window, cx);
                }
            }),
            cx.subscribe_in(&address, window, |this, _, event: &InputEvent, window, cx| this.address_changed(event, window, cx)),
            cx.observe_in(&shown, window, |this, _, _, cx| {
                if this.pick_owner.is_some() && this.pick_owner != this.session(cx) {
                    this.toggle_pick(false, cx);
                }
                cx.notify();
            }),
            cx.observe_global_in::<Agents>(window, |this, window, cx| this.follow_agent(window, cx)),
            cx.observe(&recording, |_, _, cx| cx.notify()),
            crate::storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| this.release(cx)),
        ];
        let opened = agent.is_some();
        let mut browser = Browser {
            native,
            session,
            floats,
            shown,
            focus: cx.focus_handle(),
            status: cx.new(|_| Status::default()),
            queue,
            opened,
            arriving: false,
            leaving: false,
            next: None,
            request: None,
            state: None,
            address,
            typed: false,
            given: String::new(),
            error: SharedString::default(),
            attached: SharedString::default(),
            finding: None,
            fields_asked: 0,
            dismissed: None,
            commenting: false,
            pick_owner: None,
            capturing: false,
            zoom: 1.,
            zoom_shown: false,
            viewport: known.as_ref().map_or_else(|| prefs::get(cx).viewport, |known| known.viewport),
            ratio: None,
            toolbar,
            resizing: None,
            stage: None,
            // A new view has its own size, and an agent's whatever the agent gave it.
            placing: Rc::new(std::cell::RefCell::new(Placing { placed: None, emulated: (!opened).then_some(None), wanted: None })),
            profile,
            view_profile: known.as_ref().map(|known| known.profile.clone()),
            manual_reload: false,
            crashed: false,
            recovery: Recovery::default(),
            // An agent's page is quiet until the user wants to hear it.
            silent: opened,
            sound: None,
            front: false,
            strip: None,
            said_viewport: known.map(|known| known.viewport),
            recording,
            recent: None,
            servers: None,
            _notice: None,
            _zoomed: None,
            _recovering: None,
            _changes: changes,
            agent,
        };
        browser.follow_agent(window, cx);
        browser.ask_state(window, cx);
        browser.sync_sound(cx);
        browser.tell(cx);
        browser
    }

    pub fn is_front(&self) -> bool {
        self.front
    }

    /// The session whose message gets the picked elements and screenshots, and whose folder the servers come from.
    fn session(&self, cx: &App) -> Option<String> {
        if self.floats { self.session.clone() } else { self.shown.read(cx).session.clone().or_else(|| self.session.clone()) }
    }

    /// What an agent that works with the tab made of it, whoever opened it.
    fn shared(&self, cx: &App) -> Option<AgentTab> {
        agents::tab(&self.native.id, cx).filter(|tab| self.agent.is_some() || tab.by_user)
    }

    /// Something lies over the tab's place, or shows this page instead.
    fn covered(&self, cx: &App) -> bool {
        self.shown.read(cx).covered || !self.floats && cx.try_global::<Agents>().is_some_and(|agents| agents.floating.is_some())
    }

    fn problem(&self) -> Option<&Problem> {
        self.state.as_ref()?.problem.as_ref()
    }

    fn replaced(&self) -> bool {
        self.problem().is_some_and(Problem::replaces_page)
    }

    fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Browser>) {
        self.error = error.into();
        cx.notify();
    }

    /// Adds to the line of requests; what goes wrong shows in the tab.
    fn enqueue<F: Future<Output = Result<(), String>> + 'static>(&self, cx: &mut Context<Browser>, run: impl FnOnce(WeakEntity<Browser>, AsyncApp) -> F + 'static) {
        let this = cx.weak_entity();
        self.queue.add(move |cx| async move {
            let mut after = cx.clone();
            if let Err(error) = run(this.clone(), cx).await {
                let _ = this.update(&mut after, |this, cx| this.fail(error, cx));
            }
        });
    }

    fn act(&self, action: BrowserAction, cx: &mut Context<Browser>) {
        let native = self.native.clone();
        self.enqueue(cx, move |_, cx| async move { cx.update(|cx| native.act(action, cx)).await });
    }

    /// Gives the page the keyboard, unless a field of the tab asked for it before the page's turn came.
    fn focus_page(&self, cx: &mut Context<Browser>) {
        let (native, asked) = (self.native.clone(), self.fields_asked);
        self.enqueue(cx, move |this, cx| async move {
            if !this.read_with(&cx, |this, _| this.fields_asked == asked).unwrap_or(false) {
                return Ok(());
            }
            cx.update(|cx| native.act(BrowserAction::Focus, cx)).await
        });
    }

    /// Beside the line: a dialog holds whatever the line waits for until it is answered.
    fn act_for_agent(&self, action: AgentBrowserAction, cx: &mut Context<Browser>) {
        let asked = self.native.for_agent(action, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = asked.await {
                let _ = this.update(cx, |this, cx| this.fail(error, cx));
            }
        })
        .detach();
    }

    // What the native view and its agent say.

    fn hear(&mut self, state: State, window: &mut Window, cx: &mut Context<Browser>) {
        self.zoom = state.zoom;
        if self.state.as_ref().is_none_or(|known| known.url != state.url)
            && let Some(finding) = &mut self.finding
        {
            // A new page starts a new search.
            finding.found = None;
        }
        let shown = state.shown.clone();
        self.state = Some(state);
        if !self.leaving && !self.address.focus_handle(cx).is_focused(window) {
            self.write_address(&shown, window, cx);
        }
        self.recover(cx);
        self.tell(cx);
        cx.notify();
    }

    /// An agent's page was there before the tab: what it reported so far is asked for, and what it reports next is newer.
    fn ask_state(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        if self.agent.is_none() {
            return;
        }
        let asked = self.native.state(cx);
        cx.spawn_in(window, async move |this, cx| {
            // One that closed meanwhile leaves the window.
            if let Ok(state) = asked.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.state.is_none() {
                        this.hear(state, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn follow_agent(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        let shared = self.shared(cx);
        if let Some(shared) = &shared {
            if self.view_profile.is_none() {
                self.view_profile = Some(shared.profile.clone());
            }
            match &self.strip {
                Some(strip) => strip.update(cx, |strip, cx| strip.follow(shared.clone(), window, cx)),
                None => {
                    let this = cx.weak_entity();
                    let (agent, act) = (shared.clone(), move |action, _: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| this.act_for_agent(action, cx));
                    });
                    self.strip = Some(cx.new(|cx| Strip::new(agent, act, window, cx)));
                }
            }
            // The agent resized its tab, or the user did in the device toolbar. An agent that comes to the user's tab
            // hears its size before it says one.
            if self.said_viewport.is_some_and(|said| said != shared.viewport) {
                self.said_viewport = Some(shared.viewport);
                // Out of sight the agent's own resize went straight to the view.
                self.placing.borrow_mut().emulated = None;
                (self.viewport, self.ratio) = (shared.viewport, None);
            }
            self.say_viewport(cx);
        } else {
            (self.strip, self.said_viewport) = (None, None);
        }
        cx.notify();
    }

    fn say_viewport(&mut self, cx: &mut Context<Browser>) {
        if self.said_viewport != Some(self.viewport) {
            self.said_viewport = Some(self.viewport);
            self.act_for_agent(AgentBrowserAction::Viewport { setting: self.viewport.to_value() }, cx);
        }
    }

    fn set_viewport(&mut self, viewport: Viewport, ratio: Option<f64>, cx: &mut Context<Browser>) {
        (self.viewport, self.ratio) = (viewport, ratio);
        if self.shared(cx).is_some() {
            self.say_viewport(cx);
        }
        cx.notify();
    }

    /// A page whose process ended starts again by itself, a few times; then the tab says so and waits.
    fn recover(&mut self, cx: &mut Context<Browser>) {
        let crashed = self.opened && matches!(self.problem(), Some(Problem::Crashed { .. }));
        if std::mem::replace(&mut self.crashed, crashed) == crashed {
            return;
        }
        self.manual_reload = false;
        if !crashed {
            self._recovering = None;
            // The page that comes back is another process: it is told the size it lays out at again, as a new view is.
            self.placing.borrow_mut().emulated = Some(None);
            return;
        }
        let Some(delay) = self.recovery.crashed(Instant::now()) else {
            self.manual_reload = true;
            return;
        };
        self._recovering = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| this.act(BrowserAction::Reload, cx));
            cx.background_executor().timer(RECOVERY_SETTLE).await;
            // A page that does not come back is the user's to start.
            let _ = this.update(cx, |this, cx| {
                this.manual_reload = true;
                cx.notify();
            });
        }));
    }

    /// What the panel keeps of the tab.
    fn tell(&self, cx: &mut Context<Browser>) {
        let state = self.state.as_ref().filter(|_| self.opened);
        let location = match state {
            Some(state) => state.location.clone(),
            // It has yet to start where it was told to, or its first page has no native view yet.
            None if self.arriving => self.status.read(cx).location.clone(),
            None => self.request.as_ref().map(|(url, _)| url.clone()),
        };
        let title = state.map(|state| state.title.clone()).filter(|title| !title.is_empty());
        let next = Status { title: title.map(Into::into), audible: state.is_some_and(|state| state.audible), muted: self.silent, location, ..Status::default() };
        if *self.status.read(cx) != next {
            self.status.update(cx, |status, cx| {
                *status = next;
                cx.notify();
            });
        }
    }

    /// The panel changed its mind about the sound of a page that is open.
    fn sync_sound(&mut self, cx: &mut Context<Browser>) {
        if !self.opened || self.sound == Some(self.silent) {
            return;
        }
        let native = self.native.clone();
        self.enqueue(cx, move |this, mut cx| async move {
            // An address opened meanwhile may have asked for it already.
            let Ok(Some(silent)) = this.read_with(&cx, |this, _| (this.sound != Some(this.silent)).then_some(this.silent)) else { return Ok(()) };
            let done = cx.update(|cx| native.act(BrowserAction::Mute { muted: silent }, cx)).await;
            let _ = this.update(&mut cx, |this, cx| {
                // A view that refused holds what it held: the panel hears so, and the tab says why.
                let holds = if done.is_ok() { silent } else { !silent };
                this.sound = Some(holds);
                if done.is_err() && this.silent == silent {
                    this.silent = holds;
                }
                this.tell(cx);
            });
            done
        });
    }

    // Opening pages and leaving them.

    fn write_address(&mut self, text: &str, window: &mut Window, cx: &mut Context<Browser>) {
        self.given = text.into();
        if self.address.read(cx).value() != text {
            let text = text.to_string();
            self.address.update(cx, |field, cx| field.set_value(text, window, cx));
        }
    }

    fn address_changed(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Browser>) {
        match event {
            // The address of the page that closes may be typed again meanwhile.
            InputEvent::Change => self.typed |= self.leaving || self.address.read(cx).value() != self.given.as_str(),
            InputEvent::PressEnter { .. } => {
                let text = self.address.read(cx).value().to_string();
                self.open(&text, true, window, cx);
            }
            InputEvent::Focus => self.address.update(cx, |field, cx| field.select_all(window, cx)),
            InputEvent::Blur => cx.notify(),
        }
    }

    /// Text that is not an address goes to the engine this device chose in Settings.
    fn open(&mut self, input: &str, remember: bool, window: &mut Window, cx: &mut Context<Browser>) {
        match address::resolve(input, &prefs::get(cx).search_template()) {
            Ok(target) => self.go(target, remember, window, cx),
            Err(error) => {
                let said = tr(&error.to_string(), cx);
                self.fail(said, cx);
            }
        }
    }

    fn leave_address(&self, window: &mut Window, cx: &mut Context<Browser>) {
        if self.address.focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
    }

    fn go(&mut self, target: Address, remember: bool, window: &mut Window, cx: &mut Context<Browser>) {
        self.write_address(&address::shown(&target), window, cx);
        self.leave_address(window, cx);
        // It needs a view of its own: the one that is closing takes no page any more.
        if self.leaving {
            self.next = Some((target, remember));
            return;
        }
        let Some(stage) = self.stage else {
            self.request = Some((address::shown(&target), remember));
            return self.tell(cx);
        };
        let fresh = !self.opened && !self.arriving;
        // A new view starts as Settings says by now: at its zoom, and at the size its page is then laid out for.
        let start = prefs::get(cx);
        if fresh {
            self.zoom = start.zoom;
            (self.viewport, self.ratio) = (start.viewport, None);
        }
        let at = page_placement(stage, self.device(), self.zoom).0;
        (self.error, self.dismissed, self.request) = (SharedString::default(), None, None);
        // The profile asked for, or this device's default when none is or the one asked for is gone.
        let profile = self.profile.as_deref().and_then(|id| start.profile(id)).map_or(start.default_profile.clone(), |profile| profile.id);
        if fresh {
            self.placing.borrow_mut().placed = Some(Some(at));
            self.view_profile = Some(profile.clone());
            self.arriving = true;
        }
        let made = fresh.then_some(Fresh { zoom: start.zoom, appearance: start.appearance, profile });
        let (native, session) = (self.native.clone(), self.session(cx));
        self.enqueue(cx, move |this, mut cx| async move {
            // A new view is silent before its page can play; an open one is made to agree with the panel again.
            let Ok(quiet) = this.read_with(&cx, |this, _| this.silent) else { return Ok(()) };
            let opened = cx.update(|cx| native.open(target, rect(at), remember, quiet, made, session, cx)).await;
            let _ = this.update(&mut cx, |this, cx| {
                this.arriving = false;
                if opened.is_ok() {
                    this.sound = Some(quiet);
                    this.opened = true;
                    // The panel may have changed its mind meanwhile.
                    this.sync_sound(cx);
                }
                this.tell(cx);
                cx.notify();
            });
            opened
        });
        self.tell(cx);
        cx.notify();
    }

    /// Back to the start page: the native view closes, and the next page gets a new one.
    fn home(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        if self.leaving {
            return;
        }
        (self.typed, self.leaving) = (false, true);
        let native = self.native.clone();
        let handle = window.window_handle();
        self.enqueue(cx, move |this, mut cx| async move {
            let closed = cx.update(|cx| native.act(BrowserAction::Close, cx)).await;
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| match closed {
                    Ok(()) => this.start_over(window, cx),
                    Err(_) => this.leaving = false,
                });
            });
            closed
        });
        cx.notify();
    }

    fn start_over(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        // A new id for each native view: one closing frees its label only after a while.
        self.native.id = super::uuid();
        (self.leaving, self.opened, self.arriving, self.state, self.finding, self.view_profile) = (false, false, false, None, None, None);
        // What the user has typed since they left the page is the next address, not the last one's.
        // The page may have taken the keyboard back since.
        if !self.typed {
            self.write_address("", window, cx);
        }
        (self.viewport, self.ratio, self.zoom) = (prefs::get(cx).viewport, None, 1.);
        *self.placing.borrow_mut() = Placing { emulated: Some(None), ..Placing::default() };
        (self.recovery, self.crashed, self.manual_reload, self._recovering) = (Recovery::default(), false, false, None);
        self.sound = None;
        query::invalidate(RECENT, cx);
        if let Some((target, remember)) = self.next.take() {
            self.go(target, remember, window, cx);
        }
        self.tell(cx);
        cx.notify();
    }

    /// The tab goes: after whatever is still under way its page closes. An agent's page only goes out of sight.
    fn release(&mut self, cx: &mut App) {
        pages::show(&self.native.label(), false, cx);
        let (native, agent) = (self.native.clone(), self.agent.is_some());
        self.placing.borrow_mut().wanted = None;
        self.queue.add(move |cx| async move {
            // One that closed meanwhile has nothing to hide.
            let _ = cx.update(|cx| if agent { native.place(None, cx) } else { native.act(BrowserAction::Close, cx) }).await;
        });
    }

    fn outside(&self, url: String, cx: &mut Context<Browser>) {
        let opening = host::call(move |app| async move { ade_host::thread::open_link(app.state(), String::new(), url).await }, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                let _ = this.update(cx, |this, cx| this.fail(error, cx));
            }
        })
        .detach();
    }

    fn forget(&self, page: Option<String>, cx: &mut Context<Browser>) {
        let forgetting = api::forget(page, cx);
        cx.spawn(async move |this, cx| {
            let done = forgetting.await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => query::invalidate(RECENT, cx),
                Err(error) => this.fail(error, cx),
            });
        })
        .detach();
    }

    // What goes to the message.

    fn attach(&mut self, files: Vec<Attachment>, done: String, cx: &mut Context<Browser>) {
        let Some(session) = self.session(cx) else {
            let said = tr("Open the browser from a session to attach to its message.", cx);
            return self.fail(said, cx);
        };
        super::attach(&session, files, cx);
        self.attached = done.into();
        self._notice = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.attached = SharedString::default();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn toggle_pick(&mut self, on: bool, cx: &mut Context<Browser>) {
        self.pick_owner = on.then(|| self.session(cx)).flatten();
        self.commenting = false;
        let native = self.native.clone();
        self.enqueue(cx, move |_, cx| async move { cx.update(|cx| native.pick(on, cx)).await });
        cx.notify();
    }

    fn picked(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Browser>) {
        match pick {
            Pick::Failed { error, .. } => self.fail(error, cx),
            Pick::Picked { element, note, name, .. } if self.pick_owner.is_some() && self.pick_owner == self.session(cx) => {
                if self.commenting {
                    self.annotate(Some(capture::Picked { element, note, name }), window, cx);
                } else {
                    let done = capture::attached_element(&element.tag);
                    self.attach(vec![Attachment::markdown(name, &note)], done, cx);
                }
            }
            _ => {}
        }
        (self.pick_owner, self.commenting) = (None, false);
        cx.notify();
    }

    /// Asks for a comment on the picked element, or on an area of the page for none.
    fn annotate(&mut self, pick: Option<capture::Picked>, window: &mut Window, cx: &mut Context<Browser>) {
        let Some(owner) = self.pick_owner.take().filter(|owner| Some(owner) == self.session(cx).as_ref()) else { return };
        let (native, handle) = (self.native.clone(), window.window_handle());
        self.with_shot(cx, move |this, mut cx| async move {
            if pick.is_none() {
                cx.update(|cx| native.pick(false, cx)).await?;
            }
            let shot = cx.update(|cx| native.capture(cx)).await?;
            if pick.as_ref().is_some_and(|pick| pick.element.url != shot.url) {
                return Err("The page changed. Pick the element again.".into());
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.session(cx).as_ref() == Some(&owner) && this.native == native {
                        this.ask_comment(owner, shot, pick, window, cx);
                    }
                });
            });
            Ok(())
        });
    }

    fn ask_comment(&mut self, owner: String, shot: api::Shot, pick: Option<capture::Picked>, window: &mut Window, cx: &mut Context<Browser>) {
        let this = cx.weak_entity();
        let attach = move |files: Vec<Attachment>, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if this.session(cx).as_ref() == Some(&owner) {
                    let done = tr("Attached the comment and screenshot to the message.", cx).to_string();
                    this.attach(files, done, cx);
                }
            });
        };
        comment::open(shot, pick, attach, window, cx);
    }

    /// Does a job of the line that takes a picture, and says so meanwhile.
    fn with_shot<F: Future<Output = Result<(), String>> + 'static>(&self, cx: &mut Context<Browser>, run: impl FnOnce(WeakEntity<Browser>, AsyncApp) -> F + 'static) {
        self.enqueue(cx, move |this, mut cx| async move {
            let mut set = |on: bool| {
                let _ = this.update(&mut cx, |this, cx| {
                    this.capturing = on;
                    cx.notify();
                });
            };
            set(true);
            let after = this.clone();
            let mut later = cx.clone();
            let done = run(this, cx).await;
            let _ = after.update(&mut later, |this, cx| {
                this.capturing = false;
                cx.notify();
            });
            done
        });
    }

    fn capture(&mut self, drawing: bool, window: &mut Window, cx: &mut Context<Browser>) {
        let (native, handle) = (self.native.clone(), window.window_handle());
        self.with_shot(cx, move |this, mut cx| async move {
            let shot = cx.update(|cx| native.capture(cx)).await?;
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let url = this.state.as_ref().map(|state| state.shown.clone()).filter(|shown| !shown.is_empty()).unwrap_or(shot.url);
                    let file = Attachment::png(shot.name, shot.data);
                    if drawing {
                        this.draw(file, url, window, cx);
                    } else {
                        this.attach(vec![file], capture::attached_shot(&url), cx);
                    }
                });
            });
            Ok(())
        });
    }

    /// Draws on a picture of the page before it is attached.
    fn draw(&mut self, file: Attachment, url: String, window: &mut Window, cx: &mut Context<Browser>) {
        let this = cx.weak_entity();
        let Attachment { name, data, .. } = file;
        // Leaving without a mark attaches nothing.
        let done = move |name: String, png: Vec<u8>, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.attach(vec![Attachment::png(name, png.into())], capture::attached_shot(&url), cx));
        };
        annotate(name, data.to_vec(), done, window, cx);
    }

    // Keys, zoom and find.

    fn zoom_to(&mut self, scale: f64, cx: &mut Context<Browser>) {
        (self.zoom, self.zoom_shown) = (scale, true);
        self.act(BrowserAction::Zoom { scale }, cx);
        self._zoomed = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(keys::ZOOM_SHOWS).await;
            let _ = this.update(cx, |this, cx| {
                this.zoom_shown = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn find(&self, query: String, forward: bool, next: bool, cx: &mut Context<Browser>) {
        let native = self.native.clone();
        self.enqueue(cx, move |this, mut cx| async move {
            let found = cx.update(|cx| native.find(query.clone(), forward, next, cx)).await?;
            let _ = this.update(&mut cx, |this, cx| {
                if let Some(finding) = &mut this.finding {
                    finding.found = (!query.is_empty()).then_some(found);
                }
                cx.notify();
            });
            Ok(())
        });
    }

    fn show_find(&mut self, window: &mut Window, cx: &mut Context<Browser>) {
        self.fields_asked += 1;
        match &self.finding {
            Some(finding) => finding.bar.focus(window, cx),
            None => {
                let bar = FindBar::new("Find in page", window, cx, |this: &mut Browser, find, _, cx| {
                    let query = this.finding.as_ref().map(|finding| finding.bar.query(cx)).unwrap_or_default();
                    match find {
                        Find::Query => this.find(query, true, false, cx),
                        Find::Next => this.find(query, true, true, cx),
                        Find::Previous => this.find(query, false, true, cx),
                        Find::Close => {
                            this.finding = None;
                            this.find(String::new(), true, false, cx);
                            this.focus_page(cx);
                            cx.notify();
                        }
                    }
                });
                self.finding = Some(Finding { bar, found: None });
            }
        }
        cx.notify();
    }

    /// The tab's own command of a key. False for one it has nothing to do with now.
    fn run(&mut self, key: Key, window: &mut Window, cx: &mut Context<Browser>) -> bool {
        if key != Key::Address && !self.opened {
            return false;
        }
        self.recording.read(cx).key(key);
        match key {
            Key::Address => {
                self.fields_asked += 1;
                self.address.update(cx, |field, cx| {
                    field.focus(window, cx);
                    field.select_all(window, cx);
                });
            }
            Key::Find => self.show_find(window, cx),
            Key::Reload => self.act(BrowserAction::Reload, cx),
            Key::HardReload => self.act(BrowserAction::HardReload, cx),
            Key::ZoomIn => self.zoom_to(keys::step_zoom(self.zoom, true), cx),
            Key::ZoomOut => self.zoom_to(keys::step_zoom(self.zoom, false), cx),
            Key::ZoomReset => self.zoom_to(1., cx),
            _ => return false,
        }
        true
    }

    /// A key the page had. One of the window's is pressed again in the window, which never saw it.
    fn press(&mut self, key: Key, window: &mut Window, cx: &mut Context<Browser>) {
        let Some(stroke) = keys::window_key(key, MAC).and_then(|stroke| gpui_kit::Keystroke::parse(stroke).ok()) else {
            self.run(key, window, cx);
            return;
        };
        self.recording.read(cx).key(key);
        self.focus.focus(window, cx);
        window.defer(cx, move |window, cx| {
            window.dispatch_keystroke(stroke, cx);
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Browser>) {
        let stroke = &event.keystroke;
        if stroke.key == "escape" && !stroke.modifiers.modified() {
            if self.address.focus_handle(cx).is_focused(window) {
                cx.stop_propagation();
                let shown = self.state.as_ref().map(|state| state.shown.clone()).unwrap_or_default();
                self.write_address(&shown, window, cx);
                self.typed = false;
                self.leave_address(window, cx);
                if self.opened {
                    self.focus_page(cx);
                }
            } else if self.state.as_ref().is_some_and(|state| state.picking) {
                cx.stop_propagation();
                self.toggle_pick(false, cx);
            }
            return;
        }
        if keys::key_of(stroke, MAC).is_some_and(|key| self.run(key, window, cx)) {
            cx.stop_propagation();
        }
    }

    fn chose(&mut self, action: Action, window: &mut Window, cx: &mut Context<Browser>) {
        match action {
            Action::Record => self.recording.update(cx, |bar, cx| bar.show(cx)),
            Action::Find => self.show_find(window, cx),
            Action::HardReload => self.act(BrowserAction::HardReload, cx),
            Action::DevTools => self.act(BrowserAction::DevTools, cx),
            Action::DeviceToolbar => {
                let panel = self.stage.map(extent_of);
                let next = if self.viewport == Viewport::Fill { viewport::for_toggle(prefs::get(cx).viewport, panel, self.zoom) } else { Viewport::Fill };
                self.set_viewport(next, None, cx);
            }
            Action::ClearCookies => self.act(BrowserAction::ClearCookies, cx),
            Action::ClearCache => self.act(BrowserAction::ClearCache, cx),
            Action::ClearHistory => self.forget(None, cx),
            Action::StartPage => self.home(window, cx),
            Action::Appear(appearance) => {
                let native = self.native.clone();
                self.enqueue(cx, move |_, cx| async move { cx.update(|cx| native.appear(appearance, cx)).await });
            }
            Action::ZoomIn => self.zoom_to(keys::step_zoom(self.zoom, true), cx),
            Action::ZoomOut => self.zoom_to(keys::step_zoom(self.zoom, false), cx),
            Action::ZoomReset => self.zoom_to(1., cx),
        }
    }

    // The page's size and place.

    /// The size the page has now: the one a rail is being dragged to, until it is let go.
    fn device(&self) -> Viewport {
        match &self.resizing {
            Some(resizing) if self.viewport != Viewport::Fill => Viewport::Free(resizing.size),
            _ => self.viewport,
        }
    }

    fn rail(&mut self, event: Rails, window: &mut Window, cx: &mut Context<Browser>) {
        let (Some(size), Some(stage)) = (self.viewport.size(), self.stage) else { return };
        match event {
            Rails::Press(direction, event) => {
                let scale = self.zoom * viewport::device_layout(extent_of(stage), self.viewport, self.zoom).scale;
                let held = Grip { origin: event.position, start: size, room: viewport::area(extent_of(stage)), scale };
                self.resizing = Some(Resizing { direction, size, held: Some(held), rest: None });
            }
            Rails::Key(direction, event) => {
                let Some(delta) = device_bar::step(direction, &event, self.zoom) else { return };
                cx.stop_propagation();
                window.prevent_default();
                let base = self.resizing.as_ref().map_or(size, |resizing| resizing.size);
                let next = viewport::resize(base, delta, self.zoom, direction, self.ratio);
                if next == base {
                    return;
                }
                let rest = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(STEPS_REST).await;
                    let _ = this.update(cx, |this, cx| this.resized(cx));
                });
                self.resizing = Some(Resizing { direction, size: next, held: None, rest: Some(rest) });
            }
        }
        cx.notify();
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Browser>) {
        let ratio = self.ratio;
        let Some(resizing) = &mut self.resizing else { return };
        let Some(held) = &resizing.held else { return };
        let moved = event.position - held.origin;
        resizing.size = viewport::resize_from_rail(held.start, extent(f32::from(moved.x).into(), f32::from(moved.y).into()), held.room, held.scale, resizing.direction, ratio);
        cx.notify();
    }

    /// The rail is let go, or the keys rest: the page takes the size.
    fn resized(&mut self, cx: &mut Context<Browser>) {
        let Some(resizing) = self.resizing.take() else { return };
        if let Some(rest) = resizing.rest {
            // This runs in it.
            rest.detach();
        }
        if self.viewport.size() != Some(resizing.size) {
            let next = Viewport::Free(resizing.size);
            self.set_viewport(next, viewport::locked(self.ratio, next), cx);
        }
        cx.notify();
    }

    /// Whether the page shows in its place now.
    fn shows(&self, window: &Window, cx: &App) -> bool {
        self.opened && self.front && !self.leaving && !self.covered(cx) && !self.replaced() && !overlay::under_pages(window, cx)
    }

    /// Sends the native view where the frame has its place, and tells it what to lay out at.
    fn place(&mut self, window: &Window, cx: &mut Context<Browser>) {
        if !self.opened {
            return;
        }
        let next = self.stage.map(|stage| page_placement(stage, self.device(), self.zoom));
        let at = next.map(|next| next.0).filter(|_| self.shows(window, cx));
        // A page without a place keeps the size it was last laid out at. So does one an agent has out of sight, which
        // the agent may resize itself, and one a dialog holds, which answers nothing.
        let measured = self.shared(cx).is_none_or(|shared| at.is_some() && shared.dialog.is_none());
        let mut placing = self.placing.borrow_mut();
        let size = match (next, &placing.wanted) {
            (Some((_, emulation)), _) if measured => Some(emulation),
            (_, Some((_, size))) => *size,
            _ => placing.emulated,
        };
        // What the view is on its way to: the last asked of it, whether it got there yet or not.
        let ahead = placing.wanted.unwrap_or((placing.placed.unwrap_or_default(), placing.emulated));
        if ahead == (at, size) && (placing.wanted.is_some() || placing.placed.is_some()) {
            return;
        }
        // The one already queued takes it.
        if placing.wanted.replace((at, size)).is_some() {
            return;
        }
        drop(placing);
        let (native, placing) = (self.native.clone(), self.placing.clone());
        self.enqueue(cx, move |_, cx| async move {
            let mut failure = Ok(());
            // Whatever is wanted by now: a rail being dragged asked for many sizes since this was queued. A size the
            // view refused is not asked for again, and does not keep the place or a later size from it.
            loop {
                let Some((at, size)) = placing.borrow_mut().wanted.take() else { break };
                if let Some(size) = size
                    && placing.borrow_mut().emulated.replace(size) != Some(size)
                {
                    failure = failure.and(cx.update(|cx| native.emulate(size, cx)).await);
                }
                if placing.borrow_mut().placed.replace(at) != Some(at) {
                    failure = failure.and(cx.update(|cx| native.place(at.map(rect), cx)).await);
                }
            }
            failure
        });
    }

    /// The frame has the stage here.
    fn staged(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Browser>) {
        let there = bounds.size.width >= px(1.) && bounds.size.height >= px(1.);
        let stage = there.then_some(bounds);
        if self.stage != stage {
            let resized = self.stage.map(|stage| stage.size) != stage.map(|stage| stage.size);
            self.stage = stage;
            // The toolbar and the rails are drawn by it in the next frame.
            if resized && (self.viewport != Viewport::Fill || self.request.is_some()) {
                cx.defer_in(window, |_, _, cx| cx.notify());
            }
        }
        self.place(window, cx);
        if self.request.is_some() && there && self.front && !self.covered(cx) && !self.leaving {
            cx.defer_in(window, |this, window, cx| {
                if let Some((url, remember)) = this.request.take() {
                    this.open(&url, remember, window, cx);
                }
            });
        }
    }
}

impl TabContent for Browser {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }

    fn ask(&mut self, ask: Ask, _: &mut Window, cx: &mut Context<Browser>) -> bool {
        match ask {
            Ask::Browse { url, remember } => {
                self.request = Some((url, remember));
                self.tell(cx);
                cx.notify();
                true
            }
            Ask::Mute(muted) => {
                self.silent = muted;
                self.sync_sound(cx);
                self.tell(cx);
                true
            }
            _ => false,
        }
    }

    fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Browser>) {
        self.front = shown;
        if !shown {
            pages::show(&self.native.label(), false, cx);
            // A tab behind another one is not drawn, so nothing else says that its page goes.
            self.place(window, cx);
        }
        let active = shown && self.opened;
        let native = self.native.clone();
        self.recording.update(cx, |bar, cx| bar.follow(&native, active, cx));
        cx.notify();
    }
}

/// The buttons of the toolbar are as high as a line of text around them, with the icon on its baseline.
fn line_button<B: Styled>(button: B) -> B {
    button.pt(px(8.)).pb(px(12.))
}

impl Browser {
    fn bar(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
        let state = self.state.as_ref();
        let (back, forward) = (state.is_some_and(|state| state.can_go_back), state.is_some_and(|state| state.can_go_forward));
        let (loading, picking) = (state.is_some_and(|state| state.loading), state.is_some_and(|state| state.picking));
        let zoom = state.map_or(1., |state| state.zoom);
        let colors = look(cx);
        let (border, secondary, foreground) = (colors.border_subtle, colors.text_secondary, colors.foreground);
        let session = self.session(cx).is_some();
        let button = |id: &'static str, label: &'static str, glyph: &str, keys: Option<&'static str>, off: bool, window: &mut Window, cx: &mut Context<Browser>| {
            let name = tr(label, cx);
            keyed_tool(id, name, glyph, keys, window, cx).disabled(off).when(off, |button| button.opacity(0.4).hover(|style| style.bg(gpui_kit::transparent_black())))
        };
        let back = button("back", "Back", "arrow-left", Some(if MAC { "mod+[" } else { "alt+left" }), !back, window, cx).on_click(does(|| BrowserAction::Back, cx));
        let forward = button("forward", "Forward", "arrow-right", Some(if MAC { "mod+]" } else { "alt+right" }), !forward, window, cx).on_click(does(|| BrowserAction::Forward, cx));
        let again = if loading {
            button("stop", "Stop loading", "close", None, false, window, cx).on_click(does(|| BrowserAction::Stop, cx))
        } else {
            button("reload", "Reload", "rotate-cw", Some("mod+r"), !self.opened, window, cx).on_click(does(|| BrowserAction::Reload, cx))
        };
        let address = self.address_field(window, cx);
        let shown_zoom = (self.opened && (self.zoom_shown || zoom != 1.)).then(|| {
            Button::new("zoom")
                .variant(Variant::Ghost)
                .size_of(Size::Sm)
                .label(keys::zoom_label(zoom))
                .name(format!("{} ({})", tr("Reset zoom", cx), keys::zoom_label(zoom)))
                .on_click(cx.listener(|this, _, _, cx| this.zoom_to(1., cx)))
        });
        let shots = (session && self.opened).then(|| {
            let (label, busy) = (if picking { "Stop picking an element" } else { "Pick an element for the message" }, self.capturing);
            let pick = button("pick", label, "inspector", None, false, window, cx)
                .when(picking, |button| button.text_color(foreground))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_pick(!picking, cx)));
            let shot = button("shot", "Attach a screenshot", "camera", None, busy, window, cx).on_click(cx.listener(|this, _, window, cx| this.capture(false, window, cx)));
            let draw = button("draw", "Draw on a screenshot", "pencil", None, busy, window, cx).on_click(cx.listener(|this, _, window, cx| this.capture(true, window, cx)));
            [pick, shot, draw]
        });
        let said = if self.capturing { tr("Taking a screenshot…", cx) } else { self.attached.clone() };
        let more = self.more(zoom, window, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(border)
            .px(px(8.))
            .py(px(4.))
            .child(back)
            .child(forward)
            .child(again)
            .child(address)
            .children(shown_zoom)
            .children(shots.into_iter().flatten())
            .child(text(div(), 400, 12., 16.).id("said").role(Role::Status).max_w(px(192.)).truncate().text_color(secondary).child(said))
            .child(more)
            .into_any_element()
    }

    fn address_field(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
        let shown = self.state.as_ref().filter(|_| self.opened).map(|state| state.shown.clone()).filter(|shown| views::is_web(shown));
        let focused = self.address.focus_handle(cx).contains_focused(window, cx);
        let field = Input::new(&self.address, tr("Address", cx)).text_size(px(13.)).when(shown.is_some(), |field| field.pr(px(32.)));
        let outside = shown.map(|url| {
            let name = tr("Open in system browser", cx);
            let look = look(cx);
            let (muted, foreground, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
            let focus = window.use_keyed_state("outside", cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let reached = focused || focus.is_focused(window);
            let button = gpui_kit::base::Button::new("outside")
                .track_focus(&focus)
                .accessibility_label(name.clone())
                .rounded(crate::look::radius::MD)
                .p(px(4.))
                .text_color(secondary)
                .when(!reached, |button| button.opacity(0.).group_hover("address", |style| style.opacity(1.)))
                .hover(move |style| style.bg(muted).text_color(foreground))
                .child(icon("external-link", 14.))
                .on_click(cx.listener(move |this, _, _, cx| this.outside(url.clone(), cx)));
            div().absolute().right(px(4.)).top_0().bottom_0().flex().items_center().child(crate::ui::kit::tooltip::tip(button, name))
        });
        div().group("address").relative().flex_1().min_w_0().child(field).children(outside)
    }

    fn more(&mut self, zoom: f64, _: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
        let preferences = prefs::get(cx);
        let named = self.view_profile.as_deref().filter(|_| self.opened || self.arriving);
        // The entries are the same while a page opens and once it is there: one that came in between would move the
        // others under the pointer, and a click on Start page would clear the history.
        let entries = menu::Tab {
            opened: self.opened,
            dev_tools: self.state.as_ref().is_none_or(|state| state.dev_tools),
            device_toolbar: self.viewport != Viewport::Fill,
            profile: named.and_then(|id| preferences.profile(id)).map(|profile| profile.name),
            agent: self.agent.is_some(),
            mac: MAC,
        };
        let appearance = self.state.as_ref().map_or(Appearance::System, |state| state.appearance);
        let this = cx.weak_entity();
        let act: menu::Act = Rc::new(move |action, window, cx| {
            let _ = this.update(cx, |this, cx| this.chose(action, window, cx));
        });
        let name = tr("More browser actions", cx);
        let look = look(cx);
        let (muted, foreground, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
        Menu::new("more")
            .trigger(move |trigger| {
                let button = line_button(gpui_kit::base::Button::new("more-actions").track_focus(&trigger.focus).accessibility_label(name).flex_none().rounded(crate::look::radius::MD).p(px(6.)))
                    .text_color(secondary)
                    .hover(move |style| style.bg(muted).text_color(foreground))
                    .child(icon("ellipsis-vertical", 16.));
                crate::ui::kit::tooltip::Tooltip::text("More").focus(&trigger.focus).on(button)
            })
            .content(move |items, _, cx| menu::rows(items, &entries, zoom, appearance, &act, cx))
            .align(Align::End)
    }

    /// The start page asks for what it lists only while it shows.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
        let session = self.session(cx);
        if self.recent.is_none() {
            let held = query::blocking(RECENT, |app| ade_host::browser::browser_recent(app.state()), cx);
            let watched = query::watch(&held, cx);
            self.recent = Some((held, watched));
        }
        if self.servers.as_ref().is_none_or(|servers| Some(&servers.read(cx).session) != session.as_ref()) {
            self.servers = session.map(|session| {
                let servers = cx.new(|cx| Servers::new(session, window, cx));
                cx.observe(&servers, |_, _, cx| cx.notify()).detach();
                servers
            });
        }
        let recent = self.recent.as_ref().and_then(|(held, _)| held.data(cx)).cloned();
        let servers = match &self.servers {
            Some(servers) => servers.read(cx).list(cx),
            None => Some(Vec::new()),
        };
        let this = cx.weak_entity();
        let asked: views::Asked = Rc::new(move |ask, window, cx| {
            let _ = this.update(cx, |this, cx| match ask {
                Start::Open(url) => this.open(&url, true, window, cx),
                Start::Forget(page) => this.forget(page, cx),
            });
        });
        views::start_page(recent.as_deref().map(Vec::as_slice).unwrap_or_default(), servers.as_deref(), &asked, window, cx)
    }

    fn notices(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(strip) = self.strip.clone().filter(|_| self.shared(cx).is_some()) {
            rows.push(strip.into_any_element());
        }
        if self.recording.read(cx).is_open() {
            rows.push(self.recording.clone().into_any_element());
        }
        if !self.error.is_empty() {
            let danger = look(cx).danger;
            let said = crate::ui::kit::tooltip::tip(div().id("error").role(Role::Alert).flex_1().min_w_0().truncate().child(self.error.clone()), self.error.clone());
            let dismiss = in_small(tool("dismiss-error", tr("Dismiss", cx), "close", window, cx), 3.5).on_click(cx.listener(|this, _, _, cx| this.fail("", cx)));
            rows.push(views::row(cx).child(div().flex_none().text_color(danger).child(icon("circle-alert", 14.))).child(said).child(dismiss).into_any_element());
        }
        let this = cx.weak_entity();
        if self.state.as_ref().is_some_and(|state| state.picking) {
            let this = this.clone();
            let act = move |picking, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| match picking {
                    Picking::Cancel => this.toggle_pick(false, cx),
                    Picking::Area => this.annotate(None, window, cx),
                    Picking::Comment => {
                        this.commenting = !this.commenting;
                        cx.notify();
                    }
                });
            };
            rows.push(views::pick_bar(self.commenting, act, cx));
        }
        if let Some(problem) = self.problem().filter(|problem| !problem.replaces_page() && Some(*problem) != self.dismissed.as_ref()).cloned() {
            let shown = problem.clone();
            let act = move |notice, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| match notice {
                    Notice::OpenOutside => this.outside(shown.url().to_string(), cx),
                    Notice::Dismiss => {
                        this.dismissed = Some(shown.clone());
                        cx.notify();
                    }
                });
            };
            rows.push(views::notice_bar(&problem, act, window, cx));
        }
        if self.opened
            && let Some(finding) = &mut self.finding
        {
            let query = finding.bar.query(cx);
            finding.bar.count = find_count(&query, finding.found);
            let border = look(cx).border_subtle;
            rows.push(div().relative().flex_none().h(px(44.)).border_b_1().border_color(border).child(finding.bar.render(window, cx)).into_any_element());
        }
        rows
    }

    /// The page's place: the start page, the page itself with its toolbar and rails, or why there is none.
    fn stage(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
        let view = cx.entity();
        let (dragged, released) = (view.clone(), view.clone());
        let held = self.resizing.as_ref().is_some_and(|resizing| resizing.held.is_some());
        let measure = canvas(
            move |bounds, window, cx| view.update(cx, |this, cx| this.staged(bounds, window, cx)),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        dragged.update(cx, |this, cx| this.dragged(event, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        released.update(cx, |this, cx| this.resized(cx));
                    }
                });
            },
        );
        let look = look(cx);
        let (muted, background) = (look.surface_muted, look.background);
        let stage = div().relative().flex_1().min_h_0().when(self.opened, |stage| stage.data("browser-viewport", &self.native.id)).child(measure.absolute().size_full());
        if !self.opened {
            let start = self.start(window, cx);
            return stage.child(start).into_any_element();
        }
        if self.replaced() {
            // Nothing while a page that stopped is being started again.
            let problem = self.problem().filter(|_| !self.crashed || self.manual_reload).cloned();
            let this = cx.weak_entity();
            return stage
                .children(problem.map(|problem| {
                    let retried = problem.clone();
                    let retry = move |window: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| match &retried {
                            Problem::Crashed { .. } => this.act(BrowserAction::Reload, cx),
                            problem => this.open(problem.url(), true, window, cx),
                        });
                    };
                    views::problem_view(&problem, retry, cx)
                }))
                .into_any_element();
        }
        let page = self.shows(window, cx).then(|| pages::view(&self.native.label(), cx)).flatten();
        pages::show(&self.native.label(), page.is_some(), cx);
        let Some(area) = self.stage.filter(|_| self.device() != Viewport::Fill) else {
            return stage.children(page.map(|page| div().absolute().size_full().child(page))).into_any_element();
        };
        let device = self.device();
        let layout = viewport::device_layout(extent_of(area), device, self.zoom);
        let (ratio, width) = (self.ratio, f32::from(area.size.width));
        self.toolbar.update(cx, |bar, cx| bar.follow(device, ratio, width, window, cx));
        let at = layout.bounds(point(px(0.), px(0.)));
        let this = cx.weak_entity();
        let act = move |event, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.rail(event, window, cx));
        };
        let active = self.resizing.as_ref().map(|resizing| resizing.direction);
        let rails = device_bar::rails(layout, active, act, window, cx);
        stage
            .bg(muted)
            .child(div().absolute().top_0().left_0().child(self.toolbar.clone()))
            // What shows of the page's place while the native view is not over it.
            .child(div().absolute().left(at.origin.x).top(at.origin.y).w(at.size.width).h(at.size.height).bg(background).children(page))
            .children(rails)
            .into_any_element()
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Browser>) -> impl IntoElement {
        // One place at a time shows an agent's page, and only while the agent has it.
        let elsewhere = !self.floats && self.agent.is_some() && cx.try_global::<Agents>().is_some_and(|agents| agents.floating.as_ref() == Some(&self.agent));
        if self.agent.is_some() && (elsewhere || self.shared(cx).is_none()) {
            return div().size_full().track_focus(&self.focus).into_any_element();
        }
        if self.opened {
            (self.recent, self.servers) = (None, None);
        }
        let (native, active) = (self.native.clone(), self.front && self.opened);
        self.recording.update(cx, |bar, cx| bar.follow(&native, active, cx));
        let (bar, notices, stage) = (self.bar(window, cx), self.notices(window, cx), self.stage(window, cx));
        self.named(div(), cx)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            // The window's commands on the keys a page has too leave them to the tab.
            .key_context("Browser")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // The field would take Escape for itself.
                if event.keystroke.key == "escape" && this.address.focus_handle(cx).is_focused(window) {
                    this.key_down(event, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.key_down(event, window, cx)))
            .capture_any_mouse_down(|event, window, _| {
                // A thumb press would otherwise put the focus in the address field, which then stops following the page.
                if matches!(event.button, MouseButton::Navigate(_)) {
                    window.prevent_default();
                }
            })
            .on_mouse_up(MouseButton::Navigate(gpui_kit::NavigationDirection::Back), cx.listener(|this, _, _, cx| this.thumb(true, cx)))
            .on_mouse_up(MouseButton::Navigate(gpui_kit::NavigationDirection::Forward), cx.listener(|this, _, _, cx| this.thumb(false, cx)))
            .child(bar)
            .children(notices)
            .child(stage)
            .into_any_element()
    }
}

impl Browser {
    /// What the end to end tests know the tab by: which native view is its own, and what that reported.
    fn named(&self, tab: gpui_kit::Div, cx: &App) -> gpui_kit::Div {
        let tab = tab.when(!self.floats, |tab| tab.data("testid", "browser"));
        self.told(cx).into_iter().fold(tab, |tab, (name, value)| tab.data(name, value))
    }

    fn told(&self, cx: &App) -> Vec<(&'static str, String)> {
        let state = self.state.as_ref().filter(|_| self.opened);
        let session = self.agent.as_deref().and_then(|agent| agents::tab(agent, cx)).map(|agent| agent.session);
        let size = self.device().size().filter(|_| self.opened);
        let told = [
            ("browser-tab", Some(self.native.id.clone())),
            ("browser-agent", session.map(|session| session.to_string())),
            ("browser-location", state.and_then(|state| state.location.clone())),
            ("browser-muted", state.map(|state| state.muted.to_string())),
            ("browser-audible", state.map(|state| state.audible.to_string())),
            ("browser-profile", self.view_profile.clone().filter(|_| self.opened)),
            ("browser-device", size.map(|size| format!("{}x{}", size.width, size.height))),
        ];
        told.into_iter().filter_map(|(name, value)| Some((name, value?))).collect()
    }

    /// Over the tab a thumb button steps the page's history, as it does over the page itself.
    fn thumb(&mut self, back: bool, cx: &mut Context<Browser>) {
        cx.stop_propagation();
        let Some(state) = &self.state else { return };
        if if back { state.can_go_back } else { state.can_go_forward } {
            self.act(if back { BrowserAction::Back } else { BrowserAction::Forward }, cx);
        }
    }
}

/// Every browser tab there is.
#[cfg(feature = "driver")]
#[derive(Default)]
struct Known(Vec<WeakEntity<Browser>>);

#[cfg(feature = "driver")]
impl gpui_kit::Global for Known {}

/// What each browser tab says of itself, those the window does not draw too: for the end to end tests.
#[cfg(feature = "driver")]
pub fn told(cx: &App) -> Vec<std::collections::HashMap<&'static str, String>> {
    let known = cx.try_global::<Known>().into_iter().flat_map(|known| &known.0);
    known.filter_map(|tab| Some(tab.upgrade()?.read(cx).told(cx).into_iter().collect())).collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::size;

    use super::*;

    fn place() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)))
    }

    #[test]
    fn the_find_bar_counts_as_the_apps_other_find_bars_do() {
        let found = |matches, active| Some(Found { matches, active });
        assert_eq!(find_count("", found(3, 1)), "");
        assert_eq!(find_count("a", None), "");
        assert_eq!(find_count("a", found(0, 0)), "No matches");
        assert_eq!(find_count("a", found(3, 2)), "2 of 3");
    }

    #[test]
    fn a_page_of_the_tabs_own_size_takes_all_of_its_place() {
        assert_eq!(page_placement(place(), Viewport::Fill, 1.5), (place(), None));
    }

    #[test]
    fn a_page_with_a_size_of_its_own_sits_centred_under_the_toolbar_and_between_the_rails() {
        let (at, emulation) = page_placement(place(), Viewport::Free(extent(400., 300.)), 1.);
        assert_eq!(at, Bounds::new(point(px(100. + 10. + 190.), px(50. + 38. + 126.)), size(px(400.), px(300.))));
        assert_eq!(emulation, Some((extent(400., 300.), 1.)));
        // One larger than its room is drawn smaller and still laid out at its size.
        let (at, emulation) = page_placement(place(), Viewport::Free(extent(1560., 1104.)), 1.);
        assert_eq!((at.size, emulation), (size(px(780.), px(552.)), Some((extent(1560., 1104.), 0.5))));
        // The page's zoom makes its view larger, not its layout smaller.
        let (at, emulation) = page_placement(place(), Viewport::Free(extent(300., 250.)), 2.);
        assert_eq!((at.size, emulation), (size(px(600.), px(500.)), Some((extent(600., 500.), 1.))));
    }
}
