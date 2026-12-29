//! The list itself: only the lines in sight are drawn, so a long inbox stays cheap. It turns keys, drags and the settle
//! sweep into calls (`sidebar-list.tsx`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, ScrollbarAxis, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, DragMoveEvent, ElementId, Empty, ExternalPaths, FocusHandle, KeyDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollHandle, SharedString,
    Subscription, Task, WeakEntity, Window, canvas, div, point, px,
};

use super::marks::tones;
use super::model::{self, Dragged, Item, Landing, Shelf, Stood, Sweep};
use super::prefs::Prefs;
use super::row::{Drawing, InGroup, Trail};
use super::{Carried, Sidebar, card, layout};
use crate::i18n::tr;
use crate::look::{look, page};
use crate::ui::bots;
use crate::ui::kit::motion;
use crate::ui::kit::overlay::Side;
use crate::ui::kit::scroll_area::{Kind, Scrollbars};

/// Between two lines, and after the last.
pub const GAP: f32 = 1.;
const FOOT: f32 = 8.;
/// What a drag opens over the line it lands above.
const OPENS: f32 = 46.;
/// The lines drawn over and under what is in sight.
const AROUND: usize = 8;
/// How near an edge a drag scrolls the list, and how far each time.
const EDGE: f32 = 28.;
const STEP: f32 = 12.;

/// What the list remembers between frames.
#[derive(Default)]
pub struct Scroll {
    /// The open thread, as the sidebar last heard of it.
    pub current: Option<String>,
    /// The line under the pointer.
    pub hovered: Option<String>,
    pub handle: ScrollHandle,
    /// The heights of the lines that were drawn, by their keys.
    heights: HashMap<String, f32>,
    focus: HashMap<String, FocusHandle>,
    /// Where the lines and their menu buttons stand in this frame.
    places: HashMap<String, Bounds<Pixels>>,
    /// The height of what scrolls over the list, and of the view.
    head: f32,
    view: f32,
    edge: Option<(bool, Task<()>)>,
    /// The drag lands above its target, not on it.
    above: bool,
    /// Where the lines stood in the last frame.
    starts: Vec<f32>,
    fold: Option<Fold>,
}

/// A thread group folds or opens, and the lines glide from where they stood.
struct Fold {
    group: String,
    collapses: bool,
    from: HashMap<String, f32>,
    /// None until the list has changed.
    since: Option<Instant>,
}

