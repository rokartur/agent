//! The command palette, the jump to a session, quick open and the two searches in a dialog over the window (`palette*.ts*`,
//! `quick-open.ts`).

mod entries;
mod model;
mod quick_open;
mod search;
#[cfg(test)]
mod tests;
mod triage;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Duration;

use ade_core::files::Found;
use ade_core::layout::Tab;
use ade_core::sidebar::{Row, View};
use ade_host::browser::{LocalServer, browser_servers};
use ade_host::file_preview::remote_workspace;
use ade_host::files::{search_files, search_sessions, session_listing};
use ade_host::ipc::peers::start_coordinator as start;
use ade_host::sidebar::{Listing, can_mark_unread, views::ViewsState};
use ade_host::window::SessionInfo;
use ade_host::worktrees::ActionsView;
use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, Global, Role, SharedString, Subscription, Task, WeakEntity, Window, WindowId, div, px, relative};
use serde_json::json;

use self::entries::{Here, actions, entries};
use self::model::{Act, Entry, Place, RECENT, Summary, Under};
use self::search::{Search, of_session, session_id};
use crate::i18n::tr;
use crate::look::{fade, look, text};
use crate::query::{self, Held};
use crate::ui::icons::{brand, has_brand, icon};
use crate::ui::kit::command_palette::{CommandPalette, Event, Item, Line, Rows};
use crate::ui::kit::dialog::{Dialog, Handle};
use crate::ui::kit::overlay::{Initial, Reason};
use crate::ui::kit::toast_stack::{Toast, show};
use crate::ui::nav::{self, Go, OpenFile, go};
use crate::ui::navigation::is_scratch;
use crate::ui::sidebar::marks::project_mark;
use crate::ui::sidebar::prefs::{self, key};
use crate::ui::{composer, data, files};
use crate::{host, prefs as device};

/// How many of the sessions show before anything is typed.
const RECENTS: usize = 12;
/// How long typing pauses before a search runs.
const DELAY: Duration = Duration::from_millis(150);
/// How often the servers of the worktree are looked for while the palette lists them.
const SERVERS_AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Commands,
    Sessions,
    Files,
    /// The text of the files.
    Search,
    /// The text of the sessions.
    Found,
}

impl Kind {
    fn placeholder(self) -> &'static str {
        match self {
            Kind::Commands => "Search commands, projects, and threads...",
            Kind::Sessions => "Jump to a session...",
            Kind::Files => "Open a file...",
            Kind::Search => "Search the files...",
            Kind::Found => "Search the sessions...",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::Commands => "Command palette",
            Kind::Sessions => "Jump to session",
            Kind::Files => "Open a file",
            Kind::Search => "Search the files",
            Kind::Found => "Search the sessions",
        }
    }

    fn rows(self) -> Rows {
        match self {
            Kind::Commands => Rows::Actions,
            Kind::Search => Rows::Lines,
            Kind::Sessions | Kind::Files | Kind::Found => Rows::Plain,
        }
    }
}

/// The palette open in each window.
#[derive(Default)]
struct Open(HashMap<WindowId, (Rc<RefCell<Entity<Palette>>>, Handle)>);

impl Global for Open {}

fn opened(window: &Window, cx: &App) -> Option<(Entity<Palette>, Handle)> {
    let (palette, handle) = cx.try_global::<Open>()?.0.get(&window.window_handle().window_id())?;
    handle.is_open(cx).then(|| (palette.borrow().clone(), handle.clone()))
}

