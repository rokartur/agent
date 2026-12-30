//! The Files tab (`files-tab.tsx`): the tree of the session's folder, and the file picked in it in its preview or in the
//! editor, with where it is, the ways to see it and the tree beside it.

use std::rc::Rc;
use std::time::Duration;

use ade_core::layout::Tab;
use ade_host::file_preview::{PreviewStat, RemoteWorkspace, preview_stat, remote_workspace};
use ade_host::files::{FileListing, session_listing};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Role, SharedString, Subscription, Task, Window, base, canvas, div, px};

use super::download::Download;
use super::editor::{self, FileEditor};
use super::editors::{Mode, OpenIn};
use super::explorer::{Crumb, breadcrumbs};
use super::explorer_view::{self, Explorer, project_name};
use super::kind::{Kind, LARGE_TEXT_MAX, delimiter, kind, renderable};
use super::remote::{self, Document as RemoteDocument, PERMISSION};
use super::text::TextView;
use super::view::{self, Handle, Source, Tool, failure, waiting};
use super::watch::Watch;
use super::{archive, database_view, document_view, font, hex, image, markdown, mermaid, page, pdf_view};
use crate::clipboard;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::storage;
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::side_column::SideColumn;
use crate::ui::kit::{focus_ring, focus_visible, sideways, tooltip};
use crate::ui::nav::{Go, OpenFile, go};
use crate::ui::tabs::{Ask, Status, TabContent};

/// Past this a text opens in the large text viewer instead of the editor.
const EDITOR_LIMIT: u64 = 4 << 20;
/// In the dialog of a link Markdown is there to be read; the tabs remember their own way.
const RENDER_MARKDOWN_IN_DIALOG: &str = "ade.files.renderMarkdownInDialog";
const EXPLORER_OPEN: &str = "ade.files.explorerOpen";
const WRAP: &str = "ade.files.wordWrap";
const COPIED: Duration = Duration::from_millis(1500);

/// What shows a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Image,
    Media,
    Pdf,
    Font,
    Notebook,
    Database,
    Archive,
    Document,
    Markdown,
    Html,
    Mermaid,
    Table,
    Hex,
    Text,
    TooLarge,
    Editor,
}

impl Route {
    /// `rendered` is the wish of the reader; only some kinds have a rendered view.
    fn of(path: &str, size: u64, binary: bool, rendered: bool) -> Route {
        match kind(path) {
            Kind::Image => Route::Image,
            Kind::Video | Kind::Audio => Route::Media,
            Kind::Pdf => Route::Pdf,
            Kind::Font => Route::Font,
            Kind::Sqlite => Route::Database,
            Kind::Archive if matches!(super::kind::extension(path).as_str(), "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub") => Route::Document,
            Kind::Archive => Route::Archive,
            Kind::Notebook if !binary => Route::Notebook,
            Kind::Markdown if rendered => Route::Markdown,
            Kind::Html if rendered => Route::Html,
            Kind::Mermaid if rendered => Route::Mermaid,
            Kind::Table if rendered => Route::Table,
            _ if binary => Route::Hex,
            _ if size > LARGE_TEXT_MAX => Route::TooLarge,
            _ if size > EDITOR_LIMIT => Route::Text,
            _ => Route::Editor,
        }
    }

    /// A change of its folder may be about another file, and a new start would lose the place in a film or the password of
    /// a document.
    fn keeps(self) -> bool {
        matches!(self, Route::Media | Route::Pdf | Route::Font | Route::Archive | Route::Document | Route::Database)
    }
}

enum Content {
    None,
    Editor(Entity<FileEditor>, #[expect(dead_code, reason = "it hears the editor's close")] Subscription),
    Text(Entity<TextView>),
    Preview(Rc<dyn Handle>),
}

/// The file that shows.
struct Opened {
    file: OpenFile,
    focus: FocusHandle,
    stat: Option<Rc<PreviewStat>>,
    error: Option<SharedString>,
    /// It is not there now. An editor stays then with its undo history, and an edit left from before still shows.
    missing: bool,
    /// Rendered or source, as the reader chose for this very request.
    render: Option<bool>,
    route: Option<Route>,
    content: Content,
    copied: bool,
    copy_failed: bool,
    open_in: Entity<OpenIn>,
    _reading: Task<()>,
    _copying: Task<()>,
}

/// The list of files, from here or from the other computer.
enum Listing {
    Here(Held<FileListing>),
    There(Held<RemoteWorkspace>),
}

/// What the view knows of its session's folder. Another folder begins again.
struct Place {
    cwd: String,
    /// The name of the other computer it is on.
    host: Option<String>,
    explorer: Entity<Explorer>,
    column: Entity<SideColumn>,
    /// Asked for when the tab shows for the first time.
    listing: Option<(Listing, Subscription)>,
    _hears: Subscription,
}

pub struct Files {
    session: String,
    tab: Tab,
    /// In the dialog of a link: it shows files alone, and folders open in the side panel.
    dialog: bool,
    info: Option<SessionInfo>,
    place: Option<Place>,
    /// Before the session is known the wish waits here.
    wanted: Option<OpenFile>,
    opened: Option<Opened>,
    /// The same for a file on another computer.
    remote: Option<(OpenFile, Entity<RemoteDocument>, Entity<OpenIn>, [Subscription; 2])>,
    announced: Option<String>,
    /// The tab is called after the file it shows.
    status: Entity<Status>,
    visible: bool,
    explorer_open: bool,
    wrap: bool,
    download: Entity<Download>,
    watch: Option<Watch>,
    /// Holds the keyboard until there is a tree or a file.
    focus: FocusHandle,
    _hears: Vec<Subscription>,
}

/// The files of a session's folder, as another area may want them too: the mentions of the composer, the palette.
pub fn listing(session: &str, cwd: &str, cx: &mut App) -> Held<FileListing> {
    let id = session.to_string();
    query::query(
        format!("listing/{session}/{cwd}"),
        move |app| {
            let id = id.clone();
            async move { session_listing(app.state(), id).await }
        },
        cx,
    )
}

fn enabled(key: &str, cx: &App) -> bool {
    storage::get(key, cx).as_deref() != Some("false")
}

/// Whether files like this one show rendered: Markdown opens as source at first, everything else rendered.
fn prefers_rendered(path: &str, dialog: bool, cx: &App) -> bool {
    let Some(key) = rendered_key(path, dialog) else { return false };
    storage::get(key, cx).map_or(dialog || kind(path) != Kind::Markdown, |saved| saved == "true")
}

fn rendered_key(path: &str, dialog: bool) -> Option<&'static str> {
    if dialog && kind(path) == Kind::Markdown { Some(RENDER_MARKDOWN_IN_DIALOG) } else { kind(path).rendered() }
}

