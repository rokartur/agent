//! A session: its stored events, the agent process it owns, and what the composer needs to know of it.

use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use base64::Engine as _;
use gpui_kit::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use serde_json::{Value, json};

use crate::agents::{self, Agent};
use crate::event::{self, Command, ConfigOption, Event, Record, Tokens};
use crate::store::{Log, SessionMeta, Store, now_ms};

/// Mechanic 1: after a batch of agent events commits, the next waits this long, so a burst commits once a frame.
const FRAME: Duration = Duration::from_millis(16);

pub struct Session {
    pub meta: SessionMeta,
    pub records: Vec<Record>,
    pub config: Vec<ConfigOption>,
    pub commands: Vec<Command>,
    /// Context tokens used and the window's size, from the last `usage_update`.
    pub usage: Option<(u64, u64)>,
    /// The session's cost so far in dollars, from the last `usage_update` that carried one.
    pub cost: Option<f64>,
    /// The version the running agent reported, empty before it starts.
    pub agent_version: String,
    /// The last turn's tokens, when the agent reported them.
    pub last_tokens: Option<Tokens>,
    store: Rc<RefCell<Store>>,
    log: Log,
    agent: Option<Rc<Agent>>,
    /// Closed when a start in progress ends; each caller that wants the agent waits on it.
    starting: Option<async_channel::Receiver<()>>,
    events: async_channel::Sender<Event>,
    _intake: Task<()>,
}

/// The records in this range were appended.
pub struct Appended(pub Range<usize>);

impl EventEmitter<Appended> for Session {}

