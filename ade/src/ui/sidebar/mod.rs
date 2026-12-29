//! The list of threads with the bots, its search, menus and tools (`sidebar*.ts*`, `streams.tsx`, `update-pill.tsx`).
//! `model.rs` decides what is listed and `facts.rs` keeps it by the host's answers; `actions.rs` does what the rows, menus
//! and keys ask; the other files draw.

mod actions;
pub mod card;
pub mod dialogs;
mod facts;
mod filters;
mod footer;
mod grain;
mod header;
mod heads;
mod identity;
mod layout;
mod layout_editor;
mod list;
pub mod marks;
mod menu;
mod menus;
mod model;
mod pill;
pub mod prefs;
mod row;
mod scope;
mod settings;
pub mod snooze;
mod undo;
#[cfg(test)]
mod window_tests;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_core::sidebar::View;
use ade_host::bots;
use ade_host::projects::ProjectEntry;
use ade_host::sidebar::Listing;
use ade_host::sidebar::views::ViewsState;
use ade_host::window::SessionInfo;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, ExternalPaths, FocusHandle, Focusable, Global, Pixels, Point, Role, SharedString, Subscription, Task, WeakEntity, Window, WindowId, div};
use jiff::Zoned;
use serde_json::Value;

use self::facts::{Facts, Keep, core_view, has_filter};
pub use self::layout_editor::LayoutEditor;
pub use self::menu::{PADDING, as_row, entry};
use self::model::{Asked, Checkout, Dragged, Item, partition, threads};
use self::prefs::Prefs;
pub use self::settings::Navigation;
pub use self::undo::{Revert, Undo, offer};
use super::keys::Command;
use super::kit::segmented_control::SegmentedControl;
use super::nav::{self, Page, Shown};
use super::{data, navigation};
use crate::look::elements::{self, Hook};
use crate::look::look;
use crate::query::{self, Held};
use crate::{i18n, storage};

/// Renames the thread in the title bar, in place.
pub type Rename = Rc<dyn Fn(&mut Window, &mut App)>;

/// A thread on its way in a drag, for whoever lets one land.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    pub id: String,
    pub title: String,
}

/// An answer of the host with the changes of it the sidebar hears.
struct Heard<T: 'static> {
    held: Held<T>,
    _changes: Subscription,
}

impl<T: 'static> Heard<T> {
    /// Reads the sidebar's facts again when the answer is another one, not whenever it is asked for again.
    fn new(held: Held<T>, window: &mut Window, cx: &mut Context<Sidebar>) -> Heard<T> {
        let state = |query: &query::Query<T>| (query.data.as_ref().map(Rc::as_ptr), query.error.clone());
        let mut seen = state(held.read(cx));
        let changes = cx.observe_in(&held, window, move |sidebar, query, window, cx| {
            let now = state(query.read(cx));
            if now != seen {
                seen = now;
                sidebar.changed(window, cx);
            }
        });
        Heard { held, _changes: changes }
    }

    fn data(&self, cx: &App) -> Option<Rc<T>> {
        self.held.data(cx).cloned()
    }
}

/// The listing of one view of the list.
struct Listed {
    view: View,
    listing: Heard<Listing>,
}

impl Listed {
    fn new(view: View, window: &mut Window, cx: &mut Context<Sidebar>) -> Listed {
        let held = data::sidebar(view.clone(), cx);
        Listed { view, listing: Heard::new(held, window, cx) }
    }
}

pub struct Sidebar {
    focus: FocusHandle,
    shown: Entity<Shown>,
    search: Entity<InputState>,

    // How the list is asked for.
    view: View,
    only_new: bool,
    chips: bool,
    settled: usize,
    /// The folders that list all their rows.
    whole: Vec<String>,

