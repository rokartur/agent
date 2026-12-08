//! The sidebar: every session in the index, grouped by project or sorted by attention into sections, with one status
//! glyph each. It repaints when a session's status, title, section or current tool changes, not on every streamed chunk.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::session::{Session, Status};
use crate::store::{Section, SessionMeta, Settings, Store, now_ms};

pub enum SidebarEvent {
    Open(String),
    /// A new session in this directory.
    New(String),
    Delete(String),
}

impl EventEmitter<SidebarEvent> for Sidebar {}

pub struct Sidebar {
    store: Rc<RefCell<Store>>,
    open: HashMap<String, Entity<Session>>,
    /// Each open session's status, title and current tool, copied when it notifies: the list reads these, never the
    /// sessions, since a view that reads an entity is drawn again whenever it changes, and a stream changes it each frame.
    shown: HashMap<String, (Status, String, Option<String>)>,
    pub current: String,
    pub by_project: bool,
    /// The first-run pane shows: it is the one way to start, so the list does not point at mod+n.
    pub welcome: bool,
    show_archived: bool,
    show_hidden: bool,
    folded: HashSet<String>,
    /// Each project's favicon, looked up once per run.
    favicons: HashMap<String, Option<PathBuf>>,
    _observations: Vec<Subscription>,
}

/// The undo toast's id, so a newer one replaces it.
struct Undo;

/// A titled run of rows and what its heading does.
struct Group {
    title: String,
    kind: Kind,
    rows: Vec<(SessionMeta, Status)>,
}

#[derive(Clone, PartialEq)]
enum Kind {
    /// A project directory.
    Project {
        pinned: bool,
        hidden: bool,
    },
    /// A section in the attention list; `None` is Working, which follows the status and takes no drop.
    Section(Option<Section>),
    /// Sessions with a draft and no prompt yet.
    Drafts,
    Archived,
}

/// A session row being dragged to another place or section.
#[derive(Clone)]
struct Dragged {
    id: String,
    title: String,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Dragged>) -> impl IntoElement {
        let theme = cx.theme();
        div().px_2().py_1().rounded(theme.radius).border_1().border_color(theme.border).bg(theme.popover).text_sm().shadow_md().child(self.title.clone())
    }
}

impl Sidebar {
    pub fn new(store: Rc<RefCell<Store>>, current: String) -> Sidebar {
        Sidebar {
            store,
            open: HashMap::new(),
            shown: HashMap::new(),
            current,
            by_project: true,
            welcome: false,
            show_archived: false,
            show_hidden: false,
            folded: HashSet::new(),
            favicons: HashMap::new(),
            _observations: Vec::new(),
        }
    }

    /// Follows an open session's status, title and current tool from now on.
    pub fn track(&mut self, session: &Entity<Session>, cx: &mut Context<Sidebar>) {
        let read = session.read(cx);
        let (id, row) = (read.meta.id.clone(), (read.status(), read.meta.title.clone(), read.doing()));
        self.shown.insert(id.clone(), row);
        self.open.insert(id, session.clone());
        let observation = cx.observe(session, |this, session, cx| {
            let session = session.read(cx);
            let row = (session.status(), session.meta.title.clone(), session.doing());
            if this.shown.get(&session.meta.id) != Some(&row) {
                this.shown.insert(session.meta.id.clone(), row);
                cx.notify();
            }
        });
        self._observations.push(observation);
        cx.notify();
    }

    pub fn forget(&mut self, id: &str, cx: &mut Context<Sidebar>) {
        self.open.remove(id);
        cx.notify();
    }

    fn status(&self, meta: &SessionMeta) -> Status {
        match self.shown.get(&meta.id) {
            Some((status, ..)) if self.open.contains_key(&meta.id) => *status,
            _ => Status::of(meta),
        }
    }

    /// The listed sessions in the order the sidebar draws them, archived ones last when shown.
    pub fn order(&self) -> Vec<String> {
        self.groups().into_iter().flat_map(|group| group.rows).map(|(meta, _)| meta.id).collect()
    }

