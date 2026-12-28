//! Add project (`add-project.tsx`): a palette with New project, Local folder, Git URL and the hosts, the folder browser
//! with matching, Tab completion and the system's chooser, and clones that run on after it closes.

use std::rc::Rc;
use std::time::Duration;

use ade_core::store::Store;
use ade_host::environments::Distro;
use ade_host::forge::{ForgeConfirm, ForgeGitAction, ForgeOutcome, ForgeScope, ForgeSettings, Provider};
use ade_host::project_sources::{self as host_sources, BrowseEntry, GithubStatus, Listing, SourcesInfo};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base;
use gpui_kit::component::input as kit;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Focusable as _, Keystroke, MouseButton, Role, ScrollHandle, SharedString, Subscription, Window, div, point, px};

use super::raw::{self, Text};
use super::sources::{
    BrowsePath, Folders, Readiness, Source, SourceItem, browse_path, clone_destination, clone_path, ends_in_separator, enter_folder, entered_destination, file_manager, filter_folders,
    filter_pinned_folders, filter_sources, host_clone_url, host_name, incomplete_owner, initial_query, is_explicit_relative, is_unrepresentable, is_unsupported_windows, is_windows, move_highlight,
    new_project_folder, pasted_clone_url, picked_destination, publish_hosts, resolve_pasted, resolve_path, sort_folders, source_items, tab_completion, wsl_root,
};
use super::toasts;
use crate::host;
use crate::look::elements::Asks;
use crate::look::{fade, look, page_width, shadow, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Initial};
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::toast_stack::{Toast, show};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::nav::{Go, go, shown};
use crate::ui::navigation::is_scratch;

const ROW: f32 = 32.;
const TALL_ROW: f32 = 48.;
const LIST_PADDING: f32 = 8.;
const GROUP_LABEL: f32 = 28.;
/// Rows drawn above and below the ones in view.
const OVERSCAN: usize = 8;
/// Under this width the palette goes higher and says less.
const NARROW: f32 = 640.;

/// Opens the palette over the window.
pub fn open(window: &mut Window, cx: &mut App) {
    let chat = shown(window, cx).read(cx).session.clone();
    let cwd = chat.and_then(|id| data::session(&id, cx)).map(|session| session.project).filter(|project| !is_scratch(project));
    let palette = cx.new(|cx| Palette::new(cwd, window, cx));
    let (view, asked, field) = (palette.clone(), palette.clone(), palette.read(cx).text.state.focus_handle(cx));
    let height = f32::from(window.viewport_size().height);
    let narrow = page_width(window, cx) < NARROW;
    let (top, highest) = place(height, narrow);
    let (font, width) = (look(cx).sans.clone(), px(576.));
    let handle = Dialog::new(move |_, _, _| view.clone())
        .name("Add project")
        .initial_focus(Initial::This(field))
        .on_ask(move |reason, window, cx| {
            if reason != Reason::Escape {
                return true;
            }
            asked.update(cx, |palette, cx| palette.back(window, cx));
            false
        })
        .self_start()
        .mt(px(top))
        .flex()
        .flex_col()
        .w(width)
        .max_h(px(highest))
        .overflow_hidden()
        .rounded(px(16.))
        .shadow(vec![shadow(0.65, 24., 64., -24.)])
        .font(font)
        .open(window, cx);
    palette.update(cx, |palette, _| palette.handle = Some(handle));
}

/// How far down the palette stands, and how high it gets, in a window `height` high.
fn place(height: f32, narrow: bool) -> (f32, f32) {
    if narrow {
        let top = (0.04 * height).max(16.);
        return (top, height - 2. * top);
    }
    let top = (0.25 * height).min(0.9 * height - 420.).max(0.1 * height);
    (top, (0.9 * height - top).min(420.))
}

/// The page of the palette: the list of sources, or what one of them asks for.
#[derive(Clone, Debug, PartialEq)]
enum Flow {
    Sources,
    Folder,
    New,
    Repository(Source),
    Confirm(Remote),
}

/// The repository a clone brings in, before its folder is chosen.
#[derive(Clone, Debug, PartialEq)]
struct Remote {
    source: Source,
    url: String,
    /// `owner/name` from the GitHub lookup.
    repository: Option<String>,
    /// What the summary shows: the repository's name or the typed URL.
    title: String,
    folder: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Source(SourceItem),
    /// "Add existing project", under a new one.
    Existing,
    Up,
    Folder(BrowseEntry),
}

impl Row {
    fn key(&self) -> String {
        match self {
            Row::Source(item) => format!("source:{}", item.source.id()),
            Row::Existing => "new-project:existing".into(),
            Row::Up => "browse:up".into(),
            Row::Folder(entry) => format!("browse:{}", entry.full_path),
        }
    }

    fn is_off(&self) -> bool {
        matches!(self, Row::Source(SourceItem { setup: Some(_), .. }))
    }

    fn height(&self) -> f32 {
        if self.is_off() { TALL_ROW } else { ROW }
    }
}

/// What the palette waits for; one at a time, so a second Enter cannot add twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Adding,
    Creating,
    Cloning,
}

/// The folder that loads before the palette moves into it.
struct Moving {
    row: Option<String>,
    query: String,
    /// From the list of sources, whose query comes back with the way back.
    enters: bool,
    _loaded: Subscription,
}

struct Palette {
    handle: Option<Handle>,
    /// The folder of the project in front, which `./` and `../` paths are under.
    cwd: Option<String>,
    flow: Flow,
    text: Text,
    /// What the field held before its last edit, to tell what was pasted.
    query: SharedString,
    parent_query: SharedString,
    highlight: Option<String>,
    /// Nothing is highlighted because a page opened or a letter was typed: the first arrow goes to the first row.
    cleared: bool,
    moving: Option<Moving>,
    listing: Option<(String, Held<Listing>, Subscription)>,
    lookup: usize,
    looking_up: bool,
    picking: bool,
    busy: Option<Busy>,
    info: Held<SourcesInfo>,
    hosts: Held<ForgeSettings>,
    github: Held<GithubStatus>,
    distros: Option<(Held<Vec<Distro>>, Subscription)>,
    publish: Option<Provider>,
    scroll: ScrollHandle,
    /// The key that is down: a held one repeats, and only a fresh press steps back.
    down: Option<String>,
    _watching: [Subscription; 4],
}

/// What the typed path says of the folder it names.
struct Browsing {
    path: BrowsePath,
    /// A relative path with no project to be under.
    needs_project: bool,
    listing: Option<Rc<Listing>>,
    pending: bool,
    error: Option<SharedString>,
    folders: Folders,
}

impl Browsing {
    fn can_submit(&self) -> bool {
        self.path.browsing && !self.needs_project
    }
}

fn error_text(error: &str, fallback: &str) -> String {
    if error.trim().is_empty() { fallback.into() } else { error.into() }
}

fn fail(title: &'static str, description: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    show(Toast::error(title).description(description), window, cx);
}

const WINDOWS_PATHS: &str = "Windows-style paths are only supported on Windows.";
const NEEDS_PROJECT: &str = "Relative paths require an active project.";
const PICKED_WHITESPACE: &str = "This folder's name ends in whitespace, which project paths cannot keep. Rename the folder, then choose it again.";

