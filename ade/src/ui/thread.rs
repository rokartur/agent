//! The thread: one row per message, tool-call run, plan, request, divider or note, in a virtualized list that follows its end.

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::text::{CodeBlock, RangeHighlight};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Escape, InputEvent, InputState};
use gpui_kit::component::marker::{Marker, MarkerAlignment, MarkerContent, MarkerVariant};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Icon, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::event::{ConfigOption, Event, PermissionOption, PlanEntry, SUBAGENT, Tokens};
use crate::session::{Appended, SETUP_LINES, Session, SetupOutput};
use crate::store::{ToolCalls, now_ms};
use crate::ui::browser::HtmlFrame;
use crate::ui::composer::column;
use crate::ui::icons::AppIcon;
use crate::ui::{self, CONTROL_SMALL, TEXT, Tone, Variant};

/// How many lines of a tool call's output its detail shows: the last ones.
const OUTPUT_TAIL: usize = 40;
/// A user message longer than `FOLD_AFTER` lines shows its first `FOLDED_LINES` until expanded.
const FOLD_AFTER: usize = 12;
const FOLDED_LINES: usize = 8;
/// How long a row counts as just added or just opened: the entrance plays in this window and not again when the row
/// scrolls back into view.
const ENTRANCE: Duration = Duration::from_secs(1);
/// Between rows, where a row's hover actions draw.
const ROW_GAP: Pixels = px(24.);
/// Unchanged lines kept around a diff preview's change, and the most lines the preview shows.
const DIFF_CONTEXT: usize = 2;
const DIFF_LINES: usize = 200;
/// The setup card's terminal width: wider lines wrap as in a terminal of this size.
const SETUP_COLUMNS: u16 = 120;

/// A link clicked in an agent's message; markdown link handlers cannot hold the view, so it travels as an action.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = thread, no_json)]
pub struct OpenLink {
    pub url: SharedString,
}

/// "Open diff" on a file the agent changed: the diff pane jumps to `path`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = thread, no_json)]
pub struct OpenDiff {
    pub path: SharedString,
}

actions!(thread, [FindInThread, ScrollUp, ScrollDown, ScrollToTop, ScrollToBottom]);

/// What the thread asks of the window: a draft for the composer, or another session to open.
#[derive(Clone)]
pub enum ThreadEvent {
    Draft(String),
    OpenSession(String),
    /// Show this subagent call's timeline in the right panel.
    OpenSubagent(String),
    /// A new session with the first `turns` turns, in a new worktree: a copy of them, or a summary; `quote` drafts.
    Fork {
        turns: usize,
        summary: bool,
        quote: Option<String>,
    },
    /// A copy of the first `turns` turns beside the thread that reports back to none; `quote` drafts.
    SideChat {
        turns: usize,
        quote: Option<String>,
    },
    /// A prompt arrived: the window moves the composer from the middle to the bottom.
    Prompted,
}

impl EventEmitter<ThreadEvent> for ThreadView {}

pub struct ThreadView {
    pub rows: Vec<Row>,
    pub scroller: Entity<MessageScrollerState>,
    pub session: Entity<Session>,
    clock: Entity<Clock>,
    /// Mechanic 2: streamed text the row at `.0` has not shown yet.
    backlog: Option<(usize, String)>,
    revealing: bool,
    /// The first row a batch of events inserted, so the list re-lays out from there.
    changed_from: usize,
    /// The rows a live event added and the row last opened, with when: what fades in.
    added: Option<(Range<usize>, Instant)>,
    opened: Option<(usize, Instant)>,
    /// The pickers as last seen, so a changed mode or model gets a divider.
    config: Vec<ConfigOption>,
    /// The session's cost so far, so each footer shows its own turn's part.
    cost: Option<f64>,
    /// The image the lightbox shows, and whether at its own size rather than fit to the window.
    lightbox: Option<(Arc<Image>, bool)>,
    /// The HTML row whose mini player was closed; a newer render brings it back.
    mini_closed: Option<usize>,
    tool_calls: ToolCalls,
    find: Option<Find>,
    /// The session's folder is gone: the banner at the end offers another.
    missing: bool,
    /// Text selected in a reply row, which the selection toolbar under it quotes, forks or takes to a side chat.
    selection: Option<(usize, String)>,
    /// The pid of the `say` process reading a row aloud.
    reading: Option<u32>,
    pub focus: FocusHandle,
    _appended: Subscription,
    _setup_output: Subscription,
}

pub enum Row {
    User {
        text: SharedString,
        attachments: Vec<String>,
        open: bool,
    },
    Text {
        markdown: Entity<TextViewState>,
        source: String,
    },
    Thought {
        text: String,
        open: bool,
    },
    Image {
        image: Arc<Image>,
    },
    Tools {
        calls: Vec<Call>,
        open: bool,
    },
    /// A child session's final reply.
    Report {
        session: String,
        title: SharedString,
        markdown: Entity<TextViewState>,
        source: String,
    },
    /// What started a turn or was kept for the next prompt: a watch's event or a schedule.
    Trigger {
        kind: String,
        text: SharedString,
        context: bool,
    },
    /// The agent asks to link the session to a pull request or an issue; `answer` once the user picked.
    LinkRequest {
        kind: String,
        number: u64,
        answer: Option<bool>,
    },
    /// A coordinator's decision gate.
    Gate {
        markdown: Entity<TextViewState>,
        source: String,
    },
    /// A provider's subagent: the call that started it and the calls it made, its timeline.
    Subagent {
        call: Call,
        steps: Vec<Call>,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
    Permission {
        request: Value,
        title: SharedString,
        options: Vec<PermissionOption>,
        tool: Value,
        answer: Option<SharedString>,
    },
    /// `choices` is set when the question is one choice the row can answer itself; `proposal` when it also has a body,
    /// such as a plan, which the row offers to edit.
    Question {
        request: Value,
        message: Entity<TextViewState>,
        field: String,
        choices: Vec<(String, String)>,
        proposal: bool,
        answer: Option<SharedString>,
    },
    Divider {
        text: SharedString,
    },
    Note {
        text: SharedString,
    },
    Banner {
        text: SharedString,
        rate_limit: bool,
    },
    Footer {
        footer: Entity<TurnFooter>,
    },
    Html {
        frame: Entity<HtmlFrame>,
        source: String,
    },
}

/// The find bar: its query, each match as its row and its byte range in the row's find text, and the one shown.
struct Find {
    input: Entity<InputState>,
    matches: Vec<(usize, Range<usize>)>,
    at: usize,
    /// The markdown rows whose matches are painted, to clear when the matches move away or find closes.
    painted: Vec<usize>,
    _input: Subscription,
}

/// The minimap rail being dragged; it draws nothing under the pointer.
struct RailDrag;

impl Render for RailDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<RailDrag>) -> impl IntoElement {
        div()
    }
}

pub struct Call {
    id: String,
    title: String,
    kind: String,
    status: String,
    input: Value,
    content: Vec<Value>,
    output: Option<Value>,
    open: bool,
}

impl ThreadView {
    pub fn new(session: Entity<Session>, tool_calls: ToolCalls, window: &mut Window, cx: &mut Context<ThreadView>) -> ThreadView {
        let appended = cx.subscribe_in(&session, window, |this, session, Appended(range), window, cx| {
            let events: Vec<(u64, Event)> = session.read(cx).records[range.clone()].iter().map(|record| (record.at, record.event.clone())).collect();
            let before = this.rows.len();
            let missing = session.read(cx).folder_missing();
            // The missing-folder banner and the minimap change only with the first row and with each prompt.
            let prompted = events.iter().any(|(_, event)| matches!(event, Event::User { .. }));
            if before == 0 || missing != this.missing || prompted {
                this.missing = missing;
                cx.notify();
            }
            this.changed_from = before;
            for (at, event) in events {
                this.apply(at, event, true, cx);
            }
            let start = this.changed_from.min(before);
            let count = this.rows.len() - start;
            if this.rows.len() > before {
                this.added = Some((start..start + this.rows.len() - before, Instant::now()));
            }
            this.scroller.update(cx, |scroller, cx| scroller.splice(start..before, count, cx));
            if prompted {
                cx.emit(ThreadEvent::Prompted);
            }
            if this.backlog.is_some() && !this.revealing {
                this.revealing = true;
                cx.on_next_frame(window, |this, window, cx| this.reveal(window, cx));
            }
        });
        let setup_output = cx.subscribe(&session, |_, _, _: &SetupOutput, cx| cx.notify());
        let clock = cx.new(|_| Clock { second: 0, armed: Cell::new(false) });
        let records: Vec<(u64, u64, Event)> = session.read(cx).records.iter().map(|record| (record.seq, record.at, record.event.clone())).collect();
        let seen = session.read(cx).meta.seen;
        let missing = session.read(cx).folder_missing();
        let mut view = ThreadView {
            rows: Vec::new(),
            scroller: cx.new(|cx| MessageScrollerState::new(0, cx)),
            session,
            clock,
            backlog: None,
            revealing: false,
            changed_from: 0,
            added: None,
            opened: None,
            config: Vec::new(),
            cost: None,
            lightbox: None,
            mini_closed: None,
            reading: None,
            tool_calls,
            find: None,
            missing,
            selection: None,
            focus: cx.focus_handle(),
            _appended: appended,
            _setup_output: setup_output,
        };
        let mut marked = false;
        for (seq, at, event) in records {
            let shows = matches!(
                event,
                Event::User { .. }
                    | Event::AgentText { .. }
                    | Event::AgentImage { .. }
                    | Event::AgentHtml { .. }
                    | Event::ToolCall { .. }
                    | Event::Permission { .. }
                    | Event::Question { .. }
                    | Event::Error { .. }
            );
            if !marked && shows && seen.is_some_and(|seen| seq > seen) {
                marked = true;
                view.push(Row::Divider { text: "New since your last visit".into() }, cx);
            }
            view.apply(at, event, false, cx);
        }
        let count = view.rows.len();
        view.scroller.update(cx, |scroller, cx| scroller.reset(count, cx));
        view
    }

    /// Adds `event` to the rows, then a row for each HTML resource in a tool call's content.
    fn apply(&mut self, at: u64, event: Event, live: bool, cx: &mut Context<ThreadView>) {
        let content = match &event {
            Event::ToolCall { content, .. } | Event::ToolUpdate { content: Some(content), .. } => content.as_slice(),
            _ => &[],
        };
        let frames: Vec<Event> = content.iter().filter_map(|item| crate::event::html_resource(&item["content"])).collect();
        self.apply_one(at, event, live, cx);
        for frame in frames {
            self.apply_one(at, frame, live, cx);
        }
    }

