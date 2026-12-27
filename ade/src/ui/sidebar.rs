//! The sidebar: every session in the index, grouped by project or sorted by attention into sections, with one status
//! glyph each. It repaints when a session's status, title, section or current tool changes, not on every streamed chunk.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariant};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::event::Event;
use crate::session::{Session, Status};
use crate::store::{CardStyle, Filter, Section, SessionMeta, Settings, Store, now_ms};
use crate::ui::icons::AppIcon;
use crate::ui::{self, Variant};

actions!(sidebar, [SelectPrevious, SelectNext, OpenSelected, OpenSelectedInLane]);

pub enum SidebarEvent {
    Open(String),
    /// Show it in a new lane beside the chat.
    OpenInLane(String),
    /// A new session in this directory.
    New(String),
    /// A new scratch session, in a folder of its own outside any project.
    NewScratch,
    /// A child session of this one, listed under it.
    NewChild(String),
    Delete(String),
    /// Delete on a session in an ADE worktree: Discard it first, then delete the session.
    DiscardAndDelete(String),
    /// Files dropped on a session's row: show it with them attached to its draft.
    Attach(String, Vec<PathBuf>),
}

/// The status chip's choices and the statuses each lets through.
const STATUSES: &[(&str, &[Status])] = &[
    ("Needs you", &[Status::NeedsYou]),
    ("Working", &[Status::Working, Status::Starting]),
    ("Waiting", &[Status::Waiting]),
    ("Done", &[Status::Done]),
    ("Failed", &[Status::Failed]),
    ("Idle", &[Status::Idle, Status::Asleep]),
];

/// What a row's hover card adds to the index record, read when the card opens.
#[derive(Clone, Default)]
struct Card {
    branch: Option<String>,
    /// The pull request open from the branch and its checks, as "3 passed, 1 failed".
    pr: Option<(u64, String)>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

pub struct Sidebar {
    store: Rc<RefCell<Store>>,
    open: HashMap<String, Entity<Session>>,
    /// Each open session's status, title, current tool and setup notice, copied when it notifies: the list reads these,
    /// never the sessions, since a view that reads an entity is drawn again whenever it changes, and a stream changes it each frame.
    shown: HashMap<String, (Status, String, Option<String>, Option<String>)>,
    pub current: String,
    pub by_project: bool,
    /// The first-run pane shows: it is the one way to start, so the list does not point at mod+n.
    pub welcome: bool,
    show_archived: bool,
    show_hidden: bool,
    /// Rows picked with cmd-click or shift-click, in the order picked; the selection bar and a picked row's menu act on
    /// all of them.
    picked: Vec<String>,
    folded: HashSet<String>,
    /// Coordinators whose whole crew is listed; the others list only the crew rows that need the user.
    crew_shown: HashSet<String>,
    /// Each project's favicon, looked up once per run.
    favicons: HashMap<String, Option<PathBuf>>,
    /// The sessions whose folder was gone at start; the callout names those not opened since.
    missing_at_start: HashSet<String>,
    pub focus: FocusHandle,
    /// The row the keys moved to, when it is not the current session.
    selected: Option<String>,
    /// The selection moved: the next render scrolls it into view.
    reveal: bool,
    scroll: ScrollHandle,
    filter: Filter,
    /// The search field over the list, made on the first render, which has the window it needs; and its text, lowercased.
    search: Option<(Entity<InputState>, Subscription)>,
    query: String,
    /// The filter chips show; they also show while any filter is set.
    show_filters: bool,
    /// Each hover card's branch and pull request, as last read.
    cards: HashMap<String, Card>,
    /// The `gh` program; tests point it at a fake one.
    gh: String,
    _observations: Vec<Subscription>,
    /// Draws the rows again when `agent status` posts.
    _statuses: Task<()>,
}

/// What a views menu item does to the sidebar.
type Change = Box<dyn Fn(&mut Sidebar, &mut Context<Sidebar>)>;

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
        div().px_2().py_1().rounded(theme.radius).border_1().border_color(theme.border).bg(theme.popover).text_size(ui::TEXT).shadow(ui::floating_shadow(cx)).child(self.title.clone())
    }
}

impl Sidebar {
    pub fn new(store: Rc<RefCell<Store>>, current: String, cx: &mut Context<Sidebar>) -> Sidebar {
        let missing_at_start = store.borrow().sessions().into_iter().filter(|meta| !meta.archived && !Path::new(&meta.cwd).is_dir()).map(|meta| meta.id).collect();
        Sidebar {
            store,
            open: HashMap::new(),
            shown: HashMap::new(),
            current,
            by_project: false,
            welcome: false,
            show_archived: false,
            show_hidden: false,
            picked: Vec::new(),
            // As T3 Code's list: what is put away waits folded at the bottom.
            folded: HashSet::from(["Settled".to_string(), "Snoozed".to_string()]),
            crew_shown: HashSet::new(),
            favicons: HashMap::new(),
            missing_at_start,
            focus: cx.focus_handle(),
            selected: None,
            reveal: false,
            scroll: ScrollHandle::new(),
            filter: Filter::default(),
            search: None,
            query: String::new(),
            show_filters: false,
            cards: HashMap::new(),
            gh: "gh".into(),
            _observations: Vec::new(),
            _statuses: cx.spawn(async move |this, cx| {
                let posted = crate::terminal::watch_statuses();
                while posted.recv().await.is_ok() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }),
        }
    }

