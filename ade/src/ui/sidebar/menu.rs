//! The menus of the sidebar on the window: `menus.rs` says what is in them, `actions.rs` does it (`sidebar-menu.tsx`).

use std::cell::Cell;
use std::rc::Rc;

use ade_core::bots::BotState;
use ade_host::{ipc, sidebar as host_sidebar};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Div, Pixels, Point, SharedString, WeakEntity, Window, div, point, px, size};

use super::menus::{self, About, Act, Node};
use super::model::{GroupItem, Shelf, Thread, runs, section_of};
use super::{Rename, Sidebar};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, page};
use crate::ui::icons::icon;
use crate::ui::kit::context_menu;
use crate::ui::kit::menu::{Item, Items};
use crate::ui::{data, keys, projects};

/// Where a menu opens.
#[derive(Clone, Copy)]
pub enum Place {
    /// At the pointer.
    At(Point<Pixels>),
    /// Under a thing, for the keyboard, shifted up as far as its last entry needs.
    Under(Bounds<Pixels>),
}

/// The entries that show only once the host said yes. Their questions are asked as the menu opens.
#[derive(Clone, Default)]
struct Allowed {
    unread: Rc<Cell<bool>>,
    beside: Rc<Cell<bool>>,
}

impl Allowed {
    fn ask(cx: &mut App, yes: &Rc<Cell<bool>>, answer: gpui_kit::Task<bool>) {
        let yes = yes.clone();
        cx.spawn(async move |cx| {
            if answer.await {
                yes.set(true);
                // The open menu asks for its entries in every frame.
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }

    fn shows(&self, node: &Node) -> bool {
        match node.act {
            Act::MarkUnread => self.unread.get(),
            Act::NewOnBranch => self.beside.get(),
            _ => true,
        }
    }
}

/// How wide a row's menu is (`.sb-row-menu`).
const ROW: f32 = 227.;
/// It keeps this far from the window's edges.
pub const PADDING: f32 = 4.;

/// An entry without its words.
fn row(label: &SharedString) -> Item {
    Item::new(label.clone()).min_h(page::px(28.)).px(page::px(8.)).rounded(page::px(4.))
}

/// A long one ends in an ellipsis.
fn words(label: SharedString) -> Div {
    div().min_w_0().truncate().child(label)
}

/// An entry of a menu dressed as a row's.
pub fn entry(label: impl Into<SharedString>) -> Item {
    let label = label.into();
    row(&label).child(words(label))
}

fn dressed(items: Items, width: f32) -> Items {
    items.w(page::px(width)).min_w(page::px(width)).rounded(page::px(8.))
}

/// A menu dressed as a row's.
pub fn as_row(items: Items) -> Items {
    dressed(items, ROW)
}

type Run = Rc<dyn Fn(&mut Sidebar, &Act, &mut Window, &mut Context<Sidebar>)>;

/// Draws `nodes`: a line before a group, a submenu for children, the keys or the time at the end.
fn fill(mut items: Items, nodes: &[Node], glyphs: bool, allowed: &Allowed, this: &WeakEntity<Sidebar>, run: &Run, cx: &mut App) -> Items {
    let muted = look(cx).text_muted;
    for node in nodes.iter().filter(|node| allowed.shows(node)) {
        if node.separated {
            items = items.separator();
        }
        let label = tr(&node.label, cx);
        let mut item = row(&label).disabled(node.disabled);
        if let Some(glyph) = node.glyph().filter(|_| glyphs) {
            item = item.child(icon(glyph, 16.).flex_none().when(!node.danger, |icon| icon.text_color(muted)));
        } else if let Some(checked) = node.checked {
            item = item
                .child(div().flex().flex_none().justify_center().w(px(14.)).data("class", "sb-menu-check").children(checked.then(|| div().data("class", "sb-menu-tick").child(icon("check", 14.)))));
        }
        item = item.child(words(label));
        if node.danger {
            item = item.danger();
        }
        if node.children.is_empty() {
            if let Some(detail) = &node.detail {
                item = item.shortcut(detail.clone());
            }
            let (this, run, act) = (this.clone(), run.clone(), node.act.clone());
            items = items.item(item.on_select(move |window, cx| {
                let _ = this.update(cx, |sidebar, cx| run(sidebar, &act, window, cx));
            }));
        } else {
            let (this, run, allowed, children) = (this.clone(), run.clone(), allowed.clone(), node.children.clone());
            items = items.submenu(item, move |items, _, cx| fill(items.min_w(px(192.)).max_w(px(320.)), &children, false, &allowed, &this, &run, cx));
        }
    }
    items
}

impl Sidebar {
    fn open_nodes(&mut self, nodes: Vec<Node>, title: bool, allowed: Allowed, place: Place, run: Run, window: &mut Window, cx: &mut Context<Self>) {
        let at = match place {
            Place::At(at) => at,
            // Its panel has 4 px of padding and a border of 1, its items 28 px, its lines 9.
            Place::Under(thing) => {
                let height = nodes.iter().fold(10., |height, node| height + 28. + if node.separated { 9. } else { 0. });
                point(thing.left(), thing.bottom().min(window.viewport_size().height - page::px(height + PADDING)).max(page::px(PADDING)))
            }
        };
        let this = cx.weak_entity();
        let (width, padding) = if title { (251., 12.) } else { (ROW, PADDING) };
        let content = move |items: Items, _: &mut Window, cx: &mut App| fill(dressed(items, width), &nodes, title, &allowed, &this, &run, cx);
        // The view that asks is being updated, and the menu reads it as it opens.
        window.defer(cx, move |window, cx| context_menu::open_menu(at, padding, content, window, cx));
    }

    fn branch_menu_asks(&self, allowed: &Allowed, id: &str, nodes: &[Node], cx: &mut Context<Self>) {
        let has = |act: &Act| nodes.iter().any(|node| node.act == *act);
        if has(&Act::MarkUnread) {
            let of = id.to_string();
            let answer = host::blocking(move |app| host_sidebar::can_mark_unread(app.state(), app.state(), of), cx);
            Allowed::ask(cx, &allowed.unread, answer);
        }
        if has(&Act::NewOnBranch) {
            let (of, branch) = (id.to_string(), self.branch_of(id, cx).unwrap_or_default());
            let answer = host::call(move |app| ipc::can_start_session_on_branch(app, of, branch), cx);
            Allowed::ask(cx, &allowed.beside, answer);
        }
    }

    /// The shelf a thread is listed in, or would be.
    fn shelf_of(&self, thread: &Thread) -> Shelf {
        let row = self.facts.items.iter().filter_map(|item| item.row()).find(|row| row.thread.id() == thread.id());
        row.map_or_else(|| section_of(thread, self.now.timestamp().as_millisecond()), |row| row.shelf)
    }

    fn about<'a>(&'a self, thread: &Thread, keys: &'a dyn Fn(&str) -> Option<String>, cx: &App) -> About<'a> {
        let (id, row) = (thread.id(), &thread.row);
        let shelf = self.shelf_of(thread);
        let session = self.session(id, cx);
        let group = thread.kept().and_then(|kept| kept.group.as_ref());
        let shown = self.shown.read(cx);
        let bots = self.bots.as_ref().and_then(|bots| bots.held.data(cx));
        About {
            can_operate: true,
            can_triage: true,
            can_find: true,
            can_pop_out: shown.popped_out.contains_key(id) || crate::ui::workspace::Workspace::thread_windows(cx),
            popped_out: shown.popped_out.contains_key(id),
            can_rename: true,
            groups: self.facts.prefs.groups_enabled.then(|| self.facts.prefs.groups.iter().filter(|each| Some(&each.id) != group).map(|each| (each.id.clone(), each.name.clone())).collect()),
            grouped: group.is_some(),
            branch: self.branch_of(id, cx),
            worktree: row.monogram.is_some() && row.cwd != row.project,
            pinned: row.section == ade_core::store::Section::Pinned,
            settled: shelf == Shelf::Settled,
            snoozed: shelf == Shelf::Snoozed,
            archived: row.archived,
            unread: thread.info.as_ref().map_or(row.status == ade_core::sidebar::Status::Done, |info| info.view.unread),
            auto_settles: !thread.kept().is_some_and(|kept| kept.never_settles),
            can_snooze: true,
            runs: runs(row.status),
            can_force_stop: session.is_some_and(|session| {
                let word = |at: usize| session.command.get(at).map(String::as_str);
                session.remote_host.is_none() && session.remote_cwd.is_none() && word(0) != Some("terminal") && word(1) != Some("serve")
            }),
            never_ran: false,
            can_generate_title: self.can_write_title(thread, cx),
            generating_title: data::regenerating_title(id, cx),
            can_move: !row.archived,
            can_continue_elsewhere: true,
            can_give_to_bot: !row.archived && !thread.draft && bots.is_some_and(|view| view.bots.iter().any(|bot| bot.state == BotState::Active)),
            can_turn_into_project: row.monogram.is_none(),
            can_open_in_lane: true,
            has_project: row.monogram.is_some(),
            confirms_delete: self.facts.prefs.confirm_delete,
            presets: &self.facts.presets,
            keys: Some(keys),
        }
    }

    /// Opens the menu of a row; it acts on every picked thread when the row is one of them.
    pub fn open_row_menu(&mut self, id: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.facts.thread(id).cloned() else { return };
        let ids = self.selection(id);
        let nodes = if thread.draft {
            menus::draft_menu(thread.row.monogram.is_some() && !thread.row.cwd.is_empty(), self.branch_of(id, cx).is_some(), thread.row.monogram.is_some())
        } else {
            let keys = |command: &str| keys::hint(command, cx).map(|keys| keys.to_string());
            let mut about = self.about(&thread, &keys, cx);
            // A thread on another computer has its project's settings there.
            about.has_project &= thread.info.as_ref().is_none_or(|info| info.view.host.is_none());
            about.row_menu()
        };
        let allowed = Allowed::default();
        self.branch_menu_asks(&allowed, id, &nodes, cx);
        let run: Run = Rc::new(move |sidebar, act, window, cx| sidebar.act_on(act, ids.clone(), &thread, window, cx));
        self.open_nodes(nodes, false, allowed, place, run, window, cx);
    }

    /// The presets under a row's Snooze button; a thread that woke can drop its mark there.
    pub fn open_snooze_menu(&mut self, id: &str, button: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.facts.thread(id).cloned() else { return };
        let mut nodes = menus::snoozes(&self.facts.presets);
        if thread.kept().is_some_and(|kept| kept.woke) {
            nodes[0].separated = true;
            nodes.insert(0, menus::dismiss_woke());
        }
        let ids = self.selection(id);
        let run: Run = Rc::new(move |sidebar, act, window, cx| sidebar.act_on(act, ids.clone(), &thread, window, cx));
        self.open_nodes(nodes, false, Allowed::default(), Place::Under(button), run, window, cx);
    }

    pub fn open_title_menu(&mut self, id: &str, at: Point<Pixels>, title: bool, rename: Rename, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(thread) = self.facts.any(id).cloned() else { return false };
        let blank = self.session(id, cx).is_some_and(|session| session.pristine && crate::ui::navigation::is_scratch(&session.project));
        let nodes = if thread.draft || blank && self.current(cx).as_deref() == Some(id) {
            // A draft's title has no menu; a right click offers its project's settings.
            if title || thread.row.monogram.is_none() { Vec::new() } else { vec![menus::project_settings()] }
        } else {
            let keys = |command: &str| keys::hint(command, cx).map(|keys| keys.to_string());
            self.about(&thread, &keys, cx).title_menu()
        };
        if nodes.is_empty() {
            return false;
        }
        let allowed = Allowed::default();
        self.branch_menu_asks(&allowed, id, &nodes, cx);
        let ids = vec![id.to_string()];
        let run: Run = Rc::new(move |sidebar, act, window, cx| match act {
            // The title bar has the field.
            Act::Rename => {
                let rename = rename.clone();
                window.defer(cx, move |window, cx| rename(window, cx));
            }
            act => sidebar.act_on(act, ids.clone(), &thread, window, cx),
        });
        self.open_nodes(nodes, true, allowed, Place::At(at), run, window, cx);
        true
    }

    pub fn open_project_menu(&mut self, project: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let group = self.facts.groups.iter().chain(&self.facts.all).find_map(|group| match &group.kind {
            ade_core::sidebar::Kind::Project { pinned, hidden, .. } if group.title == project => Some((*pinned, *hidden)),
            _ => None,
        });
        let (pinned, hidden) = group.unwrap_or_else(|| (false, self.hidden.held.data(cx).is_some_and(|hidden| hidden.iter().any(|each| each == project))));
        let project = project.to_string();
        let run: Run = Rc::new(move |sidebar, act, window, cx| sidebar.act_on_project(act, project.clone(), window, cx));
        self.open_nodes(menus::project_menu(pinned, hidden, true, self.bots.is_some()), false, Allowed::default(), place, run, window, cx);
    }

    pub fn open_group_menu(&mut self, group: Rc<GroupItem>, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let mut destinations: Vec<(String, String)> = Vec::new();
        for thread in &group.rows {
            if !destinations.iter().any(|(project, _)| *project == thread.row.project) {
                destinations.push((thread.row.project.clone(), thread.row.project_label.clone()));
            }
        }
        let nodes = menus::group_menu(group.shelf, group.shelf == Shelf::Settled, group.shelf == Shelf::Snoozed, true, &destinations, &self.facts.presets);
        let run: Run = Rc::new(move |sidebar, act, window, cx| sidebar.act_on_group(act, &group, window, cx));
        self.open_nodes(nodes, false, Allowed::default(), place, run, window, cx);
    }

    /// Opens the settings of a project from the scope's menu.
    pub fn open_project_settings(&mut self, project: String, window: &mut Window, cx: &mut Context<Self>) {
        window.defer(cx, move |window, cx| projects::settings(project, None, window, cx));
    }
}

/// The bounds of nothing, for a place that was not drawn yet.
pub fn nowhere() -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.)))
}
