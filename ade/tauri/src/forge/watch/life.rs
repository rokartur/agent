//! One watch as a state machine. It has no thread and no clock: `tick` is told the time and asks the `Backend` what the
//! host and the session say, then answers how long to wait. The tests step it through days in a few calls; `registry`
//! gives it a thread and the real clock.
//!
//! What it promises, in the order a tick keeps it: the user's choice is checked before anything is read or sent (a
//! session archived, settled, moved or gone, a host turned off, a repository that is another one now: the watch ends
//! without a word); a change is told in one wake per pass, never while a turn runs in the session, and is kept and
//! asked again after a refusal; the baseline in the file moves on only after the session heard what changed, so a
//! restart tells it again rather than never; and a watch that ends for its own reasons says so first.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ade_core::wake::Reactions;
use serde_json::Value;

use super::{ForgeWatchEvent, GIVE_UP, LEASE_MS, Reason, Seen, Step, Timing, disk, ending, failed_read, interval, prompt, tidy};
use crate::forge::Provider;

/// Reasons kept for one wake; the oldest go first.
const QUEUE: usize = 20;

/// A watch's identity: the store it lives in, the session that asked and the pull request.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub root: PathBuf,
    pub session: String,
    pub number: u64,
}

/// What a read of the host gives.
pub struct Read {
    pub pr: Value,
    /// The signed-in user's login: their own comments wake nobody.
    pub me: String,
}

pub enum Fault {
    /// The watch no longer stands for what the user chose: the host was turned off, or the folder's remote is another
    /// repository now. It ends without a word.
    Revoked(String),
    /// The read did not work this time.
    Failed(String),
}

impl Fault {
    pub fn message(self) -> String {
        match self {
            Fault::Revoked(why) | Fault::Failed(why) => why,
        }
    }
}

pub enum Gate {
    /// The session is gone, archived, settled or in another folder: it ends without a word.
    Revoked(String),
    /// What the session does with each kind of change, and whether a turn runs in it now.
    Open { reactions: Reactions, busy: bool },
}

pub enum Signal {
    Stop,
    /// How the wake went: `Ok` when `send_prompt` took the message and the turn ended, `Err` when it refused.
    Told(Result<(), String>),
}

/// The receipt of a wake the backend started. Dropping it unanswered is told as a refusal, so a task that died never
/// leaves a watch waiting for an answer.
pub struct Ticket {
    live: Arc<AtomicBool>,
    inbox: Sender<Signal>,
    told: bool,
}

impl Ticket {
    pub fn new(live: Arc<AtomicBool>, inbox: Sender<Signal>) -> Ticket {
        Ticket { live, inbox, told: false }
    }

    /// Whether the watch still stands. A wake checks it just before it hands the message on, so a Stop that came back
    /// before that point is never followed by a message.
    pub fn live(&self) -> bool {
        self.live.load(Ordering::SeqCst)
    }

    pub fn done(mut self, result: Result<(), String>) {
        self.told = true;
        _ = self.inbox.send(Signal::Told(result));
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.told {
            _ = self.inbox.send(Signal::Told(Err("The wake ended before it was sent.".to_string())));
        }
    }
}

/// What a watch asks of the world around it.
pub trait Backend: Send + Sync + 'static {
    /// The pull request as the host shows it now.
    fn read(&self, key: &Key) -> Result<Read, Fault>;
    /// Whether the user's choice still stands, with what the session does with each kind of change.
    fn gate(&self, key: &Key) -> Gate;
    fn note(&self, key: &Key, kind: ade_core::wake::Kind, text: String) -> Result<(), String>;
    /// Starts a wake. Returns at once; the ticket tells how it went, once the turn ended or the session refused.
    fn wake(&self, key: &Key, text: String, ticket: Ticket);
    /// Tells the page something changed. Informational only: no code listens to it to wake anyone.
    fn emit(&self, event: ForgeWatchEvent);
}

/// What the page can show of a watch that runs, shared with the registry.
pub struct Shown {
    pub status: String,
    /// It ended and only has its last word to say.
    pub ending: bool,
}

/// What a watch is started with.
pub struct Spec {
    pub key: Key,
    /// The session's folder and the repository (`host/owner/name`, lower case) the watch was made for.
    pub dir: String,
    pub repo: String,
    pub provider: Provider,
    /// What it already passed on; none for a watch whose first read is its baseline.
    pub seen: Option<Seen>,
    /// When it began, in milliseconds since the epoch.
    pub started: u64,
    /// Whether the file keeps it: not for a private session.
    pub keep: bool,
    /// Until its first read.
    pub first: Duration,
    pub timing: Timing,
}

/// What a watch shares with its thread.
pub struct Wiring {
    pub live: Arc<AtomicBool>,
    pub shown: Arc<Mutex<Shown>>,
    pub inbox: Sender<Signal>,
}

