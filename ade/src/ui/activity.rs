//! The activity page: each session's latest finished turn, request waiting on the user or new worktree, newest first,
//! with the reply it left. A view over the index, `session::waiting` and the session logs; it keeps no data of its own.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::Disableable as _;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub use ade_core::activity::{Entry, Kind};
use ade_core::activity::{LIMIT, entries, summary};

use crate::session::{self, Session};
use crate::store::{SessionMeta, Store, read_records};
use crate::ui::{self, TEXT, Variant};

pub enum ActivityEvent {
    Open(String),
    MarkRead(Vec<String>),
    Archive(Vec<String>),
    Close,
}

impl EventEmitter<ActivityEvent> for ActivityPage {}

pub struct ActivityPage {
    store: Rc<RefCell<Store>>,
    entries: Vec<Entry>,
    loaded: bool,
    /// The entry the detail pane shows.
    shown: Option<String>,
    /// Entries picked with cmd-click or shift-click, in the order picked.
    selected: Vec<String>,
    _load: Task<()>,
}

impl ActivityPage {
    pub fn new(store: Rc<RefCell<Store>>) -> ActivityPage {
        ActivityPage { store, entries: Vec::new(), loaded: false, shown: None, selected: Vec::new(), _load: Task::ready(()) }
    }

    /// Reads the feed again: open sessions from their records, the others from their logs off the UI thread.
    pub fn refresh(&mut self, open: &[Entity<Session>], cx: &mut Context<ActivityPage>) {
        let store = self.store.borrow();
        let metas: Vec<SessionMeta> = store.sessions().into_iter().filter(|meta| !meta.archived).take(LIMIT).collect();
        let waiting = session::waiting(&store, open, cx);
        let root = store.root.clone();
        let mut summaries = HashMap::new();
        let mut logs = Vec::new();
        for meta in &metas {
            match open.iter().map(|session| session.read(cx)).find(|session| session.meta.id == meta.id) {
                Some(session) => drop(summaries.insert(meta.id.clone(), summary(&session.records))),
                None => logs.push((meta.id.clone(), store.session_log(&meta.id))),
            }
        }
        drop(store);
        let read = cx.background_spawn(async move { logs.into_iter().map(|(id, path)| (id, summary(&read_records(&path)))).collect::<Vec<_>>() });
        self._load = cx.spawn(async move |this, cx| {
            summaries.extend(read.await);
            let _ = this.update(cx, |this, cx| {
                this.entries = entries(&metas, &waiting, &summaries, &root);
                let listed = |id: &String| this.entries.iter().any(|entry| entry.id == *id);
                this.selected.retain(listed);
                this.shown = this.shown.take().filter(listed).or_else(|| this.entries.first().map(|entry| entry.id.clone()));
                this.loaded = true;
                cx.notify();
            });
        });
    }

    #[cfg(test)]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A plain click shows the entry and drops the selection; cmd-click (ctrl-click off macOS) picks or unpicks it, shift-click picks the
    /// entries from the last one picked.
    fn click(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<ActivityPage>) {
        if !modifiers.secondary(cx) && !modifiers.shift {
            self.selected.clear();
            self.shown = Some(id.to_string());
            return cx.notify();
        }
        let order: Vec<&str> = self.entries.iter().map(|entry| entry.id.as_str()).collect();
        if let Some(shown) = self.shown.clone().filter(|shown| self.selected.is_empty() && shown != id) {
            self.selected.push(shown);
        }
        let anchor = self.selected.last().and_then(|last| order.iter().position(|row| row == last));
        match (modifiers.shift, anchor, order.iter().position(|row| *row == id)) {
            (true, Some(from), Some(to)) => {
                for row in &order[from.min(to)..=from.max(to)] {
                    if !self.selected.iter().any(|picked| picked == row) {
                        self.selected.push(row.to_string());
                    }
                }
            }
            _ => match self.selected.iter().position(|row| row == id) {
                Some(at) => drop(self.selected.remove(at)),
                None => self.selected.push(id.to_string()),
            },
        }
        cx.notify();
    }