    /// `live` text is revealed at a steady pace; stored text shows at once.
    fn apply_one(&mut self, at: u64, event: Event, live: bool, cx: &mut Context<ThreadView>) {
        let tail = self.tail(cx);
        let last = tail.checked_sub(1);
        match event {
            Event::AgentText { text } => {
                if let Some(last) = last.filter(|last| matches!(self.rows[*last], Row::Text { .. })) {
                    return self.stream(last, &text, live, cx);
                }
                let markdown = cx.new(|cx| TextViewState::markdown("", cx).selectable(true));
                self.push(Row::Text { markdown, source: String::new() }, cx);
                self.stream(tail, &text, live, cx);
            }
            Event::User { text, attachments } => self.push(Row::User { text: text.into(), attachments, open: false }, cx),
            Event::Thought { text } => match last.map(|last| &mut self.rows[last]) {
                Some(Row::Thought { text: shown, .. }) => {
                    shown.push_str(&text);
                    self.remeasure(last.expect("a last row"), cx);
                }
                _ => self.push(Row::Thought { text, open: false }, cx),
            },
            Event::AgentImage { mime, data } => {
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()) else { return };
                let Some(format) = ImageFormat::from_mime_type(&mime) else { return };
                self.push(Row::Image { image: Arc::new(Image::from_bytes(format, bytes)) }, cx);
            }
            // A tool call's update repeats its content, and with it the frame.
            Event::AgentHtml { html, .. } => {
                if self.rows.iter().any(|row| matches!(row, Row::Html { source, .. } if *source == html)) {
                    return;
                }
                let frame = cx.new(|_| HtmlFrame::new(html.clone()));
                self.push(Row::Html { frame, source: html }, cx);
            }
            Event::ToolCall { id, title, kind, status, input, content, parent, .. } => {
                let call = Call { id, title, kind, status, input, content, output: None, open: false };
                if call.kind == SUBAGENT {
                    return self.push(Row::Subagent { call, steps: Vec::new() }, cx);
                }
                let owner = self.rows.iter().rposition(|row| matches!(row, Row::Subagent { call, .. } if !parent.is_empty() && call.id == parent));
                if let Some(ix) = owner {
                    if let Row::Subagent { steps, .. } = &mut self.rows[ix] {
                        steps.push(call);
                    }
                    return self.remeasure(ix, cx);
                }
                match last.map(|last| &mut self.rows[last]) {
                    Some(Row::Tools { calls, .. }) => {
                        calls.push(call);
                        self.remeasure(last.expect("a last row"), cx);
                    }
                    _ => self.push(Row::Tools { calls: vec![call], open: false }, cx),
                }
            }
            Event::ToolUpdate { id, status, title, content, output, input } => {
                let found = self.rows.iter_mut().enumerate().rev().find_map(|(ix, row)| match row {
                    Row::Tools { calls, .. } => calls.iter_mut().find(|call| call.id == id).map(|call| (ix, call)),
                    Row::Subagent { call, steps } => std::iter::once(call).chain(steps.iter_mut()).find(|call| call.id == id).map(|call| (ix, call)),
                    _ => None,
                });
                // `agent acp` closes an edit hook's check with an update of no call; its permission card has the answer.
                let Some((ix, call)) = found else { return };
                call.status = status.unwrap_or(std::mem::take(&mut call.status));
                call.input = input.unwrap_or(std::mem::take(&mut call.input));
                call.title = title.unwrap_or(std::mem::take(&mut call.title));
                call.content = content.unwrap_or(std::mem::take(&mut call.content));
                call.output = output.or(call.output.take());
                self.remeasure(ix, cx);
            }
            Event::Plan { entries } => match self.rows.iter().position(|row| matches!(row, Row::Plan { .. })) {
                Some(ix) => {
                    self.rows[ix] = Row::Plan { entries };
                    self.remeasure(ix, cx);
                }
                None => self.push(Row::Plan { entries }, cx),
            },
            Event::Permission { request, title, options, tool } => self.push(Row::Permission { request, title: title.into(), options, tool, answer: None }, cx),
            Event::Question { request, message, schema } => {
                let (field, choices) = single_choice(&schema).unwrap_or_default();
                let proposal = choices.len() >= 2 && message.trim().lines().count() > 1;
                let message = cx.new(|cx| TextViewState::markdown(&message, cx).selectable(true));
                self.push(Row::Question { request, message, field, choices, proposal, answer: None }, cx);
            }
            Event::Answered { request, answer } => {
                let ix = self.rows.iter().rposition(|row| matches!(row, Row::Permission { request: asked, .. } | Row::Question { request: asked, .. } if *asked == request));
                let Some(ix) = ix else { return };
                match &mut self.rows[ix] {
                    Row::Permission { answer: shown, options, .. } => *shown = Some(answer_label(&answer, options).into()),
                    Row::Question { answer: shown, .. } => *shown = Some(answer_label(&answer, &[]).into()),
                    _ => {}
                }
                self.remeasure(ix, cx);
            }
            Event::Notice { text } => {
                let prompted = self.rows.iter().any(|row| matches!(row, Row::User { .. }));
                match last.map(|last| &mut self.rows[last]) {
                    // Before the first prompt the worktree's steps share one status line, as in T3 Code.
                    Some(Row::Note { text: shown }) if !prompted => {
                        *shown = text.into();
                        self.remeasure(last.expect("a last row"), cx);
                    }
                    _ => self.push(Row::Note { text: text.into() }, cx),
                }
            }
            Event::Compacted => {
                self.push(Row::Divider { text: "Compacted the conversation".into() }, cx);
                if let Some(footer) = self.open_footer(cx) {
                    footer.update(cx, |footer, _| footer.compacted = true);
                }
            }
            Event::Error { text } => {
                let rate_limit = is_rate_limit(&text);
                self.push(Row::Banner { text: text.into(), rate_limit }, cx);
            }
            Event::Mode { id } => {
                let options = crate::event::with_mode(&self.config, &id);
                self.apply(at, Event::Config { options }, live, cx);
            }
            Event::Config { options } => {
                for text in config_changes(&self.config, &options) {
                    self.push(Row::Divider { text: text.into() }, cx);
                }
                self.config = options;
            }
            // The agent's own copy of the conversation replaces ADE's, which holds only the prompts ADE typed into a TUI.
            Event::Replay => {
                (self.rows, self.backlog, self.changed_from) = (Vec::new(), None, 0);
            }
            Event::Started { resumed: true, .. } => self.push(Row::Divider { text: "Resumed the agent's session".into() }, cx),
            Event::Usage { cost, .. } => self.cost = cost.or(self.cost),
            Event::TurnStart => {
                let clock = self.clock.clone();
                let cost_before = self.cost;
                let start = self.tail(cx);
                let footer = cx.new(|_| TurnFooter { started: at, start, ended: None, tokens: None, cost: None, cost_before, compacted: false, clock });
                self.push(Row::Footer { footer }, cx);
            }
            Event::TurnEnd { stop_reason, tokens } => {
                self.flush(cx);
                let cost = self.cost;
                if let Some(footer) = self.open_footer(cx) {
                    footer.update(cx, |footer, cx| {
                        footer.ended = Some((at, stop_reason));
                        footer.tokens = tokens;
                        footer.cost = cost.map(|cost| cost - footer.cost_before.unwrap_or(0.));
                        cx.notify();
                    });
                    // As in T3 Code, the ended turn is headed by its "Worked for" row: it moves up from the bottom.
                    let start = footer.read(cx).start;
                    if let Some(at) = self.rows.iter().rposition(|row| matches!(row, Row::Footer { footer: shown } if *shown == footer)).filter(|at| *at > start) {
                        let row = self.rows.remove(at);
                        self.rows.insert(start, row);
                        self.changed_from = self.changed_from.min(start);
                    }
                }
            }
            // A live rewind draws the thread again from what the session keeps; a stored one is only its divider.
            Event::Rewind { .. } if live => {
                (self.rows, self.backlog, self.changed_from) = (Vec::new(), None, 0);
                let records: Vec<(u64, Event)> = self.session.read(cx).records.iter().map(|record| (record.at, record.event.clone())).collect();
                for (at, event) in records {
                    self.apply(at, event, false, cx);
                }
            }
            Event::Rewind { .. } => self.push(Row::Divider { text: "Rewound the conversation".into() }, cx),
            Event::Handoff { from, to } => self.push(Row::Divider { text: format!("Handed off from {from} to {to}").into() }, cx),
            Event::Task { name, after, .. } if after.is_empty() => self.push(Row::Divider { text: format!("Task {name}").into() }, cx),
            Event::Task { name, after, .. } => self.push(Row::Divider { text: format!("Task {name}, after {}", after.join(", ")).into() }, cx),
            Event::Decided | Event::Link { .. } => {}
            Event::Dispatched { task, .. } => self.push(Row::Divider { text: format!("Crew session started for {task}").into() }, cx),
            Event::Gate { question } => {
                let markdown = cx.new(|cx| TextViewState::markdown(&question, cx).selectable(true));
                self.push(Row::Gate { markdown, source: question }, cx);
            }
            Event::Report { session, title, text } => {
                let markdown = cx.new(|cx| TextViewState::markdown(&text, cx).selectable(true));
                self.push(Row::Report { session, title: title.into(), markdown, source: text }, cx);
            }
            Event::Woke { kind, text, context } => self.push(Row::Trigger { kind, text: text.into(), context }, cx),
            Event::LinkRequest { kind, number } => self.push(Row::LinkRequest { kind, number, answer: None }, cx),
            Event::LinkAnswered { kind, number, linked } => {
                let ix = self.rows.iter().rposition(|row| matches!(row, Row::LinkRequest { kind: asked, number: n, .. } if *asked == kind && *n == number));
                let Some(ix) = ix else { return };
                if let Row::LinkRequest { answer, .. } = &mut self.rows[ix] {
                    *answer = Some(linked);
                }
                self.remeasure(ix, cx);
            }
            Event::Commands { .. } | Event::Limits { .. } | Event::Title { .. } | Event::Started { .. } | Event::Wrote { .. } => {}
        }
    }

    /// The footer of the turn still running, if one is.
    fn open_footer(&self, cx: &App) -> Option<Entity<TurnFooter>> {
        self.rows.iter().rev().find_map(|row| match row {
            Row::Footer { footer } if footer.read(cx).ended.is_none() => Some(footer.clone()),
            _ => None,
        })
    }

    /// Where a new row goes: last, or before the footer of the turn still running.
    fn tail(&self, cx: &App) -> usize {
        match self.rows.last() {
            Some(Row::Footer { footer }) if footer.read(cx).ended.is_none() => self.rows.len() - 1,
            _ => self.rows.len(),
        }
    }

    fn push(&mut self, row: Row, cx: &mut Context<ThreadView>) {
        self.flush(cx);
        let tail = self.tail(cx);
        self.rows.insert(tail, row);
        self.changed_from = self.changed_from.min(tail);
    }

    fn remeasure(&self, ix: usize, cx: &mut Context<ThreadView>) {
        self.scroller.update(cx, |scroller, cx| scroller.remeasure_items(ix..ix + 1, cx));
    }

    /// Appends `text` to the text row `ix`: at once when stored, or into the backlog the reveal drains.
    fn stream(&mut self, ix: usize, text: &str, live: bool, cx: &mut Context<ThreadView>) {
        if !live {
            return self.show(ix, text, cx);
        }
        match &mut self.backlog {
            Some((row, backlog)) if *row == ix => backlog.push_str(text),
            _ => self.backlog = Some((ix, text.to_string())),
        }
    }

    fn show(&mut self, ix: usize, text: &str, cx: &mut Context<ThreadView>) {
        if let Row::Text { markdown, source } = &mut self.rows[ix] {
            source.push_str(text);
            markdown.update(cx, |markdown, cx| markdown.push_str(text, cx));
        }
    }

    /// Shows every streamed byte at once, before another row goes in or the turn ends.
    fn flush(&mut self, cx: &mut Context<ThreadView>) {
        let Some((ix, backlog)) = self.backlog.take() else { return };
        self.show(ix, &backlog, cx);
        self.remeasure(ix, cx);
    }

    /// Mechanic 2: one step of the paced reveal per frame, an eighth of what waits and at least 24 bytes.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<ThreadView>) {
        let Some((ix, backlog)) = &mut self.backlog else {
            self.revealing = false;
            return;
        };
        let mut take = (backlog.len() / 8).max(24).min(backlog.len());
        while !backlog.is_char_boundary(take) {
            take += 1;
        }
        let shown: String = backlog.drain(..take).collect();
        let ix = *ix;
        if backlog.is_empty() {
            self.backlog = None;
        }
        self.show(ix, &shown, cx);
        self.remeasure(ix, cx);
        if self.backlog.is_some() {
            cx.on_next_frame(window, |this, window, cx| this.reveal(window, cx));
        } else {
            self.revealing = false;
        }
    }

    /// Mechanic 10: the clicked trigger keeps its y in the first painted frame. The list stops following its end, so
    /// rows growing below the trigger push nothing above it.
    pub fn toggle(&mut self, ix: usize, call: Option<usize>, cx: &mut Context<ThreadView>) {
        match (&mut self.rows[ix], call) {
            (Row::Tools { open, .. } | Row::Thought { open, .. } | Row::User { open, .. }, None) => *open = !*open,
            (Row::Tools { calls, .. }, Some(call)) => calls[call].open = !calls[call].open,
            _ => return,
        }
        self.opened = Some((ix, Instant::now()));
        self.scroller.update(cx, |scroller, cx| {
            let top = scroller.logical_scroll_top();
            scroller.remeasure_items(ix..ix + 1, cx);
            scroller.scroll_to_offset(top, cx);
        });
        cx.notify();
    }

    #[cfg(test)]
    pub fn tool_calls(&self) -> ToolCalls {
        self.tool_calls
    }

    pub fn set_tool_calls(&mut self, tool_calls: ToolCalls, cx: &mut Context<ThreadView>) {
        self.tool_calls = tool_calls;
        let count = self.rows.len();
        self.scroller.update(cx, |scroller, cx| scroller.remeasure_items(0..count, cx));
        cx.notify();
    }

    /// Whether the tool-call setting hides row `ix` entirely.
    fn hidden(&self, ix: usize) -> bool {
        match &self.rows[ix] {
            Row::Tools { calls, .. } => match self.tool_calls {
                ToolCalls::All => false,
                ToolCalls::Failed => !calls.iter().any(|call| call.status == "failed"),
                ToolCalls::None | ToolCalls::Zen => true,
            },
            Row::Thought { .. } | Row::Plan { .. } => self.tool_calls == ToolCalls::Zen,
            _ => false,
        }
    }

    /// `mod+f`: the find bar, focused, or focused again when it is open.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<ThreadView>) {
        if let Some(find) = &self.find {
            return find.input.update(cx, |input, cx| input.focus(window, cx));
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in thread"));
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                let matches = this.search(&input.read(cx).value(), cx);
                if let Some(find) = &mut this.find {
                    (find.matches, find.at) = (matches, 0);
                }
                this.show_match(cx);
            }
            InputEvent::PressEnter { shift, .. } => this.step_find(if *shift { -1 } else { 1 }, cx),
            _ => {}
        });
        self.find = Some(Find { input, matches: Vec::new(), at: 0, painted: Vec::new(), _input: subscription });
        cx.notify();
    }

    fn step_find(&mut self, by: isize, cx: &mut Context<ThreadView>) {
        let Some(find) = &mut self.find else { return };
        if find.matches.is_empty() {
            return;
        }
        let previous = find.matches[find.at].0;
        find.at = (find.at as isize + by).rem_euclid(find.matches.len() as isize) as usize;
        self.remeasure(previous, cx);
        self.show_match(cx);
    }

    /// Each ASCII-case-insensitive match of `query` in the rows shown, from the top.
    fn search(&self, query: &str, cx: &App) -> Vec<(usize, Range<usize>)> {
        // ASCII-only lowering keeps every byte offset, so a match in the lowered text is a range of the text itself.
        let query = query.to_ascii_lowercase();
        let mut matches = Vec::new();
        if query.is_empty() {
            return matches;
        }
        for ix in (0..self.rows.len()).filter(|ix| !self.hidden(*ix)) {
            for (at, _) in self.find_text(ix, cx).to_ascii_lowercase().match_indices(&query) {
                matches.push((ix, at..at + query.len()));
            }
        }
        matches
    }

    /// The text of row `ix` that find searches and paints: a markdown row's as rendered, the others' as `row_text`.
    fn find_text(&self, ix: usize, cx: &App) -> String {
        match &self.rows[ix] {
            Row::Text { markdown, .. } => markdown.read(cx).rendered_text().as_str().to_string(),
            _ => self.row_text(ix),
        }
    }

    /// Scrolls to the match shown, opening its row when folded, and paints the matches of the markdown rows.
    fn show_match(&mut self, cx: &mut Context<ThreadView>) {
        if let Some((ix, _)) = self.current_match() {
            if let Row::User { open, .. } | Row::Thought { open, .. } = &mut self.rows[ix] {
                *open = true;
            }
            self.scroller.update(cx, |scroller, cx| {
                scroller.remeasure_items(ix..ix + 1, cx);
                scroller.scroll_to_item(ix, cx);
            });
        }
        self.paint_matches(cx);
        cx.notify();
    }

    fn paint_matches(&mut self, cx: &mut Context<ThreadView>) {
        let Some(find) = &mut self.find else { return };
        let (current, other) = (cx.theme().warning.opacity(0.6), cx.theme().warning.opacity(0.25));
        let mut highlights: Vec<(usize, Vec<RangeHighlight>)> = find.painted.drain(..).map(|ix| (ix, Vec::new())).collect();
        for (n, (ix, range)) in find.matches.iter().enumerate() {
            if !matches!(self.rows[*ix], Row::Text { .. }) {
                continue;
            }
            let highlight = RangeHighlight::new(range.clone(), if n == find.at { current } else { other });
            match highlights.iter_mut().find(|(row, _)| row == ix) {
                Some((_, row)) => row.push(highlight),
                None => highlights.push((*ix, vec![highlight])),
            }
        }
        for (ix, row) in highlights {
            let Row::Text { markdown, .. } = &self.rows[ix] else { continue };
            if !row.is_empty() {
                find.painted.push(ix);
            }
            // A range the text streamed past is refused; the next search finds it again.
            markdown.update(cx, |markdown, cx| _ = markdown.set_range_highlights(row, cx));
        }
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<ThreadView>) {
        let shown = self.current_match();
        if let Some(find) = &mut self.find {
            find.matches.clear();
        }
        self.paint_matches(cx);
        self.find = None;
        if let Some((ix, _)) = shown {
            self.remeasure(ix, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn current_match(&self) -> Option<(usize, Range<usize>)> {
        self.find.as_ref().and_then(|find| find.matches.get(find.at).cloned())
    }

    /// `text`, the start of row `ix`'s find text, with the matches inside it painted.
    fn painted(&self, ix: usize, text: SharedString, cx: &App) -> StyledText {
        let (current, other) = (cx.theme().warning.opacity(0.6), cx.theme().warning.opacity(0.25));
        let len = text.len();
        let highlights = self
            .matches_in(ix)
            .into_iter()
            .filter(|(range, _)| range.end <= len)
            .map(|(range, shown)| (range, HighlightStyle { background_color: Some(if shown { current } else { other }), ..Default::default() }));
        StyledText::new(text).with_highlights(highlights)
    }

    /// The matches inside row `ix`, each with whether it is the one shown.
    fn matches_in(&self, ix: usize) -> Vec<(Range<usize>, bool)> {
        let Some(find) = &self.find else { return Vec::new() };
        find.matches.iter().enumerate().filter(|(_, (row, _))| *row == ix).map(|(n, (_, range))| (range.clone(), n == find.at)).collect()
    }

    /// The chips of the agent's `text`: its session links, and its `$name` words that name a skill of the session,
    /// so a shell variable such as `$HOME` stays text.
    fn agent_mentions(&self, text: &str, cx: &App) -> Vec<Mention> {
        let commands = &self.session.read(cx).commands;
        let skill = |name: &str| commands.iter().any(|command| command.name.strip_prefix("skill:") == Some(name));
        mentions(text)
            .into_iter()
            .filter(|mention| match mention {
                Mention::Skill(name) => skill(name),
                Mention::Session(_) => true,
                Mention::File(_) => false,
            })
            .collect()
    }

    /// The text of row `ix` that find searches.
    fn row_text(&self, ix: usize) -> String {
        match &self.rows[ix] {
            Row::User { text, .. } | Row::Divider { text } | Row::Note { text } | Row::Banner { text, .. } | Row::Trigger { text, .. } => text.to_string(),
            Row::Text { source, .. } => source.clone(),
            Row::Thought { text, .. } => text.clone(),
            Row::Tools { calls, .. } => calls.iter().map(|call| call.title.as_str()).collect::<Vec<_>>().join("\n"),
            Row::Subagent { call, steps } => std::iter::once(call).chain(steps).map(|call| call.title.as_str()).collect::<Vec<_>>().join("\n"),
            Row::Report { source, .. } | Row::Gate { source, .. } => source.clone(),
            Row::Plan { entries } => entries.iter().map(|entry| entry.content.as_str()).collect::<Vec<_>>().join("\n"),
            Row::Permission { title, .. } => title.to_string(),
            Row::Question { .. } | Row::Image { .. } | Row::Footer { .. } | Row::LinkRequest { .. } | Row::Html { .. } => String::new(),
        }
    }

    fn render_find(&self, cx: &mut Context<ThreadView>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
        let theme = cx.theme();
        let count = match find.matches.len() {
            0 if find.input.read(cx).value().is_empty() => String::new(),
            0 => "No matches".into(),
            total => format!("{} of {total}", find.at + 1),
        };
        let bar = h_flex()
            .id("find-bar")
            .test_support()
            .absolute()
            .top_2()
            .right_4()
            .gap_1()
            .p_1()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow(ui::floating_shadow(cx))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close_find(window, cx);
                cx.stop_propagation();
            }))
            .child(ui::input(&find.input).w(px(200.)).appearance(false))
            .child(div().w(px(72.)).text_xs().text_color(theme.muted_foreground).child(count))
            .child(ui::icon_button("find-previous", Variant::Ghost, IconName::ChevronUp, "Previous match").on_click(cx.listener(|this, _, _, cx| this.step_find(-1, cx))))
            .child(ui::icon_button("find-next", Variant::Ghost, IconName::ChevronDown, "Next match").on_click(cx.listener(|this, _, _, cx| this.step_find(1, cx))))
            .child(ui::icon_button("find-close", Variant::Ghost, IconName::Close, "Close find").on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))));
        Some(bar)
    }

    /// The card at the end of the thread with the setup script's last lines, while it runs.
    fn render_setup(&self, cx: &mut Context<ThreadView>) -> Option<impl IntoElement + use<>> {
        let output = &self.session.read(cx).setup_output;
        if output.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let rows = crate::ui::term::draw_lines(output, SETUP_COLUMNS, SETUP_LINES as u16, &font(theme.mono_font_family.clone()), theme.foreground);
        let lines = rows.into_iter().map(|(text, runs)| div().whitespace_nowrap().child(StyledText::new(text).with_runs(runs)));
        let card = ui::card(cx)
            .id("setup-card")
            .test_support()
            .p_3()
            .gap_2()
            .child(div().text_sm().font_semibold().child("Running the setup script"))
            .child(v_flex().p_2().rounded_md().bg(theme.muted).font_family(theme.mono_font_family.clone()).text_xs().children(lines));
        Some(v_flex().absolute().bottom_2().left_0().w_full().px_4().child(card))
    }

    /// The banner at the end of the thread while the session's folder is gone.
    fn render_missing(&self, cx: &mut Context<ThreadView>) -> impl IntoElement + use<> {
        let cwd = self.session.read(cx).meta.cwd.clone();
        let actions = h_flex()
            .gap_1()
            .child(ui::button("missing-check", Variant::Secondary, "Check again").on_click(cx.listener(|this, _, _, cx| {
                this.missing = this.session.read(cx).folder_missing();
                cx.notify();
            })))
            .child(ui::button("missing-choose", Variant::Secondary, "Choose folder").on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))));
        let banner = ui::Alert::new("missing-folder", Tone::Warning, format!("The folder {cwd} is missing. The agent cannot start there.")).title("Folder missing").child(div().pt_1().child(actions));
        div().absolute().bottom_2().left_0().w_full().px_4().child(banner)
    }

    fn choose_folder(&mut self, cx: &mut Context<ThreadView>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.first() else { return };
            let _ = this.update(cx, |this, cx| this.relocate(folder, cx));
        })
        .detach();
    }

    /// Points the session at `folder`, for a folder that went missing.
    fn relocate(&mut self, folder: &Path, cx: &mut Context<ThreadView>) {
        self.session.update(cx, |session, cx| session.move_to(folder.to_string_lossy().into_owned(), cx));
    }

    /// A rail with one tick per prompt, placed by row index; a click scrolls to that turn, a drag along it through the
    /// rows. shortcut: ticks sit at row index, not pixel offset, since the scroller measures only the rows it shows.
    fn render_minimap(&self, cx: &mut Context<ThreadView>) -> Option<impl IntoElement + use<>> {
        let turns: Vec<(usize, SharedString)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(ix, row)| match row {
                Row::User { text, .. } => Some((ix, text.lines().next().unwrap_or_default().chars().take(80).collect::<String>().into())),
                _ => None,
            })
            .collect();
        if turns.len() < 3 {
            return None;
        }
        let count = self.rows.len() as f32;
        let theme = cx.theme();
        let (tick, hover) = (theme.muted_foreground.opacity(0.5), theme.foreground);
        let ticks = turns.into_iter().map(|(ix, text)| {
            div()
                .id(("turn-tick", ix))
                .absolute()
                .top(relative(ix as f32 / count))
                .left_0()
                .w_full()
                .h_1()
                .flex()
                .items_center()
                .cursor_pointer()
                .child(div().w_full().h_px().bg(tick).hover(|this| this.bg(hover)))
                .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.scroller.update(cx, |scroller, cx| _ = scroller.scroll_to_item(ix, cx))))
        });
        let rail = div().id("minimap").test_support().absolute().top_4().bottom_4().right_4().w_3().children(ticks);
        let rail = rail.on_drag(RailDrag, |_, _, _, cx| cx.new(|_| RailDrag)).on_drag_move(cx.listener(|this, event: &DragMoveEvent<RailDrag>, _, cx| {
            let fraction = ((event.event.position.y - event.bounds.top()) / event.bounds.size.height).clamp(0., 1.);
            let ix = ((fraction * this.rows.len() as f32) as usize).min(this.rows.len().saturating_sub(1));
            this.scroller.update(cx, |scroller, cx| _ = scroller.scroll_to_item(ix, cx));
        }));
        Some(rail)
    }

    /// The newest HTML render, kept in a corner once its row scrolls above the view, so it stays in sight while the
    /// thread scrolls. Its row is not drawn then, so the one page shows in one place.
    fn render_mini_player(&self, cx: &mut Context<ThreadView>) -> Option<impl IntoElement + use<>> {
        let (ix, frame) = self.rows.iter().enumerate().rev().find_map(|(ix, row)| match row {
            Row::Html { frame, .. } => Some((ix, frame.clone())),
            _ => None,
        })?;
        if ix >= self.scroller.read(cx).logical_scroll_top().item_ix || self.mini_closed == Some(ix) {
            return None;
        }
        let theme = cx.theme();
        let bar = h_flex()
            .justify_end()
            .gap_1()
            .p_1()
            .child(ui::icon_button("mini-player-back", Variant::Ghost, IconName::ArrowUp, "Scroll to the render").on_click(cx.listener(move |this, _, _, cx| {
                this.scroller.update(cx, |scroller, cx| _ = scroller.scroll_to_item(ix, cx));
            })))
            .child(ui::icon_button("mini-player-close", Variant::Ghost, IconName::Close, "Close the mini player").on_click(cx.listener(move |this, _, _, cx| {
                this.mini_closed = Some(ix);
                cx.notify();
            })));
        let player = v_flex()
            .id("mini-player")
            .test_support()
            .absolute()
            .top_3()
            .right_10()
            .w(px(320.))
            .h(px(240.))
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(ui::floating_shadow(cx));
        Some(player.child(bar).child(div().flex_1().min_h_0().child(frame)))
    }

    fn answer(&mut self, request: Value, answer: Value, cx: &mut Context<ThreadView>) {
        self.session.update(cx, |session, cx| session.answer(request, answer, cx));
    }

    /// A session link opens that session, a document link the file in its app, a web link the browser. The agent writes
    /// these links, so any other file is only shown in the file manager and any other scheme is ignored: opening a
    /// `.command`, an app bundle or a custom URL scheme can run code.
    fn open_link(&mut self, url: &str, cx: &mut Context<ThreadView>) {
        if let Some(id) = url.strip_prefix("ade://session/") {
            return cx.emit(ThreadEvent::OpenSession(id.to_string()));
        }
        if let Some(path) = local_file(url, &self.session.read(cx).meta.cwd) {
            return if is_document(&path) { cx.open_with_system(&path) } else { cx.reveal_path(&path) };
        }
        if ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
            cx.open_url(url);
        }
    }

    /// shortcut: steps a whole row, so a row taller than the pane is skipped past; step by a line once the scroller
    /// exposes its viewport.
    fn scroll_rows(&mut self, step: isize, cx: &mut Context<ThreadView>) {
        self.scroller.update(cx, |scroller, cx| {
            let top = scroller.logical_scroll_top().item_ix.saturating_add_signed(step).min(scroller.item_count().saturating_sub(1));
            scroller.scroll_to_offset(ListOffset { item_ix: top, offset_in_item: px(0.) }, cx);
        });
    }

    fn open_lightbox(&mut self, image: Arc<Image>, window: &mut Window, cx: &mut Context<ThreadView>) {
        self.lightbox = Some((image, false));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn render_row(&self, entity: &Entity<ThreadView>, ix: usize, window: &mut Window, cx: &App) -> AnyElement {
        let theme = cx.theme();
        match &self.rows[ix] {
            Row::User { text, attachments, open } => {
                let long = text.lines().count() > FOLD_AFTER;
                let shown: SharedString = if long && !open { text.lines().take(FOLDED_LINES).collect::<Vec<_>>().join("\n").into() } else { text.clone() };
                let fold = div()
                    .id(("fold", ix))
                    .test_support()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .cursor_pointer()
                    .child(if *open { "Show less" } else { "Show more" })
                    .on_click(window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.toggle(ix, None, cx)));
                // @rokartur/ui's chat bubble: its accent mixed 11% into the surface, which the foreground at 9% matches here.
                let bubble =
                    div().max_w(relative(0.85)).px(px(12.)).py(px(7.)).rounded(theme.radius_lg).text_size(ui::BODY).line_height(relative(1.5)).bg(theme.foreground.mix_oklab(theme.background, 0.09));
                let bubble = match crate::review::prompt_comments(text) {
                    Some(comments) => bubble.child(review_card(comments, cx)),
                    None => bubble.child(self.painted(ix, shown, cx)).when(long, |this| this.child(fold)),
                };
                let chips: Vec<AnyElement> = mentions(text).into_iter().map(|mention| link_chip(mention, cx)).chain(attachments.iter().map(|path| attachment_preview(path, cx))).collect();
                v_flex()
                    .relative()
                    .items_end()
                    .gap_1()
                    .child(bubble)
                    .when(!chips.is_empty(), |this| this.child(h_flex().gap_1().flex_wrap().justify_end().children(chips)))
                    .child(hover_actions(Clipboard::new(("copy-user", ix)).value(text.clone())).right_0())
                    .into_any_element()
            }
            Row::Text { markdown, source } => {
                let chips: Vec<AnyElement> = self.agent_mentions(source, cx).into_iter().map(|mention| link_chip(mention, cx)).collect();
                let view = entity.downgrade();
                let copy = Clipboard::new(("copy-text", ix)).value_fn(move |_, cx| {
                    let Some(view) = view.upgrade() else { return SharedString::default() };
                    match view.read(cx).rows.get(ix) {
                        Some(Row::Text { source, .. }) => source.clone().into(),
                        _ => SharedString::default(),
                    }
                });
                v_flex()
                    .relative()
                    .gap_1()
                    .text_size(ui::BODY)
                    .line_height(relative(1.6))
                    .on_mouse_up(MouseButton::Left, window.listener_for(entity, move |this: &mut ThreadView, _: &MouseUpEvent, _, cx| this.note_selection(ix, cx)))
                    .child(TextView::new(markdown).code_block_actions(code_block_actions).on_link_click(|url, _, window, cx| window.dispatch_action(Box::new(OpenLink { url: url.clone() }), cx)))
                    .when(!chips.is_empty(), |this| this.child(h_flex().gap_1().flex_wrap().children(chips)))
                    .children(self.render_selection_bar(entity, ix, window))
                    .child(hover_actions(copy).left_0())
                    .into_any_element()
            }
            Row::Thought { text, open } => {
                let trigger = disclosure(
                    ("thought", ix),
                    *open,
                    None,
                    "Thinking".into(),
                    false,
                    theme.muted_foreground,
                    window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.toggle(ix, None, cx)),
                );
                v_flex()
                    .child(trigger)
                    .when(*open, |this| this.child(self.opening(ix, div().pl_5().text_size(TEXT).text_color(theme.muted_foreground).child(self.painted(ix, text.clone().into(), cx)), cx)))
                    .into_any_element()
            }
            Row::Image { image } => {
                let shown = image.clone();
                div()
                    .id(("image", ix))
                    .test_support()
                    .cursor_pointer()
                    .child(img(image.clone()).max_w(px(480.)).max_h(px(360.)).rounded(theme.radius))
                    .on_click(window.listener_for(entity, move |this: &mut ThreadView, _, window, cx| this.open_lightbox(shown.clone(), window, cx)))
                    .into_any_element()
            }
            Row::Tools { calls, open } => self.render_tools(entity, ix, calls, *open, window, cx),
            Row::Html { frame, .. } => div().w_full().h(px(360.)).child(frame.clone()).into_any_element(),
            Row::Report { session, title, markdown, .. } => {
                let id = session.clone();
                let open =
                    ui::button(("open-child", ix), Variant::Ghost, "Open").on_click(window.listener_for(entity, move |_: &mut ThreadView, _, _, cx| cx.emit(ThreadEvent::OpenSession(id.clone()))));
                ui::card(cx)
                    .gap_2()
                    .p_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .text_size(TEXT)
                            .child(Icon::new(IconName::Bot).size_4().text_color(theme.muted_foreground))
                            .child(div().flex_1().min_w_0().truncate().font_medium().child(format!("Report from {title}")))
                            .child(open),
                    )
                    .child(TextView::new(markdown))
                    .into_any_element()
            }
            Row::Trigger { kind, text, context } => {
                let (icon, lead) = match (kind.as_str(), context) {
                    ("schedule", _) => (IconName::Calendar, "Started by a schedule".to_string()),
                    (_, true) => (IconName::Inbox, format!("Kept for the next prompt ({kind})")),
                    _ => (IconName::Bell, format!("Woke on {kind}")),
                };
                h_flex()
                    .gap_2()
                    .text_size(TEXT)
                    .text_color(theme.muted_foreground)
                    .child(Icon::new(icon).size_4())
                    .child(div().flex_none().font_medium().child(lead))
                    .child(div().min_w_0().truncate().child(text.clone()))
                    .into_any_element()
            }
            Row::LinkRequest { kind, number, answer } => {
                let noun = if kind == "pr" { "pull request" } else { "issue" };
                let label = format!("The agent asks to link {noun} #{number} to this session");
                let row = h_flex().gap_2().text_size(TEXT).child(Icon::new(IconName::Github).size_4().text_color(theme.muted_foreground)).child(div().flex_1().min_w_0().child(label));
                let row = match answer {
                    Some(true) => row.child(div().text_color(theme.muted_foreground).child("Linked")),
                    Some(false) => row.child(div().text_color(theme.muted_foreground).child("Dismissed")),
                    None => {
                        let answer = |linked: bool| {
                            let kind = kind.clone();
                            let number = *number;
                            window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.session.update(cx, |session, cx| session.answer_link(&kind, number, linked, cx)))
                        };
                        row.child(ui::button(("link-request", ix), Variant::Secondary, "Link").on_click(answer(true)))
                            .child(ui::button(("dismiss-link-request", ix), Variant::Ghost, "Dismiss").on_click(answer(false)))
                    }
                };
                ui::card(cx).p_3().child(row).into_any_element()
            }
            Row::Gate { markdown, .. } => ui::card(cx)
                .gap_2()
                .p_3()
                .child(
                    h_flex()
                        .gap_2()
                        .text_size(TEXT)
                        .child(Icon::new(IconName::TriangleAlert).size_4().text_color(theme.warning))
                        .child(div().flex_1().min_w_0().font_medium().child("Needs your decision: answer in the composer")),
                )
                .child(TextView::new(markdown))
                .into_any_element(),
            Row::Subagent { call, steps } => {
                let (status, color) = match call.status.as_str() {
                    "failed" => ("failed", theme.danger),
                    "completed" => ("done", theme.muted_foreground),
                    _ => ("running", theme.muted_foreground),
                };
                let count = if steps.len() == 1 { "1 step".to_string() } else { format!("{} steps", steps.len()) };
                let id = call.id.clone();
                let open =
                    ui::button(("open-subagent", ix), Variant::Ghost, "Open").on_click(window.listener_for(entity, move |_: &mut ThreadView, _, _, cx| cx.emit(ThreadEvent::OpenSubagent(id.clone()))));
                ui::card(cx)
                    .gap_1()
                    .p_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .text_size(TEXT)
                            .child(Icon::new(IconName::Bot).size_4().text_color(theme.muted_foreground))
                            .child(div().flex_1().min_w_0().truncate().font_medium().child(call.title.clone()))
                            .child(open),
                    )
                    .child(div().text_xs().text_color(color).child(format!("Subagent, {count}, {status}")))
                    .children(report(steps).map(|report| div().text_size(TEXT).text_color(theme.muted_foreground).child(report)))
                    .into_any_element()
            }
            Row::Plan { entries } => ui::card(cx)
                .gap_1()
                .p_3()
                .child(div().text_size(TEXT).font_semibold().child("Tasks"))
                .children(entries.iter().map(|entry| {
                    let (icon, color) = match entry.status.as_str() {
                        "completed" => (IconName::CircleCheck, theme.success),
                        "in_progress" => (IconName::LoaderCircle, theme.foreground),
                        _ => (IconName::Square, theme.muted_foreground),
                    };
                    let done = entry.status == "completed";
                    h_flex()
                        .gap_2()
                        .text_size(TEXT)
                        .child(Icon::new(icon).size_4().text_color(color))
                        .child(div().when(done, |this| this.line_through().text_color(theme.muted_foreground)).child(entry.content.clone()))
                }))
                .into_any_element(),
            Row::Permission { request, title, options, tool, answer } => {
                let waiting = answer.is_none() && self.session.read(cx).waits_on(request);
                let buttons = options.iter().enumerate().map(|(j, option)| {
                    let answer = json!({"outcome": {"outcome": "selected", "optionId": option.id}});
                    let request = request.clone();
                    let id = ElementId::NamedInteger("approve".into(), ((ix as u64) << 16) | j as u64);
                    let button = match option.kind.as_str() {
                        "allow_once" => ui::button(id, Variant::Primary, option.name.clone()),
                        "reject_once" | "reject_always" => ui::danger_button(id, option.name.clone(), cx),
                        _ => ui::button(id, Variant::Secondary, option.name.clone()),
                    };
                    button.on_click(window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.answer(request.clone(), answer.clone(), cx)))
                });
                ui::card(cx)
                    .gap_2()
                    .p_3()
                    .when(waiting, |this| this.border_color(theme.warning))
                    .child(h_flex().gap_2().text_size(TEXT).child(Icon::new(IconName::TriangleAlert).size_4().text_color(theme.warning)).child(div().flex_1().min_w_0().child(title.clone())))
                    .children(tool_preview(tool, cx))
                    .map(|this| match answer {
                        Some(answer) => this.child(div().text_xs().text_color(theme.muted_foreground).child(answer.clone())),
                        None if waiting => this.child(h_flex().gap_1().flex_wrap().children(buttons)),
                        None => this.child(div().text_xs().text_color(theme.muted_foreground).child("not answered")),
                    })
                    .into_any_element()
            }
            Row::Question { request, message, field, choices, proposal, answer } => {
                let waiting = answer.is_none() && self.session.read(cx).waits_on(request);
                let buttons = choices.iter().enumerate().map(|(j, (value, name))| {
                    let answer = json!({"action": "accept", "content": {field.as_str(): value}});
                    let request = request.clone();
                    let variant = if j == 0 { Variant::Primary } else { Variant::Secondary };
                    ui::button(ElementId::NamedInteger("choice".into(), ((ix as u64) << 16) | j as u64), variant, name.clone())
                        .on_click(window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.answer(request.clone(), answer.clone(), cx)))
                });
                let edit = choices.last().filter(|_| *proposal).map(|(value, _)| {
                    let answer = json!({"action": "accept", "content": {field.as_str(): value}});
                    let request = request.clone();
                    ui::button(("edit-proposal", ix), Variant::Ghost, "Edit").on_click(window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| {
                        this.answer(request.clone(), answer.clone(), cx);
                        cx.emit(ThreadEvent::Draft("Change the plan: ".into()));
                    }))
                });
                ui::card(cx)
                    .gap_2()
                    .p_3()
                    .when(waiting, |this| this.border_color(theme.warning))
                    .child(TextView::new(message))
                    .map(|this| match answer {
                        Some(answer) => this.child(div().text_xs().text_color(theme.muted_foreground).child(answer.clone())),
                        None if waiting && !choices.is_empty() => this.child(h_flex().gap_1().flex_wrap().children(buttons).children(edit)),
                        None if waiting => this.child(div().text_xs().text_color(theme.muted_foreground).child("Answer above the composer")),
                        None => this.child(div().text_xs().text_color(theme.muted_foreground).child("not answered")),
                    })
                    .into_any_element()
            }
            Row::Divider { text } => Marker::new()
                .with_variant(MarkerVariant::Separator)
                .alignment(MarkerAlignment::Center)
                .text_xs()
                .text_color(theme.muted_foreground)
                .content(MarkerContent::new().text(text.clone()))
                .into_any_element(),
            Row::Note { text } => div().text_size(TEXT).text_color(theme.muted_foreground).child(text.clone()).into_any_element(),
            Row::Banner { text, rate_limit: true } => ui::Alert::new(("banner", ix), Tone::Warning, text.clone()).title("Rate limited").into_any_element(),
            Row::Banner { text, rate_limit: false } => ui::Alert::new(("banner", ix), Tone::Danger, text.clone()).into_any_element(),
            Row::Footer { footer } => footer.clone().into_any_element(),
        }
    }

    /// What a row shows once opened; it fades in when the click that opened it is fresh.
    fn opening(&self, ix: usize, content: Div, cx: &App) -> AnyElement {
        match self.opened {
            Some((row, at)) if row == ix && at.elapsed() < ENTRANCE => ui::appear(("opened", ix), content, cx),
            _ => content.into_any_element(),
        }
    }

    fn render_tools(&self, entity: &Entity<ThreadView>, ix: usize, calls: &[Call], open: bool, window: &mut Window, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let failed = calls.iter().filter(|call| call.status == "failed").count();
        let running = calls.iter().any(Call::running);
        let last = calls.last().expect("a tool row holds a call");
        let count = if calls.len() == 1 { "1 tool call".to_string() } else { format!("{} tool calls", calls.len()) };
        let summary = if failed > 0 { format!("{count}, {failed} failed: {}", last.title) } else { format!("{count}: {}", last.title) };
        let color = if failed > 0 { theme.danger } else { theme.muted_foreground };
        let toggle = window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.toggle(ix, None, cx));
        let trigger = disclosure(("tools", ix), open, Some(kind_icon(&last.kind)), summary.into(), running, color, toggle);
        let mut column = v_flex().gap_1();
        if open {
            for (j, call) in calls.iter().enumerate() {
                let color = match call.status.as_str() {
                    "failed" => theme.danger,
                    "completed" => theme.foreground,
                    _ => theme.muted_foreground,
                };
                let id = ElementId::NamedInteger("call".into(), ((ix as u64) << 16) | j as u64);
                let toggle = window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| this.toggle(ix, Some(j), cx));
                column = column.child(div().pl_5().child(disclosure(id, call.open, Some(kind_icon(&call.kind)), call.title.clone().into(), call.running(), color, toggle)));
                if call.open {
                    column = column.child(call_detail(call, cx));
                }
            }
        }
        v_flex().gap_1().child(trigger).when(open, |this| this.child(self.opening(ix, column, cx))).into_any_element()
    }

    /// The image over the whole window: deferred so it paints above every pane, anchored at the window's origin.
    fn render_lightbox(&self, image: Arc<Image>, actual: bool, window: &Window, cx: &mut Context<ThreadView>) -> AnyElement {
        let picture = img(image).when(!actual, |this| this.size_full().object_fit(ObjectFit::Contain));
        let overlay = div()
            .id("lightbox")
            .test_support()
            .occlude()
            .w(window.viewport_size().width)
            .h(window.viewport_size().height)
            .p_6()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.85))
            .on_click(cx.listener(|this, _, _, cx| {
                this.lightbox = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("lightbox-image")
                    .test_support()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(actual, |this| this.overflow_scroll())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some((_, actual)) = &mut this.lightbox {
                            *actual = !*actual;
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(picture),
            )
            .child(div().absolute().top_3().right_3().child(ui::icon_button("close-lightbox", Variant::Ghost, IconName::Close, "Close the image").on_click(cx.listener(|this, _, _, cx| {
                this.lightbox = None;
                cx.stop_propagation();
                cx.notify();
            }))))
            .relative();
        deferred(anchored().position(point(px(0.), px(0.))).child(overlay)).with_priority(1).into_any_element()
    }
}

impl Call {
    fn running(&self) -> bool {
        matches!(self.status.as_str(), "pending" | "in_progress")
    }
}

impl ThreadView {
    /// The turns up to and with row `ix`'s: a fork or a side chat from that row copies them.
    pub fn turns_through(&self, ix: usize) -> usize {
        self.rows[..=ix].iter().filter(|row| matches!(row, Row::User { .. })).count()
    }

    /// Keeps what a mouse-up left selected in reply row `ix`, so the toolbar under it shows.
    fn note_selection(&mut self, ix: usize, cx: &mut Context<ThreadView>) {
        let Some(Row::Text { markdown, .. }) = self.rows.get(ix) else { return };
        let text = markdown.read(cx).selected_text();
        let selection = (!text.trim().is_empty()).then_some((ix, text));
        if selection != self.selection {
            self.selection = selection;
            self.remeasure(ix, cx);
            cx.notify();
        }
    }

    fn render_selection_bar(&self, entity: &Entity<ThreadView>, ix: usize, window: &mut Window) -> Option<AnyElement> {
        let (_, text) = self.selection.as_ref().filter(|(at, _)| *at == ix)?;
        let quote = quoted(text);
        let turns = self.turns_through(ix);
        let action = |id: &'static str, label: &'static str, event: ThreadEvent| {
            ui::button((id, ix), Variant::Secondary, label).on_click(window.listener_for(entity, move |this: &mut ThreadView, _, _, cx| {
                this.selection = None;
                cx.emit(event.clone());
            }))
        };
        Some(
            h_flex()
                .gap_1()
                .child(action("quote", "Quote", ThreadEvent::Draft(quote.clone())))
                .child(action("side-chat", "Side chat", ThreadEvent::SideChat { turns, quote: Some(quote.clone()) }))
                .child(action("fork", "Fork", ThreadEvent::Fork { turns, summary: false, quote: Some(quote) }))
                .into_any_element(),
        )
    }

    /// Retires the prompt of row `ix` and all after it, and puts that prompt back in the composer.
    pub fn rewind_to(&mut self, ix: usize, cx: &mut Context<ThreadView>) {
        let nth = self.rows[..ix].iter().filter(|row| matches!(row, Row::User { .. })).count();
        if let Some(text) = self.session.update(cx, |session, cx| session.rewind(nth, cx)) {
            cx.emit(ThreadEvent::Draft(text));
        }
    }

    /// Every subagent of the thread, as its call id and title.
    pub fn subagents(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Subagent { call, .. } => Some((call.id.clone(), call.title.clone())),
                _ => None,
            })
            .collect()
    }

    /// The subagents still running, as their call id and title, for the bar above the composer.
    pub fn running_subagents(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Subagent { call, .. } if call.running() => Some((call.id.clone(), call.title.clone())),
                _ => None,
            })
            .collect()
    }

    /// The activity bar over the bottom of the thread, just above the composer: what still runs for the session, each
    /// with a stop button. A subagent's chip opens its timeline; it stops with the turn.
    fn render_activity_bar(&self, cx: &mut Context<ThreadView>) -> Option<impl IntoElement + use<>> {
        let session = self.session.read(cx);
        let mut chips: Vec<AnyElement> = Vec::new();
        for (j, (id, title)) in self.running_subagents().into_iter().enumerate() {
            chips.push(ui::button(("subagent-chip", j), Variant::Secondary, title).on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadEvent::OpenSubagent(id.clone())))).into_any_element());
        }
        if let Some(wake) = &session.meta.wake {
            let stop = cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.stop_watch(cx)));
            chips.push(stoppable("watch-chip".into(), wake.status(), "the watch".into(), stop));
        }
        let commands = crate::terminal::in_dir(&session.meta.cwd).into_iter().filter(|terminal| terminal.name.starts_with("acp-") && terminal.exit_status().is_none());
        for (j, terminal) in commands.enumerate() {
            let command = terminal.name.split_once(": ").map_or(terminal.name.clone(), |(_, command)| command.to_string());
            chips.push(stoppable(("command-chip", j).into(), command.clone(), command, move |_, _, _| terminal.kill()));
        }
        let store = session.store();
        let timers: Vec<(String, String)> =
            store.borrow().schedules().iter().filter(|schedule| schedule.enabled && schedule.session == session.meta.id).map(|schedule| (schedule.id.clone(), schedule.name.clone())).collect();
        for (j, (id, name)) in timers.into_iter().enumerate() {
            let store = store.clone();
            let stop = cx.listener(move |_, _, _, cx| {
                let mut schedules = store.borrow().schedules().to_vec();
                schedules.iter_mut().filter(|schedule| schedule.id == id).for_each(|schedule| schedule.enabled = false);
                if let Err(error) = store.borrow_mut().save_schedules(schedules) {
                    eprintln!("ade: {error}");
                }
                cx.notify();
            });
            chips.push(stoppable(("timer-chip", j).into(), format!("Schedule: {name}"), format!("schedule {name}"), stop));
        }
        if self.reading.is_some() {
            chips.push(stoppable("read-aloud".into(), "Reading aloud".into(), "reading aloud".into(), cx.listener(|this, _, _, cx| this.stop_reading(cx))));
        }
        if chips.is_empty() {
            return None;
        }
        Some(h_flex().absolute().bottom_2().left_0().right_0().justify_center().gap_1().flex_wrap().children(chips))
    }

    /// Reads row `ix` aloud in the system voice through `say`, after stopping any row being read.
    fn read_aloud(&mut self, ix: usize, cx: &mut Context<ThreadView>) {
        self.stop_reading(cx);
        let mut child = match std::process::Command::new(SAY).stdin(std::process::Stdio::piped()).spawn() {
            Ok(child) => child,
            Err(error) => return eprintln!("ade: cannot start {SAY}: {error}"),
        };
        let (pid, text) = (child.id(), self.row_text(ix));
        self.reading = Some(pid);
        let finished = cx.background_spawn(async move {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = std::io::Write::write_all(&mut stdin, text.as_bytes());
            }
            let _ = child.wait();
        });
        cx.spawn(async move |this, cx| {
            finished.await;
            let _ = this.update(cx, |this, cx| {
                if this.reading == Some(pid) {
                    this.reading = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn stop_reading(&mut self, cx: &mut Context<ThreadView>) {
        let Some(pid) = self.reading.take() else { return };
        // SAFETY: a plain signal to the child this view started; its pid is cleared right after the child is reaped.
        #[cfg(unix)]
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM)
        };
        #[cfg(windows)]
        crate::windows::terminate(pid);
        cx.notify();
    }

    /// A subagent's timeline: its title, then each call it made with its detail, read only.
    pub fn render_timeline(&self, id: &str, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        let (call, steps) = self.rows.iter().find_map(|row| match row {
            Row::Subagent { call, steps } if call.id == id => Some((call, steps)),
            _ => None,
        })?;
        let rows = steps.iter().map(|step| {
            let color = if step.status == "failed" { theme.danger } else { theme.foreground };
            v_flex()
                .gap_1()
                .child(h_flex().gap_2().text_size(TEXT).text_color(color).child(Icon::new(kind_icon(&step.kind)).size_4()).child(div().min_w_0().truncate().child(step.title.clone())))
                .child(call_detail(step, cx))
        });
        Some(v_flex().gap_3().p_3().child(div().text_size(TEXT).font_semibold().child(call.title.clone())).children(rows).into_any_element())
    }
}

/// `text` as a markdown quote, then an empty line for what the user adds.
fn quoted(text: &str) -> String {
    let lines: Vec<String> = text.trim().lines().map(|line| format!("> {line}")).collect();
    format!("{}\n\n", lines.join("\n"))
}

/// What a subagent handed back: the `message` of its last call that carries one (Claude Code's SubagentHandback).
fn report(steps: &[Call]) -> Option<String> {
    steps.iter().rev().find_map(|step| step.input["message"].as_str()).map(String::from)
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ThreadView>) -> impl IntoElement {
        let view = cx.entity();
        let lightbox = self.lightbox.clone().map(|(image, actual)| self.render_lightbox(image, actual, window, cx));
        let find = self.render_find(cx);
        let minimap = self.render_minimap(cx);
        let mini_player = self.render_mini_player(cx);
        let missing = self.missing.then(|| self.render_missing(cx));
        let setup = self.render_setup(cx);
        let subagents = self.render_activity_bar(cx);
        let ring = ui::focus_ring(self.focus.is_focused(window), window, cx);
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .key_context("Thread")
            .on_action(cx.listener(|this, action: &OpenLink, _, cx| this.open_link(&action.url, cx)))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_rows(-1, cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_rows(1, cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroller.update(cx, |scroller, cx| _ = scroller.scroll_to_item(0, cx))))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx))))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.lightbox.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                MessageScroller::new("thread", self.scroller.clone(), move |ix, window, cx| {
                    let thread = view.read(cx);
                    if thread.hidden(ix) {
                        return div().into_any_element();
                    }
                    // Rows that paint their matched words get no tint of their own.
                    let words = matches!(thread.rows[ix], Row::User { .. } | Row::Text { .. } | Row::Thought { .. });
                    let found = thread.current_match().is_some_and(|(row, _)| row == ix);
                    let matched = !words && !thread.matches_in(ix).is_empty();
                    let row = thread.render_row(&view, ix, window, cx);
                    let menu_view = view.downgrade();
                    let tinted = div().py_1().rounded(cx.theme().radius_lg).when(matched, |this| this.bg(cx.theme().warning.opacity(if found { 0.16 } else { 0.06 }))).child(row);
                    let shown = column(div().id(("row", ix)).test_support()).group("row").pb(ROW_GAP).child(tinted).context_menu(move |menu, _, cx| row_menu(menu, menu_view.clone(), ix, cx));
                    let line = h_flex().w_full().justify_center().child(shown);
                    match &thread.added {
                        Some((rows, at)) if rows.contains(&ix) && at.elapsed() < ENTRANCE => ui::appear(("added", ix), line, cx),
                        _ => line.into_any_element(),
                    }
                })
                // The scroller insets rows by 12 px and parts them by 32 px; the composer's column already carries the
                // inset, and each row its own gap, where its hover actions draw.
                .with_row_style(StyleRefinement::default().px_0().pb_0())
                .with_bottom_fade(cx.theme().background)
                .with_jump_button_label("Scroll to bottom")
                .size_full(),
            )
            .children(missing)
            .children(setup)
            .children(subagents)
            .children(minimap)
            .children(mini_player)
            .children(find)
            .children(ring)
            .children(lightbox)
    }
}