impl Scroll {
    pub fn focus(&mut self, key: &str, cx: &App) -> FocusHandle {
        self.focus.entry(key.to_string()).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    pub fn place(&mut self, key: &str, bounds: Bounds<Pixels>) {
        self.places.insert(key.to_string(), bounds);
    }

    pub fn bounds(&self, key: &str) -> Bounds<Pixels> {
        self.places.get(key).copied().unwrap_or_else(super::menu::nowhere)
    }

    pub fn width(&self) -> Pixels {
        self.handle.bounds().size.width - px(16.)
    }

    fn focused(&self, keys: &[String], window: &Window, cx: &App) -> Option<usize> {
        let (key, _) = self.focus.iter().find(|(_, handle)| handle.contains_focused(window, cx))?;
        keys.iter().position(|each| each == key)
    }
}

/// A press on Settle, Un-settle or Wake that may go over more rows.
pub struct Sweeping {
    sweep: Sweep,
    start: String,
    end: String,
    /// The threads it can take.
    order: Vec<String>,
    _escape: Subscription,
}

impl Sweeping {
    fn range(&self) -> &[String] {
        model::sweep_range(&self.order, &self.start, &self.end)
    }
}

fn estimate(item: &Item, prefs: &Prefs) -> f32 {
    match item {
        Item::Row(row) if row.shelf == Shelf::Drafts => 54.,
        Item::Row(row) if row.group.is_some() => 50.,
        Item::Row(row) if row.folder.is_some() => {
            if prefs.multiline {
                50.
            } else {
                32.
            }
        }
        Item::Row(_) => 54.,
        Item::Divider => 9.,
        Item::Boundary { .. } | Item::Shelf { .. } => 32.,
        Item::Group(_) | Item::Folder(_) => 30.,
        Item::More { .. } => 26.,
        Item::Bot { .. } => 44.,
        Item::Spacer => 0.,
    }
}

/// Where each line begins, and the height of all.
struct Geometry {
    starts: Vec<f32>,
    height: f32,
}

/// The spacer takes what the lines leave of `view`, so that the shelves stand at its bottom.
fn geometry(items: &[Item], size: impl Fn(usize) -> f32, view: f32) -> Geometry {
    let (mut starts, mut at) = (Vec::with_capacity(items.len()), 0.);
    for index in 0..items.len() {
        starts.push(at);
        at += size(index) + GAP;
    }
    let mut height = if items.is_empty() { 0. } else { at - GAP } + FOOT;
    if let Some(spacer) = items.iter().position(|item| *item == Item::Spacer) {
        let fill = (view - height).floor().max(0.);
        starts[spacer + 1..].iter_mut().for_each(|start| *start += fill);
        height += fill;
    }
    Geometry { starts, height }
}

impl Geometry {
    /// The lines between `top` and `bottom`, with some around them.
    fn seen(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self.starts.partition_point(|start| *start <= top).saturating_sub(1);
        let last = self.starts.partition_point(|start| *start < bottom);
        first.saturating_sub(AROUND)..(last + AROUND).min(self.starts.len())
    }
}

fn again(this: &WeakEntity<Sidebar>, window: &Window) {
    let this = this.clone();
    window.on_next_frame(move |_, cx| {
        let _ = this.update(cx, |_, cx| cx.notify());
    });
}

/// A line of a project's folder while there are bots: a bot can land on it, and the folder's line runs through it.
fn in_folder(line: AnyElement, project: &str, cx: &App) -> AnyElement {
    let rail = div().absolute().top_0().bottom(px(-1.)).left(px(16.)).w(px(1.)).bg(look(cx).border);
    bots::lands_in_project(div().id("bot-place").relative().child(line).child(rail), project, cx).into_any_element()
}

impl Sidebar {
    fn list_geometry(&self, window: &Window) -> Geometry {
        let (facts, list) = (&self.facts, &self.list);
        let view = if list.view > 0. { list.view } else { f32::from(window.viewport_size().height) };
        geometry(&facts.items, |at| list.heights.get(&facts.keys[at]).copied().unwrap_or_else(|| estimate(&facts.items[at], &facts.prefs)), view - list.head)
    }

    fn height_of(&self, at: usize) -> f32 {
        let key = &self.facts.keys[at];
        self.list.heights.get(key).copied().unwrap_or_else(|| estimate(&self.facts.items[at], &self.facts.prefs))
    }

    /// Scrolls just far enough for the line, and gives it the keyboard.
    fn focus_line(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.facts.keys.get(at).cloned() else { return };
        let start = self.list_geometry(window).starts[at] + self.list.head;
        let end = start + self.height_of(at);
        let (top, view) = (-f32::from(self.list.handle.offset().y), self.list.view);
        if view > 0. {
            let to = if start < top {
                start
            } else if end > top + view {
                end - view
            } else {
                top
            };
            self.list.handle.set_offset(point(px(0.), px(-to)));
        }
        self.list.focus(&key, cx).focus(window, cx);
        cx.notify();
    }

    /// F6 brought the keyboard: to the thread in front, else to the first line.
    pub fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let facts = self.facts.clone();
        let current = self.list.current.as_ref().and_then(|current| facts.items.iter().position(|item| matches!(item, Item::Row(row) if row.thread.id() == current)));
        match current.or_else(|| facts.items.iter().position(Item::focusable)) {
            Some(at) => self.focus_line(at, window, cx),
            None => self.focus.focus(window, cx),
        }
    }

