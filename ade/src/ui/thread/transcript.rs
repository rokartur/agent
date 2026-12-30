//! A session's transcript (`thread-view.tsx`): a virtual list that follows new output while it is scrolled to the end,
//! holds a prompt just sent at the top while its answer grows under it, and finds, folds, quotes and steps through its
//! turns. What a row looks like is in `row`; what its actions do is the session view's, which hears them as `Act`.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_core::store::ToolCalls;
use gpui_kit::base::{ElementExt as _, TextSelection};
use gpui_kit::component::input as field;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, FollowMode, InspectedPart, KeyDownEvent, ListAlignment, ListOffset, ListState, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, Role, ScrollDelta, ScrollEvent, SharedString, Subscription, Task, Window, anchored, canvas, deferred, div, list, point, px,
};

use super::conversation::{Changed, Conversation};
use super::prose::{OnLink, Seen, Spoken};
use super::rows::{Body, Call, DiffLine, Match, Row, find_matches, open_request};
use super::shown::{self, CITATION_MAX, Citation, Copies, ForkRequest, Options, Pin, Retry, Shown};
use super::whole::{self, Widths};
use super::{controls, rail};
use crate::look::{look, radius, text};
use crate::prefs;
use crate::query::Held;
use crate::ui::diagnostics::feedback;
use crate::ui::icons::icon;
use crate::ui::kit::scroll_area::{Kind, Scrollbars};
use crate::ui::kit::sideways::Sideways;
use crate::ui::nav::DiffRequest;
use crate::ui::voice::read_aloud::{self, Reader};
use ade_host::diagnostics::feedback::FeedbackRequest;
use ade_host::window::SessionInfo;

/// From the end, within which the list keeps following new output.
const FOLLOW_SLACK: Pixels = px(32.);
/// The space over the first row and under the last, as T3 Code's list header and footer leave. The first is also how far
/// below the top a prompt just sent stays: T3 Code's CHAT_TIMELINE_ANCHOR_OFFSET.
fn list_start() -> Pixels {
    crate::look::page::px(24.)
}
fn list_end() -> Pixels {
    crate::look::page::px(16.)
}
/// The chat column, `--chat-content-max-width` in T3 Code.
pub const LANE: Pixels = px(736.);
/// Rows are drawn this far out of view, so that a fast scroll shows no gap.
const OVERDRAW: Pixels = px(600.);
const FLASH: Duration = Duration::from_millis(1600);
/// How long the check stands where something was copied.
const COPIED: Duration = Duration::from_millis(1600);
/// A line of the thread, as the detents of a wheel and the scroll commands count them.
const LINE: Pixels = px(24.);
/// What the list itself moves for a line of the wheel.
const LIST_LINE: Pixels = px(20.);
/// What a step of an arrow key scrolls, as Chromium's.
const STEP: Pixels = px(40.);

/// What the session lets the transcript offer now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    pub rewind: bool,
    pub edit: bool,
    pub cite: bool,
    pub reply: bool,
    pub retry: bool,
    pub fork: bool,
    /// The agent can summarize the history a fork takes.
    pub summarize: bool,
    pub side_chat: bool,
    pub subagents: bool,
    pub diff: bool,
    /// The window has its own browser.
    pub browser: bool,
    /// A visual answer may show pictures of the session's folder.
    pub local_images: bool,
}

/// What the person asks for in the transcript.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// `modified`: with the platform's modifier held.
    Link {
        url: String,
        modified: bool,
    },
    Browser(String),
    /// In the system's browser.
    Outside(String),
    /// Watch a session on a linked computer.
    Watch(super::calls::LinkedSession),
    Edit(String),
    /// Rewind to the `nth` current prompt, which reads `prompt`.
    Rewind {
        nth: usize,
        prompt: String,
    },
    Fork(ForkRequest),
    /// For the composer; `cited` tells the transcript that it took it. With the bounds of the cited text in the
    /// window.
    Cite(Citation, Bounds<Pixels>),
    Reply(Citation),
    SideChat(Citation),
    Retry(Retry),
    Subagent(String),
    Diff(DiffRequest),
}

impl EventEmitter<Act> for Transcript {}

/// The preferences that change what the rows show or how high they are.
#[derive(Clone, Copy, PartialEq)]
struct Drawn(prefs::Streaming, bool, bool);

impl Drawn {
    fn now(cx: &App) -> Drawn {
        let prefs = prefs::get(cx);
        Drawn(prefs.response_streaming_mode, prefs.word_wrap, prefs.math)
    }
}

/// The recorded diffs drawn lately: by row, call and part.
type Diffs = HashMap<(i64, usize, usize), (Rc<Call>, Rc<Vec<DiffLine>>)>;

/// The part of a row that is open: the row itself, or one of its calls.
pub type Part = (i64, Option<usize>);

struct Find {
    field: Entity<field::InputState>,
    query: String,
    at: usize,
    matches: Vec<Match>,
    _events: Subscription,
}

/// T3 Code's anchoring: a prompt just sent is held at the top, with room under its reply to grow into, until its turn's
/// first tool activity hands the view back to the end. A scroll of the user's lets go of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    id: i64,
    held: bool,
}

/// A selection inside the quotable text of one row, and where its bar stands, from the row's top left.
struct Picked {
    id: i64,
    text: String,
    /// From the selection's start to the end of its row's text: what "Read from here" reads.
    rest: String,
    top: Pixels,
    bottom: Pixels,
    center: Pixels,
}

/// Output of a command only this tab may show, under the last row while no prompt follows it.
pub struct CommandText {
    pub command: SharedString,
    pub text: SharedString,
    pub prompt: Option<i64>,
}