pub enum Next {
    Wait(Duration),
    Done,
}

pub struct Life {
    key: Key,
    provider: Provider,
    started: u64,
    keep: bool,
    timing: Timing,
    /// What the watch passed on so far, in memory.
    seen: Seen,
    /// What the file holds as the baseline.
    kept: Option<Seen>,
    url: String,
    /// What the session is to be told and has not been.
    queue: Vec<Reason>,
    ended: Option<String>,
    /// A wake that was handed on: how many reasons of the queue it carries.
    flight: Option<usize>,
    refusals: u32,
    read_at: Instant,
    send_at: Instant,
    /// What it last told the session, or why it ended.
    said: String,
    /// Why the wake waits.
    unsent: Option<String>,
    /// Why the last read did not work.
    unread: Option<String>,
    /// The last error of saving the baseline, so it is logged once.
    unsaved: String,
    done: bool,
    live: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
    inbox: Sender<Signal>,
}

impl Life {
    pub fn new(spec: &Spec, now: Instant, wiring: Wiring) -> Life {
        Life {
            key: spec.key.clone(),
            provider: spec.provider,
            started: spec.started,
            keep: spec.keep,
            timing: spec.timing,
            seen: spec.seen.clone().unwrap_or_default(),
            kept: spec.seen.clone(),
            url: String::new(),
            queue: Vec::new(),
            ended: None,
            flight: None,
            refusals: 0,
            read_at: now + spec.first,
            send_at: now,
            said: "Watching.".to_string(),
            unsent: None,
            unread: None,
            unsaved: String::new(),
            done: false,
            live: wiring.live,
            shown: wiring.shown,
            inbox: wiring.inbox,
        }
    }

    /// One pass at `now` (`wall`: milliseconds since the epoch): the user's choice first, then the lease, a read when
    /// one is due, the wake, and the baseline in the file.
    pub fn tick(&mut self, now: Instant, wall: u64, backend: &dyn Backend) -> Next {
        if self.done {
            return Next::Done;
        }
        let (reactions, busy) = match backend.gate(&self.key) {
            Gate::Revoked(why) => return self.revoke(why, backend),
            Gate::Open { reactions, busy } => (reactions, busy),
        };
        if self.ended.is_none() && wall.saturating_sub(self.started) >= LEASE_MS {
            let change = ending(format!("It was watched for {} days, the longest a watch runs. Watch it again to go on.", LEASE_MS / 86_400_000), &reactions);
            self.take(change, backend);
        }
        if self.ended.is_none() && now >= self.read_at {
            match backend.read(&self.key) {
                Ok(read) => {
                    self.read_at = now + interval(&self.timing, self.provider, &read.pr);
                    self.url = read.pr["url"].as_str().unwrap_or("").to_string();
                    self.unread = None;
                    let change = super::step(&mut self.seen, &read.pr, &read.me, &reactions);
                    self.take(change, backend);
                }
                Err(Fault::Revoked(why)) => return self.revoke(why, backend),
                Err(Fault::Failed(error)) => {
                    self.read_at = now + self.timing.poll;
                    self.unread = Some(format!("Could not read the pull request: {}", tidy(&error, 160)));
                    let change = failed_read(&mut self.seen, &error, &reactions);
                    self.take(change, backend);
                }
            }
        }
        self.deliver(now, busy, backend);
        self.save();
        if self.ended.is_some() && self.queue.is_empty() && self.flight.is_none() {
            return self.finish();
        }
        self.show();
        Next::Wait(self.wait(now))
    }

    /// How the last wake went.
    pub fn told(&mut self, result: Result<(), String>, now: Instant, backend: &dyn Backend) {
        let Some(count) = self.flight.take() else { return };
        match result {
            Ok(()) => {
                let sent = count.min(self.queue.len());
                self.queue = self.queue.split_off(sent);
                self.refusals = 0;
                self.unsent = None;
            }
            // A turn that began meanwhile is not a refusal, and a session that is gone is not one to ask again.
            Err(error) => match backend.gate(&self.key) {
                Gate::Revoked(why) => {
                    self.revoke(why, backend);
                }
                Gate::Open { busy: true, .. } => {
                    self.send_at = now + self.timing.busy;
                    self.unsent = Some("Waiting for the session to finish its turn.".to_string());
                }
                Gate::Open { .. } => {
                    self.refusals += 1;
                    self.send_at = now + self.timing.backoff(self.refusals);
                    if let (Some(ended), true) = (&self.ended, self.refusals >= GIVE_UP) {
                        // The watch is over and the session cannot be told: the page says so, and the watch goes.
                        self.said = format!("{ended} The session could not be told: {}", tidy(&error, 160));
                        self.queue.clear();
                        self.unsent = None;
                        backend.emit(ForgeWatchEvent { session: self.key.session.clone(), number: self.key.number, reasons: Vec::new(), woke: false, ended: self.said.clone() });
                    } else {
                        self.unsent = Some(format!("Agent could not wake the session: {} It will try again.", tidy(&error, 160)));
                    }
                }
            },
        }
        self.show();
    }