impl Palette {
    fn new(cwd: Option<String>, window: &mut Window, cx: &mut Context<Palette>) -> Palette {
        let info = query::blocking("project-sources-info", |app| Ok(host_sources::project_sources_info(app.state())), cx).fresh_for(query::ALWAYS, cx);
        let hosts = query::blocking("forge-settings", |app| ade_host::forge::forge_settings(app.state()), cx);
        let github = query::query("project-github-status", |_| host_sources::project_github_status(), cx).fresh_for(Duration::from_secs(60), cx);
        let (this, of) = (cx.weak_entity(), window.window_handle());
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != of {
                return;
            }
            let keys = event.keystroke.clone();
            if this.update(cx, |palette, cx| palette.key(&keys, window, cx)).unwrap_or_default() {
                cx.stop_propagation();
            }
        });
        let _watching = [query::watch(&info, cx), query::watch(&hosts, cx), query::watch(&github, cx), intercept];
        let text = Text::new("", "", window, cx, |palette: &mut Palette, event, value, window, cx| {
            if matches!(event, InputEvent::Change) {
                palette.typed(value, window, cx);
            }
        });
        Palette {
            handle: None,
            cwd,
            flow: Flow::Sources,
            text,
            query: SharedString::default(),
            parent_query: SharedString::default(),
            highlight: None,
            cleared: true,
            moving: None,
            listing: None,
            lookup: 0,
            looking_up: false,
            picking: false,
            busy: None,
            info,
            hosts,
            github,
            distros: None,
            publish: None,
            scroll: ScrollHandle::new(),
            down: None,
            _watching,
        }
    }

    fn platform(&self, cx: &App) -> String {
        self.info.data(cx).map(|info| info.platform.clone()).unwrap_or_default()
    }

    /// Where the folder browser starts.
    fn start(&self, cx: &App) -> String {
        initial_query(self.info.data(cx).and_then(|info| info.add_project_base_directory.as_deref()))
    }

    fn is_path_flow(&self) -> bool {
        matches!(self.flow, Flow::Folder | Flow::Confirm(_))
    }

    /// The clone's own folder, which stands at the end of the typed path.
    fn pinned(&self) -> &str {
        if let Flow::Confirm(remote) = &self.flow { &remote.folder } else { "" }
    }

    fn needs_project(&self, query: &str) -> bool {
        is_explicit_relative(query.trim()) && self.cwd.is_none()
    }

    fn list(&self, directory: &str, cx: &mut App) -> Held<Listing> {
        let (of, cwd) = (directory.to_string(), self.cwd.clone());
        let key = format!("project-browse/{}/{directory}", self.cwd.as_deref().unwrap_or_default());
        let held = query::query(key, move |_| host_sources::project_browse(of.clone(), cwd.clone()), cx).fresh_for(Duration::from_secs(2), cx);
        // A folder read before may have changed since: the old list stays until the new one is there.
        if !held.read(cx).loading {
            held.update(cx, |query, cx| query.refetch(cx));
        }
        held
    }

    /// Follows the folder the typed path is in.
    fn follow(&mut self, cx: &mut Context<Palette>) {
        let platform = self.platform(cx);
        let path = if self.is_path_flow() { browse_path(&self.query, &platform) } else { BrowsePath::default() };
        if !path.browsing || path.directory.is_empty() || self.needs_project(&self.query) {
            self.listing = None;
        } else if self.listing.as_ref().is_none_or(|(directory, ..)| *directory != path.directory) {
            let held = self.list(&path.directory, cx);
            let watching = query::watch(&held, cx);
            self.listing = Some((path.directory, held, watching));
        }
    }

    fn browsing(&self, cx: &App) -> Browsing {
        let platform = self.platform(cx);
        let path = if self.is_path_flow() { browse_path(&self.query, &platform) } else { BrowsePath::default() };
        let held = self.listing.as_ref().map(|(_, held, _)| held);
        let (data, error) = (held.and_then(|held| held.data(cx)), held.and_then(|held| held.error(cx)));
        let listing = data.filter(|listing| !listing.missing).cloned();
        let mut entries = listing.as_ref().map(|listing| listing.entries.clone()).unwrap_or_default();
        sort_folders(&mut entries);
        let folders = match self.pinned() {
            "" => filter_folders(&entries, &path.filter),
            pinned => filter_pinned_folders(&entries, &path.filter, pinned, !is_windows(&platform)),
        };
        Browsing {
            needs_project: path.browsing && self.needs_project(&self.query),
            pending: held.is_some() && data.is_none() && error.is_none(),
            error: error.map(|error| error_text(error, "This folder could not be read.").into()),
            listing,
            folders,
            path,
        }
    }

    fn rows(&self, browsing: &Browsing, cx: &App) -> Vec<Row> {
        match &self.flow {
            Flow::Sources => {
                let status = self.github.data(cx).map(|status| Readiness { ready: status.ready, hint: status.hint.clone() });
                let readiness = status.or_else(|| self.github.error(cx).is_none().then_some(Readiness { ready: false, hint: None }));
                let items = source_items(readiness.as_ref(), self.hosts.data(cx).map(Rc::as_ref));
                filter_sources(items, &self.query).into_iter().map(Row::Source).collect()
            }
            Flow::New => vec![Row::Existing],
            Flow::Repository(_) => Vec::new(),
            Flow::Folder | Flow::Confirm(_) if !browsing.can_submit() => Vec::new(),
            // ".." stays while a name is typed.
            Flow::Folder | Flow::Confirm(_) => browsing.path.parent.iter().map(|_| Row::Up).chain(browsing.folders.visible.iter().cloned().map(Row::Folder)).collect(),
        }
    }

    fn highlighted(&self, rows: &[Row]) -> Option<usize> {
        let key = self.highlight.as_ref()?;
        rows.iter().position(|row| row.key() == *key && !row.is_off())
    }

    /// Whether Enter makes the folder of the typed path.
    fn creates(&self, browsing: &Browsing, on_folder: bool) -> bool {
        let is_missing = if ends_in_separator(&self.query) { browsing.listing.is_none() } else { browsing.folders.exact.is_none() };
        browsing.can_submit() && !browsing.pending && browsing.error.is_none() && !self.query.trim().is_empty() && !on_folder && is_missing
    }

    /// The typed path; one that names a listed folder is spelled as on the disk.
    fn resolved(&self, browsing: &Browsing) -> String {
        let trimmed = self.query.trim();
        let listed =
            if ends_in_separator(&self.query) { browsing.listing.as_ref().map(|listing| listing.parent_path.clone()) } else { browsing.folders.exact.as_ref().map(|entry| entry.full_path.clone()) };
        listed.unwrap_or_else(|| trimmed.into())
    }

    fn write(&mut self, query: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Palette>) {
        self.query = query.into();
        self.text.set(self.query.clone(), window, cx);
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.clear();
        self.follow(cx);
        let focus = self.text.state.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn clear(&mut self) {
        (self.highlight, self.cleared) = (None, true);
    }

    fn stop_lookup(&mut self) {
        self.lookup += 1;
        self.looking_up = false;
    }

    fn typed(&mut self, value: SharedString, window: &mut Window, cx: &mut Context<Palette>) {
        self.moving = None;
        self.clear();
        if matches!(self.flow, Flow::Repository(_)) && value != self.query {
            self.stop_lookup();
        }
        let next = if self.is_path_flow() { SharedString::from(resolve_pasted(&self.query, &value)) } else { value.clone() };
        if next != value {
            self.text.set(next.clone(), window, cx);
        }
        self.query = next;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.follow(cx);
        cx.notify();
        // Emptying the folder browser leaves it.
        if self.query.is_empty() && self.flow == Flow::Folder {
            self.back(window, cx);
        }
    }

    /// From the list of sources into one of them.
    fn enter(&mut self, flow: Flow, query: String, window: &mut Window, cx: &mut Context<Palette>) {
        self.moving = None;
        self.stop_lookup();
        self.parent_query = self.query.clone();
        self.publish = None;
        if flow == Flow::Folder && is_windows(&self.platform(cx)) && self.distros.is_none() {
            let held = query::query("environment-wsl-distros", |app| async move { ade_host::environments::environment_wsl_distros(app.state()).await }, cx);
            let watching = query::watch(&held, cx);
            self.distros = Some((held, watching));
        }
        self.flow = flow;
        self.write(query, window, cx);
    }

    /// Back to the list of sources, and from it to the palette of commands.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Palette>) {
        self.moving = None;
        self.stop_lookup();
        if self.flow == Flow::Sources {
            let handle = self.handle.clone();
            window.defer(cx, move |window, cx| {
                if let Some(handle) = handle {
                    handle.close(window, cx);
                }
                crate::ui::palette::open(crate::ui::palette::Kind::Commands, window, cx);
            });
            return;
        }
        self.flow = Flow::Sources;
        let query = self.parent_query.clone();
        self.write(query, window, cx);
    }

    /// Reads the folder `query` lists while its row shows a spinner, then goes there, so the list never blinks.
    fn go_to(&mut self, row: Option<String>, listed: &str, query: String, enters: bool, window: &mut Window, cx: &mut Context<Palette>) {
        let path = browse_path(listed, &self.platform(cx));
        if !path.browsing || path.directory.is_empty() || self.needs_project(listed) {
            return self.arrive(query, enters, window, cx);
        }
        let held = self.list(&path.directory, cx);
        let is_there = |held: &Held<Listing>, cx: &App| held.data(cx).is_some() || held.error(cx).is_some();
        if is_there(&held, cx) {
            return self.arrive(query, enters, window, cx);
        }
        let kept = held.clone();
        let _loaded = cx.observe_in(&*held, window, move |palette, _, window, cx| {
            if is_there(&kept, cx)
                && let Some(moving) = palette.moving.take()
            {
                palette.arrive(moving.query, moving.enters, window, cx);
            }
        });
        self.moving = Some(Moving { row, query, enters, _loaded });
        cx.notify();
    }

    fn arrive(&mut self, query: String, enters: bool, window: &mut Window, cx: &mut Context<Palette>) {
        self.moving = None;
        if enters { self.enter(Flow::Folder, query, window, cx) } else { self.write(query, window, cx) }
    }

    fn browse_to(&mut self, entry: &BrowseEntry, window: &mut Window, cx: &mut Context<Palette>) {
        let platform = self.platform(cx);
        let directory = browse_path(&self.query, &platform).directory;
        let next = match self.pinned() {
            "" => enter_folder(&directory, &entry.name),
            pinned => entered_destination(&directory, &entry.name, pinned, !is_windows(&platform)),
        };
        self.go_to(Some(Row::Folder(entry.clone()).key()), &next.clone(), next, false, window, cx);
    }

    fn browse_up(&mut self, window: &mut Window, cx: &mut Context<Palette>) {
        let Some(parent) = browse_path(&self.query, &self.platform(cx)).parent else { return };
        let next = clone_destination(&parent, self.pinned());
        self.go_to(Some(Row::Up.key()), &parent, next, false, window, cx);
    }

    fn activate(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Palette>) {
        match row {
            _ if row.is_off() => {}
            Row::Source(item) => match item.source {
                Source::New => self.enter(Flow::New, String::new(), window, cx),
                Source::Folder => {
                    let start = self.start(cx);
                    self.go_to(Some(row.key()), &start.clone(), start, true, window, cx);
                }
                source => self.enter(Flow::Repository(source), String::new(), window, cx),
            },
            Row::Existing => self.back(window, cx),
            Row::Up => self.browse_up(window, cx),
            Row::Folder(entry) => self.browse_to(entry, window, cx),
        }
    }

    /// Highlights a row and brings it into view.
    fn move_to(&mut self, index: Option<usize>, rows: &[Row], cx: &mut Context<Palette>) {
        self.cleared = false;
        self.highlight = index.and_then(|index| rows.get(index)).map(Row::key);
        if let Some(index) = index {
            let top = self.label_height() + rows[..index].iter().map(Row::height).sum::<f32>();
            let bottom = LIST_PADDING + top + rows[index].height() + LIST_PADDING;
            let (view, at) = (f32::from(self.scroll.bounds().size.height), -f32::from(self.scroll.offset().y));
            let to = if top < at {
                top
            } else if bottom > at + view {
                bottom - view
            } else {
                at
            };
            self.scroll.set_offset(point(px(0.), px(-to.max(0.))));
        }
        cx.notify();
    }

    fn group_label(&self) -> &'static str {
        match self.flow {
            Flow::Sources => "Sources",
            Flow::Confirm(_) => "Select where to clone",
            Flow::New => "",
            _ => "Directories",
        }
    }

    fn label_height(&self) -> f32 {
        if self.group_label().is_empty() { 0. } else { GROUP_LABEL }
    }

    /// The keys of the palette, before the field takes them; whether it took this one.
    fn key(&mut self, keys: &Keystroke, window: &mut Window, cx: &mut Context<Palette>) -> bool {
        if !self.text.state.focus_handle(cx).is_focused(window) || self.handle.as_ref().is_none_or(|handle| !handle.is_open(cx)) {
            return false;
        }
        let repeats = self.down.replace(keys.key.clone()).is_some_and(|down| down == keys.key);
        // A key that ends a composition is part of typing.
        if self.text.state.read(cx).is_composing() {
            return false;
        }
        let browsing = self.browsing(cx);
        let rows = self.rows(&browsing, cx);
        let at = self.highlighted(&rows);
        let on_folder = at.is_some_and(|at| matches!(rows[at], Row::Up | Row::Folder(_)));
        let has_action = matches!(self.flow, Flow::New | Flow::Repository(_)) || browsing.can_submit();
        if keys.key == "enter" {
            if keys.modifiers.secondary(cx) {
                if has_action {
                    self.submit(window, cx);
                }
                return true;
            }
            if has_action && !on_folder && !(self.flow == Flow::New && at.is_some()) {
                self.submit(window, cx);
            } else {
                let first = if self.flow == Flow::Sources { self.first(&rows) } else { None };
                if let Some(row) = at.or(first).map(|at| rows[at].clone()) {
                    self.activate(&row, window, cx);
                }
            }
            return true;
        }
        if keys.modifiers.modified() {
            return false;
        }
        match keys.key.as_str() {
            "down" | "up" => {
                let down = keys.key == "down";
                let first = if self.flow == Flow::Sources && down && self.cleared { self.first(&rows) } else { None };
                let on: Vec<bool> = rows.iter().map(|row| !row.is_off()).collect();
                let next = first.or_else(|| move_highlight(&on, at, down));
                self.move_to(next, &rows, cx);
                true
            }
            "tab" if browsing.can_submit() => self.complete(&browsing, at.map(|at| &rows[at]), window, cx),
            "backspace" if self.query.is_empty() && !repeats => {
                self.back(window, cx);
                true
            }
            "escape" => {
                if !repeats {
                    self.back(window, cx);
                }
                true
            }
            _ => false,
        }
    }

    fn first(&self, rows: &[Row]) -> Option<usize> {
        rows.iter().position(|row| !row.is_off())
    }

    /// Tab: into the highlighted folder, or the typed name as far as the folders agree on it.
    fn complete(&mut self, browsing: &Browsing, on: Option<&Row>, window: &mut Window, cx: &mut Context<Palette>) -> bool {
        let (name, is_whole) = match on {
            Some(Row::Up) => {
                self.browse_up(window, cx);
                return true;
            }
            Some(Row::Folder(entry)) => (entry.name.clone(), true),
            // Nothing to complete yet: the key stays here, so a fast typist is not thrown out of the field.
            _ => match tab_completion(&browsing.folders.visible, &browsing.path.filter) {
                Some(completion) => completion,
                None => return browsing.pending,
            },
        };
        if is_whole {
            if let Some(entry) = browsing.folders.visible.iter().find(|entry| entry.name == name).cloned() {
                self.browse_to(&entry, window, cx);
            }
            return true;
        }
        if self.pinned().is_empty() {
            let next = format!("{}{name}", browsing.path.directory);
            self.write(next, window, cx);
            return true;
        }
        browsing.pending
    }

    /// What the button and Enter on the typed text do.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Palette>) {
        let browsing = self.browsing(cx);
        match self.flow.clone() {
            Flow::Sources => {}
            Flow::New => self.create(window, cx),
            Flow::Repository(source) => self.choose_repository(source, window, cx),
            Flow::Folder if browsing.can_submit() => self.add_folder(self.resolved(&browsing), false, window, cx),
            Flow::Confirm(remote) if browsing.can_submit() => self.clone_to(remote, self.resolved(&browsing), window, cx),
            Flow::Folder | Flow::Confirm(_) => {}
        }
    }

    /// The path the host is given, or None after it said what is wrong with it.
    fn checked(&self, title: &'static str, raw: &str, window: &mut Window, cx: &mut App) -> Option<String> {
        let (path, platform) = (raw.trim(), self.platform(cx));
        let problem = if is_unsupported_windows(path, &platform) { Some(WINDOWS_PATHS) } else { self.needs_project(path).then_some(NEEDS_PROJECT) };
        if let Some(problem) = problem.filter(|_| !path.is_empty()) {
            fail(title, problem, window, cx);
            return None;
        }
        Some(resolve_path(path, self.cwd.as_deref(), &platform)).filter(|path| !path.is_empty())
    }

    fn add_folder(&mut self, raw: String, picked: bool, window: &mut Window, cx: &mut Context<Palette>) {
        const FAILED: &str = "Failed to add project";
        if picked && !raw.trim().is_empty() && is_unrepresentable(&raw, &self.platform(cx)) {
            return fail(FAILED, PICKED_WHITESPACE, window, cx);
        }
        let Some(path) = self.checked(FAILED, &raw, window, cx).filter(|_| self.busy.is_none()) else { return };
        self.busy = Some(Busy::Adding);
        cx.notify();
        let cwd = self.cwd.clone();
        let adding = host::call(move |app| host_sources::project_add_folder(app, path, cwd, !picked), cx);
        cx.spawn_in(window, async move |this, cx| {
            let added = adding.await;
            let _ = this.update_in(cx, |palette, window, cx| {
                palette.busy = None;
                cx.notify();
                match added {
                    Ok(folder) => palette.finish(folder.path, window, cx),
                    Err(error) => fail(FAILED, error_text(&error, "An error occurred."), window, cx),
                }
            });
        })
        .detach();
    }

    /// Opens the project that was added, and closes the palette.
    fn finish(&mut self, path: String, window: &mut Window, cx: &mut Context<Palette>) {
        let handle = self.handle.clone();
        window.defer(cx, move |window, cx| {
            if let Some(handle) = handle {
                handle.close(window, cx);
            }
            go(Go::Project(path), window, cx);
        });
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Palette>) {
        let name = self.query.trim().to_string();
        if name.is_empty() || self.busy.is_some() {
            return;
        }
        self.busy = Some(Busy::Creating);
        cx.notify();
        let folder = new_project_folder(&name);
        let creating = host::call(
            {
                let folder = folder.clone();
                move |app| host_sources::project_create_new(app, name, folder, Some(true))
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let created = creating.await;
            let _ = this.update_in(cx, |palette, window, cx| {
                palette.busy = None;
                cx.notify();
                let project = match created {
                    Ok(project) => project,
                    Err(error) => return fail("Could not create the project", error_text(&error, "An error occurred."), window, cx),
                };
                let toast = match &project.commit_error {
                    None => Toast::success(format!("Created {}", project.name)).description(project.path.clone()),
                    Some(error) => Toast::warning(format!("Created {} without a first commit", project.name)).description(format!("{error} The project is in {}.", project.path)),
                };
                show(toast, window, cx);
                let publishes = palette.publish.filter(|to| project.commit_error.is_none() && publish_hosts(palette.hosts.data(cx).map(Rc::as_ref)).contains(to));
                let Some(provider) = publishes else { return palette.finish(project.path, window, cx) };
                let handle = palette.handle.clone();
                window.defer(cx, move |window, cx| {
                    if let Some(handle) = handle {
                        handle.close(window, cx);
                    }
                    publish(project.path, provider, folder, window, cx);
                });
            });
        })
        .detach();
    }

    /// From the typed repository to where it goes; a GitHub one is looked up first.
    fn choose_repository(&mut self, source: Source, window: &mut Window, cx: &mut Context<Palette>) {
        const INCOMPLETE: &str = "Repository name incomplete";
        let raw = self.query.trim().to_string();
        if raw.is_empty() || self.looking_up {
            return;
        }
        if let Some(incomplete) = incomplete_owner(source, &raw) {
            return fail(INCOMPLETE, incomplete, window, cx);
        }
        if source != Source::Host(Provider::Github) {
            let url = match source {
                Source::Host(provider) => host_clone_url(provider, &raw),
                _ => Some(pasted_clone_url(&raw)).filter(|url| !url.is_empty()),
            };
            let Some(url) = url else {
                let hint = if source == Source::Host(Provider::AzureDevops) { "Enter organization/project/repository." } else { "Enter the full owner/repository name." };
                return fail(INCOMPLETE, hint, window, cx);
            };
            return self.choose_folder(source, url, None, raw, window, cx);
        }
        self.lookup += 1;
        self.looking_up = true;
        cx.notify();
        let (lookup, looking) = (self.lookup, host::call(move |_| host_sources::project_github_lookup(raw), cx));
        cx.spawn_in(window, async move |this, cx| {
            let found = looking.await;
            let _ = this.update_in(cx, |palette, window, cx| {
                if palette.lookup != lookup {
                    return;
                }
                palette.looking_up = false;
                cx.notify();
                match found {
                    Ok(found) => palette.choose_folder(source, found.url, Some(found.name_with_owner.clone()), found.name_with_owner, window, cx),
                    Err(error) => fail("Repository lookup failed", error_text(&error, "An error occurred."), window, cx),
                }
            });
        })
        .detach();
    }

    fn choose_folder(&mut self, source: Source, url: String, repository: Option<String>, title: String, window: &mut Window, cx: &mut Context<Palette>) {
        let ghq = self.info.data(cx).is_some_and(|info| info.ghq_clone_layout);
        let relative = clone_path(&url, ghq, repository.as_deref());
        let folder = relative.rsplit('/').next().unwrap_or_default().to_string();
        self.flow = Flow::Confirm(Remote { source, url, repository, title, folder });
        let destination = clone_destination(&self.start(cx), &relative);
        self.write(destination, window, cx);
    }

    fn clone_to(&mut self, remote: Remote, destination: String, window: &mut Window, cx: &mut Context<Palette>) {
        const FAILED: &str = "Clone failed";
        let Some(destination) = self.checked(FAILED, &destination, window, cx).filter(|_| self.busy.is_none()) else { return };
        self.busy = Some(Busy::Cloning);
        cx.notify();
        let cwd = self.cwd.clone();
        let starting = host::call(move |app| host_sources::project_clone_start(app, remote.url, destination, cwd, remote.repository), cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = starting.await;
            let _ = this.update_in(cx, |palette, window, cx| {
                palette.busy = None;
                cx.notify();
                match started {
                    Ok(snapshot) => {
                        query::invalidate(toasts::CLONES, cx);
                        palette.finish(snapshot.path, window, cx);
                    }
                    Err(error) => fail(FAILED, error_text(&error, "An error occurred."), window, cx),
                }
            });
        })
        .detach();
    }

    /// The system's chooser, at `initial` or the folder of the typed path.
    fn pick(&mut self, initial: Option<String>, window: &mut Window, cx: &mut Context<Palette>) {
        let browsing = self.browsing(cx);
        if self.picking || !browsing.path.browsing {
            return;
        }
        let typed = self.query.trim();
        let start = (!typed.is_empty() && !browsing.needs_project).then(|| {
            let folder = if ends_in_separator(&self.query) {
                browsing.listing.as_ref().map(|listing| listing.parent_path.clone())
            } else {
                Some(browsing.path.directory.clone()).filter(|folder| !folder.is_empty())
            };
            resolve_path(&folder.unwrap_or_else(|| typed.into()), self.cwd.as_deref(), &self.platform(cx))
        });
        self.picking = true;
        cx.notify();
        let (caller, initial) = (host::caller(window, cx), initial.or(start));
        let picking = host::call(move |_| ade_host::folder_dialog::project_pick_folder(caller, initial), cx);
        cx.spawn_in(window, async move |this, cx| {
            let picked = picking.await;
            let _ = this.update_in(cx, |palette, window, cx| {
                palette.picking = false;
                cx.notify();
                match picked {
                    Err(error) => fail("Failed to add project", error_text(&error, "The folder picker could not open."), window, cx),
                    Ok(None) => {
                        let focus = palette.text.state.focus_handle(cx);
                        window.focus(&focus, cx);
                    }
                    Ok(Some(picked)) => match palette.flow.clone() {
                        Flow::Confirm(remote) => {
                            let destination = picked_destination(&picked, &remote.folder, !is_windows(&palette.platform(cx)));
                            palette.clone_to(remote, destination, window, cx);
                        }
                        _ => palette.add_folder(picked, true, window, cx),
                    },
                }
            });
        })
        .detach();
    }

    fn placeholder(&self) -> String {
        match &self.flow {
            Flow::Sources => "Search...".into(),
            Flow::New => "Project name".into(),
            Flow::Repository(Source::Host(Provider::AzureDevops)) => "Enter Azure DevOps repository (organization/project/repo)".into(),
            Flow::Repository(Source::Host(provider)) => format!("Enter {} repository (owner/repo)", host_name(*provider).0),
            Flow::Repository(_) => "Enter Git clone URL".into(),
            Flow::Folder | Flow::Confirm(_) => "Enter path (e.g. ~/projects/my-app)".into(),
        }
    }

    fn empty_message(&self, needs_project: bool, creates: bool) -> &'static str {
        match self.flow {
            Flow::Repository(Source::Url) => "Enter a Git clone URL and press Enter to continue.",
            Flow::Repository(Source::Host(Provider::Github)) => "Enter a repository path and press Enter to look it up.",
            Flow::Repository(_) => "Enter a repository path and press Enter to continue.",
            Flow::Confirm(_) => "Choose a destination path and press Enter to clone.",
            _ if needs_project => NEEDS_PROJECT,
            _ if creates => "Press Enter to create this folder and add it as a project.",
            _ => "No matching commands, projects, or threads.",
        }
    }
}