pub struct Transcript {
    pub conversation: Entity<Conversation>,
    pub session: SharedString,
    /// The folder a prompt's attachments are named from, None for a session elsewhere.
    pub folder: Option<SharedString>,
    pub can: Can,
    pub tool_calls: ToolCalls,
    focus: FocusHandle,
    pub(super) list: ListState,
    /// The rows the list has; it draws one item more, with the room under a held prompt.
    pub(super) shown: Shown,
    copies: Copies,
    /// The first row of the turn that runs, by its index in the conversation's rows.
    pub(super) running: usize,
    pub(super) last: HashSet<usize>,
    pub(super) folded: HashSet<i64>,
    pub(super) streaming: Pin,
    /// The shown index of the answer still coming.
    pub(super) streamed: Option<usize>,
    pub(super) asked: Option<i64>,
    open: HashSet<Part>,
    /// The person's own choice over the host's `expand_tools`.
    every: Option<bool>,
    flipped: HashSet<i64>,
    find: Option<Find>,
    anchor: Option<Anchor>,
    /// The last prompt seen, once there was something to see.
    seen: Option<Option<i64>>,
    opened: bool,
    room: Pixels,
    behind: bool,
    /// A row that comes to the middle once what is around it has its height.
    centers: Option<i64>,
    /// What a long step has still to go: the list knows no height of rows it never drew, and drew those near the view.
    rest: Pixels,
    /// How far the wheel was turned since the last frame, beyond what the list itself moved for its lines.
    wheeled: Pixels,
    /// How wide its rows are.
    width: Rc<Cell<Pixels>>,
    /// The person scrolled since the last layout, and where the list was in it.
    moved: bool,
    was: Pixels,
    /// Whether the wheel last turned up since then.
    turned_up: Option<bool>,
    pub(super) flash: Option<(i64, Task<()>)>,
    pub(super) command: Option<CommandText>,
    pub(super) closed_visual: Option<i64>,
    pressed: Option<Point<Pixels>>,
    picked: Option<Picked>,
    dismissed: Option<String>,
    pub(super) copied: HashMap<(i64, &'static str), Task<()>>,
    /// The texts of the rows drawn lately, which a frame does not copy again.
    texts: HashMap<i64, (Rc<Row>, SharedString)>,
    diffs: Diffs,
    pub(super) decisions: BTreeMap<u64, super::row::Decision>,
    /// The sessions a prompt names, asked for with the first one.
    pub(super) sessions: Option<(Held<Vec<SessionInfo>>, Subscription)>,
    pub(super) on_link: OnLink,
    /// The preferences the rows were last read with.
    drawn: Drawn,
    pub(super) reader: Entity<Reader>,
    seen_words: Seen,
    pub(super) frames: super::frames::Frames,
    visible: bool,
    tick: Option<Task<()>>,
    /// The reports the agent filed, and those under each shown row.
    feedback: Held<Vec<FeedbackRequest>>,
    pub(super) filed: BTreeMap<usize, Vec<FeedbackRequest>>,
    _heard: Vec<Subscription>,
}

impl Transcript {
    pub fn new(conversation: Entity<Conversation>, window: &mut Window, cx: &mut Context<Transcript>) -> Transcript {
        let reader = read_aloud::reader(window, cx);
        let list = ListState::new(1, ListAlignment::Top, OVERDRAW);
        list.set_follow_mode(FollowMode::Tail);
        let me = cx.weak_entity();
        // The list is borrowed while it tells of a scroll: nothing here may ask it anything yet.
        list.set_scroll_handler(move |_, _, cx| {
            let me = me.clone();
            cx.defer(move |cx| {
                let _ = me.update(cx, |this, cx| {
                    this.moved = true;
                    this.let_go();
                    cx.notify();
                });
            });
        });
        let session: SharedString = conversation.read(cx).id.clone().into();
        let (reports, [answered, _]) = feedback::follow(&session, cx);
        let heard = vec![
            answered,
            cx.observe(&*reports, |this, _, cx| this.file(cx)),
            cx.subscribe(&conversation, |this, _, event, cx| {
                if matches!(event, Changed::Read) {
                    this.texts.clear();
                }
                this.sync(cx);
            }),
            cx.observe(&conversation, |this, _, cx| this.sync(cx)),
            cx.observe(&reader, |this, _, cx| this.follow_voice(cx)),
            cx.on_release({
                let reader = reader.clone();
                // Leaving the thread stops its voice.
                move |this, cx| {
                    let owner = reader.read(cx).owner.clone().filter(|owner| this.reads(owner).is_some());
                    if let Some(owner) = owner {
                        reader.update(cx, |reader, cx| reader.stop(Some(&owner), cx));
                    }
                }
            }),
        ];
        let mut this = Transcript {
            conversation,
            session,
            folder: None,
            can: Can::default(),
            tool_calls: ToolCalls::default(),
            focus: cx.focus_handle().tab_stop(true),
            list,
            shown: Shown::default(),
            copies: Copies::default(),
            running: 0,
            last: HashSet::new(),
            folded: HashSet::new(),
            streaming: Pin { turn: None, mode: prefs::get(cx).response_streaming_mode },
            streamed: None,
            asked: None,
            open: HashSet::new(),
            every: None,
            flipped: HashSet::new(),
            find: None,
            anchor: None,
            seen: None,
            opened: false,
            room: px(0.),
            behind: false,
            centers: None,
            rest: px(0.),
            wheeled: px(0.),
            width: Rc::default(),
            moved: false,
            was: px(0.),
            turned_up: None,
            flash: None,
            command: None,
            closed_visual: None,
            pressed: None,
            picked: None,
            dismissed: None,
            copied: HashMap::new(),
            texts: HashMap::new(),
            diffs: HashMap::new(),
            decisions: BTreeMap::new(),
            sessions: None,
            on_link: super::row::on_link(cx),
            drawn: Drawn::now(cx),
            reader,
            seen_words: Seen::default(),
            frames: Default::default(),
            visible: true,
            tick: None,
            feedback: reports,
            filed: BTreeMap::new(),
            _heard: heard,
        };
        this.sync(cx);
        this
    }