/// Opens it at `kind`; one that is open changes to it.
pub fn open(kind: Kind, window: &mut Window, cx: &mut App) {
    let open = opened(window, cx);
    if open.as_ref().is_some_and(|(palette, _)| palette.read(cx).kind == kind) {
        return;
    }
    let palette = cx.new(|cx| Palette::new(kind, window, cx));
    let field = palette.read(cx).list.focus_handle(cx);
    if let Some((_, handle)) = open {
        palette.update(cx, |palette, _| palette.handle = Some(handle.clone()));
        *cx.global::<Open>().0[&window.window_handle().window_id()].0.borrow_mut() = palette;
        handle.rename(kind.title(), cx);
        field.focus(window, cx);
        return;
    }
    let shown = Rc::new(RefCell::new(palette.clone()));
    let (drawn, asked) = (shown.clone(), shown.clone());
    // On its way out it is empty, as the page's is.
    let dialog = Dialog::new(move |handle, _, cx| div().when(handle.is_open(cx), |dialog| dialog.child(drawn.borrow().clone())));
    let dialog = dialog.name(kind.title()).initial_focus(Initial::This(field)).w(px(576.)).max_w(relative(0.9));
    let ask = move |reason, window: &mut Window, cx: &mut App| {
        let kind = asked.borrow().read(cx).kind;
        left(kind, reason, window, cx)
    };
    let handle = dialog.fades().on_ask(ask).open(window, cx);
    palette.update(cx, |palette, _| palette.handle = Some(handle.clone()));
    if !cx.has_global::<Open>() {
        cx.on_window_closed(|cx, closed| drop(cx.global_mut::<Open>().0.remove(&closed))).detach();
    }
    cx.default_global::<Open>().0.insert(window.window_handle().window_id(), (shown, handle));
}

/// Escape in a conversation gives the keyboard back to its composer, wherever it was before.
fn left(kind: Kind, reason: Reason, window: &mut Window, cx: &mut App) -> bool {
    if reason == Reason::Escape && matches!(kind, Kind::Commands | Kind::Sessions) {
        let shown = nav::shown(window, cx);
        let shown = shown.read(cx);
        if shown.page.is_none() && shown.modal.is_none() && shown.front.iter().any(|key| key == "chat") {
            go(Go::Tab(Tab::Chat), window, cx);
        }
    }
    true
}

pub fn close(window: &mut Window, cx: &mut App) {
    if let Some((_, handle)) = opened(window, cx) {
        handle.close(window, cx);
    }
}

/// The kind of the palette that is open in the window.
pub fn shown(window: &Window, cx: &App) -> Option<Kind> {
    opened(window, cx).map(|(palette, _)| palette.read(cx).kind)
}

/// Chooses the entry at `index` of the open palette, as the keys of its first nine do.
pub fn pick(index: usize, window: &mut Window, cx: &mut App) {
    if let Some((palette, _)) = opened(window, cx) {
        let list = palette.read(cx).list.clone();
        list.update(cx, |list, cx| list.pick(index, window, cx));
    }
}

/// What the jump to a session narrows its rows by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Status,
    Agent,
    Project,
}

impl Field {
    const ALL: [Field; 3] = [Field::Status, Field::Agent, Field::Project];

    fn name(self) -> &'static str {
        match self {
            Field::Status => "status",
            Field::Agent => "agent",
            Field::Project => "project",
        }
    }

    /// What a row has here, and its name.
    fn of(self, row: &Row) -> (String, String) {
        match self {
            Field::Status => (row.status.label().into(), row.status.label().into()),
            Field::Agent => (row.agent.clone(), row.agent.clone()),
            Field::Project => (row.project.clone(), row.project_label.clone()),
        }
    }
}

/// The value each field is narrowed to, with its name.
type Filters = BTreeMap<Field, (String, String)>;

/// The chips of a field by their names; none while all rows have the same value.
fn chips<'a>(field: Field, rows: impl Iterator<Item = &'a Row>, filters: &Filters) -> Vec<(String, String)> {
    let mut options: BTreeMap<String, String> = rows.map(|row| field.of(row)).collect();
    let chosen = filters.get(&field);
    options.extend(chosen.cloned());
    if chosen.is_none() && options.len() < 2 {
        return Vec::new();
    }
    let mut options: Vec<_> = options.into_iter().collect();
    options.sort_by_key(|(_, name)| name.to_lowercase());
    options
}

fn passes(row: Option<&Row>, filters: &Filters) -> bool {
    filters.iter().all(|(field, (value, _))| row.is_some_and(|row| field.of(row).0 == *value))
}

/// What the host answers for the commands.
struct Asked {
    projects: Held<Vec<ade_host::projects::ProjectEntry>>,
    views: Held<ViewsState>,
    actions: Option<Held<ActionsView>>,
    can_mark: Option<Held<bool>>,
    servers: Option<Held<Vec<LocalServer>>>,
    ports: Option<Held<files::Ports>>,
}