    fn render_row(&self, entry: &Entry, cx: &mut Context<ActivityPage>) -> ListItem {
        let theme = cx.theme();
        let meta = self.store.borrow().session(&entry.id).unwrap_or_default();
        let project = crate::ui::projects::label_of(meta.project(), &self.store.borrow().root);
        let kind_color = match entry.kind {
            Kind::NeedsYou => theme.warning,
            Kind::Failed => theme.danger,
            Kind::Finished | Kind::NewWorktree => theme.muted_foreground,
        };
        let dot = div().flex_none().size_2().rounded_full().when(entry.unread, |this| this.bg(theme.primary));
        let title = h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().truncate().text_size(TEXT).when(entry.unread, |this| this.font_semibold()).child(crate::ui::sidebar::title(&meta)))
            .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(crate::ui::sidebar::ago(entry.at)));
        let line = h_flex()
            .gap_1()
            .text_xs()
            .child(div().flex_none().text_color(kind_color).child(entry.kind.label()))
            .child(div().min_w_0().truncate().text_color(theme.muted_foreground).child(format!("in {project}")));
        let preview = entry.reply.lines().find(|line| !line.trim().is_empty()).map(|line| div().min_w_0().truncate().text_xs().text_color(theme.muted_foreground).child(line.to_string()));
        let id = entry.id.clone();
        let label = format!("{}, {}{}", crate::ui::sidebar::title(&meta), entry.kind.label(), if entry.unread { ", unread" } else { "" });
        ListItem::new(SharedString::from(format!("activity-{}", entry.id)))
            .selected(self.shown.as_deref() == Some(entry.id.as_str()) || self.selected.contains(&entry.id))
            .accessibility_label(label)
            .py_1()
            .child(h_flex().items_start().gap_2().child(div().pt_1p5().child(dot)).child(v_flex().flex_1().min_w_0().child(title).child(line).children(preview)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.click(&id, event.modifiers(), cx)))
    }

    fn render_detail(&self, cx: &mut Context<ActivityPage>) -> AnyElement {
        let theme = cx.theme();
        let Some(entry) = self.shown.as_ref().and_then(|shown| self.entries.iter().find(|entry| entry.id == *shown)) else {
            return div().into_any_element();
        };
        let meta = self.store.borrow().session(&entry.id).unwrap_or_default();
        let project = crate::ui::projects::label_of(meta.project(), &self.store.borrow().root);
        let reply = if entry.reply.is_empty() { div().text_color(theme.muted_foreground).child("No reply yet.") } else { div().child(entry.reply.clone()) };
        let open = entry.id.clone();
        v_flex()
            .id("activity-detail")
            .flex_1()
            .min_w_0()
            .max_h_full()
            .overflow_y_scroll()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_lg().font_semibold().child(crate::ui::sidebar::title(&meta)))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{} in {project}, {}", entry.kind.label(), crate::ui::sidebar::ago(entry.at)))),
                    )
                    .child(ui::button("open-from-activity", Variant::Secondary, "Open session").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::Open(open.clone()))))),
            )
            .child(reply.text_size(TEXT))
            .into_any_element()
    }
}

impl Render for ActivityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ActivityPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let unread: Vec<String> = self.entries.iter().filter(|entry| entry.unread && entry.kind != Kind::NeedsYou).map(|entry| entry.id.clone()).collect();
        let mut header = ui::page_header("Activity");
        if self.selected.is_empty() {
            header = header.child(
                ui::button("mark-all-read", Variant::Secondary, "Mark all read").disabled(unread.is_empty()).on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::MarkRead(unread.clone())))),
            );
        } else {
            let (read, archive) = (self.selected.clone(), self.selected.clone());
            header = header
                .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{} selected", self.selected.len())))
                .child(ui::button("mark-selected-read", Variant::Secondary, "Mark read").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::MarkRead(read.clone())))))
                .child(ui::button("archive-from-activity", Variant::Secondary, "Archive").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::Archive(archive.clone())))))
                .child(ui::button("clear-activity-selection", Variant::Ghost, "Clear selection").on_click(cx.listener(|this, _, _, cx| {
                    this.selected.clear();
                    cx.notify();
                })));
        }
        header = header.child(ui::button("close-activity", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ActivityEvent::Close))));
        let body = if self.loaded && self.entries.is_empty() {
            div()
                .flex_1()
                .child(ui::EmptyState::new("activity-empty", IconName::Inbox, "No activity yet").description("Finished turns, agents waiting on you and new worktrees show here."))
                .into_any_element()
        } else {
            let rows: Vec<ListItem> = self.entries.iter().map(|entry| self.render_row(entry, cx)).collect();
            h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .gap_4()
                .child(v_flex().id("activity-list").w(px(320.)).flex_none().max_h_full().overflow_y_scroll().gap_0p5().children(rows))
                .child(self.render_detail(cx))
                .into_any_element()
        };
        v_flex().id("activity-page").size_full().p_4().gap_4().child(header).child(body)
    }
}
