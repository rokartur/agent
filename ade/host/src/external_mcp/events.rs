//! The Events extension of MCP (SEP-3415): what happens in the sessions a client may see, by poll and by stream.
//!
//! A client's events come from one place: the milestone stream client access gives that client, which never carries
//! a private session. A thread reads it into a feed that keeps the last thousand events, and a poll, an open stream
//! and a webhook subscription all read that feed. An event says that a turn ended or that something waits for an
//! answer, never what was said: the text stays behind the tools, which ask for the scope to read it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::access::{Access, Answer, Source, Step};
use super::rpc::{self, Fail};
use super::state::{Shared, iso, radix36};
use crate::client_access::{Client, End, Scope};

pub const NAMES: [&str; 3] = ["thread.run_settled", "thread.needs_input", "thread.input_resolved"];
pub const EXTENSION: &str = "io.modelcontextprotocol/events";
/// The revision of MCP the extension is written for.
pub const REVISION: &str = "2026-07-28";
const SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";
/// Events a feed keeps. A reader further behind is told events are missing.
const KEPT: usize = 1000;
const DEFAULT_EVENTS: usize = 100;
const NEXT_POLL_MS: u64 = 5000;
const DEFAULT_HEARTBEAT_MS: u64 = 30_000;
const HEARTBEAT_MS: (u64, u64) = (1000, 300_000);
const MAX_STREAMS_PER_CLIENT: u32 = 2;
const MAX_STREAMS: u32 = 16;
/// A feed nobody read for this long is closed: it holds one of the client's live connections to the app.
const IDLE_MS: u64 = 10 * 60_000;
/// Questions and approvals a feed remembers, to say of an answer what it answered.
const ASKED_KEPT: usize = 512;
const MAX_NAMED: usize = 200;
const STREAM_BATCH: usize = 256;

/// One event, as a feed keeps it.
#[derive(Clone, Debug)]
pub struct Kept {
    /// Its place in the feed: a cursor is this number.
    pub seq: u64,
    /// Which of `NAMES`.
    pub name: usize,
    /// When the record was written.
    pub at: u64,
    pub session: String,
    /// The record's place in its session's log.
    pub record: u64,
    /// What this kind of event adds to the fields every event has.
    pub more: Map<String, Value>,
}

struct State {
    kept: VecDeque<Kept>,
    /// The place of the newest event, or of the gap after it.
    head: u64,
    /// For each kind of event, the highest place that can no longer be read.
    dropped: [u64; 3],
    asked: VecDeque<((String, String), &'static str)>,
    ended: Option<End>,
    /// When a poll, a stream or a subscription last came for it.
    used: u64,
}

/// The events of one client.
pub struct Feed {
    pub client: String,
    /// What its cursors start with: a cursor of another feed, or of another start of the app, is not one of its own.
    prefix: String,
    state: Mutex<State>,
    wake: Condvar,
    streams: AtomicU32,
    /// Streams and subscriptions that read it: a feed in use is not closed for being idle.
    pins: AtomicU32,
}

/// Where a reader stands in a feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Seq(u64),
    /// A cursor this feed did not give: everything kept is read again, and the reader is told events may be missing.
    Stale,
}

pub struct Scan {
    pub events: Vec<Kept>,
    /// Where the next read starts.
    pub position: u64,
    /// Events the reader asked for are gone, or were left out for their age.
    pub truncated: bool,
    /// More events wait than the reader asked for at once.
    pub more: bool,
}

fn request_id(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The outcome of a turn in T3 Code's four words; `stopReason` carries the agent's own.
fn outcome(stop_reason: &str) -> &'static str {
    match stop_reason {
        "cancelled" => "cancelled",
        "aborted" | "refusal" => "failed",
        "max_tokens" | "max_turn_requests" => "interrupted",
        _ => "completed",
    }
}