/// The button at the field's end.
#[derive(Debug, PartialEq)]
struct Submit {
    label: &'static str,
    action: &'static str,
    modified: bool,
    disabled: bool,
}

/// What the button says in each flow; none on the list of sources, nor for a text that is no path.
struct Standing {
    creating: bool,
    working: bool,
    cloning: bool,
    browsing: bool,
    creates: bool,
    can_submit: bool,
    needs_project: bool,
    /// A row is highlighted that Enter alone would take.
    on_row: bool,
}

fn submit_button(flow: &Flow, now: &Standing) -> Option<Submit> {
    let (label, action, modified, disabled) = match flow {
        Flow::New => (if now.creating { "Creating" } else { "Create" }, "Create", now.on_row, !now.can_submit),
        Flow::Repository(source) => {
            let action = if *source == Source::Host(Provider::Github) { "Lookup" } else { "Continue" };
            (if now.working { "Working" } else { action }, action, false, !now.can_submit)
        }
        Flow::Folder | Flow::Confirm(_) if now.browsing => {
            let clones = matches!(flow, Flow::Confirm(_));
            let action = match (clones, now.creates) {
                (true, true) => "Create & Clone",
                (true, false) => "Clone",
                (false, true) => "Create & Add",
                (false, false) => "Add",
            };
            (if clones && now.cloning { "Cloning" } else { action }, action, now.on_row, now.needs_project || (clones && now.cloning))
        }
        _ => return None,
    };
    Some(Submit { label, action, modified, disabled })
}

