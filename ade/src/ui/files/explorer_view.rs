//! The file tree of the Files tab (`file-explorer-pane.tsx`): the git status of each row and folder, a filter, the file
//! menu, rows dragged into the composer as mentions and files of other apps dropped into a folder.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ade_host::file_preview::preview_stat;
use ade_host::files::import_files;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnimationExt as _, AnyElement, App, Bounds, Context, CursorStyle, Div, DragMoveEvent, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Render, Role, SharedString, Stateful, Subscription, Task, WeakEntity, Window, base, div, point, px, size,
};

use super::download::Download;
use super::editors::{self, Action};
use super::explorer::{dragged, filter, folder_statuses, mention, status_label};
use super::kind::{Kind, kind};
use super::view::Tool;
use crate::clipboard;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{Look, fade, look, mix, mono_family, page, page_width, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::context_menu::asked_by;
use crate::ui::kit::input::InputState;
use crate::ui::kit::menu::{Item, Items, Menu};
use crate::ui::kit::placeholder::tinted;
use crate::ui::kit::tooltip::title;
use crate::ui::kit::tree_view::{self, Node, TreeView};
use crate::ui::kit::{focus_ring, focus_visible, press};
use crate::ui::nav::{Go, Insert, OpenFile, go};

/// How long files of another app hang over a closed folder until it opens.
const HOVERED: Duration = Duration::from_millis(600);

/// Rows of the tree on their way to a composer, which puts `mentions` at the end of its draft (`explorer::mention_suffix`).
#[derive(Clone)]
pub struct FileDrag {
    path: SharedString,
    tree: WeakEntity<TreeView>,
}

impl FileDrag {
    /// The row alone, or every chosen row when it is one of them.
    pub fn mentions(&self, cx: &App) -> String {
        let picked = self.tree.read_with(cx, |tree, _| tree.picked()).unwrap_or_default();
        dragged(&self.path, &picked.iter().map(ToString::to_string).collect::<Vec<_>>())
    }
}

/// What follows the pointer.
struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Ghost>) -> impl IntoElement {
        let look = look(cx);
        text(div(), 400, 12., 12.)
            .flex()
            .h(px(24.))
            .max_w(px(256.))
            .items_center()
            .rounded(radius::MD)
            .bg(look.surface_raised)
            .px(px(8.))
            .opacity(0.8)
            .text_color(look.foreground)
            .child(div().truncate().child(self.0.clone()))
    }
}

/// The files of the session's folder, as its host lists them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Files {
    pub paths: Vec<String>,
    /// The letter of `git status` for each changed path.
    pub changes: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open(OpenFile),
    Refresh,
}

/// What the rows need to know as they draw.
#[derive(Default)]
struct Dressing {
    statuses: HashMap<String, String>,
    /// The folder that files of another app would go to, "" for the root.
    drop: Option<String>,
    /// Where the rows are, for a menu a key opens.
    rows: HashMap<SharedString, Bounds<Pixels>>,
}

/// The row a menu is about. A program is never opened by its own app, and until the host has looked every file counts as
/// one.
struct Target {
    path: String,
    directory: Option<bool>,
    executable: bool,
    error: Option<SharedString>,
}

pub struct Explorer {
    session: String,
    cwd: String,
    remote: bool,
    pub refreshing: bool,
    /// Why there is no list.
    pub error: Option<SharedString>,
    files: Rc<Files>,
    shown: Vec<String>,
    /// Every folder of the shown files.
    folders: HashSet<SharedString>,
    expanded: HashSet<SharedString>,
    query: String,
    input: Entity<InputState>,
    tree: Entity<TreeView>,
    dressing: Rc<RefCell<Dressing>>,
    /// The folder under the pointer, before every row has said whether it is theirs.
    over: Rc<Cell<Option<SharedString>>>,
    menu: Option<Bounds<Pixels>>,
    /// Whether that menu is open: closed it stays, so that it can fade and give the keyboard back to the tree.
    asks: bool,
    target: Option<Target>,
    failure: Option<SharedString>,
    copies: usize,
    download: Entity<Download>,
    _looking: Task<()>,
    _opening: Task<()>,
    _hears: [Subscription; 4],
}