impl Feed {
    fn new(client: &str, prefix: String, now: u64) -> Feed {
        Feed {
            client: client.into(),
            prefix,
            state: Mutex::new(State { kept: VecDeque::new(), head: 0, dropped: [0; 3], asked: VecDeque::new(), ended: None, used: now }),
            wake: Condvar::new(),
            streams: AtomicU32::new(0),
            pins: AtomicU32::new(0),
        }
    }

    pub fn cursor(&self, seq: u64) -> String {
        format!("{}.{seq}", self.prefix)
    }

    pub fn head(&self) -> u64 {
        self.state.lock().unwrap().head
    }

    pub fn ended(&self) -> Option<End> {
        self.state.lock().unwrap().ended
    }

    pub fn pin(&self) {
        self.pins.fetch_add(1, Ordering::SeqCst);
    }

    pub fn unpin(&self) {
        self.pins.fetch_sub(1, Ordering::SeqCst);
    }

    /// Waits for the next event, or for `tick`.
    pub fn wait(&self, tick: Duration) {
        let state = self.state.lock().unwrap();
        let _ = self.wake.wait_timeout(state, tick);
    }

    /// Where `cursor` stands; without one, at the newest event.
    pub fn position(&self, cursor: Option<&str>) -> Position {
        let head = self.head();
        let Some(cursor) = cursor else { return Position::Seq(head) };
        match cursor.split_once('.').filter(|(prefix, _)| *prefix == self.prefix).and_then(|(_, seq)| seq.parse::<u64>().ok()) {
            Some(seq) if seq <= head && !cursor.contains(['+', ' ']) => Position::Seq(seq),
            _ => Position::Stale,
        }
    }

    /// Whether events of kind `name` after `seq` are gone.
    pub fn missed(&self, seq: u64, name: usize) -> bool {
        self.state.lock().unwrap().dropped[name] > seq
    }

    /// Events are missing from here on: every reader behind this place is told so.
    fn gap(&self) {
        let mut state = self.state.lock().unwrap();
        state.head += 1;
        state.dropped = [state.head; 3];
        self.wake.notify_all();
    }

    fn end(&self, end: End) {
        let mut state = self.state.lock().unwrap();
        if end == End::Lagged {
            // Marked together with the end: a reader told of the gap must not find the feed still open.
            state.head += 1;
            state.dropped = [state.head; 3];
        }
        state.ended = Some(end);
        self.wake.notify_all();
    }

    fn unused(&self, now: u64) -> bool {
        self.pins.load(Ordering::SeqCst) == 0 && now.saturating_sub(self.state.lock().unwrap().used) >= IDLE_MS
    }

    fn keep(state: &mut State, name: usize, at: u64, session: &str, record: u64, more: Map<String, Value>) {
        state.head += 1;
        state.kept.push_back(Kept { seq: state.head, name, at, session: session.into(), record, more });
        if state.kept.len() > KEPT
            && let Some(old) = state.kept.pop_front()
        {
            state.dropped[old.name] = old.seq;
        }
    }

    /// Takes a record of the milestone stream: `{"session": …, "record": {"seq", "at", "event"}}`.
    fn take(&self, text: &str) {
        let Ok(sent) = serde_json::from_str::<Value>(text) else { return };
        let (Some(session), record) = (sent["session"].as_str(), &sent["record"]) else { return };
        let (seq, at, event) = (record["seq"].as_u64().unwrap_or(0), record["at"].as_u64().unwrap_or(0), &record["event"]);
        let mut state = self.state.lock().unwrap();
        match event["type"].as_str() {
            Some("turn_end") => {
                let reason = event["stop_reason"].as_str().unwrap_or_default();
                let more = json!({"outcome": outcome(reason), "stopReason": reason});
                Feed::keep(&mut state, 0, at, session, seq, more.as_object().cloned().unwrap_or_default());
            }
            Some(kind @ ("permission" | "question")) => {
                let (request, kind) = (request_id(&event["request"]), if kind == "permission" { "approval" } else { "user_input" });
                if state.asked.len() >= ASKED_KEPT {
                    state.asked.pop_front();
                }
                state.asked.push_back(((session.to_string(), request.clone()), kind));
                let more = json!({"requestId": request, "kind": kind});
                Feed::keep(&mut state, 1, at, session, seq, more.as_object().cloned().unwrap_or_default());
            }
            Some("answered") => {
                let key = (session.to_string(), request_id(&event["request"]));
                // An answer to something asked before this feed opened is taken for a question's.
                let kind = state.asked.iter().position(|(known, _)| *known == key).and_then(|at| state.asked.remove(at)).map_or("user_input", |(_, kind)| kind);
                let more = json!({"requestId": key.1, "kind": kind, "resolution": if event["answer"].is_null() { "cancelled" } else { "resolved" }});
                Feed::keep(&mut state, 2, at, session, seq, more.as_object().cloned().unwrap_or_default());
            }
            _ => return,
        }
        drop(state);
        self.wake.notify_all();
    }

