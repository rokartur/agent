//! The Activity page: what every session did lately, one entry each, with its last reply beside the list
//! (`activity-page.tsx`), and the notices of sessions in the background (`session-notifications.ts`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ade_core::activity::{Entry, Kind};
use ade_core::sidebar::Filed;
use ade_host::sidebar as host_sidebar;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent, ListAlignment, ListState, Render, Role, ScrollHandle, SharedString, Subscription,
    Toggled, Window, div, list, point, px, relative, transparent_black,
};

use super::data;
use super::icons::icon;
use super::kit::button::{Button, Size, Variant};
use super::kit::empty_state::EmptyState;
use super::kit::kbd::Kbd;
use super::kit::markdown::Markdown;
use super::kit::scroll_area::ScrollArea;
use super::kit::search_field::SearchField;
use super::kit::select::{Choice, Select};
use super::nav::{self, Go};
use crate::host;
use crate::look::{fade, look, page_width, radius, text};
use crate::query::{self, Held};

/// Below this width the list and the reply show one at a time, Tailwind's `md`.
const SPLIT: f32 = 768.;

const KINDS: [(&str, Option<Kind>); 5] =
    [("all", None), ("needs_you", Some(Kind::NeedsYou)), ("finished", Some(Kind::Finished)), ("failed", Some(Kind::Failed)), ("new_worktree", Some(Kind::NewWorktree))];

/// The entries every word of `query` is in, of `kind`, the latest first unless `oldest`.
fn matching(entries: &[Entry], query: &str, kind: Option<Kind>, oldest: bool) -> Vec<Rc<Entry>> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let fits = |entry: &&Entry| {
        if kind.is_some_and(|kind| entry.kind != kind) {
            return false;
        }
        let text = [entry.title.as_str(), &entry.project, entry.kind.label(), &entry.reply].join(" ").to_lowercase();
        words.iter().all(|word| text.contains(word))
    };
    let mut rows: Vec<_> = entries.iter().filter(fits).cloned().map(Rc::new).collect();
    if oldest {
        rows.reverse();
    }
    rows
}

/// Takes one row in or out, or goes on from the last one taken, in the order of the screen (`selectRows`).
fn select_rows(picked: &[String], current: Option<&str>, order: &[String], id: &str, range: bool) -> Vec<String> {
    let current = current.filter(|current| picked.is_empty() && *current != id && order.iter().any(|row| row == current));
    let mut start: Vec<String> = current.map_or_else(|| picked.to_vec(), |current| vec![current.to_string()]);
    let at = |id: &str| order.iter().position(|row| row == id);
    if let (true, Some(from), Some(to)) = (range, start.last().and_then(|last| at(last)), at(id)) {
        let taken: HashSet<String> = start.iter().cloned().collect();
        start.extend(order[from.min(to)..=from.max(to)].iter().filter(|row| !taken.contains(*row)).cloned());
        return start;
    }
    if let Some(at) = start.iter().position(|row| row == id) {
        start.remove(at);
    } else {
        start.push(id.into());
    }
    start
}

enum Change {
    Read(Vec<String>, bool),
    Archive(Vec<String>),
    Restore(Vec<Filed>),
}

/// Page::Activity.
pub struct ActivityPage {
    feed: Held<Vec<Entry>>,
    query: Entity<InputState>,
    kind: SharedString,
    oldest: bool,
    entries: Vec<Rc<Entry>>,
    /// The entry whose reply shows; the first when it is None or gone.
    picked: Option<String>,
    selected: Vec<String>,
    /// In a narrow window the reply shows, not the list.
    reading: bool,
    /// What the last archiving put away.
    undo: Vec<Filed>,
    busy: bool,
    issue: Option<SharedString>,
    list: ListState,
    rows: HashMap<String, FocusHandle>,
    reply: ScrollHandle,
    back: FocusHandle,
    focus: FocusHandle,
    _heard: [Subscription; 3],
}