struct Palette {
    kind: Kind,
    list: Entity<CommandPalette>,
    handle: Option<Handle>,
    /// What `list` shows now, by the ids of its items.
    entries: Vec<Entry>,
    /// The entry whose own list shows.
    parent: Option<String>,
    query: SharedString,
    /// The session in the chat as it opened.
    chat: Option<SessionInfo>,
    sessions: Held<Vec<SessionInfo>>,
    /// Every session's row, for its status and the name of its project.
    listing: Held<Listing>,
    filters: Filters,
    asked: Option<Asked>,
    files: Option<Held<Vec<String>>>,
    found: Vec<Item>,
    search: Entity<Search>,
    typing: Option<Task<()>>,
    _again: Option<Task<()>>,
    _list: Subscription,
    _changes: Vec<Subscription>,
}

/// Asks again for an answer kept from an earlier look.
fn again<T: Send + 'static>(held: Held<T>, cx: &mut App) -> Held<T> {
    if !held.read(cx).loading {
        held.update(cx, |held, cx| held.refetch(cx));
    }
    held
}

fn list_of(kind: Kind, placeholder: SharedString, nested: bool, palette: WeakEntity<Palette>, window: &mut Window, cx: &mut App) -> Entity<CommandPalette> {
    cx.new(|cx| {
        let list = CommandPalette::new(kind.rows(), placeholder, window, cx);
        match kind {
            Kind::Sessions => list.under(move |window, cx| palette.upgrade().map_or_else(|| div().into_any_element(), |palette| filter_chips(&palette, window, cx))),
            Kind::Commands => {
                let list = list.none(tr("No matching commands, projects, or threads.", cx));
                if nested { list.nested() } else { list }
            }
            _ => list,
        }
    })
}

impl Palette {
    fn new(kind: Kind, window: &mut Window, cx: &mut Context<Palette>) -> Palette {
        let list = list_of(kind, kind.placeholder().into(), false, cx.weak_entity(), window, cx);
        let heard = cx.subscribe_in(&list, window, Palette::heard);
        let sessions = data::sessions(cx);
        let front = nav::shown(window, cx).read(cx).session.clone();
        let chat = front.and_then(|id| sessions.data(cx)?.iter().find(|session| session.id == id).cloned());
        let listing = data::sidebar(View::default(), cx);
        let search = cx.new(|_| Search::new());
        let mut changes = vec![
            cx.observe_in(&*sessions, window, |this, _, window, cx| this.fill(window, cx)),
            cx.observe_in(&*listing, window, |this, _, window, cx| this.fill(window, cx)),
            cx.observe_in(&search, window, |this, _, window, cx| this.fill(window, cx)),
        ];
        let (mut asked, mut files, mut every) = (None, None, None);
        if kind == Kind::Commands {
            let ask = Asked::new(chat.as_ref(), window, cx);
            changes.push(cx.observe_in(&*ask.projects, window, |this, _, window, cx| this.fill(window, cx)));
            changes.push(cx.observe_in(&*ask.views, window, |this, _, window, cx| this.fill(window, cx)));
            changes.extend(ask.actions.as_ref().map(|held| cx.observe_in(&**held, window, |this, _, window, cx| this.fill(window, cx))));
            changes.extend(ask.can_mark.as_ref().map(|held| cx.observe_in(&**held, window, |this, _, window, cx| this.fill(window, cx))));
            changes.extend(ask.servers.as_ref().map(|held| cx.observe_in(&**held, window, |this, _, window, cx| this.fill(window, cx))));
            changes.extend(ask.ports.as_ref().map(|held| cx.observe_in(&**held, window, |this, _, window, cx| this.fill(window, cx))));
            every = ask.servers.clone().map(|servers| {
                cx.spawn(async move |_, cx| {
                    loop {
                        cx.background_executor().timer(SERVERS_AGAIN).await;
                        cx.update(|cx| drop(again(servers.clone(), cx)));
                    }
                })
            });
            asked = Some(ask);
        }
        if let Some(chat) = chat.as_ref().filter(|_| kind == Kind::Files) {
            let held = again(paths(chat, cx), cx);
            changes.push(cx.observe_in(&*held, window, |this, _, window, cx| this.fill(window, cx)));
            files = Some(held);
        }
        let mut palette = Palette {
            kind,
            list,
            handle: None,
            entries: Vec::new(),
            parent: None,
            query: SharedString::default(),
            chat,
            sessions,
            listing,
            filters: Filters::new(),
            asked,
            files,
            found: Vec::new(),
            search,
            typing: None,
            _again: every,
            _list: heard,
            _changes: changes,
        };
        palette.fill(window, cx);
        palette
    }