/// Room at the field's end for the button, as wide as its longest label.
fn end_padding(flow: &Flow, now: &Standing) -> f32 {
    match flow {
        Flow::New if now.on_row => 152.,
        Flow::New | Flow::Repository(_) => 128.,
        Flow::Folder | Flow::Confirm(_) if now.browsing && now.creates => 152.,
        Flow::Folder | Flow::Confirm(_) if now.browsing && now.on_row => 120.,
        Flow::Folder | Flow::Confirm(_) if now.browsing => 96.,
        _ => 8.,
    }
}

/// What Enter does, for the footer; none when it adds the typed path, as the button says that.
fn enter_hint(flow: &Flow, highlighted: bool, can_submit: bool, on_folder: bool) -> Option<&'static str> {
    match flow {
        Flow::New => Some(if highlighted { "Select" } else { "Create" }),
        Flow::Repository(Source::Host(Provider::Github)) => Some("Lookup"),
        Flow::Repository(_) => Some("Continue"),
        _ => (!can_submit || on_folder).then_some("Select"),
    }
}

/// `.ap-kbd`: a cap of a key.
fn cap(content: impl IntoElement, cx: &App) -> Div {
    let foreground = look(cx).foreground;
    text(div(), 500, 12., 12.)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(4.))
        .rounded(px(4.))
        .bg(fade(foreground, 0.08))
        .text_color(foreground)
        .whitespace_nowrap()
        .child(content)
}