/// Reads stdin aloud; tests read it with `cat` instead, which is silent and ends as soon as the text is in.
const SAY: &str = if cfg!(test) { "cat" } else { "say" };

/// Copy for every row; a reply can be read aloud and a prompt can go back into the composer.
fn row_menu(menu: PopupMenu, view: WeakEntity<ThreadView>, ix: usize, cx: &App) -> PopupMenu {
    let prompt = view.upgrade().is_some_and(|view| matches!(view.read(cx).rows.get(ix), Some(Row::User { .. })));
    let copy = view.clone();
    let menu = menu.item(PopupMenuItem::new("Copy").icon(IconName::Copy).on_click(move |_, _, cx| {
        if let Some(view) = copy.upgrade() {
            cx.write_to_clipboard(ClipboardItem::new_string(view.read(cx).row_text(ix)));
        }
    }));
    let turns = view.upgrade().map_or(0, |view| view.read(cx).turns_through(ix));
    let emit = |label: &'static str, icon: AppIcon, event: ThreadEvent| {
        let view = view.clone();
        PopupMenuItem::new(label).icon(icon).on_click(move |_, _, cx| {
            let _ = view.update(cx, |_, cx| cx.emit(event.clone()));
        })
    };
    let menu = menu
        .item(emit("Fork from here", AppIcon::GitBranch, ThreadEvent::Fork { turns, summary: false, quote: None }))
        .item(emit("Fork from here with a summary", AppIcon::GitBranch, ThreadEvent::Fork { turns, summary: true, quote: None }))
        .item(emit("Open a side chat from here", AppIcon::MessageCircle, ThreadEvent::SideChat { turns, quote: None }));
    let text = view.upgrade().is_some_and(|view| matches!(view.read(cx).rows.get(ix), Some(Row::Text { .. })));
    let reader = view.clone();
    let menu = menu.when(text, |menu| {
        menu.item(PopupMenuItem::new("Read aloud").icon(AppIcon::Volume).on_click(move |_, _, cx| {
            let _ = reader.update(cx, |view, cx| view.read_aloud(ix, cx));
        }))
    });
    if !prompt {
        return menu;
    }
    let rewind = view.clone();
    menu.item(PopupMenuItem::new("Edit as a new prompt").icon(AppIcon::Pencil).on_click(move |_, _, cx| {
        let _ = view.update(cx, |view, cx| {
            if let Some(Row::User { text, .. }) = view.rows.get(ix) {
                cx.emit(ThreadEvent::Draft(text.to_string()));
            }
        });
    }))
    .item(PopupMenuItem::new("Rewind to here").icon(IconName::Undo2).on_click(move |_, _, cx| {
        let _ = rewind.update(cx, |view, cx| view.rewind_to(ix, cx));
    }))
}