    /// The events of kind `name` after `from` that `filter` lets through, `max` at most.
    pub fn scan(&self, from: Position, name: usize, filter: &Filter, since: Option<u64>, max: usize) -> Scan {
        let state = self.state.lock().unwrap();
        let (start, mut truncated) = match from {
            Position::Seq(seq) if seq <= state.head => (seq, state.dropped[name] > seq),
            _ => (0, true),
        };
        let (mut events, mut position, mut more) = (Vec::new(), start, false);
        for kept in state.kept.iter().filter(|kept| kept.seq > start && kept.name == name) {
            if since.is_some_and(|since| kept.at < since) {
                truncated = true;
            } else if filter.passes(&kept.session) {
                if events.len() == max {
                    more = true;
                    break;
                }
                events.push(kept.clone());
            }
            position = kept.seq;
        }
        // Everything was read: the next read starts at the newest place, past what was not asked for.
        Scan { events, position: if more { position } else { state.head }, truncated, more }
    }
}

/// The event as every delivery mode sends it. The same event has the same id in each.
pub fn event_json(feed: &Feed, kept: &Kept, project: Option<&str>) -> Value {
    let name = NAMES[kept.name];
    let id = format!("{}:{}:{name}", kept.session, kept.record);
    let digest = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, id.as_bytes()));
    let when = iso(kept.at);
    let mut data = json!({"id": id, "type": name, "occurredAt": when, "projectId": project, "threadId": kept.session, "parentThreadId": null, "isSubagentChild": false});
    if let Some(fields) = data.as_object_mut() {
        fields.extend(kept.more.clone());
    }
    json!({"eventId": format!("evt_{}", &digest[..22]), "name": name, "timestamp": when, "cursor": feed.cursor(kept.seq), "data": data})
}

/// Which events a reader asked for.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    threads: Option<HashSet<String>>,
    /// The sessions of the projects asked for, each with its project.
    projects: Option<HashMap<String, String>>,
    children: bool,
}

impl Filter {
    fn passes(&self, session: &str) -> bool {
        self.threads.as_ref().is_none_or(|threads| threads.contains(session)) && self.projects.as_ref().is_none_or(|projects| projects.contains_key(session))
    }

    pub fn project(&self, session: &str) -> Option<&str> {
        self.projects.as_ref()?.get(session).map(String::as_str)
    }

    /// The filter as text that is the same whenever the filter is.
    pub fn canonical(&self) -> Value {
        let mut threads: Option<Vec<&String>> = self.threads.as_ref().map(|threads| threads.iter().collect());
        if let Some(threads) = &mut threads {
            threads.sort();
        }
        json!({"includeSubagentChildren": self.children, "threadIds": threads})
    }
}

/// What a client must hold to hear of sessions at all.
pub fn readable(client: &Client) -> Result<(), Fail> {
    if client.allows(Scope::Read) { Ok(()) } else { Err(Fail::rpc(rpc::FORBIDDEN, format!("Events need the permission \"{}\", which this client was paired without.", Scope::Read.title()))) }
}