    /// Follows an open session's status, title and current tool from now on.
    pub fn track(&mut self, session: &Entity<Session>, cx: &mut Context<Sidebar>) {
        let read = session.read(cx);
        let (id, row) = (read.meta.id.clone(), (read.status(), title(&read.meta), read.doing(), read.setup_notice()));
        self.shown.insert(id.clone(), row);
        self.open.insert(id, session.clone());
        let observation = cx.observe(session, |this, session, cx| {
            let session = session.read(cx);
            let (status, title, doing) = (session.status(), title(&session.meta), session.doing());
            // A streamed batch changes none of them; the folder check in setup_notice is a stat, so it waits for one that does.
            if this.shown.get(&session.meta.id).is_some_and(|shown| (&shown.0, &shown.1, &shown.2) == (&status, &title, &doing)) {
                return;
            }
            let row = (status, title, doing, session.setup_notice());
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
        self.rows().into_iter().map(|(meta, _)| meta.id).collect()
    }

    /// The listed sessions with their live status, in the order the sidebar draws them.
    pub fn rows(&self) -> Vec<(SessionMeta, Status)> {
        self.groups().into_iter().flat_map(|group| group.rows).collect()
    }

    fn selected(&self) -> &str {
        self.selected.as_deref().unwrap_or(&self.current)
    }

    /// Moves the selection `step` rows through the unfolded groups, stopping at either end.
    fn select(&mut self, step: isize, cx: &mut Context<Sidebar>) {
        let shown: Vec<String> = self.groups().into_iter().filter(|group| !self.folded.contains(&group.title)).flat_map(|group| self.unfolded(group.rows)).map(|(meta, ..)| meta.id).collect();
        let Some(last) = shown.len().checked_sub(1) else { return };
        let at = shown.iter().position(|id| id == self.selected()).map_or(0, |at| at.saturating_add_signed(step).min(last));
        self.selected = Some(shown[at].clone());
        self.reveal = true;
        cx.notify();
    }

    fn open_selected(&mut self, in_lane: bool, cx: &mut Context<Sidebar>) {
        let id = self.selected().to_string();
        self.selected = None;
        cx.emit(if in_lane { SidebarEvent::OpenInLane(id) } else { SidebarEvent::Open(id) });
    }

    #[cfg(test)]
    pub fn project_titles(&self) -> Vec<String> {
        self.groups().into_iter().filter(|group| matches!(group.kind, Kind::Project { .. })).map(|group| group.title).collect()
    }

    /// Titled groups of rows: drafts, then projects with their sessions or the sections sorted by attention, then the
    /// hidden projects and the archive when they are shown.
    fn groups(&self) -> Vec<Group> {
        let settings = self.store.borrow().settings(None);
        let (mut added, mut added_hidden): (Vec<String>, Vec<String>) =
            self.store.borrow().projects().into_iter().map(|project| project.path).partition(|path| !settings.hidden_projects.contains(path));
        if self.filter != Filter::default() || !self.query.is_empty() {
            // A project without sessions has nothing a filter lets through.
            (added, added_hidden) = (Vec::new(), Vec::new());
        }
        let (mut rows, mut drafts, mut hidden, mut archived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for meta in self.store.borrow().sessions() {
            let status = self.status(&meta);
            if !passes(&self.filter, &meta, status) || !title(&meta).to_lowercase().contains(&self.query) {
                continue;
            }
            if meta.archived {
                archived.push((meta, status));
            } else if meta.title.is_empty() && !meta.draft.is_empty() {
                drafts.push((meta, status));
            } else if settings.hidden_projects.iter().any(|project| project == meta.project()) {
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
            groups.extend(projects(rows, &added, &settings));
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
            groups.extend(projects(hidden, &added_hidden, &settings));
        }
        if self.show_archived && !archived.is_empty() {
            groups.push(Group { title: "Archived".into(), kind: Kind::Archived, rows: archived });
        }
        nest(&mut groups);
        groups
    }

    /// `rows` without the children of a folded parent, nor a coordinator's crew rows that need nothing from the user
    /// until that crew is shown, each marked whether it is a child drawn on its parent's rail.
    fn unfolded(&self, rows: Vec<(SessionMeta, Status)>) -> Vec<(SessionMeta, Status, bool)> {
        let coordinators: HashSet<String> = rows.iter().filter(|(meta, _)| meta.coordinator).map(|(meta, _)| meta.id.clone()).collect();
        let ids: HashSet<String> = rows.iter().map(|(meta, _)| meta.id.clone()).collect();
        rows.into_iter()
            .filter_map(|(meta, status)| {
                let nested = ids.contains(&meta.parent);
                let quiet_crew = coordinators.contains(&meta.parent) && !self.crew_shown.contains(&meta.parent) && !matches!(status, Status::NeedsYou | Status::Failed);
                (!nested || !self.folded.contains(&meta.parent) && !quiet_crew).then_some((meta, status, nested))
            })
            .collect()
    }

    /// Writes `change` to the session's record: through the session when it is open, so its copy stays the one saved.
    /// The open coordinators `meta` can join as crew, id, title and the mode that caps it: a thread with no parent and
    /// no children of its own that is no coordinator.
    fn crews_for(&self, meta: &SessionMeta, cx: &App) -> Vec<(String, String, String)> {
        let has_children = self.store.borrow().sessions().iter().any(|other| other.parent == meta.id);
        if !meta.parent.is_empty() || meta.coordinator || has_children {
            return Vec::new();
        }
        let mut crews: Vec<(String, String, String)> = self
            .open
            .values()
            .map(|session| session.read(cx))
            .filter(|session| session.meta.coordinator && session.meta.id != meta.id)
            .map(|session| (session.meta.id.clone(), title(&session.meta), session.mode().to_string()))
            .collect();
        crews.sort();
        crews
    }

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

    /// Moves a session to `project`: its index record names the project's folder, and an open session's agent
    /// restarts there.
    pub fn move_to_project(&mut self, id: &str, project: &str, cx: &mut Context<Sidebar>) {
        match self.open.get(id) {
            Some(session) => session.update(cx, |session, cx| {
                session.meta.project.clear();
                session.move_to(project.to_string(), cx);
            }),
            None => self.change(id, |meta| (meta.cwd, meta.project) = (project.to_string(), String::new()), cx),
        }
        cx.notify();
    }

    /// Makes a scratch session's folder a project of its own: a git repository, listed under its own name.
    pub fn turn_into_project(&mut self, meta: &SessionMeta, cx: &mut Context<Sidebar>) {
        let (id, cwd) = (meta.id.clone(), meta.cwd.clone());
        let init = cx.background_spawn(async move { crate::workspace::git(Path::new(&cwd), &["init", "--quiet"]) });
        cx.spawn(async move |this, cx| match init.await {
            Ok(_) => {
                let _ = this.update(cx, |this, cx| this.change(&id, |meta| meta.project.clear(), cx));
            }
            Err(error) => eprintln!("ade: {error}"),
        })
        .detach();
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Sidebar>) {
        if let Err(error) = self.store.borrow_mut().change_settings(None, change) {
            eprintln!("ade: {error}");
        }
        cx.notify();
    }

    /// Moves sessions to `section`, or each keeps its own on `None`, and in or out of the archive, with one toast that
    /// undoes it for all of them for 5 s.
    pub fn file(&mut self, ids: &[String], section: Option<Section>, archived: bool, label: &str, window: &mut Window, cx: &mut Context<Sidebar>) {
        let before: Vec<SessionMeta> = ids.iter().filter_map(|id| self.store.borrow().session(id)).collect();
        for meta in &before {
            self.change(&meta.id, |meta| (meta.section, meta.archived) = (section.unwrap_or(meta.section), archived), cx);
        }
        self.picked.clear();
        let message = if before.len() == 1 { label.to_string() } else { format!("{label}: {} sessions", before.len()) };
        let sidebar = cx.entity().downgrade();
        let toast = Notification::new().id::<Undo>().message(message).action(move |_, _, cx| {
            let (sidebar, before) = (sidebar.clone(), before.clone());
            let note = cx.entity().downgrade();
            ui::button("undo", Variant::Secondary, t!("sidebar.undo").to_string()).on_click(move |_, window, cx| {
                let _ = sidebar.update(cx, |this, cx| {
                    for meta in &before {
                        this.change(&meta.id, |now| (now.section, now.archived) = (meta.section, meta.archived), cx);
                    }
                });
                let _ = note.update(cx, |note, cx| note.dismiss(window, cx));
            })
        });
        // An action turns autohide off; the undo only lasts 5 s.
        window.push_notification(toast.autohide(true), cx);
    }

    /// Marks sessions read or unread; read ones leave the bell and the Dock badge.
    pub fn set_unread(&mut self, ids: &[String], unread: bool, cx: &mut Context<Sidebar>) {
        for id in ids {
            self.change(id, |meta| meta.unread = unread, cx);
        }
    }

    /// A plain click opens the session and drops the selection. cmd-click (ctrl-click off macOS) picks or unpicks a row, shift-click picks the
    /// rows from the last one picked; the shown session is where a selection starts, as in Finder.
    fn click_row(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<Sidebar>) {
        if !modifiers.secondary(cx) && !modifiers.shift {
            self.picked.clear();
            cx.emit(SidebarEvent::Open(id.to_string()));
            return cx.notify();
        }
        let order = self.order();
        if self.picked.is_empty() && order.contains(&self.current) && self.current != id {
            self.picked.push(self.current.clone());
        }
        let anchor = self.picked.last().and_then(|last| order.iter().position(|row| row == last));
        match (modifiers.shift, anchor, order.iter().position(|row| row == id)) {
            (true, Some(from), Some(to)) => {
                for row in &order[from.min(to)..=from.max(to)] {
                    if !self.picked.contains(row) {
                        self.picked.push(row.clone());
                    }
                }
            }
            _ => match self.picked.iter().position(|row| row == id) {
                Some(at) => drop(self.picked.remove(at)),
                None => self.picked.push(id.to_string()),
            },
        }
        cx.notify();
    }

    /// Over the list while rows are picked: how many, Archive, the other actions for all of them, and a way out.
    fn render_selection_bar(&self, cx: &mut Context<Sidebar>) -> Option<impl IntoElement + use<>> {
        if self.picked.is_empty() {
            return None;
        }
        let ids = self.picked.clone();
        let archived = ids.iter().all(|id| self.store.borrow().session(id).is_some_and(|meta| meta.archived));
        let label = if archived { "Unarchive" } else { "Archive" };
        let (sidebar, menu_ids) = (cx.entity().downgrade(), ids.clone());
        let bar = h_flex()
            .id("selection-bar")
            .gap_1()
            .px_2()
            .py_1()
            .mb_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().sidebar_accent)
            .text_xs()
            .child(div().flex_1().child(format!("{} selected", ids.len())))
            .child(ui::button("archive-selected", Variant::Ghost, label).on_click(cx.listener(move |this, _, window, cx| this.file(&ids, None, !archived, label, window, cx))))
            .child(
                ui::icon_button("selection-actions", Variant::Ghost, IconName::Ellipsis, t!("sidebar.more_actions").to_string())
                    .dropdown_menu(move |menu, _, _| selection_menu(menu, sidebar.clone(), menu_ids.clone(), archived)),
            )
            .child(ui::icon_button("clear-selection", Variant::Ghost, IconName::Close, t!("sidebar.clear_selection").to_string()).on_click(cx.listener(|this, _, _, cx| {
                this.picked.clear();
                cx.notify();
            })));
        Some(bar)
    }

    /// Puts the dragged session just above `target`; a drop in another section of the attention list files it there too.
    fn drop_on(&mut self, dragged: &str, target: &str, section: Option<Section>, cx: &mut Context<Sidebar>) {
        let (Some(moved), Some(target)) = (self.store.borrow().session(dragged), self.store.borrow().session(target)) else { return };
        if moved.id == target.id || (self.by_project && moved.project() != target.project()) {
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
            if session.read(cx).meta.project() == cwd {
                session.update(cx, |session, cx| session.hibernate(cx));
            }
        }
    }

    /// A session in a worktree ADE made goes through Discard first, so its worktree is not left behind; any other asks
    /// to confirm.
    pub fn delete(&self, meta: &SessionMeta, window: &mut Window, cx: &mut Context<Sidebar>) {
        if !in_worktree(meta, &self.store.borrow().root) {
            return self.confirm_delete(meta, window, cx);
        }
        let (cwd, meta) = (PathBuf::from(&meta.cwd), meta.clone());
        let read = cx.background_spawn(async move { crate::workspace::Worktree::of(&cwd).is_ok_and(|worktree| worktree.made_by_ade()) });
        cx.spawn_in(window, async move |this, cx| {
            let owned = read.await;
            let _ = this.update_in(cx, |this, window, cx| match owned {
                true => cx.emit(SidebarEvent::DiscardAndDelete(meta.id.clone())),
                false => this.confirm_delete(&meta, window, cx),
            });
        })
        .detach();
    }

    fn confirm_delete(&self, meta: &SessionMeta, window: &mut Window, cx: &mut Context<Sidebar>) {
        let (sidebar, id) = (cx.entity().downgrade(), meta.id.clone());
        let title = t!("sidebar.delete_title", title = title(meta)).to_string();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (sidebar, id) = (sidebar.clone(), id.clone());
            alert.title(title.clone()).description(t!("sidebar.delete_description").to_string()).confirm().ok_text(t!("sidebar.delete").to_string()).ok_variant(ButtonVariant::Danger).on_ok(
                move |_, _, cx| {
                    let _ = sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Delete(id.clone())));
                    true
                },
            )
        });
    }

    fn render_row(&self, meta: SessionMeta, status: Status, kind: &Kind, selected: bool, card_style: CardStyle, cx: &mut Context<Sidebar>) -> AnyElement {
        let theme = cx.theme();
        let current = meta.id == self.current;
        let picked = self.picked.contains(&meta.id);
        let selection = (picked && self.picked.len() > 1).then(|| self.picked.clone());
        let id = meta.id.clone();
        let sidebar = cx.entity().downgrade();
        let menu_meta = meta.clone();
        let crews = self.crews_for(&meta, cx);
        let doing = self.state_line(&meta, status);
        let regenerate = self.open.get(&meta.id).cloned();
        let root = self.store.borrow().root.clone();
        let store = self.store.clone();
        let dragged = Dragged { id: meta.id.clone(), title: title(&meta) };
        // Rows take a drop where the drop has a meaning: within a project, or into a stored section.
        let drop_section = match kind {
            Kind::Project { .. } => Some(None),
            Kind::Section(Some(section)) => Some(Some(*section)),
            _ => None,
        };
        // Three lines, as T3 Code's rows: the project and the age, the title, then what the agent does or its status.
        let muted = theme.muted_foreground;
        let chip = div()
            .flex_none()
            .size_4()
            .rounded(theme.radius / 2.)
            .bg(theme.muted)
            .text_color(theme.foreground)
            .text_size(rems(0.5625))
            .flex()
            .items_center()
            .justify_center()
            .children(monogram(meta.project(), &root));
        let place = h_flex()
            .gap_1p5()
            .text_xs()
            .text_color(muted)
            .child(chip)
            .child(div().flex_1().min_w_0().truncate().child(crate::ui::projects::label_of(meta.project(), &root)))
            .child(div().flex_none().child(ago(meta.updated)));
        let title_text = div().flex_1().min_w_0().truncate().child(title(&meta));
        // A coordinator's monogram, in the accent color.
        let avatar = meta.coordinator.then(|| {
            let initial = title(&meta).chars().next().unwrap_or('C').to_uppercase().to_string();
            div().flex_none().size_4().rounded_full().bg(theme.primary).text_color(theme.primary_foreground).text_size(rems(0.5625)).flex().items_center().justify_center().child(initial)
        });
        let title_line = h_flex()
            .gap_1p5()
            .min_w_0()
            .text_sm()
            .text_color(if current || picked { theme.foreground } else { theme.secondary_foreground })
            .when(status == Status::Done, |this| this.font_medium())
            .children(avatar)
            .child(title_text);
        let host = crate::agents::attach::host(&meta.command).map(|host| {
            let dot = if self.store.borrow().unreachable().contains(&meta.id) { theme.danger } else { theme.success };
            h_flex().id("host").test_support().flex_none().gap_1().px_1p5().rounded_full().bg(theme.muted).child(div().size_1p5().rounded_full().bg(dot)).child(host.to_string())
        });
        let state = h_flex()
            .gap_1p5()
            .text_xs()
            .text_color(muted)
            .child(glyph(status, cx))
            .child(div().flex_1().min_w_0().truncate().child(doing))
            .child(div().flex_none().child(agent_of(&meta).to_string()))
            .children(host);
        let pr_card = meta.wake.as_ref().filter(|wake| card_style == CardStyle::PullRequest && wake.number > 0).map(|wake| {
            h_flex()
                .gap_1p5()
                .text_xs()
                .text_color(muted)
                .child(Icon::new(IconName::Github).size_3())
                .child(div().flex_1().min_w_0().truncate().child(format!("{} {}", wake.label, wake.branch)))
                .child(div().flex_none().child(wake.waiting.clone()))
        });
        let attach = meta.id.clone();
        let row = v_flex()
            .id(SharedString::from(format!("session-{}", meta.id)))
            .test_support()
            .gap_0p5()
            .p_2()
            .rounded(theme.radius)
            .border_1()
            .border_color(if selected { theme.ring } else { transparent_black() })
            .cursor_pointer()
            // @rokartur/ui's chat sidebar rows: the foreground at 7% when current, 4.5% on hover (8% and 5% in dark).
            .when(current || picked, |this| this.bg(theme.foreground.opacity(if theme.is_dark() { 0.08 } else { 0.07 })))
            .when(!current && !picked, |this| this.hover(|this| this.bg(theme.foreground.opacity(if theme.is_dark() { 0.05 } else { 0.045 }))))
            .child(place)
            .child(title_line)
            .children(pr_card)
            .child(state)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.click_row(&id, event.modifiers(), cx)))
            .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().sidebar_accent))
            .on_drop(cx.listener(move |_, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                cx.emit(SidebarEvent::Attach(attach.clone(), paths.paths().to_vec()));
            }))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .when_some(drop_section, |this, section| {
                let target = meta.id.clone();
                this.drag_over::<Dragged>(|style, _, _, cx| style.bg(cx.theme().sidebar_accent))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| this.drop_on(&dragged.id, &target, section, cx)))
            })
            .context_menu(move |menu, _, _| {
                if let Some(ids) = &selection {
                    return selection_menu(menu, sidebar.clone(), ids.clone(), menu_meta.archived);
                }
                let meta = menu_meta.clone();
                let item = |label: &'static str, icon: Icon, section: Section, archived: bool| {
                    let (sidebar, ids) = (sidebar.clone(), vec![meta.id.clone()]);
                    PopupMenuItem::new(label).icon(icon).on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.file(&ids, Some(section), archived, label, window, cx));
                    })
                };
                let lane = {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new(t!("sidebar.open_in_lane").to_string()).icon(IconName::PanelRight).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::OpenInLane(id.clone())));
                    })
                };
                let child = meta.parent.is_empty().then(|| {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new(t!("sidebar.new_child").to_string()).icon(IconName::Plus).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::NewChild(id.clone())));
                    })
                });
                let coordinator = meta.parent.is_empty().then(|| {
                    let (sidebar, id, promote) = (sidebar.clone(), meta.id.clone(), !meta.coordinator);
                    PopupMenuItem::new(if promote { t!("sidebar.make_coordinator") } else { t!("sidebar.make_regular") }.to_string()).icon(AppIcon::Users).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| meta.coordinator = promote, cx));
                    })
                });
                let joins: Vec<PopupMenuItem> = crews
                    .iter()
                    .map(|(coordinator, name, mode)| {
                        let (sidebar, id, coordinator, mode) = (sidebar.clone(), meta.id.clone(), coordinator.clone(), mode.clone());
                        PopupMenuItem::new(t!("sidebar.move_into_crew", name = name).to_string()).icon(AppIcon::Users).on_click(move |_, _, cx| {
                            let (coordinator, mode) = (coordinator.clone(), mode.clone());
                            let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| (meta.parent, meta.max_mode) = (coordinator, mode), cx));
                        })
                    })
                    .collect();
                let unread = {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new(t!("sidebar.mark_unread").to_string()).icon(IconName::EyeOff).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| meta.unread = true, cx));
                    })
                };
                let scratch = (meta.project == crate::workspace::scratch_root(&root).to_string_lossy()).then(|| {
                    let (sidebar, meta) = (sidebar.clone(), meta.clone());
                    PopupMenuItem::new(t!("sidebar.turn_into_project").to_string()).icon(AppIcon::FolderPlus).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.turn_into_project(&meta, cx));
                    })
                });
                let scratch_root = crate::workspace::scratch_root(&root).to_string_lossy().into_owned();
                let added = store.borrow().projects().into_iter().map(|project| project.path);
                let mut projects: Vec<String> = store.borrow().sessions().iter().map(|meta| meta.project().to_string()).chain(added).filter(|project| *project != scratch_root).collect();
                projects.sort();
                projects.dedup();
                // A session in a worktree moved away would leave the worktree behind, owned by no session.
                let movable = !in_worktree(&meta, &root);
                let moves: Vec<PopupMenuItem> = projects
                    .iter()
                    .filter(|project| movable && **project != meta.project())
                    .map(|project| {
                        let (sidebar, id, project) = (sidebar.clone(), meta.id.clone(), project.clone());
                        PopupMenuItem::new(t!("sidebar.move_to", project = crate::ui::projects::name_of(&project)).to_string()).icon(IconName::Folder).on_click(move |_, _, cx| {
                            let _ = sidebar.update(cx, |this, cx| this.move_to_project(&id, &project, cx));
                        })
                    })
                    .collect();
                let regenerate = regenerate.clone().map(|session| {
                    PopupMenuItem::new(t!("sidebar.regenerate_title").to_string()).icon(AppIcon::WandSparkles).on_click(move |_, _, cx| session.update(cx, |session, cx| session.regenerate_title(cx)))
                });
                let delete = {
                    let (sidebar, meta) = (sidebar.clone(), meta.clone());
                    PopupMenuItem::new(t!("sidebar.delete").to_string()).icon(IconName::Delete).on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.delete(&meta, window, cx));
                    })
                };
                let section = |label, icon: Icon, section| (meta.section != section || meta.archived).then(|| item(label, icon, section, false));
                menu.item(lane)
                    .when_some(child, |menu, item| menu.item(item))
                    .when_some(coordinator, |menu, item| menu.item(item))
                    .when(!joins.is_empty(), |menu| joins.into_iter().fold(menu, |menu, item| menu.item(item)))
                    .separator()
                    .when_some(section("Pin", AppIcon::Pin.into(), Section::Pinned), |menu, item| menu.item(item))
                    .when_some(
                        if meta.section == Section::Pinned { section("Unpin", AppIcon::Pin.into(), Section::Active) } else { section("Move to Active", IconName::Inbox.into(), Section::Active) },
                        |menu, item| menu.item(item),
                    )
                    .when_some(section("Settle", IconName::CircleCheck.into(), Section::Settled), |menu, item| menu.item(item))
                    .when_some(section("Snooze", AppIcon::Clock.into(), Section::Snoozed), |menu, item| menu.item(item))
                    .separator()
                    .item(unread)
                    .when_some(regenerate, |menu, item| menu.item(item))
                    .when_some(scratch, |menu, item| menu.item(item))
                    .when(!moves.is_empty(), |menu| moves.into_iter().fold(menu.separator(), |menu, item| menu.item(item)))
                    .item(if meta.archived { item("Unarchive", AppIcon::ArchiveRestore.into(), meta.section, false) } else { item("Archive", AppIcon::Archive.into(), meta.section, true) })
                    .separator()
                    .item(delete)
            });
        let card = SharedString::from(format!("card-{}", meta.id));
        session_card(cx.entity(), card, meta, row).anchor(Anchor::LeftCenter).trigger_style(StyleRefinement::default().w_full()).into_any_element()
    }

    /// Reads the branch of a hovered row's folder and the pull request open from it, off the UI thread.
    fn read_card(&mut self, id: String, cwd: String, cx: &mut Context<Sidebar>) {
        let gh = self.gh.clone();
        let read = cx.background_spawn(async move {
            let cwd = PathBuf::from(cwd);
            let branch = crate::workspace::branch(&cwd);
            let pr = branch.as_ref().and_then(|_| crate::workspace::pull_request(&cwd, &gh)).map(|pr| (pr.number, checks(&pr.checks)));
            Card { branch, pr }
        });
        cx.spawn(async move |this, cx| {
            let card = read.await;
            let _ = this.update(cx, |this, cx| {
                this.cards.insert(id, card);
                cx.notify();
            });
        })
        .detach();
    }

    /// A row's hover card: title, project and branch, the pull request with its checks, and the last reply of a session
    /// opened in this run.
    fn render_card(&self, meta: &SessionMeta, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let card = self.cards.get(&meta.id).cloned().unwrap_or_default();
        // shortcut: a session not opened in this run shows no reply, its log is not read for a hover; read it if missed.
        let reply = self.open.get(&meta.id).map(|session| last_reply(session.read(cx))).filter(|reply| !reply.is_empty());
        let place = [Some(crate::ui::projects::label_of(meta.project(), &self.store.borrow().root)), card.branch].into_iter().flatten().collect::<Vec<_>>().join(" / ");
        let muted = |text: String| div().text_xs().text_color(theme.muted_foreground).child(text);
        v_flex()
            .id(SharedString::from(format!("card-body-{}", meta.id)))
            .test_support()
            .w(px(300.))
            .gap_1()
            .text_sm()
            .child(div().font_medium().child(title(meta)))
            .child(muted(place))
            .children(card.pr.map(|(number, checks)| muted(format!("#{number}: {checks}"))))
            // shortcut: only code ticks are dropped from the reply's Markdown, the rest reads as written; render it if cards grow.
            .children(reply.map(|reply| div().pt_1().line_clamp(4).text_ellipsis().text_color(theme.secondary_foreground).child(reply.replace('`', ""))))
    }

    /// A row's third line: the tool the agent runs, else the last `agent status` from its folder, else its status.
    fn state_line(&self, meta: &SessionMeta, status: Status) -> String {
        let doing = self.shown.get(&meta.id).filter(|_| self.open.contains_key(&meta.id)).and_then(|(_, _, doing, _)| doing.clone());
        doing.or_else(|| crate::terminal::status_for(&meta.cwd)).unwrap_or_else(|| status_word(status).to_string())
    }

    /// The line under a parent's row that folds its children's rail.
    fn render_fold(&self, id: String, count: usize, coordinator: bool, cx: &mut Context<Sidebar>) -> AnyElement {
        if coordinator {
            return self.render_crew_fold(id, count, cx);
        }
        let folded = self.folded.contains(&id);
        let noun = if count == 1 { "child session" } else { "child sessions" };
        let label = if folded { format!("Show {count} {noun}") } else { format!("Hide {count} {noun}") };
        div()
            .id(SharedString::from(format!("fold-{id}")))
            .test_support()
            .ml_3()
            .pl_1p5()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.folded.remove(&id) {
                    this.folded.insert(id.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The line under a coordinator's row: its crew lists only what needs the user until this line shows all of it.
    fn render_crew_fold(&self, id: String, count: usize, cx: &mut Context<Sidebar>) -> AnyElement {
        let shown = self.crew_shown.contains(&id);
        let label = if shown { "Show only crew that needs you".to_string() } else { format!("Show all {count} crew") };
        div()
            .id(SharedString::from(format!("crew-{id}")))
            .test_support()
            .ml_3()
            .pl_1p5()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.crew_shown.remove(&id) {
                    this.crew_shown.insert(id.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_heading(&mut self, group: &Group, cx: &mut Context<Sidebar>) -> AnyElement {
        let theme = cx.theme().clone();
        let heading =
            // @rokartur/ui's chat sidebar group label: 32 px, its text 7 px off the bottom.
            h_flex().id(SharedString::from(format!("group-{}", group.title))).test_support().gap_2().px_3().pb_1().min_h_8().items_end().text_xs().font_medium().text_color(theme.muted_foreground);
        let Kind::Project { pinned, hidden } = group.kind else {
            let (fold, folded) = (group.title.clone(), self.folded.contains(&group.title));
            // Centered, so the chevron sits on the label's line; 8 px above keeps the label where the bottom alignment had it.
            let heading = heading
                .items_center()
                .pt_2()
                .cursor_pointer()
                .child(div().flex_1().min_w_0().truncate().child(group_name(&group.title)))
                .child(group.rows.len().to_string())
                .child(ui::chevron("chevron", !folded).small())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.folded.remove(&fold) {
                        this.folded.insert(fold.clone());
                    }
                    cx.notify();
                }));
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
        let name = self.store.borrow().project(&cwd).map(|project| project.name).filter(|name| !name.is_empty()).unwrap_or_else(|| crate::ui::projects::label_of(&cwd, &self.store.borrow().root));
        let sidebar = cx.entity().downgrade();
        let (fold, new_in) = (cwd.clone(), cwd.clone());
        heading
            .cursor_pointer()
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(folded, |this| this.child(Icon::new(IconName::ChevronRight).size_4()))
            .child(ui::icon_button(SharedString::from(format!("new-in-{cwd}")), Variant::Ghost, IconName::Plus, t!("sidebar.new_in_project").to_string()).on_click(cx.listener(move |_, _, _, cx| {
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
                let toggle = |label: String, icon: Icon, list: fn(&mut Settings) -> &mut Vec<String>| {
                    let (sidebar, cwd) = (sidebar.clone(), cwd.clone());
                    PopupMenuItem::new(label).icon(icon).on_click(move |_, _, cx| {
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
                    PopupMenuItem::new(t!("sidebar.sleep_project").to_string()).icon(IconName::Moon).on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.sleep_project(&cwd, cx));
                    })
                };
                menu.item(toggle(if pinned { t!("sidebar.unpin_project") } else { t!("sidebar.pin_project") }.to_string(), AppIcon::Pin.into(), |settings| &mut settings.pinned_projects))
                    .item(toggle(if hidden { t!("sidebar.show_project") } else { t!("sidebar.hide_project") }.to_string(), if hidden { IconName::Eye } else { IconName::EyeOff }.into(), |settings| {
                        &mut settings.hidden_projects
                    }))
                    .separator()
                    .item(sleep)
            })
            .into_any_element()
    }

    /// The project filter, as T3 Code's, then grouping, the filter chips, the saved views and a scratch session.
    fn views_menu(&self, cx: &mut Context<Sidebar>) -> impl IntoElement + use<> {
        let (sidebar, filter, show, by_project) = (cx.entity().downgrade(), self.filter.clone(), self.show_filters, self.by_project);
        let root = self.store.borrow().root.clone();
        let views = self.store.borrow().settings(None).views;
        let mut projects: Vec<String> = self.store.borrow().sessions().iter().filter(|meta| !meta.archived).map(|meta| meta.project().to_string()).collect();
        projects.sort();
        projects.dedup();
        ui::icon_button("views", Variant::Ghost, IconName::FolderOpen, t!("sidebar.views").to_string()).dropdown_menu(move |mut menu, _, _| {
            let item = |label: String, change: Change| {
                let sidebar = sidebar.clone();
                PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let _ = sidebar.update(cx, |this, cx| {
                        change(this, cx);
                        cx.notify();
                    });
                })
            };
            let all = filter.project.is_none();
            menu = menu.item(item(t!("sidebar.all_projects").into(), Box::new(|this, _| this.filter.project = None)).checked(all));
            for project in &projects {
                let picked = project.clone();
                let name = crate::ui::projects::label_of(project, &root);
                menu = menu.item(item(name, Box::new(move |this, _| this.filter.project = Some(picked.clone()))).checked(filter.project.as_ref() == Some(project)));
            }
            menu = menu
                .separator()
                .item(item(t!("sidebar.group_by_project").into(), Box::new(|this, _| this.by_project ^= true)).checked(by_project))
                .item(item(if show { t!("sidebar.hide_filters") } else { t!("sidebar.show_filters") }.into(), Box::new(|this, _| this.show_filters ^= true)).icon(AppIcon::Funnel))
                .item(item(t!("sidebar.new_scratch").into(), Box::new(|_, cx| cx.emit(SidebarEvent::NewScratch))).icon(IconName::Plus));
            if !views.is_empty() {
                menu = menu.separator().label(t!("sidebar.saved_views").to_string());
            }
            for view in &views {
                let picked = view.clone();
                menu = menu.item(item(view_name(view, &root), Box::new(move |this, _| this.filter = picked.clone())).checked(*view == filter));
            }
            if filter == Filter::default() {
                return menu;
            }
            let current = filter.clone();
            menu = menu.separator().item(if views.contains(&filter) {
                item(t!("sidebar.delete_view").into(), Box::new(move |this, cx| this.change_settings(|settings| settings.views.retain(|view| *view != current), cx))).icon(IconName::Delete)
            } else {
                item(t!("sidebar.save_view").into(), Box::new(move |this, cx| this.change_settings(|settings| settings.views.push(current.clone()), cx))).icon(AppIcon::Bookmark)
            });
            menu.item(item(t!("sidebar.clear_filters").into(), Box::new(|this, _| this.filter = Filter::default())).icon(IconName::Close))
        })
    }

    /// The status, agent and project chips over the index.
    fn render_chips(&self, cx: &mut Context<Sidebar>) -> impl IntoElement + use<> {
        let store = self.store.borrow();
        let sessions = store.sessions();
        let mut agents: Vec<String> = sessions.iter().map(|meta| agent_of(meta).to_string()).collect();
        let mut projects: Vec<String> = sessions.iter().map(|meta| meta.project().to_string()).collect();
        agents.sort();
        agents.dedup();
        projects.sort();
        projects.dedup();
        let statuses = STATUSES.iter().map(|(label, _)| (label.to_string(), label.to_string())).collect();
        let agents = agents.into_iter().map(|agent| (agent.clone(), agent)).collect();
        let projects = projects.into_iter().map(|project| (crate::ui::projects::label_of(&project, &store.root), project)).collect();
        h_flex()
            .flex_wrap()
            .gap_1()
            .px_1()
            .pb_1()
            .child(self.chip("filter-status", "Status", statuses, |filter| &mut filter.status, cx))
            .child(self.chip("filter-agent", "Agent", agents, |filter| &mut filter.agent, cx))
            .child(self.chip("filter-project", "Project", projects, |filter| &mut filter.project, cx))
    }

    /// One chip: its value, or `name` while unset. `choices` are each a label and the value it sets.
    fn chip(&self, id: &'static str, name: &'static str, choices: Vec<(String, String)>, field: fn(&mut Filter) -> &mut Option<String>, cx: &mut Context<Sidebar>) -> impl IntoElement + use<> {
        let value = field(&mut self.filter.clone()).clone();
        let shown = choices.iter().find(|(_, choice)| Some(choice) == value.as_ref()).map(|(label, _)| label.clone()).or(value.clone()).unwrap_or(name.to_string());
        let sidebar = cx.entity().downgrade();
        Button::new(id).xsmall().outline().label(shown).selected(value.is_some()).dropdown_menu(move |mut menu, _, _| {
            let pick = |label: String, choice: Option<String>| {
                let (sidebar, checked) = (sidebar.clone(), choice == value);
                PopupMenuItem::new(label).checked(checked).on_click(move |_, _, cx| {
                    let _ = sidebar.update(cx, |this, cx| {
                        *field(&mut this.filter) = choice.clone();
                        cx.notify();
                    });
                })
            };
            menu = menu.item(pick(format!("Any {}", name.to_lowercase()), None));
            for (label, choice) in &choices {
                menu = menu.item(pick(label.clone(), Some(choice.clone())));
            }
            menu
        })
    }

    /// The search field, made on the first render: an input needs the window.
    fn search_field(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) -> Entity<InputState> {
        if let Some((input, _)) = &self.search {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("sidebar.search").to_string()));
        let typed = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().trim().to_lowercase();
                cx.notify();
            }
        });
        self.search = Some((input.clone(), typed));
        input
    }

    /// One callout over the list for sessions whose worktree is being set up or whose folder is gone.
    fn render_callout(&self, cx: &mut Context<Sidebar>) -> Option<impl IntoElement + use<>> {
        let notices = self.callout_notices();
        if notices.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let mut callout = v_flex().id("sidebar-callout").mx_1().mb_1().px_2().py_1().gap_0p5().rounded(theme.radius).bg(theme.warning.opacity(0.12)).text_xs();
        for (id, text) in notices {
            let open = id.clone();
            callout = callout.child(
                div()
                    .id(SharedString::from(format!("callout-{id}")))
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .child(text)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::Open(open.clone())))),
            );
        }
        Some(callout)
    }

    /// Each callout line's session and text, sorted: open sessions as they say, the others as their folder was at start.
    fn callout_notices(&self) -> Vec<(String, String)> {
        let mut notices = Vec::new();
        for (id, (_, title, _, notice)) in &self.shown {
            if let Some(notice) = notice.as_ref().filter(|_| self.open.contains_key(id)) {
                notices.push((id.clone(), format!("{title}: {notice}")));
            }
        }
        if self.missing_at_start.iter().any(|id| !self.open.contains_key(id)) {
            for meta in self.store.borrow().sessions() {
                if self.missing_at_start.contains(&meta.id) && !self.open.contains_key(&meta.id) && !meta.archived {
                    notices.push((meta.id.clone(), format!("{}: Folder {} is missing", title(&meta), meta.cwd)));
                }
            }
        }
        notices.sort();
        notices
    }

    /// The repo's favicon, else its first letter; a ring around it while any of its sessions works (mechanic 9: still).
    fn project_icon(&mut self, cwd: &str, working: bool, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let favicon = self.favicons.entry(cwd.to_string()).or_insert_with(|| favicon(Path::new(cwd))).clone();
        let letter = monogram(cwd, &self.store.borrow().root);
        let inner = match favicon {
            Some(path) => img(path).size_full().rounded_sm().into_any_element(),
            None => div()
                .size_full()
                .rounded_sm()
                .bg(theme.muted)
                .text_color(theme.foreground)
                .text_size(rems(0.5625))
                .flex()
                .items_center()
                .justify_center()
                .map(|this| match letter {
                    Some(letter) => this.child(letter),
                    None => this.child(Icon::new(IconName::FileText).size_3()),
                })
                .into_any_element(),
        };
        div().flex_none().size_4().rounded_sm().when(working, |this| this.p_px().border_1().border_color(theme.primary)).child(inner).into_any_element()
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focused = self.focus.is_focused(window);
        let (archived, hidden) = {
            let store = self.store.borrow();
            let sessions = store.sessions();
            let hidden_projects = store.settings(None).hidden_projects;
            let hidden: HashSet<&str> = sessions.iter().filter(|meta| !meta.archived && hidden_projects.iter().any(|project| project == meta.project())).map(|meta| meta.project()).collect();
            (sessions.iter().filter(|meta| meta.archived).count(), hidden.len())
        };
        let search = self.search_field(window, cx);
        let header = h_flex()
            .gap_1()
            .pl_1()
            .pb_2()
            .child(div().flex_1().min_w_0().child(ui::input(&search).appearance(false).cleanable(true).prefix(Icon::new(IconName::Search).size_4().text_color(theme.muted_foreground))))
            .child(self.views_menu(cx))
            .when(!self.welcome, |this| {
                this.child(
                    ui::icon_button("new-session", Variant::Ghost, IconName::Plus, t!("sidebar.new_session").to_string())
                        .tooltip_with_action(t!("sidebar.new_session").to_string(), &crate::NewSession, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::NewSession), cx)),
                )
            });
        let chips = (self.show_filters || self.filter != Filter::default()).then(|| self.render_chips(cx));
        let mut list = v_flex().id("sessions").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).gap_0p5();
        // Children before the selected row, so a key that moves the selection scrolls it into view.
        let mut child = 0;
        let groups = self.groups();
        if groups.is_empty() && !self.welcome {
            list = list.child(
                ui::EmptyState::new("start-hint", IconName::Inbox, t!("sidebar.no_sessions").to_string()).description(t!("sidebar.start_hint", key = format!("{}N", crate::keys::MOD)).to_string()),
            );
            child += 1;
        }
        let card_style = self.store.borrow().settings(None).sidebar_card;
        for group in groups {
            // The flat list's main run goes unnamed, as T3 Code's.
            if group.kind != Kind::Section(Some(Section::Active)) {
                list = list.child(self.render_heading(&group, cx));
                child += 1;
            }
            if self.folded.contains(&group.title) {
                continue;
            }
            let children: HashMap<String, usize> = group.rows.iter().fold(HashMap::new(), |mut children, (meta, _)| {
                *children.entry(meta.parent.clone()).or_default() += 1;
                children
            });
            for (meta, status, nested) in self.unfolded(group.rows) {
                let selected = focused && meta.id == self.selected();
                if selected && std::mem::take(&mut self.reveal) {
                    self.scroll.scroll_to_item(child);
                }
                let (id, coordinator) = (meta.id.clone(), meta.coordinator);
                let row = self.render_row(meta, status, &group.kind, selected, card_style, cx);
                list = list.child(if nested { div().ml_3().pl_1p5().border_l_1().border_color(theme.border).child(row).into_any_element() } else { row });
                child += 1;
                if let Some(count) = children.get(&id) {
                    list = list.child(self.render_fold(id, *count, coordinator, cx));
                    child += 1;
                }
            }
        }
        let toggle = |id: &'static str, label: String, flip: fn(&mut Sidebar)| {
            div().id(id).test_support().px_2().pt_2().text_xs().text_color(theme.muted_foreground).cursor_pointer().child(label).on_click(cx.listener(move |this, _, _, cx| {
                flip(this);
                cx.notify();
            }))
        };
        if hidden > 0 {
            let label = if self.show_hidden { t!("sidebar.hide_hidden") } else { t!("sidebar.hidden_projects", count = hidden) }.to_string();
            list = list.child(toggle("toggle-hidden", label, |this| this.show_hidden = !this.show_hidden));
        }
        if archived > 0 {
            let label = if self.show_archived { t!("sidebar.hide_archived") } else { t!("sidebar.archived_count", count = archived) }.to_string();
            list = list.child(toggle("toggle-archived", label, |this| this.show_archived = !this.show_archived));
        }
        v_flex()
            .size_full()
            .px_2()
            .track_focus(&self.focus)
            .key_context("Sidebar")
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| this.open_selected(false, cx)))
            .on_action(cx.listener(|this, _: &OpenSelectedInLane, _, cx| this.open_selected(true, cx)))
            .child(header)
            .children(chips)
            .children(self.render_callout(cx))
            .children(self.render_selection_bar(cx))
            .child(list)
    }
}