fn disclosure(
    id: impl Into<ElementId>,
    open: bool,
    icon: Option<IconName>,
    label: SharedString,
    running: bool,
    color: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label = if running { ShimmerText::new(label).into_any_element() } else { label.into_any_element() };
    h_flex()
        .id(id)
        .test_support()
        .gap_1p5()
        .text_size(TEXT)
        .text_color(color)
        .cursor_pointer()
        .child(ui::chevron("chevron", open))
        .children(icon.map(|icon| Icon::new(icon).size_4()))
        .child(div().min_w_0().truncate().child(label))
        .on_click(on_click)
}

/// The kit's copy button with the language of a fenced code block.
fn code_block_actions(block: &CodeBlock, _: &mut Window, cx: &mut App) -> AnyElement {
    let code = block.code();
    let mut hasher = DefaultHasher::new();
    code.hash(&mut hasher);
    h_flex()
        .gap_1()
        .items_center()
        .children(block.lang().map(|lang| div().text_xs().text_color(cx.theme().muted_foreground).child(lang)))
        .child(Clipboard::new(ElementId::NamedInteger("copy-code".into(), hasher.finish())).value(code))
        .into_any_element()
}

/// Actions under a message that show while the pointer is over its row. They draw in the gap after the row, so a row
/// with them is no taller than one without.
fn hover_actions(copy: Clipboard) -> Div {
    h_flex().absolute().top_full().opacity(0.).group_hover("row", |this| this.opacity(1.)).child(copy)
}