/// The parameters `events/poll`, `events/stream`, `events/subscribe` and `events/unsubscribe` share.
pub struct Asked {
    pub name: usize,
    pub cursor: Option<String>,
    pub max: usize,
    pub max_age: Option<u64>,
    pub heartbeat: u64,
    threads: Option<Vec<String>>,
    projects: Option<Vec<String>>,
    children: bool,
}

fn names_of(value: &Value, key: &str) -> Result<Vec<String>, Fail> {
    let refused = || Fail::params(format!("arguments.{key} is a list of up to {MAX_NAMED} ids"));
    let items = value.as_array().filter(|items| items.len() <= MAX_NAMED).ok_or_else(refused)?;
    items.iter().map(|item| item.as_str().filter(|text| !text.is_empty() && text.len() <= 1024).map(str::to_string).ok_or_else(refused)).collect()
}

impl Asked {
    /// `pushed` is a stream or a subscription, which is narrowed when it opens and not again.
    pub fn read(params: &Value, pushed: bool) -> Result<Asked, Fail> {
        let name = params.get("name").and_then(Value::as_str).ok_or_else(|| Fail::params("name is the event to read: one of events/list"))?;
        let name = NAMES
            .iter()
            .position(|known| *known == name)
            .ok_or_else(|| Fail::rpc_with(rpc::NOT_FOUND, "This server has no such event. events/list names the ones it has.", json!({"kind": "event"})))?;
        let cursor = match params.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(cursor)) => Some(cursor.clone()),
            Some(_) => return Err(Fail::params("cursor is the text an earlier answer gave, or null to start from now")),
        };
        let whole = |key: &str| match params.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_u64().map(Some).ok_or_else(|| Fail::params(format!("{key} is a whole number"))),
        };
        let max = match whole("maxEvents")? {
            None => DEFAULT_EVENTS,
            Some(max) if (1..=KEPT as u64).contains(&max) => max as usize,
            Some(_) => return Err(Fail::params(format!("maxEvents is between 1 and {KEPT}"))),
        };
        let heartbeat = whole("heartbeatMs")?.unwrap_or(DEFAULT_HEARTBEAT_MS).clamp(HEARTBEAT_MS.0, HEARTBEAT_MS.1);
        let mut asked = Asked { name, cursor, max, max_age: whole("maxAgeMs")?, heartbeat, threads: None, projects: None, children: false };
        match params.get("arguments") {
            None | Some(Value::Null) => {}
            Some(Value::Object(arguments)) => {
                for (key, value) in arguments {
                    match key.as_str() {
                        "threadIds" => asked.threads = Some(names_of(value, key)?),
                        "projectIds" if pushed => return Err(Fail::params("arguments.projectIds narrows a poll only: a stream or a subscription is narrowed by threadIds")),
                        "projectIds" => asked.projects = Some(names_of(value, key)?),
                        "includeSubagentChildren" => asked.children = value.as_bool().ok_or_else(|| Fail::params("arguments.includeSubagentChildren is true or false"))?,
                        _ => return Err(Fail::params(format!("arguments has no `{}`: it takes threadIds, projectIds and includeSubagentChildren", super::state::plain(key, 40)))),
                    }
                }
            }
            Some(_) => return Err(Fail::params("arguments is an object")),
        }
        Ok(asked)
    }

    /// The filter asked for. Projects are read from the app as the client: a project it may not see has no sessions.
    pub fn filter(&self, access: &dyn Access, client: &Client) -> Result<Filter, Fail> {
        let projects = match &self.projects {
            None => None,
            Some(asked) => {
                let rows = rpc::rows(access, client, json!({"show_archived": true}), true).map_err(|refused| refused.for_rpc())?;
                Some(rows.iter().filter_map(|row| Some((row["id"].as_str()?.to_string(), row["project"].as_str()?.to_string()))).filter(|(_, project)| asked.contains(project)).collect())
            }
        };
        Ok(Filter { threads: self.threads.as_ref().map(|threads| threads.iter().cloned().collect()), projects, children: self.children })
    }
}

/// The feeds, one for each client that reads events.
#[derive(Default)]
pub struct Feeds {
    open: Mutex<HashMap<String, Arc<Feed>>>,
    made: AtomicU64,
}