/// Moves each child's row right under its parent's, when the parent is listed; a group left empty by the move goes.
fn nest(groups: &mut Vec<Group>) {
    let listed: HashSet<String> = groups.iter().flat_map(|group| group.rows.iter().map(|(meta, _)| meta.id.clone())).collect();
    let mut children: HashMap<String, Vec<(SessionMeta, Status)>> = HashMap::new();
    groups.retain_mut(|group| {
        let had_rows = !group.rows.is_empty();
        group.rows.retain(|(meta, status)| {
            let child = listed.contains(&meta.parent);
            if child {
                children.entry(meta.parent.clone()).or_default().push((meta.clone(), *status));
            }
            !child
        });
        !had_rows || !group.rows.is_empty()
    });
    for group in groups.iter_mut() {
        for (meta, status) in std::mem::take(&mut group.rows) {
            let nested = children.remove(&meta.id);
            group.rows.push((meta, status));
            group.rows.extend(nested.into_iter().flatten());
        }
    }
}

/// The actions on several picked sessions at once, from the selection bar or a picked row's menu.
fn selection_menu(menu: PopupMenu, sidebar: WeakEntity<Sidebar>, ids: Vec<String>, archived: bool) -> PopupMenu {
    let item = |label: &'static str, icon: Icon, run: fn(&mut Sidebar, &[String], &'static str, &mut Window, &mut Context<Sidebar>)| {
        let (sidebar, ids) = (sidebar.clone(), ids.clone());
        PopupMenuItem::new(label).icon(icon).on_click(move |_, window, cx| {
            let _ = sidebar.update(cx, |this, cx| run(this, &ids, label, window, cx));
        })
    };
    menu.item(item("Pin", AppIcon::Pin.into(), |this, ids, label, window, cx| this.file(ids, Some(Section::Pinned), false, label, window, cx)))
        .item(item("Move to Active", IconName::Inbox.into(), |this, ids, label, window, cx| this.file(ids, Some(Section::Active), false, label, window, cx)))
        .item(item("Settle", IconName::CircleCheck.into(), |this, ids, label, window, cx| this.file(ids, Some(Section::Settled), false, label, window, cx)))
        .item(item("Snooze", AppIcon::Clock.into(), |this, ids, label, window, cx| this.file(ids, Some(Section::Snoozed), false, label, window, cx)))
        .separator()
        .item(item("Mark read", IconName::Eye.into(), |this, ids, _, _, cx| this.set_unread(ids, false, cx)))
        .item(item("Mark unread", IconName::EyeOff.into(), |this, ids, _, _, cx| this.set_unread(ids, true, cx)))
        .separator()
        .item(if archived {
            item("Unarchive", AppIcon::ArchiveRestore.into(), |this, ids, label, window, cx| this.file(ids, None, false, label, window, cx))
        } else {
            item("Archive", AppIcon::Archive.into(), |this, ids, label, window, cx| this.file(ids, None, true, label, window, cx))
        })
}