fn kind_icon(kind: &str) -> IconName {
    match kind {
        "read" => IconName::FileText,
        "edit" => IconName::Replace,
        "delete" => IconName::Delete,
        "move" => IconName::ArrowRight,
        "search" => IconName::Search,
        "execute" => IconName::SquareTerminal,
        "fetch" => IconName::Globe,
        "think" => IconName::Bot,
        _ => IconName::Settings2,
    }
}

/// A call's command or input, its diffs, the last lines of its output and its exit code.
fn call_detail(call: &Call, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let mut output = String::new();
    for item in &call.content {
        if item["type"] == "content" {
            output.push_str(item["content"]["text"].as_str().unwrap_or_default());
        }
    }
    let lines: Vec<&str> = output.lines().collect();
    let tail = lines[lines.len().saturating_sub(OUTPUT_TAIL)..].join("\n");
    let exit = call.output.as_ref().and_then(|output| output.get("exit_code").or_else(|| output.get("exitCode"))).and_then(Value::as_i64);
    let command = call.input["command"].as_str();
    let input = match command {
        Some(command) => Some(format!("$ {command}")),
        None if call.kind == "edit" || call.input.is_null() => None,
        None => Some(serde_json::to_string_pretty(&call.input).unwrap_or_default()),
    };
    v_flex()
        .pl_8()
        .gap_1()
        .children(input.map(|input| code(input, cx)))
        .children(call.content.iter().filter(|item| item["type"] == "diff").map(|diff| diff_preview(diff, cx)))
        .when(!tail.is_empty(), |this| this.child(code(if lines.len() > OUTPUT_TAIL { format!("…\n{tail}") } else { tail }, cx)))
        .when_some(exit, |this, exit| this.child(div().text_xs().text_color(theme.muted_foreground).child(format!("exit code {exit}"))))
}