    /// Titled groups of rows: drafts, then projects with their sessions or the sections sorted by attention, then the
    /// hidden projects and the archive when they are shown.
    fn groups(&self) -> Vec<Group> {
        let settings = self.store.borrow().settings.clone();
        let (mut rows, mut drafts, mut hidden, mut archived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for meta in self.store.borrow().sessions() {
            let status = self.status(&meta);
            if meta.archived {
                archived.push((meta, status));
            } else if meta.title.is_empty() && !meta.draft.is_empty() {
                drafts.push((meta, status));
            } else if settings.hidden_projects.contains(&meta.cwd) {
                hidden.push((meta, status));
            } else {
                rows.push((meta, status));
            }
        }
        let mut groups = Vec::new();
        if !drafts.is_empty() {
            groups.push(Group { title: "Drafts".into(), kind: Kind::Drafts, rows: drafts });
        }
        if self.by_project {
            groups.extend(projects(rows, &settings));
        } else {
            for (title, wanted) in [("Pinned", Some(Section::Pinned)), ("Working", None), ("Active", Some(Section::Active)), ("Settled", Some(Section::Settled)), ("Snoozed", Some(Section::Snoozed))] {
                let mut group: Vec<(SessionMeta, Status)> = rows
                    .iter()
                    .filter(|(meta, status)| {
                        let working = matches!(status, Status::Working | Status::Starting | Status::NeedsYou) && meta.section != Section::Pinned;
                        match wanted {
                            None => working,
                            Some(section) => !working && meta.section == section,
                        }
                    })
                    .cloned()
                    .collect();
                // What needs the user floats up; the rest keeps the order a drag gave it.
                group.sort_by_key(|(meta, status)| {
                    let attention = wanted.is_none() || matches!(status, Status::NeedsYou | Status::Failed | Status::Done);
                    (!attention, attention.then_some(*status), place(meta))
                });
                if !group.is_empty() {
                    groups.push(Group { title: title.into(), kind: Kind::Section(wanted), rows: group });
                }
            }
        }
        if self.show_hidden {
            groups.extend(projects(hidden, &settings));
        }
        if self.show_archived && !archived.is_empty() {
            groups.push(Group { title: "Archived".into(), kind: Kind::Archived, rows: archived });
        }
        groups
    }

    /// Writes `change` to the session's record: through the session when it is open, so its copy stays the one saved.
    fn change(&mut self, id: &str, change: impl FnOnce(&mut SessionMeta), cx: &mut Context<Sidebar>) {
        let stored = self.store.borrow().session(id);
        if let Some(session) = self.open.get(id) {
            session.update(cx, |session, cx| session.update_meta(change, cx));
        } else if let Some(mut meta) = stored {
            change(&mut meta);
            if let Err(error) = self.store.borrow_mut().save_session(meta) {
                eprintln!("ade: {error}");
            }
        }
        cx.notify();
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Sidebar>) {
        let mut settings = self.store.borrow().settings.clone();
        change(&mut settings);
        if let Err(error) = self.store.borrow_mut().save_settings(settings) {
            eprintln!("ade: {error}");
        }
        cx.notify();
    }

    /// Moves a session to `section` or the archive, with a toast that undoes it for 5 s.
    pub fn file(&mut self, id: &str, section: Section, archived: bool, label: &str, window: &mut Window, cx: &mut Context<Sidebar>) {
        let Some(before) = self.store.borrow().session(id) else { return };
        self.change(id, |meta| (meta.section, meta.archived) = (section, archived), cx);
        let (sidebar, id) = (cx.entity().downgrade(), id.to_string());
        let toast = Notification::new().id::<Undo>().message(label.to_string()).action(move |_, _, cx| {
            let (sidebar, id) = (sidebar.clone(), id.clone());
            let note = cx.entity().downgrade();
            Button::new("undo").small().label("Undo").on_click(move |_, window, cx| {
                let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| (meta.section, meta.archived) = (before.section, before.archived), cx));
                let _ = note.update(cx, |note, cx| note.dismiss(window, cx));
            })
        });
        // An action turns autohide off; the undo only lasts 5 s.
        window.push_notification(toast.autohide(true), cx);
    }

    /// Puts the dragged session just above `target`; a drop in another section of the attention list files it there too.
    fn drop_on(&mut self, dragged: &str, target: &str, section: Option<Section>, cx: &mut Context<Sidebar>) {
        let (Some(moved), Some(target)) = (self.store.borrow().session(dragged), self.store.borrow().session(target)) else { return };
        if moved.id == target.id || (self.by_project && moved.cwd != target.cwd) {
            return;
        }
        let order = place(&target) - 1;
        self.change(
            &moved.id,
            |meta| {
                meta.order = Some(order);
                meta.section = section.unwrap_or(meta.section);
            },
            cx,
        );
    }

    /// Every open session of the project releases its agent now; each resumes on its next prompt.
    fn sleep_project(&mut self, cwd: &str, cx: &mut Context<Sidebar>) {
        for session in self.open.values() {
            if session.read(cx).meta.cwd == cwd {
                session.update(cx, |session, cx| session.hibernate(cx));
            }
        }
    }

    fn confirm_delete(&self, meta: &SessionMeta, window: &mut Window, cx: &mut Context<Sidebar>) {
        let (sidebar, id) = (cx.entity().downgrade(), meta.id.clone());
        let title = format!("Delete \u{201c}{}\u{201d}?", title(meta));
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (sidebar, id) = (sidebar.clone(), id.clone());
            alert.title(title.clone()).description("Its thread is deleted from this computer. The agent's own history is kept.").confirm().ok_text("Delete").ok_variant(ButtonVariant::Danger).on_ok(
                move |_, _, cx| {
                    let _ = sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Delete(id.clone())));
                    true
                },
            )
        });
    }

    fn render_row(&self, meta: SessionMeta, status: Status, kind: &Kind, cx: &mut Context<Sidebar>) -> AnyElement {
        let theme = cx.theme();
        let current = meta.id == self.current;
        let id = meta.id.clone();
        let sidebar = cx.entity().downgrade();
        let menu_meta = meta.clone();
        let doing = self.shown.get(&meta.id).filter(|_| self.open.contains_key(&meta.id)).and_then(|(_, _, doing)| doing.clone());
        let regenerate = self.open.get(&meta.id).cloned();
        let dragged = Dragged { id: meta.id.clone(), title: title(&meta) };
        // Rows take a drop where the drop has a meaning: within a project, or into a stored section.
        let drop_section = match kind {
            Kind::Project { .. } => Some(None),
            Kind::Section(Some(section)) => Some(Some(*section)),
            _ => None,
        };
        let title_line = div().min_w_0().truncate().when(status == Status::Done, |this| this.font_medium()).child(title(&meta));
        h_flex()
            .id(SharedString::from(format!("session-{}", meta.id)))
            .test_support()
            .gap_2()
            .px_2()
            .min_h_7()
            .when(doing.is_some(), |this| this.py_1())
            .rounded(theme.radius)
            .text_sm()
            .cursor_pointer()
            .when(current, |this| this.bg(theme.sidebar_accent))
            .when(!current, |this| this.hover(|this| this.bg(theme.sidebar_accent.opacity(0.5))))
            .child(glyph(status, cx))
            .child(v_flex().flex_1().min_w_0().child(title_line).children(doing.map(|doing| div().min_w_0().truncate().text_xs().text_color(theme.muted_foreground).child(doing))))
            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(ago(meta.updated)))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::Open(id.clone()))))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .when_some(drop_section, |this, section| {
                let target = meta.id.clone();
                this.drag_over::<Dragged>(|style, _, _, cx| style.bg(cx.theme().sidebar_accent))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| this.drop_on(&dragged.id, &target, section, cx)))
            })
            .context_menu(move |menu, _, _| {
                let meta = menu_meta.clone();
                let item = |label: &'static str, section: Section, archived: bool| {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.file(&id, section, archived, label, window, cx));
                    })
                };
                let unread = {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new("Mark unread").on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| meta.unread = true, cx));
                    })
                };
                let regenerate = regenerate.clone().map(|session| PopupMenuItem::new("Regenerate title").on_click(move |_, _, cx| session.update(cx, |session, cx| session.regenerate_title(cx))));
                let delete = {
                    let (sidebar, meta) = (sidebar.clone(), meta.clone());
                    PopupMenuItem::new("Delete").on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.confirm_delete(&meta, window, cx));
                    })
                };
                let section = |label, section| (meta.section != section || meta.archived).then(|| item(label, section, false));
                menu.when_some(section("Pin", Section::Pinned), |menu, item| menu.item(item))
                    .when_some(section(if meta.section == Section::Pinned { "Unpin" } else { "Move to Active" }, Section::Active), |menu, item| menu.item(item))
                    .when_some(section("Settle", Section::Settled), |menu, item| menu.item(item))
                    .when_some(section("Snooze", Section::Snoozed), |menu, item| menu.item(item))
                    .separator()
                    .item(unread)
                    .when_some(regenerate, |menu, item| menu.item(item))
                    .item(if meta.archived { item("Unarchive", meta.section, false) } else { item("Archive", meta.section, true) })
                    .separator()
                    .item(delete)
            })
            .into_any_element()
    }

    fn render_heading(&mut self, group: &Group, cx: &mut Context<Sidebar>) -> AnyElement {
        let theme = cx.theme().clone();
        let heading =
            h_flex().id(SharedString::from(format!("group-{}", group.title))).test_support().gap_2().px_2().pt_2().pb_0p5().min_h_6().text_xs().font_medium().text_color(theme.muted_foreground);
        let Kind::Project { pinned, hidden } = group.kind else {
            let heading = heading.child(div().flex_1().min_w_0().truncate().child(group.title.clone()));
            let Kind::Section(Some(section)) = group.kind else { return heading.into_any_element() };
            return heading
                .drag_over::<Dragged>(|style, _, _, cx| style.text_color(cx.theme().foreground))
                .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| this.change(&dragged.id, |meta| (meta.section, meta.order) = (section, None), cx)))
                .into_any_element();
        };
        let cwd = group.title.clone();
        let folded = self.folded.contains(&cwd);
        let working = group.rows.iter().any(|(_, status)| matches!(status, Status::Working | Status::Starting));
        let icon = self.project_icon(&cwd, working, cx);
        let name = cwd.rsplit('/').find(|part| !part.is_empty()).unwrap_or("/").to_string();
        let sidebar = cx.entity().downgrade();
        let (fold, new_in) = (cwd.clone(), cwd.clone());
        heading
            .cursor_pointer()
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(folded, |this| this.child(Icon::new(IconName::ChevronRight).small()))
            .child(Button::new(SharedString::from(format!("new-in-{cwd}"))).small().ghost().icon(IconName::Plus).tooltip("New session in this project").on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(SidebarEvent::New(new_in.clone()));
            })))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.folded.remove(&fold) {
                    this.folded.insert(fold.clone());
                }
                cx.notify();
            }))
            .context_menu(move |menu, _, _| {
                let toggle = |label: &'static str, list: fn(&mut Settings) -> &mut Vec<String>| {
                    let (sidebar, cwd) = (sidebar.clone(), cwd.clone());
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| {
                            this.change_settings(
                                |settings| {
                                    let list = list(settings);
                                    match list.iter().position(|item| *item == cwd) {
                                        Some(at) => drop(list.remove(at)),
                                        None => list.push(cwd.clone()),
                                    }
                                },
                                cx,
                            )
                        });
                    })
                };
                let sleep = {
                    let (sidebar, cwd) = (sidebar.clone(), cwd.clone());
                    PopupMenuItem::new("Sleep project").on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.sleep_project(&cwd, cx));
                    })
                };
                menu.item(toggle(if pinned { "Unpin project" } else { "Pin project" }, |settings| &mut settings.pinned_projects))
                    .item(toggle(if hidden { "Show project" } else { "Hide project" }, |settings| &mut settings.hidden_projects))
                    .separator()
                    .item(sleep)
            })
            .into_any_element()
    }

    /// The repo's favicon, else its first letter; a ring around it while any of its sessions works (mechanic 9: still).
    fn project_icon(&mut self, cwd: &str, working: bool, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let favicon = self.favicons.entry(cwd.to_string()).or_insert_with(|| favicon(Path::new(cwd))).clone();
        let letter = cwd.rsplit('/').find(|part| !part.is_empty()).and_then(|name| name.chars().next()).unwrap_or('/').to_uppercase().to_string();
        let inner = match favicon {
            Some(path) => img(path).size_full().rounded_sm().into_any_element(),
            None => div().size_full().rounded_sm().bg(theme.muted).text_color(theme.foreground).text_size(rems(0.5625)).flex().items_center().justify_center().child(letter).into_any_element(),
        };
        div().flex_none().size_3p5().rounded_sm().when(working, |this| this.p_px().border_1().border_color(theme.primary)).child(inner).into_any_element()
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Sidebar>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (archived, hidden) = {
            let store = self.store.borrow();
            let sessions = store.sessions();
            let hidden: HashSet<&String> = sessions.iter().filter(|meta| !meta.archived && store.settings.hidden_projects.contains(&meta.cwd)).map(|meta| &meta.cwd).collect();
            (sessions.iter().filter(|meta| meta.archived).count(), hidden.len())
        };
        let sort = Button::new("sort")
            .small()
            .ghost()
            .icon(if self.by_project { IconName::Folder } else { IconName::Inbox })
            .tooltip(if self.by_project { "Grouped by project; sort by attention" } else { "Sorted by attention; group by project" })
            .on_click(cx.listener(|this, _, _, cx| {
                this.by_project = !this.by_project;
                cx.notify();
            }));
        let header = h_flex().px_2().py_1().text_xs().font_medium().text_color(theme.muted_foreground).child(div().flex_1().child("Sessions")).child(sort);
        let mut list = v_flex().id("sessions").flex_1().min_h_0().overflow_y_scroll().gap_0p5();
        let groups = self.groups();
        if groups.is_empty() && !self.welcome {
            list = list.child(div().id("start-hint").test_support().px_2().pt_2().text_sm().text_color(theme.muted_foreground).child("No sessions yet. Start one with \u{2318}N."));
        }
        for group in groups {
            list = list.child(self.render_heading(&group, cx));
            if self.folded.contains(&group.title) {
                continue;
            }
            for (meta, status) in group.rows {
                list = list.child(self.render_row(meta, status, &group.kind, cx));
            }
        }
        let toggle = |id: &'static str, label: String, flip: fn(&mut Sidebar)| {
            div().id(id).test_support().px_2().pt_2().text_xs().text_color(theme.muted_foreground).cursor_pointer().child(label).on_click(cx.listener(move |this, _, _, cx| {
                flip(this);
                cx.notify();
            }))
        };
        if hidden > 0 {
            let label = if self.show_hidden { "Hide hidden projects".to_string() } else { format!("Hidden projects ({hidden})") };
            list = list.child(toggle("toggle-hidden", label, |this| this.show_hidden = !this.show_hidden));
        }
        if archived > 0 {
            let label = if self.show_archived { "Hide archived".to_string() } else { format!("Archived ({archived})") };
            list = list.child(toggle("toggle-archived", label, |this| this.show_archived = !this.show_archived));
        }
        v_flex().size_full().px_2().child(header).child(list)
    }
}

