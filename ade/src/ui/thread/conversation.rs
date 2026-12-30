//! A session's conversation as every view of it shares it: the transcript folded into rows, the read-only rows of the
//! conversation before a `/clear` over them, and whether its turn runs. The composer, the details and the lanes read it
//! here, so that a record is folded once however many of them show it.

use std::collections::BTreeMap;
use std::rc::Rc;

use ade_host::ipc::previous::PreviousHistory;
use ade_host::thread::Transcript;
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString, Subscription, WeakEntity};

use super::earlier;
use super::rows::{Body, LiveThread, Row};
use crate::live::{self, Live, LiveEvent};
use crate::query::{self, Held};

pub struct Conversation {
    pub id: String,
    pub live: Entity<Live>,
    pub shown: LiveThread,
    /// The rows above the live ones, with negative ids.
    before: Vec<Rc<Row>>,
    /// Both; empty while there is nothing above, as the live rows then are all.
    all: Vec<Rc<Row>>,
    previous: Option<Held<PreviousHistory>>,
    /// The visit line the rows were folded with.
    seen: Option<u64>,
    _previous: Option<Subscription>,
    _live: Subscription,
}

pub enum Changed {
    /// The transcript was read, anew after a rewind.
    Read,
    /// Records came. How many turns ended with them is in `shown.ended`.
    Grown,
}

impl EventEmitter<Changed> for Conversation {}

#[derive(Default)]
struct Shared(BTreeMap<String, WeakEntity<Conversation>>);

impl Global for Shared {}

/// The conversation of session `id`, folded when no view shows it yet.
pub fn conversation(id: &str, cx: &mut App) -> Entity<Conversation> {
    if let Some(shown) = cx.default_global::<Shared>().0.get(id).and_then(WeakEntity::upgrade) {
        return shown;
    }
    let live = live::session(id, cx);
    let shown = cx.new(|cx| Conversation::new(id.into(), live, cx));
    let shared = cx.global_mut::<Shared>();
    shared.0.retain(|_, shown| shown.upgrade().is_some());
    shared.0.insert(id.into(), shown.downgrade());
    shown
}

/// The stored rows of an archived session alone: nothing comes after them, and no page of an app is among them.
pub fn stored(id: &str, transcript: &Transcript, cx: &mut App) -> Entity<Conversation> {
    let transcript = Transcript { previous_session: None, seen: None, working: false, ..transcript.clone() };
    let live = live::stored(id, transcript, cx);
    cx.new(|cx| {
        let mut this = Conversation::new(id.into(), live, cx);
        this.shown.thread.rows.retain(|row| !matches!(row.body, Body::Html { .. }));
        (this.before, this.all) = (Vec::new(), Vec::new());
        this
    })
}

impl Conversation {
    fn new(id: String, live: Entity<Live>, cx: &mut Context<Conversation>) -> Conversation {
        let heard = cx.subscribe(&live, |this, live, event, cx| {
            match event {
                LiveEvent::Read => this.fold(cx),
                LiveEvent::Appended(range) => {
                    let records = live.read(cx).records()[range.clone()].to_vec();
                    this.shown.append(&records);
                    this.join();
                    cx.emit(Changed::Grown);
                }
            }
            cx.notify();
        });
        let mut this = Conversation { id, live, shown: LiveThread::default(), before: Vec::new(), all: Vec::new(), previous: None, seen: None, _previous: None, _live: heard };
        this.fold(cx);
        this
    }

    fn fold(&mut self, cx: &mut Context<Conversation>) {
        let live = self.live.read(cx);
        let Some(transcript) = &live.transcript else { return };
        self.seen = transcript.seen;
        self.shown = LiveThread::stored(&transcript.records, transcript.seen, transcript.working);
        // A preview nobody verified is not kept once the host recorded a durable boundary.
        if transcript.previous_session.is_some() {
            earlier::forget(&self.id, cx);
        }
        self.gather(cx);
        cx.emit(Changed::Read);
    }

    /// A view opens the session: the visit line stands where the last one left it, also when another view kept the rows.
    pub fn opened(&mut self, cx: &mut Context<Conversation>) {
        if self.live.read(cx).transcript.as_ref().is_some_and(|transcript| transcript.seen != self.seen) {
            self.fold(cx);
            cx.notify();
        }
    }

    /// The host has read the session's records.
    pub fn loaded(&self, cx: &App) -> bool {
        self.live.read(cx).transcript.is_some()
    }

    pub fn error(&self, cx: &App) -> Option<SharedString> {
        self.live.read(cx).error.clone()
    }

    /// The seq of the last record, None before the first.
    pub fn last(&self, cx: &App) -> Option<u64> {
        self.live.read(cx).records().last().map(|record| record.seq)
    }

    pub fn working(&self) -> bool {
        self.shown.working
    }

    /// Every row the transcript can show, the earlier ones first.
    pub fn rows(&self) -> &[Rc<Row>] {
        if self.before.is_empty() { &self.shown.thread.rows } else { &self.all }
    }

    /// The prompts of the session's own history, oldest first: what a rewind counts.
    pub fn prompts(&self) -> Vec<String> {
        self.shown.thread.rows.iter().filter_map(|row| row.prompt().map(str::to_string)).collect()
    }

    fn join(&mut self) {
        if !self.before.is_empty() {
            self.all.truncate(self.before.len());
            self.all.extend(self.shown.thread.rows.iter().cloned());
        }
    }

    fn gather(&mut self, cx: &mut Context<Conversation>) {
        let earlier = self.live.read(cx).transcript.as_ref().and_then(|transcript| transcript.previous_session.clone());
        self.before = match (&earlier, &self.previous) {
            (Some(_), previous) => earlier::previous_rows(previous.as_ref().and_then(|held| held.data(cx)).map(Rc::as_ref)),
            (None, _) => earlier::preview(&self.id, cx),
        };
        self.all = self.before.clone();
        self.join();
    }

    /// Asks for the conversation before this one, once the session is connected and the host knows of one.
    pub fn read_previous(&mut self, cx: &mut Context<Conversation>) {
        let known = self.live.read(cx).transcript.as_ref().is_some_and(|transcript| transcript.previous_session.is_some());
        if !known || self.previous.is_some() {
            return;
        }
        let id = self.id.clone();
        let held = query::query(format!("previous-history/{id}"), move |app| ade_host::ipc::previous::previous_history(app, id.clone()), cx).fresh_for(query::ALWAYS, cx);
        self._previous = Some(cx.observe(&held.clone(), |this, _, cx| {
            this.gather(cx);
            cx.notify();
        }));
        self.previous = Some(held);
        self.gather(cx);
        cx.notify();
    }

    /// The answer about the conversation before this one; None while none was asked for.
    pub fn previous(&self) -> Option<&Held<PreviousHistory>> {
        self.previous.as_ref()
    }

    pub fn has_previous(&self) -> bool {
        !self.before.is_empty()
    }
}