    fn rows<'a>(&self, cx: &'a App) -> HashMap<&'a str, &'a Row> {
        let listing = self.listing.data(cx);
        listing.into_iter().flat_map(|listing| &listing.groups).flat_map(|group| &group.rows).map(|row| (row.id.as_str(), row)).collect()
    }

    /// The items as they are now.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = match self.kind {
            Kind::Commands => {
                let mut all = self.commands(window, cx);
                if let Some(parent) = &self.parent {
                    let menu = all.iter().find(|entry| entry.id == *parent);
                    // What it stood for went away, such as a project that was removed.
                    all = menu.map(Entry::children).unwrap_or_default();
                } else if self.query.trim().is_empty() {
                    all = self.first(all, cx);
                } else {
                    all.extend(self.sessions_found(cx));
                }
                let warning = (self.parent.is_none() && self.search.read(cx).failed()).then(|| "Some sessions could not be searched.".into());
                self.list.update(cx, |list, cx| list.set_warning(warning, cx));
                let items = all.iter().map(item).collect();
                self.entries = all;
                items
            }
            Kind::Sessions => {
                let rows = self.rows(cx);
                let sessions = self.sessions.data(cx).map(|sessions| sessions.as_slice()).unwrap_or_default();
                let shown = sessions.iter().filter(|session| passes(rows.get(session.id.as_str()).copied(), &self.filters));
                let items = shown.map(|session| {
                    let row = rows.get(session.id.as_str());
                    let line = row.map_or_else(|| session.folder.clone(), |row| format!("{} · {} / {}", row.status.label(), row.project_label, row.agent));
                    Item::new(session.id.clone(), session.title.clone()).description(Some(line)).keywords([session.folder.clone()])
                });
                items.collect()
            }
            Kind::Files => {
                // The files of a folder that could not be read again are not offered.
                let paths = self.files.as_ref().filter(|held| held.error(cx).is_none()).and_then(|held| held.data(cx));
                let found = paths.map(|paths| quick_open::files(paths, &self.query)).unwrap_or_default();
                found
                    .into_iter()
                    .map(|path| {
                        let (name, folder) = quick_open::split(path);
                        // They answer the query already, in their own order.
                        Item::new(path.to_string(), name.to_string()).description(folder.map(str::to_string)).pinned()
                    })
                    .collect()
            }
            Kind::Search | Kind::Found => self.found.clone(),
        };
        self.list.update(cx, |list, cx| list.set_items(items, cx));
    }

    /// What shows before anything is typed: what can be done, then the sessions that were at work last.
    fn first(&self, all: Vec<Entry>, cx: &App) -> Vec<Entry> {
        let projects = self.asked.as_ref().and_then(|asked| asked.projects.data(cx)).cloned();
        let here = Here { chat: self.chat.as_ref(), projects: projects.as_deref().map(Vec::as_slice).unwrap_or_default(), ..Here::default() };
        let mut first = actions(&here, &all, cx);
        let sessions = self.sessions.data(cx).into_iter().flat_map(|sessions| sessions.iter()).filter(|session| !session.pristine).filter_map(Summary::of);
        first.extend(sessions.take(RECENTS).map(|session| of_session(&session, RECENT)));
        self.placed(first, cx)
    }

    /// The entries with where the session of each is and how long ago it was at work.
    fn placed(&self, entries: Vec<Entry>, cx: &App) -> Vec<Entry> {
        let rows = self.rows(cx);
        let marks = self.asked.as_ref().and_then(|asked| asked.views.data(cx)).map(|views| prefs::Prefs::read(&views.prefs).project_icons).unwrap_or_default();
        let chat = self.chat.as_ref().map(|chat| chat.id.as_str());
        let sessions = self.sessions.data(cx).cloned();
        let by_id: HashMap<String, &SessionInfo> = sessions.iter().flat_map(|sessions| sessions.iter()).map(|session| (session_id(&session.id), session)).collect();
        let place = |entry: Entry| {
            let Some(session) = by_id.get(&entry.id) else { return entry };
            let row = rows.get(session.id.as_str());
            let time = row.map(|row| row.ago.clone().into());
            if entry.under == Some(Under::Said) {
                return Entry { time, ..entry };
            }
            let place = Place {
                project: row.map_or_else(|| session.folder.clone(), |row| row.project_label.clone()),
                mark: marks.get(&session.project).cloned(),
                scratch: is_scratch(&session.project),
                host: session.remote_host.clone().unwrap_or_else(|| tr("Local", cx).to_string()),
                branch: session.branch.clone().unwrap_or_default(),
                worktree: session.remote_host.is_none() && session.cwd != session.project,
                agent: row.map(|row| row.agent.clone()).unwrap_or_default(),
                current: chat == Some(session.id.as_str()),
            };
            Entry { time, under: Some(Under::Place(Rc::new(place))), ..entry }
        };
        entries.into_iter().map(place).collect()
    }

    fn commands(&self, window: &mut Window, cx: &mut App) -> Vec<Entry> {
        let Some(asked) = &self.asked else { return Vec::new() };
        let own = self.chat.as_ref().map(|chat| chat.id.as_str());
        let popped = own.is_some_and(|id| nav::shown(window, cx).read(cx).popped_out.contains_key(id));
        let views = asked.views.data(cx).cloned();
        let ports = asked.ports.as_ref().and_then(|held| held.data(cx)).cloned();
        let (projects, actions, servers) =
            (asked.projects.data(cx).cloned(), asked.actions.as_ref().and_then(|held| held.data(cx)).cloned(), asked.servers.as_ref().and_then(|held| held.data(cx)).cloned());
        let here = Here {
            chat: self.chat.as_ref(),
            projects: projects.as_deref().map(Vec::as_slice).unwrap_or_default(),
            actions: actions.as_deref().map(|view| view.actions.as_slice()).unwrap_or_default(),
            servers: servers.as_deref().map(Vec::as_slice).unwrap_or_default(),
            ports: ports.as_deref(),
            no_ports: asked.ports.as_ref().is_some_and(|held| held.error(cx).is_some()),
            boring: views.as_ref().map(|views| prefs::Prefs::read(&views.prefs).boring),
            unread: views.as_ref().is_some_and(|views| views.sessions.iter().any(|view| Some(view.id.as_str()) == own && view.unread)),
            can_mark: asked.can_mark.as_ref().is_some_and(|held| held.error(cx).is_none() && held.data(cx).is_some_and(|can| **can)),
            restarts: own.is_some_and(|id| composer::restarts(id, window, cx)),
            pop_out: popped.then_some("Return to main window").or_else(|| (own.is_some() && device::get(cx).thread_popout_windows_enabled).then_some("Pop out into window")),
        };
        entries(&here, cx)
    }

    fn sessions_found(&self, cx: &App) -> Vec<Entry> {
        let rows = self.rows(cx);
        let sessions: Vec<Summary> = self.sessions.data(cx).into_iter().flat_map(|sessions| sessions.iter()).filter_map(Summary::of).collect();
        let project = |session: &Summary| rows.get(session.id.as_str()).map_or_else(|| session.folder.clone(), |row| row.project_label.clone());
        self.placed(self.search.read(cx).entries(&sessions, project), cx)
    }

    fn heard(&mut self, _: &Entity<CommandPalette>, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Query(query) => self.typed(query.clone(), window, cx),
            Event::Choose(id) => self.choose(id.clone(), window, cx),
            Event::Back => self.turn_to(None, window, cx),
            Event::Close => {
                let kind = self.kind;
                self.leave(window, cx);
                left(kind, Reason::Escape, window, cx);
            }
        }
    }

    fn typed(&mut self, query: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.query = query.clone();
        match self.kind {
            Kind::Commands if self.parent.is_none() => {
                self.search.update(cx, |search, cx| search.look_for(&query, cx));
                self.fill(window, cx);
            }
            Kind::Files => self.fill(window, cx),
            Kind::Search | Kind::Found => {
                // A slower search for an older query ends with its task.
                self.typing = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(DELAY).await;
                    let Ok(hits) = this.update_in(cx, |this, _, cx| this.look_up(query.trim().to_string(), cx)) else { return };
                    let found = hits.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.found = found;
                        this.fill(window, cx);
                    });
                }));
            }
            _ => {}
        }
    }

    /// The lines of the files, or the sessions, that hold `query`. The line is the description, so the palette's own filter
    /// keeps the row.
    fn look_up(&self, query: String, cx: &mut App) -> Task<Vec<Item>> {
        if query.is_empty() {
            return Task::ready(Vec::new());
        }
        if self.kind == Kind::Found {
            let sessions = self.sessions.data(cx).cloned();
            let hits = host::call(move |app| async move { search_sessions(app.state(), query).await }, cx);
            return cx.spawn(async move |_| {
                let lines: HashMap<String, String> = hits.await.unwrap_or_default().into_iter().map(|hit| (hit.id, hit.line)).collect();
                // The newest first, as the jump to a session lists them.
                let found = sessions
                    .iter()
                    .flat_map(|sessions| sessions.iter())
                    .filter_map(|session| Some(Item::new(session.id.clone(), session.title.clone()).description(Some(lines.get(&session.id)?.clone()))));
                found.collect()
            });
        }
        let Some(chat) = self.chat.as_ref().map(|chat| chat.id.clone()) else { return Task::ready(Vec::new()) };
        let hits = host::call(move |app| async move { search_files(app.state(), chat, query).await }, cx);
        cx.spawn(async move |_| {
            let line = |hit: Found| Item::new(format!("{}\0{}", hit.path, hit.line), format!("{}:{}", hit.path, hit.line)).description(Some(hit.text));
            hits.await.unwrap_or_default().into_iter().map(line).collect()
        })
    }

    /// Shows the list of the entry `parent` in the place of the first one, or that one again.
    fn turn_to(&mut self, parent: Option<Entry>, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = parent.as_ref().map_or_else(|| self.kind.placeholder().into(), |entry| entry.label.clone());
        self.list = list_of(self.kind, placeholder, parent.is_some(), cx.weak_entity(), window, cx);
        self._list = cx.subscribe_in(&self.list, window, Palette::heard);
        self.parent = parent.map(|entry| entry.id);
        self.query = SharedString::default();
        self.search.update(cx, |search, cx| search.look_for("", cx));
        self.fill(window, cx);
        self.list.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.handle {
            handle.close(window, cx);
        }
    }

    fn choose(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.entries.iter().find(|entry| *entry.id == *id).cloned();
        if let Some(entry @ Entry { act: Act::List(_), .. }) = entry {
            return self.turn_to(Some(entry), window, cx);
        }
        self.leave(window, cx);
        let owner = self.chat.as_ref().map(|chat| chat.id.clone());
        let file = |path: &str, line| owner.map(|owner| Go::File { owner, file: OpenFile { path: path.into(), line, ..OpenFile::default() } });
        let to = match self.kind {
            Kind::Commands => match entry.map(|entry| entry.act) {
                Some(Act::Command(command)) => Some(Go::Command(command)),
                Some(Act::Do(act)) => {
                    // The dialog has given the keyboard back by then, so what opens next takes it from there.
                    window.defer(cx, move |window, cx| act(window, cx));
                    None
                }
                _ => None,
            },
            Kind::Sessions | Kind::Found => Some(Go::Session(id.to_string())),
            Kind::Files => file(&id, None),
            Kind::Search => id.split_once('\0').and_then(|(path, line)| file(path, line.parse().ok())),
        };
        if let Some(to) = to {
            go(to, window, cx);
        }
    }

    fn narrow(&mut self, field: Field, value: (String, String), window: &mut Window, cx: &mut Context<Self>) {
        if self.filters.get(&field).is_some_and(|chosen| chosen.0 == value.0) {
            self.filters.remove(&field);
        } else {
            self.filters.insert(field, value);
        }
        self.fill(window, cx);
        self.list.update(cx, |list, cx| list.restart(window, cx));
    }
}