impl Feeds {
    /// Clients whose feed is being read into.
    pub fn open(&self) -> u32 {
        self.open.lock().unwrap().values().filter(|feed| feed.ended().is_none()).count() as u32
    }

    pub fn wake_all(&self) {
        for feed in self.open.lock().unwrap().values() {
            feed.wake.notify_all();
        }
    }

    /// The feed of `client`, opened if it has none, and opened again if the app ended it for falling behind.
    pub fn ensure(shared: &Arc<Shared>, access: &dyn Access, client: &Client) -> Result<Arc<Feed>, Fail> {
        let refused = |response: crate::client_access::Response| match response.status {
            401 => Fail::Http(response),
            403 => Fail::rpc(rpc::FORBIDDEN, format!("Events need the permission \"{}\", which this client was paired without.", Scope::Read.title())),
            429 => Fail::rpc_with(rpc::EXHAUSTED, "This client has as many live connections to this computer as it may. Close one, then try again.", json!({"limit": "streams"})),
            _ => Fail::internal("This computer could not open the event feed. Try again."),
        };
        let now = shared.now();
        let mut open = shared.feeds.open.lock().unwrap();
        // A feed that fell behind and that its client never came back for is forgotten.
        open.retain(|_, feed| !(feed.ended() == Some(End::Lagged) && feed.unused(now)));
        let again = match open.get(&client.id) {
            Some(feed) if feed.ended().is_none() => {
                feed.state.lock().unwrap().used = now;
                return Ok(feed.clone());
            }
            Some(feed) if feed.ended() == Some(End::Lagged) => Some(feed.clone()),
            _ => None,
        };
        let source = access.milestones(client).map_err(refused)?;
        let feed = match again {
            Some(feed) => {
                // What happened while nothing was read is not known: readers behind this place are told.
                feed.gap();
                let mut state = feed.state.lock().unwrap();
                (state.ended, state.used) = (None, now);
                drop(state);
                feed
            }
            None => {
                let prefix = format!("{}-{}", shared.epoch, radix36(shared.feeds.made.fetch_add(1, Ordering::SeqCst)));
                let feed = Arc::new(Feed::new(&client.id, prefix, now));
                open.insert(client.id.clone(), feed.clone());
                feed
            }
        };
        let reader = (shared.clone(), feed.clone());
        if std::thread::Builder::new().name("external-mcp-events".into()).spawn(move || read(&reader.0, &reader.1, source)).is_err() {
            open.remove(&client.id);
            feed.end(End::Stopped);
            return Err(Fail::internal("This computer could not open the event feed. Try again."));
        }
        drop(open);
        shared.changed();
        Ok(feed)
    }

    fn close_unused(&self, feed: &Arc<Feed>, now: u64) -> bool {
        let mut open = self.open.lock().unwrap();
        let unused = feed.unused(now);
        if unused && open.get(&feed.client).is_some_and(|known| Arc::ptr_eq(known, feed)) {
            open.remove(&feed.client);
        }
        unused
    }

    fn forget(&self, feed: &Arc<Feed>) {
        let mut open = self.open.lock().unwrap();
        if open.get(&feed.client).is_some_and(|known| Arc::ptr_eq(known, feed)) {
            open.remove(&feed.client);
        }
    }
}

/// Reads a client's milestone stream into its feed until the stream ends, the feed goes unused or the app stops.
fn read(shared: &Arc<Shared>, feed: &Arc<Feed>, mut source: Box<dyn Source>) {
    let end = loop {
        if shared.stopped() {
            break End::Stopped;
        }
        match source.next(shared.tick) {
            Step::Record(text) => feed.take(&text),
            Step::Idle => {
                if shared.feeds.close_unused(feed, shared.now()) {
                    break End::Stopped;
                }
            }
            Step::Ended(end) => break end,
        }
    };
    // Leaves the app's stream before anything else hears the feed is over.
    drop(source);
    // A feed that fell behind is kept for the client's next request to open again.
    if end != End::Lagged {
        shared.feeds.forget(feed);
    }
    feed.end(end);
    shared.changed();
}

