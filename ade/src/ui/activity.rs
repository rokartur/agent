//! The activity page: each session's latest finished turn, request waiting on the user or new worktree, newest first,
//! with the reply it left. A view over the index, `session::waiting` and the session logs; it keeps no data of its own.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::base::Disableable as _;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Event, Record};
use crate::session::{self, Attention, Session};
use crate::store::{SessionMeta, Store, read_records};
use crate::ui::arc::{self, TEXT, Variant};

/// shortcut: each refresh reads the logs of the newest 100 sessions for their replies; keep the reply in the index if
/// that turns out slow.
const LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NeedsYou,
    Finished,
    Failed,
    NewWorktree,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::NeedsYou => "Needs you",
            Kind::Finished => "Finished",
            Kind::Failed => "Failed",
            Kind::NewWorktree => "New worktree",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub at: u64,
    pub unread: bool,
    pub reply: String,
}

/// What a session's records give the feed: when its last turn ended, the last reply, and when the session began.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    ended: Option<u64>,
    reply: String,
    started: Option<u64>,
}

/// The reply is the last unbroken run of agent text: a tool call or thought before it ends it, and a prompt after it
/// leaves none.
pub fn summary(records: &[Record]) -> Summary {
    let ended = records.iter().rev().find(|record| matches!(record.event, Event::TurnEnd { .. })).map(|record| record.at);
    let mut chunks = Vec::new();
    for record in records.iter().rev() {
        match &record.event {
            Event::AgentText { text } => chunks.push(text.as_str()),
            Event::User { .. } => break,
            _ if !chunks.is_empty() => break,
            _ => {}
        }
    }
    chunks.reverse();
    Summary { ended, reply: chunks.concat().trim().to_string(), started: records.first().map(|record| record.at) }
}

/// The feed, newest first: a session waiting on a request, else its last finished turn, else its new worktree. A session
/// with none of these, or archived, has no entry. Unread is what the bell shows.
pub fn entries(metas: &[SessionMeta], waiting: &[(String, Attention)], summaries: &HashMap<String, Summary>, root: &Path) -> Vec<Entry> {
    let mut entries = Vec::new();
    for meta in metas.iter().filter(|meta| !meta.archived) {
        let attention = waiting.iter().find(|(id, _)| *id == meta.id).map(|(_, attention)| *attention);
        let summary = summaries.get(&meta.id).cloned().unwrap_or_default();
        let (kind, at) = match (attention, summary.ended) {
            (Some(Attention::NeedsYou), _) => (Kind::NeedsYou, meta.updated),
            (_, Some(ended)) if meta.failed => (Kind::Failed, ended),
            (_, Some(ended)) => (Kind::Finished, ended),
            _ if crate::ui::sidebar::in_worktree(meta, root) => (Kind::NewWorktree, summary.started.unwrap_or(meta.updated)),
            _ => continue,
        };
        entries.push(Entry { id: meta.id.clone(), kind, at, unread: attention.is_some(), reply: summary.reply });
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.at));
    entries
}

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

    /// A plain click shows the entry and drops the selection; cmd-click picks or unpicks it, shift-click picks the
    /// entries from the last one picked.
    fn click(&mut self, id: &str, modifiers: Modifiers, cx: &mut Context<ActivityPage>) {
        if !modifiers.platform && !modifiers.shift {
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
                    .child(arc::button("open-from-activity", Variant::Secondary, "Open session").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::Open(open.clone()))))),
            )
            .child(reply.text_size(TEXT))
            .into_any_element()
    }
}