    /// Takes what a read found: the session's part goes in the queue, the page hears all of it, and an end is noted.
    fn take(&mut self, change: Step, backend: &dyn Backend) {
        let Step { told, noted, ended } = change;
        let reasons: Vec<String> = told.iter().chain(noted.iter()).map(|reason| reason.text.clone()).collect();
        if reasons.is_empty() && ended.is_empty() {
            return;
        }
        let woke = !told.is_empty();
        let mut missed = false;
        for reason in &noted {
            let text = prompt(self.key.number, &self.url, std::slice::from_ref(reason), "");
            if backend.note(&self.key, reason.kind, text).is_err() {
                missed = true;
            }
        }
        // The wake in flight speaks of what came before this read: a comment since is news in the same words.
        let in_flight = self.flight.unwrap_or(0);
        for reason in told {
            if !self.queue[in_flight..].contains(&reason) {
                self.queue.push(reason);
            }
        }
        self.said = if ended.is_empty() { reasons.join(" ") } else { ended.clone() };
        if missed {
            self.said.push_str(" A note could not be added to this session.");
        }
        if !ended.is_empty() {
            self.ended = Some(ended.clone());
        }
        // The page reads the watches again when it hears the event, and finds what the event speaks of.
        self.show();
        backend.emit(ForgeWatchEvent { session: self.key.session.clone(), number: self.key.number, reasons, woke, ended });
    }

    /// Hands the queue on as one wake, unless a wake is in flight, a refusal asked for time, or a turn runs.
    fn deliver(&mut self, now: Instant, busy: bool, backend: &dyn Backend) {
        if self.flight.is_some() || self.queue.is_empty() || now < self.send_at || !self.live.load(Ordering::SeqCst) {
            return;
        }
        if busy {
            self.send_at = now + self.timing.busy;
            self.unsent = Some("Waiting for the session to finish its turn.".to_string());
            return;
        }
        if self.queue.len() > QUEUE {
            self.queue = self.queue.split_off(self.queue.len() - QUEUE);
        }
        let text = prompt(self.key.number, &self.url, &self.queue, self.ended.as_deref().unwrap_or(""));
        self.flight = Some(self.queue.len());
        backend.wake(&self.key, text, Ticket::new(self.live.clone(), self.inbox.clone()));
    }

    /// Moves the baseline in the file on once nothing is waiting to be told. A failure is logged once and tried again.
    fn save(&mut self) {
        if !self.keep || self.done || !self.queue.is_empty() || self.flight.is_some() || self.ended.is_some() {
            return;
        }
        let seen = Seen { failures: 0, ..self.seen.clone() };
        if self.kept.as_ref() == Some(&seen) {
            return;
        }
        match disk::keep(&self.key.root, &self.key.session, self.key.number, self.started, &seen) {
            Ok(true) => {
                self.kept = Some(seen);
                self.unsaved.clear();
            }
            // Replaced or forgotten meanwhile: not this watch's record any more.
            Ok(false) => {}
            Err(error) => {
                if self.unsaved != error {
                    eprintln!("ade: {error}");
                    self.unsaved = error;
                }
            }
        }
    }

    /// The user's choice no longer stands: the watch ends without a word to the session, and the page hears why.
    fn revoke(&mut self, why: String, backend: &dyn Backend) -> Next {
        self.said = why.clone();
        backend.emit(ForgeWatchEvent { session: self.key.session.clone(), number: self.key.number, reasons: Vec::new(), woke: false, ended: why });
        self.finish()
    }

    fn finish(&mut self) -> Next {
        self.done = true;
        if self.keep
            && let Err(error) = disk::remove(&self.key.root, &self.key.session, self.key.number, Some(self.started))
        {
            eprintln!("ade: {error}");
        }
        Next::Done
    }

    fn wait(&self, now: Instant) -> Duration {
        let mut due = now + self.timing.poll;
        if self.ended.is_none() {
            due = due.min(self.read_at);
        }
        if self.flight.is_none() && !self.queue.is_empty() {
            due = due.min(self.send_at);
        }
        due.saturating_duration_since(now).max(Duration::from_millis(5))
    }

    fn show(&self) {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        shown.status = self.unsent.clone().or_else(|| self.unread.clone()).unwrap_or_else(|| self.said.clone());
        shown.ending = self.ended.is_some();
    }
}