/// `events/list`.
pub fn list(shared: &Shared) -> Value {
    let delivery: &[&str] = if shared.webhooks_enabled() { &["poll", "push", "webhook"] } else { &["poll", "push"] };
    let input = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "threadIds": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_NAMED, "description": "Only these threads."},
            "projectIds": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_NAMED, "description": "Only the threads of these projects. For a poll."},
            "includeSubagentChildren": {"type": "boolean", "description": "Accepted for T3 Code's clients. A subagent's session is reported like any other here."},
        },
    });
    let payload = |more: Value, required: &[&str]| {
        let mut properties = json!({
            "id": {"type": "string"},
            "type": {"type": "string"},
            "occurredAt": {"type": "string", "format": "date-time"},
            "projectId": {"type": ["string", "null"]},
            "threadId": {"type": "string"},
            "parentThreadId": {"type": ["string", "null"]},
            "isSubagentChild": {"type": "boolean"},
        });
        if let (Some(properties), Some(more)) = (properties.as_object_mut(), more.as_object()) {
            properties.extend(more.clone());
        }
        let mut all = vec!["id", "type", "occurredAt", "threadId"];
        all.extend_from_slice(required);
        json!({"type": "object", "properties": properties, "required": all})
    };
    let kinds = json!({"type": "string", "enum": ["user_input", "approval"]});
    let described = [
        (
            "A turn of a thread ended: completed, failed, interrupted or cancelled.",
            payload(json!({"outcome": {"type": "string", "enum": ["completed", "failed", "interrupted", "cancelled"]}, "stopReason": {"type": "string"}}), &["outcome"]),
        ),
        (
            "A thread waits for its person: the agent asked a question, or asks to approve an action. The event does not say what was asked.",
            payload(json!({"requestId": {"type": "string"}, "kind": kinds}), &["requestId", "kind"]),
        ),
        (
            "What a thread waited for was answered or cancelled.",
            payload(json!({"requestId": {"type": "string"}, "kind": kinds, "resolution": {"type": "string", "enum": ["resolved", "cancelled"]}}), &["requestId", "kind", "resolution"]),
        ),
    ];
    let events: Vec<Value> = NAMES
        .iter()
        .zip(described)
        .map(|(name, (description, payload))| json!({"name": name, "description": description, "delivery": delivery, "inputSchema": input, "payloadSchema": payload}))
        .collect();
    json!({"events": events, "resultType": "complete"})
}

/// `events/poll`: the events since a cursor, a page at a time.
pub fn poll(shared: &Arc<Shared>, access: &dyn Access, client: &Client, params: &Value) -> Result<Value, Fail> {
    readable(client)?;
    let asked = Asked::read(params, false)?;
    let filter = asked.filter(access, client)?;
    let feed = Feeds::ensure(shared, access, client)?;
    let since = asked.max_age.map(|age| shared.now().saturating_sub(age));
    let scan = feed.scan(feed.position(asked.cursor.as_deref()), asked.name, &filter, since, asked.max);
    let events: Vec<Value> = scan.events.iter().map(|kept| event_json(&feed, kept, filter.project(&kept.session))).collect();
    Ok(json!({"events": events, "cursor": feed.cursor(scan.position), "truncated": scan.truncated, "hasMore": scan.more, "nextPollMs": NEXT_POLL_MS, "resultType": "complete"}))
}

/// One of a client's places for an open stream, given back when the stream is over, however it ends.
struct Slot {
    shared: Arc<Shared>,
    feed: Arc<Feed>,
}