/// Rows grouped by project directory, with a group for each added project that has no session: pinned projects
/// first, then the one with the newest session.
fn projects(rows: Vec<(SessionMeta, Status)>, added: &[String], settings: &Settings) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    // Newest first already, so each project lands where its latest session is.
    for row in rows {
        match groups.iter_mut().find(|group| group.title == row.0.project()) {
            Some(group) => group.rows.push(row),
            None => {
                let project = row.0.project().to_string();
                let kind = Kind::Project { pinned: settings.pinned_projects.contains(&project), hidden: settings.hidden_projects.contains(&project) };
                groups.push(Group { title: project, kind, rows: vec![row] })
            }
        }
    }
    for path in added {
        if !groups.iter().any(|group| group.title == *path) {
            let kind = Kind::Project { pinned: settings.pinned_projects.contains(path), hidden: settings.hidden_projects.contains(path) };
            groups.push(Group { title: path.clone(), kind, rows: Vec::new() });
        }
    }
    for group in &mut groups {
        group.rows.sort_by_key(|(meta, _)| (meta.section != Section::Pinned, place(meta)));
    }
    groups.sort_by_key(|group| !matches!(group.kind, Kind::Project { pinned: true, .. }));
    groups
}

/// The letter a project without a favicon shows; none for the scratch folder, which is "No project" and no folder name.
fn monogram(cwd: &str, root: &Path) -> Option<String> {
    if Path::new(cwd) == crate::workspace::scratch_root(root) {
        return None;
    }
    Some(cwd.rsplit('/').find(|part| !part.is_empty()).and_then(|name| name.chars().next()).unwrap_or('/').to_uppercase().to_string())
}