/// `.ap-row`, as wide as the list.
fn line() -> Div {
    div().flex().items_center().gap(px(8.)).min_h(px(ROW)).px(px(8.)).py(px(6.))
}

fn source_icon(source: Source) -> &'static str {
    match source {
        Source::New => "git-branch",
        Source::Folder => "folder-plus",
        Source::Host(Provider::Github) => "github",
        Source::Url | Source::Host(_) => "globe",
    }
}

/// The title of a row and what explains it, on one line, or on two.
fn words(title: impl Into<SharedString>, description: Option<SharedString>, stacked: bool, cx: &App) -> Div {
    let muted = fade(look(cx).text_muted, 0.85);
    let description = description.map(|line| {
        let line = text(div(), 400, 12., 16.).min_w_0().truncate().text_color(muted).child(line);
        if stacked { line.max_w_full() } else { line.max_w(gpui_kit::relative(0.45)) }
    });
    let title = div().flex_none().max_w_full().truncate().child(title.into());
    let row = div().flex().flex_1().min_w_0();
    if stacked {
        return row.flex_col().items_start().child(title).children(description);
    }
    // Both on one baseline: the engine takes a cut line's lower edge for it.
    row.items_start().gap(px(6.)).child(title).children(description.map(|line| line.mt(px(2.75))))
}