impl EventEmitter<Event> for Explorer {}

impl Focusable for Explorer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tree.focus_handle(cx)
    }
}

/// The folder a drop on this row goes to: the folder itself, or the one the file is in.
fn folder_of(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..=at])
}

/// The ids of a folder and of all it is in.
fn with_parents(folder: &str) -> Vec<SharedString> {
    folder.match_indices('/').map(|(at, _)| folder[..=at].to_string().into()).collect()
}

fn status_color(status: &str, look: &Look) -> gpui_kit::Hsla {
    match status {
        "A" | "U" => look.success,
        "M" => look.warning,
        "D" | "!" => look.danger,
        _ => look.text_secondary,
    }
}

impl Explorer {
    pub fn new(session: String, cwd: String, remote: bool, window: &mut Window, cx: &mut Context<Explorer>) -> Explorer {
        let placeholder = tr("Search files", cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let dressing: Rc<RefCell<Dressing>> = Rc::default();
        let over: Rc<Cell<Option<SharedString>>> = Rc::default();
        let project = project_name(&cwd);
        let (this, dress, pointed) = (cx.weak_entity(), dressing.clone(), over.clone());
        let tree = cx.new(|cx| {
            let own = cx.weak_entity();
            TreeView::new(tr_with("{project} files", &[("project", &project)], cx), move |row, node, window, cx| dressed(row, node, &this, &own, &dress, &pointed, window, cx), cx)
        });
        let typed = cx.subscribe(&input, |view: &mut Explorer, input, event: &kit::InputEvent, cx| {
            if matches!(event, kit::InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                if query != view.query {
                    view.query = query;
                    view.lay(cx);
                }
            }
        });
        let chosen = cx.subscribe(&tree, |view: &mut Explorer, _, event: &tree_view::Event, cx| match event {
            tree_view::Event::Open(path) => cx.emit(Event::Open(OpenFile { path: path.to_string(), ..OpenFile::default() })),
            tree_view::Event::Expanded(open) => {
                // While a filter shows its matches every folder stays open.
                if view.filtering() {
                    view.unfold(cx);
                } else {
                    view.expanded = open.clone();
                    cx.notify();
                }
            }
        });
        let download = cx.new(|_| Download::new(session.clone()));
        let saved = cx.observe(&download, |_, _, cx| cx.notify());
        let found = editors::installed(cx);
        let found = crate::query::watch(&found, cx);
        Explorer {
            session,
            cwd,
            remote,
            refreshing: false,
            error: None,
            files: Rc::default(),
            shown: Vec::new(),
            folders: HashSet::new(),
            expanded: HashSet::new(),
            query: String::new(),
            input,
            tree,
            dressing,
            over,
            menu: None,
            asks: false,
            target: None,
            failure: None,
            copies: 0,
            download,
            _looking: Task::ready(()),
            _opening: Task::ready(()),
            _hears: [typed, chosen, saved, found],
        }
    }

    pub fn set_files(&mut self, files: Rc<Files>, cx: &mut Context<Explorer>) {
        if *self.files != *files {
            self.dressing.borrow_mut().statuses = folder_statuses(&files.changes).into_iter().chain(files.changes.clone()).collect();
            self.files = files;
            self.lay(cx);
        }
    }

    /// The file beside the tree: its row is the chosen one.
    pub fn select(&mut self, path: Option<&str>, cx: &mut Context<Explorer>) {
        self.tree.update(cx, |tree, cx| tree.pick(path.map(|path| path.to_string().into()), cx));
    }

    /// Opens a folder with everything it is in; the empty one is the session's own.
    pub fn reveal(&mut self, folder: &str, cx: &mut Context<Explorer>) {
        let folder = folder.trim_matches('/');
        if !folder.is_empty() {
            self.expanded.extend(with_parents(&format!("{folder}/")));
        }
        self.unfold(cx);
    }

    fn filtering(&self) -> bool {
        !self.query.trim().is_empty()
    }

    fn lay(&mut self, cx: &mut Context<Explorer>) {
        self.shown = filter(&self.files.paths, &self.query);
        self.folders = self.shown.iter().flat_map(|path| with_parents(path)).collect();
        let nodes = Node::of_paths(self.shown.iter().map(String::as_str));
        self.tree.update(cx, |tree, cx| tree.set_nodes(nodes, cx));
        self.unfold(cx);
    }

    fn unfold(&mut self, cx: &mut Context<Explorer>) {
        let open = if self.filtering() { self.folders.clone() } else { self.expanded.clone() };
        self.tree.update(cx, |tree, cx| tree.set_open(open, cx));
        cx.notify();
    }

    /// Learns what the menu may offer for this row; None ends it.
    fn inspect(&mut self, path: Option<&str>, cx: &mut Context<Explorer>) {
        self.failure = None;
        self._looking = Task::ready(());
        let Some(row) = path else {
            self.target = None;
            return cx.notify();
        };
        let path = row.trim_end_matches('/').to_string();
        self.target = Some(Target { path: path.clone(), directory: self.remote.then_some(row.ends_with('/')), executable: true, error: None });
        cx.notify();
        if self.remote {
            return;
        }
        let session = self.session.clone();
        let looking = host::call(move |app| async move { preview_stat(app.state(), session, path).await }, cx);
        self._looking = cx.spawn(async move |this, cx| {
            let looked = looking.await;
            let _ = this.update(cx, |view, cx| {
                let Some(target) = &mut view.target else { return };
                match looked {
                    Ok(stat) => (target.executable, target.directory) = (stat.executable, Some(stat.directory)),
                    Err(error) => target.error = Some(error.into()),
                }
                cx.notify();
            });
        });
    }

    fn open_menu(&mut self, row: &str, at: Bounds<Pixels>, cx: &mut Context<Explorer>) {
        self.inspect(Some(row), cx);
        (self.menu, self.asks) = (Some(at), true);
        cx.notify();
    }

    fn run(&mut self, action: Action, cx: &mut Context<Explorer>) {
        self.failure = None;
        let Some(path) = self.target.as_ref().map(|target| target.path.clone()) else { return };
        let running = editors::run(&self.session, &action, &path, cx);
        let platform = editors::of(self.remote, cx).map(|info| info.platform).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            if let Err(error) = running.await {
                let editor = if let Action::Editor(id) = action { id } else { editors::FILE_MANAGER };
                let _ = this.update(cx, |view, cx| {
                    view.failure = Some(editors::failure(&error, editor, &platform).into());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Copies files of another app into a folder of the session.
    fn import(&mut self, folder: String, sources: Vec<PathBuf>, cx: &mut Context<Explorer>) {
        self.failure = None;
        if !folder.is_empty() {
            self.reveal(&folder, cx);
        }
        self.copies += 1;
        cx.notify();
        let session = self.session.clone();
        let copying = host::call(move |app| async move { import_files(app.state(), session, folder, sources).await }, cx);
        cx.spawn(async move |this, cx| {
            let copied = copying.await;
            let _ = this.update(cx, |view, cx| {
                view.copies -= 1;
                view.failure = match copied {
                    Ok(left) => left_out(&left, cx),
                    Err(error) => Some(error.into()),
                };
                cx.emit(Event::Refresh);
                cx.notify();
            });
        })
        .detach();
    }

    /// Files of another app are over `folder`, "" for the root; None once they are somewhere else.
    fn hover(&mut self, folder: Option<SharedString>, cx: &mut Context<Explorer>) {
        let folder = folder.map(|folder| folder.to_string());
        if self.dressing.borrow().drop == folder {
            return;
        }
        self.dressing.borrow_mut().drop = folder.clone();
        self.tree.update(cx, |_, cx| cx.notify());
        cx.notify();
        self._opening = match folder.filter(|folder| !folder.is_empty() && !self.expanded.contains(folder.as_str())) {
            Some(folder) => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOVERED).await;
                let _ = this.update(cx, |view, cx| {
                    view.expanded.insert(folder.into());
                    view.unfold(cx);
                });
            }),
            None => Task::ready(()),
        };
    }

    fn header(&self, window: &mut Window, cx: &mut Context<Explorer>) -> AnyElement {
        let focus = self.input.focus_handle(cx);
        let typing = focus.is_focused(window);
        let can_collapse = if self.filtering() { !self.folders.is_empty() } else { !self.expanded.is_empty() };
        let toggle = tr(if can_collapse { "Collapse all folders" } else { "Expand all folders" }, cx);
        let refresh = tr("Refresh workspace files", cx);
        let turning = self.refreshing && !look(cx).reduced_motion;
        let look = look(cx);
        let (over, secondary) = (look.surface_muted, look.text_secondary);
        let button = move |id: &'static str, name: SharedString| {
            base::Button::new(id)
                .accessibility_label(name)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(radius::LG)
                .text_color(secondary)
                .hover(move |style| style.bg(over))
        };
        let arrows = icon("refresh-cw", 14.);
        let arrows = if turning {
            let turn = |arrows: gpui_kit::component::Icon, delta| arrows.transform(gpui_kit::Transformation::rotate(gpui_kit::percentage(delta)));
            arrows.with_animation("turn", gpui_kit::Animation::new(Duration::from_secs(1)).repeat(), turn).into_any_element()
        } else {
            arrows.into_any_element()
        };
        let none = self.folders.is_empty();
        let field = kit::Input::new(&self.input)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .role(Role::SearchInput)
            .aria_label(tr_with("Search {project} files", &[("project", &project_name(&self.cwd))], cx))
            .h(page::px(26.))
            .py_0()
            .px(page::px(9.))
            .text_size(px(14.))
            .line_height(px(20.));
        // The browser's placeholder stands half a pixel lower than what is typed.
        let empty = self.input.read(cx).value().is_empty();
        let field = div().when(empty, |field| field.relative().top(px(0.5))).child(tinted(field, &self.input, Some(secondary)));
        div()
            .flex()
            .flex_none()
            .h(px(40.))
            .items_center()
            .gap(page::px(5.))
            .border_b_1()
            .border_color(look.border_subtle)
            .px(px(8.))
            // The narrow window of the web has none.
            .when(page_width(window, cx) > 800., |header| header.pb(px(4.)))
            .child(title(button("refresh", refresh.clone()).on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Refresh))).child(arrows), refresh))
            .child(
                div()
                    .id("search")
                    .flex_1()
                    .min_w_0()
                    .when(typing, |field| field.rounded(radius::MD).bg(over))
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key != "escape" {
                            return;
                        }
                        cx.stop_propagation();
                        window.prevent_default();
                        if this.query.is_empty() {
                            window.blur(cx);
                        } else {
                            this.input.update(cx, |input, cx| input.set_value("", window, cx));
                            this.query.clear();
                            this.lay(cx);
                        }
                    }))
                    .child(field),
            )
            .child(title(
                button("toggle", toggle.clone())
                    .disabled(none)
                    .when(none, |button| button.opacity(0.5))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let every = this.folders.clone();
                        if this.filtering() {
                            this.input.update(cx, |input, cx| input.set_value("", window, cx));
                            this.query.clear();
                            this.expanded = if can_collapse { HashSet::new() } else { every };
                            this.lay(cx);
                        } else {
                            this.expanded = if can_collapse { HashSet::new() } else { every };
                            this.unfold(cx);
                        }
                    }))
                    .child(icon("chevrons-up-down", 14.)),
                toggle,
            ))
            .into_any_element()
    }

    fn menu(&self, at: Bounds<Pixels>, cx: &mut Context<Explorer>) -> AnyElement {
        let (this, closed) = (cx.weak_entity(), cx.weak_entity());
        Menu::new("file-actions")
            .anchor(at)
            .open(self.asks)
            .offset(0.)
            .padding(4.)
            .return_focus(&self.tree.focus_handle(cx))
            .on_change(move |open, _, cx| {
                if !open {
                    let _ = closed.update(cx, |view, cx| {
                        view.asks = false;
                        cx.notify();
                    });
                }
            })
            .content(move |items, _, cx| match this.upgrade() {
                Some(view) => offer(&view, items, cx),
                None => items,
            })
            .into_any_element()
    }
}