impl Asked {
    fn new(chat: Option<&SessionInfo>, window: &mut Window, cx: &mut App) -> Asked {
        let views = data::views(cx);
        let own = chat.map(|chat| chat.id.clone());
        // A title is no proof of a finished turn, so the host says whether there is anything to mark. It is asked of an
        // unread one too: the views may still be from before it was read.
        let can_mark = own.clone().map(|id| {
            let key = format!("{}/can-mark-unread/{id}", data::VIEWS);
            let held = query::blocking(key, move |app: ade_host::shell::AppHandle| Ok(can_mark_unread(app.state(), app.state(), id.clone())), cx);
            again(held, cx)
        });
        let servers = Here::local(chat).map(|chat| {
            let id = chat.id.clone();
            let ask = move |app: ade_host::shell::AppHandle| {
                let id = id.clone();
                async move { browser_servers(app.state(), id).await }
            };
            again(query::query(format!("palette-servers/{}", chat.id), ask, cx), cx)
        });
        Asked {
            projects: again(data::projects(cx), cx),
            actions: chat.filter(|chat| data::is_local_project(chat)).map(|chat| data::actions(&chat.project, cx)),
            ports: Here::remote(chat).and(own).map(|id| again(files::forwarded(&id, window, cx), cx)),
            views,
            can_mark,
            servers,
        }
    }
}