/// The two lines over the list: what is made, or what is cloned.
fn summary(label: Option<&'static str>, glyph: &str, title: impl Into<SharedString>, description: impl Into<SharedString>, cx: &App) -> Div {
    let muted = look(cx).text_muted;
    div()
        .data("class", "ap-summary")
        .flex_none()
        .px(px(8.))
        .pt(px(8.))
        .children(label.map(|label| group_label(label, cx)))
        .child(line().child(div().flex_none().text_color(muted).child(icon(glyph, 16.))).child(words(title, Some(description.into()), true, cx)))
}

fn group_label(label: &'static str, cx: &App) -> Div {
    text(div(), 500, 12., 16.).data("class", "ap-group-label").flex().flex_none().items_center().h(px(GROUP_LABEL)).px(px(8.)).text_color(look(cx).text_muted).child(label)
}

impl Palette {
    fn row(&self, index: usize, row: &Row, highlighted: bool, checking_github: bool, cx: &mut Context<Palette>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (muted, over) = (look.text_muted, fade(look.foreground, 0.09));
        let key = row.key();
        let loading = self.moving.as_ref().is_some_and(|moving| moving.row.as_ref() == Some(&key));
        let (glyph, content, name): (&str, Div, String) = match row {
            Row::Up => ("arrow-up", words("..", None, false, cx), "..".into()),
            Row::Folder(entry) => ("folder", words(entry.name.clone(), None, false, cx), entry.name.clone()),
            Row::Existing => ("folder-plus", words("Add existing project", Some("Open a folder or clone a repository".into()), false, cx), "Add existing project".into()),
            Row::Source(item) => (source_icon(item.source), words(item.title.clone(), Some(item.description.clone().into()), row.is_off(), cx), item.title.clone()),
        };
        let is_github = matches!(row, Row::Source(item) if item.source == Source::Host(Provider::Github));
        let setup = match row {
            Row::Source(SourceItem { setup: Some(hint), .. }) if !(is_github && checking_github) => Some(setup_required(hint.clone(), cx)),
            _ => None,
        };
        let (moved, pressed) = (key.clone(), row.clone());
        line()
            .id(("row", index))
            .role(Role::ListBoxOption)
            .aria_label(name)
            .aria_selected(highlighted)
            .aria_disabled(row.is_off())
            .h(px(row.height()))
            .rounded(px(8.))
            .when(highlighted, |line| line.bg(over))
            .transition_colors(Duration::from_millis(85))
            // The field keeps the focus, and with it the keyboard.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(row.is_off(), |line| line.opacity(0.64))
            .when(!row.is_off(), |line| {
                line.cursor_pointer()
                    .on_mouse_move(cx.listener(move |palette, _, _, cx| {
                        if palette.highlight.as_ref() != Some(&moved) {
                            (palette.highlight, palette.cleared) = (Some(moved.clone()), false);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |palette, _, window, cx| palette.activate(&pressed, window, cx)))
            })
            .child(div().flex_none().text_color(muted).child(icon(glyph, 16.)))
            .child(content)
            .children((*row == Row::Existing).then(|| div().flex_none().text_color(muted).child(icon("chevron-right", 16.))))
            .children(setup)
            .children(loading.then(|| div().flex_none().child(spinner(px(16.), muted).lasts(Duration::from_millis(750)))))
            .test_support()
    }

    /// The rows in view and some around them: a folder may hold thousands.
    fn listed(&self, rows: &[Row], highlighted: Option<usize>, height: f32, cx: &mut Context<Palette>) -> AnyElement {
        let label = self.group_label();
        let checking = self.github.data(cx).is_none() && self.github.error(cx).is_none();
        let (from, view) = (-f32::from(self.scroll.offset().y), f32::from(self.scroll.bounds().size.height).max(336.));
        let mut top = 0.;
        let mut drawn = Vec::new();
        let margin = OVERSCAN as f32 * ROW;
        for (index, row) in rows.iter().enumerate() {
            let at = top;
            top += row.height();
            if top >= from - margin && at <= from + view + margin {
                drawn.push(div().absolute().top(px(at)).left_0().w_full().child(self.row(index, row, highlighted == Some(index), checking, cx)));
            }
        }
        let content = div()
            .id("options")
            .role(Role::ListBox)
            .aria_label(if label.is_empty() { "New project" } else { label })
            .p(px(LIST_PADDING))
            .children((!label.is_empty()).then(|| group_label(label, cx)))
            .child(div().relative().w_full().h(px(top)).children(drawn));
        let whole = top + self.label_height() + 2. * LIST_PADDING;
        ScrollArea::plain("list", ScrollbarAxis::Vertical).track_scroll(&self.scroll).h(px(whole)).max_h(px((0.7 * height).min(448.))).child(content).into_any_element()
    }

    fn field(&self, submit: Option<Submit>, padding: f32, cx: &mut Context<Palette>) -> Div {
        let (muted, foreground, border, raised) = {
            let look = look(cx);
            (look.text_muted, look.foreground, look.border, look.surface_raised)
        };
        let over = fade(foreground, 0.09);
        let back = base::Button::new("back")
            .accessibility_label("Back")
            .absolute()
            .left(px(16.))
            .top(px(16.))
            .size(px(16.))
            .text_color(muted)
            .cursor_pointer()
            .hover(move |style| style.text_color(foreground))
            .on_click(cx.listener(|palette, _, window, cx| palette.back(window, cx)))
            .child(icon("arrow-left", 16.));
        let input = text(kit::Input::new(&self.text.state), 400, 14., 20.)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .role(Role::EditableComboBox)
            .aria_label(self.placeholder())
            .h(px(36.))
            .pt(px(8.5))
            .pb(px(7.5))
            .pl(px(35.))
            .pr(px(padding));
        let button = submit.map(|submit| {
            let keys = match (submit.modified, cfg!(target_os = "macos")) {
                (false, _) => "Enter",
                (true, true) => "⌘ Enter",
                (true, false) => "Ctrl Enter",
            };
            let tip = format!("{} ({keys})", submit.action);
            let button = text(base::Button::new("submit"), 500, 12., 16.)
                .accessibility_label(tip.clone())
                .disabled(submit.disabled)
                .absolute()
                .right(px(10.))
                .top(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .pl(px(10.))
                .pr(px(6.))
                .border_1()
                .border_color(border)
                .rounded(px(8.))
                .bg(raised)
                .text_color(foreground)
                .whitespace_nowrap()
                .shadow(vec![shadow(0.05, 1., 2., 0.)])
                .when(submit.disabled, |button| button.opacity(0.64))
                .when(!submit.disabled, |button| button.cursor_pointer().hover(move |style| style.bg(over)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(|palette, _, window, cx| palette.submit(window, cx)))
                .child(submit.label)
                .child(cap(keys, cx).mr(px(-2.)));
            Tooltip::text(tip).on(button)
        });
        // The web's hidden title takes a pixel above the row.
        div().mt(px(1.)).relative().flex().flex_none().items_center().h(px(48.)).px(px(8.)).py(px(6.)).child(div().flex_1().min_w_0().child(input)).child(back).children(button)
    }

    fn footer(&self, enter: Option<&'static str>, browsing: bool, narrow: bool, cx: &mut Context<Palette>) -> Div {
        let (foreground, muted) = (look(cx).foreground, look(cx).text_muted);
        let hint = |keys: Vec<Div>, does: &'static str| div().flex().flex_none().items_center().gap(px(6.)).child(div().flex().gap(px(4.)).children(keys)).child(does);
        let arrows = vec![cap(icon("arrow-up", 12.), cx), cap(icon("arrow-down", 12.), cx)];
        let mut hints = vec![hint(arrows, "Navigate")];
        hints.extend(enter.map(|does| hint(vec![cap("Enter", cx)], does)));
        hints.push(hint(vec![cap("Backspace", cx)], "Back"));
        hints.push(hint(vec![cap("Esc", cx)], "Back"));
        hints.truncate(if narrow { 2 } else { hints.len() });
        let platform = self.platform(cx);
        let action = |id: &'static str, label: String| {
            Button::new(id)
                .variant(Variant::Ghost)
                .size_of(Size::Sm)
                .label(label)
                .disabled(self.picking)
                .min_h_0()
                .h_auto()
                .px(px(8.))
                .text_size(px(12.))
                .hovered(move |style| style.bg(gpui_kit::transparent_black()).text_color(foreground))
        };
        let wsl = self.distros.as_ref().filter(|_| self.flow == Flow::Folder).and_then(|(held, _)| {
            let distros: Vec<(String, bool)> = held.data(cx)?.iter().map(|distro| (distro.name.clone(), distro.default)).collect();
            wsl_root(&platform, &distros)
        });
        let wsl = wsl.map(|root| action("wsl", "Open WSL folder".into()).on_click(cx.listener(move |palette, _, window, cx| palette.pick(Some(root.clone()), window, cx))));
        let chooser = action("chooser", format!("Open in {}", file_manager(if platform.is_empty() { std::env::consts::OS } else { &platform })))
            .on_click(cx.listener(|palette, _, window, cx| palette.pick(None, window, cx)));
        text(div(), 500, 14., 20.)
            .data("class", "ap-footer")
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .border_t_1()
            .border_color(fade(foreground, 0.07))
            .bg(fade(foreground, 0.025))
            .text_color(muted)
            .child(div().flex().min_w_0().items_center().gap(px(16.)).overflow_hidden().whitespace_nowrap().children(hints))
            .children(browsing.then(|| div().flex().flex_none().gap(px(8.)).children(wsl).child(chooser)))
    }

    /// Where a new project can also be published.
    fn publishing(&self, hosts: Vec<Provider>, cx: &mut Context<Palette>) -> Div {
        let options = std::iter::once(("".into(), "Local only".into())).chain(hosts.iter().map(|host| (host.id().into(), format!("{} · Private", host_name(*host).0).into()))).collect();
        let change = cx.processor(move |palette: &mut Palette, value: SharedString, _, cx| {
            palette.publish = hosts.iter().copied().find(|host| host.id() == value.as_ref());
            cx.notify();
        });
        let choice = raw::select("publish", "Publish repository", self.publish.map(Provider::id).unwrap_or_default(), options, false, move |value, window, cx| change(value.clone(), window, cx));
        let border = look(cx).border;
        raw::small(div())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .mx(px(16.))
            .my(px(8.))
            .child("Publish repository")
            .child(div().rounded(px(4.)).border_1().border_color(border).px(px(8.)).py(px(4.)).child(choice))
    }
}

/// The badge of a source that cannot be used yet, with what fixes it.
fn setup_required(hint: String, cx: &App) -> AnyElement {
    let warning = look(cx).warning;
    let button = text(base::Button::new("setup"), 500, 11., 11.)
        .accessibility_label(format!("Setup Required: {hint}"))
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .mr(px(9.))
        .px(px(7.))
        .border_1()
        .border_color(fade(warning, 0.36))
        .rounded(px(6.))
        .bg(fade(warning, 0.1))
        .text_color(warning)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |style| style.bg(fade(warning, 0.18)))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child("Setup Required");
    Tooltip::text(hint).side(gpui_kit::base::Placement::Left).on(button).into_any_element()
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Palette>) -> impl IntoElement {
        let placeholder = self.placeholder();
        self.text.state.update(cx, |state, cx| state.set_placeholder(placeholder, window, cx));
        let browsing = self.browsing(cx);
        let rows = self.rows(&browsing, cx);
        let at = self.highlighted(&rows);
        let on_folder = at.is_some_and(|at| matches!(rows[at], Row::Up | Row::Folder(_)));
        let creates = self.creates(&browsing, on_folder);
        let now = Standing {
            creating: self.busy == Some(Busy::Creating),
            working: self.looking_up || self.busy == Some(Busy::Cloning),
            cloning: self.busy == Some(Busy::Cloning),
            browsing: browsing.path.browsing,
            creates,
            can_submit: !self.query.trim().is_empty() && self.busy.is_none() && !self.looking_up && !self.picking,
            needs_project: browsing.needs_project,
            on_row: at.is_some(),
        };
        let viewport = window.viewport_size();
        let muted = look(cx).text_muted;
        let message = |id: &'static str, role: Role, said: SharedString| raw::small(div()).id(id).role(role).flex_none().px(px(16.)).py(px(12.)).text_color(muted).child(said);
        let field = self.field(submit_button(&self.flow, &now), end_padding(&self.flow, &now), cx);
        let mut panel = div().relative().flex().flex_col().flex_auto().min_h_0().overflow_hidden();
        let name = self.query.trim();
        if self.flow == Flow::New
            && let Some(root) = self.info.data(cx).map(|info| info.projects_root.clone())
        {
            let (title, where_to) =
                if name.is_empty() { ("New project".to_string(), format!("Goes in {root}")) } else { (name.to_string(), format!("Creates {}", clone_destination(&root, &new_project_folder(name)))) };
            panel = panel.child(summary(None, "git-branch", title, where_to, cx));
        }
        let hosts = publish_hosts(self.hosts.data(cx).map(Rc::as_ref));
        if self.flow == Flow::New && !hosts.is_empty() {
            panel = panel.child(self.publishing(hosts, cx));
        }
        if let Flow::Confirm(remote) = &self.flow {
            panel = panel.child(summary(Some("Repository"), source_icon(remote.source), remote.title.clone(), remote.url.clone(), cx));
        }
        if let Some(error) = &browsing.error {
            panel = panel.child(message("unread", Role::Alert, error.clone()));
        } else if browsing.pending {
            panel = panel.child(message("reading", Role::Status, "Loading folders...".into()));
        }
        if !rows.is_empty() {
            panel = panel.child(self.listed(&rows, at, viewport.height.into(), cx));
        } else if !browsing.pending && browsing.error.is_none() {
            panel = panel.child(raw::small(div()).flex_none().px(px(16.)).py(px(24.)).text_center().text_color(muted).child(self.empty_message(browsing.needs_project, creates)));
        }
        let enter = enter_hint(&self.flow, at.is_some(), browsing.can_submit(), on_folder);
        let footer = self.footer(enter, browsing.path.browsing, f32::from(viewport.width) < NARROW, cx);
        raw::small(div()).id("add-project").flex().flex_col().flex_auto().min_h_0().on_key_up(cx.listener(|palette, _, _, _| palette.down = None)).child(field).child(panel).child(footer)
    }
}

/// The project is made; now it goes to a host, which asks first.
fn publish(path: String, provider: Provider, name: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Publishing { path, provider, name, ask: None, busy: false, error: None, message: None, left: false, handle: None });
    let (shown, asked) = (view.clone(), view.clone());
    let handle = Dialog::new(move |_, _, _| shown.clone())
        .name("Project created locally")
        .on_ask(move |_, window, cx| {
            asked.update(cx, |publishing, cx| publishing.keep_local(window, cx));
            false
        })
        .open(window, cx);
    view.update(cx, |publishing, cx| {
        publishing.handle = Some(handle);
        publishing.send(None, window, cx);
    });
}