impl Slot {
    fn take(shared: &Arc<Shared>, feed: &Arc<Feed>) -> Option<Slot> {
        let below = |limit: u32| move |open: u32| (open < limit).then_some(open + 1);
        feed.streams.try_update(Ordering::SeqCst, Ordering::SeqCst, below(MAX_STREAMS_PER_CLIENT)).ok()?;
        if shared.streams.try_update(Ordering::SeqCst, Ordering::SeqCst, below(MAX_STREAMS)).is_err() {
            feed.streams.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        feed.pin();
        Some(Slot { shared: shared.clone(), feed: feed.clone() })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.feed.streams.fetch_sub(1, Ordering::SeqCst);
        self.shared.streams.fetch_sub(1, Ordering::SeqCst);
        self.feed.unpin();
        self.shared.changed();
    }
}

/// `events/stream`: the answer to the request is a stream of notifications, and the result comes last.
pub fn stream(shared: &Arc<Shared>, access: &dyn Access, client: &Client, id: &Value, params: &Value) -> Result<Answer, Fail> {
    readable(client)?;
    let asked = Asked::read(params, true)?;
    let filter = asked.filter(access, client)?;
    let feed = Feeds::ensure(shared, access, client)?;
    let slot = Slot::take(shared, &feed)
        .ok_or_else(|| Fail::rpc_with(rpc::EXHAUSTED, "This client has as many event streams open as it may. Close one, or poll.", json!({"limit": "streams", "max": MAX_STREAMS_PER_CLIENT})))?;
    shared.changed();
    let from = feed.position(asked.cursor.as_deref());
    let since = asked.max_age.map(|age| shared.now().saturating_sub(age));
    let id = id.clone();
    let write = move |out: &mut dyn Write| {
        let _ = Pushed { shared: &slot.shared, feed: &slot.feed, id: &id, name: asked.name, filter: &filter, heartbeat: asked.heartbeat, out }.run(from, since);
    };
    Ok(Answer::Stream { content_type: "text/event-stream", headers: Vec::new(), write: Box::new(write) })
}

struct Pushed<'a> {
    shared: &'a Shared,
    feed: &'a Feed,
    id: &'a Value,
    name: usize,
    filter: &'a Filter,
    heartbeat: u64,
    out: &'a mut dyn Write,
}