impl ActivityPage {
    pub fn new(window: &mut Window, cx: &mut Context<ActivityPage>) -> ActivityPage {
        let feed = data::activity(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Filter activity"));
        let focus = cx.focus_handle();
        let heard = [
            cx.observe(&*feed, |this: &mut ActivityPage, _, cx| this.gather(cx)),
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.restart(cx);
                }
            }),
            // The page has the keyboard as the row that is picked.
            cx.on_focus(&focus, window, |this, window, cx| this.focus_picked(window, cx)),
        ];
        let mut this = ActivityPage {
            feed,
            query,
            kind: "all".into(),
            oldest: false,
            entries: Vec::new(),
            picked: None,
            selected: Vec::new(),
            reading: false,
            undo: Vec::new(),
            busy: false,
            issue: None,
            list: ListState::new(0, ListAlignment::Top, px(340.)),
            rows: HashMap::new(),
            reply: ScrollHandle::new(),
            back: cx.focus_handle(),
            focus,
            _heard: heard,
        };
        this.gather(cx);
        this
    }

    /// Reads the list anew; the list on the screen stays where it is when the same sessions are in it.
    fn gather(&mut self, cx: &mut Context<ActivityPage>) {
        let kind = KINDS.iter().find(|(name, _)| *name == self.kind.as_ref()).and_then(|(_, kind)| *kind);
        let query = self.query.read(cx).value().to_string();
        let entries = self.feed.data(cx).map(|feed| matching(feed, &query, kind, self.oldest)).unwrap_or_default();
        // A row without a reply is lower.
        let shape = |entries: &[Rc<Entry>]| entries.iter().map(|entry| (entry.id.clone(), entry.reply.is_empty())).collect::<Vec<_>>();
        if shape(&entries) != shape(&self.entries) {
            for entry in &entries {
                self.rows.entry(entry.id.clone()).or_insert_with(|| cx.focus_handle());
            }
            // The list keeps drawing the row that has the keyboard, wherever it is scrolled to.
            let handles: Vec<_> = entries.iter().map(|entry| self.rows.get(&entry.id).cloned()).collect();
            let top = self.list.logical_scroll_top();
            self.list.splice_focusable(0..self.list.item_count(), handles);
            self.list.scroll_to(top);
        }
        self.entries = entries;
        cx.notify();
    }

    /// Another filter starts at the top, with nothing selected.
    fn restart(&mut self, cx: &mut Context<ActivityPage>) {
        (self.selected, self.picked, self.reading) = (Vec::new(), None, false);
        self.gather(cx);
        self.list.scroll_to(Default::default());
    }

    fn order(&self) -> Vec<String> {
        self.entries.iter().map(|entry| entry.id.clone()).collect()
    }

    fn active(&self) -> usize {
        self.picked.as_ref().and_then(|picked| self.entries.iter().position(|entry| entry.id == *picked)).unwrap_or(0)
    }

    fn shown(&self) -> Option<Rc<Entry>> {
        self.entries.get(self.active()).cloned()
    }

    /// What is selected and can be seen: a filter hides the rest from every action.
    fn checked(&self) -> Vec<String> {
        self.selected.iter().filter(|id| self.entries.iter().any(|entry| entry.id == **id)).cloned().collect()
    }

    fn focus_picked(&self, window: &mut Window, cx: &mut App) {
        if let Some(row) = self.shown().and_then(|entry| self.rows.get(&entry.id)) {
            row.focus(window, cx);
        }
    }

    fn focus_row(&mut self, index: isize, extend: bool, window: &mut Window, cx: &mut Context<ActivityPage>) {
        let Some(shown) = self.shown() else { return };
        let next = index.clamp(0, self.entries.len() as isize - 1) as usize;
        if extend && next == self.active() {
            return;
        }
        let id = self.entries[next].id.clone();
        self.selected = if extend { select_rows(&self.checked(), Some(&shown.id), &self.order(), &id, true) } else { Vec::new() };
        (self.picked, self.reading) = (Some(id), false);
        self.list.scroll_to_reveal_item(next);
        self.focus_picked(window, cx);
        cx.notify();
    }

    fn pick(&mut self, id: String, event: &ClickEvent, window: &mut Window, cx: &mut Context<ActivityPage>) {
        if self.busy {
            return;
        }
        let keys = event.modifiers();
        if keys.shift || keys.secondary(cx) {
            self.selected = select_rows(&self.checked(), self.shown().map(|entry| entry.id.clone()).as_deref(), &self.order(), &id, keys.shift);
        } else {
            (self.selected, self.picked) = (Vec::new(), Some(id));
            if page_width(window, cx) < SPLIT {
                self.reading = true;
                self.back.focus(window, cx);
            }
            self.reply.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// Escape takes back one thing at a time: the selection, the filter, the page.
    fn clear(&mut self, window: &mut Window, cx: &mut Context<ActivityPage>) {
        if !self.checked().is_empty() {
            self.selected.clear();
            cx.notify();
        } else if !self.query.read(cx).value().is_empty() {
            self.query.update(cx, |query, cx| query.set_value("", window, cx));
            self.restart(cx);
        } else {
            nav::go(Go::Panes, window, cx);
        }
    }

    fn open(&self, window: &mut Window, cx: &mut App) {
        if let Some(entry) = self.shown() {
            nav::go(Go::Session(entry.id.clone()), window, cx);
        }
    }

    fn page_reply(&self, down: bool) {
        let height = self.reply.bounds().size.height;
        let y = self.reply.offset().y + if down { -height } else { height };
        self.reply.set_offset(point(px(0.), y.clamp(-self.reply.max_offset().y, px(0.))));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<ActivityPage>) {
        let (stroke, active, last) = (&event.keystroke, self.active() as isize, self.entries.len() as isize - 1);
        let (keys, shift) = (stroke.modifiers, stroke.modifiers.shift);
        if self.busy || keys.alt || keys.function {
            return;
        }
        if keys.secondary(cx) {
            if stroke.key == "a" && !shift {
                self.selected = self.order();
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }
        if keys.control || keys.platform {
            return;
        }
        match (stroke.key.as_str(), shift) {
            ("down", _) => self.focus_row(active + 1, shift, window, cx),
            ("up", _) => self.focus_row(active - 1, shift, window, cx),
            ("home", _) => self.focus_row(0, shift, window, cx),
            ("end", _) => self.focus_row(last, shift, window, cx),
            ("j", false) => self.focus_row(active + 1, false, window, cx),
            ("k", false) => self.focus_row(active - 1, false, window, cx),
            ("/", false) => self.query.focus_handle(cx).focus(window, cx),
            ("pagedown", false) => self.page_reply(true),
            ("pageup", false) => self.page_reply(false),
            ("o", false) => self.open(window, cx),
            // The key that ended a filter must not open a session while it is held.
            ("enter", false) if event.is_held => {}
            ("enter", false) => self.open(window, cx),
            ("escape", false) => self.clear(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn change(&mut self, change: Change, cx: &mut Context<ActivityPage>) {
        (self.busy, self.issue) = (true, None);
        cx.notify();
        let work = host::blocking(
            move |app| match change {
                Change::Read(ids, unread) => host_sidebar::set_unread(app.state(), app.state(), ids, unread).map(|()| None),
                Change::Archive(ids) => host_sidebar::file_sessions(app.clone(), app.state(), app.state(), ids, None, true, None).map(Some),
                Change::Restore(filed) => host_sidebar::restore_sessions(app.clone(), app.state(), app.state(), filed).map(|_| Some(Vec::new())),
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match done {
                    Ok(filed) => {
                        if let Some(filed) = filed {
                            this.undo = filed;
                        }
                        this.selected.clear();
                    }
                    Err(error) => this.issue = Some(error.into()),
                }
                // A write of several rows can fail after the first ones: what is there now is read on either outcome.
                for key in [data::ACTIVITY, data::SIDEBAR, data::SESSIONS] {
                    query::invalidate(key, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn row(&mut self, index: usize, window: &mut Window, cx: &mut Context<ActivityPage>) -> AnyElement {
        let Some(entry) = self.entries.get(index).cloned() else { return div().into_any_element() };
        let look = look(cx);
        let (current, checked) = (index == self.active(), self.selected.contains(&entry.id));
        let (accent, muted, secondary) = (look.accent, look.surface_muted, look.text_secondary);
        let kind = match entry.kind {
            Kind::NeedsYou => look.warning,
            Kind::Failed => look.danger,
            Kind::Finished | Kind::NewWorktree => secondary,
        };
        let first = entry.reply.split('\n').next().unwrap_or_default().to_string();
        let words = [entry.title.as_str(), &entry.ago, entry.kind.label(), "in", &entry.project, &first, if entry.unread { "Unread" } else { "" }];
        let name = words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
        let small = || text(div(), 400, 12., 16.);
        let title = text(div(), 400, 14., 20.).min_w_0().flex_1().truncate().child(entry.title.clone());
        let body = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .child(div().flex().items_start().gap(px(8.)).child(title).child(small().mt(px(2.5)).flex_none().text_color(secondary).child(entry.ago.clone())))
            .child(
                small()
                    .flex()
                    .gap(px(4.))
                    .child(div().flex_none().text_color(kind).child(entry.kind.label()))
                    .child(div().min_w_0().truncate().text_color(secondary).child(format!("in {}", entry.project))),
            )
            .children((!entry.reply.is_empty()).then(|| small().truncate().text_color(secondary).child(first)));
        let back = if checked {
            fade(accent, 0.1)
        } else if current {
            muted
        } else {
            transparent_black()
        };
        let focus = self.rows.get(&entry.id).cloned().unwrap_or_else(|| cx.focus_handle());
        let ring = super::kit::focus_visible(&focus, window).then(|| super::kit::focus_ring(radius::MD, 0., 1., cx));
        let id = entry.id.clone();
        div()
            .id(ElementId::Name(entry.id.clone().into()))
            .role(Role::Button)
            .aria_label(name)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .track_focus(&focus)
            .tab_index(if current { 0 } else { -1 })
            .relative()
            .flex()
            .h(px(if entry.reply.is_empty() { 50. } else { 68. }))
            .w_full()
            .items_start()
            .gap(px(8.))
            .border_l_2()
            .border_color(if current { accent } else { transparent_black() })
            .bg(back)
            .when(!checked, |row| row.hover(move |row| row.bg(muted)))
            .py(px(6.))
            .pr(px(12.))
            .pl(px(10.))
            .child(div().mt(px(6.)).flex_none().size(px(8.)).rounded_full().when(entry.unread, |dot| dot.bg(accent)))
            .child(body)
            .children(ring)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.pick(id.clone(), event, window, cx)))
            .into_any_element()
    }

    fn head(&self, checked: &[String], cx: &mut Context<ActivityPage>) -> AnyElement {
        let (border, secondary) = (look(cx).border, look(cx).text_secondary);
        let filtered = !self.query.read(cx).value().trim().is_empty() || self.kind != "all";
        // A request stays unread until the agent gets an answer. Filtering must not change hidden entries.
        let eligible = || self.entries.iter().filter(|entry| entry.kind != Kind::NeedsYou && (checked.is_empty() || checked.contains(&entry.id)));
        let ids = |unread: bool| eligible().filter(|entry| entry.unread == unread).map(|entry| entry.id.clone()).collect::<Vec<_>>();
        let (unread, read) = (ids(true), ids(false));
        let button = |id: &'static str, label: &'static str, off: bool| Button::new(id).size_of(Size::Sm).variant(Variant::Secondary).label(label).disabled(off);
        let label = if !checked.is_empty() {
            "Mark read"
        } else if filtered {
            "Mark matches read"
        } else {
            "Mark all read"
        };
        let mark = button("mark-read", label, self.busy || unread.is_empty()).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Read(unread.clone(), false), cx)));
        let header = div().flex().flex_wrap().items_center().gap(px(6.)).border_b_1().border_color(border).px(px(12.)).py(px(6.));
        let title = text(div(), 500, 14., 20.).id("title").role(Role::Heading).aria_level(1).aria_label("Activity").mr_auto().child("Activity");
        let count: Option<SharedString> = (!checked.is_empty()).then(|| format!("{} selected", checked.len()).into());
        let count = count.map(|count| text(div(), 400, 12., 16.).id("selected").role(Role::Status).aria_label(count.clone()).text_color(secondary).child(count));
        let selection = (!checked.is_empty()).then(|| {
            let ids = checked.to_vec();
            [
                button("mark-unread", "Mark unread", self.busy || read.is_empty()).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Read(read.clone(), true), cx))),
                button("archive", "Archive", self.busy).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Archive(ids.clone()), cx))),
                button("clear", "Clear selection", self.busy).variant(Variant::Ghost).on_click(cx.listener(|this, _, _, cx| {
                    this.selected.clear();
                    cx.notify();
                })),
            ]
        });
        let done = Button::new("done").size_of(Size::Sm).variant(Variant::Ghost).label("Done").on_click(|_, window, cx| nav::go(Go::Panes, window, cx));
        header.child(title).children(count).child(mark).children(selection.into_iter().flatten()).child(done).into_any_element()
    }

    /// What was archived, and the way back.
    fn undo_bar(&self, cx: &mut Context<ActivityPage>) -> Option<AnyElement> {
        let border = look(cx).border;
        (!self.undo.is_empty()).then(|| {
            let words: SharedString = if self.undo.len() == 1 { "1 session archived".into() } else { format!("{} sessions archived", self.undo.len()).into() };
            let button = |id: &'static str, label: &'static str| Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).label(label).disabled(self.busy);
            text(div(), 400, 12., 16.)
                .id("undo-bar")
                .role(Role::Status)
                .aria_label(words.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(border)
                .px(px(12.))
                .py(px(4.))
                .child(words)
                .child(button("undo", "Undo").on_click(cx.listener(|this, _, _, cx| this.change(Change::Restore(this.undo.clone()), cx))))
                .child(button("dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| {
                    this.undo.clear();
                    cx.notify();
                })))
                .into_any_element()
        })
    }

    fn filters(&self, border: Hsla, cx: &mut Context<ActivityPage>) -> AnyElement {
        let empty = self.query.read(cx).value().is_empty();
        let search = div()
            .relative()
            .min_w(px(144.))
            .flex_1()
            .capture_action(cx.listener(|this, _: &field::Escape, window, cx| {
                this.clear(window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &field::MoveDown, window, cx| {
                this.focus_row(0, false, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &field::MoveUp, window, cx| {
                this.focus_row(this.entries.len() as isize - 1, false, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &field::Enter, window, cx| {
                this.focus_row(0, false, window, cx);
                cx.stop_propagation();
            }))
            .child(SearchField::new(&self.query, "Filter activity"))
            .children(empty.then(|| div().absolute().top_0().bottom_0().right(px(8.)).flex().items_center().child(Kbd::text("/"))));
        let kinds = KINDS.iter().map(|(value, kind)| Choice::new(*value, kind.map_or("All kinds", Kind::label)));
        let kind = Select::new("kind", "Activity kind", self.kind.clone()).options(kinds).w_auto().gap(px(4.)).px(px(8.)).on_change(cx.listener(|this, value: &SharedString, _, cx| {
            this.kind = value.clone();
            this.restart(cx);
        }));
        let orders = [Choice::new("newest", "Newest first"), Choice::new("oldest", "Oldest first")];
        let order =
            Select::new("order", "Order", if self.oldest { "oldest" } else { "newest" }).options(orders).w_auto().gap(px(4.)).px(px(8.)).on_change(cx.listener(|this, value: &SharedString, _, cx| {
                this.oldest = value == "oldest";
                this.restart(cx);
            }));
        div().flex().flex_wrap().items_center().gap(px(6.)).border_b_1().border_color(border).px(px(8.)).py(px(6.)).child(search).child(kind).child(order).into_any_element()
    }

    fn article(&self, entry: &Entry, wide: bool, cx: &mut Context<ActivityPage>) -> AnyElement {
        let (border, secondary) = (look(cx).border, look(cx).text_secondary);
        let back = (!wide).then(|| {
            let back = Button::new("back").size_of(Size::Sm).variant(Variant::Ghost).name("Back to the list").track_focus(&self.back).icon("arrow-left", 16.);
            back.on_click(cx.listener(|this, _, window, cx| this.focus_row(this.active() as isize, false, window, cx)))
        });
        let title = text(div(), 500, 14., 20.).id("reply-title").role(Role::Heading).aria_level(2).aria_label(entry.title.clone()).truncate().child(entry.title.clone());
        let title = super::kit::tooltip::tip(title, entry.title.clone().into());
        let where_ = text(div(), 400, 12., 16.).truncate().text_color(secondary).child(format!("{} in {}, {}", entry.kind.label(), entry.project, entry.ago));
        let open = Button::new("open").size_of(Size::Sm).variant(Variant::Secondary).label("Open session").on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
        let bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(border)
            .px(px(12.))
            .py(px(8.))
            .children(back)
            .child(div().min_w_0().flex_1().child(title).child(where_))
            .child(div().flex_none().child(open));
        let reply = if entry.reply.is_empty() {
            text(div(), 400, 14., 20.).text_color(secondary).child("No reply yet.").into_any_element()
        } else {
            Markdown::new(ElementId::Name(format!("reply {}", entry.id).into()), entry.reply.clone()).into_any_element()
        };
        let reply = ScrollArea::plain("reply", ScrollbarAxis::Vertical).track_scroll(&self.reply).flex_1().child(div().p(px(16.)).child(reply));
        div().id("article").role(Role::Article).aria_label(entry.title.clone()).flex().flex_1().min_w_0().flex_col().child(bar).child(reply).into_any_element()
    }
}

impl Focusable for ActivityPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ActivityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ActivityPage>) -> impl IntoElement {
        let look = look(cx);
        let (border, secondary, danger) = (look.border, look.text_secondary, look.danger);
        let wide = page_width(window, cx) >= SPLIT;
        let checked = self.checked();
        let shown = self.shown();
        let loaded = self.feed.data(cx).is_some();
        let error = self.feed.error(cx).cloned();
        let asking = self.feed.read(cx).loading;
        let issue = self.issue.clone().map(|issue| text(div(), 400, 14., 20.).id("issue").role(Role::Alert).aria_label(issue.clone()).px(px(12.)).py(px(8.)).text_color(danger).child(issue));
        let failed = error.clone().map(|error| {
            let retry = Button::new("retry")
                .size_of(Size::Sm)
                .variant(Variant::Secondary)
                .label("Retry")
                .disabled(asking)
                .on_click(cx.listener(|this, _, _, cx| this.feed.update(cx, |feed, cx| feed.refetch(cx))));
            text(div(), 400, 14., 20.)
                .id("failed")
                .role(Role::Alert)
                .aria_label(error.clone())
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .text_color(danger)
                .child(div().min_w_0().child(error))
                .child(retry)
        });
        let loading = (!loaded && error.is_none())
            .then(|| text(div(), 400, 14., 20.).id("loading").role(Role::Status).aria_label("Loading activity…").p(px(12.)).text_color(secondary).child("Loading activity…"));
        let filtered = !self.query.read(cx).value().trim().is_empty() || self.kind != "all";
        let empty = (loaded && shown.is_none()).then(|| {
            let (title, words) = if filtered {
                ("No matching activity", "Try a different title, project, status or reply.")
            } else {
                ("No activity yet", "Finished turns, agents waiting on you and new worktrees show here.")
            };
            EmptyState::new("empty", title).icon(icon("inbox", 20.)).description(words).min_h_0().flex_1()
        });
        let count: SharedString = format!("{} {}", self.entries.len(), if self.entries.len() == 1 { "session" } else { "sessions" }).into();
        let foot = text(div(), 400, 12., 16.)
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(border)
            .px(px(12.))
            .py(px(6.))
            .text_color(secondary)
            .child(div().id("count").role(Role::Status).aria_label(count.clone()).mr_auto().child(count))
            .children(wide.then_some("J / K to move · Enter to open"));
        let rows = shown.is_some().then(|| {
            div()
                .id("list")
                .role(Role::List)
                .aria_label("Activity list")
                .min_h_0()
                .flex_1()
                // Before the row hears them: Space previews it, as the button it is, and Enter opens its session.
                .capture_key_down(cx.listener(Self::on_key))
                .child(list(self.list.clone(), cx.processor(Self::row)).size_full())
        });
        let side = (wide || !self.reading || shown.is_none()).then(|| {
            let side = div().flex().min_w_0().flex_col().child(self.filters(border, cx)).children(rows).children(empty).child(foot);
            if wide && shown.is_some() { side.flex_none().w(relative(0.42)).max_w(px(620.)).min_w(px(340.)).border_r_1().border_color(border) } else { side.flex_1() }
        });
        let article = shown.filter(|_| wide || self.reading).map(|entry| self.article(&entry, wide, cx));
        div()
            .id("activity")
            .role(Role::Region)
            .aria_label("Activity")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .font_weight(FontWeight::NORMAL)
            .child(self.head(&checked, cx))
            .children(self.undo_bar(cx))
            .children(issue)
            .children(failed)
            .children(loading)
            .child(div().flex().flex_1().min_h_0().children(side).children(article))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, kind: Kind, reply: &str) -> Entry {
        Entry { id: id.into(), title: id.to_uppercase(), project: "project".into(), kind, at: 1, ago: "1 min ago".into(), unread: true, reply: reply.into() }
    }

    #[test]
    fn every_word_of_the_filter_is_in_a_title_a_project_a_kind_or_a_reply() {
        let entries = [entry("alpha", Kind::Finished, "All done."), entry("bravo", Kind::Failed, ""), entry("charlie", Kind::Failed, "Out of quota")];
        let ids = |query: &str, kind, oldest| matching(&entries, query, kind, oldest).iter().map(|entry| entry.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("  ", None, false), ["alpha", "bravo", "charlie"]);
        assert_eq!(ids("failed PROJECT", None, true), ["charlie", "bravo"]);
        assert_eq!(ids("done", Some(Kind::Failed), false), [""; 0]);
        assert_eq!(ids("quota", Some(Kind::Failed), false), ["charlie"]);
    }

    #[test]
    fn a_selection_starts_at_the_row_that_shows_and_a_range_goes_on_from_the_last_one() {
        let order = ["a", "b", "c", "d"].map(String::from);
        let select = |picked: &[&str], current, id, range| select_rows(&picked.iter().map(ToString::to_string).collect::<Vec<_>>(), current, &order, id, range);
        assert_eq!(select(&[], Some("a"), "c", false), ["a", "c"]);
        assert_eq!(select(&[], Some("a"), "a", false), ["a"]);
        assert_eq!(select(&["a", "c"], Some("a"), "c", false), ["a"]);
        assert_eq!(select(&["d"], Some("a"), "b", true), ["d", "b", "c"]);
        assert_eq!(select(&["gone"], None, "b", true), ["gone", "b"]);
    }
}