pub use ade_core::sidebar::in_worktree;

/// A session's hover card around `trigger`: a sidebar row's, and the chat tab title's.
pub fn session_card(sidebar: Entity<Sidebar>, id: impl Into<ElementId>, meta: SessionMeta, trigger: impl IntoElement + 'static) -> HoverCard {
    let (read, open_id, cwd) = (sidebar.downgrade(), meta.id.clone(), meta.cwd.clone());
    HoverCard::new(id)
        .trigger(trigger)
        .on_open_change(move |open, _, cx| {
            if *open {
                let _ = read.update(cx, |this, cx| this.read_card(open_id.clone(), cwd.clone(), cx));
            }
        })
        .content(move |_, _, cx| sidebar.read(cx).render_card(&meta, cx))
}

fn passes(filter: &Filter, meta: &SessionMeta, status: Status) -> bool {
    let status_passes = filter.status.as_ref().is_none_or(|wanted| STATUSES.iter().any(|(label, statuses)| label == wanted && statuses.contains(&status)));
    status_passes && filter.agent.as_ref().is_none_or(|agent| agent == agent_of(meta)) && filter.project.as_ref().is_none_or(|project| project == meta.project())
}

/// A saved view's name: its chips' values.
fn view_name(view: &Filter, root: &Path) -> String {
    let project = view.project.as_ref().map(|project| crate::ui::projects::label_of(project, root));
    let parts: Vec<String> = [view.status.clone(), view.agent.clone(), project].into_iter().flatten().collect();
    if parts.is_empty() { "All sessions".into() } else { parts.join(", ") }
}