/// Rows grouped by project directory: pinned projects first, then the one with the newest session.
fn projects(rows: Vec<(SessionMeta, Status)>, settings: &Settings) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    // Newest first already, so each project lands where its latest session is.
    for row in rows {
        match groups.iter_mut().find(|group| group.title == row.0.cwd) {
            Some(group) => group.rows.push(row),
            None => {
                let kind = Kind::Project { pinned: settings.pinned_projects.contains(&row.0.cwd), hidden: settings.hidden_projects.contains(&row.0.cwd) };
                groups.push(Group { title: row.0.cwd.clone(), kind, rows: vec![row] })
            }
        }
    }
    for group in &mut groups {
        group.rows.sort_by_key(|(meta, _)| (meta.section != Section::Pinned, place(meta)));
    }
    groups.sort_by_key(|group| !matches!(group.kind, Kind::Project { pinned: true, .. }));
    groups
}

/// The sort key within a group: the place a drag gave, else newest first.
fn place(meta: &SessionMeta) -> i64 {
    meta.order.unwrap_or(-(meta.updated as i64))
}

/// The first image file among the places web and app repos keep their icon.
fn favicon(cwd: &Path) -> Option<PathBuf> {
    ["favicon.svg", "favicon.png", "public/favicon.svg", "public/favicon.png", "static/favicon.svg", "static/favicon.png", "app/icon.png", "app/icon.svg", "assets/icon.png", "icon.png"]
        .iter()
        .map(|name| cwd.join(name))
        .find(|path| path.is_file())
}

