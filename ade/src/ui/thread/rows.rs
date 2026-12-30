//! The transcript's rows, folded from a session's records (`thread.ts`). Which rows are open, and how far streamed text
//! is revealed, live in the view.

use std::rc::Rc;

use ade_core::event::{self, AgentPhase, AgentRun, Command, ConfigOption, Event, PermissionOption, PlanEntry, Record, Tokens, TranscriptPreferences};
use serde_json::Value;

use super::crew::Crew;
use super::mcp_app::{self, McpApp};
use super::mentions::{MentionKind, mention_ranges};

/// The agents a call started, for a workflow and for agents that outlive the call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentGroup {
    pub name: String,
    pub task: String,
    pub status: String,
    pub ended: Option<u64>,
    pub phases: Vec<AgentPhase>,
    pub agents: Vec<AgentRun>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    /// The subagent call it runs under.
    pub parent: Option<String>,
    pub group: Option<AgentGroup>,
    pub started: Option<u64>,
    /// When a subagent finished or failed.
    pub ended: Option<u64>,
    /// The `Code` call that made it.
    pub script: Option<String>,
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub input: Value,
    pub content: Vec<Value>,
    pub output: Value,
}

impl Call {
    pub fn is_running(&self) -> bool {
        self.status == "pending" || self.status == "in_progress"
    }

    pub fn failed(&self) -> bool {
        self.status == "failed"
    }

