//! The main window: the sidebar, the title bar, the panes and the pages in their place (`workspace.tsx`).

mod commands;
pub mod controls;
mod menus;
mod modal;
mod panels;
mod popout;
mod recent;
mod swipe;
pub mod title;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_core::activity::Entry;
use ade_core::event::Event;
use ade_core::layout::{Layout, Tab};
use ade_host::window::SessionInfo;
use ade_host::worktrees::ActionsView;
use gpui_kit::base::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, AnyWindowHandle, App, Context, Entity, FocusHandle, Focusable as _, Pixels, SharedString, Size, Subscription, Task, WeakFocusHandle, Window};

use super::dock::layout::{self as panes, Id, Origin, Panes, Region, lane, tab_key, terminal_owner};
use super::dock::selection::{self, BrowserViews, Closed, Range};
use super::dock::view::{Drag, GroupBox};
use super::nav::{self, After, DiffRequest, Go, OpenFile, Page, Shown};
use super::navigation::{self, COMPACT, Details, SHEET, Visits, is_scratch};
use super::quit::Quit;
use super::tabs::{self, Ask, Status, TabContent, TabView};
use super::{bots, browser, data, desktop, device, drafts, files, forge, keys, onboarding, projects, providers, settings, sidebar, terminal, thread, usage};
use crate::i18n::tr;
use crate::look::{look, page_width};
use crate::query::{self, Held};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::{motion, overlay};
use crate::{host, i18n, prefs};

/// An open tab that was in front once; until then it has no view and its program does not run.
pub struct Open {
    pub view: TabView,
    session: Option<String>,
    /// The ground its view stands on: what has the keyboard inside it is in this tab.
    pub ground: FocusHandle,
    pub status: Option<Entity<Status>>,
    shown: bool,
    _changes: Vec<Subscription>,
}

impl Open {
    fn is_shown(&self) -> bool {
        self.shown
    }
}

/// A tab in a window of its own.
struct Away {
    tab: Tab,
    origin: Origin,
    /// The thread whose panel it may have left.
    thread: Option<String>,
    /// The conversation, of a chat or a lane.
    owner: Option<String>,
    label: String,
    window: Option<AnyWindowHandle>,
    /// The terminal the window of a conversation opened beside it.
    terminal: Option<String>,
}

/// What went wrong with the window itself, in the bar at its bottom, with a way to try again.
#[derive(Clone)]
enum Issue {
    Layout(SharedString),
    Quit(SharedString),
    Pop(Tab, SharedString),
}

struct OpenPage {
    page: Page,
    view: AnyView,
    focus: FocusHandle,
}

/// The settings or the usage in a modal over the window.
struct Modal {
    page: OpenPage,
    /// Holds the keyboard inside it.
    ground: FocusHandle,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
    /// On its way out it is drawn only.
    open: bool,
    /// Of this one, for its motion.
    turn: usize,
}

/// How much of each panel is in the window, from 0 to 1: they slide in and out by it.
#[derive(Clone, Copy, Default)]
pub struct Shares {
    pub sidebar: f32,
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
}

pub struct Workspace {
    shown: Entity<Shown>,
    sessions: Held<Vec<SessionInfo>>,
    /// The list as it was last drawn.
    list: Rc<Vec<SessionInfo>>,
    activity: Held<Vec<Entry>>,
    badge: Option<usize>,
    details_setting: Held<(bool, bool)>,
    /// The rows of every thread, for whether a turn runs in the chat.
    rows: Held<ade_host::sidebar::Listing>,
    scripts: Option<(String, Held<ActionsView>)>,
    /// None until the sessions are known.
    pub panes: Option<Panes>,
    /// The right panels of the threads that are not in front; that of the one in front is in `panes`.
    panels: HashMap<String, panels::Panel>,
    writer: Entity<drafts::Writer<Layout>>,
    visits: Visits,
    /// The chat and its folder as they were last drawn.
    chat_was: Option<(String, String)>,
    pub tabs: HashMap<String, Open>,
    /// The tabs' own handles in the strips.
    chips: RefCell<HashMap<String, FocusHandle>>,
    pub boxes: Rc<RefCell<HashMap<Id, GroupBox>>>,
    pub selection: Option<Range>,
    closed: Vec<Closed>,
    browsers: BrowserViews,
    away: Vec<Away>,
    /// The tabs last in front, the newest first, for ctrl-tab.
    recent: Vec<String>,
    /// What had the keyboard, the newest first, for F6.
    focused: Vec<WeakFocusHandle>,
    threads: recent::Recent,
    was_sheet: bool,
    /// Gets the keyboard once it is drawn.
    keyboard: Option<String>,
    /// The conversation the chat was sent to, whose field gets the keyboard once the list has it.
    awaited: Option<String>,
    sidebar: Entity<sidebar::Sidebar>,
    desktop: Entity<desktop::Desktop>,
    pub quit: Entity<Quit>,
    width: f32,
    open: bool,
    /// The sidebar over the panes of a narrow window.
    drawer: bool,
    pub shares: Shares,
    /// Has the keyboard as the drawer opens, so that Escape is the drawer's, and what had it before.
    drawer_focus: FocusHandle,
    before_drawer: Option<FocusHandle>,
    pub drag: Option<Drag>,
    page: Option<OpenPage>,
    modal: Option<Modal>,
    modals: usize,
    /// The right panel covers the panes.
    pub maximized: bool,
    /// The web pages of links that wait for the session that starts for them.
    pages: Option<Vec<String>>,
    /// The details card of this conversation was opened or closed here.
    details: Option<(String, bool)>,
    card: Option<(String, Entity<thread::Details>)>,
    canvas: navigation::Canvas,
    /// The size of the chat's pane in the last frame.
    pub chat_size: Rc<RefCell<Option<Size<Pixels>>>>,
    floating_device: Option<(String, Entity<device::Device>)>,
    floating_page: Option<(String, Entity<browser::Floating>)>,
    /// The review follows this lane, the last conversation that had the keyboard.
    diff_lane: Option<String>,
    /// The file the file view of the chat shows.
    pub file: Option<(String, OpenFile)>,
    issue: Option<Issue>,
    title: String,
    panel_menu: bool,
    renaming: Option<menus::Renaming>,
    swipe: swipe::Swipe,
    /// The folders whose first scripts were offered.
    offered: HashSet<String>,
    _clones: Entity<projects::toasts::Clones>,
    _provider_updates: Task<()>,
    _changes: Vec<Subscription>,
}

/// The browser tab and the device follow the chat without a new view: their page goes on.
fn follows_quietly(tab: &Tab) -> bool {
    matches!(tab, Tab::Browser { .. } | Tab::Terminal { .. })
}

/// A new id for a tab, in what a terminal's own part may hold.
fn fresh() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_millis() as u64);
    // Two tabs of one millisecond differ too.
    let id = LAST.try_update(Ordering::Relaxed, Ordering::Relaxed, |last| Some(now.max(last + 1))).map_or(now, |last| now.max(last + 1));
    format!("{id:x}")
}

fn new_terminal(owner: Option<&str>) -> String {
    format!("{}-{}", owner.unwrap_or("shell"), fresh())
}

pub fn browser_tab(profile: Option<String>) -> Tab {
    Tab::Browser { instance: Some(fresh()), profile }
}

/// The project a new session beside `session` starts in, an empty one for none.
fn project_of(session: Option<&SessionInfo>) -> String {
    session.filter(|session| !is_scratch(&session.project)).map(|session| session.project.clone()).unwrap_or_default()
}

