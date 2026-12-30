//! The sessions the window shows, as they grow: one `Live` a session, shared by every view of it, with its transcript
//! as the host read it, the records since, and the turn they come to.

use std::collections::BTreeMap;
use std::ops::Range;

use ade_core::event::{Event, Record};
use ade_host::ipc::{self, Update};
use ade_host::shell::Channel;
use ade_host::thread::{self, Transcript};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString, Subscription, WeakEntity};

use crate::host;

pub struct Live {
    pub id: String,
    /// None until the host has read it.
    pub transcript: Option<Transcript>,
    pub error: Option<SharedString>,
    /// Records that came while the transcript was being read.
    early: Vec<Record>,
}

/// What changed in a session.
pub enum LiveEvent {
    /// The transcript was read, anew after a rewind: nothing of the one before holds.
    Read,
    /// These records are new, by their place in the transcript.
    Appended(Range<usize>),
}

impl EventEmitter<LiveEvent> for Live {}

/// The records of every session as they come, for what follows them all.
pub struct Every;

pub struct Batch(pub Vec<Update>);

impl EventEmitter<Batch> for Every {}

struct Shared {
    sessions: BTreeMap<String, WeakEntity<Live>>,
    every: Entity<Every>,
}

impl Global for Shared {}

/// Subscribes the window to the host's records.
pub fn install(cx: &mut App) {
    let every = cx.new(|_| Every);
    cx.set_global(Shared { sessions: BTreeMap::new(), every });
    let app = host::app(cx);
    let (channel, batches) = Channel::pair();
    ipc::subscribe(app.caller("main"), app.state(), channel);
    cx.spawn(async move |cx| {
        while let Ok(mut updates) = batches.recv().await {
            // What has queued up since goes in one redraw.
            while let Ok(more) = batches.try_recv() {
                updates.extend(more);
            }
            cx.update(|cx| spread(updates, cx));
        }
    })
    .detach();
}

fn spread(updates: Vec<Update>, cx: &mut App) {
    let mut by_session: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    for update in &updates {
        if cx.global::<Shared>().sessions.contains_key(&update.session) {
            by_session.entry(update.session.clone()).or_default().push(update.record.clone());
        }
    }
    for (id, records) in by_session {
        match cx.global::<Shared>().sessions[&id].upgrade() {
            Some(live) => live.update(cx, |live, cx| live.append(records, cx)),
            None => drop(cx.global_mut::<Shared>().sessions.remove(&id)),
        }
    }
    let every = cx.global::<Shared>().every.clone();
    every.update(cx, |_, cx| cx.emit(Batch(updates)));
}

/// Calls `heard` with each batch of any session's new records.
pub fn on_every<V: 'static>(cx: &mut Context<V>, mut heard: impl FnMut(&mut V, &[Update], &mut Context<V>) + 'static) -> Subscription {
    let every = cx.global::<Shared>().every.clone();
    cx.subscribe(&every, move |view, _, Batch(updates), cx| heard(view, updates, cx))
}

/// Session `id`, read from the host when no view shows it yet.
pub fn session(id: &str, cx: &mut App) -> Entity<Live> {
    if let Some(live) = cx.global::<Shared>().sessions.get(id).and_then(WeakEntity::upgrade) {
        return live;
    }
    // Entered before it is read, so that no record falls between the two.
    let live = cx.new(|_| Live { id: id.into(), transcript: None, error: None, early: Vec::new() });
    cx.global_mut::<Shared>().sessions.insert(id.into(), live.downgrade());
    live.update(cx, |live, cx| live.read(cx));
    live
}

/// A transcript nothing comes after, as an archived session's.
pub fn stored(id: &str, transcript: Transcript, cx: &mut App) -> Entity<Live> {
    cx.new(|_| Live { id: id.into(), transcript: Some(transcript), error: None, early: Vec::new() })
}

#[cfg(test)]
impl Live {
    /// Records that come as the host's own do.
    pub fn grow(&mut self, records: Vec<Record>, cx: &mut Context<Live>) {
        self.append(records, cx);
    }
}

/// Whether a turn runs after `records`: one whose agent is gone has no end in them, so only the host and a new turn say that
/// one does.
fn runs(before: bool, records: &[Record]) -> bool {
    records.iter().fold(before, |runs, record| match record.event {
        Event::TurnStart => true,
        Event::TurnEnd { .. } | Event::Replay => false,
        _ => runs,
    })
}

impl Live {
    pub fn records(&self) -> &[Record] {
        self.transcript.as_ref().map_or(&[], |transcript| &transcript.records)
    }

    /// The host was told that the records up to `seq` were seen: a view that opens the session again starts from there.
    pub fn saw(&mut self, seq: u64) {
        if let Some(transcript) = &mut self.transcript {
            transcript.seen = Some(seq);
        }
    }

    /// The host has saved this draft: a composer that opens the session again starts with it.
    pub fn drafted(&mut self, text: String, paths: Vec<String>, fresh: bool) {
        if let Some(transcript) = &mut self.transcript {
            (transcript.draft, transcript.draft_attachments, transcript.draft_fresh) = (text, paths, fresh);
        }
    }

    /// Reads the transcript again, as after a rewind.
    pub fn read(&mut self, cx: &mut Context<Live>) {
        let id = self.id.clone();
        self.transcript = None;
        let reading = host::blocking(move |app| thread::session_records(app.state(), app.state(), id), cx);
        cx.spawn(async move |this, cx| {
            let transcript = reading.await;
            let _ = this.update(cx, |live, cx| {
                match transcript {
                    Ok(mut transcript) => {
                        let last = transcript.records.last().map(|record| record.seq);
                        let read = transcript.records.len();
                        transcript.records.extend(live.early.drain(..).filter(|record| Some(record.seq) > last));
                        transcript.working = runs(transcript.working, &transcript.records[read..]);
                        (live.transcript, live.error) = (Some(transcript), None);
                    }
                    Err(error) => live.error = Some(error.into()),
                }
                cx.emit(LiveEvent::Read);
                cx.notify();
            });
        })
        .detach();
    }

    fn append(&mut self, records: Vec<Record>, cx: &mut Context<Live>) {
        let Some(transcript) = &mut self.transcript else { return self.early.extend(records) };
        let last = transcript.records.last().map(|record| record.seq);
        let from = transcript.records.len();
        transcript.records.extend(records.into_iter().filter(|record| Some(record.seq) > last));
        let range = from..transcript.records.len();
        if range.is_empty() {
            return;
        }
        // For a view that folds these records only now.
        transcript.working = runs(transcript.working, &transcript.records[range.clone()]);
        cx.emit(LiveEvent::Appended(range));
        cx.notify();
    }
}