/// What a permission request is about: the command it runs or the diffs it makes.
fn tool_preview(tool: &Value, cx: &App) -> Vec<AnyElement> {
    let diffs = tool["content"].as_array().into_iter().flatten().filter(|item| item["type"] == "diff").map(|diff| diff_preview(diff, cx).into_any_element());
    let command = tool["rawInput"]["command"].as_str().map(|command| code(format!("$ {command}"), cx).into_any_element());
    command.into_iter().chain(diffs).collect()
}

fn code(text: String, cx: &App) -> impl IntoElement {
    div().p_2().rounded_md().bg(cx.theme().muted).font_family(cx.theme().mono_font_family.clone()).text_xs().child(text)
}

/// The changed file's path and the button that shows it in the diff pane.
fn diff_header(path: &str, cx: &App) -> impl IntoElement {
    let path = SharedString::from(path.to_string());
    let open = ui::button(SharedString::from(format!("open-diff-{path}")), Variant::Ghost, "Open diff").on_click({
        let path = path.clone();
        move |_, window, cx| window.dispatch_action(Box::new(OpenDiff { path: path.clone() }), cx)
    });
    h_flex()
        .px_2()
        .py_1()
        .gap_2()
        .child(div().flex_1().min_w_0().truncate().text_color(cx.theme().muted_foreground).child(path))
        .child(div().flex_none().font_family(cx.theme().font_family.clone()).child(open))
}

/// A diff as removed and added lines, colored, around the changed region.
fn diff_preview(diff: &Value, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let lines = diff_lines(diff["oldText"].as_str().unwrap_or_default(), diff["newText"].as_str().unwrap_or_default());
    v_flex().rounded_md().overflow_hidden().bg(theme.muted).font_family(theme.mono_font_family.clone()).text_xs().child(diff_header(diff["path"].as_str().unwrap_or_default(), cx)).children(
        lines.into_iter().map(|(mark, line)| {
            let row = div().px_2().whitespace_nowrap().child(format!("{mark} {line}"));
            match mark {
                '-' => row.bg(theme.danger.opacity(0.15)).text_color(theme.danger),
                '+' => row.bg(theme.success.opacity(0.15)).text_color(theme.success),
                _ => row.text_color(theme.muted_foreground),
            }
        }),
    )
}

/// The lines between the common start and end of `old` and `new`, with `DIFF_CONTEXT` unchanged lines around them,
/// marked ' ', '-' or '+'. One changed region covers every edit, so two far apart show the lines between too.
pub fn diff_lines<'a>(old: &'a str, new: &'a str) -> Vec<(char, &'a str)> {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    if old == new {
        return Vec::new();
    }
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    let start = prefix.saturating_sub(DIFF_CONTEXT);
    let context_after = suffix.min(DIFF_CONTEXT);
    let mut lines: Vec<(char, &str)> = old[start..prefix].iter().map(|line| (' ', *line)).collect();
    lines.extend(old[prefix..old.len() - suffix].iter().map(|line| ('-', *line)));
    lines.extend(new[prefix..new.len() - suffix].iter().map(|line| ('+', *line)));
    lines.extend(old[old.len() - suffix..old.len() - suffix + context_after].iter().map(|line| (' ', *line)));
    lines.truncate(DIFF_LINES);
    lines
}

/// What a prompt links to.
#[derive(Debug, PartialEq)]
enum Mention {
    File(String),
    Skill(String),
    /// The id of another session, from an `ade://session/` link.
    Session(String),
}

/// The `@path` files, `$name` skills and `ade://session/` links in a prompt, in order, each once.
fn mentions(text: &str) -> Vec<Mention> {
    let mut found: Vec<Mention> = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_end_matches([',', '.', ';', ':', ')']);
        let mention = if let Some(path) = word.strip_prefix('@').filter(|path| path.len() > 1 && path.contains(['/', '.'])) {
            Mention::File(path.to_string())
        } else if let Some(skill) = word.strip_prefix('$').filter(|skill| skill.chars().next().is_some_and(char::is_alphabetic) && skill.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')) {
            Mention::Skill(skill.to_string())
        } else if let Some(id) = word.strip_prefix("ade://session/").filter(|id| !id.is_empty()) {
            Mention::Session(id.to_string())
        } else {
            continue;
        };
        if !found.contains(&mention) {
            found.push(mention);
        }
    }
    found
}

/// A session chip opens that session through the same action as a link in the thread.
fn link_chip(mention: Mention, cx: &App) -> AnyElement {
    match mention {
        Mention::File(path) => chip(IconName::File, path, cx),
        Mention::Skill(name) => chip(IconName::BookOpen, name, cx),
        Mention::Session(id) => {
            let url: SharedString = format!("ade://session/{id}").into();
            div()
                .id(ElementId::Name(url.clone()))
                .test_support()
                .cursor_pointer()
                .child(chip(IconName::Inbox, "Session".into(), cx))
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(OpenLink { url: url.clone() }), cx))
                .into_any_element()
        }
    }
}

fn chip(icon: IconName, label: String, cx: &App) -> AnyElement {
    let theme = cx.theme();
    h_flex()
        .border_1()
        .h(CONTROL_SMALL)
        .gap_1()
        .px_2()
        .rounded(CONTROL_SMALL / 2.)
        .border_color(theme.border)
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(Icon::new(icon).size_4())
        .child(label)
        .into_any_element()
}

fn attachment_preview(path: &str, cx: &App) -> AnyElement {
    if crate::session::image_mime(path).is_some() {
        return img(std::path::PathBuf::from(path)).size(px(64.)).rounded_md().into_any_element();
    }
    let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
    chip(IconName::File, name, cx)
}

/// The one field of a question that is a single choice, with its values and titles; None for any other form.
fn single_choice(schema: &Value) -> Option<(String, Vec<(String, String)>)> {
    let fields = schema["properties"].as_object().filter(|fields| fields.len() == 1)?;
    let (name, field) = fields.iter().next()?;
    let choices: Vec<(String, String)> = match (field["oneOf"].as_array(), field["enum"].as_array()) {
        (Some(one_of), _) => one_of.iter().filter_map(|choice| Some((choice["const"].as_str()?.to_string(), choice["title"].as_str().or(choice["const"].as_str())?.to_string()))).collect(),
        (None, Some(values)) => values.iter().filter_map(Value::as_str).map(|value| (value.to_string(), value.to_string())).collect(),
        _ => return None,
    };
    (!choices.is_empty()).then(|| (name.clone(), choices))
}

/// A divider's text for each mode or model that changed between two lists of pickers.
fn config_changes(before: &[ConfigOption], after: &[ConfigOption]) -> Vec<String> {
    let mut changes = Vec::new();
    for option in after.iter().filter(|option| matches!(option.category.as_str(), "mode" | "model")) {
        let Some(old) = before.iter().find(|old| old.id == option.id) else { continue };
        if old.current == option.current {
            continue;
        }
        let name = option.choices.iter().find(|choice| choice.value == option.current).map_or(option.current.as_str(), |choice| choice.name.as_str());
        changes.push(format!("{}: {name}", option.name));
    }
    changes
}

fn is_rate_limit(text: &str) -> bool {
    let text = text.to_lowercase();
    ["rate limit", "rate_limit", "usage limit", "429", "too many requests", "quota"].iter().any(|needle| text.contains(needle))
}

/// The file a link names, when it is a path that exists: absolute, `file://`, or relative to the session's directory,
/// with an optional `:line` suffix.
fn local_file(url: &str, cwd: &str) -> Option<std::path::PathBuf> {
    if url.contains("://") && !url.starts_with("file://") {
        return None;
    }
    let path = url.strip_prefix("file://").unwrap_or(url);
    let path = match path.rsplit_once(':') {
        Some((path, line)) if !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()) => path,
        _ => path,
    };
    let path = Path::new(cwd).join(path);
    path.exists().then_some(path)
}

/// A file safe to open in its default app: a text, code, image or PDF file, not executable.
fn is_document(path: &Path) -> bool {
    const DOCUMENTS: [&str; 33] = [
        "md", "txt", "rs", "toml", "json", "jsonl", "yaml", "yml", "ts", "tsx", "js", "jsx", "css", "py", "go", "swift", "c", "h", "cpp", "java", "kt", "rb", "lock", "log", "csv", "png", "jpg",
        "jpeg", "gif", "webp", "svg", "pdf", "diff",
    ];
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if crate::ui::files::executable(path) {
        return false;
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    meta.is_file() && DOCUMENTS.contains(&extension.as_str())
}

/// The picked option's name, which Codex's ids such as `acceptForSession` need; its id when the agent named none.
fn answer_label(answer: &Value, options: &[PermissionOption]) -> String {
    if let Some(option) = answer["outcome"]["optionId"].as_str() {
        return match options.iter().find(|offered| offered.id == option) {
            Some(offered) if !offered.name.is_empty() => offered.name.clone(),
            _ => option.replace('_', " "),
        };
    }
    match (answer["outcome"]["outcome"].as_str(), answer["action"].as_str()) {
        (Some("cancelled"), _) | (_, Some("cancel")) => "cancelled".into(),
        (_, Some("decline")) => "declined".into(),
        _ => match answer["content"].as_object().and_then(|content| content.values().next()).and_then(Value::as_str) {
            Some(choice) => format!("answered: {choice}"),
            None => "answered".into(),
        },
    }
}

/// Mechanic 9: one clock for every running indicator. An indicator asks for the next tick as it renders, so when none
/// is visible no tick is asked for and the clock stops.
pub struct Clock {
    second: u64,
    armed: Cell<bool>,
}

fn tick_soon(clock: &Entity<Clock>, cx: &mut App) {
    if clock.read(cx).armed.replace(true) {
        return;
    }
    let clock = clock.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let _ = clock.update(cx, |clock, cx| {
            clock.second += 1;
            clock.armed.set(false);
            cx.notify();
        });
    })
    .detach();
}

/// The turn's last row while it runs, a spinner and the time so far; once it ends, its first row: how long it took, how
/// it ended, its tokens and its cost.
pub struct TurnFooter {
    started: u64,
    /// The row the turn's first row went to, where this one moves once the turn ends.
    start: usize,
    ended: Option<(u64, String)>,
    tokens: Option<Tokens>,
    cost: Option<f64>,
    /// The session's cost when the turn started, which `cost` is counted from.
    cost_before: Option<f64>,
    compacted: bool,
    clock: Entity<Clock>,
}

impl Render for TurnFooter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<TurnFooter>) -> impl IntoElement {
        let color = cx.theme().muted_foreground;
        let row = h_flex().gap_2().text_xs().text_color(color);
        let Some((ended, reason)) = &self.ended else {
            // Reduced motion rests the indicator on one frame: the spinner stands still and no clock ticks the seconds.
            if cx.reduce_motion() {
                return row.child(Spinner::new()).child("Working");
            }
            let _ = self.clock.read(cx).second;
            tick_soon(&self.clock, cx);
            return row.child(Spinner::new()).child(ShimmerText::new(format!("Working {}", seconds(now_ms().saturating_sub(self.started)))));
        };
        let took = seconds(ended.saturating_sub(self.started));
        let label = match reason.as_str() {
            "end_turn" => format!("Worked for {took}"),
            "cancelled" => format!("Cancelled after {took}"),
            "aborted" => "Interrupted: the app closed during this turn".into(),
            reason => format!("Ended ({}) after {took}", reason.replace('_', " ")),
        };
        row.pb_2()
            .text_size(TEXT)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().child(label))
            .children(self.tokens.map(|tokens| format!("{} in, {} out", count(tokens.read()), count(tokens.output))))
            .children(self.cost.filter(|cost| *cost >= 0.0005).map(|cost| format!("${cost:.3}")))
            .when(self.compacted, |this| this.child("compacted"))
    }
}