/// Whether the thread details setting of settings.json shows the card, and whether an organization decided it.
fn details_setting(cx: &mut gpui_kit::App) -> Held<(bool, bool)> {
    let ask = |app: ade_host::shell::AppHandle| {
        let view = ade_host::settings::settings_view(app.state(), None);
        let field = view.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == ["thread_details"]);
        Ok(field.map_or((true, false), |field| (field.value != false, field.locked)))
    };
    query::blocking("settings/thread-details", ask, cx).fresh_for(Duration::from_secs(30), cx)
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Workspace {
        let shown = cx.new(|_| Shown::default());
        let this = cx.weak_entity();
        nav::serve(window, shown.clone(), cx, move |to, window, cx| {
            let _ = this.update(cx, |workspace, cx| workspace.go(to, window, cx));
        });
        for (event, prefix) in
            [("session-progress", data::SIDEBAR), ("projects-changed", "clones"), ("projects-changed", data::PROJECTS), ("projects-changed", data::SIDEBAR), ("settings-changed", "settings")]
        {
            query::refresh_on(event, prefix, cx);
        }
        let layout = ade_host::window::layout(host::app(cx).state());
        let writer = cx.new(|_| {
            drafts::Writer::new(layout, |layout: &Layout, _, cx| {
                host::blocking(
                    {
                        let layout = layout.clone();
                        move |app| ade_host::window::save_layout(app.state(), layout)
                    },
                    cx,
                )
            })
        });
        let (sessions, activity, details_setting) = (data::sessions(cx), data::activity(cx), details_setting(cx));
        let rows = data::sidebar(ade_core::sidebar::View::default(), cx);
        let (width, open) = navigation::sidebar(cx);
        let quit = cx.new(|cx| Quit::new(window, cx));
        let mut changes = vec![
            query::watch(&sessions, cx),
            query::watch(&activity, cx),
            query::watch(&details_setting, cx),
            query::watch(&rows, cx),
            crate::live::on_every(cx, |_, updates, cx| stale(updates.iter().map(|update| &update.record.event), cx)),
            cx.subscribe(&writer, |workspace, _, drafts::Failed(error), cx| {
                if workspace.issue.is_none() {
                    workspace.issue = Some(Issue::Layout(format!("Could not save the window layout. {error}").into()));
                    cx.notify();
                }
            }),
            cx.subscribe(&quit, |workspace, _, super::quit::Failed(said), cx| {
                workspace.issue = Some(Issue::Quit(said.clone().into()));
                cx.notify();
            }),
            cx.observe_window_bounds(window, |workspace, window, cx| {
                workspace.drawer &= page_width(window, cx) < COMPACT;
                cx.notify();
            }),
            cx.observe_window_activation(window, |workspace, window, cx| {
                // Every other app that starts beside one under test takes the front from it, also in the middle of a drag.
                #[cfg(feature = "driver")]
                if std::env::var_os("ADE_E2E_LISTEN").is_some() {
                    return;
                }
                if window.is_window_active() {
                    query::returned(cx);
                    i18n::returned(cx);
                } else {
                    workspace.cancel_drag(cx);
                    workspace.threads.cancel();
                    workspace.swipe.reset();
                    cx.notify();
                }
            }),
        ];
        browser::watch(window, cx);
        let desktop = cx.new(|cx| desktop::Desktop::new(window, cx));
        // The custom frontend covers the pages of the browser.
        changes.push(cx.observe(&desktop, |_, _, cx| cx.notify()));
        Workspace {
            shown,
            sessions,
            list: Rc::default(),
            activity,
            badge: None,
            details_setting,
            rows,
            scripts: None,
            panes: None,
            panels: HashMap::new(),
            writer,
            visits: Visits::default(),
            chat_was: None,
            tabs: HashMap::new(),
            chips: RefCell::default(),
            boxes: Rc::default(),
            selection: None,
            closed: Vec::new(),
            browsers: BrowserViews::new(),
            away: Vec::new(),
            recent: Vec::new(),
            focused: Vec::new(),
            threads: recent::Recent::default(),
            was_sheet: false,
            keyboard: None,
            awaited: None,
            sidebar: cx.new(|cx| sidebar::Sidebar::new(window, cx)),
            desktop,
            quit,
            width,
            open,
            drawer: false,
            shares: Shares::default(),
            drawer_focus: cx.focus_handle(),
            before_drawer: None,
            drag: None,
            page: None,
            modal: None,
            modals: 0,
            maximized: false,
            pages: None,
            details: None,
            card: None,
            canvas: navigation::Canvas::default(),
            chat_size: Rc::default(),
            floating_device: None,
            floating_page: None,
            diff_lane: None,
            file: None,
            issue: None,
            title: String::new(),
            panel_menu: false,
            renaming: None,
            swipe: swipe::Swipe::default(),
            offered: HashSet::new(),
            _clones: cx.new(|cx| projects::toasts::Clones::new(window, cx)),
            _provider_updates: providers::maintenance::automatic(cx),
            _changes: changes,
        }
    }

    pub fn chat(&self) -> Option<&SessionInfo> {
        self.visits.front(&self.list)
    }

    fn chat_id(&self) -> Option<String> {
        self.chat().map(|chat| chat.id.clone())
    }

    fn session(&self, id: &str) -> Option<&SessionInfo> {
        self.list.iter().find(|session| session.id == id)
    }

    /// The session a tab works in: the chat's for the chat and the panes that follow it, its own for a lane.
    pub fn place(&self, tab: &Tab) -> Option<&SessionInfo> {
        if let (Tab::Diff, Some(lane)) = (tab, &self.diff_lane) {
            return self.session(lane).or_else(|| self.chat());
        }
        if let Some(own) = panes::tab_session(tab) {
            return self.session(own);
        }
        if let Tab::Terminal { terminal } = tab
            && let Some(owner) = terminal_owner(terminal)
        {
            return self.session(owner);
        }
        self.chat()
    }

    fn compact(window: &Window, cx: &App) -> bool {
        page_width(window, cx) < COMPACT
    }

    pub fn sheet(&self, window: &Window, cx: &App) -> bool {
        self.is_open(Region::Right) && self.sheet_wide(window, cx)
    }

    /// Whether the right dock lies over the panes, one that is on its way out of the window too.
    pub fn sheet_wide(&self, window: &Window, cx: &App) -> bool {
        page_width(window, cx) <= SHEET && !self.maximized()
    }

    /// Where the panels stand in this frame. Those a window opens with are there from its first one.
    fn slide(&self, window: &mut Window, cx: &mut App) -> Shares {
        let slide = Transition::new(look(cx).choice.panel_animation).easing(motion::easing(motion::STANDARD));
        let sidebar = self.sidebar_shown(window, cx);
        let mut share = |id: &'static str, open: bool| transition(id, if open { 1. } else { 0. }, slide.clone(), window, cx);
        Shares {
            sidebar: share("sidebar-share", sidebar),
            left: share("left-share", self.is_open(Region::Left)),
            right: share("right-share", self.is_open(Region::Right)),
            bottom: share("bottom-share", self.is_open(Region::Bottom)),
        }
    }

    pub fn is_open(&self, region: Region) -> bool {
        self.panes.as_ref().is_some_and(|panes| panes.is_open(region))
    }

    pub fn maximized(&self) -> bool {
        self.maximized && self.is_open(Region::Right)
    }

    fn sidebar_shown(&self, window: &Window, cx: &App) -> bool {
        if Self::compact(window, cx) {
            return self.drawer;
        }
        match self.drag {
            Some(Drag::Rail { shown, .. }) => shown,
            _ => self.open,
        }
    }

    /// The panes as they are now, saved a moment later.
    pub fn change(&mut self, panes: Panes, cx: &mut Context<Self>) {
        if self.panes.as_ref() == Some(&panes) {
            return;
        }
        self.recent = panes.touch_recent(&self.recent);
        self.panes = Some(panes);
        self.save_layout(cx);
        cx.notify();
    }

    pub fn edit(&mut self, edit: impl FnOnce(&Panes) -> Panes, cx: &mut Context<Self>) {
        if let Some(panes) = &self.panes {
            self.change(edit(panes), cx);
        }
    }

    /// Reads the saved panes once the list is there.
    fn load(&mut self, cx: &mut Context<Self>) {
        let mut layout = self.writer.read(cx).latest().clone();
        let of_threads = !layout.panels.is_empty();
        self.panels = std::mem::take(&mut layout.panels).into_iter().map(|(id, dock)| (id, panels::Panel::saved(dock.into()))).collect();
        let panes = Panes::from(layout);
        // A saved layout without panels of threads has one, which goes to the thread in front.
        let panes = if of_threads { panes.with_right(None) } else { panes };
        self.recent = panes.touch_recent(&self.recent);
        self.panes = Some(panes);
    }

    /// Brings the views in line with the list, the chat and the panes.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.sessions.data(cx).cloned();
        let known = list.is_some() || self.sessions.error(cx).is_some();
        if let Some(list) = list {
            if !Rc::ptr_eq(&self.list, &list) {
                self.list = list;
                let now = self.chat_id();
                self.threads.note(&self.list, now.as_deref());
            }
            self.visits.start(&self.list, cx);
            self.visits.remember(&self.list, cx);
        }
        if !known {
            return;
        }
        if self.panes.is_none() {
            self.load(cx);
        }
        self.follow_chat(window, cx);
        if self.diff_lane.as_ref().is_some_and(|id| self.panes.as_ref().is_some_and(|panes| !panes.contains(&format!("lane:{id}")))) {
            self.diff_lane = None;
        }
        self.sync_tabs(window, cx);
        self.sync_card(window, cx);
        self.tell(window, cx);
    }

    /// What belongs to the chat changes with it.
    fn follow_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.chat().map(|chat| (chat.id.clone(), chat.cwd.clone()));
        if self.panes.is_none() || now == self.chat_was {
            return;
        }
        let was = std::mem::replace(&mut self.chat_was, now.clone());
        let list = self.list.clone();
        self.threads.note(&list, now.as_ref().map(|(id, _)| id.as_str()));
        if now.as_ref().map(|(id, _)| id) != was.as_ref().map(|(id, _)| id) {
            (self.diff_lane, self.renaming, self.file) = (None, None, None);
            self.swap_panel(was.as_ref().map(|(id, _)| id.clone()), now.as_ref().map(|(id, _)| id.as_str()), window, cx);
            // The chat follows navigation even while the session it showed is in its own window.
            let away = self.away.iter().find(|away| away.tab == Tab::Chat && now.is_some() && away.owner != now.as_ref().map(|(id, _)| id.clone()));
            if let Some(origin) = away.map(|away| away.origin.clone()) {
                self.edit(|panes| panes.restore(Tab::Chat, Some(&origin)), cx);
            }
        }
        let Some((id, cwd)) = now else { return };
        if was.is_none_or(|(_, folder)| folder != cwd) {
            let (owners, recent) = (self.worktree_owners(), self.recent.clone());
            self.edit(|panes| panes.follow_terminals(&owners, &recent, false), cx);
        }
        self.scripts = self.session(&id).filter(|chat| data::is_local_project(chat)).map(|chat| chat.project.clone()).map(|project| (project.clone(), data::actions(&project, cx)));
        if let Some((_, held)) = &self.scripts {
            query::watch(held, cx).detach();
        }
    }

    /// Every conversation of the chat's folder.
    fn worktree_owners(&self) -> HashSet<String> {
        let Some(chat) = self.chat() else { return HashSet::new() };
        self.list.iter().filter(|session| session.cwd == chat.cwd).map(|session| session.id.clone()).collect()
    }

    /// The scripts a project starts its sessions with are offered once for each folder.
    fn offer_scripts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat().cloned() else { return };
        let Some(view) = self.scripts.as_ref().and_then(|(_, held)| held.data(cx)).cloned() else { return };
        if !self.offered.insert(chat.cwd.clone()) {
            return;
        }
        let owners = self.worktree_owners();
        let running = self.terminals().into_iter().filter_map(terminal_owner).any(|owner| owners.contains(owner));
        let first: Vec<String> = view.default_tabs.iter().filter(|id| view.actions.iter().any(|action| action.id == **id)).cloned().collect();
        if !running && !first.is_empty() {
            projects::run_defaults(chat.id, first, window, cx);
        }
    }

    fn sync_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = self.panes.clone() else { return };
        let open: HashMap<String, Tab> = panes.all_tabs().into_iter().map(|tab| (tab_key(tab), tab.clone())).collect();
        let front: HashSet<String> = panes.shown_groups().iter().filter_map(|group| group.shown()).map(tab_key).collect();
        let maximized = self.maximized();
        self.tabs.retain(|key, _| open.contains_key(key));
        self.chips.get_mut().retain(|key, _| open.contains_key(key) || key.starts_with("title"));
        for (key, tab) in &open {
            let shown = front.contains(key) && (!maximized || panes.group_of(key).is_some_and(|(region, _)| region == Region::Right));
            let session = self.place(tab).map(|session| session.id.clone());
            // The session of a detached chat shows in its own window alone.
            let elsewhere = *tab == Tab::Chat && session.as_ref().is_some_and(|id| self.window_of(id).is_some());
            if self.tabs.get(key).is_some_and(|open| elsewhere || open.session != session && !follows_quietly(tab)) {
                self.tabs.remove(key);
            }
            if shown && !elsewhere && !self.tabs.contains_key(key) {
                self.make(key, tab, session, window, cx);
            }
            if let Some(open) = self.tabs.get_mut(key)
                && open.shown != shown
            {
                open.shown = shown;
                open.view.clone().show(shown, window, cx);
            }
        }
        let away = self.away.iter().filter_map(|away| match &away.tab {
            Tab::Terminal { terminal } => Some(terminal.clone()),
            _ => away.terminal.clone(),
        });
        let terminals = self.terminals().into_iter().map(str::to_string).chain(away).collect();
        terminal::keep(&terminals, cx);
    }

    fn make(&mut self, key: &str, tab: &Tab, session: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = tabs::open(tab, session.as_deref(), window, cx) else { return };
        let ground = cx.focus_handle();
        let status = view.status(cx);
        let of = key.to_string();
        let mut changes = vec![cx.on_focus_in(&ground, window, move |workspace, _, cx| workspace.visited(&of, cx))];
        if let Some(status) = &status {
            changes.push(cx.observe(status, |_, _, cx| cx.notify()));
        }
        self.tabs.insert(key.into(), Open { view, session, ground, status, shown: false, _changes: changes });
    }

    /// The handle of a tab's own title, or of another thing of the window.
    pub fn chip(&self, key: &str, cx: &gpui_kit::App) -> FocusHandle {
        self.chips.borrow_mut().entry(key.into()).or_insert_with(|| cx.focus_handle().tab_stop(!key.starts_with("title-"))).clone()
    }

    /// The tab `key` gets the keyboard in the next frame.
    pub fn focus_tab(&mut self, key: &str, cx: &mut Context<Self>) {
        self.keyboard = Some(key.into());
        cx.notify();
    }

    fn give_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A sheet takes the keyboard as it opens and gives it back to the chat. Under a page it opens unseen.
        let sheet = self.sheet(window, cx);
        if std::mem::replace(&mut self.was_sheet, sheet) != sheet && sheet && self.keyboard.is_none() && !self.is_covered() {
            let front = self.panes.as_ref().and_then(|panes| panes.right.as_ref()?.node.groups().first()?.shown().map(tab_key));
            let chip = self.chip(front.as_deref().unwrap_or("launcher"), cx);
            window.defer(cx, move |window, cx| chip.focus(window, cx));
        }
        if self.awaited.is_some() && self.keyboard.as_deref() == Some("chat") && self.awaited != self.chat_id() {
            return;
        }
        self.awaited = None;
        let Some(key) = self.keyboard.take() else { return };
        // Whoever covers the panes keeps it.
        if self.is_covered() || self.panes.is_none() {
            return;
        }
        // A tab may have come home to the panel of a thread that is not in front.
        if self.panels.values().any(|panel| panel.has(&key)) {
            return;
        }
        let view = self.tabs.get(&key).filter(|open| open.shown).map(|open| open.view.clone());
        let handle = match view {
            Some(view) if view.ask(Ask::Focus, window, cx) => return,
            Some(view) => view.focus(cx),
            None => self.chip(&key, cx),
        };
        window.defer(cx, move |window, cx| handle.focus(window, cx));
    }

    pub fn mute(&mut self, key: &str, muted: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.tabs.get(key).map(|open| open.view.clone()) {
            view.ask(Ask::Mute(muted), window, cx);
        }
    }

    /// The keyboard came to the tab `key`: ctrl-tab goes back to it, and the review follows its conversation.
    pub fn visited(&mut self, key: &str, cx: &mut Context<Self>) {
        let lane = key.strip_prefix("lane:").map(str::to_string);
        if (key == "chat" || lane.is_some()) && self.diff_lane != lane {
            self.diff_lane = lane;
            cx.notify();
        }
        self.recent.retain(|other| other != key);
        self.recent.insert(0, key.into());
    }

    /// The card of thread details and the device or page floating over the chat.
    fn sync_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = crate::look::look(cx);
        let lane = match look.choice.chat_width {
            crate::look::ChatWidth::Comfortable => Some(46.),
            crate::look::ChatWidth::Wide => Some(60.),
            crate::look::ChatWidth::Full => None,
        };
        let chat = self.chat_id();
        let (setting, locked) = self.details_setting.data(cx).map_or((true, false), |setting| **setting);
        let wanted = if locked { setting } else { prefs::get(cx).thread_details.unwrap_or(setting) };
        let details = match &self.details {
            Some((id, open)) if Some(id) == chat.as_ref() => {
                if *open {
                    Details::Shown
                } else {
                    Details::Hidden
                }
            }
            _ if wanted => Details::Auto,
            _ => Details::Hidden,
        };
        let pane = self.chat_size.borrow().map(|size| (f32::from(size.width), f32::from(size.height)));
        self.canvas = navigation::canvas(pane, lane, 16., details);
        self.canvas.open &= chat.is_some();
        let front = self.panes.as_ref().is_some_and(|panes| panes.in_front("chat"));
        match chat.filter(|_| self.canvas.open && front) {
            Some(id) if self.card.as_ref().is_none_or(|(of, _)| *of != id) => self.card = Some((id.clone(), cx.new(|cx| thread::Details::new(id, window, cx)))),
            Some(_) => {}
            None => self.card = None,
        }
        let floats = self.chat_id().filter(|id| ade_host::features::phones() && front && device::floats(id, cx));
        match floats {
            Some(id) if self.floating_device.as_ref().is_none_or(|(of, _)| *of != id) => self.floating_device = Some((id.clone(), cx.new(|cx| device::Device::new(id, true, window, cx)))),
            Some(_) => {}
            None => self.floating_device = None,
        }
        if let Some((_, device)) = &self.floating_device {
            // A page or the panel's sheet over the chat covers it.
            let seen = self.page.is_none() && !self.sheet(window, cx);
            device.update(cx, |device, cx| TabContent::show(device, seen, window, cx));
        }
        let chat = self.chat_id();
        if self.floating_page.as_ref().is_some_and(|(id, _)| Some(id) != chat.as_ref()) {
            self.floating_page = None;
        }
    }

    /// Whether a turn runs in the chat, or waits for its user.
    pub fn working(&self, cx: &gpui_kit::App) -> bool {
        use ade_core::sidebar::Status::{NeedsYou, Starting, Working};
        let Some(chat) = self.chat() else { return false };
        let row = self.rows.data(cx).and_then(|listing| listing.groups.iter().flat_map(|group| &group.rows).find(|row| row.id == chat.id));
        row.is_some_and(|row| matches!(row.status, Working | Starting | NeedsYou))
    }

    /// Says to the keymap what only the window knows, and which commands it has no use for now.
    fn tell_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.open_modal().map(|modal| &modal.page.page);
        let (settings, usage, bots) = (matches!(page, Some(Page::Settings(_))), matches!(page, Some(Page::Usage)), matches!(page, Some(Page::Bots(_))));
        let terminal = self.panes.as_ref().is_some_and(|panes| panes.shown_groups().iter().any(|group| matches!(group.shown(), Some(Tab::Terminal { .. }))));
        let values = [
            ("usagePageOpen", usage),
            ("rightPanelOpen", self.is_open(Region::Right)),
            ("multipleThreads", self.list.len() > 1),
            ("draftThreadRoute", self.chat().is_some_and(|chat| chat.pristine)),
            ("terminalOpen", terminal),
            ("turnRunning", self.working(cx)),
        ];
        keys::values(window, values, cx);
        let pops_out = self.chat().is_some_and(|chat| Self::thread_windows(cx) || self.away.iter().any(|away| away.owner.as_ref() == Some(&chat.id)));
        let skipped = [("ade::Quit", true), ("ade::PopOutTab", !pops_out), ("ade::FindInThread", settings || bots), ("ade::UndoThreadChange", page.is_some())];
        keys::skip(window, skipped.into_iter().filter(|(_, skipped)| *skipped).map(|(command, _)| command), cx);
    }

    /// Says where the window stands: to its views, in its title and on the Dock.
    fn tell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut terminals: HashMap<String, usize> = HashMap::new();
        let mut front = Vec::new();
        for owner in self.terminals().into_iter().filter_map(terminal_owner) {
            *terminals.entry(owner.into()).or_default() += 1;
        }
        if let Some(panes) = &self.panes {
            front = panes.shown_groups().iter().filter_map(|group| group.shown()).map(tab_key).collect();
        }
        let (compact, sidebar) = (Self::compact(window, cx), self.sidebar_shown(window, cx));
        let next = Shown {
            session: self.chat_id(),
            page: self.page.as_ref().map(|open| open.page.clone()),
            modal: self.open_modal().map(|modal| modal.page.page.clone()),
            can_go_back: self.visits.can_step(-1, &self.list),
            can_go_forward: self.visits.can_step(1, &self.list),
            front,
            inset: self.canvas.inset,
            covered: self.page.is_some() || cfg!(windows) && self.modal.is_some() || self.desktop.read(cx).over(cx).is_some() || compact && sidebar || self.canvas.open && !self.canvas.inline,
            under: overlay::under_pages(window, cx),
            sidebar,
            compact,
            popped_out: self.away.iter().filter_map(|away| Some((away.owner.clone()?, away.label.clone()))).collect(),
            terminals,
            file: self.file.clone(),
        };
        if *self.shown.read(cx) != next {
            // A window that draws keeps what is notified from those who observe it: they hear it after the frame.
            self.shown.update(cx, |shown, _| *shown = next);
            let shown = self.shown.clone();
            cx.defer(move |cx| shown.update(cx, |_, cx| cx.notify()));
        }
        self.tell_keys(window, cx);
        let reader = self.tabs.get("chat").and_then(|open| open.status.as_ref()).and_then(|status| status.read(cx).reader.clone()).filter(|_| prefs::get(cx).screen_reader_window_title);
        let title = match self.chat() {
            Some(chat) => format!("{}{} - Agent", chat.title, reader.map(|reader| format!(" ({reader})")).unwrap_or_default()),
            None => "Agent".into(),
        };
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
        let unread = self.activity.data(cx).map(|entries| entries.iter().filter(|entry| entry.unread).count());
        if unread.is_some() && self.badge != unread {
            self.badge = unread;
            // A failure is the system's, and the next change tries again.
            let _ = ade_host::os::set_badge(&host::app(cx), unread.unwrap_or(0) as u32);
        }
    }

    /// Leaves the pages and the drawer for the panes. The composer takes the keyboard when the drawer had it.
    fn show_panes(&mut self, window: &Window, cx: &mut Context<Self>) {
        if Self::compact(window, cx) && std::mem::take(&mut self.drawer) {
            self.keyboard = Some("chat".into());
        }
        self.leave_pages();
        cx.notify();
    }

    /// Brings the thread to the front with its panel: a tab shown right after comes to it.
    fn visit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panes(window, cx);
        self.awaited = None;
        self.visits.visit(Some(id));
        self.follow_chat(window, cx);
    }

    pub fn step_history(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.visits.can_step(by, &self.list) {
            self.show_panes(window, cx);
            self.visits.step(by, &self.list);
            self.follow_chat(window, cx);
        }
    }

    fn problem(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        toast_stack::show(Toast::error(text), window, cx);
    }

    fn not_started(&self, error: String, window: &mut Window, cx: &mut Context<Self>) {
        toast_stack::show(Toast::error(tr("Could not start the session", cx)).description(error).id("not-started"), window, cx);
    }

    /// Shows a tab and gives it the keyboard.
    fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.keyboard = Some(tab_key(&tab));
        self.edit(|panes| panes.show(tab), cx);
        cx.notify();
    }

    /// Passes `ask` to the tab `key`, whose view is there from now on.
    fn ask(&mut self, key: &str, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.sync(window, cx);
        let Some(view) = self.tabs.get(key).map(|open| open.view.clone()) else { return false };
        view.ask(ask, window, cx)
    }

    /// The chat, uncovered: neither a sheet nor the maximized panel stays over it.
    fn uncover_chat(&mut self, window: &Window, cx: &mut Context<Self>) {
        let sheet = self.sheet(window, cx);
        self.maximized = false;
        self.edit(|panes| if sheet { panes.open_dock(Region::Right, false).show(Tab::Chat) } else { panes.show(Tab::Chat) }, cx);
    }

    fn show_related(&mut self, id: String, panel: bool, window: &mut Window, cx: &mut Context<Self>) {
        if panel && !Self::compact(window, cx) && self.chat_id().as_ref() != Some(&id) {
            self.leave_pages();
            return self.edit(|panes| panes.show_in_panel(&id), cx);
        }
        self.visit(id.clone(), window, cx);
        self.edit(|panes| panes.remove(&format!("lane:{id}")), cx);
        self.uncover_chat(window, cx);
        (self.keyboard, self.awaited) = (Some("chat".into()), Some(id));
    }

    fn show_lane(&mut self, id: String, replace: Option<String>, window: &Window, cx: &mut Context<Self>) {
        let target = if self.chat_id().as_ref() == Some(&id) { Tab::Chat } else { lane(&id) };
        self.show_panes(window, cx);
        self.maximized = false;
        let key = tab_key(&target);
        self.keyboard = Some(key.clone());
        self.edit(
            |panes| match replace {
                _ if target == Tab::Chat || panes.contains(&key) => panes.show(target),
                Some(old) => panes.update(&format!("lane:{old}"), |tab| *tab = lane(&id)),
                None => panes.open_lane(&id),
            },
            cx,
        );
    }

    /// Shows the session where it already is.
    fn reveal(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(other) = self.window_of(&id) {
            let _ = other.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let key = format!("lane:{id}");
        let in_lane = self.panes.as_ref().and_then(|panes| panes.group_of(&key)).map(|(region, _)| region);
        let region = in_lane.or_else(|| Some(self.panes.as_ref()?.group_of("chat")?.0));
        self.show_panes(window, cx);
        let target = if in_lane.is_some() { lane(&id) } else { Tab::Chat };
        if in_lane.is_none() {
            self.visits.visit(Some(id));
            self.follow_chat(window, cx);
        }
        if region != Some(Region::Right) {
            if self.sheet(window, cx) {
                self.edit(|panes| panes.open_dock(Region::Right, false), cx);
            }
            self.maximized = false;
        }
        self.show_tab(target, cx);
    }

    /// Starts a session and shows it: in the chat, or in the place of the lane `replace`.
    fn new_session(&mut self, what: data::Start, replace: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let started = data::start(what, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |workspace, window, cx| match started {
                Ok(Some(id)) => match replace {
                    Some(old) => workspace.show_lane(id, Some(old), window, cx),
                    None => {
                        workspace.visit(id, window, cx);
                        workspace.edit(|panes| panes.show(Tab::Chat), cx);
                    }
                },
                Ok(None) => {}
                Err(error) => workspace.not_started(error, window, cx),
            });
        })
        .detach();
    }

    fn start_in(&mut self, project: String, command: Option<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        self.new_session(data::Start::In { project, command }, None, window, cx);
    }

    fn start_thread(&mut self, here: bool, window: &mut Window, cx: &mut Context<Self>) {
        let folders = data::projects(cx).data(cx).map_or(0, |projects| projects.len());
        if folders > 0 && (self.chat().is_none() || folders > 1 && !here) {
            onboarding::choose_project(window, cx);
        } else {
            self.start_in(project_of(self.chat()), None, window, cx);
        }
    }

    fn open_project(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        for key in [data::PROJECTS, data::SESSIONS, data::SIDEBAR] {
            query::invalidate(key, cx);
        }
        // The list that is there already has every session of a project that was one before.
        match self.list.iter().find(|session| session.project == project && !is_scratch(&session.project)).map(|session| session.id.clone()) {
            Some(id) => {
                self.visit(id, window, cx);
                self.edit(|panes| panes.show(Tab::Chat), cx);
            }
            None => self.start_in(project, None, window, cx),
        }
    }

    fn advance(&mut self, in_lane: Option<String>, after: After, next: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = in_lane {
            let Some(source) = self.session(&id).filter(|source| source.side_parent.is_none()).cloned() else { return };
            match after {
                After::Background => {}
                After::New => self.new_session(data::Start::In { project: project_of(Some(&source)), command: None }, Some(id), window, cx),
                After::Next => {
                    let (chat, panes) = (self.chat_id(), self.panes.clone());
                    let next = self
                        .list
                        .iter()
                        .find(|session| session.side_parent.is_none() && Some(&session.id) != chat.as_ref() && panes.as_ref().is_some_and(|panes| !panes.contains(&format!("lane:{}", session.id))));
                    if let Some(next) = next.map(|session| session.id.clone()) {
                        self.show_lane(next, Some(id), window, cx);
                    }
                }
            }
            return;
        }
        let Some(chat) = self.chat().cloned() else { return };
        if after == After::Next
            && let Some(next) = next.filter(|next| self.session(next).is_some())
        {
            return self.visit(next, window, cx);
        }
        let checkout = after == After::Background && !is_scratch(&chat.project) && (chat.branch.is_some() || chat.project != chat.cwd);
        let what = if checkout { data::Start::Beside { session: chat.id, branch: chat.branch.unwrap_or_default() } } else { data::Start::In { project: project_of(Some(&chat)), command: None } };
        self.new_session(what, None, window, cx);
    }

    fn new_terminal(&mut self, owner: Option<String>, region: Region, cx: &mut Context<Self>) {
        self.maximized &= region == Region::Right;
        let id = new_terminal(owner.or_else(|| self.chat_id()).as_deref());
        self.keyboard = Some(format!("terminal:{id}"));
        self.edit(|panes| panes.add_terminal(&id, region), cx);
    }

    fn file_tab(&mut self, owner: String, file: OpenFile, document: bool, cx: &mut Context<Self>) {
        self.show_tab(Tab::File { id: fresh(), session: owner, path: file.path, line: file.line, column: file.column, preview: file.preview, document }, cx);
    }

    fn keep_file(&mut self, cx: &mut Context<Self>) {
        if let Some((owner, file)) = self.file.clone().filter(|(owner, _)| Some(owner) == self.chat_id().as_ref()) {
            self.file_tab(owner, file, false, cx);
        }
    }

    pub fn toggle_dock(&mut self, region: Region, cx: &mut Context<Self>) {
        self.maximized = false;
        let Some(panes) = self.panes.clone() else { return };
        if region != Region::Bottom || panes.is_open(Region::Bottom) {
            return self.change(panes.open_dock(region, !panes.is_open(region)), cx);
        }
        // The drawer opens at a terminal of this worktree, a new one when it has none.
        let mut owners = self.worktree_owners();
        if self.chat().is_none() {
            owners.insert("shell".into());
        }
        let next = panes.follow_terminals(&owners, &self.recent, true);
        let has = next.bottom.as_ref().is_some_and(|dock| {
            dock.node.groups().iter().any(|group| matches!(group.shown(), Some(Tab::Terminal { terminal }) if terminal_owner(terminal).is_some_and(|owner| owners.contains(owner))))
        });
        if has {
            self.change(next.open_dock(Region::Bottom, true), cx);
        } else {
            self.new_terminal(None, Region::Bottom, cx);
        }
    }

    fn toggle_details(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.chat_id() else { return };
        let open = !self.canvas.open;
        self.details = Some((id, open));
        prefs::change(cx, |prefs| prefs.thread_details = Some(open));
        cx.notify();
    }

    fn maximize(&mut self, cx: &mut Context<Self>) {
        if self.chat().is_none() {
            return;
        }
        let open = !self.maximized();
        if open && !self.is_open(Region::Right) {
            self.edit(|panes| panes.open_dock(Region::Right, true), cx);
        }
        self.maximized = open;
        let front = self.panes.as_ref().and_then(|panes| Some(tab_key(panes.right.as_ref()?.node.groups().first()?.shown()?)));
        self.keyboard = if open { front } else { Some("chat".into()) };
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Self::compact(window, cx) {
            if self.drawer {
                return self.close_drawer(window, cx);
            }
            self.drawer = true;
            self.before_drawer = window.focused(cx);
            self.drawer_focus.focus(window, cx);
        } else {
            self.open = !self.open;
            navigation::store_sidebar_open(self.open, cx);
        }
        cx.notify();
    }

    fn open_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        if matches!(page, Page::Bots(_)) && !prefs::get(cx).show_bots {
            return;
        }
        if let (Page::Settings(at), Some(Page::Settings(_))) = (&page, self.open_modal().map(|modal| &modal.page.page)) {
            let view = self.modal.as_ref().and_then(|modal| modal.page.view.clone().downcast::<settings::SettingsPage>().ok());
            let (Some(at), Some(view)) = (at, view) else { return };
            return view.update(cx, |settings, cx| settings.reveal(at, window, cx));
        }
        let modal = page.is_modal();
        let there = if modal { self.modal.as_mut().filter(|modal| modal.open).map(|modal| &mut modal.page) } else { self.page.as_mut() };
        if let (Page::Bots(place), Some(open)) = (&page, there)
            && let Ok(view) = open.view.clone().downcast::<bots::BotsPage>()
        {
            let (place, focus) = (place.clone(), open.focus.clone());
            open.page = page;
            view.update(cx, |bots, cx| bots.reveal(place, window, cx));
            if !modal && self.modal.take().is_some() {
                focus.focus(window, cx);
            }
            return cx.notify();
        }
        macro_rules! view {
            ($new:expr) => {{
                let view = cx.new($new);
                (AnyView::from(view.clone()), view.focus_handle(cx))
            }};
        }
        let before = window.focused(cx);
        let project = Some(project_of(self.chat())).filter(|project| !project.is_empty());
        let (view, focus) = match &page {
            Page::Settings(at) => view!(|cx| settings::SettingsPage::new(at.clone(), window, cx)),
            Page::Projects => view!(|cx| projects::ProjectsPage::new(window, cx)),
            Page::Activity => view!(|cx| super::activity::ActivityPage::new(window, cx)),
            Page::Usage => view!(|cx| usage::UsagePage::new(window, cx)),
            Page::Workflows => view!(|cx| super::automations::WorkflowsPage::new(project, window, cx)),
            Page::Bots(place) => view!(|cx| bots::BotsPage::new(place.clone(), window, cx)),
            Page::Forge(kind, at) => {
                let of = at.as_ref().map(|at| (at.session.clone(), at.project.clone())).or_else(|| self.chat().map(|chat| (chat.id.clone(), chat.project.clone())));
                match of {
                    Some((session, project)) => view!(|cx| forge::ForgePage::new(*kind, session, project, at.clone(), window, cx)),
                    None => view!(|cx| projects::ProjectsPage::new(window, cx)),
                }
            }
        };
        window.takes_focus_from_field();
        focus.focus(window, cx);
        let open = OpenPage { page, view, focus };
        if modal {
            self.show_modal(open, before, cx);
        } else {
            self.leave_pages();
            self.page = Some(open);
        }
        cx.notify();
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        let saved = drafts::Writer::flush(&self.writer, cx);
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |workspace, cx| {
                workspace.issue = saved.err().map(|error| Issue::Layout(format!("Could not save the window layout. {error}").into()));
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_tabs(&mut self, tabs: &[Tab], window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = self.panes.clone().filter(|_| !tabs.is_empty()) else { return };
        for tab in tabs {
            let key = tab_key(tab);
            if let (Tab::Browser { .. }, Some(status)) = (tab, self.tabs.get(&key).and_then(|open| open.status.as_ref())) {
                let status = status.read(cx);
                self.browsers.insert(key, selection::BrowserView { location: status.location.clone(), muted: status.muted, ..Default::default() });
            }
            if let Some(agent) = panes::agent_tab_id(tab).map(str::to_string) {
                browser::close_agent(agent, window, cx);
            }
            if let Tab::Lane { session } = tab
                && self.session(session).is_some_and(|session| session.side_parent.is_some())
            {
                thread::close_side(session.clone(), window, cx);
            }
        }
        let group = panes.group_of(&tab_key(&tabs[0])).map(|(_, group)| group.id);
        let next = selection::close(&panes, tabs, &mut self.closed, &self.browsers);
        let shown = next.shown_groups();
        let landed = shown.iter().find(|candidate| Some(candidate.id) == group).or(shown.first()).and_then(|group| group.shown()).map(tab_key);
        for tab in tabs {
            self.browsers.remove(&tab_key(tab));
        }
        self.selection = None;
        self.keyboard = landed;
        self.change(next, cx);
    }

    /// Closes them, after a question when a program still runs in one.
    pub fn request_close(&mut self, tabs: Vec<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<Tab> = tabs.into_iter().filter(selection::closable).collect();
        let running = |tab: &Tab| matches!(tab, Tab::Terminal { .. }) && self.tabs.get(&tab_key(tab)).and_then(|open| open.status.as_ref()).is_some_and(|status| status.read(cx).running);
        if prefs::get(cx).confirm_terminal_close && tabs.iter().any(running) {
            return self.ask_to_close(tabs, window, cx);
        }
        self.close_tabs(&tabs, window, cx);
    }

    fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = &self.panes else { return };
        let list = self.list.clone();
        let Some((next, closed)) = selection::reopen(panes, &mut self.closed, |id| list.iter().any(|session| session.id == id)) else { return };
        let key = tab_key(&closed.tab);
        if let (Tab::Device { .. }, Some(chat)) = (&closed.tab, self.chat_id()) {
            device::float(&chat, false, cx);
        }
        self.selection = None;
        self.keyboard = Some(key.clone());
        self.change(next, cx);
        if let Some(page) = closed.browser {
            if let Some(url) = page.location {
                self.ask(&key, Ask::Browse { url, remember: false }, window, cx);
            }
            self.ask(&key, Ask::Mute(page.muted), window, cx);
        }
    }

    /// Goes where a view asked to (`nav::go`).
    pub fn go(&mut self, to: Go, window: &mut Window, cx: &mut Context<Self>) {
        if files::dialog::gives_way(&to) {
            files::dialog::close(window, cx);
        }
        match to {
            Go::Session(id) => self.visit(id, window, cx),
            Go::Reveal(id) => self.reveal(id, window, cx),
            Go::Lane { session, replace } => self.show_lane(session, replace, window, cx),
            Go::Related { session, panel } => self.show_related(session, panel, window, cx),
            Go::CloseSide { session, parent } => {
                if self.chat_id().as_ref() == Some(&session) {
                    self.show_related(parent, false, window, cx);
                } else {
                    self.remove_tab(&format!("lane:{session}"), cx);
                }
            }
            Go::Advance { lane, after, next } => self.advance(lane, after, next, window, cx),
            Go::Tab(tab) => {
                if let Tab::PullRequest { session } = &tab
                    && !self.panes.as_ref().is_some_and(|panes| panes.contains(&tab_key(&tab)))
                {
                    forge::starts_anew(session, cx);
                }
                // The palette goes back to the composer so, and a link to what it opened.
                if tab == Tab::Chat || panes::tab_session(&tab).is_some() {
                    self.keyboard = Some(tab_key(&tab));
                }
                self.edit(|panes| panes.show(tab), cx);
            }
            Go::CloseTab(tab) => self.request_close(vec![tab], window, cx),
            Go::RemoveTab(tab) => self.remove_tab(&tab_key(&tab), cx),
            Go::Page(page) => self.open_page(page, window, cx),
            Go::Panes => self.close_page(window, cx),
            Go::Back => self.step_history(-1, window, cx),
            Go::Forward => self.step_history(1, window, cx),
            Go::New { project, command } => {
                let project = project.unwrap_or_else(|| project_of(self.chat()));
                self.start_in(project, command, window, cx);
            }
            Go::StartThread { here } => self.start_thread(here, window, cx),
            Go::Project(path) => self.open_project(path, window, cx),
            Go::WorktreeRemoved { tab, repository } => {
                self.close_tabs(&[tab], window, cx);
                self.start_in(repository, None, window, cx);
            }
            Go::Browser { url, remember } => {
                self.floating_page = None;
                let tab = Tab::Browser { instance: None, profile: None };
                self.edit(|panes| panes.show(tab), cx);
                if let Some(url) = url {
                    self.ask("browser", Ask::Browse { url, remember }, window, cx);
                }
            }
            Go::BrowserTab { url, profile } => self.browser_tab(url, profile, window, cx),
            Go::WebPage(url) => self.web_page(url, window, cx),
            Go::AgentTabs { tabs, front } => self.edit(
                |panes| {
                    let next = panes.follow_agents(&tabs);
                    front.map_or(next.clone(), |front| next.show(front))
                },
                cx,
            ),
            Go::FloatPage(page) => {
                self.floating_page = page.zip(self.chat_id()).map(|((url, agent), session)| (session.clone(), cx.new(|cx| browser::Floating::new(session, url, agent, window, cx))));
                cx.notify();
            }
            Go::Terminal { owner, panel } => self.new_terminal(owner, if panel { Region::Right } else { Region::Bottom }, cx),
            Go::AddTerminal(id) => {
                self.maximized = false;
                self.edit(|panes| panes.add_terminal(&id, Region::Bottom), cx);
            }
            Go::File { owner, file } => {
                if Some(&owner) != self.chat_id().as_ref() {
                    return self.file_tab(owner, file, false, cx);
                }
                self.show_tab(Tab::Files, cx);
                self.ask("files", Ask::File(file), window, cx);
            }
            Go::FileTab { owner, file, document } => self.file_tab(owner, file, document, cx),
            Go::FileShown { tab, owner, file } => self.file_shown(&tab, owner, file, cx),
            Go::Diff { request, lane } => self.show_diff(request, lane, window, cx),
            Go::Subagent { session, call, automatic } => {
                let tab = Tab::Subagents { session };
                let key = tab_key(&tab);
                self.edit(|panes| panes.show(tab), cx);
                if let Some(call) = call {
                    self.ask(&key, Ask::Subagent { call, automatic }, window, cx);
                }
            }
            Go::Linked { session, item } => {
                let tab = Tab::LinkedItems { session };
                let key = tab_key(&tab);
                self.show_tab(tab, cx);
                if let Some((kind, number)) = item {
                    self.ask(&key, Ask::Linked(kind, number), window, cx);
                }
            }
            Go::Insert { session, insert } => {
                if self.session(&session).is_none() {
                    return;
                }
                self.show_related(session, false, window, cx);
                self.ask("chat", Ask::Insert(insert), window, cx);
            }
            Go::ThreadWindow(id) => self.toggle_window(id, window, cx),
            Go::FloatDevice(floating) => self.float_device(floating, window, cx),
            Go::Details => self.toggle_details(cx),
            Go::Problem(text) => self.problem(text, window, cx),
            Go::Settled(ids) => {
                let mut folders: Vec<(String, Vec<SessionInfo>)> = Vec::new();
                for session in self.list.iter().filter(|session| ids.contains(&session.id) && data::is_local_project(session) && session.remote_host.is_none()) {
                    match folders.iter_mut().find(|(cwd, _)| *cwd == session.cwd) {
                        Some((_, group)) => group.push(session.clone()),
                        None => folders.push((session.cwd.clone(), vec![session.clone()])),
                    }
                }
                for (_, group) in folders {
                    terminal::settle(group, window, cx);
                }
            }
            Go::Command(command) => self.run(&command, window, cx),
        }
    }

    fn close_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_modal().is_some() {
            self.close_modal(window, cx);
            // A key pressed twice does not go on to the page below while the modal goes.
        } else if self.modal.is_none() && self.page.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn browser_tab(&mut self, url: Option<String>, profile: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let first = profile.is_none() && self.panes.as_ref().is_some_and(|panes| !panes.contains("browser"));
        let tab = if first { Tab::Browser { instance: None, profile } } else { browser_tab(profile) };
        let key = tab_key(&tab);
        self.show_tab(tab, cx);
        if let Some(url) = url {
            self.ask(&key, Ask::Browse { url, remember: false }, window, cx);
        }
    }

    fn web_page(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let beside =
            self.chat().is_some() && !self.is_covered() && self.panes.as_ref().is_some_and(|panes| panes.shown_groups().iter().any(|group| matches!(group.shown(), Some(Tab::Browser { .. }))));
        if beside {
            return self.browser_tab(Some(url), None, window, cx);
        }
        // Pages that come one after another share a session.
        if let Some(pages) = &mut self.pages {
            return pages.push(url);
        }
        self.pages = Some(vec![url]);
        // A link from another app cannot be asked again: it waits for the session that is starting.
        cx.spawn_in(window, async move |this, cx| {
            let started = loop {
                let start = this.update(cx, |_, cx| data::start(data::Start::In { project: String::new(), command: Some(Vec::new()) }, cx));
                let Ok(start) = start else { return };
                match start.await {
                    Ok(None) => cx.background_executor().timer(Duration::from_millis(50)).await,
                    started => break started,
                }
            };
            // A launch hands its pages over before the sessions are read, and without them there are no panes to add a tab to.
            let laid_out = |workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
                workspace.sync(window, cx);
                workspace.panes.is_some()
            };
            while this.update_in(cx, laid_out).is_ok_and(|ready| !ready) {
                cx.background_executor().timer(Duration::from_millis(20)).await;
            }
            let mut awaited = None;
            let _ = this.update_in(cx, |workspace, window, cx| match started {
                Ok(Some(id)) => {
                    awaited = Some(id.clone());
                    workspace.visit(id, window, cx);
                }
                Ok(None) => {}
                Err(error) => workspace.not_started(error, window, cx),
            });
            // The pages go to the new thread's panel, which comes once the list has the thread.
            for _ in 0..100 {
                let there = |workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
                    workspace.sync(window, cx);
                    awaited.is_none() || workspace.chat_id() == awaited
                };
                if this.update_in(cx, there).unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(50)).await;
            }
            let _ = this.update_in(cx, |workspace, window, cx| {
                for url in workspace.pages.take().unwrap_or_default() {
                    workspace.browser_tab(Some(url), None, window, cx);
                }
                workspace.maximized = true;
            });
        })
        .detach();
    }

    fn file_shown(&mut self, tab: &Tab, owner: String, file: Option<OpenFile>, cx: &mut Context<Self>) {
        if matches!(tab, Tab::Files) {
            self.file = file.map(|file| (owner, file));
            return cx.notify();
        }
        let Some(file) = file else { return };
        self.edit(
            |panes| {
                panes.update(&tab_key(tab), |tab| {
                    if let Tab::File { path, line, column, preview, .. } = tab
                        && *path != file.path
                    {
                        (*path, *line, *column, *preview) = (file.path.clone(), file.line, file.column, file.preview);
                    }
                })
            },
            cx,
        );
    }

    fn show_diff(&mut self, request: DiffRequest, lane: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.session(&request.owner).is_none() {
            return;
        }
        self.diff_lane = lane;
        self.maximized = false;
        self.edit(|panes| panes.show(Tab::Diff), cx);
        self.ask("diff", Ask::Diff(request), window, cx);
    }

    fn float_device(&mut self, floating: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_id() else { return };
        device::float(&chat, floating, cx);
        if !floating {
            return self.edit(|panes| panes.show(Tab::Device { name: None }), cx);
        }
        let sheet = self.sheet(window, cx);
        self.maximized = false;
        self.edit(|panes| panes.remove("device").open_dock(Region::Right, panes.is_open(Region::Right) && !sheet), cx);
        cx.notify();
    }
}