/// What to say of the sources that were not copied.
fn left_out(left: &[String], cx: &App) -> Option<SharedString> {
    let names = left.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    match left.len() {
        0 => None,
        1..=3 => Some(tr_with("Not copied, already there or a link: {names}", &[("names", &names)], cx)),
        many => Some(tr_with("Not copied, already there or a link: {names} and {count} more", &[("names", &names), ("count", &(many - 3))], cx)),
    }
}

pub fn project_name(cwd: &str) -> String {
    cwd.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or("Project").to_string()
}

/// A path of the folder as its computer writes it.
fn absolute(cwd: &str, path: &str) -> String {
    let separator = if cwd.contains('\\') { "\\" } else { "/" };
    format!("{}{separator}{}", cwd.trim_end_matches(['/', '\\']), path.replace('/', separator))
}

/// The rows of the menu, 28 px high.
fn offer(view: &Entity<Explorer>, items: Items, cx: &mut App) -> Items {
    let row = |item: Item| item.min_h(page::px(28.)).h(page::px(28.)).px(page::px(8.)).py_0().gap(page::px(8.)).rounded(page::px(5.)).text_size(page::px(13.));
    let small = |items: Items| items.min_w(page::px(152.)).rounded(page::px(8.));
    let items = small(items);
    let info = editors::of(view.read(cx).remote, cx);
    let explorer = view.read(cx);
    let Some(target) = &explorer.target else { return items };
    let (path, session, remote) = (target.path.clone(), explorer.session.clone(), explorer.remote);
    let (file, executable, saving) = (target.directory == Some(false), target.executable, explorer.download.read(cx).saving);
    let whole = absolute(&explorer.cwd, &path);
    let secondary = look(cx).text_secondary;

    let tab = file.then(|| {
        let (owner, file) = (session.clone(), OpenFile { path: path.clone(), ..OpenFile::default() });
        row(Item::new(tr("Open in new tab", cx))).on_select(move |window, cx| go(Go::FileTab { owner: owner.clone(), file: file.clone(), document: false }, window, cx))
    });
    let preview = (file && !remote && kind(&path) == Kind::Markdown).then(|| {
        let (view, file) = (view.clone(), OpenFile { path: path.clone(), preview: Some(true), ..OpenFile::default() });
        row(Item::new(tr("Open preview", cx))).on_select(move |_, cx| view.update(cx, |_, cx| cx.emit(Event::Open(file.clone()))))
    });
    let actions = info.as_ref().map(|info| editors::actions(info, executable)).unwrap_or_default();
    let act = |action: &Action, label: &str, off: bool, cx: &App| {
        let (view, action) = (view.clone(), action.clone());
        let item = row(Item::new(tr(label, cx))).disabled(off);
        let item = match action {
            Action::Open => item.leading(icon("pencil", 16.).text_color(secondary)),
            Action::Reveal => item.leading(icon("folder-open", 16.).text_color(secondary)),
            Action::Editor(_) => item,
        };
        item.on_select(move |_, cx| view.update(cx, |view, cx| view.run(action.clone(), cx)))
    };
    let (editors, own): (Vec<_>, Vec<_>) = actions.iter().partition(|(action, ..)| matches!(action, Action::Editor(_)));
    let own: Vec<Item> = own.into_iter().map(|(action, label, off)| act(action, label, *off, cx)).collect();
    let items = items.items(tab.into_iter().chain(preview).chain(own));
    let items = if editors.is_empty() {
        items
    } else {
        let (view, editors): (_, Vec<_>) = (view.clone(), editors.into_iter().cloned().collect());
        items.submenu(row(Item::new(tr("Open with", cx))), move |items, _, _| {
            small(items).items(editors.iter().map(|(action, label, off)| {
                let (view, action) = (view.clone(), action.clone());
                row(Item::new(*label)).disabled(*off).on_select(move |_, cx| view.update(cx, |view, cx| view.run(action.clone(), cx)))
            }))
        })
    };
    let download = (file && !remote).then(|| {
        let (view, path) = (view.clone(), path.clone());
        row(Item::new(tr(if saving { "Preparing file…" } else { "Download" }, cx))).disabled(saving).on_select(move |_, cx| {
            let (download, path) = (view.read(cx).download.clone(), path.clone());
            download.update(cx, |download, cx| download.save(path, cx));
        })
    });
    let copy = |label: &str, value: String, cx: &App| {
        let view = view.clone();
        row(Item::new(tr(label, cx))).on_select(move |_, cx| {
            let failure = (!clipboard::copy(&value, cx)).then(|| tr("Could not copy to the clipboard. Try again.", cx));
            view.update(cx, |view, cx| {
                view.failure = failure;
                cx.notify();
            })
        })
    };
    let (copy_path, copy_mention) = (copy("Copy path", whole, cx), copy("Copy mention", mention(&path).unwrap_or_default(), cx));
    let chat = row(Item::new(tr("Add to chat", cx))).on_select(move |window, cx| go(Go::Insert { session: session.clone(), insert: Insert::File(path.clone()) }, window, cx));
    items.items(download.into_iter().chain([copy_path, copy_mention, chat]))
}