/// The files of the session's folder, here or on its own computer.
fn paths(chat: &SessionInfo, cx: &mut App) -> Held<Vec<String>> {
    let (id, remote) = (chat.id.clone(), chat.remote_host.is_some() || chat.remote_cwd.is_some());
    let ask = move |app: ade_host::shell::AppHandle| {
        let id = id.clone();
        async move { if remote { remote_workspace(app, id).await.map(|there| there.paths) } else { session_listing(app.state(), id).await.map(|here| here.paths) } }
    };
    query::query(format!("palette-files/{}", chat.id), ask, cx)
}

fn item(entry: &Entry) -> Item {
    let item = Item::new(entry.id.clone(), entry.label.clone())
        .group(entry.group.clone())
        .description(entry.description.clone())
        .keywords(entry.keywords.iter().cloned())
        .shortcut(entry.shortcut.clone())
        .reason(entry.reason.clone())
        .icon(Some(entry.icon))
        .line(entry.under.clone().and_then(|under| line_of(under, entry.description.clone())))
        .time(entry.time.clone());
    if matches!(entry.act, Act::List(_)) { item.opens() } else { item }
}

/// The line under a session's name.
fn line_of(under: Under, said: Option<String>) -> Option<Line> {
    let place = match under {
        Under::Place(place) => place,
        Under::Said => {
            let said = SharedString::from(said?);
            return Some(Rc::new(move |_, cx| {
                let muted = fade(look(cx).text_muted, 0.8);
                text(div(), 400, 12., 16.).min_w_0().truncate().text_color(muted).child(said.clone()).into_any_element()
            }));
        }
    };
    Some(Rc::new(move |_, cx| place_line(&place, cx)))
}