    /// What `agent` says of how its own sessions show, None for another agent: its records may hold it from before a
    /// handoff.
    fn host<'a>(&self, cx: &'a App) -> Option<&'a ade_core::event::TranscriptPreferences> {
        let conversation = self.conversation.read(cx);
        let served = conversation.live.read(cx).transcript.as_ref().is_some_and(|transcript| transcript.served);
        conversation.shown.thread.transcript.as_ref().filter(|_| served)
    }

    pub(super) fn inline_diffs(&self, cx: &App) -> bool {
        self.host(cx).is_some_and(|host| host.inline_diffs)
    }

    fn expanded(&self, cx: &App) -> bool {
        self.every.unwrap_or_else(|| self.host(cx).is_some_and(|host| host.expand_tools))
    }

    /// Whether the row is open before anyone touched it.
    fn opens(&self, row: &Row, cx: &App) -> bool {
        match row.body {
            Body::Tools { .. } => self.expanded(cx),
            Body::Thought(_) => self.expanded(cx) && self.host(cx).is_none_or(|host| host.expand_thinking),
            _ => super::row::follow_up_sender(row).is_some() && self.expanded(cx),
        }
    }

    pub(super) fn is_open(&self, row: &Row, part: Option<usize>, cx: &App) -> bool {
        self.opens(row, cx) != self.open.contains(&(row.id, part))
    }

    /// The session came to the front or went behind another tab: a hidden one has no clock.
    pub fn show(&mut self, visible: bool, cx: &mut Context<Transcript>) {
        self.visible = visible;
        self.frames.show(visible, cx);
        self.clock(cx);
    }

    /// A page of the window lies over the thread, or no longer does: a web page would show through and take its clicks.
    pub fn cover(&mut self, covered: bool, cx: &mut Context<Transcript>) {
        if std::mem::replace(&mut self.frames.covered, covered) != covered {
            cx.notify();
        }
    }

    /// Reads the conversation's rows again and tells the list what changed of them.
    pub fn sync(&mut self, cx: &mut Context<Transcript>) {
        let conversation = self.conversation.clone();
        let conversation = conversation.read(cx);
        let rows = conversation.rows();
        let preferences = prefs::get(cx);
        let turn = rows.last().filter(|row| row.open_footer().is_some()).map(|row| row.id);
        let at_last_prompt = preferences.open_at_last_prompt;
        self.streaming = self.streaming.follow(turn, preferences.response_streaming_mode);
        self.folded = if self.tool_calls == ToolCalls::Zen {
            HashSet::new()
        } else if self.expanded(cx) {
            self.flipped.clone()
        } else {
            rows.iter().filter(|row| row.footer().is_some_and(|footer| footer.ended.is_some()) && !self.flipped.contains(&row.id)).map(|row| row.id).collect()
        };
        let finding = self.find.is_some();
        let options = Options { tool_calls: self.tool_calls, streaming: self.streaming.mode, finding, folded: &self.folded };
        let shown = shown::shown_rows(rows, &options, &mut self.copies);
        self.running = shown::running_from(rows);
        self.last = shown::final_replies(rows, self.running);
        self.asked = open_request(rows).map(|row| row.id);
        self.streamed = if conversation.working() {
            let from = self.running;
            shown.rows.iter().zip(&shown.source).enumerate().rev().take_while(|(_, (_, source))| **source >= from).find(|(_, (row, _))| row.is_text()).map(|(ix, _)| ix)
        } else {
            None
        };
        let work = |row: &Rc<Row>| matches!(row.body, Body::Tools { .. } | Body::Subagent { .. } | Body::Permission(_) | Body::Question(_) | Body::Html { .. });
        let (loaded, replayed) = (conversation.loaded(cx), conversation.shown.thread.replayed_to);
        let prompt = rows.iter().rfind(|row| row.is_user()).map(|row| row.id);
        let empty = rows.is_empty();
        // The prompt that is held is gone, or its turn began to work.
        let released = self.anchor.is_some_and(|anchor| {
            let Some(at) = rows.iter().position(|row| row.id == anchor.id) else { return true };
            rows.iter().skip((at + 1).max(self.running)).any(work)
        });
        self.splice(shown);
        self.file(cx);
        let rows = &self.shown.rows;

        if !self.opened && !rows.is_empty() {
            self.opened = true;
            if at_last_prompt && let Some(at) = shown::opening_row(rows) {
                self.to_top(at);
            }
        }
        if released && let Some(anchor) = self.anchor.take() {
            self.room = px(0.);
            self.remeasure_end();
            if anchor.held {
                self.list.set_follow_mode(FollowMode::Tail);
            }
        }
        if !empty || loaded {
            // A prompt newer than the last one seen is held at the top; not on opening, nor after a rewind or a reload,
            // which bring back an older one. A new thread's first prompt is newer than none.
            let before = self.seen.replace(prompt);
            if let (Some(before), Some(prompt)) = (before, prompt)
                && before.is_none_or(|before| prompt > before)
            {
                self.behind = false;
                // A replay opens the thread anew: at its end, or at its last prompt.
                if prompt >= replayed || at_last_prompt {
                    self.hold(prompt);
                } else {
                    self.anchor = None;
                    self.list.set_follow_mode(FollowMode::Tail);
                }
            }
        }
        if let Some(find) = &mut self.find {
            find.matches = find_matches(&self.shown.rows, &find.query);
        }
        if self.picked.as_ref().is_some_and(|picked| !self.shown.rows.iter().any(|row| row.id == picked.id)) {
            self.picked = None;
        }
        self.clock(cx);
        cx.notify();
    }

    /// Gives the list the new rows, keeping what it measured of those that did not change.
    fn splice(&mut self, shown: Shown) {
        let (old, new) = (&self.shown.rows, &shown.rows);
        let head = old.iter().zip(new).take_while(|(old, new)| old.id == new.id).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(old, new)| old.id == new.id).count();
        let (gone, come) = (head..old.len() - tail, new.len() - head - tail);
        let ends = old[..head].iter().zip(&new[..head]).enumerate();
        let after = old[old.len() - tail..].iter().zip(&new[new.len() - tail..]).enumerate().map(|(ix, pair)| (new.len() - tail + ix, pair));
        let changed: Vec<usize> = ends.chain(after).filter(|(_, (old, new))| !Rc::ptr_eq(old, new)).map(|(ix, _)| ix).collect();
        if !gone.is_empty() || come > 0 {
            self.list.splice(gone, come);
        }
        for ix in changed {
            self.list.remeasure_items(ix..ix + 1);
        }
        self.shown = shown;
    }

    /// Puts each report under the last shown row of its turn.
    fn file(&mut self, cx: &mut Context<Transcript>) {
        let mut filed = BTreeMap::new();
        if let Some(reports) = self.feedback.data(cx).filter(|reports| !reports.is_empty()) {
            let turns: Vec<u64> = reports.iter().map(|report| report.turn).collect();
            let (mut places, end) = shown::feedback_places(self.conversation.read(cx).rows(), &self.shown, &turns);
            if let Some(last) = self.shown.rows.len().checked_sub(1).filter(|_| !end.is_empty()) {
                places.entry(last).or_default().extend(end);
            }
            filed = places.into_iter().map(|(ix, cards)| (ix, cards.into_iter().map(|card| reports[card].clone()).collect())).collect();
        }
        let before = std::mem::replace(&mut self.filed, filed);
        if before == self.filed {
            return;
        }
        for ix in before.keys().chain(self.filed.keys()).filter(|ix| **ix < self.shown.rows.len()) {
            self.list.remeasure_items(*ix..*ix + 1);
        }
        cx.notify();
    }

    fn remeasure_end(&self) {
        let last = self.shown.rows.len();
        self.list.remeasure_items(last..last + 1);
    }

    fn hold(&mut self, prompt: i64) {
        let Some(at) = self.position(prompt) else { return };
        self.anchor = Some(Anchor { id: prompt, held: true });
        // Enough for the prompt to reach its place before anything under it is measured.
        self.room = self.list.viewport_bounds().size.height;
        self.remeasure_end();
        self.list.set_follow_mode(FollowMode::Normal);
        self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
    }

    fn position(&self, id: i64) -> Option<usize> {
        self.shown.rows.iter().position(|row| row.id == id)
    }

    /// The prompt is no longer held; the room under it stays until its turn works or the view comes to the end.
    fn let_go(&mut self) {
        if let Some(anchor) = self.anchor.as_mut().filter(|anchor| anchor.held) {
            anchor.held = false;
            let top = self.list.logical_scroll_top();
            self.list.set_follow_mode(FollowMode::Tail);
            self.list.scroll_to(top);
        }
    }

    /// Neither the end nor a held prompt moves the view any more.
    fn release(&mut self) {
        self.let_go();
        self.list.pause_following_tail();
    }

    pub fn go_to_end(&mut self, cx: &mut Context<Transcript>) {
        self.behind = false;
        if self.anchor.take().is_some() {
            self.room = px(0.);
            self.remeasure_end();
        }
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Shows the row at shown index `ix` at the top.
    pub(super) fn show_row(&mut self, ix: usize, cx: &mut Context<Transcript>) {
        self.release();
        self.to_top(ix);
        cx.notify();
    }

    /// The row itself stands at the top, without the room the list has over its first one.
    fn to_top(&self, ix: usize) {
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: list_start() });
    }

    /// The first row in view, one that shows in the room over the list too.
    pub(super) fn top_row(&self) -> usize {
        let top = self.list.logical_scroll_top();
        if top.offset_in_item < list_start() { top.item_ix.saturating_sub(1) } else { top.item_ix }
    }

    /// Shows it in the middle of the view.
    fn center_row(&mut self, ix: usize, cx: &mut Context<Transcript>) {
        self.release();
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
        self.centers = self.shown.rows.get(ix).map(|row| row.id);
        cx.notify();
    }

    /// Scrolls by no more than what is drawn around the view; the rest follows in the next frames.
    fn scroll(&mut self, by: Pixels, cx: &mut Context<Transcript>) {
        let now = by.clamp(-OVERDRAW * 0.9, OVERDRAW * 0.9);
        self.rest = by - now;
        self.list.scroll_by(now);
        cx.notify();
    }

    /// Scrolls row `id` into view and marks it; false when the thread does not show it.
    pub fn reveal(&mut self, id: i64, cx: &mut Context<Transcript>) -> bool {
        let Some(ix) = self.position(id) else { return false };
        self.center_row(ix, cx);
        let fades = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |this, cx| {
                this.flash = None;
                cx.notify();
            });
        });
        self.flash = Some((id, fades));
        true
    }

    /// The step to the turn before or after the one at the top.
    pub fn step_turn(&mut self, forward: bool, cx: &mut Context<Transcript>) {
        let starts = shown::turn_starts(&self.shown.rows);
        if let Some(ix) = shown::step_turn(&starts, self.top_row(), forward) {
            self.show_row(ix, cx);
        }
    }

    pub fn scroll_lines(&mut self, lines: f32, cx: &mut Context<Transcript>) {
        self.release();
        self.scroll(LINE * lines, cx);
    }

    pub fn go_to_start(&mut self, cx: &mut Context<Transcript>) {
        self.release();
        self.list.scroll_to(ListOffset::default());
        cx.notify();
    }

    pub fn scroll_page(&mut self, forward: bool, cx: &mut Context<Transcript>) {
        self.release();
        let view = self.list.viewport_bounds().size.height;
        self.scroll(if forward { view } else { -view }, cx);
        self.moved = true;
    }

    /// Opens every call and thought, or closes them, as Ctrl+O does in the terminal.
    pub fn toggle_details(&mut self, cx: &mut Context<Transcript>) {
        self.every = Some(!self.expanded(cx));
        self.flipped.clear();
        self.open.clear();
        self.sync(cx);
        self.list.remeasure();
    }

    /// A row opened or closed keeps its trigger where it was, so the follow stops; it resumes at the end.
    pub(super) fn toggle(&mut self, id: i64, part: Option<usize>, cx: &mut Context<Transcript>) {
        self.list.pause_following_tail();
        if !self.open.remove(&(id, part)) {
            self.open.insert((id, part));
        }
        if let Some(ix) = self.position(id) {
            self.list.remeasure_items(ix..ix + 1);
        }
        cx.notify();
    }

    pub(super) fn fold(&mut self, id: i64, cx: &mut Context<Transcript>) {
        self.list.pause_following_tail();
        if !self.flipped.remove(&id) {
            self.flipped.insert(id);
        }
        self.sync(cx);
    }

    /// Shows `text` under the last row; it goes with the next prompt.
    pub fn say(&mut self, command: SharedString, text: SharedString, cx: &mut Context<Transcript>) {
        let prompt = self.last_prompt(cx);
        // Another command's output comes folded.
        if self.command.as_ref().is_some_and(|before| before.command != command) {
            self.open.remove(&(i64::MIN, None));
        }
        self.command = Some(CommandText { command, text, prompt });
        self.remeasure_end();
        cx.notify();
    }

    fn last_prompt(&self, cx: &App) -> Option<i64> {
        self.conversation.read(cx).rows().iter().rfind(|row| row.is_user()).map(|row| row.id)
    }

    /// Reads where the list came to: how much room a held prompt needs, and whether the end is in view.
    fn settle(&mut self, cx: &mut Context<Transcript>) {
        self.frames.settle(cx);
        self.wheeled = px(0.);
        let scrolled = self.scrolled();
        let back = scrolled < std::mem::replace(&mut self.was, scrolled);
        let view = self.list.viewport_bounds();
        if let Some(row) = self.centers.take()
            && let Some(at) = self.position(row).and_then(|ix| self.list.bounds_for_item(ix))
        {
            let above = ((view.size.height - at.size.height) / 2. - list_start()).max(px(0.));
            return self.scroll(at.top() - view.top() - list_start() - above, cx);
        }
        let top = self.list.logical_scroll_top();
        if self.rest < px(0.) && top.item_ix == 0 && top.offset_in_item <= px(0.) {
            self.rest = px(0.);
        }
        if self.rest != px(0.) {
            return self.scroll(self.rest, cx);
        }
        let end = self.list.bounds_for_item(self.shown.rows.len());
        let mut changed = false;
        if let Some(anchor) = self.anchor
            && let Some(prompt) = self.position(anchor.id).and_then(|ix| self.list.bounds_for_item(ix))
        {
            // The turn is longer than the view once its end is not measured with its prompt at the top.
            let room = end.map_or(px(0.), |end| (view.size.height - list_start() - list_end() - (end.top() - prompt.top())).max(px(0.))).ceil();
            // Whole, and never too little: the prompt would stand a part of a pixel under its place.
            if self.room < room || self.room > room + px(1.) {
                self.room = room;
                self.remeasure_end();
                changed = true;
            }
            // A view grown taller, as over a composer that lost a line, had no room for the prompt at its place.
            if anchor.held
                && (prompt.top() - view.top() - list_start()).abs() > px(0.5)
                && let Some(at) = self.position(anchor.id)
            {
                self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
                changed = true;
            }
        }
        let held = self.anchor.is_some_and(|anchor| anchor.held);
        let at_end = end.is_some_and(|end| end.top() + list_end() - view.bottom() < FOLLOW_SLACK);
        // The first steps up are still within the slack. To follow again there would take the person back down. The wheel
        // says which way it turned: at a new width the list counts from another row, and `scrolled` with it.
        let up = self.turned_up.take().unwrap_or(back);
        if std::mem::take(&mut self.moved) && at_end && !held && !up && !self.list.is_following_tail() {
            self.go_to_end(cx);
        }
        let behind = !at_end && !held && !self.shown.rows.is_empty();
        if behind != self.behind {
            self.behind = behind;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Brings the shown row `ix` to the top, as a click in the small preview asks.
    pub(super) fn scroll_to_row(&mut self, ix: usize, cx: &mut Context<Transcript>) {
        self.let_go();
        self.list.pause_following_tail();
        self.to_top(ix);
        cx.notify();
    }

    /// Ticks once a second while a turn runs in view, for its clock and those of its calls.
    fn clock(&mut self, cx: &mut Context<Transcript>) {
        let runs = self.visible && self.conversation.read(cx).working();
        if !runs {
            self.tick = None;
        } else if self.tick.is_none() {
            self.tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// The row's text for drawing, copied once a change of the row.
    pub(super) fn words(&mut self, row: &Rc<Row>, text: &str) -> SharedString {
        if let Some((of, words)) = self.texts.get(&row.id)
            && Rc::ptr_eq(of, row)
        {
            return words.clone();
        }
        if self.texts.len() > 256 {
            self.texts.clear();
        }
        let words: SharedString = text.to_string().into();
        self.texts.insert(row.id, (row.clone(), words.clone()));
        words
    }

    /// The lines of the `nth` diff of a call, worked out once.
    pub(super) fn diff(&mut self, row: i64, ix: usize, nth: usize, call: &Rc<Call>, lines: impl FnOnce() -> Vec<DiffLine>) -> Rc<Vec<DiffLine>> {
        let known = self.diffs.get(&(row, ix, nth)).filter(|(of, _)| Rc::ptr_eq(of, call)).map(|(_, lines)| lines.clone());
        known.unwrap_or_else(|| {
            if self.diffs.len() > 256 {
                self.diffs.clear();
            }
            let lines = Rc::new(lines());
            self.diffs.insert((row, ix, nth), (call.clone(), lines.clone()));
            lines
        })
    }

    pub(super) fn copy(&mut self, id: i64, what: &'static str, text: String, cx: &mut Context<Transcript>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let back = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied.remove(&(id, what));
                cx.notify();
            });
        });
        self.copied.insert((id, what), back);
        cx.notify();
    }

    // Reading aloud.

    /// The row a reading's owner names here.
    fn reads(&self, owner: &str) -> Option<i64> {
        owner.strip_prefix(&*self.session)?.strip_prefix('-')?.parse().ok().filter(|id| *id >= 0)
    }

    /// The reader said another word: its row is drawn again, and comes into view while the view follows.
    fn follow_voice(&mut self, cx: &mut Context<Transcript>) {
        cx.notify();
        let reader = self.reader.read(cx);
        let Some(row) = reader.owner.as_ref().and_then(|owner| self.reads(owner)).filter(|_| !reader.detached) else { return };
        if let Some(ix) = self.position(row)
            && self.list.bounds_for_item(ix).is_none()
        {
            self.show_row(ix, cx);
        }
    }

    /// The word a voice says now in the row `id`.
    pub(super) fn spoken(&self, id: i64, cx: &mut Context<Transcript>) -> Option<Spoken> {
        let reader = self.reader.read(cx);
        reader.owner.as_ref().and_then(|owner| self.reads(owner)).filter(|row| *row == id)?;
        let (me, detached) = (cx.weak_entity(), reader.detached);
        // It is drawn already where it stands; the list moves for the next frame.
        let shown = move |word: gpui_kit::Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            if !detached {
                let me = me.clone();
                window.defer(cx, move |_, cx| drop(me.update(cx, |this, cx| this.keep_in_view(word, cx))));
            }
        };
        Some(Spoken { text: reader.text.clone(), range: reader.word.clone(), seen: self.seen_words.clone(), shown: Rc::new(shown) })
    }

    fn keep_in_view(&mut self, word: gpui_kit::Bounds<Pixels>, cx: &mut Context<Transcript>) {
        let view = self.list.viewport_bounds();
        self.release();
        if word.top() < view.top() + px(12.) || word.bottom() > view.bottom() - px(12.) {
            self.list.scroll_by(word.top() - view.top() - view.size.height / 3.);
            cx.notify();
        }
    }

    /// The person moves the view: it no longer follows the voice.
    fn detach(&mut self, cx: &mut Context<Transcript>) {
        if self.reader.read(cx).owner.as_ref().is_some_and(|owner| self.reads(owner).is_some()) {
            self.reader.update(cx, |reader, cx| reader.follow(false, cx));
        }
    }

    /// A click on a word of the reply being read goes on from there.
    fn read_from(&mut self, at: Point<Pixels>, cx: &mut Context<Transcript>) {
        let Some(owner) = self.reader.read(cx).owner.clone().filter(|owner| self.reads(owner).is_some()) else { return };
        let seen = self.seen_words.borrow();
        let Some(texts) = seen.as_ref() else { return };
        let text = self.reader.read(cx).text.clone();
        let whole = texts.whole();
        let from = texts.index_at(at).and_then(|index| super::prose::spoken_at(&whole, &text, index));
        drop(seen);
        if let Some(from) = from {
            self.reader.update(cx, |reader, cx| reader.read_text(&owner, text, from, cx));
        }
    }

    // Finding.

    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Transcript>) {
        if self.find.is_none() {
            let field = cx.new(|cx| field::InputState::new(window, cx).placeholder("Find in thread"));
            let events = cx.subscribe_in(&field, window, |this, field, event: &field::InputEvent, _, cx| {
                if matches!(event, field::InputEvent::Change) {
                    let query = field.read(cx).value().to_string();
                    this.search(query, cx);
                }
            });
            self.find = Some(Find { field, query: String::new(), at: 0, matches: Vec::new(), _events: events });
            // Finding shows answers a fold or a mode hides.
            self.sync(cx);
        }
        if let Some(find) = &self.find {
            find.field.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        }
        cx.notify();
    }

    fn search(&mut self, query: String, cx: &mut Context<Transcript>) {
        let matches = find_matches(&self.shown.rows, &query);
        if let Some(find) = &mut self.find {
            (find.query, find.at, find.matches) = (query, 0, matches);
        }
        self.show_match(cx);
    }

    fn step_find(&mut self, forward: bool, cx: &mut Context<Transcript>) {
        if let Some(find) = self.find.as_mut().filter(|find| !find.matches.is_empty()) {
            let count = find.matches.len();
            find.at = if forward { (find.at + 1) % count } else { (find.at + count - 1) % count };
        }
        self.show_match(cx);
    }

    fn end_find(&mut self, window: &mut Window, cx: &mut Context<Transcript>) {
        self.find = None;
        self.focus.focus(window, cx);
        self.sync(cx);
    }

    /// The match shown: its row opens, so that it is drawn, and comes into view.
    fn show_match(&mut self, cx: &mut Context<Transcript>) {
        cx.notify();
        let Some(found) = self.find.as_ref().and_then(|find| find.matches.get(find.at).copied()) else { return };
        let row = self.shown.rows[found.row].clone();
        if self.opens(&row, cx) {
            self.open.remove(&(row.id, None));
        } else {
            self.open.insert((row.id, None));
        }
        self.list.remeasure_items(found.row..found.row + 1);
        self.center_row(found.row, cx);
    }

    /// What finding marks in the row at `ix`: the query, and which of its matches is the one shown.
    pub(super) fn marks(&self, ix: usize) -> Option<super::prose::Marks> {
        let find = self.find.as_ref().filter(|find| !find.query.is_empty())?;
        let current = find.matches.get(find.at).filter(|found| found.row == ix).map(|found| found.nth);
        Some(super::prose::Marks { query: find.query.to_lowercase().into(), current })
    }

    /// Tells the end to end tests the rows next to the view, as the page kept `overscan` of them on each side in its document.
    fn tell_beside(&self, window: &mut Window) {
        const OVERSCAN: usize = 6;
        let (view, count) = (self.list.viewport_bounds(), self.shown.rows.len());
        let (first, laid) = (self.top_row().min(count), self.list.logical_scroll_top().item_ix.min(count));
        let shown = |ix: &usize| self.list.bounds_for_item(*ix).is_some_and(|bounds| bounds.top() < view.bottom());
        let end = (laid..count).take_while(shown).last().map_or(laid, |last| last + 1);
        let above = (first.saturating_sub(OVERSCAN)..first).map(|ix| (ix, view.top() - px(40.) * (first - ix) as f32));
        let below = (end..(end + OVERSCAN).min(count)).map(|ix| (ix, view.bottom() + px(40.) * (ix - end) as f32));
        for (ix, y) in above.chain(below) {
            let row = &self.shown.rows[ix];
            let bounds = gpui_kit::Bounds::new(point(view.left(), y), gpui_kit::size(view.size.width, px(40.)));
            let data = vec![("row", super::row::kind_of(&row.body).into()), ("index", ix.to_string()), ("reading-id", format!("{}-{}", self.session, row.id)), ("beside", String::new())];
            let said = match &row.body {
                super::rows::Body::Footer(footer) => super::row::ended_label(footer).unwrap_or_default(),
                _ => super::rows::row_text(row),
            };
            let words = InspectedPart { text: Some(said), bounds, ..Default::default() };
            window.inspects_part(InspectedPart { data, bounds, ..Default::default() }, |window| window.inspects_part(words, |_| {}));
        }
    }

    // Quoting.

    /// The row under a place in the window.
    fn row_at(&self, at: Point<Pixels>) -> Option<usize> {
        if !self.list.viewport_bounds().contains(&at) {
            return None;
        }
        // The list places its rows from this one on; one before it shows in the room over them.
        let from = self.list.logical_scroll_top().item_ix;
        let mut placed = (from..self.shown.rows.len()).map_while(|ix| Some((ix, self.list.bounds_for_item(ix)?))).peekable();
        if placed.peek().is_some_and(|(_, first)| at.y < first.top()) {
            return from.checked_sub(1);
        }
        placed.find(|(_, bounds)| bounds.contains(&at)).map(|(ix, _)| ix)
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Transcript>) {
        self.pressed = Some(event.position);
        self.dismissed = None;
        if self.picked.take().is_some() {
            cx.notify();
        }
    }

    /// The button came up: what is selected inside one answer gets the bar of its actions.
    fn pick(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Transcript>) {
        let Some(from) = self.pressed.take() else { return };
        // A drag that ends beside the thread ends in the row at that height, as the selection itself does.
        let view = self.list.viewport_bounds();
        let to = point(event.position.x.clamp(view.left(), (view.right() - px(1.)).max(view.left())), event.position.y);
        let inside = to.x == event.position.x;
        let text = Some(TextSelection::selected_text(window, cx)).filter(|text| !text.trim().is_empty());
        if let Some(text) = &text
            && self.host(cx).is_some_and(|host| host.copy_on_select)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }
        let plain = event.click_count == 1 && !event.modifiers.modified();
        if text.is_none() && inside && plain && !window.default_prevented() {
            self.read_from(event.position, cx);
        }
        let (Some(text), Some(start)) = (text, self.row_at(from)) else { return };
        let row = &self.shown.rows[start];
        let quotable = matches!(row.body, Body::Text(_) | Body::Sent { .. } | Body::Report { .. } | Body::Plan(_));
        if !quotable || self.row_at(to) != Some(start) || self.dismissed.as_deref() == Some(&text) {
            return;
        }
        let Some(bounds) = self.list.bounds_for_item(start) else { return };
        let (first, last) = if from.y <= to.y { (from, to) } else { (to, from) };
        // One line lies between its ends; several are as wide as their row.
        let center = if last.y - first.y < px(16.) { (first.x + last.x) / 2. } else { bounds.center().x };
        let whole = super::rows::row_text(row);
        let rest = whole.find(text.trim()).map_or_else(|| text.clone(), |at| whole[at..].to_string());
        self.picked = Some(Picked { id: row.id, text: text.trim().into(), rest, top: first.y - px(12.) - bounds.top(), bottom: last.y + px(12.) - bounds.top(), center: center - bounds.left() });
        cx.notify();
    }

    fn quote(&self, cx: &App) -> Option<(Citation, bool)> {
        let picked = self.picked.as_ref()?;
        let conversation = self.conversation.read(cx);
        let rows = conversation.rows();
        let at = self.shown.source[self.position(picked.id)?];
        Some((shown::citation_of(&self.session, rows, at, &picked.text), rows[at].is_current()))
    }

    fn too_long(&self) -> bool {
        self.picked.as_ref().is_some_and(|picked| picked.text.encode_utf16().count() > CITATION_MAX)
    }

    /// Cites the selection in the composer; false when there is none to cite.
    pub fn cite_selection(&mut self, cx: &mut Context<Transcript>) -> bool {
        let Some((citation, true)) = self.quote(cx) else { return false };
        if !self.can.cite || self.too_long() {
            return false;
        }
        let at = self.picked_at().unwrap_or_else(|| self.list.viewport_bounds());
        cx.emit(Act::Cite(citation, at));
        true
    }

    /// The lines of the selection in the window, as wide as nothing at their middle. None while their row is not laid out.
    fn picked_at(&self) -> Option<Bounds<Pixels>> {
        let picked = self.picked.as_ref()?;
        let row = self.list.bounds_for_item(self.position(picked.id)?)?;
        let at = |y: Pixels| point(row.left() + picked.center, row.top() + y);
        Some(Bounds::from_corners(at(picked.top), at(picked.bottom)))
    }

    /// The composer took the citation and asks for its comment: the text stays marked, without the bar over it.
    pub fn citing(&mut self, cx: &mut Context<Transcript>) {
        self.picked = None;
        cx.notify();
    }

    /// The comment on the citation is written or given up.
    pub fn cited(&mut self, window: &mut Window, cx: &mut Context<Transcript>) {
        TextSelection::clear(window, cx);
        self.picked = None;
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Transcript>) {
        self.dismissed = self.picked.take().map(|picked| picked.text);
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Transcript>) {
        let key = &event.keystroke;
        if key.key == "f" && key.modifiers.secondary(cx) && !key.modifiers.shift {
            cx.stop_propagation();
            return self.find(window, cx);
        }
        if self.picked.is_some() && key.key == "escape" {
            cx.stop_propagation();
            return self.dismiss(window, cx);
        }
        if !self.focus.is_focused(window) || key.modifiers.modified() && !key.modifiers.shift {
            return;
        }
        let step = |this: &mut Transcript, by: Pixels, cx: &mut Context<Transcript>| {
            this.release();
            this.list.scroll_by(by);
            this.moved = true;
            cx.notify();
        };
        if matches!(key.key.as_str(), "up" | "down" | "pageup" | "pagedown" | "home" | "end" | "space") {
            self.detach(cx);
        }
        match key.key.as_str() {
            "up" => step(self, -STEP, cx),
            "down" => step(self, STEP, cx),
            "pageup" => self.scroll_page(false, cx),
            "pagedown" => self.scroll_page(true, cx),
            "space" => self.scroll_page(!key.modifiers.shift, cx),
            "home" => self.go_to_start(cx),
            "end" => self.go_to_end(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A wheel with detents moves as many lines as the terminal's setting says; a trackpad keeps its own resolution. The
    /// list heard the event before and moved from where the last frame had it, by all that was turned since.
    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Transcript>) {
        self.detach(cx);
        self.rest = px(0.);
        let by = event.delta.pixel_delta(LINE).y;
        if by != px(0.) {
            self.turned_up = Some(by > px(0.));
        }
        let turned = |before: Pixels, now: Pixels| if before * f32::from(now) < px(0.) { now } else { before + now };
        match event.delta {
            // It knows no height of rows it never drew and stops at the first of them: the next frames go on from there.
            ScrollDelta::Pixels(delta) => {
                self.wheeled = turned(self.wheeled, -delta.y);
                if self.wheeled.abs() > OVERDRAW * 0.9 {
                    self.rest = self.wheeled - (self.scrolled() - self.was);
                    cx.notify();
                }
            }
            ScrollDelta::Lines(delta) if delta.y != 0. && !event.modifiers.control && !event.modifiers.shift => {
                let Some(lines) = self.host(cx).map(|host| host.scroll_lines).filter(|lines| *lines > 0) else { return };
                cx.stop_propagation();
                self.let_go();
                self.wheeled = turned(self.wheeled, -(LINE * lines as f32 - LIST_LINE) * delta.y);
                self.list.scroll_by(self.wheeled);
                self.moved = true;
                cx.notify();
            }
            _ => {}
        }
    }

    /// The wheel over a web view of a row, which hears it instead of the window.
    pub(super) fn roll(&mut self, by: Pixels, cx: &mut Context<Transcript>) {
        self.detach(cx);
        self.rest = px(0.);
        self.list.scroll_by(by);
        self.turned_up = Some(by < px(0.));
        self.moved = true;
        cx.notify();
    }

    /// How far the list is from its first measured row.
    fn scrolled(&self) -> Pixels {
        -self.list.scroll_px_offset_for_scrollbar().y
    }

    fn item(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        if ix >= self.shown.rows.len() {
            return self.draw_end(cx);
        }
        let row = self.draw_row(ix, window, cx);
        whole::whole(row, self.width.get(), window, cx)
    }

    /// Under the last row: a command's own output, and the room a held prompt's answer grows into.
    fn draw_end(&mut self, cx: &mut Context<Transcript>) -> AnyElement {
        let prompt = self.last_prompt(cx);
        let command = self.command.as_ref().filter(|command| command.prompt == prompt);
        let words = command.map(|command| {
            let look = look(cx);
            let open = self.open.contains(&(i64::MIN, None));
            let line = SharedString::from(format!("* {} · Only in this tab", command.command));
            let head = text(super::controls::plain_button("command", line.clone()), 400, 14., 20.)
                .data("tag", "summary")
                .aria_expanded(open)
                .cursor_pointer()
                .child(line)
                .on_click(cx.listener(|this, _, _, cx| this.toggle(i64::MIN, None, cx)));
            let output = open.then(|| {
                Sideways::new(
                    div()
                        .id("output")
                        .data("tag", "pre")
                        .mt(px(8.))
                        .max_h(px(240.))
                        .overflow_scroll()
                        .font(look.mono.clone())
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .child(super::prose::plain(command.text.clone())),
                )
            });
            div().data("tag", "details").mx_auto().w_full().max_w(LANE).px(px(12.)).py(px(8.)).text_color(look.text_secondary).child(head).children(output)
        });
        div().children(words).child(div().h(self.room)).into_any_element()
    }

    fn draw_bar(&mut self, window: &mut Window, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        let at = self.picked_at()?;
        let view = self.list.viewport_bounds();
        let (top, bottom) = (at.top(), at.bottom());
        if bottom < view.top() || top > view.bottom() {
            return None;
        }
        let width = window.viewport_size().width;
        let center = at.left().clamp(px(160.), (width - px(160.)).max(px(160.)));
        let above = top > px(56.);
        let (anchor, y) = if above { (gpui_kit::Anchor::BottomCenter, top - px(8.)) } else { (gpui_kit::Anchor::TopCenter, bottom + px(8.)) };
        let (current, long) = (self.quote(cx).is_some_and(|(_, current)| current), self.too_long());
        let reads = read_aloud::available(cx);
        let look = look(cx);
        let bar = div()
            .id("selection-actions")
            .role(Role::Toolbar)
            .aria_label("Selection actions")
            .occlude()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .p(px(4.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .bg(look.surface_raised)
            .text_color(look.foreground)
            .when(self.can.cite && current, |bar| {
                let (label, name) = if long { ("Shorten selection", "Selection is too long to cite") } else { ("Cite", "Cite selection in composer") };
                bar.child(
                    controls::bar_button(
                        "cite",
                        "quote",
                        label,
                        name,
                        long,
                        cx,
                        cx.listener(|this, _, _, cx| {
                            this.cite_selection(cx);
                        }),
                    )
                    .keep_text_selection("keeps"),
                )
            })
            .when(self.can.side_chat && current, |bar| {
                let ask = cx.listener(|this: &mut Transcript, _, _, cx| {
                    if let Some((citation, true)) = this.quote(cx) {
                        cx.emit(Act::SideChat(citation));
                    }
                });
                bar.child(controls::bar_button("side", "side-chat", "Ask in side chat", "Ask in side chat", long, cx, ask))
            })
            .when(reads, |bar| {
                let read = cx.listener(|this: &mut Transcript, _, _, cx| {
                    if let Some(picked) = &this.picked {
                        let owner = format!("{}-{}", this.session, picked.id);
                        this.reader.update(cx, |reader, cx| reader.read(&owner, &picked.rest, cx));
                    }
                });
                bar.child(controls::bar_button("read", "volume-2", "Read from here", "Read from here", false, cx, read))
            })
            .child(controls::bar_button(
                "copy",
                "copy",
                "Copy",
                "Copy",
                false,
                cx,
                cx.listener(|this, _, _, cx| {
                    if let Some(picked) = &this.picked {
                        cx.write_to_clipboard(ClipboardItem::new_string(picked.text.clone()));
                    }
                }),
            ));
        Some(deferred(anchored().anchor(anchor).position(point(center, y)).child(bar)).with_priority(1).into_any_element())
    }

    fn draw_find(&self, window: &Window, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let count = match (find.query.is_empty(), find.matches.len()) {
            (true, _) => String::new(),
            (_, 0) => "No matches".into(),
            (_, count) => format!("{} of {count}", find.at + 1),
        };
        let step = |forward| cx.listener(move |this: &mut Transcript, _: &gpui_kit::ClickEvent, _, cx| this.step_find(forward, cx));
        let keys = cx.listener(|this, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                this.end_find(window, cx);
            }
            "enter" => {
                cx.stop_propagation();
                this.step_find(!event.keystroke.modifiers.shift, cx);
            }
            _ => {}
        });
        let close = cx.listener(|this: &mut Transcript, _: &gpui_kit::ClickEvent, window, cx| this.end_find(window, cx));
        let bar = controls::find_bar(&find.field, count.into(), step(false), step(true), close, window, cx);
        Some(bar.capture_key_down(keys).into_any_element())
    }

    /// The visual answer that scrolled out over the top, small in the corner.
    fn draw_mini(&mut self, window: &mut Window, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        let top = self.top_row();
        let at = self.shown.rows.iter().rposition(|row| matches!(row.body, Body::Html { app: None, .. })).filter(|at| *at < top)?;
        let row = self.shown.rows[at].clone();
        let Body::Html { html, .. } = &row.body else { return None };
        (self.closed_visual != Some(row.id)).then(|| self.draw_visual(row.id, html, Some(at), window, cx))
    }
}

impl Focusable for Transcript {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Transcript>) -> impl IntoElement {
        let drawn = Drawn::now(cx);
        if drawn != std::mem::replace(&mut self.drawn, drawn) {
            self.sync(cx);
            self.list.remeasure();
        }
        let (me, scrolled) = (cx.weak_entity(), self.list.clone());
        let beside = me.clone();
        let settle = canvas(
            move |_, window, cx| {
                if window.is_inspected() {
                    let _ = beside.update(cx, |this, _| this.tell_beside(window));
                    let (offset, mut most) = (scrolled.scroll_px_offset_for_scrollbar(), scrolled.max_offset_for_scrollbar());
                    // The list leaves out the room over its first row and under its last.
                    most.y = if most.y > px(0.) { most.y + list_start() + list_end() } else { -offset.y };
                    window.inspects_scroll(offset, most);
                }
            },
            move |_, _, window, cx| {
                // The list has its places now; what follows from them is drawn in the next frame.
                window.defer(cx, move |_, cx| drop(me.update(cx, |this, cx| this.settle(cx))));
            },
        );
        let held = self.anchor.is_some_and(|anchor| anchor.held);
        let look = look(cx);
        let pill = (self.behind && !held).then(|| {
            div().absolute().bottom(px(12.)).left_0().right_0().flex().justify_center().child(
                text(controls::plain_button("to-end", "Scroll to bottom"), 400, 12., 16.)
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .border_1()
                    .border_color(look.border)
                    .bg(look.surface)
                    .text_color(look.foreground)
                    .child(icon("arrow-down", 16.))
                    .child("Scroll to bottom")
                    .on_click(cx.listener(|this, _, _, cx| this.go_to_end(cx))),
            )
        });
        let mini = self.draw_mini(window, cx);
        let bar = self.draw_bar(window, cx);
        let rail = rail::rail(self, window, cx);
        div()
            .id("thread")
            .data("thread-scroll", "")
            .data("class", "transcript")
            .data("aria-live", "off")
            .data("aria-busy", if self.conversation.read(cx).working() { "true" } else { "false" })
            .key_context("Thread")
            .role(Role::Log)
            .aria_label("Thread")
            // A log is live by itself, and what the thread says is said by its status alone.
            .a11y_synthetic_children({
                let working = self.conversation.read(cx).working();
                move |node| {
                    node.parent_node().set_live(gpui_kit::accesskit::Live::Off);
                    if working {
                        node.parent_node().set_busy();
                    }
                }
            })
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::pick))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::pick))
            .on_scroll(cx.listener(Self::wheel))
            .child(Widths { list: list(self.list.clone(), cx.processor(Self::item)).size_full().pt(list_start()).pb(list_end()).into_any_element(), width: self.width.clone() })
            .child(settle.absolute().size_0())
            .child(Scrollbars::new("thread-bars", &self.list, gpui_kit::base::ScrollbarAxis::Vertical, Kind::System))
            .children(mini)
            .children(rail)
            .children(self.draw_find(window, cx))
            .children(pill)
            .children(bar)
    }
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