/// An activity bar chip: what runs, and its stop button.
fn stoppable(id: ElementId, label: String, name: String, stop: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let button = ui::icon_button(SharedString::from(format!("stop-{id}")), Variant::Ghost, IconName::Close, format!("Stop {name}")).on_click(stop);
    h_flex().gap_0p5().child(ui::button(id, Variant::Secondary, label)).child(button).into_any_element()
}

fn seconds(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 { format!("{seconds} s") } else { format!("{} min {} s", seconds / 60, seconds % 60) }
}

/// Token counts as 950, 14k, 1.2M.
fn count(tokens: u64) -> String {
    match tokens {
        n if n < 1000 => n.to_string(),
        n if n < 999_500 => format!("{}k", (n + 500) / 1000),
        n => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// A prompt sent from diff comments: each comment under its file and line.
fn review_card(comments: Vec<(String, String)>, cx: &App) -> Div {
    let theme = cx.theme();
    let rows = comments.into_iter().enumerate().map(|(ix, (anchor, text))| {
        v_flex().id(("review-comment", ix)).test_support().child(div().text_xs().font_family(theme.mono_font_family.clone()).text_color(theme.muted_foreground).child(anchor)).child(div().child(text))
    });
    v_flex().gap_2().child(div().text_xs().text_color(theme.muted_foreground).child("Review comments")).children(rows)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{App, AppContext as _, TestAppContext, point, px, size};
    use serde_json::{Value, json};

    use super::{Call, Mention, Row, ThreadView, answer_label, diff_lines, is_document, mentions, report, single_choice};
    use crate::event::{Event, Record};
    use crate::session::Session;
    use crate::store::{Store, ToolCalls};

    /// 2,000 rows: agent text and single tool calls taking turns.
    fn session_of_2000_rows(name: &str) -> (Rc<RefCell<Store>>, crate::store::SessionMeta) {
        let root = std::env::temp_dir().join(format!("ade-thread-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = Session::new_meta("/", Vec::new());
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let records: Vec<Record> = (0..2000)
            .map(|i| {
                let event = if i % 2 == 0 {
                    Event::AgentText { text: format!("Step {i}") }
                } else {
                    let output = json!({"type": "content", "content": {"type": "text", "text": "line\n".repeat(30)}});
                    Event::ToolCall {
                        id: format!("t{i}"),
                        title: format!("Bash step {i}"),
                        kind: "execute".into(),
                        status: "completed".into(),
                        input: json!({"command": "ls"}),
                        content: vec![output],
                        locations: Vec::new(),
                        parent: String::new(),
                    }
                };
                Record { seq: i, at: 0, event }
            })
            .collect();
        log.append(&records).unwrap();
        store.save_session(meta.clone()).unwrap();
        (Rc::new(RefCell::new(store)), meta)
    }

    #[::core::prelude::v1::test]
    fn an_answered_permission_shows_the_name_of_the_picked_option() {
        let options = [crate::event::PermissionOption { id: "acceptForSession".into(), name: "Allow this command for the session".into(), kind: "allow_always".into() }];
        let picked = |id: &str| json!({"outcome": {"outcome": "selected", "optionId": id}});
        assert_eq!(answer_label(&picked("acceptForSession"), &options), "Allow this command for the session");
        assert_eq!(answer_label(&picked("allow_once"), &options), "allow once");
    }

    #[gpui_kit::test]
    fn an_html_render_shows_as_a_frame_row_opened_when_drawn_and_a_thread_without_one_has_none(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let html = |text: &str| json!({"type": "resource", "resource": {"uri": "ui://app", "mimeType": "text/html;profile=mcp-app", "text": text}});
        let updates = [
            json!({"sessionUpdate": "agent_message_chunk", "content": html("<p>chunk</p>")}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "app", "status": "in_progress", "content": [{"type": "content", "content": html("<p>app</p>")}]}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{"type": "content", "content": html("<p>app</p>")}]}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "resource", "resource": {"uri": "file:///a.txt", "mimeType": "text/plain", "text": "a"}}}),
        ];
        let threads = [("html", updates.as_slice()), ("plain", &updates[3..])].map(|(name, updates)| {
            let root = std::env::temp_dir().join(format!("ade-thread-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let mut store = Store::open(&root).unwrap();
            let meta = Session::new_meta("/", Vec::new());
            let (mut log, _) = store.open_session(&meta.id).unwrap();
            let records: Vec<Record> = (0..).zip(updates.iter().filter_map(crate::agents::acp::event)).map(|(seq, event)| Record { seq, at: 0, event }).collect();
            log.append(&records).unwrap();
            store.save_session(meta.clone()).unwrap();
            let mut view = None;
            let window = cx.open_window(size(px(800.), px(900.)), |window, cx| {
                let session = cx.new(|cx| Session::open(Rc::new(RefCell::new(store)), meta, cx).unwrap());
                let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
                view = Some(thread.clone());
                gpui_kit::base::Root::new(thread, window, cx)
            });
            cx.update_window(window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
            view.unwrap()
        });
        cx.update(|cx| {
            let frames = |view: &gpui_kit::Entity<ThreadView>| -> Vec<(String, bool)> {
                view.read(cx).rows.iter().filter_map(|row| if let Row::Html { frame, source } = row { Some((source.clone(), frame.read(cx).opened())) } else { None }).collect()
            };
            assert_eq!(frames(&threads[0]), [("<p>chunk</p>".to_string(), true), ("<p>app</p>".to_string(), true)], "the update repeats the call's frame, shown once");
            assert!(frames(&threads[1]).is_empty());
        });
    }

    #[gpui_kit::test]
    fn read_aloud_shows_a_stoppable_chip_until_the_reading_ends(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (store, meta) = session_of_2000_rows("read-aloud");
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        let chip = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.try_find("read-aloud").is_some()
            })
            .unwrap()
        };
        view.update(cx, |view, cx| view.read_aloud(1998, cx));
        assert!(chip(cx), "the chip shows while reading");
        cx.run_until_parked();
        assert!(!chip(cx), "the chip goes once the reading ends");
        view.update(cx, |view, cx| view.read_aloud(1998, cx));
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("stop-read-aloud", cx);
        })
        .unwrap();
        assert!(!chip(cx), "stop removes the chip");
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn expanding_a_row_keeps_its_trigger_at_the_same_y(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (store, meta) = session_of_2000_rows("expand");
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert_eq!(view.read(cx).rows.len(), 2000);
            // The list follows its end, so the last tool call row is on screen near the bottom.
            let trigger = ("tools", 1999usize);
            let before = window.find(trigger).bounds().top();
            window.click(trigger, cx);
            window.render_frame(cx);
            assert!(matches!(view.read(cx).rows[1999], Row::Tools { open: true, .. }));
            assert_eq!(window.find(trigger).bounds().top(), before);
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.click(("copy-text", 1998usize), cx);
            assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Step 1998"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn rewind_to_here_draws_the_thread_without_the_rewound_turns_and_drafts_the_prompt(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (store, meta) = session_of_2000_rows("rewind");
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        session.update(cx, |session, cx| {
            session.push(vec![Event::User { text: "again".into(), attachments: Vec::new() }, Event::AgentText { text: "reply".into() }], cx);
        });
        let window = cx.add_window(|window, cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
        let drafted = Rc::new(RefCell::new(None));
        let sink = drafted.clone();
        window
            .update(cx, |_, window, cx| {
                let view = cx.entity();
                cx.subscribe_in(&view, window, move |_, _, event: &super::ThreadEvent, _, _| {
                    if let super::ThreadEvent::Draft(text) = event {
                        *sink.borrow_mut() = Some(text.clone());
                    }
                })
                .detach();
            })
            .unwrap();
        window
            .update(cx, |view, _, cx| {
                let prompt = view.rows.iter().position(|row| matches!(row, Row::User { .. })).unwrap();
                view.rewind_to(prompt, cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(drafted.borrow().as_deref(), Some("again"));
        window
            .update(cx, |view, _, _| {
                assert!(!view.rows.iter().any(|row| matches!(row, Row::User { .. })));
                assert!(matches!(view.rows.last(), Some(Row::Divider { .. })));
                assert_eq!(view.rows.len(), 2001);
            })
            .unwrap();
    }

    #[gpui_kit::test]
    fn a_recorded_subagent_shows_as_one_card_whose_timeline_holds_its_calls(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-subagent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = Session::new_meta("/", Vec::new());
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        // What claude-agent-acp 0.116.0 wrote for one Agent call that ran `ls` and handed back; commands lists cut.
        let transcript = include_str!("../../tests/claude-acp-subagent.jsonl");
        let events = transcript.lines().filter_map(|line| crate::agents::acp::event(&serde_json::from_str::<Value>(line).unwrap()["params"]["update"]));
        let records: Vec<Record> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        log.append(&records).unwrap();
        store.save_session(meta.clone()).unwrap();
        let session = cx.new(|cx| Session::open(Rc::new(RefCell::new(store)), meta, cx).unwrap());
        let window = cx.add_window(|window, cx| ThreadView::new(session, ToolCalls::All, window, cx));
        window
            .update(cx, |view, _, cx| {
                let cards: Vec<(&Call, &Vec<Call>)> = view
                    .rows
                    .iter()
                    .filter_map(|row| match row {
                        Row::Subagent { call, steps } => Some((call, steps)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(cards.len(), 1);
                let (call, steps) = cards[0];
                assert_eq!((call.title.as_str(), call.status.as_str()), ("Count files in directory", "completed"));
                assert_eq!(steps.iter().map(|step| step.title.as_str()).collect::<Vec<_>>(), ["ls /tmp/ade-m9-sub", "SubagentHandback"]);
                assert!(report(steps).is_some_and(|report| report.contains("2 files")));
                assert!(!view.rows.iter().any(|row| matches!(row, Row::Tools { .. })), "the subagent's calls stay off the thread");
                assert!(view.running_subagents().is_empty());
                assert!(view.render_timeline(&call.id, cx).is_some());
            })
            .unwrap();
    }

    #[gpui_kit::test]
    fn a_late_input_and_the_agents_own_mode_change_reach_the_call_and_the_picker(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = Session::new_meta("/", Vec::new());
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let choices = ["plan", "ask"].map(|value| crate::event::Choice { value: value.into(), name: value.into(), description: String::new() }).to_vec();
        let mode = crate::event::ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: "plan".into(), choices, via_mode: true };
        let events = [
            Event::Config { options: vec![mode] },
            Event::ToolCall {
                id: "t1".into(),
                title: "Bash".into(),
                kind: "execute".into(),
                status: "pending".into(),
                input: json!({}),
                content: Vec::new(),
                locations: Vec::new(),
                parent: String::new(),
            },
            Event::ToolUpdate { id: "t1".into(), status: None, title: None, content: None, output: None, input: Some(json!({"command": "ls"})) },
            Event::Mode { id: "ask".into() },
        ];
        let records: Vec<Record> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        log.append(&records).unwrap();
        store.save_session(meta.clone()).unwrap();
        let session = cx.new(|cx| Session::open(Rc::new(RefCell::new(store)), meta, cx).unwrap());
        cx.update(|cx| assert_eq!(session.read(cx).config[0].current, "ask"));
        let window = cx.add_window(|window, cx| ThreadView::new(session, ToolCalls::All, window, cx));
        window
            .update(cx, |view, _, _| {
                let input = view.rows.iter().find_map(|row| match row {
                    Row::Tools { calls, .. } => Some(calls[0].input.clone()),
                    _ => None,
                });
                assert_eq!(input, Some(json!({"command": "ls"})));
                assert_eq!(view.config[0].current, "ask");
            })
            .unwrap();
    }

    /// claude-agent-acp 0.116.0 answering ADE's initialize and `session/load` of a Claude Code session run in a TUI: one
    /// prompt, a Write, the reply "done".
    const CLAUDE_LOAD: &str = include_str!("../../tests/claude-acp-load.jsonl");

    #[gpui_kit::test]
    fn resuming_a_tui_session_in_chat_shows_the_conversation_the_agent_replays(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-replay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // A stand-in bridge: the recorded answers to a load, and only the answer to anything else.
        let (transcript, bridge) = (root.join("load.jsonl"), root.join("bridge.sh"));
        std::fs::write(&transcript, CLAUDE_LOAD).unwrap();
        let script =
            format!("read -r line; sed -n 1p '{0}'\nread -r line\ncase \"$line\" in *'\"session/load\"'*) sed -n '2,$p' '{0}' ;; *) sed -n 8p '{0}' ;; esac\ncat > /dev/null\n", transcript.display());
        std::fs::write(&bridge, script).unwrap();
        let mut store = Store::open(&root.join("store")).unwrap();
        let prompt = "Create plan.txt containing the word plan with the Write tool, then reply with the single word done.";
        let meta = crate::store::SessionMeta { agent_session: "eb777931-7a57-4fb3-8751-c241773fe4ce".into(), ..Session::new_meta(&root.to_string_lossy(), vec!["terminal".into(), "claude".into()]) };
        // What ADE records of a prompt it typed into the TUI: the prompt, and a turn that ends at once.
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let typed = [Event::User { text: prompt.into(), attachments: Vec::new() }, Event::TurnStart, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }];
        log.append(&(0..).zip(typed).map(|(seq, event)| Record { seq, at: 0, event }).collect::<Vec<_>>()).unwrap();
        store.save_session(meta.clone()).unwrap();
        let session = cx.new(|cx| Session::open(Rc::new(RefCell::new(store)), meta, cx).unwrap());
        let window = cx.add_window(|window, cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));

        session.update(cx, |session, cx| session.continue_in(vec!["sh".into(), bridge.to_string_lossy().into_owned()], cx));
        let shown = |view: &ThreadView| -> Vec<String> {
            let row = |row: &Row| match row {
                Row::User { text, .. } => format!("user: {text}"),
                Row::Text { source, .. } => format!("text: {source}"),
                Row::Tools { calls, .. } => format!("tools: {}", calls.iter().map(|call| call.title.as_str()).collect::<Vec<_>>().join(", ")),
                Row::Divider { text } => format!("divider: {text}"),
                Row::Footer { .. } => "footer".into(),
                _ => "other".into(),
            };
            view.rows.iter().map(row).collect()
        };
        let expected = [format!("user: {prompt}"), "tools: Write /private/tmp/ade-m6/repo2/plan.txt".into(), "text: done".into(), "divider: Resumed the agent's session".into()];
        crate::workspace::test_support::wait_for("the replayed reply", || {
            // The session takes in the agent's events once a frame's timer fires.
            cx.executor().advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            window.update(cx, |view, _, _| shown(view).len() == expected.len()).unwrap()
        });
        window.update(cx, |view, _, _| assert_eq!(shown(view), expected)).unwrap();
        let reopened = cx.add_window(|window, cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
        reopened.update(cx, |view, _, _| assert_eq!(shown(view), expected, "a thread opened later shows the same")).unwrap();
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn a_drag_along_the_minimap_scrolls_through_the_thread(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-minimap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = Session::new_meta("/", Vec::new());
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let records: Vec<Record> = (0..400)
            .map(|i| {
                let event = if i % 2 == 0 { Event::User { text: format!("Prompt {i}"), attachments: Vec::new() } } else { Event::AgentText { text: format!("Step {i}") } };
                Record { seq: i, at: 0, event }
            })
            .collect();
        log.append(&records).unwrap();
        store.save_session(meta.clone()).unwrap();
        let store = Rc::new(RefCell::new(store));
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            let rail = window.find("minimap").bounds();
            let at = |fraction: f32| point(rail.center().x, rail.top() + rail.size.height * fraction);
            let top = |cx: &mut App| view.read(cx).scroller.read(cx).logical_scroll_top().item_ix;
            window.drag(at(0.9), at(0.1), cx);
            let upper = top(cx);
            window.drag(at(0.1), at(0.5), cx);
            let middle = top(cx);
            assert!(upper < 100 && (150..250).contains(&middle), "{upper} then {middle}");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn an_html_render_scrolled_above_the_view_stays_in_a_closable_mini_player(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-mini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        let meta = Session::new_meta("/", Vec::new());
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let html = Event::AgentHtml { uri: "ui://app".into(), html: "<p>app</p>".into() };
        let after = (0..40).map(|i| if i % 2 == 0 { Event::User { text: format!("Prompt {i}"), attachments: Vec::new() } } else { Event::AgentText { text: format!("Step {i}") } });
        let records: Vec<Record> = (0..).zip(std::iter::once(html).chain(after)).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        log.append(&records).unwrap();
        store.save_session(meta.clone()).unwrap();
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(Rc::new(RefCell::new(store)), meta, cx).unwrap());
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            view.update(cx, |view, cx| view.scroller.update(cx, |scroller, cx| _ = scroller.scroll_to_item(0, cx)));
            window.render_frame(cx);
            assert!(window.try_find("mini-player").is_none(), "the render is in view");
            view.update(cx, |view, cx| view.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx)));
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("mini-player").is_some());
            window.click("mini-player-close", cx);
            window.render_frame(cx);
            assert!(window.try_find("mini-player").is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn with_reduced_motion_the_working_indicator_draws_no_frames(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        // Before the window's first frame, which would arm the clock.
        cx.update(|cx| cx.set_reduce_motion(true));
        let root = std::env::temp_dir().join(format!("ade-m7-motion-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/", Vec::new());
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        let running = Event::ToolCall {
            id: "t1".into(),
            title: "Bash".into(),
            kind: "execute".into(),
            status: "in_progress".into(),
            input: json!({}),
            content: Vec::new(),
            locations: Vec::new(),
            parent: String::new(),
        };
        session.update(cx, |session, cx| session.push(vec![Event::User { text: "hi".into(), attachments: Vec::new() }, Event::TurnStart, running], cx));
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        // The clock's ticks and the frames the spinner and shimmer ask for over 3 s.
        let motion = |reduce: bool, cx: &mut TestAppContext| {
            cx.update(|cx| cx.set_reduce_motion(reduce));
            let second = |cx: &mut TestAppContext| view.read_with(cx, |view, cx| view.clock.read(cx).second);
            let before = second(cx);
            cx.update_window(window.into(), |_, window, cx| window.render_frame(cx)).unwrap();
            cx.executor().advance_clock(std::time::Duration::from_secs(3));
            cx.run_until_parked();
            let frames = cx.update_window(window.into(), |_, window, cx| window.simulate_next_frame(cx)).unwrap();
            (second(cx) - before, frames)
        };
        assert_eq!(motion(true, cx), (0, 0));
        let (ticks, frames) = motion(false, cx);
        assert!(ticks > 0 && frames > 0, "{ticks} ticks, {frames} frames with motion on");
    }

    #[gpui_kit::test]
    fn a_thread_marks_where_the_events_since_the_last_visit_start(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (store, meta) = session_of_2000_rows("seen");
        store.borrow_mut().save_session(crate::store::SessionMeta { seen: Some(1997), ..meta.clone() }).unwrap();
        let meta = store.borrow().session(&meta.id).unwrap();
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        let window = cx.add_window(|window, cx| ThreadView::new(session, ToolCalls::All, window, cx));
        window
            .update(cx, |view, _, _| {
                let at = view.rows.iter().position(|row| matches!(row, Row::Divider { text } if text.as_ref() == "New since your last visit"));
                // Rows alternate text and tool runs, one per record, so record 1998 is row 1998.
                assert_eq!(at, Some(1998));
            })
            .unwrap();
    }

    #[gpui_kit::test]
    fn find_steps_to_the_matching_row_and_hidden_tool_calls_leave_the_list(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (store, meta) = session_of_2000_rows("find");
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let thread = cx.new(|cx| ThreadView::new(session, ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        // Find searches markdown as rendered, once its background parse lands.
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            view.update(cx, |view, cx| view.open_find(window, cx));
        })
        .unwrap();
        cx.simulate_input(window.into(), "step 12");
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            // "Step 12", "Bash step 121" .. "Step 1298": every match of the query, from the top.
            let find = view.read(cx).find.as_ref().unwrap();
            assert_eq!((find.matches.len(), find.matches[0].clone()), (111, (12, 0..7)));
            assert_eq!(find.matches[2], (121, 5..12), "the match inside a tool's title");
            assert!(find.painted.contains(&12), "the matched words of a markdown row are not painted");
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(view.read(cx).current_match(), Some((120, 0..7)));
            assert!(window.try_find(("tools", 121usize)).is_some());
            window.press("escape", cx);
            assert!(view.read(cx).find.is_none());
            view.update(cx, |view, cx| view.set_tool_calls(ToolCalls::None, cx));
            window.render_frame(cx);
            assert!(window.try_find(("tools", 121usize)).is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn find_steps_through_each_match_inside_a_row(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-find-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        session.update(cx, |session, cx| session.push(vec![Event::User { text: "a cat, a Cat".into(), attachments: Vec::new() }], cx));
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| view.update(cx, |view, cx| view.open_find(window, cx))).unwrap();
        cx.simulate_input(window.into(), "cat");
        let shown = |cx: &mut TestAppContext| view.read_with(cx, |view, _| view.current_match());
        assert_eq!(shown(cx), Some((0, 2..5)));
        cx.update_window(window.into(), |_, window, cx| window.press("enter", cx)).unwrap();
        assert_eq!(shown(cx), Some((0, 9..12)));
        assert_eq!(view.read_with(cx, |view, _| view.matches_in(0)), [(2..5, false), (9..12, true)]);
    }

    #[test]
    fn a_diff_preview_keeps_the_changed_lines_and_two_around_them() {
        let old = "a\nb\nc\nd\ne\nf\ng\n";
        let new = "a\nb\nc\nD\ne\nf\ng\n";
        assert_eq!(diff_lines(old, new), [(' ', "b"), (' ', "c"), ('-', "d"), ('+', "D"), (' ', "e"), (' ', "f")]);
        assert_eq!(diff_lines("", "new\n"), [('+', "new")]);
        assert!(diff_lines("same\n", "same\n").is_empty());
    }

    #[test]
    fn only_plain_documents_open_from_a_link() {
        let dir = std::env::temp_dir().join(format!("ade-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Evil.app")).unwrap();
        // Unix runs a file for its execute bits, Windows for its kind.
        let script = if cfg!(windows) { "script.js" } else { "script.md" };
        for name in ["notes.md", "run.command", script] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        #[cfg(unix)]
        std::fs::set_permissions(dir.join(script), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(is_document(&dir.join("notes.md")));
        assert!(!is_document(&dir.join("run.command")));
        assert!(!is_document(&dir.join("Evil.app")));
        assert!(!is_document(&dir.join(script)));
    }

    #[test]
    fn mentions_are_files_skills_and_session_links() {
        let found = mentions("look at @src/main.rs, and @ade/Cargo.toml @opus with $review-pr, see ade://session/abc. Costs $5");
        let expected = [Mention::File("src/main.rs".into()), Mention::File("ade/Cargo.toml".into()), Mention::Skill("review-pr".into()), Mention::Session("abc".into())];
        assert_eq!(found, expected);
    }

    #[gpui_kit::test]
    fn the_agents_skills_and_session_links_draw_as_prompt_chips(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-agent-chips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let commands = vec![crate::event::Command { name: "skill:review".into(), ..Default::default() }];
        let text = "Ran $review, not $HOME, for @src/main.rs. See ade://session/abc";
        session.update(cx, |session, cx| session.push(vec![Event::Commands { commands }, Event::AgentText { text: text.into() }], cx));
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        cx.run_until_parked();
        let found = view.unwrap().read_with(cx, |view, cx| view.agent_mentions(text, cx));
        assert_eq!(found, [Mention::Skill("review".into()), Mention::Session("abc".into())]);
        let chip = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.try_find("ade://session/abc").is_some()
        });
        assert!(chip.unwrap(), "the session link has no chip");
    }

    #[test]
    fn a_plan_question_is_one_choice_with_titles() {
        let next = json!({"type": "string", "oneOf": [{"const": "implement", "title": "Implement the plan"}, {"const": "keep", "title": "Keep planning"}]});
        let (field, choices) = single_choice(&json!({"properties": {"next": next}})).unwrap();
        assert_eq!((field.as_str(), choices[0].1.as_str(), choices.len()), ("next", "Implement the plan", 2));
        assert!(single_choice(&json!({"properties": {"a": {"type": "string"}, "b": {"type": "string"}}})).is_none());
    }
    #[gpui_kit::test]
    fn a_missing_folder_gets_a_banner_and_a_chosen_folder_takes_its_place(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let gone = root.join("gone").to_string_lossy().into_owned();
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&gone, Vec::new()), cx).unwrap());
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
            view = Some(thread.clone());
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("missing-choose").is_some());
        })
        .unwrap();
        view.update(cx, |view, cx| view.relocate(&root, cx));
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("missing-choose").is_none());
        })
        .unwrap();
        assert_eq!(session.read_with(cx, |session, _| session.meta.cwd.clone()), root.to_string_lossy());
    }

    #[gpui_kit::test]
    fn a_prompt_from_diff_comments_shows_as_a_card_of_its_comments(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-m3-thread-review-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let comment = |path: &str, text: &str| crate::review::Comment { path: path.into(), start: 2, end: 2, removed: false, text: text.into() };
        let text = crate::review::comments_prompt(&[comment("a.rs", "one"), comment("b.rs", "two")]);
        session.update(cx, |session, cx| session.push(vec![Event::User { text, attachments: Vec::new() }], cx));
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("review-comment", 1usize)).is_some() && window.try_find(("review-comment", 2usize)).is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn the_turn_row_sits_under_the_reply_while_it_runs_and_heads_the_turn_once_it_ends(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-worked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let window = cx.add_window(|window, cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
        let footer_at = |cx: &mut TestAppContext| window.update(cx, |view, _, _| view.rows.iter().position(|row| matches!(row, Row::Footer { .. }))).unwrap();
        // Applied directly: a pushed TurnStart would take the wake hold on another thread.
        let apply = |events: Vec<Event>, cx: &mut TestAppContext| {
            window
                .update(cx, |view, _, cx| {
                    for event in events {
                        view.apply(0, event, false, cx);
                    }
                })
                .unwrap()
        };
        apply(vec![Event::User { text: "hi".into(), attachments: Vec::new() }, Event::TurnStart, Event::AgentText { text: "Done.".into() }], cx);
        assert_eq!(footer_at(cx), Some(2));
        apply(vec![Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }], cx);
        assert_eq!(footer_at(cx), Some(1));
    }

    #[gpui_kit::test]
    fn the_worktree_steps_share_one_line_until_the_first_prompt(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let window = cx.add_window(|window, cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
        let note = |text: &str| Event::Notice { text: text.into() };
        let events =
            vec![note("Creating ade/1"), note("Worktree ready on ade/1"), Event::User { text: "hi".into(), attachments: Vec::new() }, note("Moved to /tmp/x"), note("Branch renamed to ade/fix")];
        let notes = window
            .update(cx, |view, _, cx| {
                for event in events {
                    view.apply(0, event, false, cx);
                }
                view.rows.iter().filter_map(|row| if let Row::Note { text } = row { Some(text.to_string()) } else { None }).collect::<Vec<_>>()
            })
            .unwrap();
        assert_eq!(notes, ["Worktree ready on ade/1", "Moved to /tmp/x", "Branch renamed to ade/fix"]);
    }

    #[gpui_kit::test]
    fn the_setup_card_shows_each_line_of_the_script_as_it_comes_and_goes_when_it_ends(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-thread-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), Vec::new()), cx).unwrap());
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let thread = cx.new(|cx| ThreadView::new(session.clone(), ToolCalls::All, window, cx));
            gpui_kit::base::Root::new(thread, window, cx)
        });
        let card_shown = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.try_find("setup-card").is_some()
            })
            .unwrap()
        };
        assert!(!card_shown(cx));
        session.update(cx, |session, cx| session.push_setup_output("bun install v1.3".into(), cx));
        cx.run_until_parked();
        assert!(card_shown(cx));
        session.update(cx, |session, cx| session.clear_setup_output(cx));
        cx.run_until_parked();
        assert!(!card_shown(cx));
    }
}