/// Puts on a row its letter, its menu, what it carries away and what may be dropped on it.
#[allow(clippy::too_many_arguments)]
fn dressed(
    row: Stateful<Div>,
    node: &Node,
    explorer: &WeakEntity<Explorer>,
    tree: &WeakEntity<TreeView>,
    dressing: &Rc<RefCell<Dressing>>,
    over: &Rc<Cell<Option<SharedString>>>,
    _: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let own = dressing.borrow();
    let status = own.statuses.get(node.id.as_ref()).cloned();
    let drop = own.drop.as_deref() == Some(node.id.as_ref());
    let colors = look(cx);
    let letter = status.map(|status| {
        let color = status_color(&status, colors);
        let label = tr(status_label(&status), cx);
        title(
            div()
                .id("status")
                .role(Role::Label)
                .aria_label(label.clone())
                .flex_none()
                .ml_auto()
                .pl(px(8.))
                .font_family(mono_family(cx))
                .text_size(crate::look::page::px(10.))
                .text_color(color)
                .child(status),
            label,
        )
    });
    let folder: SharedString = folder_of(&node.id).to_string().into();
    let (id, places, pointed) = (node.id.clone(), dressing.clone(), over.clone());
    let (clicked, this) = (node.id.clone(), explorer.clone());
    let drag = FileDrag { path: node.id.clone(), tree: tree.clone() };
    let label = node.label.clone();
    row.data("item-path", &node.id)
        .when(drop, |row| row.bg(mix(colors.accent, 0.12, colors.background)).child(div().data("drop-target", true).absolute().inset_0().rounded(radius::MD).border_2().border_color(colors.accent)))
        .on_prepaint(move |bounds, _, _| {
            places.borrow_mut().rows.insert(id.clone(), bounds);
        })
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
            let at = Bounds::new(event.position, size(px(0.), px(0.)));
            let _ = this.update(cx, |view, cx| view.open_menu(&clicked, at, cx));
            cx.stop_propagation();
        })
        .on_drag_move(move |event: &DragMoveEvent<ExternalPaths>, _, _| {
            // The pane has said "the root" for this move; a row that is under the pointer knows better.
            if event.bounds.contains(&event.event.position) {
                pointed.set(Some(folder.clone()));
            }
        })
        .on_drag(drag, move |_, _, _, cx| cx.new(|_| Ghost(label.clone())))
        .children(letter)
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Explorer>) -> impl IntoElement {
        let header = self.header(window, cx);
        // Files that left the window end without a word.
        let root = cx.has_active_drag() && self.dressing.borrow().drop.as_deref() == Some("");
        self.dressing.borrow_mut().rows.clear();
        let menu = self.menu.map(|at| self.menu(at, cx));
        let issue = self.failure.clone().or_else(|| self.target.as_ref()?.error.clone());
        let filtering = self.filtering();
        let remote = self.remote;
        let look = look(cx);
        let body = match &self.error {
            Some(error) => text(div(), 400, 14., 20.).id("failure").role(Role::Alert).aria_label(error.clone()).flex_1().p(px(16.)).text_color(look.danger).child(error.clone()).into_any_element(),
            None if self.shown.is_empty() => {
                let line = tr(if filtering { "No files match." } else { "No files." }, cx);
                div().flex_1().px(px(8.)).child(text(div(), 400, 14., 20.).p(px(12.)).text_color(look.text_secondary).child(line)).into_any_element()
            }
            None => div()
                .id("rows")
                .flex_1()
                .min_h_0()
                .px(px(8.))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if !asked_by(event) {
                        return;
                    }
                    let Some(node) = this.tree.read(cx).current() else { return };
                    let row = this.dressing.borrow().rows.get(&node.id).copied();
                    this.open_menu(&node.id, row.unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.)))), cx);
                    cx.stop_propagation();
                    window.prevent_default();
                }))
                .child(self.tree.clone())
                .into_any_element(),
        };
        let copying = (self.copies > 0).then(|| {
            let line = tr("Copying…", cx);
            text(div(), 400, 12., 16.)
                .id("copying")
                .role(Role::Status)
                .aria_label(line.clone())
                .flex_none()
                .border_t_1()
                .border_color(look.border_subtle)
                .px(px(12.))
                .py(px(4.))
                .text_color(look.text_secondary)
                .child(line)
        });
        let issue = issue.map(|issue| {
            text(div(), 400, 12., 16.)
                .id("issue")
                .role(Role::Alert)
                .aria_label(issue.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(look.border_subtle)
                .px(px(12.))
                .py(px(4.))
                .text_color(look.danger)
                .child(title(div().id("issue-text").flex_1().min_w_0().truncate().child(issue.clone()), issue))
                .child(Tool::new("dismiss", "close", "Dismiss", cx).on_click(cx.listener(|this, _, _, cx| this.inspect(None, cx))))
        });
        let (over, settled) = (self.over.clone(), cx.weak_entity());
        div()
            .id("explorer")
            .data("file-explorer", "")
            .when(root, |pane| pane.data("drop-target", true))
            .role(Role::Complementary)
            .aria_label(tr("File explorer", cx))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(if root { mix(look.accent, 0.12, look.background) } else { look.background })
            .when(!remote, |pane| {
                pane.on_drag_move(move |event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    over.set(event.bounds.contains(&event.event.position).then(SharedString::default));
                    let (over, settled) = (over.clone(), settled.clone());
                    cx.defer(move |cx| {
                        // Two moves may come before this runs, so the answer stays for the second.
                        let folder = over.take();
                        over.set(folder.clone());
                        let _ = settled.update(cx, |view, cx| view.hover(folder, cx));
                    });
                })
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    // What the last move said, which may not have been drawn yet when the files are let go at once.
                    let folder = this.over.take().unwrap_or_default().to_string();
                    this.hover(None, cx);
                    this.import(folder, paths.paths().to_vec(), cx);
                }))
            })
            .child(header)
            .child(body)
            .children(copying)
            .children(issue)
            .children(root.then(|| div().absolute().inset_0().border_2().border_color(look.accent)))
            .children(menu)
            .child(self.download.clone())
    }
}