/// The project, the computer, the branch and the agent of a session, parted by dots.
fn place_line(place: &Place, cx: &App) -> AnyElement {
    let muted = fade(look(cx).text_muted, 0.8);
    let word = |word: &str| div().min_w_0().truncate().child(SharedString::from(word.to_string())).into_any_element();
    let mut parts: Vec<Vec<AnyElement>> = Vec::new();
    if !place.project.is_empty() {
        // The mark of 16 px, as small as the letters beside it.
        let mark = div().flex().flex_none().size(px(12.)).overflow_hidden().child(project_mark(&place.project, place.mark.as_deref(), place.scratch, cx).size(px(12.)));
        parts.push(vec![mark.into_any_element(), word(&place.project)]);
    }
    if !place.host.is_empty() {
        parts.push(vec![word(&place.host)]);
    }
    if !place.branch.is_empty() {
        let glyph = icon(if place.worktree { "folder-tree" } else { "folder" }, 12.);
        parts.push(vec![glyph.into_any_element(), word(&place.branch)]);
    }
    if !place.agent.is_empty() {
        let mark = brand(if has_brand(&place.agent) { &place.agent } else { "agent" }, 12.);
        parts.push(vec![div().id("agent").role(Role::Image).aria_label(place.agent.clone()).flex().flex_none().child(mark).into_any_element()]);
    }
    if place.current {
        parts.push(vec![word(&tr("Current thread", cx))]);
    }
    let dot = || div().flex_none().opacity(0.7).child("·").into_any_element();
    let pieces = parts.into_iter().enumerate().flat_map(|(at, part)| (at > 0).then(dot).into_iter().chain(part));
    text(div(), 400, 12., 16.).flex().items_center().gap(px(4.)).min_w_0().text_color(muted).children(pieces.collect::<Vec<_>>()).into_any_element()
}