    // What the host answered.
    listed: Listed,
    /// The answer of the list on screen, which stays until the one of a new view is there.
    listing: Option<Rc<Listing>>,
    /// The list without the search, which the next and previous keys walk meanwhile.
    unsearched: Option<Listed>,
    /// The list without anything that narrows it, while the open thread is in no other.
    unfiltered: Option<Listed>,
    views: Heard<ViewsState>,
    sessions: Heard<Vec<SessionInfo>>,
    projects: Heard<Vec<ProjectEntry>>,
    hidden: Heard<Vec<String>>,
    generators: Heard<Value>,
    repositories: Option<Heard<HashMap<String, Checkout>>>,
    bots: Option<Heard<bots::View>>,

    facts: Rc<Facts>,
    stale: bool,
    now: Zoned,

    // What the user does with it.
    picked: Vec<String>,
    renaming: Option<row::Renaming>,
    dragging: Option<Dragged>,
    /// The key of the item a drag would land on.
    target: Option<String>,
    sweep: Option<list::Sweeping>,
    undo: Option<undo::Offered>,
    message: SharedString,
    start_error: SharedString,

    list: list::Scroll,
    scope: scope::Scope,
    footer: footer::Footer,

    // What the sidebar does by itself; each set keeps a thing from being done twice.
    storing: HashSet<String>,
    settling: HashSet<String>,
    finishing: HashSet<String>,
    /// Discarded drafts that Undo brought back.
    kept: HashSet<String>,
    marking: bool,
    /// The threads whose pull requests are all closed, and the ones that were asked for.
    closed: HashSet<String>,
    probed: Vec<(String, Vec<u64>)>,
    timers: Timers,
    _heard: Vec<Subscription>,
}

#[derive(Default)]
struct Timers {
    wake: Option<Task<()>>,
    finish: Option<Task<()>>,
    probe: Option<Task<()>>,
    minute: Option<Task<()>>,
}

/// The sidebar of each window, for an area that offers an undo in it.
#[derive(Default)]
struct Sidebars(HashMap<WindowId, WeakEntity<Sidebar>>);

impl Global for Sidebars {}

/// The thread below `id` in the list of the window, for a message sent with "and go to the next".
pub fn next_after(id: &str, window: &Window, cx: &App) -> Option<String> {
    let sidebar = cx.try_global::<Sidebars>()?.0.get(&window.window_handle().window_id())?.upgrade()?;
    sidebar.read(cx).after(id, cx)
}

const REPOSITORIES: &str = "sidebar-repositories";
const GENERATORS: &str = "text-generators";
const HIDDEN: &str = "projects/hidden";

fn read_checkouts(raw: Value) -> HashMap<String, Checkout> {
    // `host/owner/name`, which a folder's remote gives.
    let named = |key: &str| {
        let parts = || key.split('/');
        key.len() <= 512 && parts().count() >= 3 && parts().all(|part| !part.is_empty() && part.chars().all(|letter| letter.is_ascii_alphanumeric() || "_.-".contains(letter)))
    };
    let checkout = |(id, hint): (String, Value)| {
        let (key, relative) = (hint["key"].as_str()?, hint["relative"].as_str()?);
        (named(key) && relative.len() <= 4096 && !relative.contains('\0')).then(|| (id, Checkout { key: key.into(), relative: relative.into() }))
    };
    let Value::Object(raw) = raw else { return HashMap::new() };
    raw.into_iter().filter_map(checkout).collect()
}

/// Whether there were bots when they were last read, so that the list opens in its order before they are read again. It
/// is a part of what the bots' panel keeps (`bots-prefs.ts`).
const BOTS: &str = "ade.bots.panel.v1";