impl Render for ActivityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ActivityPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let unread: Vec<String> = self.entries.iter().filter(|entry| entry.unread && entry.kind != Kind::NeedsYou).map(|entry| entry.id.clone()).collect();
        let mut header = h_flex().gap_2().child(div().flex_1().text_lg().font_semibold().child("Activity"));
        if self.selected.is_empty() {
            header = header.child(
                arc::button("mark-all-read", Variant::Secondary, "Mark all read")
                    .disabled(unread.is_empty())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::MarkRead(unread.clone())))),
            );
        } else {
            let (read, archive) = (self.selected.clone(), self.selected.clone());
            header = header
                .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{} selected", self.selected.len())))
                .child(arc::button("mark-selected-read", Variant::Secondary, "Mark read").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::MarkRead(read.clone())))))
                .child(arc::button("archive-from-activity", Variant::Secondary, "Archive").on_click(cx.listener(move |_, _, _, cx| cx.emit(ActivityEvent::Archive(archive.clone())))))
                .child(arc::button("clear-activity-selection", Variant::Ghost, "Clear selection").on_click(cx.listener(|this, _, _, cx| {
                    this.selected.clear();
                    cx.notify();
                })));
        }
        header = header.child(arc::button("close-activity", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(ActivityEvent::Close))));
        let body = if self.loaded && self.entries.is_empty() {
            div()
                .flex_1()
                .child(arc::EmptyState::new("activity-empty", IconName::Inbox, "No activity yet").description("Finished turns, agents waiting on you and new worktrees show here."))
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

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::{Entry, Kind, entries, summary};
    use crate::event::{Event, Record};
    use crate::session::Attention;
    use crate::store::SessionMeta;

    fn record(at: u64, event: Event) -> Record {
        Record { seq: at, at, event }
    }

    #[test]
    fn the_reply_is_the_last_run_of_agent_text_and_a_prompt_without_one_has_none() {
        let text = |at, text: &str| record(at, Event::AgentText { text: text.into() });
        let thought = record(3, Event::Thought { text: "between".into() });
        let end = record(6, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None });
        let turn = vec![record(1, Event::User { text: "go".into(), attachments: Vec::new() }), text(2, "Looking"), thought, text(4, "All "), text(5, "done."), end];
        assert_eq!(summary(&turn).reply, "All done.");
        assert_eq!(summary(&turn).ended, Some(6));
        let mut asked_again = turn.clone();
        asked_again.push(record(7, Event::User { text: "more".into(), attachments: Vec::new() }));
        assert_eq!(summary(&asked_again).reply, "");
    }

    #[test]
    fn the_feed_is_newest_first_with_waiting_requests_finished_turns_and_new_worktrees() {
        let root = Path::new("/home/me/.agents/app");
        let meta = |id: &str, cwd: &str, updated| SessionMeta { id: id.into(), cwd: cwd.into(), project: "/repo".into(), updated, ..SessionMeta::default() };
        let metas = vec![
            meta("asks", "/repo", 50),
            meta("done", "/repo", 40),
            SessionMeta { failed: true, ..meta("broke", "/repo", 30) },
            meta("tree", "/home/me/.agents/app/worktrees/tree", 20),
            meta("idle", "/repo", 10),
            SessionMeta { archived: true, ..meta("old", "/repo", 60) },
        ];
        let ended = |at| super::Summary { ended: Some(at), reply: format!("reply {at}"), started: Some(1) };
        let summaries = HashMap::from([("asks".to_string(), ended(5)), ("done".to_string(), ended(45)), ("broke".to_string(), ended(35)), ("old".to_string(), ended(70))]);
        let waiting = vec![("asks".to_string(), Attention::NeedsYou), ("done".to_string(), Attention::Finished)];
        let feed: Vec<(String, Kind, u64, bool)> = entries(&metas, &waiting, &summaries, root).into_iter().map(|Entry { id, kind, at, unread, .. }| (id, kind, at, unread)).collect();
        assert_eq!(
            feed,
            [("asks".into(), Kind::NeedsYou, 50, true), ("done".into(), Kind::Finished, 45, true), ("broke".into(), Kind::Failed, 35, false), ("tree".into(), Kind::NewWorktree, 20, false)]
        );
    }
}