fn is_missing(error: &str) -> bool {
    error.contains("does not exist")
}

impl Files {
    pub fn new(session: String, pinned: Option<Tab>, window: &mut Window, cx: &mut Context<Files>) -> Files {
        let wanted = match &pinned {
            Some(Tab::File { path, line, column, preview, .. }) => Some(OpenFile { path: path.clone(), line: *line, column: *column, preview: *preview }),
            _ => None,
        };
        let sessions = data::sessions(cx);
        let changed = cx.observe_in(&*sessions, window, |view: &mut Files, _, window, cx| view.settle(window, cx));
        cx.on_release(|view, cx| {
            if let Some(opened) = view.opened.take() {
                opened.close(cx);
            }
        })
        .detach();
        let download = cx.new(|_| Download::new(session.clone()));
        let saving = cx.observe(&download, |_, _, cx| cx.notify());
        let mut view = Files {
            session,
            tab: pinned.unwrap_or(Tab::Files),
            dialog: false,
            info: None,
            place: None,
            wanted,
            opened: None,
            remote: None,
            announced: None,
            status: cx.new(|_| Status::default()),
            visible: false,
            explorer_open: enabled(EXPLORER_OPEN, cx),
            wrap: enabled(WRAP, cx),
            download,
            watch: None,
            focus: cx.focus_handle(),
            _hears: vec![changed, saving],
        };
        view.settle(window, cx);
        view
    }

    pub(super) fn in_dialog(session: String, tab: Tab, window: &mut Window, cx: &mut Context<Files>) -> Files {
        let mut view = Files::new(session, Some(tab), window, cx);
        (view.dialog, view.explorer_open) = (true, false);
        view
    }

    /// The file for a tab of the side panel, as it is seen here.
    pub(super) fn for_panel(&self, cx: &App) -> (String, Option<OpenFile>) {
        let file = self.shown_file().or(self.wanted.as_ref()).map(|file| {
            let shown = self.opened.as_ref().filter(|_| file.line.is_none() && kind(&file.path).rendered().is_some()).map(|_| self.rendered(cx));
            OpenFile { preview: shown.or(file.preview), ..file.clone() }
        });
        (self.session.clone(), file)
    }

    pub(super) fn name(&self) -> Option<SharedString> {
        self.shown_file().or(self.wanted.as_ref()).map(|file| file.path.clone().into())
    }

    /// The file takes the keyboard for a search in it, unless it has it already.
    pub(super) fn take_find(&self, window: &mut Window, cx: &mut Context<Files>) -> bool {
        let Some(opened) = &self.opened else { return false };
        let content = opened.focus_handle(cx);
        if content.contains_focused(window, cx) || opened.focus.contains_focused(window, cx) {
            return false;
        }
        content.focus(window, cx);
        true
    }