struct Publishing {
    path: String,
    provider: Provider,
    name: String,
    ask: Option<ForgeConfirm>,
    busy: bool,
    error: Option<SharedString>,
    message: Option<SharedString>,
    /// The project opens already.
    left: bool,
    handle: Option<Handle>,
}

impl Publishing {
    fn send(&mut self, token: Option<String>, window: &mut Window, cx: &mut Context<Publishing>) {
        (self.busy, self.error) = (true, None);
        cx.notify();
        let scope = ForgeScope::Project(self.path.clone());
        let action = ForgeGitAction::Publish { provider: self.provider, name: self.name.clone(), private: true };
        let sending = host::call(
            move |app| async move {
                let store = app.state::<std::sync::Mutex<Store>>();
                ade_host::forge::forge_git(app.clone(), store, scope, action, token).await
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let outcome = sending.await;
            let _ = this.update_in(cx, |publishing, window, cx| publishing.sent(outcome, window, cx));
        })
        .detach();
    }

    fn sent(&mut self, outcome: Result<ForgeOutcome, String>, window: &mut Window, cx: &mut Context<Publishing>) {
        self.busy = false;
        self.ask = None;
        cx.notify();
        match outcome {
            Err(error) => (self.message, self.error) = (None, Some(error.into())),
            Ok(ForgeOutcome { confirm: Some(ask), .. }) => self.ask = Some(ask),
            Ok(outcome) => {
                self.message = Some(outcome.message.clone().into());
                show(Toast::success(outcome.message).description(outcome.url), window, cx);
                self.open(window, cx);
            }
        }
    }