/// `gh`'s `statusCheckRollup` as "3 passed, 1 failed, 2 running".
pub fn checks(rollup: &serde_json::Value) -> String {
    let (running, passed, failed) = crate::forge::tally(rollup);
    let parts: Vec<String> = [(passed, "passed"), (failed, "failed"), (running, "running")].into_iter().filter(|(count, _)| *count > 0).map(|(count, word)| format!("{count} {word}")).collect();
    if parts.is_empty() { "No checks".into() } else { parts.join(", ") }
}

/// The agent's last reply: the text after the last prompt.
fn last_reply(session: &Session) -> String {
    let prompt = session.records.iter().rposition(|record| matches!(record.event, Event::User { .. })).map_or(0, |at| at + 1);
    let mut reply = String::new();
    // The card shows four lines; a reply of megabytes would be laid out whole.
    for record in &session.records[prompt..] {
        if let Event::AgentText { text } = &record.event {
            reply.push_str(text);
        }
        if reply.len() > 600 {
            break;
        }
    }
    reply.trim().to_string()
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

/// The name of the session's agent program.
pub fn agent_of(meta: &SessionMeta) -> &str {
    crate::agents::name(&meta.command)
}

/// One glyph per status: a spinner while working, amber needs you, green done and unread, red failed, gray otherwise.
pub fn glyph(status: Status, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let dot = |color: Hsla| div().size_2().rounded_full().bg(color);
    let ring = |color: Hsla| div().size_2().rounded_full().border_1().border_color(color);
    let glyph = match status {
        Status::Working => Spinner::new().into_any_element(),
        Status::Starting => ring(theme.foreground).into_any_element(),
        Status::NeedsYou => dot(theme.warning).into_any_element(),
        Status::Done => dot(theme.success).into_any_element(),
        Status::Failed => dot(theme.danger).into_any_element(),
        Status::Waiting => Icon::new(IconName::Bell).size_4().text_color(theme.muted_foreground).into_any_element(),
        Status::Idle => ring(theme.muted_foreground).into_any_element(),
        Status::Asleep => Icon::new(IconName::Moon).size_4().text_color(theme.muted_foreground).into_any_element(),
    };
    div().flex_none().size_4().flex().items_center().justify_center().child(glyph).into_any_element()
}

fn status_word(status: Status) -> std::borrow::Cow<'static, str> {
    match status {
        Status::Working => t!("status.working"),
        Status::Starting => t!("status.starting"),
        Status::NeedsYou => t!("status.needs_you"),
        Status::Done => t!("status.done"),
        Status::Failed => t!("status.failed"),
        Status::Waiting => t!("status.waiting"),
        Status::Idle => t!("status.idle"),
        Status::Asleep => t!("status.asleep"),
    }
}

