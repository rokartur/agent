//! The sidebar: every session in the index, grouped by project or sorted by attention into sections, with one status
//! glyph each. It repaints when a session's status, title, section or current tool changes, not on every streamed chunk.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::session::{Session, Status};
use crate::store::{Section, SessionMeta, Settings, Store, now_ms};
use crate::ui::arc::{self, Variant};

actions!(sidebar, [SelectPrevious, SelectNext, OpenSelected]);

pub enum SidebarEvent {
    Open(String),
    /// A new session in this directory.
    New(String),
    /// A new scratch session, in a folder of its own outside any project.
    NewScratch,
    /// Show the projects page.
    Projects,
    Delete(String),
    /// Delete on a session in an ADE worktree: Discard it first, then delete the session.
    DiscardAndDelete(String),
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
    pub fn new(store: Rc<RefCell<Store>>, current: String, cx: &mut Context<Sidebar>) -> Sidebar {
        let missing_at_start = store.borrow().sessions().into_iter().filter(|meta| !meta.archived && !Path::new(&meta.cwd).is_dir()).map(|meta| meta.id).collect();
        Sidebar {
            store,
            open: HashMap::new(),
            shown: HashMap::new(),
            current,
            by_project: true,
            welcome: false,
            show_archived: false,
            show_hidden: false,
            picked: Vec::new(),
            folded: HashSet::new(),
            favicons: HashMap::new(),
            missing_at_start,
            focus: cx.focus_handle(),
            selected: None,
            reveal: false,
            scroll: ScrollHandle::new(),
            _observations: Vec::new(),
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
            let row = (session.status(), title(&session.meta), session.doing(), session.setup_notice());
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
        let shown: Vec<String> = self.groups().into_iter().filter(|group| !self.folded.contains(&group.title)).flat_map(|group| group.rows).map(|(meta, _)| meta.id).collect();
        let Some(last) = shown.len().checked_sub(1) else { return };
        let at = shown.iter().position(|id| id == self.selected()).map_or(0, |at| at.saturating_add_signed(step).min(last));
        self.selected = Some(shown[at].clone());
        self.reveal = true;
        cx.notify();
    }

    fn open_selected(&mut self, cx: &mut Context<Sidebar>) {
        let id = self.selected().to_string();
        self.selected = None;
        cx.emit(SidebarEvent::Open(id));
    }

    #[cfg(test)]
    pub fn project_titles(&self) -> Vec<String> {
        self.groups().into_iter().filter(|group| matches!(group.kind, Kind::Project { .. })).map(|group| group.title).collect()
    }

    /// Titled groups of rows: drafts, then projects with their sessions or the sections sorted by attention, then the
    /// hidden projects and the archive when they are shown.
    fn groups(&self) -> Vec<Group> {
        let settings = self.store.borrow().settings(None);
        let (added, added_hidden): (Vec<String>, Vec<String>) = self.store.borrow().projects().into_iter().map(|project| project.path).partition(|path| !settings.hidden_projects.contains(path));
        let (mut rows, mut drafts, mut hidden, mut archived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for meta in self.store.borrow().sessions() {
            let status = self.status(&meta);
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
            arc::button("undo", Variant::Secondary, "Undo").on_click(move |_, window, cx| {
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

    /// A plain click opens the session and drops the selection. cmd-click picks or unpicks a row, shift-click picks the
    /// rows from the last one picked; the shown session is where a selection starts, as in Finder.
    fn click_row(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<Sidebar>) {
        if !modifiers.platform && !modifiers.shift {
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
            .child(arc::button("archive-selected", Variant::Ghost, label).on_click(cx.listener(move |this, _, window, cx| this.file(&ids, None, !archived, label, window, cx))))
            .child(
                arc::icon_button("selection-actions", Variant::Ghost, IconName::Ellipsis, "More actions")
                    .dropdown_menu(move |menu, _, _| selection_menu(menu, sidebar.clone(), menu_ids.clone(), archived)),
            )
            .child(arc::icon_button("clear-selection", Variant::Ghost, IconName::Close, "Clear selection").on_click(cx.listener(|this, _, _, cx| {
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

    fn render_row(&self, meta: SessionMeta, status: Status, kind: &Kind, selected: bool, cx: &mut Context<Sidebar>) -> AnyElement {
        let theme = cx.theme();
        let current = meta.id == self.current;
        let picked = self.picked.contains(&meta.id);
        let selection = (picked && self.picked.len() > 1).then(|| self.picked.clone());
        let id = meta.id.clone();
        let sidebar = cx.entity().downgrade();
        let menu_meta = meta.clone();
        let doing = self.shown.get(&meta.id).filter(|_| self.open.contains_key(&meta.id)).and_then(|(_, _, doing, _)| doing.clone());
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
        let title_line = div().min_w_0().truncate().when(status == Status::Done, |this| this.font_medium()).child(title(&meta));
        h_flex()
            .id(SharedString::from(format!("session-{}", meta.id)))
            .test_support()
            .gap_2()
            .px_2()
            .min_h_7()
            .when(doing.is_some(), |this| this.py_1())
            .rounded(theme.radius)
            .border_1()
            .border_color(if selected { theme.ring } else { transparent_black() })
            .text_sm()
            .cursor_pointer()
            .when(current || picked, |this| this.bg(theme.sidebar_accent))
            .when(!current && !picked, |this| this.hover(|this| this.bg(theme.sidebar_accent.opacity(0.5))))
            .child(glyph(status, cx))
            .child(v_flex().flex_1().min_w_0().child(title_line).children(doing.map(|doing| div().min_w_0().truncate().text_xs().text_color(theme.muted_foreground).child(doing))))
            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(ago(meta.updated)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.click_row(&id, event.modifiers(), cx)))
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
                let item = |label: &'static str, section: Section, archived: bool| {
                    let (sidebar, ids) = (sidebar.clone(), vec![meta.id.clone()]);
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.file(&ids, Some(section), archived, label, window, cx));
                    })
                };
                let unread = {
                    let (sidebar, id) = (sidebar.clone(), meta.id.clone());
                    PopupMenuItem::new("Mark unread").on_click(move |_, _, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.change(&id, |meta| meta.unread = true, cx));
                    })
                };
                let scratch = (meta.project == crate::workspace::scratch_root(&root).to_string_lossy()).then(|| {
                    let (sidebar, meta) = (sidebar.clone(), meta.clone());
                    PopupMenuItem::new("Turn into project").on_click(move |_, _, cx| {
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
                        PopupMenuItem::new(format!("Move to {}", crate::ui::projects::name_of(&project))).on_click(move |_, _, cx| {
                            let _ = sidebar.update(cx, |this, cx| this.move_to_project(&id, &project, cx));
                        })
                    })
                    .collect();
                let regenerate = regenerate.clone().map(|session| PopupMenuItem::new("Regenerate title").on_click(move |_, _, cx| session.update(cx, |session, cx| session.regenerate_title(cx))));
                let delete = {
                    let (sidebar, meta) = (sidebar.clone(), meta.clone());
                    PopupMenuItem::new("Delete").on_click(move |_, window, cx| {
                        let _ = sidebar.update(cx, |this, cx| this.delete(&meta, window, cx));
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
                    .when_some(scratch, |menu, item| menu.item(item))
                    .when(!moves.is_empty(), |menu| moves.into_iter().fold(menu.separator(), |menu, item| menu.item(item)))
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
        let name = self.store.borrow().project(&cwd).map(|project| project.name).filter(|name| !name.is_empty()).unwrap_or_else(|| crate::ui::projects::label_of(&cwd, &self.store.borrow().root));
        let sidebar = cx.entity().downgrade();
        let (fold, new_in) = (cwd.clone(), cwd.clone());
        heading
            .cursor_pointer()
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(folded, |this| this.child(Icon::new(IconName::ChevronRight).size_4()))
            .child(arc::icon_button(SharedString::from(format!("new-in-{cwd}")), Variant::Ghost, IconName::Plus, "New session in this project").on_click(cx.listener(move |_, _, _, cx| {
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
        let scratch =
            arc::icon_button("new-scratch", Variant::Ghost, IconName::FileText, "New scratch session, outside any project").on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::NewScratch)));
        let projects = arc::icon_button("projects", Variant::Ghost, IconName::LayoutDashboard, "Projects").on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::Projects)));
        let sort = arc::icon_button(
            "sort",
            Variant::Ghost,
            if self.by_project { IconName::Folder } else { IconName::Inbox },
            if self.by_project { "Grouped by project; sort by attention" } else { "Sorted by attention; group by project" },
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.by_project = !this.by_project;
            cx.notify();
        }));
        let header = h_flex().px_2().py_1().text_xs().font_medium().text_color(theme.muted_foreground).child(div().flex_1().child("Sessions")).child(projects).child(scratch).child(sort);
        let mut list = v_flex().id("sessions").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).gap_0p5();
        // Children before the selected row, so a key that moves the selection scrolls it into view.
        let mut child = 0;
        let groups = self.groups();
        if groups.is_empty() && !self.welcome {
            list = list.child(arc::EmptyState::new("start-hint", IconName::Inbox, "No sessions yet").description("Start one with \u{2318}N."));
            child += 1;
        }
        for group in groups {
            list = list.child(self.render_heading(&group, cx));
            child += 1;
            if self.folded.contains(&group.title) {
                continue;
            }
            for (meta, status) in group.rows {
                let selected = focused && meta.id == self.selected();
                if selected && std::mem::take(&mut self.reveal) {
                    self.scroll.scroll_to_item(child);
                }
                list = list.child(self.render_row(meta, status, &group.kind, selected, cx));
                child += 1;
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
        v_flex()
            .size_full()
            .px_2()
            .track_focus(&self.focus)
            .key_context("Sidebar")
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| this.open_selected(cx)))
            .child(header)
            .children(self.render_callout(cx))
            .children(self.render_selection_bar(cx))
            .child(list)
    }
}

/// The actions on several picked sessions at once, from the selection bar or a picked row's menu.
fn selection_menu(menu: PopupMenu, sidebar: WeakEntity<Sidebar>, ids: Vec<String>, archived: bool) -> PopupMenu {
    let item = |label: &'static str, run: fn(&mut Sidebar, &[String], &'static str, &mut Window, &mut Context<Sidebar>)| {
        let (sidebar, ids) = (sidebar.clone(), ids.clone());
        PopupMenuItem::new(label).on_click(move |_, window, cx| {
            let _ = sidebar.update(cx, |this, cx| run(this, &ids, label, window, cx));
        })
    };
    menu.item(item("Pin", |this, ids, label, window, cx| this.file(ids, Some(Section::Pinned), false, label, window, cx)))
        .item(item("Move to Active", |this, ids, label, window, cx| this.file(ids, Some(Section::Active), false, label, window, cx)))
        .item(item("Settle", |this, ids, label, window, cx| this.file(ids, Some(Section::Settled), false, label, window, cx)))
        .item(item("Snooze", |this, ids, label, window, cx| this.file(ids, Some(Section::Snoozed), false, label, window, cx)))
        .separator()
        .item(item("Mark read", |this, ids, _, _, cx| this.set_unread(ids, false, cx)))
        .item(item("Mark unread", |this, ids, _, _, cx| this.set_unread(ids, true, cx)))
        .separator()
        .item(if archived {
            item("Unarchive", |this, ids, label, window, cx| this.file(ids, None, false, label, window, cx))
        } else {
            item("Archive", |this, ids, label, window, cx| this.file(ids, None, true, label, window, cx))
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

/// A session in a worktree, not in its project's own folder; a scratch session's folder is no worktree.
pub fn in_worktree(meta: &SessionMeta, root: &Path) -> bool {
    meta.cwd != meta.project() && meta.project() != crate::workspace::scratch_root(root).to_string_lossy()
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
    meta.command.first().map_or("agent", |program| program.rsplit('/').next().unwrap_or(program))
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
        Status::Idle => ring(theme.muted_foreground).into_any_element(),
        Status::Asleep => Icon::new(IconName::Moon).size_4().text_color(theme.muted_foreground).into_any_element(),
    };
    div().flex_none().size_4().flex().items_center().justify_center().child(glyph).into_any_element()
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
    use crate::session::Session;
    use crate::store::{Section, SessionMeta, Store};

    #[gpui_kit::test]
    fn a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list(cx: &mut gpui_kit::TestAppContext) {
        let root = std::env::temp_dir().join(format!("ade-sidebar-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        for (id, cwd, updated, title, draft) in [("a", "/p", 1, "A", ""), ("b", "/p", 2, "B", ""), ("c", "/p", 3, "C", ""), ("d", "/q", 4, "D", ""), ("e", "/p", 5, "", "half")] {
            let meta = SessionMeta { id: id.into(), cwd: cwd.into(), updated, title: title.into(), draft: draft.into(), ..SessionMeta::default() };
            store.borrow_mut().save_session(meta).unwrap();
        }
        let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
        let order = |cx: &mut gpui_kit::TestAppContext| cx.update(|cx| sidebar.read(cx).order());
        assert_eq!(order(cx), ["e", "d", "c", "b", "a"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("a", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"]);
        sidebar.update(cx, |sidebar, cx| sidebar.drop_on("d", "c", None, cx));
        assert_eq!(order(cx), ["e", "d", "a", "c", "b"], "a drop into another project does nothing");
        sidebar.update(cx, |sidebar, cx| sidebar.change_settings(|settings| settings.hidden_projects.push("/q".into()), cx));
        assert_eq!(order(cx), ["e", "a", "c", "b"]);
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
            let sidebar = cx.new(|cx| Sidebar::new(store.clone(), String::new(), cx));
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

    #[test]
    fn the_no_project_group_shows_no_letter() {
        let root = std::path::Path::new("/home/me/.agents/app");
        let scratch = crate::workspace::scratch_root(root);
        assert_eq!(super::monogram(&scratch.to_string_lossy(), root), None);
        assert_eq!(super::monogram("/code/agent", root).as_deref(), Some("A"));
    }
}