    fn keep_local(&mut self, window: &mut Window, cx: &mut Context<Publishing>) {
        if !self.busy {
            self.ask = None;
            self.open(window, cx);
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Publishing>) {
        if std::mem::replace(&mut self.left, true) {
            return;
        }
        let (handle, path) = (self.handle.clone(), self.path.clone());
        window.defer(cx, move |window, cx| {
            if let Some(handle) = handle {
                handle.close(window, cx);
            }
            go(Go::Project(path), window, cx);
        });
    }
}

impl Render for Publishing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Publishing>) -> impl IntoElement {
        let (border, secondary) = (look(cx).border, look(cx).text_secondary);
        let ask = self.ask.as_ref().map(|ask| {
            let token = ask.token.clone();
            let confirm = Button::new("confirm")
                .variant(Variant::Primary)
                .label("Confirm")
                .disabled(self.busy)
                .on_click(cx.listener(move |publishing, _, window, cx| publishing.send(Some(token.clone()), window, cx)));
            let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|publishing, _, window, cx| publishing.keep_local(window, cx)));
            let words = div().flex().flex_col().flex_1().min_w_0().child(text(div(), 500, 14., 20.).child(ask.title.clone())).child(raw::note(ask.detail.clone(), cx));
            div()
                .id("ask")
                .role(Role::AlertDialog)
                .aria_label(ask.title.clone())
                .child(Asks)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(border)
                .p(px(8.))
                .child(words)
                .child(confirm)
                .child(cancel)
        });
        let result = self.message.clone().filter(|_| self.ask.is_none()).map(|message| raw::status("result", message).text_color(secondary));
        let local = (self.ask.is_none() && !self.busy).then(|| Button::new("local").label("Open local project").on_click(cx.listener(|publishing, _, window, cx| publishing.keep_local(window, cx))));
        div()
            .child(dialog::title("Project created locally"))
            .child(raw::small(div()).my(px(12.)).child(self.path.clone()))
            .children(self.error.clone().map(|error| raw::alert("error", error, cx)))
            .children(result)
            .children(ask)
            .children(local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing() -> Standing {
        Standing { creating: false, working: false, cloning: false, browsing: true, creates: false, can_submit: true, needs_project: false, on_row: false }
    }

    fn remote() -> Flow {
        Flow::Confirm(Remote { source: Source::Url, url: "https://example.com/a.git".into(), repository: None, title: "a".into(), folder: "a".into() })
    }

    #[test]
    fn the_button_names_what_each_flow_does() {
        let label = |flow: &Flow, now: Standing| submit_button(flow, &now).map(|submit| submit.label);
        let github = Flow::Repository(Source::Host(Provider::Github));
        assert_eq!(label(&Flow::Sources, standing()), None);
        assert_eq!(label(&Flow::Folder, Standing { browsing: false, ..standing() }), None);
        assert_eq!(label(&Flow::Folder, standing()), Some("Add"));
        assert_eq!(label(&Flow::Folder, Standing { creates: true, ..standing() }), Some("Create & Add"));
        assert_eq!(label(&remote(), Standing { creates: true, ..standing() }), Some("Create & Clone"));
        assert_eq!(label(&remote(), Standing { cloning: true, ..standing() }), Some("Cloning"));
        assert_eq!(label(&github, standing()), Some("Lookup"));
        assert_eq!(label(&github, Standing { working: true, ..standing() }), Some("Working"));
        assert_eq!(label(&Flow::Repository(Source::Url), standing()), Some("Continue"));
        assert_eq!(label(&Flow::New, Standing { creating: true, ..standing() }), Some("Creating"));
        let on_row = submit_button(&Flow::Folder, &Standing { on_row: true, ..standing() }).unwrap();
        assert!(on_row.modified, "a highlighted folder takes Enter alone");
        assert!(submit_button(&Flow::Folder, &Standing { needs_project: true, ..standing() }).unwrap().disabled);
    }

    #[test]
    fn the_field_leaves_room_for_its_button() {
        assert_eq!(end_padding(&Flow::Sources, &standing()), 8.);
        assert_eq!(end_padding(&Flow::New, &standing()), 128.);
        assert_eq!(end_padding(&Flow::New, &Standing { on_row: true, ..standing() }), 152.);
        assert_eq!(end_padding(&Flow::Folder, &standing()), 96.);
        assert_eq!(end_padding(&Flow::Folder, &Standing { on_row: true, ..standing() }), 120.);
        assert_eq!(end_padding(&Flow::Folder, &Standing { creates: true, ..standing() }), 152.);
    }

    #[test]
    fn the_footer_says_what_enter_does() {
        assert_eq!(enter_hint(&Flow::Sources, false, false, false), Some("Select"));
        assert_eq!(enter_hint(&Flow::Folder, false, true, false), None);
        assert_eq!(enter_hint(&Flow::Folder, true, true, true), Some("Select"));
        assert_eq!(enter_hint(&Flow::New, false, false, false), Some("Create"));
        assert_eq!(enter_hint(&Flow::Repository(Source::Url), false, false, false), Some("Continue"));
    }

    #[test]
    fn the_palette_stands_a_quarter_down_and_stays_in_the_window() {
        assert_eq!(place(1000., false), (250., 420.));
        assert_eq!(place(500., false), (50., 400.));
        assert_eq!(place(800., true), (32., 736.));
        assert_eq!(place(300., true), (16., 268.));
    }
}