    /// The keyboard follows a line the change took out of the list: to the row it was nested under, or to what is in
    /// its place now.
    pub fn follow_focus(&mut self, before: &[Item], window: &mut Window, cx: &mut Context<Self>) {
        let facts = self.facts.clone();
        let held = self.list.focus.iter().find(|(_, handle)| handle.contains_focused(window, cx)).map(|(key, _)| key.clone());
        if let Some(key) = &held
            && !facts.keys.contains(key)
            && let Some(at) = before.iter().position(|item| item.key() == *key)
            && let Some(next) = Stood::at(before, at).and_then(|stood| stood.after(&facts.items))
        {
            self.focus_line(next, window, cx);
        }
        let listed: HashSet<&String> = facts.keys.iter().collect();
        self.list.focus.retain(|key, _| listed.contains(key) || held.as_ref() == Some(key));
        self.list.heights.retain(|key, _| listed.contains(key));
    }

    fn list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt || modifiers.platform || modifiers.control || self.renaming.is_some() {
            return;
        }
        let facts = self.facts.clone();
        let Some(at) = self.list.focused(&facts.keys, window, cx) else { return };
        let ends = || (0..facts.items.len()).filter(|at| facts.items[*at].focusable());
        match event.keystroke.key.as_str() {
            key @ ("down" | "up") => {
                let next = model::move_focus(&facts.items, at, key == "down");
                if next != at {
                    self.focus_line(next, window, cx);
                }
            }
            key @ ("home" | "end") => {
                if let Some(next) = if key == "home" { ends().next() } else { ends().next_back() } {
                    self.focus_line(next, window, cx);
                }
            }
            key @ ("left" | "right") => {
                let open = key == "right";
                match &facts.items[at] {
                    Item::Folder(folder) if folder.collapsed == open => self.toggle_folder(&folder.project, cx),
                    Item::Group(group) if group.group.collapsed == open => self.toggle_group(&group.group.id, cx),
                    Item::Shelf { is, expanded, .. } if *expanded != open => self.toggle_shelf(*is, cx),
                    Item::Row(row) if row.thread.row.children > 0 => self.toggle_children(row.thread.id(), Some(open), window, cx),
                    _ => return,
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The line at a point of the window.
    fn line_at(&self, at: Point<Pixels>) -> Option<usize> {
        if !self.list.handle.bounds().contains(&at) {
            return None;
        }
        self.facts.keys.iter().position(|key| self.list.places.get(key).is_some_and(|bounds| bounds.contains(&at)))
    }

    fn aim(&mut self, target: Option<usize>, above: bool, cx: &mut Context<Self>) {
        let target = target.map(|at| self.facts.keys[at].clone());
        if self.target != target || self.list.above != above {
            (self.target, self.list.above) = (target, above);
            cx.notify();
        }
    }

    /// Whether a drag would go into this line, which lights up.
    pub fn targets(&self, key: &str) -> bool {
        self.target.as_deref() == Some(key) && !self.list.above
    }

    /// Whether a drag would land above this line, where a gap opens.
    fn opens(&self, key: &str) -> bool {
        self.target.as_deref() == Some(key) && self.list.above
    }

    /// The gap over a line in this frame. It closes at once when the drag ends.
    fn opening(&self, key: &str, window: &mut Window, cx: &mut App) -> f32 {
        let to = if self.opens(key) { OPENS } else { 0. };
        if self.dragging.is_none() || look(cx).reduced_motion {
            return to;
        }
        let ease = Transition::new(Duration::from_millis(120)).easing(motion::easing(motion::EASE));
        transition(ElementId::Name(format!("gap:{key}").into()), to, ease, window, cx)
    }

    /// The threads a drag moves, in the list's order: every picked one when it is one of them. By project only itself.
    pub fn drag_ids(&self, dragged: &Dragged) -> Vec<String> {
        let Dragged::Thread(id) = dragged else { return Vec::new() };
        let picked = if self.view.by_project { Vec::new() } else { self.selection(id) };
        if picked.len() < 2 {
            return vec![id.clone()];
        }
        self.facts.order.iter().filter(|id| picked.contains(id)).cloned().collect()
    }

    /// Has the lines glide from where they stand once the group has folded or opened.
    pub fn glide(&mut self, group: &str, collapses: bool) {
        let from = self.facts.keys.iter().cloned().zip(self.list.starts.iter().copied()).collect();
        self.list.fold = Some(Fold { group: group.into(), collapses, from, since: None });
    }

    /// How far the lines are on that way, 0 to 1.
    fn glided(&mut self, window: &Window, cx: &App) -> f32 {
        let Some(fold) = &mut self.list.fold else { return 1. };
        let now = cx.background_executor().now();
        if fold.since.is_none() && self.facts.prefs.groups.iter().any(|group| group.id == fold.group && group.collapsed == fold.collapses) {
            fold.since = Some(now);
        }
        let Some(since) = fold.since else { return 1. };
        let along = motion::along(now - since, Duration::from_millis(180), motion::EASE);
        if along >= 1. || look(cx).reduced_motion {
            self.list.fold = None;
            return 1.;
        }
        window.request_animation_frame();
        along
    }

    /// Near an edge the list scrolls, so a drop can reach any row.
    fn scroll_at_edge(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let view = self.list.handle.bounds();
        let up = at.y < view.top() + px(EDGE);
        let near = view.contains(&at) && (up || at.y > view.bottom() - px(EDGE));
        if !near {
            self.list.edge = None;
        } else if self.list.edge.as_ref().is_none_or(|(was, _)| *was != up) {
            let scrolling = cx.spawn_in(window, async move |this, cx| {
                loop {
                    let goes = this.update(cx, |sidebar, cx| {
                        let handle = &sidebar.list.handle;
                        let to = handle.offset().y + px(if up { STEP } else { -STEP });
                        handle.set_offset(point(px(0.), to.clamp(-handle.max_offset().y, px(0.))));
                        cx.notify();
                        cx.has_active_drag()
                    });
                    if !goes.unwrap_or(false) {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                }
            });
            self.list.edge = Some((up, scrolling));
        }
    }

    fn dragged_over(&mut self, dragged: &Dragged, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_at_edge(at, window, cx);
        let ids = self.drag_ids(dragged);
        let landing = self.line_at(at).and_then(|line| Some((line, model::landing(&self.facts.items, dragged, &ids, line)?)));
        self.aim(landing.map(|(line, _)| line), landing.is_some_and(|(_, landing)| landing == Landing::Above), cx);
    }

    fn dropped(&mut self, dragged: &Dragged, window: &mut Window, cx: &mut Context<Self>) {
        let (ids, facts) = (self.drag_ids(dragged), self.facts.clone());
        let at = self.target.take().and_then(|key| facts.keys.iter().position(|each| *each == key));
        let at = at.filter(|at| model::landing(&facts.items, dragged, &ids, *at).is_some());
        self.end_drag(window, cx);
        if let Some(at) = at {
            self.land(&facts.items, dragged, ids, at, window, cx);
        }
    }

    fn end_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.dragging, self.target, self.list.edge, self.list.above) = (None, None, None, false);
        self.changed(window, cx);
    }

    /// The row that would take dropped files.
    fn takes_files(&self, at: Point<Pixels>) -> Option<usize> {
        self.line_at(at).filter(|at| self.facts.items[*at].row().is_some_and(|row| row.shelf != Shelf::Archived && !row.thread.row.archived))
    }

    fn dropped_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.target.take().and_then(|key| self.facts.keys.iter().position(|each| *each == key));
        self.end_drag(window, cx);
        match at.and_then(|at| self.facts.items[at].thread()).map(|thread| thread.id().to_string()) {
            Some(id) => self.drop_files(id, paths, window, cx),
            // An archived row takes nothing, and what falls on it is not meant for the list.
            None if self.line_at(window.mouse_position()).is_some_and(|at| self.facts.items[at].row().is_some()) => {}
            // Off a row a folder becomes a project; the host says no to a file.
            None => self.add_folders(paths, window, cx),
        }
    }

    pub fn start_sweep(&mut self, id: &str, sweep: Sweep, window: &mut Window, cx: &mut Context<Self>) {
        let order: Vec<String> = self.facts.items.iter().filter_map(Item::row).filter(|row| sweep.takes(row)).map(|row| row.thread.id().to_string()).collect();
        if !order.iter().any(|each| each == id) {
            return;
        }
        let this = cx.weak_entity();
        let of = window.window_handle();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && window.window_handle() == of {
                cx.stop_propagation();
                let _ = this.update(cx, |sidebar, cx| {
                    sidebar.sweep = None;
                    cx.notify();
                });
            }
        });
        self.sweep = Some(Sweeping { sweep, start: id.into(), end: id.into(), order, _escape: escape });
        cx.notify();
    }

    fn swept_over(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let over = self.line_at(at).and_then(|at| self.facts.items[at].thread()).map(|thread| thread.id().to_string());
        if let (Some(over), Some(sweep)) = (over, &mut self.sweep)
            && sweep.end != over
            && sweep.order.contains(&over)
        {
            sweep.end = over;
            cx.notify();
        }
    }

    /// A press that stayed on its row is a click, which the button does.
    fn end_sweep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sweep) = self.sweep.take() else { return };
        cx.notify();
        if sweep.start == sweep.end {
            return;
        }
        let ids = sweep.range().to_vec();
        match sweep.sweep {
            Sweep::Settle => self.settle(ids, window, cx),
            Sweep::Unsettle => self.unsettle(ids, window, cx),
            Sweep::Wake => self.wake(ids, window, cx),
        }
    }

    /// `gap` is what a drag opens over it in a group, where the row itself grows.
    fn line(&mut self, at: usize, gap: f32, drawing: &Drawing, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let facts = self.facts.clone();
        let (item, key) = (&facts.items[at], &facts.keys[at]);
        let target = self.targets(key);
        let next = facts.items.get(at + 1).and_then(Item::row).and_then(|next| next.group.as_ref());
        match item {
            Item::Divider => div().h(page::px(1.)).mx(px(4.)).my(page::px(4.)).bg(look(cx).border).into_any_element(),
            Item::Spacer => Empty.into_any_element(),
            Item::Boundary { is, count } => self.boundary(is.label(), *count, target, &drawing.tones, cx),
            Item::Shelf { is, count, expanded } => self.shelf_head(*is, *count, *expanded, key, &drawing.tones, window, cx),
            Item::More { of, count } => self.more_button(of, *count, key, &drawing.tones, window, cx),
            Item::Folder(folder) => self.folder_head(folder, key, &drawing.tones, window, cx),
            Item::Group(group) => self.group_head(group, next == Some(&group.group.id), key, &drawing.tones, window, cx),
            Item::Bot { id, project } => {
                let bot = bots::row(id, &self.bots_listed(cx), window, cx);
                in_folder(bot, project, cx)
            }
            Item::Row(row) if row.shelf == Shelf::Drafts => self.draft_row(row, key, drawing, window, cx),
            Item::Row(row) => {
                let within = InGroup {
                    last: next != row.group.as_ref(),
                    trail: trail(&facts.items[at..], drawing.current.as_deref()),
                    stacked: at > 0 && matches!(&facts.items[at - 1], Item::Group(above) if above.group.collapsed && above.rows.len() > 1),
                    gap,
                };
                let drawn = self.thread_row(row, within, key, drawing, window, cx);
                let thread = &row.thread;
                let of = card::Of {
                    id: thread.id().into(),
                    cwd: thread.row.cwd.clone(),
                    title: thread.row.title.clone(),
                    project: thread.row.project_label.clone(),
                    status: Some(thread.row.status),
                    remote: thread.info.as_ref().is_some_and(|info| info.view.host.is_some()),
                };
                // A card that opens beside the title being written would take the Escape meant for the field.
                let writes = self.renaming.as_ref().is_some_and(|renaming| renaming.id == thread.id());
                let drawn = if writes { drawn } else { card::hover(SharedString::from(format!("card:{key}")), drawn, of).side(Side::Right).into_any_element() };
                match &row.folder {
                    Some(project) if self.bots.is_some() => in_folder(drawn, project, cx),
                    _ => drawn,
                }
            }
        }
    }

    /// The list, with `head` scrolling over it.
    pub fn list_view(&mut self, head: Option<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.dragging.is_some() && !cx.has_active_drag() {
            // It landed outside of the list.
            cx.defer_in(window, |sidebar, window, cx| sidebar.end_drag(window, cx));
        }
        if head.is_none() {
            self.list.head = 0.;
        }
        let facts = self.facts.clone();
        let geometry = self.list_geometry(window);
        let glided = self.glided(window, cx);
        let view = if self.list.view > 0. { self.list.view } else { f32::from(window.viewport_size().height) };
        let top = -f32::from(self.list.handle.offset().y) - self.list.head;
        self.list.places.clear();
        let layout = layout::resolve(&facts.prefs.row_layout);
        let swept = self.sweep.as_ref().map(|sweep| sweep.range().to_vec()).filter(|ids| ids.len() > 1).unwrap_or_default();
        let drawing = Drawing {
            tones: tones(cx),
            layout,
            custom: !facts.prefs.row_layout.is_empty(),
            // A bots' page covers the thread that is open under it.
            current: self.current(cx).filter(|_| !self.bots_page(cx)),
            swept,
            pressed: crate::ui::diagnostics::pressed_sessions(cx),
        };
        let this = cx.weak_entity();
        let lines: Vec<AnyElement> = geometry
            .seen(top, top + view)
            .map(|at| {
                let (start, key, this) = (geometry.starts[at], facts.keys[at].clone(), this.clone());
                let measured = facts.items[at] != Item::Spacer;
                let (stands, shown) = match self.list.fold.as_ref().filter(|_| glided < 1.).map(|fold| fold.from.get(&key)) {
                    Some(Some(from)) => (from + (start - from) * glided, 1.),
                    Some(None) => (start, glided),
                    None => (start, 1.),
                };
                let gap = self.opening(&key, window, cx);
                let grouped = facts.items[at].row().is_some_and(|row| row.group.is_some());
                let line = div()
                    .data("item-key", &key)
                    .data("class", "sb-slot-item")
                    .when(self.opens(&key), |line| line.data("gap", true))
                    .absolute()
                    .left_0()
                    .w_full()
                    .top(px(stands))
                    .opacity(shown)
                    .when(!grouped, |line| line.pt(px(gap)))
                    .child(self.line(at, gap, &drawing, window, cx));
                if !measured {
                    return line.into_any_element();
                }
                line.on_prepaint(move |bounds, window, cx| {
                    let height = f32::from(bounds.size.height);
                    let changed = this.update(cx, |sidebar, _| {
                        sidebar.list.place(&key, bounds);
                        let was = sidebar.list.heights.insert(key.clone(), height).unwrap_or_else(|| estimate_of(sidebar, at));
                        let grown = height - was;
                        if grown.abs() > 0.01 && start < top {
                            // A line over the view took another height: what is in sight stays where it is.
                            let handle = &sidebar.list.handle;
                            handle.set_offset(handle.offset() - point(px(0.), px(grown)));
                        }
                        grown.abs() > 0.01
                    });
                    if changed.unwrap_or(false) {
                        again(&this, window);
                    }
                })
                .into_any_element()
            })
            .collect();

        let head = head.map(|head| {
            let this = this.clone();
            div().flex().flex_col().child(head).on_prepaint(move |bounds, window, cx| {
                let height = f32::from(bounds.size.height);
                if this.update(cx, |sidebar, _| std::mem::replace(&mut sidebar.list.head, height) != height).unwrap_or(false) {
                    again(&this, window);
                }
            })
        });
        let sweeps = self.sweep.is_some().then(|| {
            let this = this.clone();
            canvas(
                |_, _, _| {},
                move |_, (), window, _| {
                    let up = this.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.capture() {
                            let _ = this.update(cx, |sidebar, cx| sidebar.swept_over(event.position, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = up.update(cx, |sidebar, cx| sidebar.end_sweep(window, cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        let measured = this.clone();
        let carried = self.dragging.as_ref().map(|dragged| if self.drag_ids(dragged).len() > 1 { "many" } else { "one" });
        let scroller = div()
            .id("threads")
            .data("class", "session-list sb-list")
            .when_some(carried, |list, carried| list.data("dragging", carried))
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(tr("Thread list", cx))
            .size_full()
            .overflow_x_hidden()
            .overflow_y_scroll()
            .track_scroll(&self.list.handle)
            .px(px(8.))
            .on_key_down(cx.listener(|sidebar, event: &KeyDownEvent, window, cx| sidebar.list_key(event, window, cx)))
            .on_drag_move(cx.listener(|sidebar, event: &DragMoveEvent<Carried>, window, cx| {
                let dragged = Dragged::Thread(event.drag(cx).id.clone());
                sidebar.dragged_over(&dragged, event.event.position, window, cx);
            }))
            .on_drag_move(cx.listener(|sidebar, event: &DragMoveEvent<Dragged>, window, cx| {
                let dragged = event.drag(cx).clone();
                sidebar.dragged_over(&dragged, event.event.position, window, cx);
            }))
            .on_drag_move(cx.listener(|sidebar, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                sidebar.scroll_at_edge(event.event.position, window, cx);
                let target = sidebar.takes_files(event.event.position);
                sidebar.aim(target, false, cx);
            }))
            .on_drop(cx.listener(|sidebar, carried: &Carried, window, cx| sidebar.dropped(&Dragged::Thread(carried.id.clone()), window, cx)))
            .on_drop(cx.listener(|sidebar, dragged: &Dragged, window, cx| sidebar.dropped(dragged, window, cx)))
            .on_drop(cx.listener(|sidebar, paths: &ExternalPaths, window, cx| sidebar.dropped_files(paths.paths().to_vec(), window, cx)))
            .children(head)
            .child(div().data("class", "sb-list-inner").relative().w_full().h(px(geometry.height)).children(lines));
        self.list.starts = geometry.starts;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .on_prepaint(move |bounds, window, cx| {
                let height = f32::from(bounds.size.height);
                if measured.update(cx, |sidebar, _| std::mem::replace(&mut sidebar.list.view, height) != height).unwrap_or(false) {
                    again(&measured, window);
                }
            })
            .child(scroller)
            .children(sweeps)
            .child(Scrollbars::new("threads-bars", &self.list.handle, ScrollbarAxis::Vertical, Kind::System))
            .into_any_element()
    }
}

/// Whether the group's line passes the first of these rows on its way to the open thread, or ends at it.
fn trail(rows: &[Item], current: Option<&str>) -> Option<Trail> {
    let (current, group) = (current?, rows.first()?.row()?.group.as_ref()?);
    let mut rows = rows.iter().map_while(Item::row).take_while(|row| row.group.as_ref() == Some(group));
    match rows.position(|row| row.thread.id() == current)? {
        0 => Some(Trail::End),
        _ => Some(Trail::Through),
    }
}

fn estimate_of(sidebar: &Sidebar, at: usize) -> f32 {
    sidebar.facts.items.get(at).map_or(0., |item| estimate(item, &sidebar.facts.prefs))
}

#[cfg(test)]
mod tests {
    use super::super::model::Boundary;
    use super::*;

    fn lines() -> Vec<Item> {
        vec![Item::Boundary { is: Boundary::Pinned, count: 1 }, Item::Divider, Item::Spacer, Item::Shelf { is: Shelf::Settled, count: 2, expanded: false }]
    }

    fn sizes(items: &[Item]) -> impl Fn(usize) -> f32 + '_ {
        |at| estimate(&items[at], &Prefs::default())
    }

    #[test]
    fn the_shelves_stand_at_the_bottom_of_a_short_list() {
        let items = lines();
        // 32 + 9 + 0 + 32, three gaps and the foot.
        let short = geometry(&items, sizes(&items), 200.);
        assert_eq!((short.height, &short.starts[..]), (200., &[0., 33., 43., 160.][..]));
        let long = geometry(&items, sizes(&items), 50.);
        assert_eq!((long.height, long.starts[3]), (84., 44.));
    }

    #[test]
    fn only_the_lines_in_sight_are_drawn() {
        let items: Vec<Item> = (0..5000).map(|_| Item::Divider).collect();
        let list = geometry(&items, |_| 9., 500.);
        assert_eq!(list.seen(0., 500.), 0..58);
        assert_eq!(list.seen(20_000., 20_500.), 1992..2058);
        assert_eq!(list.seen(list.height - 500., list.height).end, 5000);
        assert_eq!(geometry(&[], |_| 0., 500.).seen(0., 500.), 0..0);
    }
}