impl Session {
    pub fn open(store: Rc<RefCell<Store>>, meta: SessionMeta, cx: &mut Context<Session>) -> Result<Session, String> {
        let (log, records) = store.borrow().open_session(&meta.id)?;
        let (events, receiver) = async_channel::unbounded();
        let intake = cx.spawn(async move |this: WeakEntity<Session>, cx: &mut AsyncApp| {
            while let Ok(first) = receiver.recv().await {
                let mut batch = vec![first];
                while let Ok(event) = receiver.try_recv() {
                    batch.push(event);
                }
                if this.update(cx, |session, cx| session.push(batch, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(FRAME).await;
            }
        });
        let mut session = Session {
            meta,
            records: Vec::new(),
            config: Vec::new(),
            commands: Vec::new(),
            usage: None,
            cost: None,
            agent_version: String::new(),
            last_tokens: None,
            store,
            log,
            agent: None,
            starting: None,
            events,
            _intake: intake,
        };
        for record in &records {
            session.note(&record.event);
        }
        // A stored version names a process that has exited; the next start reports its own.
        session.agent_version.clear();
        session.records = records;
        Ok(session)
    }

    pub fn new_meta(cwd: &str, command: Vec<String>) -> SessionMeta {
        SessionMeta { id: format!("{:x}{:x}", now_ms(), std::process::id()), cwd: cwd.into(), command, updated: now_ms(), ..SessionMeta::default() }
    }

    pub fn working(&self) -> bool {
        let last_turn = self.records.iter().rev().find(|record| matches!(record.event, Event::TurnStart | Event::TurnEnd { .. }));
        last_turn.is_some_and(|record| record.event == Event::TurnStart)
    }

    /// The permission request or question the agent waits on, if any: the "needs you" card.
    pub fn needs_you(&self) -> Option<&Event> {
        if !self.working() {
            return None;
        }
        let turn = self.records.iter().rposition(|record| record.event == Event::TurnStart).unwrap_or(0);
        let records = &self.records[turn..];
        records.iter().map(|record| &record.event).find(|event| match event {
            Event::Permission { request, .. } | Event::Question { request, .. } => {
                !records.iter().any(|record| matches!(&record.event, Event::Answered { request: answered, .. } if answered == request))
            }
            _ => false,
        })
    }

    /// Whether the agent still waits on the permission request or question `request`.
    pub fn waits_on(&self, request: &Value) -> bool {
        matches!(self.needs_you(), Some(Event::Permission { request: open, .. } | Event::Question { request: open, .. }) if open == request)
    }

    /// Whether the agent process is starting, so the composer can say so.
    pub fn starting(&self) -> bool {
        self.starting.is_some()
    }

    pub fn rename(&mut self, title: String, cx: &mut Context<Session>) {
        self.meta.title = title;
        self.save_meta();
        cx.notify();
    }

    /// Stops the agent and starts it again on its stored session, so an updated agent takes over.
    pub fn restart_agent(&mut self, cx: &mut Context<Session>) {
        if let Some(agent) = self.agent.take() {
            agent.close();
        }
        self.agent_version.clear();
        self.warm(cx);
    }

    pub fn has_agent(&self) -> bool {
        self.records.iter().any(|record| matches!(record.event, Event::Started { .. }))
    }

    /// Appends `events` to the log in one write and to the thread.
    pub fn push(&mut self, events: Vec<Event>, cx: &mut Context<Session>) {
        let start = self.records.len();
        let first = self.records.last().map_or(0, |record| record.seq + 1);
        let mut records = Vec::with_capacity(events.len());
        for (seq, event) in (first..).zip(events) {
            let event = event::bound(event);
            self.note(&event);
            records.push(Record { seq, at: now_ms(), event });
        }
        let ended = records.iter().any(|record| matches!(record.event, Event::TurnEnd { .. }));
        let titled = records.iter().any(|record| matches!(record.event, Event::Title { .. } | Event::Started { .. } | Event::User { .. }));
        if let Err(error) = self.log.append(&records) {
            eprintln!("ade: {error}");
        }
        self.records.extend(records);
        if ended && let Err(error) = self.log.sync() {
            eprintln!("ade: {error}");
        }
        if titled {
            self.meta.updated = now_ms();
            self.save_meta();
        }
        cx.emit(Appended(start..self.records.len()));
        cx.notify();
    }

    fn note(&mut self, event: &Event) {
        match event {
            Event::Config { options } => self.config = options.clone(),
            Event::Commands { commands } => self.commands = commands.clone(),
            Event::Usage { used, size, cost } => {
                self.usage = Some((*used, *size));
                self.cost = cost.or(self.cost);
            }
            Event::Started { agent_session, version, .. } => {
                self.meta.agent_session = agent_session.clone();
                self.agent_version = version.clone();
            }
            Event::Title { title } => self.meta.title = title.clone(),
            Event::TurnEnd { tokens: Some(tokens), .. } => self.last_tokens = Some(*tokens),
            Event::User { text, .. } if self.meta.title.is_empty() => self.meta.title = text.lines().next().unwrap_or_default().chars().take(80).collect(),
            _ => {}
        }
    }

    fn save_meta(&self) {
        if let Err(error) = self.store.borrow_mut().save_session(self.meta.clone()) {
            eprintln!("ade: {error}");
        }
    }

    pub fn blobs(&self) -> std::path::PathBuf {
        self.store.borrow().blobs()
    }

    /// Starts a turn with `text` and the files in `attachments`. A prompt sent while a turn runs is dropped; M2 queues it.
    pub fn send(&mut self, text: String, attachments: Vec<String>, cx: &mut Context<Session>) {
        if self.working() || (text.trim().is_empty() && attachments.is_empty()) {
            return;
        }
        let blocks = prompt_blocks(&text, &attachments);
        self.push(vec![Event::User { text, attachments }, Event::TurnStart], cx);
        let events = self.events.clone();
        cx.spawn(async move |this, cx| {
            let (stop_reason, tokens) = match agent(this.clone(), cx).await {
                Ok(agent) => match agent.prompt(blocks).await {
                    Ok(ended) => ended,
                    Err(error) => {
                        let _ = this.update(cx, |session, _| session.agent = None);
                        let _ = events.send(Event::Error { text: error }).await;
                        ("error".into(), None)
                    }
                },
                Err(error) => {
                    let _ = events.send(Event::Error { text: error }).await;
                    ("error".into(), None)
                }
            };
            // Through the intake, so the turn ends after every event the agent sent before its answer.
            let _ = events.send(Event::TurnEnd { stop_reason, tokens }).await;
        })
        .detach();
    }

    /// Starts the agent now, so a new session shows its pickers and commands before the first prompt.
    pub fn warm(&self, cx: &mut Context<Session>) {
        let events = self.events.clone();
        cx.spawn(async move |this, cx| {
            if let Err(error) = agent(this, cx).await {
                let _ = events.send(Event::Error { text: error }).await;
            }
        })
        .detach();
    }

    /// Cancels the turn; the agent's open requests are answered as cancelled first, as ACP asks.
    pub fn cancel(&mut self, cx: &mut Context<Session>) {
        while let Some(open) = self.needs_you().cloned() {
            let (request, answer) = match open {
                Event::Permission { request, .. } => (request, json!({"outcome": {"outcome": "cancelled"}})),
                Event::Question { request, .. } => (request, json!({"action": "cancel"})),
                _ => unreachable!("needs_you returns requests only"),
            };
            self.answer(request, answer, cx);
        }
        if let Some(agent) = &self.agent
            && let Err(error) = agent.cancel()
        {
            self.push(vec![Event::Error { text: error }], cx);
        }
    }

    /// `answer` is the JSON-RPC result for the agent's request.
    pub fn answer(&mut self, request: Value, answer: Value, cx: &mut Context<Session>) {
        if let Some(agent) = &self.agent
            && let Err(error) = agent.answer(&request, answer.clone())
        {
            self.push(vec![Event::Error { text: error }], cx);
        }
        self.push(vec![Event::Answered { request, answer }], cx);
    }

    pub fn set_option(&mut self, id: &str, value: String, cx: &mut Context<Session>) {
        let Some(option) = self.config.iter().find(|option| option.id == id).cloned() else { return };
        if option.current == value {
            return;
        }
        let events = self.events.clone();
        let chosen = value.clone();
        cx.spawn(async move |this, cx| {
            let value = chosen;
            let result = match agent(this, cx).await {
                Ok(agent) => agent.set_option(&option, &value).await,
                Err(error) => Err(error),
            };
            let event = match result {
                Ok(options) if !options.is_empty() => Event::Config { options },
                Ok(_) => return,
                Err(error) => Event::Error { text: error },
            };
            let _ = events.send(event).await;
        })
        .detach();
        // A mode set through session/set_mode answers with nothing, so the picker shows the choice right away.
        if let Some(option) = self.config.iter_mut().find(|option| option.id == id && option.via_mode) {
            option.current = value;
            let options = self.config.clone();
            self.push(vec![Event::Config { options }], cx);
        }
    }

    pub fn close(&mut self) {
        if let Some(agent) = self.agent.take() {
            agent.close();
        }
        let _ = self.log.sync();
    }
}

/// The session's agent, started on first use: a new agent session, or the stored one resumed.
async fn agent(this: WeakEntity<Session>, cx: &mut AsyncApp) -> Result<Rc<Agent>, String> {
    let gone = |_| "The session is closed.".to_string();
    loop {
        let (agent, starting) = this.read_with(cx, |session, _| (session.agent.clone(), session.starting.clone())).map_err(gone)?;
        if let Some(agent) = agent {
            return Ok(agent);
        }
        let Some(starting) = starting else { break };
        let _ = starting.recv().await;
    }
    let (done, waiting) = async_channel::bounded::<()>(1);
    let (meta, events) = this
        .update(cx, |session, cx| {
            session.starting = Some(waiting);
            cx.notify();
            (session.meta.clone(), session.events.clone())
        })
        .map_err(gone)?;
    let command = if meta.command.is_empty() { default_command() } else { meta.command.clone() };
    let mut started = agents::start(&command, &meta.cwd, &meta.agent_session, events.clone()).await;
    if let Err(error) = &started
        && !meta.agent_session.is_empty()
    {
        let _ = events.send(Event::Notice { text: format!("Could not resume the agent's session ({error}); started a new one without its history.") }).await;
        started = agents::start(&command, &meta.cwd, "", events).await;
    }
    let started = started.map(Rc::new);
    this.update(cx, |session, cx| {
        session.starting = None;
        session.agent = started.as_ref().ok().cloned();
        cx.notify();
    })
    .map_err(gone)?;
    drop(done);
    started
}

pub fn default_command() -> Vec<String> {
    vec!["agent".into(), "acp".into()]
}

/// The prompt as ACP content blocks: the text, then each attachment as an image, an embedded text file, or a link.
pub fn prompt_blocks(text: &str, attachments: &[String]) -> Vec<Value> {
    let mut blocks = vec![json!({"type": "text", "text": text})];
    for path in attachments {
        let uri = format!("file://{path}");
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let block = match (image_mime(path), std::fs::read(path)) {
            (Some(mime), Ok(bytes)) => json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes), "uri": uri}),
            (None, Ok(bytes)) => match String::from_utf8(bytes) {
                Ok(text) => json!({"type": "resource", "resource": {"uri": uri, "text": text}}),
                Err(_) => json!({"type": "resource_link", "uri": uri, "name": name}),
            },
            (_, Err(_)) => json!({"type": "resource_link", "uri": uri, "name": name}),
        };
        blocks.push(block);
    }
    blocks
}

pub fn image_mime(path: &str) -> Option<&'static str> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_become_image_resource_and_link_blocks() {
        let dir = std::env::temp_dir().join(format!("ade-blocks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("a.png");
        let text = dir.join("notes.md");
        let binary = dir.join("blob.bin");
        std::fs::write(&image, [137, 80, 78, 71]).unwrap();
        std::fs::write(&text, "# notes").unwrap();
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        let paths: Vec<String> = [&image, &text, &binary].iter().map(|path| path.to_string_lossy().into_owned()).collect();
        let blocks = prompt_blocks("look", &paths);
        assert_eq!(blocks[0], json!({"type": "text", "text": "look"}));
        assert_eq!((blocks[1]["type"].as_str(), blocks[1]["data"].as_str()), (Some("image"), Some("iVBORw==")));
        assert_eq!(blocks[2]["resource"]["text"], "# notes");
        assert_eq!(blocks[3]["type"], "resource_link");
    }
}