impl Pushed<'_> {
    fn meta(&self) -> Value {
        json!({SUBSCRIPTION: request_id(self.id)})
    }

    fn send(&mut self, message: &Value) -> std::io::Result<()> {
        self.out.write_all(format!("event: message\ndata: {message}\n\n").as_bytes())?;
        self.out.flush()
    }

    fn note(&mut self, kind: &str, mut params: Value) -> std::io::Result<()> {
        params["_meta"] = self.meta();
        self.send(&json!({"jsonrpc": "2.0", "method": format!("notifications/events/{kind}"), "params": params}))
    }

    /// Writes until the client closes the connection or the feed ends. An error is a write that failed.
    fn run(&mut self, from: Position, since: Option<u64>) -> std::io::Result<()> {
        let mut position = match from {
            Position::Seq(seq) => seq,
            Position::Stale => 0,
        };
        let mut scan = self.feed.scan(from, self.name, self.filter, since, STREAM_BATCH);
        self.note("active", json!({"cursor": self.feed.cursor(position), "truncated": scan.truncated, "heartbeatMs": self.heartbeat}))?;
        let mut last = self.shared.now();
        loop {
            for kept in &scan.events {
                self.note("event", event_json(self.feed, kept, self.filter.project(&kept.session)))?;
                last = self.shared.now();
            }
            position = scan.position;
            if !scan.more {
                let ended = if self.shared.stopped() { Some(End::Stopped) } else { self.feed.ended() };
                if let Some(end) = ended {
                    let (code, message) = match end {
                        End::Revoked => (rpc::FORBIDDEN, "Access revoked"),
                        End::Expired => (rpc::FORBIDDEN, "Access expired"),
                        End::Stopped => (rpc::INTERNAL, "This computer stopped serving clients"),
                        End::Lagged => (rpc::INTERNAL, "The event feed fell behind. Open the stream again from the last cursor."),
                    };
                    self.note("terminated", json!({"error": {"code": code, "message": message}}))?;
                    let meta = self.meta();
                    return self.send(&json!({"jsonrpc": "2.0", "id": self.id, "result": {"resultType": "complete", "_meta": meta}}));
                }
                if self.shared.now().saturating_sub(last) >= self.heartbeat {
                    self.note("heartbeat", json!({"cursor": self.feed.cursor(position)}))?;
                    last = self.shared.now();
                }
                self.feed.wait(self.shared.tick);
            }
            scan = self.feed.scan(Position::Seq(position), self.name, self.filter, None, STREAM_BATCH);
            if scan.truncated {
                // Events this stream had not sent are gone: it says so, and where it stands now.
                self.note("active", json!({"cursor": self.feed.cursor(scan.position), "truncated": true, "heartbeatMs": self.heartbeat}))?;
                last = self.shared.now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(session: &str, seq: u64, event: Value) -> String {
        json!({"session": session, "record": {"seq": seq, "at": 1_800_000_000_000u64, "event": event}}).to_string()
    }

    #[test]
    fn a_feed_keeps_what_changes_the_list_and_drops_what_it_cannot_read() {
        let feed = Feed::new("client-1", "e-0".into(), 0);
        for text in [
            "not json",
            "{}",
            &record("s1", 1, json!({"type": "user", "text": "a secret"})),
            &record("s1", 2, json!({"type": "title", "title": "T"})),
            &json!({"record": {"seq": 3, "event": {"type": "turn_end"}}}).to_string(),
        ] {
            feed.take(text);
        }
        assert_eq!(feed.head(), 0, "neither a prompt, a title nor a record without its session is an event");
        feed.take(&record("s1", 4, json!({"type": "turn_end", "stop_reason": "max_tokens"})));
        let scan = feed.scan(Position::Seq(0), 0, &Filter::default(), None, 10);
        assert_eq!((scan.events.len(), scan.position, scan.truncated, scan.more), (1, 1, false, false));
        let event = event_json(&feed, &scan.events[0], None);
        assert_eq!((event["data"]["outcome"].as_str(), event["data"]["stopReason"].as_str(), event["cursor"].as_str()), (Some("interrupted"), Some("max_tokens"), Some("e-0.1")));
        assert_eq!([outcome("end_turn"), outcome("refusal"), outcome("something new")], ["completed", "failed", "completed"]);
    }

    #[test]
    fn a_cursor_is_this_feeds_or_it_is_stale() {
        let feed = Feed::new("client-1", "e-0".into(), 0);
        feed.take(&record("s1", 1, json!({"type": "turn_end", "stop_reason": "end_turn"})));
        assert_eq!(feed.position(None), Position::Seq(1));
        assert_eq!(feed.position(Some("e-0.0")), Position::Seq(0));
        assert_eq!(feed.position(Some("e-0.1")), Position::Seq(1));
        // Negative: another feed's, one past the newest place, and text that only looks like a number.
        for stale in ["e-1.0", "e.0", "e-0.2", "e-0.-1", "e-0.+1", "e-0. 1", "e-0.1.0", "e-0", ""] {
            assert_eq!(feed.position(Some(stale)), Position::Stale, "{stale}");
        }
    }

    #[test]
    fn a_gap_is_told_to_every_reader_behind_it_once() {
        let feed = Feed::new("client-1", "e-0".into(), 0);
        feed.take(&record("s1", 1, json!({"type": "question", "request": 7, "message": "?"})));
        feed.gap();
        feed.take(&record("s1", 2, json!({"type": "answered", "request": 7, "answer": null})));
        for name in 0..3 {
            let behind = feed.scan(Position::Seq(0), name, &Filter::default(), None, 10);
            assert!(behind.truncated, "{name}");
            assert_eq!(behind.position, 3);
            assert!(!feed.scan(Position::Seq(behind.position), name, &Filter::default(), None, 10).truncated);
        }
        let answered = feed.scan(Position::Seq(2), 2, &Filter::default(), None, 10);
        assert_eq!((answered.truncated, answered.events[0].more["kind"].as_str(), answered.events[0].more["requestId"].as_str()), (false, Some("user_input"), Some("7")));
    }
}