/// A chip: its words, whether it is pressed and what a click on it does.
pub type Chip = (SharedString, bool, Box<dyn Fn(&mut Window, &mut App)>);

/// The chips of one field in a line that wraps.
pub fn chip_line(field: &'static str, chips: Vec<Chip>, cx: &App) -> AnyElement {
    let look = look(cx);
    let (muted, strong, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
    let chips = chips.into_iter().enumerate().map(|(at, (label, pressed, press))| {
        text(base::Button::new((field, at)), 400, 12., 16.)
            .aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
            .rounded(px(4.))
            .px(px(8.))
            .py(px(4.))
            .text_color(if pressed { strong } else { secondary })
            .when(pressed, |chip| chip.bg(muted))
            .on_click(move |_, window, cx| press(window, cx))
            .child(label)
    });
    div().id(field).role(Role::Group).aria_label(format!("Filter by {field}")).flex().flex_wrap().gap(px(4.)).px(px(12.)).py(px(4.)).children(chips).into_any_element()
}

fn filter_chips(palette: &Entity<Palette>, _: &mut Window, cx: &mut App) -> AnyElement {
    let this = palette.read(cx);
    let rows = this.rows(cx);
    let lines = Field::ALL.map(|field| {
        let chosen = this.filters.get(&field).map(|(value, _)| value);
        let chips = chips(field, rows.values().copied(), &this.filters).into_iter().map(|(value, name)| {
            let (palette, pressed, label) = (palette.downgrade(), chosen == Some(&value), SharedString::from(name.clone()));
            let press = move |window: &mut Window, cx: &mut App| {
                let _ = palette.update(cx, |palette, cx| palette.narrow(field, (value.clone(), name.clone()), window, cx));
            };
            (label, pressed, Box::new(press) as Box<dyn Fn(&mut Window, &mut App)>)
        });
        (field.name(), chips.collect::<Vec<Chip>>())
    });
    div().children(lines.into_iter().filter(|(_, chips)| !chips.is_empty()).map(|(field, chips)| chip_line(field, chips, cx))).into_any_element()
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.list.clone()
    }
}

/// Starts a session that coordinates others beside `source`, and shows it unless the user went elsewhere meanwhile.
fn start_coordinator(source: String, window: &mut Window, cx: &mut App) {
    let of = source.clone();
    let started = host::blocking(move |app| start(app.state(), of), cx);
    window
        .spawn(cx, async move |cx| {
            let started = started.await;
            let _ = cx.update(|window, cx| match started {
                Ok(id) => {
                    if nav::shown(window, cx).read(cx).session.as_ref() == Some(&source) {
                        go(Go::Session(id), window, cx);
                    }
                    query::invalidate(data::SIDEBAR, cx);
                    query::invalidate(data::SESSIONS, cx);
                }
                Err(error) => drop(show(Toast::error(tr("Could not start coordinator", cx)).description(error), window, cx)),
            });
        })
        .detach();
}

fn set_boring(boring: bool, window: &mut Window, cx: &mut App) {
    let saved = prefs::set_all([(key::BORING, json!(boring))], cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = saved.await {
                let _ = cx.update(|window, cx| show(Toast::error(tr("Could not save sidebar settings", cx)).description(error), window, cx));
            }
        })
        .detach();
}