    pub fn completed(&self) -> bool {
        self.status == "completed"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnEnd {
    pub at: u64,
    pub reason: String,
    pub tokens: Option<Tokens>,
    pub cost: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub elapsed: u64,
    pub session: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Footer {
    pub started: u64,
    pub timing: Option<Timing>,
    /// The index the turn's first row went to, where this row moves once the turn ends.
    pub start: usize,
    pub cost_before: Option<f64>,
    pub compacted: bool,
    pub ended: Option<TurnEnd>,
    /// A turn no prompt began, such as a trigger's: the seq of its `turn_start`, which then begins it.
    pub turn: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Permission {
    /// The subagent that asks.
    pub subagent: Option<String>,
    pub request: Value,
    pub title: String,
    pub options: Vec<PermissionOption>,
    pub tool: Value,
    pub answer: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub request: Value,
    pub message: String,
    pub schema: Value,
    pub field: String,
    pub choices: Vec<(String, String)>,
    /// It proposes a plan or a text over its choices.
    pub proposal: bool,
    pub answer: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// `seq`: its record's, which begins its turn, as a feedback card names the turn it was made in; `at`: when it was
    /// sent, shown with its actions.
    User {
        text: String,
        attachments: Vec<String>,
        seq: Option<u64>,
        at: Option<u64>,
    },
    Text(String),
    /// What the agent sent with a `send_to_user` call: its own words, as a reply.
    Sent {
        call: Rc<Call>,
        text: String,
    },
    Thought(String),
    Image {
        mime: String,
        data: Rc<str>,
    },
    /// `cards`, on a copy the transcript shows: the results of calls it leaves out, which show as cards wherever the
    /// calls are folded or hidden.
    Tools {
        calls: Vec<Rc<Call>>,
        cards: Vec<Rc<Call>>,
    },
    Subagent {
        call: Rc<Call>,
        steps: Vec<Rc<Call>>,
    },
    Report {
        session: String,
        title: String,
        text: String,
    },
    Trigger {
        trigger: String,
        text: String,
        context: bool,
    },
    LinkRequest {
        seq: Option<u64>,
        link: String,
        number: u64,
        answer: Option<bool>,
    },
    Gate {
        text: String,
        decided: bool,
    },
    Plan(Vec<PlanEntry>),
    Permission(Permission),
    Question(Question),
    Divider(String),
    Note(String),
    /// `at`: when the error came, in milliseconds since the epoch.
    Banner {
        text: String,
        rate_limit: bool,
        at: Option<u64>,
    },
    /// An `app` has its own page, and `html` is empty then.
    Html {
        html: Rc<str>,
        app: Option<Rc<McpApp>>,
    },
    Footer(Footer),
}

/// `id` stays with a row while rows move, so the view keys and keeps its open state by it. Rows above a `/clear` have
/// negative ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: i64,
    pub body: Body,
}

impl Row {
    pub fn is_user(&self) -> bool {
        matches!(self.body, Body::User { .. })
    }

    /// The text of a prompt, None for any other row.
    pub fn prompt(&self) -> Option<&str> {
        if let Body::User { text, .. } = &self.body { Some(text) } else { None }
    }

    pub fn is_text(&self) -> bool {
        matches!(self.body, Body::Text(_))
    }

    pub fn is_footer(&self) -> bool {
        matches!(self.body, Body::Footer(_))
    }

    pub fn footer(&self) -> Option<&Footer> {
        if let Body::Footer(footer) = &self.body { Some(footer) } else { None }
    }

    /// The footer of a turn that still runs.
    pub fn open_footer(&self) -> Option<&Footer> {
        self.footer().filter(|footer| footer.ended.is_none())
    }

    /// The model's current history has it: rows above a `/clear` stay readable, copyable and findable, and offer nothing
    /// that acts on the history.
    pub fn is_current(&self) -> bool {
        self.id >= 0
    }
}

/// While the agent sends the history again, every row counts as one of it.
pub const REPLAYING: i64 = i64::MAX;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thread {
    pub agent_version: Option<String>,
    pub failed: bool,
    pub offline: bool,
    pub rows: Vec<Rc<Row>>,
    pub config: Vec<ConfigOption>,
    pub cost: Option<f64>,
    /// Changes whenever the account's usage limits may have.
    pub limits_revision: u64,
    /// The tokens in the agent's context window and its size, as the agent last reported them.
    pub usage: Option<(u64, u64)>,
    /// The agent's slash commands; a skill's name starts with `skill:`.
    pub commands: Vec<Command>,
    pub transcript: Option<TranscriptPreferences>,
    /// The tasks and the open question of a coordinator.
    pub crew: Crew,
    pub next_id: i64,
    /// A prompt came since the last turn started or ended, so the next `turn_start` is that prompt's turn.
    prompted: bool,
    /// Rows with a lower id came with a replay of the history; `REPLAYING` while it runs.
    pub replayed_to: i64,
}

pub const VISIT: &str = "New since your last visit";

/// The events that draw a row the user reads, the ones the visit line can sit before.
fn draws(event: &Event) -> bool {
    matches!(
        event,
        Event::User { .. }
            | Event::AgentText { .. }
            | Event::AgentImage { .. }
            | Event::AgentHtml { .. }
            | Event::ToolCall { .. }
            | Event::Permission { .. }
            | Event::Question { .. }
            | Event::Error { .. }
    )
}

/// A session server names its session first, never as a resumed one, and is up once it has sent the history. An agent
/// that loads its session starts after it.
fn ends_replay(event: &Event) -> bool {
    matches!(event, Event::Link { up: true } | Event::Started { resumed: true, .. })
}

/// A shown session: its thread, whether its turn runs, and how many turns ended while it was shown, without those that a
/// replay brings back.
#[derive(Clone, Debug, Default)]
pub struct LiveThread {
    pub thread: Thread,
    pub working: bool,
    pub ended: usize,
}

impl LiveThread {
    /// A stored session's thread, with the visit line before the first shown record after `seen`, the last seq the user
    /// had in view.
    pub fn stored(records: &[Record], seen: Option<u64>, working: bool) -> LiveThread {
        let mut thread = Thread::default();
        let visit = seen.and_then(|seen| records.iter().position(|record| record.seq > seen && draws(&record.event)));
        let (before, after) = records.split_at(visit.unwrap_or(0));
        thread.apply(before);
        if visit.is_some() {
            thread.push(Body::Divider(VISIT.into()));
        }
        thread.apply(after);
        LiveThread { thread, working, ended: 0 }
    }

    /// Adds records it has not seen yet.
    pub fn append(&mut self, records: &[Record]) {
        let mut replaying = self.thread.replayed_to == REPLAYING;
        for record in records {
            match &record.event {
                Event::TurnStart => self.working = true,
                Event::Replay => (replaying, self.working) = (true, false),
                Event::TurnEnd { .. } => {
                    self.ended += usize::from(!replaying);
                    self.working = false;
                }
                event if ends_replay(event) => replaying = false,
                _ => {}
            }
        }
        self.thread.apply(records);
    }
}

impl Thread {
    /// Folds `records` in. Rows a record changes are new ones; the others stay the same `Rc`.
    pub fn apply(&mut self, records: &[Record]) {
        for record in records {
            self.apply_one(record.at, &record.event, Some(record.seq));
        }
    }

    /// Adds a row last, or before the footer of the turn still running.
    fn push(&mut self, body: Body) {
        let id = self.next_id;
        self.next_id += 1;
        self.rows.insert(tail_of(&self.rows), Rc::new(Row { id, body }));
    }

    fn change(&mut self, ix: usize, change: impl FnOnce(&mut Body)) {
        change(&mut Rc::make_mut(&mut self.rows[ix]).body);
    }

    fn open_footer(&self) -> Option<usize> {
        self.rows.iter().rposition(|row| row.open_footer().is_some())
    }

    fn change_footer(&mut self, change: impl FnOnce(&mut Footer)) {
        if let Some(ix) = self.open_footer() {
            self.change(ix, |body| {
                if let Body::Footer(footer) = body {
                    change(footer);
                }
            });
        }
    }

    /// Changes the last call `id`. `agent acp` closes an edit hook's check with an update of no call; its permission card
    /// has the answer.
    fn update_call(&mut self, id: &str, update: impl FnOnce(&mut Call)) -> Option<Rc<Call>> {
        let ix = self.rows.iter().rposition(|row| calls_of(row).any(|call| call.id == id))?;
        let row = Rc::make_mut(&mut self.rows[ix]);
        let call = match &mut row.body {
            Body::Sent { call, .. } => call,
            Body::Tools { calls, .. } => calls.iter_mut().find(|call| call.id == id)?,
            Body::Subagent { call, .. } if call.id == id => call,
            Body::Subagent { steps, .. } => steps.iter_mut().find(|call| call.id == id)?,
            _ => return None,
        };
        update(Rc::make_mut(call));
        let call = call.clone();
        if let Body::Sent { text, .. } = &mut row.body {
            if call.failed() {
                // A message the agent failed to send is a failed call again.
                row.body = Body::Tools { calls: vec![call.clone()], cards: Vec::new() };
            } else if let Some(sent) = sent_text(&call.input) {
                *text = sent.into();
            }
        }
        Some(call)
    }

    /// A tool may repeat its resources in an update. Distinct calls can display the same document with different inputs,
    /// permissions and results, so an interactive frame belongs to the call.
    fn append_frame(&mut self, html: &str, app: Option<McpApp>) {
        let at = self.rows.iter().position(|row| match (&row.body, &app) {
            (Body::Html { app: Some(shown), .. }, Some(app)) => shown.key == app.key,
            (Body::Html { app: None, html: shown }, None) => **shown == *html,
            _ => false,
        });
        match (at, app) {
            (Some(ix), Some(app)) => self.change(ix, |body| *body = Body::Html { html: html.into(), app: Some(Rc::new(app)) }),
            (Some(_), None) => {}
            (None, app) => self.push(Body::Html { html: html.into(), app: app.map(Rc::new) }),
        }
    }

    fn call_frames(&mut self, call: &Call) {
        // Agent CLI flattens embedded MCP resources to plain text. Use only a completed render call's original input,
        // never a tool's arbitrary text.
        if call.completed() && call.title.split_whitespace().next() == Some("mcp__ade-visual__html_render") {
            let html = call.input["html"].as_str().unwrap_or_default();
            if !html.trim().is_empty() {
                self.append_frame(html, None);
            }
        }
        for app in mcp_app::apps_of_call(call) {
            self.append_frame("", Some(app));
        }
        for item in &call.content {
            let block = &item["content"];
            let resource = &block["resource"];
            if block["type"] == "resource"
                && resource["mimeType"].as_str().is_some_and(|mime| mime.starts_with("text/html"))
                && !mcp_app::is_app_resource(resource)
                && let Some(html) = resource["text"].as_str()
            {
                self.append_frame(html, None);
            }
        }
    }

    fn apply_one(&mut self, at: u64, event: &Event, seq: Option<u64>) {
        self.crew.apply(event);
        if ends_replay(event) && self.replayed_to == REPLAYING {
            self.replayed_to = self.next_id;
        }
        // This notice is progress sent only to live clients. Once the CLI reports a result, the transcript should agree
        // with a replay, including after failure or cancellation.
        if matches!(event, Event::Compacted | Event::TurnEnd { .. })
            && let Some(end) = self.open_footer()
        {
            let start = self.rows[end].footer().map_or(end, |footer| footer.start).min(end);
            for ix in (start..end).rev() {
                if matches!(&self.rows[ix].body, Body::Note(text) if text == "Compacting context...") {
                    self.rows.remove(ix);
                }
            }
        }
        let tail = tail_of(&self.rows);
        let last = tail.checked_sub(1);
        match event {
            Event::AgentText { text } => match last.filter(|ix| self.rows[*ix].is_text()) {
                Some(ix) => self.change(ix, |body| {
                    if let Body::Text(old) = body {
                        old.push_str(text)
                    }
                }),
                None => self.push(Body::Text(text.clone())),
            },
            Event::User { text, attachments } => {
                self.prompted = true;
                self.push(Body::User { text: text.clone(), attachments: attachments.clone(), seq, at: Some(at) });
            }
            Event::Thought { text } => match last.filter(|ix| matches!(self.rows[*ix].body, Body::Thought(_))) {
                Some(ix) => self.change(ix, |body| {
                    if let Body::Thought(old) = body {
                        old.push_str(text)
                    }
                }),
                None => self.push(Body::Thought(text.clone())),
            },
            Event::AgentImage { mime, data } => self.push(Body::Image { mime: mime.clone(), data: data.as_str().into() }),
            Event::AgentHtml { uri, html } => match mcp_app::app_of_html(uri, html) {
                Some(app) => self.append_frame("", Some(app)),
                None => self.append_frame(html, None),
            },
            Event::TurnTiming { elapsed_ms, session_ms } => self.change_footer(|footer| footer.timing = Some(Timing { elapsed: *elapsed_ms, session: *session_ms })),
            Event::ToolCall { id, title, kind, status, input, content, parent, .. } => {
                let script = last.and_then(|ix| match &self.rows[ix].body {
                    Body::Tools { calls, .. } => calls
                        .iter()
                        .rfind(|call| call.status == "in_progress" && starts_word(&call.title, "Code") && id.strip_prefix(&call.id).is_some_and(|rest| rest.starts_with('-')))
                        .map(|call| call.id.clone()),
                    _ => None,
                });
                let call = Rc::new(Call {
                    parent: Some(parent.clone()).filter(|parent| !parent.is_empty()),
                    group: None,
                    started: (status == "in_progress").then_some(at),
                    ended: None,
                    script,
                    id: id.clone(),
                    title: title.clone(),
                    kind: kind.clone(),
                    status: status.clone(),
                    input: input.clone(),
                    content: content.clone(),
                    output: Value::Null,
                });
                let owner = call.parent.as_ref().and_then(|parent| self.rows.iter().rposition(|row| matches!(&row.body, Body::Subagent { call, .. } if call.id == *parent)));
                if is_send_to_user(&call.title) {
                    self.push(Body::Sent { text: sent_text(&call.input).unwrap_or_default().into(), call: call.clone() });
                } else if call.kind == "subagent" {
                    self.push(Body::Subagent { call: call.clone(), steps: Vec::new() });
                } else if let Some(ix) = owner {
                    self.change(ix, |body| {
                        if let Body::Subagent { steps, .. } = body {
                            steps.push(call.clone())
                        }
                    });
                } else if let Some(ix) = last.filter(|ix| matches!(self.rows[*ix].body, Body::Tools { .. })) {
                    self.change(ix, |body| {
                        if let Body::Tools { calls, .. } = body {
                            calls.push(call.clone())
                        }
                    });
                } else {
                    self.push(Body::Tools { calls: vec![call.clone()], cards: Vec::new() });
                }
                self.call_frames(&call);
            }
            Event::ToolUpdate { id, status, title, content, output, input } => {
                let updated = self.update_call(id, |call| {
                    let set = |field: &mut String, value: &Option<String>| {
                        if let Some(value) = value {
                            field.clone_from(value)
                        }
                    };
                    set(&mut call.status, status);
                    set(&mut call.title, title);
                    if let Some(input) = input {
                        call.input = input.clone();
                    }
                    if let Some(content) = content {
                        call.content = content.clone();
                    }
                    if let Some(output) = output {
                        call.output = output.clone();
                    }
                    if call.kind == "subagent" && call.ended.is_none() && (call.completed() || call.failed()) {
                        call.ended = Some(at);
                    }
                });
                if let Some(call) = updated {
                    self.call_frames(&call);
                }
            }
            Event::Agents { id, name, task, status, phases, agents } => {
                self.update_call(id, |call| {
                    let group = call.group.get_or_insert_default();
                    if !name.is_empty() {
                        group.name = name.clone();
                    }
                    if !task.is_empty() {
                        group.task = task.clone();
                    }
                    if !phases.is_empty() {
                        group.phases = phases.clone();
                    }
                    group.status = status.clone();
                    group.ended = (status != "running").then_some(at);
                    for agent in agents {
                        match group.agents.iter_mut().find(|old| old.id == agent.id) {
                            Some(old) => *old = agent.clone(),
                            None => group.agents.push(agent.clone()),
                        }
                    }
                });
            }
            Event::Plan { entries } => match self.rows.iter().position(|row| matches!(row.body, Body::Plan(_))) {
                Some(ix) => self.change(ix, |body| *body = Body::Plan(entries.clone())),
                None => self.push(Body::Plan(entries.clone())),
            },
            Event::Permission { request, title, options, tool } => {
                let subagent = self.asking_subagent(tool);
                self.push(Body::Permission(Permission { subagent, request: request.clone(), title: title.clone(), options: options.clone(), tool: tool.clone(), answer: None }));
            }
            Event::Question { request, message, schema } => {
                let (field, choices) = single_choice(schema).unwrap_or_default();
                let proposal = choices.len() >= 2 && message.trim().contains('\n');
                self.push(Body::Question(Question { request: request.clone(), message: message.clone(), schema: schema.clone(), field, choices, proposal, answer: None }));
            }
            Event::Answered { request, answer } => {
                let asked = |row: &Rc<Row>| match &row.body {
                    Body::Permission(permission) => permission.request == *request,
                    Body::Question(question) => question.request == *request,
                    _ => false,
                };
                if let Some(ix) = self.rows.iter().rposition(asked) {
                    self.change(ix, |body| match body {
                        Body::Permission(permission) => permission.answer = Some(answer_label(answer, &permission.options)),
                        Body::Question(question) => question.answer = Some(answer_label(answer, &[])),
                        _ => {}
                    });
                }
            }
            Event::Notice { text } => {
                // Before the first prompt the worktree's steps share one status line, as in T3 Code.
                let prompted = self.rows.iter().any(|row| row.is_user());
                match last.filter(|ix| !prompted && matches!(self.rows[*ix].body, Body::Note(_))) {
                    Some(ix) => self.change(ix, |body| *body = Body::Note(text.clone())),
                    None => self.push(Body::Note(text.clone())),
                }
            }
            Event::Compacted => {
                self.push(Body::Divider("Compacted the conversation".into()));
                self.change_footer(|footer| footer.compacted = true);
            }
            Event::Error { text } => self.push(Body::Banner { text: text.clone(), rate_limit: is_rate_limit(text), at: Some(at) }),
            Event::Mode { id } => {
                let options = event::with_mode(&self.config, id);
                self.configure(&options);
            }
            Event::Config { options } => self.configure(options),
            // The agent's own copy of the conversation replaces ADE's, which holds only the prompts ADE typed into a TUI.
            Event::Replay => {
                *self = Thread { next_id: self.next_id, limits_revision: self.limits_revision + 1, replayed_to: REPLAYING, crew: std::mem::take(&mut self.crew), ..Thread::default() };
            }
            Event::Started { version, resumed, .. } => {
                self.agent_version = Some(version.clone());
                // What ran in the background ended with the agent's last process.
                let running = |call: &Rc<Call>| call.group.as_ref().is_some_and(|group| group.status == "running");
                let left: Vec<String> = self.rows.iter().flat_map(|row| calls_of(row).filter(|call| running(call)).map(|call| call.id.clone())).collect();
                for id in left {
                    self.update_call(&id, |call| {
                        if let Some(group) = &mut call.group {
                            (group.status, group.ended) = ("stopped".into(), Some(at));
                        }
                    });
                }
                if *resumed {
                    self.push(Body::Divider("Resumed the agent's session".into()));
                }
            }
            Event::Usage { used, size, cost } => {
                self.cost = cost.or(self.cost);
                self.usage = Some((*used, *size));
            }
            Event::TurnStart => {
                self.failed = false;
                // As `turns_of` in ade/host/src/diagnostics/feedback.rs counts turns: a prompt since the last turn began this.
                let prompted = std::mem::take(&mut self.prompted);
                self.push(Body::Footer(Footer { started: at, timing: None, start: tail, cost_before: self.cost, compacted: false, ended: None, turn: if prompted { None } else { seq } }));
            }
            Event::TurnEnd { stop_reason, tokens } => {
                self.failed = stop_reason == "error";
                // An answer may lift a limit without a word of it, and a whole turn may come at once, so that nobody saw it work.
                self.limits_revision += 1;
                self.prompted = false;
                let Some(ix) = self.open_footer() else { return };
                let cost = self.cost;
                self.change_footer(|footer| {
                    let cost = cost.map(|cost| cost - footer.cost_before.unwrap_or(0.));
                    footer.ended = Some(TurnEnd { at, reason: stop_reason.clone(), tokens: *tokens, cost });
                });
                // As in T3 Code, the ended turn is headed by its "Worked for" row: it moves up from the bottom.
                let start = self.rows[ix].footer().map_or(ix, |footer| footer.start);
                if ix > start {
                    let footer = self.rows.remove(ix);
                    self.rows.insert(start, footer);
                }
            }
            // A live rewind redraws from the session's records, which `session_records` already retired.
            Event::Rewind { .. } => self.push(Body::Divider("Rewound the conversation".into())),
            Event::Handoff { fresh: true, .. } => self.push(Body::Divider("New session".into())),
            Event::Handoff { from, to, .. } => self.push(Body::Divider(format!("Handed off from {from} to {to}"))),
            Event::Task { name, after, .. } if after.is_empty() => self.push(Body::Divider(format!("Task {name}"))),
            Event::Task { name, after, .. } => self.push(Body::Divider(format!("Task {name}, after {}", after.join(", ")))),
            Event::Dispatched { task, .. } => self.push(Body::Divider(format!("Crew session started for {task}"))),
            Event::Gate { question, options } => {
                let list: String = options.iter().map(|option| format!("\n- {option}")).collect();
                let text = if list.is_empty() { question.clone() } else { format!("{question}\n{list}") };
                self.push(Body::Gate { text, decided: false });
            }
            Event::Report { session, title, text } => self.push(Body::Report { session: session.clone(), title: title.clone(), text: text.clone() }),
            Event::Woke { kind, text, context } => self.push(Body::Trigger { trigger: kind.clone(), text: text.clone(), context: *context }),
            Event::LinkRequest { kind, number } => self.push(Body::LinkRequest { seq, link: kind.clone(), number: *number, answer: None }),
            Event::LinkAnswered { kind, number, linked } => {
                let asked = |row: &Rc<Row>| matches!(&row.body, Body::LinkRequest { link, number: asked, .. } if link == kind && asked == number);
                if let Some(ix) = self.rows.iter().rposition(asked) {
                    self.change(ix, |body| {
                        if let Body::LinkRequest { answer, .. } = body {
                            *answer = Some(*linked)
                        }
                    });
                }
            }
            Event::Commands { commands, transcript } => (self.commands, self.transcript) = (commands.clone(), transcript.clone()),
            Event::Link { up } => self.offline = !up,
            Event::Limits { .. } => self.limits_revision += 1,
            Event::Decided => {
                if let Some(ix) = self.rows.iter().rposition(|row| matches!(row.body, Body::Gate { decided: false, .. })) {
                    self.change(ix, |body| {
                        if let Body::Gate { decided, .. } = body {
                            *decided = true
                        }
                    });
                }
            }
            // One-shot actions never run from a transcript, and the rest draws nothing.
            Event::Push { .. }
            | Event::MoveProposal { .. }
            | Event::OpenPage { .. }
            | Event::PluginStatus { .. }
            | Event::Title { .. }
            | Event::Wrote { .. }
            | Event::AppContext { .. }
            | Event::WorkspaceChanged { .. }
            | Event::TransferChanged { .. } => {}
        }
    }

    fn configure(&mut self, options: &[ConfigOption]) {
        for text in config_changes(&self.config, options) {
            self.push(Body::Divider(text));
        }
        self.config = options.to_vec();
    }

    /// ACP agents may put the parent on the request, or only on the matching tool step. Tool ids can be reused on the next
    /// turn. Do not attribute by title or by proximity.
    fn asking_subagent(&self, tool: &Value) -> Option<String> {
        let start = self.rows[self.open_footer()?].footer()?.start;
        let owner = tool["_meta"]["claudeCode"]["parentToolUseId"].as_str().filter(|id| !id.is_empty());
        let step = tool["toolCallId"].as_str().filter(|id| !id.is_empty());
        self.rows.iter().skip(start).rev().find_map(|row| match &row.body {
            Body::Subagent { call, steps } => {
                let asks = match owner {
                    Some(owner) => call.id == owner,
                    None => step.is_some_and(|step| steps.iter().any(|call| call.id == step)),
                };
                asks.then(|| if call.title.is_empty() { call.id.clone() } else { call.title.clone() })
            }
            _ => None,
        })
    }

    /// The last permission request or question the agent has no answer to.
    pub fn open_request(&self) -> Option<&Rc<Row>> {
        open_request(&self.rows)
    }
}

pub fn open_request(rows: &[Rc<Row>]) -> Option<&Rc<Row>> {
    let start = rows.iter().rfind(|row| row.open_footer().is_some())?.footer()?.start;
    rows.iter().skip(start).rfind(|row| match &row.body {
        Body::Permission(permission) => permission.answer.is_none(),
        Body::Question(question) => question.answer.is_none(),
        _ => false,
    })
}

/// The calls of a row, a subagent's own before its steps.
pub fn calls_of(row: &Row) -> impl DoubleEndedIterator<Item = &Rc<Call>> {
    let (first, rest): (Option<&Rc<Call>>, &[Rc<Call>]) = match &row.body {
        Body::Tools { calls, .. } => (None, calls),
        Body::Subagent { call, steps } => (Some(call), steps),
        Body::Sent { call, .. } => (Some(call), &[]),
        _ => (None, &[]),
    };
    first.into_iter().chain(rest)
}

/// `title` begins with `word` alone.
pub fn starts_word(title: &str, word: &str) -> bool {
    title.strip_prefix(word).is_some_and(|rest| rest.chars().next().is_none_or(char::is_whitespace))
}

/// One case-insensitive match of the text find searches: its row and which match in that row it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub row: usize,
    pub nth: usize,
}

/// Each match of `query` in `rows`, from the top.
pub fn find_matches(rows: &[Rc<Row>], query: &str) -> Vec<Match> {
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    rows.iter().enumerate().flat_map(|(row, body)| (0..row_text(body).to_lowercase().matches(&needle).count()).map(move |nth| Match { row, nth })).collect()
}

/// The text of a row that find searches. shortcut: a reply's markdown source, not its rendered text, so a query across
/// `**` or a link's URL counts a match the page cannot paint; search the drawn text once rows render off screen.
pub fn row_text(row: &Row) -> String {
    let titles = |calls: &mut dyn Iterator<Item = &Rc<Call>>| calls.map(|call| call.title.as_str()).collect::<Vec<_>>().join("\n");
    match &row.body {
        Body::User { text, .. }
        | Body::Text(text)
        | Body::Sent { text, .. }
        | Body::Thought(text)
        | Body::Divider(text)
        | Body::Note(text)
        | Body::Banner { text, .. }
        | Body::Trigger { text, .. }
        | Body::Report { text, .. }
        | Body::Gate { text, .. } => text.clone(),
        Body::Tools { .. } | Body::Subagent { .. } => titles(&mut calls_of(row)),
        Body::Plan(entries) => entries.iter().map(|entry| entry.content.as_str()).collect::<Vec<_>>().join("\n"),
        Body::Permission(permission) => permission.title.clone(),
        Body::Image { .. } | Body::LinkRequest { .. } | Body::Question(_) | Body::Html { .. } | Body::Footer(_) => String::new(),
    }
}

/// A call of the `send_to_user` tool, as an MCP tool's title names it: `send_to_user`, `mcp__server__send_to_user` or
/// `server.send_to_user`. T3 Code's `sentMessageFromToolItem`.
pub fn is_send_to_user(title: &str) -> bool {
    title.trim().strip_suffix("send_to_user").is_some_and(|before| before.chars().next_back().is_none_or(|char| !char.is_ascii_alphanumeric()))
}

/// The Markdown a `send_to_user` call carries in its `message`, once its input has come.
fn sent_text(input: &Value) -> Option<&str> {
    input["message"].as_str()
}

/// Where a new row goes: last, or before the footer of the turn still running.
fn tail_of(rows: &[Rc<Row>]) -> usize {
    rows.len() - usize::from(rows.last().is_some_and(|row| row.open_footer().is_some()))
}

/// The one field of a question that is a single choice, with its values and titles; None for any other form.
pub fn single_choice(schema: &Value) -> Option<(String, Vec<(String, String)>)> {
    let fields = schema["properties"].as_object()?;
    let (name, field) = fields.iter().next().filter(|_| fields.len() == 1)?;
    let choices: Vec<(String, String)> = if let Some(choices) = field["oneOf"].as_array() {
        choices.iter().filter_map(|choice| Some((choice["const"].as_str()?, choice["title"].as_str()))).map(|(value, title)| (value.into(), title.unwrap_or(value).into())).collect()
    } else {
        field["enum"].as_array()?.iter().filter_map(Value::as_str).map(|value| (value.into(), value.into())).collect()
    };
    (!choices.is_empty()).then(|| (name.clone(), choices))
}

/// A divider's text for each mode or model that changed between two lists of pickers.
pub fn config_changes(before: &[ConfigOption], after: &[ConfigOption]) -> Vec<String> {
    let changed = |option: &&ConfigOption| (option.category == "mode" || option.category == "model") && before.iter().any(|old| old.id == option.id && old.current != option.current);
    let name = |option: &ConfigOption| option.choices.iter().find(|choice| choice.value == option.current).map_or(option.current.clone(), |choice| choice.name.clone());
    after.iter().filter(changed).map(|option| format!("{}: {}", option.name, name(option))).collect()
}

pub fn is_rate_limit(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["rate limit", "rate_limit", "usage limit", "429", "too many requests", "quota"].iter().any(|needle| lower.contains(needle))
}

/// The picked option's name, which Codex's ids such as `acceptForSession` need; its id when the agent named none.
pub fn answer_label(answer: &Value, options: &[PermissionOption]) -> String {
    let outcome = &answer["outcome"];
    if let Some(picked) = outcome["optionId"].as_str() {
        let offered = options.iter().find(|option| option.id == picked).filter(|option| !option.name.is_empty());
        return offered.map_or_else(|| picked.replace('_', " "), |option| option.name.clone());
    }
    if outcome["outcome"] == "cancelled" || answer["action"] == "cancel" {
        return "cancelled".into();
    }
    if answer["action"] == "decline" {
        return "declined".into();
    }
    let choice = answer["content"].as_object().and_then(|content| content.values().next()?.as_str());
    choice.map_or_else(|| "answered".into(), |choice| format!("answered: {choice}"))
}

const COMMENTS_INTRO: &str = "Review comments on your changes. Address each one:\n";

/// The anchor and text of each comment in a prompt sent from diff comments; None for any other prompt.
pub fn prompt_comments(prompt: &str) -> Option<Vec<(String, String)>> {
    let list = prompt.strip_prefix(COMMENTS_INTRO)?;
    list.split("\n- ").skip(1).map(|item| item.split_once(": ").map(|(anchor, text)| (anchor.to_string(), text.replace("\n  ", "\n")))).collect()
}

/// A chip under a sent prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mention {
    File(String),
    Skill(String),
    Session(String),
}

/// Sent prompts use the same token boundaries and code exclusions as drafts.
pub fn mentions(text: &str) -> Vec<Mention> {
    let mut found = Vec::new();
    for range in mention_ranges(text) {
        let mention = match range.kind {
            MentionKind::File if range.value.contains(['/', '.']) => Mention::File(range.value),
            MentionKind::File | MentionKind::PullRequest => continue,
            MentionKind::Skill => Mention::Skill(range.value),
            MentionKind::Thread => Mention::Session(range.value),
        };
        if !found.contains(&mention) {
            found.push(mention);
        }
    }
    found
}

const DIFF_CONTEXT: usize = 2;
const DIFF_LINES: usize = 200;

/// A line of a small diff, marked ' ', '-' or '+'.
pub type DiffLine = (char, String);

/// The lines between the common start and end of `old` and `next`, with two unchanged lines around them. One changed
/// region covers every edit, so two far apart show the lines between too.
pub fn diff_lines(old: &str, next: &str) -> Vec<DiffLine> {
    let (a, b): (Vec<&str>, Vec<&str>) = (lines(old), lines(next));
    if a == b {
        return Vec::new();
    }
    let prefix = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a_end, b_end) = (a.len() - suffix, b.len() - suffix);
    let marked = |mark: char, lines: &[&str]| lines.iter().map(|line| (mark, line.to_string())).collect::<Vec<_>>();
    let mut result = marked(' ', &a[prefix.saturating_sub(DIFF_CONTEXT)..prefix]);
    result.extend(marked('-', &a[prefix..a_end]));
    result.extend(marked('+', &b[prefix..b_end]));
    result.extend(marked(' ', &a[a_end..a_end + suffix.min(DIFF_CONTEXT)]));
    result.truncate(DIFF_LINES);
    result
}

/// The diff Agent's CLI answers an edit with, ahead of its notes: rows of a mark, the line's anchor and "│", and " ..."
/// where unchanged lines are left out. Empty for any other text.
pub fn output_diff(output: &str) -> Vec<DiffLine> {
    let read = |row: &str| {
        let mark = row.chars().next().filter(|mark| "-+ ".contains(*mark))?;
        let rest = &row[1..];
        if rest == "..." {
            return Some((mark, rest.to_string()));
        }
        let anchored = rest.get(..4).is_some_and(|anchor| anchor.bytes().all(|byte| byte.is_ascii_alphabetic()));
        rest.get(4..).filter(|_| anchored)?.strip_prefix('│').map(|line| (mark, line.to_string()))
    };
    let rows: Option<Vec<DiffLine>> = lines(output.split("\n\n").next().unwrap_or_default()).into_iter().map(read).collect();
    rows.filter(|rows| rows.iter().any(|(mark, _)| *mark != ' ')).unwrap_or_default()
}

/// As `str::lines`, but a line keeps a carriage return in its middle.
fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

#[cfg(test)]
#[path = "rows_tests.rs"]
pub mod tests;