/// A section's heading in the locale; its English title stays the group's key.
pub(crate) fn group_name(title: &str) -> String {
    match title {
        "Drafts" => t!("sidebar.group.drafts"),
        "Pinned" => t!("sidebar.group.pinned"),
        "Working" => t!("sidebar.group.working"),
        "Active" => t!("sidebar.group.active"),
        "Settled" => t!("sidebar.group.settled"),
        "Snoozed" => t!("sidebar.group.snoozed"),
        "Archived" => t!("sidebar.group.archived"),
        other => other.to_string().into(),
    }
    .to_string()
}

/// `now`, `5m`, `3h`, `2d`.
pub fn ago(at: u64) -> String {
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
    use crate::session::{Session, Status};
    use crate::store::{Filter, Section, SessionMeta, Store};

    #[gpui_kit::test]
    fn agent_status_from_a_sessions_worktree_shows_on_its_row(cx: &mut gpui_kit::TestAppContext) {
        // A real hook broadcasts to every sidebar in the process. GPUI test schedulers
        // reject a wake from another test's thread, so give this publisher its own process.
        const CHILD: &str = "ADE_SIDEBAR_STATUS_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "ui::sidebar::tests::agent_status_from_a_sessions_worktree_shows_on_its_row"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
            return;
        }

        let root = std::env::temp_dir().join(format!("ade-sidebar-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = SessionMeta { id: "s".into(), cwd: "/repo/.worktrees/status-test".into(), title: "S".into(), ..SessionMeta::default() };
        store.borrow_mut().save_session(meta.clone()).unwrap();
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        assert_eq!(cx.update(|cx| sidebar.read(cx).state_line(&meta, Status::Idle)), "Idle");
        // The line `agent status hi` sends from a folder inside the worktree.
        crate::terminal::read_hooks(std::io::Cursor::new(b"{\"cwd\":\"/repo/.worktrees/status-test/src\",\"status\":\"hi\"}\n".to_vec()));
        assert_eq!(cx.update(|cx| sidebar.read(cx).state_line(&meta, Status::Idle)), "hi");
    }

    #[gpui_kit::test]
    fn a_child_is_listed_under_its_parent_and_folds_away(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, updated, parent) in [("parent", 1, ""), ("other", 2, ""), ("child", 3, "parent")] {
            let meta = SessionMeta { id: id.into(), cwd: "/p".into(), updated, title: id.into(), parent: parent.into(), ..SessionMeta::default() };
            store.borrow_mut().save_session(meta).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        assert_eq!(cx.update(|cx| sidebar.read(cx).order()), ["other", "parent", "child"]);
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| {
                let sidebar = sidebar.read(cx);
                sidebar.groups().into_iter().flat_map(|group| sidebar.unfolded(group.rows)).map(|(meta, _, nested)| (meta.id, nested)).collect::<Vec<_>>()
            })
        };
        assert_eq!(shown(cx), [("other".to_string(), false), ("parent".to_string(), false), ("child".to_string(), true)]);
        sidebar.update(cx, |sidebar, _| sidebar.folded.insert("parent".into()));
        assert_eq!(shown(cx), [("other".to_string(), false), ("parent".to_string(), false)]);
    }

    #[gpui_kit::test]
    fn a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-crew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, updated, parent, failed) in [("captain", 1, "", false), ("quiet", 2, "captain", false), ("broken", 3, "captain", true)] {
            let meta = SessionMeta { id: id.into(), cwd: "/p".into(), updated, title: id.into(), parent: parent.into(), coordinator: id == "captain", failed, ..SessionMeta::default() };
            store.borrow_mut().save_session(meta).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| {
                let sidebar = sidebar.read(cx);
                sidebar.groups().into_iter().flat_map(|group| sidebar.unfolded(group.rows)).map(|(meta, ..)| meta.id).collect::<Vec<_>>()
            })
        };
        assert_eq!(shown(cx), ["captain", "broken"]);
        sidebar.update(cx, |sidebar, _| sidebar.crew_shown.insert("captain".into()));
        assert_eq!(shown(cx), ["captain", "broken", "quiet"]);
    }

    #[gpui_kit::test]
    fn a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, cwd, updated, title, draft) in [("a", "/p", 1, "A", ""), ("b", "/p", 2, "B", ""), ("c", "/p", 3, "C", ""), ("d", "/q", 4, "D", ""), ("e", "/p", 5, "", "half")] {
            let meta = SessionMeta { id: id.into(), cwd: cwd.into(), updated, title: title.into(), draft: draft.into(), ..SessionMeta::default() };
            store.borrow_mut().save_session(meta).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar { by_project: true, ..Sidebar::new(store.clone(), String::new(), cx) });
        let order = |cx: &mut gpui_kit::TestAppContext| cx.update(|cx| sidebar.read(cx).order());
        assert_eq!(order(cx), ["e", "d", "c", "b", "a"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("a", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("d", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"], "a drop into another project does nothing");
        sidebar.update(cx, |sidebar, cx| sidebar.change_settings(|settings| settings.hidden_projects.push("/q".into()), cx));
        assert_eq!(order(cx), ["e", "a", "c", "b"]);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_hover_card_shows_the_pull_request_the_configured_gh_reports(cx: &mut gpui_kit::TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        cx.executor().allow_parking();
        let repo = crate::workspace::test_support::repo("sidebar-card-gh");
        let gh = repo.parent().unwrap().join("gh");
        std::fs::write(&gh, "#!/bin/sh\necho '{\"number\": 7, \"url\": \"https://example.com/7\", \"statusCheckRollup\": [{\"conclusion\": \"SUCCESS\"}], \"closingIssuesReferences\": [{\"number\": 3, \"url\": \"https://example.com/i3\"}]}'\n").unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let store = Rc::new(RefCell::new(Store::open(&repo.parent().unwrap().join("app")).unwrap()));
        let sidebar = cx.new(|cx| Sidebar { gh: gh.to_string_lossy().into_owned(), ..Sidebar::new(store, String::new(), cx) });
        sidebar.update(cx, |sidebar, cx| sidebar.read_card("s".into(), repo.to_string_lossy().into_owned(), cx));
        crate::workspace::test_support::wait_for("the card", || {
            cx.run_until_parked();
            sidebar.read_with(cx, |sidebar, _| sidebar.cards.contains_key("s"))
        });
        let card = sidebar.read_with(cx, |sidebar, _| sidebar.cards["s"].clone());
        assert_eq!((card.branch.as_deref(), card.pr), (Some("main"), Some((7, "1 passed".to_string()))));
        let pr = crate::workspace::pull_request(&repo, &gh.to_string_lossy()).unwrap();
        assert_eq!(pr.issues, [(3, "https://example.com/i3".to_string())]);
    }

    #[gpui_kit::test]
    fn an_untitled_session_is_named_in_the_callout_as_in_its_row(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-callout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/p", Vec::new());
        let session = cx.new(|cx| Session::open(store.clone(), meta.clone(), cx).unwrap());
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        sidebar.update(cx, |sidebar, cx| sidebar.track(&session, cx));
        assert_eq!(sidebar.read_with(cx, |sidebar, _| sidebar.shown[&meta.id].1.clone()), "New session");
    }

    #[gpui_kit::test]
    fn a_session_whose_folder_was_gone_at_start_shows_in_the_callout_unopened(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let here = root.to_string_lossy().into_owned();
        for (id, cwd, archived) in [("gone", "/ade-sidebar-missing/gone", false), ("here", here.as_str(), false), ("old", "/ade-sidebar-missing/old", true)] {
            store.borrow_mut().save_session(SessionMeta { id: id.into(), cwd: cwd.into(), title: id.to_uppercase(), archived, ..SessionMeta::default() }).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        let notices = sidebar.read_with(cx, |sidebar, _| sidebar.callout_notices());
        assert_eq!(notices, [("gone".to_string(), "GONE: Folder /ade-sidebar-missing/gone is missing".to_string())]);
    }

    #[gpui_kit::test]
    fn three_picked_sessions_archive_with_one_action_and_one_undo_restores_all_three(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-sidebar-bulk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, updated, section) in [("a", 4, Section::Pinned), ("b", 3, Section::Settled), ("c", 2, Section::Active), ("d", 1, Section::Active)] {
            store.borrow_mut().save_session(SessionMeta { id: id.into(), cwd: "/p".into(), title: id.into(), updated, section, ..SessionMeta::default() }).unwrap();
        }
        let window = cx.open_window(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(700.)), |window, cx| {
            let sidebar = cx.new(|cx| Sidebar { by_project: true, ..Sidebar::new(store.clone(), String::new(), cx) });
            gpui_kit::base::Root::new(sidebar, window, cx)
        });
        let state = |cx: &mut gpui_kit::TestAppContext| cx.update(|_| store.borrow().sessions().into_iter().map(|meta| (meta.id, meta.section, meta.archived)).collect::<Vec<_>>());
        let before = state(cx);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers("session-a", gpui_kit::Modifiers::command(), cx);
            window.click_with_modifiers("session-c", gpui_kit::Modifiers::shift(), cx);
            window.click("archive-selected", cx);
        })
        .unwrap();
        let archived: Vec<_> = state(cx).into_iter().filter(|(_, _, archived)| *archived).map(|(id, section, _)| (id, section)).collect();
        assert_eq!(archived, [("a".to_string(), Section::Pinned), ("b".to_string(), Section::Settled), ("c".to_string(), Section::Active)]);
        // The toast slides in; its button takes clicks once it has.
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("undo", cx);
        })
        .unwrap();
        assert_eq!(state(cx), before);
    }

    #[gpui_kit::test]
    fn the_chips_filter_the_list_by_status_agent_and_project(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-filter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let codex = vec!["/opt/bin/codex".to_string(), "app-server".into()];
        for (id, cwd, updated, command, unread) in [("a", "/p", 1, codex.clone(), true), ("b", "/p", 2, Vec::new(), false), ("c", "/q", 3, codex, false)] {
            store.borrow_mut().save_session(SessionMeta { id: id.into(), cwd: cwd.into(), updated, title: id.into(), command, unread, ..SessionMeta::default() }).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar { by_project: true, ..Sidebar::new(store.clone(), String::new(), cx) });
        let filtered = |filter: Filter, cx: &mut gpui_kit::TestAppContext| {
            sidebar.update(cx, |sidebar, _| sidebar.filter = filter);
            cx.update(|cx| sidebar.read(cx).order())
        };
        assert_eq!(filtered(Filter { agent: Some("codex".into()), ..Filter::default() }, cx), ["c", "a"]);
        assert_eq!(filtered(Filter { agent: Some("codex".into()), project: Some("/p".into()), ..Filter::default() }, cx), ["a"]);
        assert_eq!(filtered(Filter { status: Some("Done".into()), ..Filter::default() }, cx), ["a"]);
        assert_eq!(filtered(Filter { status: Some("Idle".into()), ..Filter::default() }, cx), ["c", "b"]);
        assert_eq!(filtered(Filter::default(), cx), ["c", "b", "a"]);
        assert_eq!(super::view_name(&Filter { status: Some("Done".into()), agent: Some("codex".into()), project: Some("/p".into()) }, &root), "Done, codex, p");
    }

    #[test]
    fn checks_count_check_runs_by_conclusion_and_statuses_by_state() {
        let rollup = serde_json::json!([
            {"status": "COMPLETED", "conclusion": "SUCCESS"},
            {"status": "COMPLETED", "conclusion": "FAILURE"},
            {"status": "IN_PROGRESS", "conclusion": ""},
            {"state": "SUCCESS"},
        ]);
        assert_eq!(super::checks(&rollup), "2 passed, 1 failed, 1 running");
        assert_eq!(super::checks(&serde_json::Value::Null), "No checks");
    }

    #[test]
    fn the_no_project_group_shows_no_letter() {
        let root = std::path::Path::new("/home/me/.agents/app");
        let scratch = crate::workspace::scratch_root(root);
        assert_eq!(super::monogram(&scratch.to_string_lossy(), root), None);
        assert_eq!(super::monogram("/code/agent", root).as_deref(), Some("A"));
    }
}