fn had_bots(cx: &App) -> bool {
    storage::load::<Value>(BOTS, cx).is_some_and(|kept| kept["any"] == true)
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Sidebar>) -> Sidebar {
        query::refresh_on("sidebar-layout-changed", data::VIEWS, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("Search", cx)));
        let shown = nav::shown(window, cx);
        // Core's list by project, nothing folded, no search, until the preferences are read.
        let view = View { by_project: true, ..View::default() };
        let listed = Listed::new(view.clone(), window, cx);
        let (views, sessions, projects) = (data::views(cx), data::sessions(cx), data::projects(cx));
        let hidden = query::blocking(HIDDEN, |app| Ok(ade_host::projects::hidden_projects(app.state())), cx);
        let generators = query::query(GENERATORS, |app| ade_host::forge::text::text_generation(app, serde_json::json!({ "action": "read" })), cx).fresh_for(Duration::from_secs(60), cx);
        let heard = vec![
            cx.subscribe_in(&search, window, |sidebar, field, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let query = field.read(cx).value().to_string();
                    sidebar.show(|view| view.query = query, window, cx);
                }
                _ => cx.notify(),
            }),
            cx.observe_in(&shown, window, |sidebar, _, window, cx| sidebar.moved(window, cx)),
        ];
        let this = cx.weak_entity();
        cx.default_global::<Sidebars>().0.insert(window.window_handle().window_id(), this);
        let mut sidebar = Sidebar {
            focus: cx.focus_handle(),
            scope: scope::Scope::new(window, cx),
            footer: footer::Footer::new(window, cx),
            shown,
            search,
            view,
            only_new: false,
            chips: false,
            settled: model::SETTLED_FIRST,
            whole: Vec::new(),
            listed,
            listing: None,
            unsearched: None,
            unfiltered: None,
            views: Heard::new(views, window, cx),
            sessions: Heard::new(sessions, window, cx),
            projects: Heard::new(projects, window, cx),
            hidden: Heard::new(hidden, window, cx),
            generators: Heard::new(generators, window, cx),
            repositories: None,
            bots: None,
            facts: Rc::default(),
            stale: false,
            now: Zoned::now(),
            picked: Vec::new(),
            renaming: None,
            dragging: None,
            target: None,
            sweep: None,
            undo: None,
            message: SharedString::default(),
            start_error: SharedString::default(),
            list: list::Scroll::default(),
            storing: HashSet::new(),
            settling: HashSet::new(),
            finishing: HashSet::new(),
            kept: HashSet::new(),
            marking: false,
            closed: HashSet::new(),
            probed: Vec::new(),
            timers: Timers::default(),
            _heard: heard,
        };
        sidebar.every_minute(window, cx);
        sidebar.read(window, cx);
        sidebar
    }

    /// The ages of the rows are core's words, so the list is asked for again each minute.
    fn every_minute(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        self.timers.minute = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                let gone = this.update_in(cx, |sidebar, window, cx| {
                    sidebar.listed.listing.held.update(cx, |query, cx| query.refetch(cx));
                    if let Some(repositories) = &sidebar.repositories {
                        repositories.held.update(cx, |query, cx| query.refetch(cx));
                    }
                    sidebar.changed(window, cx);
                });
                if gone.is_err() {
                    break;
                }
            }
        }));
    }

    /// The window shows another thread or page. The thread it leaves saves its draft as its composer closes: its row
    /// shows that prompt once it is on disk.
    fn moved(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        let current = self.current(cx);
        if self.list.current != current {
            self.list.current = current;
            let saved = super::drafts::flush(cx);
            cx.spawn(async move |_, cx| {
                // A draft that did not save says so in its composer.
                let _ = saved.await;
                cx.update(|cx| query::invalidate(data::VIEWS, cx));
            })
            .detach();
        }
        self.changed(window, cx);
    }

    /// Something the list is made of is another now.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        cx.notify();
        if !std::mem::replace(&mut self.stale, true) {
            cx.defer_in(window, |sidebar, window, cx| sidebar.read(window, cx));
        }
    }

    /// Asks for the list in another way.
    fn show(&mut self, change: impl FnOnce(&mut View), window: &mut Window, cx: &mut Context<Sidebar>) {
        change(&mut self.view);
        self.changed(window, cx);
    }

    fn current(&self, cx: &App) -> Option<String> {
        self.shown.read(cx).session.clone()
    }

    fn session<'a>(&self, id: &str, cx: &'a App) -> Option<&'a SessionInfo> {
        self.sessions.held.data(cx)?.iter().find(|session| session.id == id)
    }

    /// Nothing is written while the preferences and the sessions' state are not read yet.
    fn unread_yet(&self, cx: &App) -> bool {
        self.views.held.data(cx).is_none()
    }

    fn searching(&self) -> bool {
        !self.view.query.trim().is_empty()
    }

    fn has_bots(&self, cx: &App) -> bool {
        self.bots.as_ref().is_some_and(|bots| bots.held.data(cx).map_or_else(|| had_bots(cx), |view| view.bots.iter().any(|bot| bot.state != ade_core::bots::BotState::Archived)))
    }

    fn unread_only(&self, cx: &App) -> bool {
        self.only_new && self.has_bots(cx)
    }

    /// How the bots' area lists its own.
    fn bots_listed(&self, cx: &App) -> super::bots::Listed {
        let shown = self.shown.read(cx);
        let open = shown.session.as_ref().filter(|id| self.facts.thread(id).is_none()).and_then(|id| {
            let bots = self.bots.as_ref()?.held.data(cx)?;
            Some(bots.sessions.iter().find(|session| session.id == *id)?.bot.clone())
        });
        super::bots::Listed {
            query: self.view.query.clone(),
            unread: self.unread_only(cx),
            hidden: if self.view.show_hidden { Vec::new() } else { self.hidden.held.data(cx).map(|hidden| hidden.to_vec()).unwrap_or_default() },
            open,
            by_project: self.view.by_project,
        }
    }

    /// The bots are asked for while they show; an answer says whether there are any the next time.
    fn follow_bots(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        if !crate::prefs::get(cx).show_bots {
            self.bots = None;
            return;
        }
        if self.bots.is_none() {
            let held = super::bots::view(cx);
            self.bots = Some(Heard::new(held, window, cx));
        }
        let any = self.has_bots(cx);
        if any != had_bots(cx) {
            let mut kept = storage::load::<Value>(BOTS, cx).filter(Value::is_object).unwrap_or_else(|| serde_json::json!({}));
            kept["any"] = any.into();
            storage::save(BOTS, &kept, cx);
        }
    }

    /// Makes the list again from what the host answered, then does what it asks for by itself.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        self.stale = false;
        self.now = Zoned::now();
        let now = self.now.timestamp().as_millisecond();
        self.follow_bots(window, cx);
        let bots = self.bots.as_ref().and_then(|bots| bots.data(cx));
        let views = self.views.data(cx);
        let prefs = Rc::new(views.as_ref().map_or_else(Prefs::default, |views| Prefs::read(&views.prefs)));

        let query = self.view.query.trim().to_lowercase();
        let named = |view: &bots::View| view.bots.iter().filter(|bot| bot.name.to_lowercase().contains(&query)).map(|bot| bot.id.clone()).collect();
        let named = bots.as_ref().filter(|_| !query.is_empty()).map(|view| named(view)).unwrap_or_default();
        let asked = core_view(&View { bots: named, ..self.view.clone() }, prefs.boring);
        if asked != self.listed.view {
            self.listed = Listed::new(asked, window, cx);
        }
        if let Some(answer) = self.listed.listing.data(cx)
            && self.listing.as_ref().is_none_or(|last| !Rc::ptr_eq(last, &answer))
        {
            self.listing = Some(answer);
            // The state beside the rows follows them; a read already under way is as new as the list.
            if !self.views.held.read(cx).loading {
                query::invalidate(data::VIEWS, cx);
            }
        }

        let current = self.current(cx);
        let sessions = self.sessions.data(cx);
        let sessions = sessions.as_ref().map_or(&[][..], |list| list);
        let infos = model::infos(views.as_ref().map_or(&[][..], |views| &views.sessions), sessions);
        let all = self.listing.as_ref().map(|listing| listing.groups.clone()).unwrap_or_default();
        let unread = self.unread_only(cx);
        let (searching, filtered) = (self.searching(), has_filter(&self.view));
        // An archived bot has no row, so its sessions keep theirs. A search and a filter look for sessions, a bot's too.
        let of_bots: HashSet<String> = bots.as_ref().filter(|_| !searching && !filtered).map(|view| sessions_of_bots(view)).unwrap_or_default();
        let blank = current.as_deref().filter(|id| sessions.iter().any(|session| session.id == *id && session.pristine && navigation::is_scratch(&session.project)));
        let keep = Keep { blank: blank.filter(|_| !searching && !filtered && !unread), picked: &self.picked, prefs: &prefs, infos: &infos, of_bots: &of_bots };
        let every = facts::kept_groups(&all, keep);
        let bots_listed = self.bots_listed(cx);
        let news = if self.bots.is_some() { facts::unread_groups(&every, &infos, None).iter().map(|group| group.rows.len()).sum::<usize>() + super::bots::news(&bots_listed, cx) } else { 0 };
        let groups = if unread { facts::unread_groups(&every, &infos, current.as_deref()) } else { every };

        let rows = threads(&groups, &infos);
        let by_id = facts::index(&rows);
        let listed = facts::index_groups(&all, &infos);
        let elsewhere = match &current {
            Some(id) if self.listing.is_some() && !by_id.contains_key(id) && !listed.contains_key(id) => {
                let plain = core_view(&View { by_project: true, ..View::default() }, prefs.boring);
                if self.unfiltered.as_ref().is_none_or(|kept| kept.view != plain) {
                    self.unfiltered = Some(Listed::new(plain, window, cx));
                }
                let answer = self.unfiltered.as_ref().and_then(|listed| listed.listing.data(cx));
                answer.map(|listing| facts::index_groups(&listing.groups, &infos)).unwrap_or_default()
            }
            _ => {
                self.unfiltered = None;
                HashMap::new()
            }
        };

        if (self.view.by_project || prefs.boring) && self.repositories.is_none() {
            let held = query::query(REPOSITORIES, |app| async move { ade_host::sidebar::views::sidebar_repositories(app.state()).await.map(read_checkouts) }, cx);
            self.repositories = Some(Heard::new(held, window, cx));
        }
        let checkouts = self.repositories.as_ref().and_then(|held| held.data(cx));
        let aliases = checkouts.map(|checkouts| model::repository_folders(&groups, &infos, &checkouts, &prefs)).unwrap_or_default();
        let parts = partition(&rows, &prefs, now);
        let asked = Asked {
            prefs: &prefs,
            current: current.as_deref(),
            dragging: self.dragging.is_some(),
            settled: self.settled,
            searching,
            show_hidden: self.view.show_hidden,
            show_archived: self.view.show_archived,
            whole: &self.whole,
            aliases: &aliases,
        };
        let items = if self.view.by_project {
            let bots = if self.bots.is_some() { super::bots::in_projects(&bots_listed, cx) } else { Vec::new() };
            model::project_items(&groups, &infos, &bots, now, asked)
        } else {
            model::items(&parts, &model::known_folders(&groups), asked)
        };

        // The list without the search is asked for as soon as one is typed: a key may need it at once.
        let unsearched = core_view(&View { query: String::new(), ..self.view.clone() }, prefs.boring);
        if !searching {
            self.unsearched = None;
        } else if self.unsearched.as_ref().is_none_or(|kept| kept.view != unsearched) {
            self.unsearched = Some(Listed::new(unsearched, window, cx));
        }

        let projects = self.projects.data(cx);
        let facts = Facts {
            order: items.iter().filter_map(Item::thread).map(|thread| thread.id().to_string()).collect(),
            presets: snooze::menu(&prefs.snooze_presets, &self.now, &snooze::written(cx)),
            projects: facts::scope_projects(&all, projects.as_ref().map_or(&[][..], |list| list), &infos),
            computers: facts::computers(&infos, &prefs),
            running: facts::running(&all),
            any_rows: groups.iter().any(|group| !group.rows.is_empty()),
            keys: items.iter().map(Item::key).collect(),
            items: Rc::new(items),
            prefs,
            infos,
            all,
            groups,
            by_id,
            listed,
            parts,
            news,
            elsewhere,
        };
        let before = std::mem::replace(&mut self.facts, Rc::new(facts));
        if before.running != self.facts.running {
            self.look_at_awake(cx);
        }
        self.follow_focus(&before.items, window, cx);
        self.attend(window, cx);
        cx.notify();
    }

    /// The threads the next and previous keys walk: the list as it is without the search.
    fn traversal(&self, cx: &App) -> Vec<String> {
        let facts = &self.facts;
        if !self.searching() {
            return model::traversal(&facts.items, false);
        }
        let Some(listing) = self.unsearched.as_ref().and_then(|listed| listed.listing.data(cx)) else { return model::traversal(&facts.items, true) };
        let (current, filtered) = (self.current(cx), has_filter(&self.view));
        let bots = self.bots.as_ref().and_then(|bots| bots.data(cx));
        let of_bots: HashSet<String> = bots.filter(|_| !filtered).map(|view| sessions_of_bots(&view)).unwrap_or_default();
        let blank = current.as_deref().filter(|id| !filtered && self.session(id, cx).is_some_and(|session| session.pristine && navigation::is_scratch(&session.project)));
        let groups = facts::kept_groups(&listing.groups, Keep { blank, picked: &self.picked, prefs: &facts.prefs, infos: &facts.infos, of_bots: &of_bots });
        let checkouts = self.repositories.as_ref().and_then(|held| held.data(cx));
        let aliases = checkouts.map(|checkouts| model::repository_folders(&groups, &facts.infos, &checkouts, &facts.prefs)).unwrap_or_default();
        let now = self.now.timestamp().as_millisecond();
        let asked = Asked {
            prefs: &facts.prefs,
            current: current.as_deref(),
            dragging: false,
            settled: self.settled,
            searching: false,
            show_hidden: self.view.show_hidden,
            show_archived: self.view.show_archived,
            whole: &self.whole,
            aliases: &aliases,
        };
        let items = if self.view.by_project {
            model::project_items(&groups, &facts.infos, &[], now, asked)
        } else {
            model::items(&partition(&threads(&groups, &facts.infos), &facts.prefs, now), &model::known_folders(&groups), asked)
        };
        model::traversal(&items, true)
    }

    /// A command about the thread in front or the list: the next one, pin, settle, undo, jump. False when it has nothing
    /// to act on.
    pub fn run(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Sidebar>) -> bool {
        if let Some(index) = command.strip_prefix("ade::JumpThread").and_then(|index| index.parse::<usize>().ok()) {
            let order = model::traversal(&self.facts.items, false);
            let Some(id) = index.checked_sub(1).and_then(|index| order.get(index)) else { return false };
            self.picked.clear();
            self.open(id, window, cx);
            return true;
        }
        match command.as_ref() {
            "ade::NextThread" => return self.step(true, window, cx),
            "ade::PreviousThread" => return self.step(false, window, cx),
            "ade::UndoThreadChange" => return self.undo_last(window, cx),
            _ => {}
        }
        let Some(thread) = self.current(cx).and_then(|id| self.facts.thread(&id).cloned()) else { return false };
        let ids = vec![thread.id().to_string()];
        match command.as_ref() {
            "ade::SettleThread" if thread.row.section == ade_core::store::Section::Settled => self.unsettle(ids, window, cx),
            "ade::SettleThread" => self.settle(ids, window, cx),
            "ade::PinThread" if thread.row.section == ade_core::store::Section::Pinned => self.unpin(ids, window, cx),
            "ade::PinThread" => self.pin(ids, window, cx),
            "ade::RegenerateTitle" => return self.regenerate_title(&thread, window, cx),
            "ade::ToggleThreadRead" if !thread.draft && !model::runs(thread.row.status) => self.toggle_read(ids, window, cx),
            _ => return false,
        }
        true
    }

    /// Opens the thread after or before the open one, round from end to end, and drops the selection as going anywhere
    /// does. The only listed thread has none, so that the key falls through.
    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Sidebar>) -> bool {
        let order = self.traversal(cx);
        let parent = |id: &str| self.facts.infos.get(id).map(|info| info.view.parent.clone());
        let at = self.current(cx).map(|current| model::listed_ancestor(&order, &current, parent));
        let Some(target) = model::adjacent(&order, at.as_deref(), forward).cloned() else { return false };
        self.picked.clear();
        self.open(&target, window, cx);
        true
    }

    /// The thread below `id` in the list, for a message sent with "and go to the next".
    pub fn after(&self, id: &str, cx: &App) -> Option<String> {
        let order = self.traversal(cx);
        let at = order.iter().position(|each| each == id)?;
        order.get(at + 1).cloned()
    }

    /// Opens the thread's menu at `at`: under its title, or for a right click on the title bar. False without one.
    pub fn open_menu(&mut self, id: &str, at: Point<Pixels>, title: bool, rename: Rename, window: &mut Window, cx: &mut Context<Sidebar>) -> bool {
        self.open_title_menu(id, at, title, rename, window, cx)
    }

    /// The bots over the list, with the choice between all and what is new once there is a bot.
    fn bots_head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.bots.as_ref()?;
        let seen = self.has_bots(cx).then(|| {
            let this = cx.weak_entity();
            let new = if self.facts.news > 0 { i18n::tr_with("Unread ({n})", &[("n", &self.facts.news.to_string())], cx) } else { i18n::tr("Unread", cx) };
            let chosen = usize::from(self.unread_only(cx));
            let choice = SegmentedControl::new("seen", i18n::tr("Which sessions and bots", cx), [i18n::tr("All", cx), new], chosen).idle(crate::look::look(cx).text_secondary).on_choose(
                move |chosen, window, cx| {
                    let _ = this.update(cx, |sidebar, cx| {
                        sidebar.only_new = chosen == 1;
                        sidebar.changed(window, cx);
                    });
                },
            );
            choice.into_any_element()
        });
        super::bots::panel(&self.bots_listed(cx), seen, window, cx)
    }

    /// What the footer's tools and the list's edges need to know of the page in front.
    fn bots_page(&self, cx: &App) -> bool {
        self.bots.is_some() && matches!(self.shown.read(cx).page, Some(Page::Bots(_)))
    }

    /// Words of the projects in the scope, in the scope menu's order.
    fn scoped_labels(&self) -> Vec<String> {
        let scope: BTreeSet<&String> = self.facts.prefs.project_scope.iter().collect();
        self.facts.projects.iter().filter(|project| scope.contains(&project.path)).map(|project| project.label.clone()).collect()
    }
}

