//! What a conversation and its message field know of each other: the props and the handle that `tab-content.tsx` and
//! `composer.tsx` pass. The conversation writes `State` and asks with a `Wish`; the field answers with `Said` and leaves
//! its focus and whether it sends. Both find the one `Ground` of their place by `ground`.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Entity, EventEmitter, FocusHandle, Global, Pixels, SharedString, Task, WeakEntity, Window, WindowId};

use super::conversation::{Conversation, conversation};
use super::shown::{Citation, Retry};
use super::side;
use crate::ui::keys::Command;
use crate::ui::nav::Insert;

/// What keeps a message from being sent now, though the agent is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preparing {
    Clone,
    Worktree,
}

/// What the conversation says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Nothing was said yet: the field stands in the middle, under the greeting.
    pub blank: bool,
    pub offline: bool,
    pub connected: bool,
    pub served: bool,
    pub preparing: Option<Preparing>,
    /// Why a message cannot be sent, until it can.
    pub blocked: Option<SharedString>,
    /// Its agent is not installed: the field offers the providers' page and another try (`Do::Retry`).
    pub missing_agent: bool,
    /// Side chats and forks can start here.
    pub can_branch: bool,
    /// A side chat opens beside the chat.
    pub panel: bool,
}

/// What the conversation asks of the message field.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// A quote where the caret is, and a panel for its comment beside the cited text, which is at these bounds of the
    /// window. The field answers `Said::Citing` when it took it and `Said::Cited` once the panel closed.
    Cite(Citation, Bounds<Pixels>),
    /// How the reply starts, before the draft, in place of an earlier reply's quote.
    Reply(Citation),
    /// Sends the prompt again by the rules of a typed one, without touching the draft.
    Retry(Retry),
    /// The prompt goes back into the field to be changed.
    Edit(String),
    /// Behind what is written, set apart by an empty line.
    Append(String),
    Insert(Insert),
    /// The keyboard goes into the field, not into one of an open question.
    Focus,
    /// A command of the keymap that is the field's: its effort, its model.
    Command(Command),
}

/// What the message field says to the conversation.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Citing,
    Cited,
    /// `/rewind`: which prompt?
    Rewind,
    /// Leaves the session running, or ends it with `stop`.
    Leave {
        stop: bool,
    },
    /// What a command answered, for this tab alone.
    Answer {
        command: SharedString,
        text: SharedString,
    },
    /// Starts the agent again, as after it was installed.
    Retry,
    /// Shows the reply a quote in the draft came from.
    Reveal(i64),
    /// A link or a file named in the draft.
    Open {
        url: String,
        modified: bool,
    },
    /// Another agent took over: the transcript is read again.
    Reload,
}

impl EventEmitter<Wish> for Ground {}
impl EventEmitter<Said> for Ground {}

pub struct Ground {
    pub conversation: Entity<Conversation>,
    pub state: State,
    /// The message field's focus, which the field leaves here.
    pub field: Option<FocusHandle>,
    /// The conversation with everything in it: a key pressed there can be the field's.
    pub scope: Option<FocusHandle>,
    /// It sends, before the session reports a turn: Stop shows already.
    pub busy: bool,
}

#[derive(Default)]
struct Shared(HashMap<(WindowId, String, bool), WeakEntity<Ground>>);

impl Global for Shared {}

/// The ground of session `id` in the chat of the window, or in a lane.
pub fn ground(id: &str, lane: bool, window: &Window, cx: &mut App) -> Entity<Ground> {
    let key = (window.window_handle().window_id(), id.to_string(), lane);
    if let Some(found) = cx.default_global::<Shared>().0.get(&key).and_then(WeakEntity::upgrade) {
        return found;
    }
    let conversation = conversation(id, cx);
    let made = cx.new(|_| Ground { conversation, state: State::default(), field: None, scope: None, busy: false });
    let shared = cx.global_mut::<Shared>();
    shared.0.retain(|_, ground| ground.upgrade().is_some());
    shared.0.insert(key, made.downgrade());
    made
}

impl Ground {
    pub(super) fn set(&mut self, state: State, cx: &mut Context<Ground>) {
        if self.state != state {
            self.state = state;
            cx.notify();
        }
    }

    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Ground>) {
        if self.busy != busy {
            self.busy = busy;
            cx.notify();
        }
    }

    /// What a fork or a side chat of the conversation is made from.
    pub fn source(&self, cx: &App) -> side::Source {
        let conversation = self.conversation.read(cx);
        side::Source { session: conversation.id.clone(), rows: Rc::from(conversation.rows()), served: self.state.served, panel: self.state.panel }
    }
}

/// Runs what the field was sent when it is the conversation's own command (`/rewind`, `/detach`, `/btw`, `/side`,
/// `/fork`), or None: then it is the window's, or a message. The field keeps its draft when it fails.
pub fn act(ground: &Entity<Ground>, text: &str, attachments: Vec<String>, window: &mut Window, cx: &mut App) -> Option<Task<Result<(), String>>> {
    let command = text.trim();
    let state = ground.read(cx).state.clone();
    let said = match command {
        "/rewind" if state.served => Some(Said::Rewind),
        "/detach" => Some(Said::Leave { stop: false }),
        _ => None,
    };
    if let Some(said) = said {
        ground.update(cx, |_, cx| cx.emit(said));
        return Some(Task::ready(Ok(())));
    }
    if !state.can_branch {
        return None;
    }
    let source = ground.read(cx).source(cx);
    side::handle(source, text, attachments, window, cx)
}