    /// Takes the session as the list has it now.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let Some(info) = data::session(&self.session, cx) else { return };
        let there = remote::place(&info);
        let (host, cwd) = there.map_or_else(|| (None, info.cwd.clone()), |(host, cwd)| (Some(host), cwd));
        self.info = Some(info);
        if self.place.as_ref().is_some_and(|place| place.cwd == cwd && place.host == host) {
            return;
        }
        let file = self.shown_file().cloned().or_else(|| self.wanted.take());
        self.clear(cx);
        self.watch = None;
        let explorer = cx.new(|cx| Explorer::new(self.session.clone(), cwd.clone(), host.is_some(), window, cx));
        let tree = explorer.clone();
        let column = cx.new(|cx| SideColumn::new("ade.files.explorerWidth", "Resize file explorer", 1., move |_, _| tree.clone().into_any_element(), cx));
        let hears = cx.subscribe_in(&explorer, window, |view, _, event: &explorer_view::Event, window, cx| match event {
            explorer_view::Event::Open(file) => view.navigate(Some(file.clone()), window, cx),
            explorer_view::Event::Refresh => view.refresh(window, cx),
        });
        self.place = Some(Place { cwd, host, explorer, column, listing: None, _hears: hears });
        if self.visible {
            self.list(window, cx);
        }
        if file.is_some() {
            self.navigate(file, window, cx);
        }
        cx.notify();
    }

    fn is_remote(&self) -> bool {
        self.place.as_ref().is_some_and(|place| place.host.is_some())
    }

    #[cfg(test)]
    pub fn text(&self, cx: &App) -> String {
        match &self.opened {
            Some(Opened { content: Content::Editor(editor, _), .. }) => editor.read(cx).contents(cx),
            _ => String::new(),
        }
    }

    fn shown_file(&self) -> Option<&OpenFile> {
        self.opened.as_ref().map(|opened| &opened.file).or(self.remote.as_ref().map(|(file, ..)| file))
    }

    /// Asks for the files, again when they were asked for before.
    fn list(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let session = self.session.clone();
        let Some(place) = &mut self.place else { return };
        match &place.listing {
            Some((Listing::Here(held), _)) => held.clone().update(cx, |query, cx| query.refetch(cx)),
            Some((Listing::There(held), _)) => held.clone().update(cx, |query, cx| query.refetch(cx)),
            None if place.host.is_none() => {
                let held = listing(&session, &place.cwd, cx);
                let heard = cx.observe_in(&*held, window, |view, _, window, cx| view.listed(window, cx));
                // Another view may have asked for it a while ago.
                if held.data(cx).is_some() || held.error(cx).is_some() {
                    held.update(cx, |query, cx| query.refetch(cx));
                }
                place.listing = Some((Listing::Here(held), heard));
            }
            None => {
                let (key, id) = (format!("remote-listing/{session}/{}/{}", place.host.as_deref().unwrap_or_default(), place.cwd), session.clone());
                let held = query::query(
                    key,
                    move |app| {
                        let id = id.clone();
                        async move { remote_workspace(app, id).await }
                    },
                    cx,
                )
                .fresh_for(Duration::from_secs(30), cx);
                let heard = cx.observe_in(&*held, window, |view, _, window, cx| view.listed(window, cx));
                if held.data(cx).is_some() || held.error(cx).is_some() {
                    held.update(cx, |query, cx| query.refetch(cx));
                }
                place.listing = Some((Listing::There(held), heard));
            }
        }
        self.listed(window, cx);
    }

    /// Gives the tree what the host said, and hears of changes while there is a folder to hear of.
    fn listed(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let Some(place) = &self.place else { return };
        let (files, error, loading) = match &place.listing {
            Some((Listing::Here(held), _)) => {
                let files = held.data(cx).map(|list| explorer_view::Files { paths: list.paths.iter().chain(&list.folders).cloned().collect(), changes: list.changes.clone() });
                (files, held.error(cx).cloned(), held.read(cx).loading)
            }
            Some((Listing::There(held), _)) => {
                let files = held.data(cx).map(|list| explorer_view::Files { paths: list.paths.clone(), changes: list.changes.clone() });
                (files, held.error(cx).cloned(), held.read(cx).loading)
            }
            None => return,
        };
        let hears = self.visible && place.host.is_none() && error.is_none();
        if let (Some(files), Some(opened)) = (&files, &self.opened)
            && let Content::Editor(editor, _) = &opened.content
        {
            let uncommitted = is_uncommitted(files, &opened.file.path);
            editor.update(cx, |editor, cx| editor.set_uncommitted(uncommitted, cx));
        }
        place.explorer.update(cx, |explorer, cx| {
            (explorer.refreshing, explorer.error) = (loading, error);
            if let Some(files) = files {
                explorer.set_files(Rc::new(files), cx);
            }
            cx.notify();
        });
        if !hears {
            self.watch = None;
        } else if self.watch.is_none() {
            self.watch = Some(Watch::new(&self.session, window, cx, |view: &mut Files, window, cx| {
                query::invalidate(&format!("listing/{}/", view.session), cx);
                view.changed(window, cx);
            }));
            // What changed while nobody listened is not known.
            self.changed(window, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        self.list(window, cx);
        self.changed(window, cx);
    }

    /// Something in the folder is new: the file that shows may be it.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let Some(opened) = &self.opened else { return };
        if let Content::Editor(editor, _) = &opened.content {
            editor.update(cx, |editor, cx| editor.reread(cx));
        }
        self.look_at(window, cx);
    }

    /// Shows another file, or for None the tree alone.
    fn navigate(&mut self, file: Option<OpenFile>, window: &mut Window, cx: &mut Context<Files>) {
        if self.place.is_none() {
            self.wanted = file;
            return;
        }
        // A tab in view takes a keyboard that nothing has, too.
        let free = self.visible && !window.has_focus();
        let had_keyboard = free || self.focus_handle(cx).contains_focused(window, cx) || self.opened.as_ref().is_some_and(|opened| opened.focus.contains_focused(window, cx));
        let same = file.as_ref().is_some_and(|file| self.shown_file().is_some_and(|shown| shown.path == file.path));
        match file {
            // The dialog has no tree to go back to.
            None if self.dialog => return window.defer(cx, super::dialog::close),
            None => self.clear(cx),
            Some(file) if same => self.point(file, window, cx),
            Some(file) => {
                self.clear(cx);
                if self.is_remote() { self.open_there(file, window, cx) } else { self.open_here(file, window, cx) }
            }
        }
        let path = self.shown_file().map(|file| file.path.clone());
        if let Some(place) = &self.place {
            place.explorer.update(cx, |explorer, cx| explorer.select(path.as_deref(), cx));
        }
        if path != self.announced {
            if self.tab == Tab::Files {
                let tip = path.clone().map(SharedString::from);
                let title = path.as_ref().and_then(|path| path.rsplit('/').next()).map(|name| SharedString::from(name.to_string()));
                self.status.update(cx, |status, cx| {
                    (status.title, status.tip) = (title, tip);
                    cx.notify();
                });
            }
            self.announced = path;
            go(Go::FileShown { tab: self.tab.clone(), owner: self.session.clone(), file: self.shown_file().cloned() }, window, cx);
        }
        // The tree beside a file keeps the keyboard; what went away gives it to what came in its place.
        if had_keyboard {
            self.take_keyboard(window, cx);
        }
        cx.notify();
    }

    /// An editor gets the keyboard for a link to a line alone: a file that was only opened must not take the next key as text.
    fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Files>) {
        match &self.opened {
            Some(opened) if opened.file.line.is_none() => opened.focus.focus(window, cx),
            _ => self.focus_handle(cx).focus(window, cx),
        }
    }

    fn clear(&mut self, cx: &mut Context<Files>) {
        if let Some(opened) = self.opened.take() {
            opened.close(cx);
        }
        self.remote = None;
    }

    /// The same file again, at another line or rendered.
    fn point(&mut self, file: OpenFile, window: &mut Window, cx: &mut Context<Files>) {
        if let Some((shown, document, open_in, _)) = &mut self.remote {
            *shown = file.clone();
            open_in.update(cx, |open_in, _| open_in.file = file.clone());
            document.update(cx, |document, cx| document.reveal(file, cx));
            return;
        }
        let Some(opened) = &mut self.opened else { return };
        (opened.file, opened.render) = (file.clone(), None);
        opened.open_in.update(cx, |open_in, _| open_in.file = file.clone());
        match &opened.content {
            Content::Editor(editor, _) => editor.update(cx, |editor, cx| editor.reveal(file, true, cx)),
            Content::Text(view) if opened.route == Some(Route::Text) => view.update(cx, |view, cx| view.go_to(file.line, cx)),
            _ => {}
        }
        self.show_route(window, cx);
    }

    fn open_in(&self, file: &OpenFile, on_remote: bool, cx: &mut Context<Files>) -> Entity<OpenIn> {
        let (session, file) = (self.session.clone(), file.clone());
        cx.new(|cx| {
            let mut open_in = OpenIn::new(session, on_remote, Mode::Toolbar, cx);
            (open_in.file, open_in.executable) = (file, !on_remote);
            open_in
        })
    }

    fn open_there(&mut self, file: OpenFile, window: &mut Window, cx: &mut Context<Files>) {
        let Some(info) = &self.info else { return };
        let open_in = self.open_in(&file, true, cx);
        let document = cx.new(|cx| RemoteDocument::new(info, file.clone(), cx));
        let closes = cx.subscribe_in(&document, window, |view, _, event: &remote::Event, window, cx| match event {
            remote::Event::Close => view.navigate(None, window, cx),
        });
        let changed = cx.observe(&document, |_, _, cx| cx.notify());
        document.update(cx, |document, cx| document.show(self.visible, cx));
        self.remote = Some((file, document, open_in, [closes, changed]));
    }

    fn open_here(&mut self, file: OpenFile, window: &mut Window, cx: &mut Context<Files>) {
        let open_in = self.open_in(&file, false, cx);
        self.opened = Some(Opened {
            file,
            focus: cx.focus_handle(),
            stat: None,
            error: None,
            missing: false,
            render: None,
            route: None,
            content: Content::None,
            copied: false,
            copy_failed: false,
            open_in,
            _reading: Task::ready(()),
            _copying: Task::ready(()),
        });
        self.look_at(window, cx);
    }

    /// Asks the disk what the file is now.
    fn look_at(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let Some(opened) = &mut self.opened else { return };
        let (id, path) = (self.session.clone(), opened.file.path.clone());
        let looking = host::call(move |app| async move { preview_stat(app.state(), id, path).await }, cx);
        opened._reading = cx.spawn_in(window, async move |this, cx| {
            let looked = looking.await;
            let _ = this.update_in(cx, |view, window, cx| view.looked(looked, window, cx));
        });
    }

    fn looked(&mut self, looked: Result<PreviewStat, String>, window: &mut Window, cx: &mut Context<Files>) {
        let Some(opened) = &mut self.opened else { return };
        cx.notify();
        let stat = match looked {
            Ok(stat) => Rc::new(stat),
            Err(error) => {
                opened.missing = is_missing(&error);
                opened.error = Some(error.into());
                return self.show_route(window, cx);
            }
        };
        if stat.directory {
            // The link of a folder leads into the tree.
            return self.open_folder(&stat.path, window, cx);
        }
        opened.open_in.update(cx, |open_in, cx| {
            open_in.executable = stat.executable;
            cx.notify();
        });
        let before = opened.stat.replace(stat.clone());
        let failed = opened.error.take().is_some();
        opened.missing = false;
        let route = opened.route;
        self.show_route(window, cx);
        let Some(opened) = &self.opened else { return };
        let Some(before) = before.filter(|_| opened.route == route) else { return };
        let same = before.modified_ms == stat.modified_ms && (before.size == stat.size || opened.route.is_some_and(Route::keeps));
        if same && !failed {
            return;
        }
        match &opened.content {
            Content::Text(view) => Handle::reload(view, stat, window, cx),
            Content::Preview(view) => view.reload(stat, window, cx),
            Content::Editor(..) | Content::None => {}
        }
    }

    fn rendered(&self, cx: &App) -> bool {
        let Some(opened) = &self.opened else { return false };
        let file = &opened.file;
        let wish = opened.render.unwrap_or_else(|| file.preview == Some(true) || file.line.is_none() && prefers_rendered(&file.path, self.dialog, cx));
        wish && opened.stat.as_ref().is_some_and(|stat| renderable(&file.path, stat.size))
    }

    /// Makes the view the file needs now, unless it is there.
    fn show_route(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let rendered = self.rendered(cx);
        let Some(opened) = &mut self.opened else { return };
        let route = match &opened.stat {
            Some(stat) => Some(Route::of(&opened.file.path, stat.size, stat.binary, rendered)),
            // An absent file can still have an edit from before.
            None => opened.missing.then_some(Route::Editor),
        };
        if opened.route == route {
            return;
        }
        let had_keyboard = opened.focus_handle(cx).contains_focused(window, cx) || opened.focus.contains_focused(window, cx);
        std::mem::replace(&mut opened.content, Content::None).close(cx);
        opened.route = route;
        let Some(route) = route else { return };
        let content = self.make(route, window, cx);
        let Some(opened) = &mut self.opened else { return };
        opened.content = content;
        if had_keyboard {
            self.take_keyboard(window, cx);
        }
        cx.notify();
    }

    fn make(&mut self, route: Route, window: &mut Window, cx: &mut Context<Files>) -> Content {
        let Some(opened) = &self.opened else { return Content::None };
        let (file, focus) = (opened.file.clone(), opened.focus.clone());
        if route == Route::Editor {
            let (session, wrap) = (self.session.clone(), self.wrap);
            let uncommitted = match self.place.as_ref().and_then(|place| place.listing.as_ref()) {
                Some((Listing::Here(held), _)) => held.data(cx).is_some_and(|list| matches!(list.changes.get(&file.path).map(String::as_str), Some("U" | "A"))),
                _ => false,
            };
            let editor = cx.new(|cx| FileEditor::new(session, file, None, wrap, focus, window, cx));
            editor.update(cx, |editor, cx| editor.set_uncommitted(uncommitted, cx));
            let closes = cx.subscribe_in(&editor, window, |view, _, event: &editor::Event, window, cx| match event {
                editor::Event::Close => view.navigate(None, window, cx),
            });
            return Content::Editor(editor, closes);
        }
        let Some(stat) = opened.stat.clone() else { return Content::None };
        let this = cx.weak_entity();
        let open: view::OpenPath = Rc::new(move |file, window, cx| {
            let _ = this.update(cx, |view, cx| view.navigate(Some(file), window, cx));
        });
        let line = file.line;
        let source = Source { session: self.session.clone(), stat, open, focus };
        let separator = delimiter(source.path());
        Content::Preview(match route {
            Route::Image => Rc::new(cx.new(|cx| image::ImageView::new(source, cx))),
            Route::Media => Rc::new(cx.new(|cx| page::MediaView::new(source, cx))),
            Route::Pdf => Rc::new(cx.new(|cx| pdf_view::PdfView::new(source, window, cx))),
            Route::Font => Rc::new(cx.new(|cx| font::FontView::new(source, cx))),
            Route::Notebook | Route::Markdown => Rc::new(cx.new(|cx| markdown::DocumentView::new(source, window, cx))),
            Route::Database => Rc::new(cx.new(|cx| database_view::DatabaseView::new(source, cx))),
            Route::Archive => Rc::new(cx.new(|cx| archive::ArchiveView::new(source, cx))),
            Route::Document => Rc::new(cx.new(|cx| document_view::DocumentView::new(source, window, cx))),
            Route::Html => Rc::new(cx.new(|cx| page::HtmlView::new(source, cx))),
            Route::Mermaid => Rc::new(cx.new(|cx| mermaid::MermaidView::new(source, cx))),
            Route::Hex => Rc::new(cx.new(|cx| hex::HexView::new(source, cx))),
            Route::Table => return Content::Text(cx.new(|cx| TextView::new(source, separator, None, None, window, cx))),
            Route::Text => return Content::Text(cx.new(|cx| TextView::new(source, None, line, None, window, cx))),
            Route::TooLarge | Route::Editor => return Content::None,
        })
    }

    /// Back to the tree, with this folder and all it is in open.
    fn open_folder(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Files>) {
        if self.dialog {
            let path = if folder.is_empty() { "." } else { folder };
            return go(Go::File { owner: self.session.clone(), file: OpenFile { path: path.into(), ..OpenFile::default() } }, window, cx);
        }
        if let Some(place) = &self.place {
            place.explorer.update(cx, |explorer, cx| explorer.reveal(folder, cx));
        }
        self.navigate(None, window, cx);
    }

    fn toggle_rendered(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        let next = !self.rendered(cx);
        let Some(opened) = &mut self.opened else { return };
        opened.render = Some(next);
        if let Some(key) = rendered_key(&opened.file.path, self.dialog) {
            storage::set(key, next.to_string(), cx);
        }
        self.show_route(window, cx);
        cx.notify();
    }

    fn toggle_wrap(&mut self, window: &mut Window, cx: &mut Context<Files>) {
        self.wrap = !self.wrap;
        storage::set(WRAP, self.wrap.to_string(), cx);
        let wrap = self.wrap;
        if let Some(Opened { content: Content::Editor(editor, _), .. }) = &self.opened {
            editor.update(cx, |editor, cx| editor.set_wrap(wrap, window, cx));
        }
        cx.notify();
    }

    fn toggle_explorer(&mut self, cx: &mut Context<Files>) {
        self.explorer_open = !self.explorer_open;
        if !self.dialog {
            storage::set(EXPLORER_OPEN, self.explorer_open.to_string(), cx);
        }
        cx.notify();
    }

    /// Copies what is on the disk, not what an editor holds.
    fn copy(&mut self, cx: &mut Context<Files>) {
        let session = self.session.clone();
        let Some(opened) = &mut self.opened else { return };
        let Some(stat) = opened.stat.clone() else { return };
        opened.copy_failed = false;
        cx.notify();
        opened._copying = cx.spawn(async move |this, cx| {
            let read = view::read(&session, &stat.path, stat.size, |_, _| (), cx).await;
            let set = |view: &mut Files, copied: bool, failed: bool, cx: &mut Context<Files>| {
                if let Some(opened) = &mut view.opened {
                    (opened.copied, opened.copy_failed) = (copied, failed);
                    cx.notify();
                }
            };
            let copied = this.update(cx, |view, cx| {
                let copied = read.as_ref().is_ok_and(|bytes| {
                    let text = String::from_utf8_lossy(bytes);
                    clipboard::copy(text.strip_prefix('\u{feff}').unwrap_or(&text), cx)
                });
                set(view, copied, !copied, cx);
                copied
            });
            if matches!(copied, Ok(true)) {
                cx.background_executor().timer(COPIED).await;
                let _ = this.update(cx, |view, cx| set(view, false, false, cx));
            }
        });
    }

    fn crumbs(&self, file: &str, window: &mut Window, cx: &mut Context<Files>) -> AnyElement {
        let root = self.place.as_ref().map(|place| project_name(&place.cwd)).unwrap_or_default();
        let crumbs = breadcrumbs(&root, file);
        let count = crumbs.len();
        let (over, strong, muted, secondary) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_muted, look(cx).text_secondary);
        let items: Vec<_> = crumbs
            .into_iter()
            .enumerate()
            .map(|(index, Crumb { label, path })| {
                let last = index + 1 == count;
                let mut item = div().flex().min_w_0().items_center().gap(px(2.));
                // The folders give way before the name of the file does.
                item.style().flex_shrink = Some(if last { 1. } else { 2. });
                let label = SharedString::from(label);
                let mark = (index > 0).then(|| div().flex_none().text_color(muted).child(icon("chevron-right", 12.)));
                let name = if last {
                    let name = div().id("here").min_w_0().truncate().child(label);
                    tooltip::title(name, SharedString::from(file.to_string())).into_any_element()
                } else {
                    let focus = window.use_keyed_state(("crumb", index), cx, |_, cx| cx.focus_handle()).read(cx).clone();
                    let ring = focus_visible(&focus, window).then(|| focus_ring(px(4.), -1., 1., cx));
                    base::Button::new(("crumb", index))
                        .track_focus(&focus)
                        .accessibility_label(label.clone())
                        .relative()
                        .min_w_0()
                        .rounded(px(4.))
                        .px(px(2.))
                        .text_color(secondary)
                        .hover(move |style| style.bg(over).text_color(strong))
                        .on_click(cx.listener(move |view, _, window, cx| view.open_folder(&path, window, cx)))
                        .child(div().min_w_0().truncate().child(label))
                        .children(ring)
                        .into_any_element()
                };
                item.children(mark).child(name)
            })
            .collect();
        let row = text(div(), 400, 12., 16.).flex().min_w_0().items_center().gap(px(2.)).children(items);
        div().id("crumbs").role(Role::Navigation).aria_label(tr("Breadcrumbs", cx)).flex_1().min_w_0().overflow_hidden().child(row).into_any_element()
    }

    /// The row over a file: a line of its own in a dialog, close to the tabs in the panel.
    fn subheader(&self, cx: &App) -> Div {
        let row = div().flex().flex_none().min_w_0().items_center().gap(px(8.)).px(px(12.));
        if self.dialog { row.h(px(40.)).border_b_1().border_color(look(cx).border_subtle) } else { row.h(px(28.)).mb(px(12.)) }
    }

    fn toolbar(&self, opened: &Opened, window: &mut Window, cx: &mut Context<Files>) -> AnyElement {
        let path = opened.file.path.clone();
        let (own, rendered, ok) = (kind(&path), self.rendered(cx), opened.error.is_none());
        let stat = opened.stat.as_deref();
        let textual = stat.is_some_and(|stat| !stat.binary) && !matches!(own, Kind::Image | Kind::Video | Kind::Audio | Kind::Pdf | Kind::Font | Kind::Archive | Kind::Sqlite);
        let copies = textual && ok && stat.is_some_and(|stat| stat.size <= EDITOR_LIMIT);
        let mut tools: Vec<AnyElement> = Vec::new();
        if copies && !rendered && own != Kind::Notebook {
            let label = if self.wrap { "Disable word wrap" } else { "Enable word wrap" };
            tools.push(Tool::new("wrap", "redo-2", label, cx).small().pressed(self.wrap).on_click(cx.listener(|view, _, window, cx| view.toggle_wrap(window, cx))).into_any_element());
        }
        if stat.is_some_and(|stat| renderable(&path, stat.size)) {
            let label = render_label(own, rendered);
            let tool = Tool::new("render", if rendered { "file-text" } else { "eye" }, label, cx).small().pressed(rendered);
            tools.push(tool.on_click(cx.listener(|view, _, window, cx| view.toggle_rendered(window, cx))).into_any_element());
        }
        if copies {
            let (glyph, label) = if opened.copied { ("check", "Copied") } else { ("copy", "Copy contents") };
            tools.push(Tool::new("copy", glyph, label, cx).small().on_click(cx.listener(|view, _, _, cx| view.copy(cx))).into_any_element());
        }
        if copies && own == Kind::Html {
            let (owner, file) = (self.session.clone(), OpenFile { path: path.clone(), ..OpenFile::default() });
            let browse = Tool::new("browse", "globe", "Open file in preview browser", cx).small();
            tools.push(browse.on_click(move |_, window, cx| go(Go::FileTab { owner: owner.clone(), file: file.clone(), document: true }, window, cx)).into_any_element());
        }
        if ok
            && own != Kind::Pdf
            && let Some(stat) = stat
        {
            tools.push(Download::button(&self.download, stat.path.clone(), cx));
        }
        let (glyph, label) = if self.explorer_open { ("panel-right-close", "Hide file explorer") } else { ("panel-right-open", "Show file explorer") };
        let explorer = Tool::new("explorer", glyph, label, cx).small().pressed(self.explorer_open).on_click(cx.listener(|view, _, _, cx| view.toggle_explorer(cx)));
        let back = (!self.dialog).then(|| Tool::new("back", "chevron-left", "Back to the files", cx).small().on_click(cx.listener(|view, _, window, cx| view.navigate(None, window, cx))));
        self.subheader(cx)
            .children(back)
            .child(self.crumbs(&path, window, cx))
            .child(div().flex().flex_none().items_center().gap(px(4.)).child(opened.open_in.clone()).children(tools).child(explorer))
            .into_any_element()
    }

    fn content(&self, opened: &Opened, cx: &App) -> AnyElement {
        match &opened.content {
            Content::Editor(editor, _) => editor.clone().into_any_element(),
            // What it was may not be read any more; it comes back with the file.
            _ if opened.error.is_some() => div().size_full().track_focus(&opened.focus).children(opened.error.clone().map(|error| failure(error, cx))).into_any_element(),
            Content::Text(view) => view.clone().into_any_element(),
            Content::Preview(view) => view.view().into_any_element(),
            Content::None => {
                let note = match opened.route {
                    Some(Route::TooLarge) => failure(tr_with("{path} is over 256 MiB, too large to preview here. Open it in an editor or reveal it.", &[("path", &opened.file.path)], cx), cx),
                    _ => waiting(tr("Loading…", cx), cx),
                };
                div().size_full().track_focus(&opened.focus).child(note).into_any_element()
            }
        }
    }

    fn here(&self, opened: &Opened, place: &Place, window: &mut Window, cx: &mut Context<Files>) -> AnyElement {
        let toolbar = self.toolbar(opened, window, cx);
        let failed = opened.copy_failed.then(|| {
            let line = tr("Could not copy the file contents. Try again.", cx);
            text(div(), 400, 12., 16.).id("copy-failed").role(Role::Alert).aria_label(line.clone()).px(px(8.)).text_color(look(cx).danger).child(line)
        });
        let column = place.column.clone();
        // The tree beside the file may not take the file's room, and that is known only once the row has its width.
        let measure = canvas(
            {
                let column = column.clone();
                move |bounds, window, cx| {
                    let room = f32::from(bounds.size.width);
                    if column.read(cx).room != room {
                        window.on_next_frame(move |_, cx| {
                            column.update(cx, |column, cx| {
                                column.room = room;
                                cx.notify();
                            });
                        });
                    }
                }
            },
            |_, (), _, _| (),
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(toolbar)
            .children(failed)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(measure.absolute().size_full())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            // Two fingers over a preview are its own; an editor keeps them where a line goes on.
                            .map(|pane| if matches!(opened.route, None | Some(Route::Editor)) { pane } else { sideways::owns(pane) })
                            .child(self.content(opened, cx)),
                    )
                    .children(self.explorer_open.then_some(column)),
            )
            .child(self.download.clone())
            .into_any_element()
    }

    fn there(&self, host: &str, place: &Place, cx: &mut Context<Files>) -> AnyElement {
        let list = match &place.listing {
            Some((Listing::There(held), _)) => held.data(cx).cloned(),
            _ => None,
        };
        let granted = match &self.remote {
            Some((_, document, ..)) => document.read(cx).editable,
            None => list.as_ref().is_some_and(|list| list.permissions.iter().any(|own| own == PERMISSION)),
        };
        let host = if host == "Remote workspace" { tr(host, cx) } else { SharedString::from(host.to_string()) };
        let secondary = look(cx).text_secondary;
        let (name, tip) = match &self.remote {
            Some((file, ..)) => (SharedString::from(format!("{host} / {}", file.path)), SharedString::from(file.path.clone())),
            None => (host.clone(), host),
        };
        let back =
            (self.remote.is_some() && !self.dialog).then(|| Tool::new("back", "chevron-left", "Back to the files", cx).on_click(cx.listener(|view, _, window, cx| view.navigate(None, window, cx))));
        let open_in = self.remote.as_ref().map(|(_, _, open_in, _)| open_in.clone());
        let header = text(self.subheader(cx), 400, 12., 16.)
            .children(back)
            .child(tooltip::title(div().id("host").flex_1().min_w_0().truncate().child(name), tip))
            .child(div().flex_none().text_color(secondary).child(tr(if granted { "Editing on host" } else { "Read-only" }, cx)))
            .children(open_in);
        let truncated = self.remote.is_none() && list.is_some_and(|list| list.truncated);
        let note = truncated.then(|| {
            let line = tr("Showing the first 5,000 remote files.", cx);
            text(div(), 400, 12., 16.).id("truncated").role(Role::Note).aria_label(line.clone()).flex_none().px(px(12.)).py(px(4.)).text_color(secondary).child(line)
        });
        let content = match &self.remote {
            Some((_, document, ..)) => document.clone().into_any_element(),
            None => place.explorer.clone().into_any_element(),
        };
        div().flex().flex_col().size_full().min_h_0().child(header).children(note).child(div().flex_1().min_h_0().child(content)).into_any_element()
    }
}

