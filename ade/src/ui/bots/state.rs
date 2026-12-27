//! The bots as every view of them shares them, and the changes to them (`bots-ipc.ts`, `useActs`). The host keeps the
//! bots and decides every change; the views read one answer and read it again whenever the host says it changed.

use std::future::Future;
use std::rc::Rc;

use ade_host::bots::{BotChange, View, bots_change, bots_view};
use ade_host::shell::AppHandle;
use gpui_kit::{App, Context, SharedString, Task};

use crate::host;
use crate::query::{self, Held};

/// The view; everything under this prefix is read again with it.
pub const BOTS: &str = "bots";

/// The bots, their work and their memory.
pub fn bots(cx: &mut App) -> Held<View> {
    for event in ["bots", "automations", "session-progress"] {
        query::refresh_on(event, BOTS, cx);
    }
    query::query(BOTS, bots_view, cx)
}

/// The view when bots are switched on; it stays in the cache when they are switched off, so that is asked too.
pub fn shown(cx: &mut App) -> Option<Rc<View>> {
    if !crate::prefs::get(cx).show_bots {
        return None;
    }
    bots(cx).data(cx).cloned()
}

/// What a change made: the id of the thing, and the account a moved session goes on under when that is another one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub id: String,
    pub account: Option<String>,
}

/// Makes the change and shows the view it left at once.
pub fn change(change: BotChange, cx: &mut App) -> Task<Result<Made, String>> {
    let asked = host::call(move |app| bots_change(app, change), cx);
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| match answer {
            Ok(outcome) => {
                match outcome.view {
                    Some(view) => take(view, cx),
                    // The change is kept, only the reading failed.
                    None => query::invalidate(BOTS, cx),
                }
                Ok(Made { id: outcome.made, account: outcome.account })
            }
            Err(error) => {
                query::invalidate(BOTS, cx);
                Err(error)
            }
        })
    })
}

/// Shows `view` unless a newer one is there: two changes at once can answer in the other order.
pub fn take(view: View, cx: &mut App) {
    let shown = bots(cx).data(cx).map(|shown| shown.revision);
    if shown.is_none_or(|shown| shown <= view.revision) {
        query::set(BOTS, view, cx);
    }
}

/// The changes a page or a card makes, one at a time, and what is said of the last one.
#[derive(Default)]
pub struct Acts {
    /// The name of the change that runs; empty for none.
    pub busy: SharedString,
    pub error: SharedString,
    pub note: SharedString,
}

impl Acts {
    pub fn is_busy(&self) -> bool {
        !self.busy.is_empty()
    }

    pub fn dismiss(&mut self, cx: &mut Context<Acts>) {
        (self.error, self.note) = Default::default();
        cx.notify();
    }

    /// Makes a change, then says `note` and calls `then` with the id of what it made; on a failure it says why.
    pub fn change(&mut self, change: BotChange, note: impl Into<SharedString>, cx: &mut Context<Acts>, then: impl FnOnce(String, &mut App) + 'static) {
        let key = kind(&change);
        self.track(key, note, self::change(change, cx), cx, move |made, cx| then(made.id, cx));
    }

    /// Runs any other command of the host, and reads the bots again whatever came of it.
    pub fn run<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
        &mut self,
        key: &'static str,
        note: impl Into<SharedString>,
        work: impl FnOnce(AppHandle) -> F + Send + 'static,
        cx: &mut Context<Acts>,
        then: impl FnOnce(T, &mut App) + 'static,
    ) {
        let asked = host::call(work, cx);
        let work = cx.spawn(async move |_, cx| {
            let answer = asked.await;
            cx.update(|cx| query::invalidate(BOTS, cx));
            answer
        });
        self.track(key, note, work, cx, then);
    }

    /// Follows work that is already under way.
    pub fn track<T: 'static>(&mut self, key: &'static str, note: impl Into<SharedString>, work: Task<Result<T, String>>, cx: &mut Context<Acts>, then: impl FnOnce(T, &mut App) + 'static) {
        (self.busy, self.error, self.note) = (key.into(), "".into(), "".into());
        cx.notify();
        let note = note.into();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let (made, error) = match answer {
                Ok(made) => (Some(made), None),
                Err(error) => (None, Some(error)),
            };
            let _ = this.update(cx, |acts, cx| {
                acts.busy = "".into();
                match error {
                    Some(error) => acts.error = error.into(),
                    None => acts.note = note,
                }
                cx.notify();
            });
            // The change happened even when its page is gone.
            if let Some(made) = made {
                cx.update(|cx| then(made, cx));
            }
        })
        .detach();
    }
}

/// The change's name, which its button shows as busy.
fn kind(change: &BotChange) -> &'static str {
    match change {
        BotChange::Save { .. } => "save",
        BotChange::Clone { .. } => "clone",
        BotChange::State { .. } => "state",
        BotChange::ReadOnly { .. } => "read_only",
        BotChange::Remember { .. } => "remember",
        BotChange::Decide { .. } => "decide",
        BotChange::Undo { .. } => "undo",
        BotChange::Test { .. } => "test",
        BotChange::Learn { .. } => "learn",
        BotChange::Start { .. } => "start",
        BotChange::Accept { .. } => "accept",
        BotChange::Cancel { .. } => "cancel",
        BotChange::Resume { .. } => "resume",
        BotChange::HandOver { .. } => "hand_over",
        BotChange::Read { .. } => "read",
        BotChange::Room { .. } => "room",
        BotChange::Post { .. } => "post",
        BotChange::Share { .. } => "share",
        BotChange::Open { .. } => "open",
        BotChange::Attach { .. } => "attach",
        BotChange::HandBack { .. } => "hand_back",
        BotChange::Approve { .. } => "approve",
        BotChange::Take { .. } => "take",
    }
}