const LEAST: f32 = 160.;
const MOST: f32 = 560.;
/// What the file keeps beside the tree.
const CONTENT: f32 = 256.;
const WIDTH: &str = "ade.files.explorerWidth";

/// The tree beside an open file, as wide as this computer had it last.
pub struct Column {
    explorer: Entity<Explorer>,
    preferred: f32,
    /// The pointer and the width where a drag of its edge began.
    drag: Option<(Pixels, f32)>,
    /// The width of the row it stands in, with the file.
    pub room: f32,
    focus: FocusHandle,
}

fn most(room: f32) -> f32 {
    if room > 0. { (room - CONTENT).clamp(LEAST, MOST) } else { MOST }
}

impl Column {
    pub fn new(explorer: Entity<Explorer>, cx: &mut Context<Column>) -> Column {
        let saved = crate::storage::get(WIDTH, cx).and_then(|width| width.parse::<f32>().ok()).filter(|width| width.is_finite() && *width >= LEAST);
        Column { explorer, preferred: saved.unwrap_or(256.), drag: None, room: 0., focus: cx.focus_handle().tab_stop(true) }
    }

    fn width(&self) -> f32 {
        self.preferred.min(most(self.room)).max(LEAST)
    }

    fn resize(&mut self, width: f32, cx: &mut Context<Column>) {
        self.preferred = width.min(most(self.room)).max(LEAST).round();
        crate::storage::set(WIDTH, self.preferred.to_string(), cx);
        cx.notify();
    }
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Column>) -> impl IntoElement {
        let width = self.width();
        let look = look(cx);
        let (over, strong) = (fade(look.border, 0.6), fade(look.accent, 0.4));
        let focused = focus_visible(&self.focus, window);
        let ring = focused.then(|| focus_ring(radius::MD, 0., 1., cx));
        let edge = div()
            .id("edge")
            .role(Role::Splitter)
            .aria_label(tr("Resize file explorer", cx))
            .aria_numeric_value(f64::from(width))
            .aria_min_numeric_value(f64::from(LEAST))
            .aria_max_numeric_value(f64::from(most(self.room)))
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(4.))
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(move |style| style.bg(over))
            .when(focused, |edge| edge.bg(strong))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.drag = Some((event.position.x, this.width()));
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                if keys.modifiers.alt || keys.modifiers.control || keys.modifiers.platform {
                    return;
                }
                let next = match keys.key.as_str() {
                    "left" => this.width() + 16.,
                    "right" => this.width() - 16.,
                    "home" => LEAST,
                    "end" => most(this.room),
                    _ => return,
                };
                this.resize(next, cx);
                cx.stop_propagation();
                window.prevent_default();
            }))
            .children(ring);
        let follow = self.drag.map(|(start, from)| {
            let (moved, ended) = (cx.weak_entity(), cx.weak_entity());
            press::follow(
                CursorStyle::ResizeLeftRight,
                move |at, _, cx| drop(moved.update(cx, |column, cx| column.resize(from + f32::from(start - at.x), cx))),
                move |_, _, cx| {
                    let _ = ended.update(cx, |column, cx| {
                        column.drag = None;
                        cx.notify();
                    });
                },
            )
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .min_h_0()
            .w(px(width))
            .border_l_1()
            .border_color(look.border_subtle)
            .bg(look.surface)
            .child(div().flex_1().min_w_0().child(self.explorer.clone()))
            .child(edge)
            .children(follow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_on_a_file_goes_to_the_folder_it_is_in() {
        assert_eq!([folder_of("src/lib/"), folder_of("src/lib/a.rs"), folder_of("a.rs")], ["src/lib/", "src/lib/", ""]);
        assert_eq!(with_parents("src/lib/"), ["src/", "src/lib/"]);
        assert_eq!(with_parents("src/a.rs"), ["src/"]);
    }

    #[test]
    fn a_path_is_written_as_its_computer_writes_it() {
        assert_eq!(absolute("/home/x/repo/", "src/a.rs"), "/home/x/repo/src/a.rs");
        assert_eq!(absolute(r"C:\repo", "src/a.rs"), r"C:\repo\src\a.rs");
        assert_eq!((project_name("/home/x/repo/"), project_name(r"C:\repo"), project_name("/")), ("repo".into(), "repo".into(), "Project".into()));
    }

    #[test]
    fn the_tree_leaves_the_file_its_room() {
        assert_eq!([most(0.), most(2000.), most(600.), most(300.)], [MOST, MOST, 344., LEAST]);
    }
}