fn sessions_of_bots(view: &bots::View) -> HashSet<String> {
    let listed: HashSet<&str> = view.bots.iter().filter(|bot| bot.state != ade_core::bots::BotState::Archived).map(|bot| bot.id.as_str()).collect();
    view.sessions.iter().filter(|session| listed.contains(session.bot.as_str())).map(|session| session.id.clone()).collect()
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The device's switch for the bots has no answer of the host that would say it changed.
        if crate::prefs::get(cx).show_bots != self.bots.is_some() {
            self.changed(window, cx);
        }
        let header = self.header(window, cx);
        let narrowing = self.narrowing(window, cx);
        let head = self.bots_head(window, cx);
        let notes = self.notes(window, cx);
        let border = look(cx).border;
        // The notes stand over the list, or scroll with it between the bots and the projects.
        let (above, head) = match head {
            Some(head) => (Vec::new(), Some(div().flex().flex_col().child(head).children(notes).into_any_element())),
            None => (notes, None),
        };
        let list = self.list_view(head, window, cx);
        let switches = self.switches(window, cx);
        let foot = self.foot(window, cx);
        let start_error = (!self.start_error.is_empty()).then(|| filters::message("start-error", self.start_error.clone(), cx));
        let list_of_sessions = div()
            .id("sidebar")
            .role(Role::Complementary)
            .aria_label(i18n::tr("Sessions", cx))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .border_r_1()
            .border_color(border)
            .text_color(look(cx).foreground)
            // A folder dropped beside the rows becomes a project.
            .on_drop(cx.listener(|sidebar, dropped: &ExternalPaths, window, cx| sidebar.add_folders(dropped.paths().to_vec(), window, cx)))
            .children(grain::grain(window, cx))
            .child(header)
            .children(narrowing)
            .children(above)
            .child(list)
            .children(switches)
            .child(foot)
            .children(start_error);
        elements::hook(list_of_sessions, Hook::Sidebar, cx)
    }
}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