/// What the event of a session makes stale: its row, its title, what its bot did.
fn stale<'a>(events: impl Iterator<Item = &'a Event>, cx: &mut Context<Workspace>) {
    let (mut status, mut notice, mut listed, mut moved) = (false, false, false, false);
    for event in events {
        let titled = matches!(event, Event::Title { .. } | Event::User { .. } | Event::TurnEnd { .. } | Event::WorkspaceChanged { .. } | Event::TransferChanged { .. });
        status |=
            titled || matches!(event, Event::TurnStart | Event::Permission { .. } | Event::Question { .. } | Event::Answered { .. } | Event::Error { .. } | Event::Link { .. } | Event::Started { .. });
        notice |= matches!(event, Event::Notice { .. });
        listed |= titled;
        moved |= matches!(event, Event::WorkspaceChanged { .. });
    }
    let mut keys = Vec::new();
    if status || notice {
        keys.push(data::SIDEBAR);
    }
    if status {
        // A bot's turn may end after its job did, and in a direct conversation without any job.
        keys.extend([data::ACTIVITY, "bots", "session-reply"]);
    }
    if listed || notice {
        keys.push(data::SESSIONS);
    }
    if listed {
        keys.push("cli-sessions");
    }
    if moved {
        keys.extend(["files", "listing", data::ACTIONS]);
    }
    for key in keys {
        query::invalidate(key, cx);
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
        self.sync(window, cx);
        self.offer_scripts(window, cx);
        self.give_keyboard(window, cx);
        let (compact, shown) = (Self::compact(window, cx), self.sidebar_shown(window, cx));
        let root = super::root(cx)
            .id("workspace")
            .role(gpui_kit::Role::Main)
            .data("class", "workspace")
            .data("compact", compact)
            .data("sidebar", shown)
            .data("session-in-front", self.chat_id().unwrap_or_default())
            .relative()
            .flex()
            .overflow_hidden()
            .on_modifiers_changed(cx.listener(|workspace, event: &gpui_kit::ModifiersChangedEvent, window, cx| workspace.modifiers(event, window, cx)))
            // Files that nothing under the pointer takes go to the thread in front.
            .on_drop(cx.listener(|workspace, dropped: &gpui_kit::ExternalPaths, window, cx| {
                if let Some(id) = workspace.chat_id() {
                    crate::ui::composer::attach(&id, dropped.paths().to_vec(), window, cx);
                }
            }));
        let root = root.capture_any_mouse_down(cx.listener(|workspace, _, window, cx| workspace.remember_focus(window, cx))).capture_key_down(cx.listener(
            |workspace, event: &gpui_kit::KeyDownEvent, window, cx| {
                workspace.remember_focus(window, cx);
                if event.keystroke.key == "escape" && workspace.threads.cancel() {
                    cx.stop_propagation();
                    cx.notify();
                } else if workspace.launcher_key(event, window, cx) {
                    cx.stop_propagation();
                }
            },
        ));
        let root = desktop::listens(root, window, cx);
        if self.panes.is_none() {
            return root;
        }
        self.shares = self.slide(window, cx);
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let root = root.child(crate::ui::primary::listener());
        let listener = self.swipe_listener(cx);
        let toasts = crate::ui::kit::toast_stack::stack(window, cx);
        self.window(root.child(listener), window, cx).child(toasts)
    }
}