pub fn title(meta: &SessionMeta) -> String {
    if meta.title.is_empty() { "New session".into() } else { meta.title.clone() }
}

/// One glyph per status: a spinner while working, amber needs you, green done and unread, red failed, gray otherwise.
fn glyph(status: Status, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let dot = |color: Hsla| div().size_2().rounded_full().bg(color);
    let ring = |color: Hsla| div().size_2().rounded_full().border_1().border_color(color);
    let glyph = match status {
        Status::Working => Spinner::new().xsmall().into_any_element(),
        Status::Starting => ring(theme.foreground).into_any_element(),
        Status::NeedsYou => dot(theme.warning).into_any_element(),
        Status::Done => dot(theme.success).into_any_element(),
        Status::Failed => dot(theme.danger).into_any_element(),
        Status::Idle => ring(theme.muted_foreground).into_any_element(),
        Status::Asleep => Icon::new(IconName::Moon).xsmall().text_color(theme.muted_foreground).into_any_element(),
    };
    div().flex_none().size_3p5().flex().items_center().justify_center().child(glyph).into_any_element()
}

/// `now`, `5m`, `3h`, `2d`.
fn ago(at: u64) -> String {
    let minutes = now_ms().saturating_sub(at) / 60_000;
    match minutes {
        0 => "now".into(),
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m => format!("{}d", m / 60 / 24),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::AppContext as _;

    use super::Sidebar;
    use crate::store::{SessionMeta, Store};

    #[gpui_kit::test]
    fn a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, cwd, updated, title, draft) in [("a", "/p", 1, "A", ""), ("b", "/p", 2, "B", ""), ("c", "/p", 3, "C", ""), ("d", "/q", 4, "D", ""), ("e", "/p", 5, "", "half")] {
            let meta = SessionMeta { id: id.into(), cwd: cwd.into(), updated, title: title.into(), draft: draft.into(), ..SessionMeta::default() };
            store.borrow_mut().save_session(meta).unwrap();
        }
        let sidebar = cx.new(|_| Sidebar::new(store.clone(), String::new()));
        let order = |cx: &mut gpui_kit::TestAppContext| cx.update(|cx| sidebar.read(cx).order());
        assert_eq!(order(cx), ["e", "d", "c", "b", "a"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("a", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("d", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"], "a drop into another project does nothing");
        sidebar.update(cx, |sidebar, cx| sidebar.change_settings(|settings| settings.hidden_projects.push("/q".into()), cx));
        assert_eq!(order(cx), ["e", "a", "c", "b"]);
    }
}