fn is_uncommitted(files: &explorer_view::Files, path: &str) -> bool {
    matches!(files.changes.get(path).map(String::as_str), Some("U" | "A"))
}

fn render_label(kind: Kind, rendered: bool) -> &'static str {
    match (kind, rendered) {
        (Kind::Html, true) => "Show HTML source",
        (Kind::Html, false) => "Show rendered page",
        (Kind::Markdown, true) => "Show markdown source",
        (Kind::Markdown, false) => "Show rendered Markdown",
        (Kind::Mermaid, true) => "Show Mermaid source",
        (Kind::Mermaid, false) => "Show rendered diagram",
        (_, true) => "Show source",
        (_, false) => "Show table",
    }
}

impl Content {
    /// An editor saves what is left before it goes.
    fn close(self, cx: &mut App) {
        if let Content::Editor(editor, _) = self {
            FileEditor::close(&editor, cx);
        }
    }
}

impl Opened {
    fn close(self, cx: &mut App) {
        self.content.close(cx);
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.content {
            Content::Editor(editor, _) => editor.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Focusable for Files {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (&self.opened, &self.remote, &self.place) {
            (Some(opened), ..) => opened.focus_handle(cx),
            (_, Some((_, document, ..)), _) => document.focus_handle(cx),
            (.., Some(place)) => place.explorer.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl TabContent for Files {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }

    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Files>) -> bool {
        match ask {
            Ask::File(file) => {
                self.navigate(Some(file), window, cx);
                true
            }
            _ => false,
        }
    }

    fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Files>) {
        self.visible = shown;
        if let Some((_, document, ..)) = &self.remote {
            document.update(cx, |document, cx| document.show(shown, cx));
        }
        if shown {
            self.list(window, cx);
        } else {
            self.watch = None;
        }
    }
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Files>) -> impl IntoElement {
        let content = match (&self.place, &self.opened) {
            (None, _) => waiting(tr("Loading…", cx), cx),
            (Some(place), _) if place.host.is_some() => self.there(place.host.as_deref().unwrap_or_default(), place, cx),
            (Some(place), Some(opened)) => self.here(opened, place, window, cx),
            (Some(place), None) => place.explorer.clone().into_any_element(),
        };
        let name = if matches!(self.tab, Tab::File { .. }) { "file" } else { "files" };
        div().id("files").data("testid", name).size_full().min_h_0().when(self.place.is_none(), |frame| frame.track_focus(&self.focus)).child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_gets_the_view_of_its_kind() {
        let route = |path, size, binary, rendered| Route::of(path, size, binary, rendered);
        assert_eq!(
            [route("a.png", 1, true, false), route("a.mp4", 1, true, false), route("a.pdf", 1, true, false), route("a.woff2", 1, true, false)],
            [Route::Image, Route::Media, Route::Pdf, Route::Font]
        );
        assert_eq!([route("a.zip", 1, true, false), route("a.docx", 1, true, false), route("a.db", 1, true, false)], [Route::Archive, Route::Document, Route::Database]);
        assert_eq!([route("a.ipynb", 1, false, false), route("a.ipynb", 1, true, false)], [Route::Notebook, Route::Hex]);
        assert_eq!([route("a.md", 1, false, true), route("a.md", 1, false, false), route("a.md", 1, true, false)], [Route::Markdown, Route::Editor, Route::Hex]);
        assert_eq!(
            [route("a.html", 1, false, true), route("a.mmd", 1, false, true), route("a.csv", 1, false, true), route("a.csv", 1, false, false)],
            [Route::Html, Route::Mermaid, Route::Table, Route::Editor]
        );
        assert_eq!(
            [route("a.rs", EDITOR_LIMIT, false, false), route("a.rs", EDITOR_LIMIT + 1, false, false), route("a.rs", LARGE_TEXT_MAX + 1, false, false)],
            [Route::Editor, Route::Text, Route::TooLarge]
        );
        assert!(Route::Media.keeps() && !Route::Image.keeps());
    }
}
