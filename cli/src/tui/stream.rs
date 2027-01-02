//! The session's events for windows (ADR 0006): each agent event as the ACP update `agent acp` sends for it, one
//! `{"seq": n, ..}` line each. `seq` counts from 0 for this process, and the lines stay in memory, so a window that
//! reconnects gets every line it missed, once.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::controls::{Limit, Request};
use super::server::Watcher;
use crate::acp::Turn;
use crate::agent::Event;
use crate::agent::lineage::Lineage;
use crate::agent::subagent::Run;
use crate::agent::workflow::Workflow;
use crate::tools::todo::Todos;

fn send_update(watcher: &Watcher, update: &Value, revision: Option<String>, thread_limit: Option<Limit>) {
    let mut line = json!({"update": update});
    if let Some(options) = line["update"].get_mut("configOptions").and_then(Value::as_array_mut)
        && let Some(mode) = options.iter_mut().find(|option| option["id"] == "mode")
    {
        if let Some(limit) = watcher.limit.into_iter().chain(thread_limit).min()
            && let Some(choices) = mode["options"].as_array_mut()
        {
            choices.retain(|choice| choice["value"].as_str().is_some_and(|id| limit.allows(id)));
        }
        if let Some(revision) = revision {
            mode["modeRevision"] = json!(revision);
        }
    }
    watcher.send(&line.to_string());
}

const CHUNK: &str = r#","update":{"content":{"text":""#;

struct Chunk<'a> {
    /// Still escaped as JSON, so texts join without parsing.
    text: &'a str,
    /// The rest of the line, which names the kind.
    kind: &'a str,
}

/// A recorded line that is only a piece of the agent's text or thoughts. One with another ACP field is None: keys are
/// sorted, and no such field falls between `text` and `type`.
fn chunk(line: &str) -> Option<Chunk<'_>> {
    let text = line.strip_prefix(r#"{"seq":"#)?.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(CHUNK)?;
    [r#"","type":"text"},"sessionUpdate":"agent_message_chunk"}}"#, r#"","type":"text"},"sessionUpdate":"agent_thought_chunk"}}"#]
        .into_iter()
        .find_map(|kind| Some(Chunk { text: text.strip_suffix(kind)?, kind }))
}

pub struct Stream {
    turn: Turn,
    lineage: Lineage,
    /// The last provider count, or the agent's estimate when loaded from disk. A catalog
    /// refresh can change the context window or the session price without another turn.
    usage: Option<(u64, u64, Option<f64>)>,
    /// `Usage::rate_limit` of the account in use, null when it has none. Sent with the context use.
    limits: Value,
    todos: Arc<Mutex<Todos>>,
    session: String,
    private: bool,
    pub handoff: Value,
    /// Set once for a managed process. Unlike a transfer limit, /move normal cannot remove it.
    pub(super) launch_limit: Option<Limit>,
    /// Opaque identifier of this particular incarnation of a workspace. It
    /// conveys no permission. A matching local owner decision is also required.
    pub workspace_scope: Option<String>,
    /// Every line since the last reset; `first` is the seq of `lines[0]`.
    lines: Vec<String>,
    first: u64,
    /// The seq after the lines that the last reset read from the history.
    replayed: u64,
    /// The hash of the journal that history came from, when it is all of the journal.
    pub journal: String,
    watchers: Vec<Watcher>,
    typing_window: Option<u64>,
    /// The window can review the scope during a turn, but may confirm only after it succeeds.
    proposal: Option<u64>,
    /// The last turn ended with background work, and no line has said since that it stopped.
    pub(super) background: bool,
    /// The ids of the background shells the lines last said run.
    shells: Vec<String>,
    /// Picker state is transient. A reconnect receives the current snapshot, never a history of past options.
    controls: [Value; 2],
    /// Last live snapshot for changed-value detection only. Never sequenced.
    plugin_status: Option<String>,
    last_mode_epoch: u64,
    /// The permission or question waiting for an answer, by the id its request line carries.
    pub waiting: Option<String>,
    /// Only the open question offers uploads. Clients without the capability
    /// receive the original request, live and when catching up by sequence.
    question_form: Option<(usize, String)>,
}

impl Stream {
    pub fn new(todos: Arc<Mutex<Todos>>) -> Stream {
        Stream {
            turn: Turn::default(),
            lineage: Lineage::default(),
            usage: None,
            limits: Value::Null,
            todos,
            session: String::new(),
            private: false,
            handoff: Value::Null,
            launch_limit: None,
            workspace_scope: None,
            lines: Vec::new(),
            first: 0,
            replayed: 0,
            journal: String::new(),
            watchers: Vec::new(),
            proposal: None,
            typing_window: None,
            background: false,
            shells: Vec::new(),
            controls: Default::default(),
            plugin_status: None,
            last_mode_epoch: 0,
            waiting: None,
            question_form: None,
        }
    }

    pub fn watching(&self) -> bool {
        !self.watchers.is_empty()
    }

    pub fn controlling(&self) -> bool {
        self.watchers.iter().any(|watcher| watcher.controls)
    }

    pub fn accepts_panels(&self, client: u64) -> bool {
        self.watchers.iter().any(|watcher| watcher.panels && watcher.id == client)
    }

    pub fn plugin_status(&mut self, joining: Option<u64>, current: impl FnOnce() -> Vec<Value>) {
        if self.private || self.handoff.get("maxMode").is_some() || self.read_only().is_some() || !self.watchers.iter().any(|w| w.plugin_status) {
            self.plugin_status = None;
            return;
        }
        let line = json!({"plugin_status":current()}).to_string();
        let changed = self.plugin_status.as_deref() != Some(&line);
        for watcher in self.watchers.iter().filter(|w| w.plugin_status && (changed || Some(w.id) == joining)) {
            watcher.send(&line);
        }
        self.plugin_status = Some(line);
    }

    pub fn accepts_documents(&self, client: u64) -> bool {
        self.watchers.iter().any(|watcher| watcher.documents && watcher.id == client)
    }

    /// Checked on the app loop, together with the terminal count, immediately before stopping.
    pub fn can_stop_alone(&self, client: u64) -> bool {
        matches!(self.watchers.as_slice(), [w] if w.id == client && w.controls && w.limit.is_none()) && self.thread_limit().is_none() && self.read_only().is_none()
    }

    pub fn watcher(&self, client: u64) -> Option<&Watcher> {
        self.watchers.iter().find(|watcher| watcher.id == client)
    }

    /// A plugin panel is ephemeral. Only the generic terminal notice has no recipient.
    pub fn plugin_panel(&self, request: Option<Request>, panel: Value) {
        if let Some(request) = request {
            let Some(watcher) = self.watcher(request.client).filter(|watcher| watcher.panels) else { return };
            let line = if watcher.panel_request_ids { json!({"plugin_panel":panel,"panel_request":request.id}) } else { json!({"plugin_panel":panel}) };
            watcher.send(&line.to_string());
            return;
        }
        let line = json!({"plugin_panel":panel}).to_string();
        for watcher in self.watchers.iter().filter(|watcher| watcher.panels) {
            watcher.send(&line);
        }
    }

    pub fn mode_limit(&self, client: u64) -> Option<Limit> {
        self.watcher(client).and_then(|watcher| watcher.limit).into_iter().chain(self.permission_limit()).min()
    }

    pub fn permission_limit(&self) -> Option<Limit> {
        self.launch_limit.into_iter().chain(self.thread_limit()).min()
    }

    pub fn thread_limit(&self) -> Option<Limit> {
        self.handoff["maxMode"].as_str().and_then(Limit::parse)
    }

    pub fn read_only(&self) -> Option<String> {
        if let Some(host) = self.handoff["movePending"].as_str() {
            return Some(format!("Transfer pending on {host}. Use /move {host} in the window to check the receipt."));
        }
        let target = &self.handoff["moved"];
        let (host, id) = (target["host"].as_str()?, target["session"].as_str()?);
        Some(format!("This copy is read-only. Continue on {host} with agent --on {host} --resume {id}."))
    }

    pub fn transfer_changed(&mut self, state: Value) {
        if self.handoff == state {
            return;
        }
        self.handoff = state;
        self.plugin_status = None;
        self.workspace_scope = None;
        self.controls = Default::default();
        for watcher in &self.watchers {
            if watcher.thread_handoff {
                self.send_session(watcher, false);
            }
        }
    }

    pub fn mode_revision(&self, client: u64, epoch: u64) -> Option<String> {
        self.watchers.iter().find(|watcher| watcher.id == client).and_then(|watcher| watcher.mode_revision(epoch))
    }

    /// Progress belongs to the current operation only. Send no arguments or replay entry.
    pub fn status(&self, title: &'static str) {
        let line = json!({"update":{"sessionUpdate":"notice","severity":"info","title":title}}).to_string();
        for watcher in self.watchers.iter().filter(|watcher| watcher.controls) {
            watcher.send(&line);
        }
    }

    /// Only a new client needs both updates. Other windows receive just what changed.
    pub fn controls(&mut self, joining: Option<u64>, updates: [Value; 2], epoch: u64) {
        let thread_limit = self.permission_limit();
        for (previous, update) in self.controls.iter_mut().zip(updates) {
            for watcher in self.watchers.iter().filter(|watcher| watcher.controls) {
                let revision = update.get("configOptions").and_then(|_| watcher.mode_revision(epoch));
                if Some(watcher.id) == joining || update != *previous || revision.is_some() && self.last_mode_epoch != epoch {
                    send_update(watcher, &update, revision, thread_limit);
                }
            }
            *previous = update;
        }
        self.last_mode_epoch = epoch;
    }

    /// A command can include private data. Never replay a reply or deliver it to another client.
    pub fn respond(&self, request: Request, result: Result<Value, String>) {
        if let Some(watcher) = self.watchers.iter().find(|watcher| watcher.controls && watcher.id == request.client) {
            let reply = match result {
                Ok(result) => json!({"id": request.id, "result": result}),
                Err(error) => json!({"id": request.id, "error": error}),
            };
            watcher.send(&json!({"control": reply}).to_string());
        }
    }

    /// Starts over from a saved history (start, /resume, a rewind, /clear): each watcher draws the replay in place of
    /// what it showed. A user's text starts a turn, which ends at the next one.
    pub fn reset(&mut self, session: &str, private: bool, messages: &[Value], cwd: PathBuf, context_tokens: u64) {
        if self.session != session || self.turn.cwd() != cwd || self.private != private {
            self.workspace_scope = None;
        }
        self.first += self.lines.len() as u64;
        self.lines.clear();
        self.journal.clear();
        self.session = session.to_string();
        self.private = private;
        self.plugin_status = None;
        self.waiting = None;
        self.question_form = None;
        self.turn = Turn::replaying(cwd, self.todos.clone(), 0);
        self.lineage = Lineage::default();
        self.limits = Value::Null;
        self.usage = (!messages.is_empty() && context_tokens > 0).then_some((context_tokens, 0, None));
        let mut open = false;
        for message in messages {
            let content = message["content"].as_array();
            let steering = message["steered"].as_array();
            let prompt = message["role"] == "user" && steering.is_none() && !content.into_iter().flatten().any(|block| block["type"] == "tool_result");
            if prompt && open {
                self.record(json!({"turn": "end", "stopReason": "end_turn"}));
            }
            for update in self.turn.message_updates(message) {
                // A tool response can carry text too. A user chunk here would be attached to the *next* prompt.
                if !prompt && update["sessionUpdate"] == "user_message_chunk" {
                    continue;
                }
                self.record(json!({"update": update}));
            }
            for text in steering.into_iter().flatten().filter_map(Value::as_str) {
                self.record(json!({"steered":text}));
            }
            if prompt {
                let mut start = json!({"turn": "start"});
                if let Some(attachments) = message["attachments"].as_array().filter(|names| !names.is_empty()) {
                    start["attachments"] = json!(attachments);
                }
                self.record(start);
                open = true;
            }
        }
        if open {
            self.record(json!({"turn": "end", "stopReason": "end_turn"}));
        }
        self.replayed = self.first + self.lines.len() as u64;
        // The replacement session may have a different mode. Invalidate both snapshots so the
        // next refresh publishes current values after live, even when one happens to match.
        self.controls = Default::default();
        for watcher in &self.watchers {
            self.replay_to(watcher);
        }
        let shells = std::mem::take(&mut self.shells);
        self.shells_changed(shells);
    }

    /// A window that names this process and a seq of the lines since the last reset gets the lines after it, and one that
    /// names the journal this process started from gets the lines since the start. Any other gets the replay, so one
    /// that missed a reset draws it.
    pub fn watch(&mut self, watcher: Watcher, resume: Option<(u64, u64)>) {
        let next = self.first + self.lines.len() as u64;
        match resume {
            Some((server, seq)) if server == u64::from(std::process::id()) && (self.first..next).contains(&seq) => {
                self.send_session(&watcher, false);
                self.send_from(&watcher, (seq + 1 - self.first) as usize);
                watcher.send(&json!({"live": true}).to_string());
            }
            _ if !self.journal.is_empty() && watcher.journal == self.journal => {
                self.send_session(&watcher, false);
                watcher.send(&json!({"seq": self.replayed.checked_sub(1)}).to_string());
                self.send_from(&watcher, (self.replayed - self.first) as usize);
                watcher.send(&json!({"live": true}).to_string());
            }
            _ => self.replay_to(&watcher),
        }
        self.watchers.push(watcher);
    }

    pub fn last_seq(&self) -> Option<u64> {
        (self.first + self.lines.len() as u64).checked_sub(1)
    }

    pub fn unwatch(&mut self, id: u64) {
        self.watchers.retain(|watcher| watcher.id != id);
        if !self.watchers.iter().any(|w| w.plugin_status) {
            self.plugin_status = None;
        }
    }

    /// A fast local exec can otherwise close the socket before its writer sends the command reply.
    /// A stalled client cannot delay the restart for longer than the shared deadline.
    pub fn reloading(&mut self) {
        use std::time::{Duration, Instant};
        let writers: Vec<_> = self.watchers.drain(..).map(Watcher::reloading).collect();
        let started = Instant::now();
        for writer in writers {
            let _ = writer.recv_timeout(Duration::from_millis(500).saturating_sub(started.elapsed()));
        }
    }

    /// /clone and /worktree retain the conversation and live cursor under a new session id.
    pub fn fork(&mut self, id: &str) {
        self.workspace_scope = None;
        id.clone_into(&mut self.session);
        for watcher in &self.watchers {
            self.send_session(watcher, false);
        }
    }

    /// Keep a sequenced snapshot for a new subscriber, including an events-only terminal companion.
    /// A replay never fabricates a model request or rewrites already assigned sequence numbers.
    pub fn refresh_usage(&mut self, current: impl FnOnce() -> (u64, Option<f64>, Value)) {
        let Some((used, previous, old_cost)) = self.usage else { return };
        let (size, cost, limits) = current();
        if size > 0 && (size != previous || cost != old_cost || limits != self.limits) {
            self.usage = Some((used, size, cost));
            let mut update = crate::acp::usage_update(used, size, cost);
            if limits != self.limits {
                // An account without windows, as after a move to an API key, clears what the last one showed.
                update["_meta"] = json!({"_claude/rateLimit": if limits.is_null() { json!({"status": "allowed", "unifiedWindows": {}}) } else { limits.clone() }});
                self.limits = limits;
            }
            self.push(json!({"update": update}));
        }
    }

    pub fn event(&mut self, event: &Event, usage: Option<(u64, Option<f64>)>) {
        match event {
            Event::SubagentDone(run) => {
                let status = run.status();
                let elapsed = super::view::duration(run.elapsed());
                let (calls, tokens) = {
                    let state = run.state.lock().unwrap();
                    (state.tool_calls, state.usage)
                };
                let stats = super::transcript::subagent_stats(calls, &elapsed, tokens);
                let title = format!("{} {} · {status}{stats}", run.id, run.label);
                self.push(json!({"update": {"sessionUpdate": "notice", "severity": "info", "title": title}}));
            }
            Event::Compacted { summary } => {
                for update in self.turn.session_updates(event) {
                    self.push(json!({"update": update}));
                }
                if !summary.is_empty() {
                    self.push(json!({"update": {"sessionUpdate": "notice", "severity": "info", "title": summary}}));
                }
                // Match the terminal until the next request measures the compacted context.
                if let Some((window, cost)) = usage {
                    self.usage = Some((0, window, cost));
                    self.push(json!({"update": crate::acp::usage_update(0, window, cost)}));
                }
            }
            Event::FollowUp { source, text } => {
                let (source, text) = match super::peer_notice(text).filter(|_| source.starts_with("peer:")) {
                    Some(super::Item::Peer { source, text } | super::Item::System { source, text, .. }) => (source, text),
                    _ => (source.clone(), text.clone()),
                };
                self.push(json!({"update":{"sessionUpdate":"notice","severity":"info","title":text,"_meta":{"agent":{"followUp":source}}}}));
            }
            Event::Steered(text) => self.push(json!({"steered":text})),
            Event::Permission { call, request, .. } => {
                let tool_call = self.turn.permission_tool_call(call.as_deref(), request);
                let id = self.request_id("permission");
                let mut params = crate::acp::permission_params(&self.session, &tool_call);
                let options = params["options"].as_array_mut().expect("permission_params lists the options");
                options.push(json!({"optionId": crate::acp::REJECT_WITH_NOTE, "name": "Reject with a note", "kind": "reject_once"}));
                self.push(json!({"request": {"id": id, "method": "session/request_permission", "params": params}}));
            }
            Event::Ask { questions, files, .. } => {
                let message = questions.iter().map(|question| question.question.as_str()).collect::<Vec<_>>().join("\n");
                let id = self.request_id("question");
                let params = json!({"sessionId": self.session, "mode": "form", "message": message, "requestedSchema": crate::acp::question_form(questions)});
                let mut form = json!({"request": {"id": id, "method": "elicitation/create", "params": params}});
                if let Some(target) = files {
                    let index = self.lines.len();
                    self.record(form.clone());
                    form["seq"] = json!(self.first + index as u64);
                    form["request"]["params"]["requestedSchema"]["_meta"]["agent"]["questionAttachments"] = json!({"private":target.journal.is_none(),"maxTotalBytes":target.limit()});
                    self.question_form = Some((index, form.to_string()));
                    for watcher in &self.watchers {
                        self.send_from(watcher, index);
                    }
                } else {
                    self.push(form);
                }
            }
            event => {
                for mut update in self.turn.session_updates(event) {
                    // The TUI's model catalog may have loaded or the model may have changed since replay.
                    if let (Event::TurnEnd { context_tokens, .. }, Some((window, cost))) = (event, usage)
                        && update["sessionUpdate"] == "usage_update"
                    {
                        self.usage = Some((*context_tokens, window, cost));
                        update = crate::acp::usage_update(*context_tokens, window, cost);
                    }
                    self.push(json!({"update": update}));
                }
            }
        }
    }

    /// The waiting request got its answer, from any client: every window closes it.
    pub fn resolve(&mut self) {
        if let Some(id) = self.waiting.take() {
            self.question_form = None;
            self.push(json!({"resolved": id}));
        }
    }

    /// Opening a page is a one-shot action for the typing window, never a replay
    /// or a broadcast to other terminals when that window has disconnected.
    pub fn open_page(&self, url: &str) -> bool {
        let Some(id) = self.typing_window else { return false };
        if let Some(window) = self.watcher(id).filter(|window| window.controls) {
            window.send(&json!({"open":url}).to_string());
        }
        true
    }

    /// Deliver only once. A model notification should never appear after a reconnect.
    pub fn notify_window(&self, body: &str) {
        if let Some(window) = self.typing_window.and_then(|id| self.watcher(id)).filter(|window| window.controls && window.limit.is_none() && !self.private) {
            window.send(&json!({"push":super::notify::printable(body)}).to_string());
        }
    }

    pub fn offer_move(&mut self) {
        let Some(client) = self.typing_window else { return };
        if self.private || self.proposal.is_some() || self.thread_limit().is_some() {
            return;
        }
        if let Some(window) = self.watcher(client).filter(|w| w.controls && w.thread_handoff && w.limit.is_none()) {
            window.send(r#"{"moveProposal":"offer"}"#);
            self.proposal = Some(client);
        }
    }

    pub fn can_review_move(&self, client: u64) -> bool {
        self.proposal == Some(client)
    }

    pub fn finish_proposal(&mut self, ready: bool) {
        if let Some(client) = self.proposal.take()
            && let Some(window) = self.watcher(client)
        {
            window.send(&json!({"moveProposal":if ready {"ready"}else{"cancel"}}).to_string());
        }
    }

    /// A prompt starts a turn; `by` is the window that sent it, so that window does not show it twice.
    pub fn turn_start(&mut self, prompt: Option<&str>, by: Option<u64>, attachments: &[String]) {
        self.typing_window = by;
        if let Some(text) = prompt {
            self.push(json!({"update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}}}));
        }
        let mut start = json!({"turn": "start", "by": by});
        if !attachments.is_empty() {
            start["attachments"] = json!(attachments);
        }
        self.push(start);
    }

    /// The prompt a turn already under way sends in its new session. Every window shows it, the one that started the
    /// turn too, and that one stays the turn's window.
    pub fn fresh_prompt(&mut self, prompt: &str) {
        let window = self.typing_window;
        self.turn_start(Some(prompt), None, &[]);
        self.typing_window = window;
    }

    pub fn turn_end(&mut self, cancelled: bool, error: Option<&str>, background: bool, stats: Option<(crate::api::Usage, std::time::Duration, std::time::Duration)>) {
        self.typing_window = None;
        let stop_reason = self.turn.stop_reason(cancelled);
        let mut line = json!({"turn": "end", "stopReason": stop_reason, "error": error});
        if let Some((usage, took, session)) = stats {
            let total = usage.input + usage.output + usage.cache_read + usage.cache_write;
            line["tokens"] = json!({"input": usage.input, "output": usage.output, "cached": usage.cache_read, "total": total});
            line["elapsedMs"] = json!(took.as_millis());
            line["sessionMs"] = json!(session.as_millis());
        }
        self.background = background;
        if background {
            line["background"] = json!(true);
        }
        self.push(line);
    }

    /// The agents of the calls the lines show, whatever turn or background run they are in.
    pub fn agents_changed(&mut self, runs: &[Arc<Run>], workflows: &[Arc<Workflow>]) {
        for update in self.lineage.changes(runs, workflows, |call| self.turn.shows(call)) {
            self.push(json!({"update": update}));
        }
    }

    /// The background shells that run, by the ids their tool results gave. A window waits for those the agent names.
    pub fn shells_changed(&mut self, running: Vec<String>) {
        if running != self.shells {
            self.push(json!({"shells": running}));
            self.shells = running;
        }
    }

    /// The last job may have been stopped without starting another turn.
    pub fn background_finished(&mut self) {
        self.background = false;
        self.push(json!({"background": false}));
    }

    pub fn todos_changed(&mut self, todos: &Todos) {
        self.push(json!({"update": crate::acp::plan(todos)}));
    }

    /// Unique in this process: the seq its request line gets.
    fn request_id(&mut self, kind: &str) -> String {
        let id = format!("{kind}-{}", self.first + self.lines.len() as u64);
        self.waiting = Some(id.clone());
        id
    }

    fn send_session(&self, watcher: &Watcher, replay: bool) {
        let mut line = json!({"session":self.session,"replay":replay});
        if watcher.workspace_write
            && watcher.limit.is_none()
            && let Some(scope) = self.workspace_scope.as_ref()
        {
            line["workspaceScope"] = json!(scope);
        }
        if watcher.thread_handoff {
            if let Some(target) = self.handoff.get("moved") {
                line["moved"] = target.clone();
            }
            // Only a moved thread's limit can be lifted in the window. The one a session was started with shows in the modes it offers.
            if let Some(limit) = self.thread_limit() {
                line["maxMode"] = json!(limit.label());
            }
            if let Some(host) = self.handoff.get("movePending") {
                line["movePending"] = host.clone();
            }
        }
        if self.private {
            line["private"] = json!(true);
        }
        if (watcher.workspace_paths || watcher.workspace_files)
            && let Some(cwd) = self.turn.cwd().to_str()
        {
            line["cwd"] = json!(cwd);
        }
        watcher.send(&line.to_string());
    }

    fn replay_to(&self, watcher: &Watcher) {
        self.send_session(watcher, true);
        self.send_from(watcher, 0);
        watcher.send(&json!({"live": true}).to_string());
    }

    fn send_from(&self, watcher: &Watcher, first: usize) {
        let form = self.question_form.as_ref().filter(|_| watcher.question_attachments);
        let mut next = first;
        for run in self.lines[first..].chunk_by(|a, b| chunk(a).zip(chunk(b)).is_some_and(|(a, b)| a.kind == b.kind)) {
            next += run.len();
            match chunk(&run[0]).filter(|_| run.len() > 1) {
                Some(Chunk { kind, .. }) => {
                    let text: String = run.iter().filter_map(|line| chunk(line)).map(|chunk| chunk.text).collect();
                    watcher.send(&format!("{{\"seq\":{}{CHUNK}{text}{kind}", self.first + next as u64 - 1));
                }
                None => watcher.send(form.filter(|(at, _)| at + 1 == next).map_or(&run[0], |(_, enhanced)| enhanced)),
            }
        }
    }

    fn push(&mut self, value: Value) {
        let line = self.record(value);
        for watcher in &self.watchers {
            watcher.send(&line);
        }
    }

    fn record(&mut self, mut value: Value) -> String {
        value["seq"] = json!(self.first + self.lines.len() as u64);
        let line = value.to_string();
        self.lines.push(line.clone());
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn received(lines: &Receiver<String>) -> Vec<Value> {
        lines.try_iter().map(|line| serde_json::from_str(&line).unwrap()).collect()
    }

    fn stream_with_history() -> Stream {
        let mut stream = Stream::new(Arc::default());
        let messages = [json!({"role": "user", "content": "hi"}), json!({"role": "assistant", "content": [{"type": "text", "text": "hello"}]})];
        stream.reset("s1", false, &messages, PathBuf::from("/tmp"), 0);
        stream
    }

    #[test]
    fn a_window_that_has_the_journal_gets_only_what_came_after_it() {
        let mut stream = stream_with_history();
        stream.journal = "same".into();
        let watch = |stream: &mut Stream, journal: &str| {
            let (mut watcher, lines) = Watcher::fake(1);
            watcher.journal = journal.into();
            stream.watch(watcher, None);
            stream.unwatch(1);
            received(&lines)
        };
        let whole = watch(&mut stream, "");
        let last = whole[whole.len() - 2]["seq"].clone();
        let lines = watch(&mut stream, "same");
        assert_eq!((&lines[0]["replay"], &lines[1..]), (&json!(false), &[json!({"seq": last}), json!({"live": true})][..]));
        stream.turn_start(Some("now"), None, &[]);
        let lines = watch(&mut stream, "same");
        assert_eq!(lines[2]["seq"].as_u64(), last.as_u64().map(|seq| seq + 1), "the turn that began before the window came");
        assert!(lines.len() > 3);
        assert_eq!(watch(&mut stream, "changed")[0]["replay"], true);
        stream.reset("s1", false, &[], PathBuf::from("/tmp"), 0);
        assert_eq!(watch(&mut stream, "same")[0]["replay"], true, "a rewind");
    }

    #[test]
    fn pages_are_private_to_the_typing_window_and_never_replay() {
        let mut stream = stream_with_history();
        let (mut owner, lines) = Watcher::fake(1);
        owner.controls = true;
        stream.watch(owner, None);
        let (observer, others) = Watcher::fake(2);
        stream.watch(observer, None);
        stream.turn_start(Some("page"), Some(1), &[]);
        let url = "https://example.test";
        assert!(stream.open_page(url));
        assert_eq!(received(&lines).last().unwrap()["open"], url);
        assert!(received(&others).iter().all(|line| line.get("open").is_none()));
        stream.unwatch(1);
        assert!(stream.open_page(url));
        stream.turn_end(false, None, false, None);
        assert!(!stream.open_page(url));
        let (late, replay) = Watcher::fake(3);
        stream.watch(late, None);
        assert!(received(&replay).iter().all(|line| line.get("open").is_none()));
    }

    #[test]
    fn push_is_only_for_the_typing_window_and_never_part_of_replay() {
        let mut stream = stream_with_history();
        let (mut owner, lines) = Watcher::fake(1);
        owner.controls = true;
        stream.watch(owner, None);
        let (observer, others) = Watcher::fake(2);
        stream.watch(observer, None);
        stream.turn_start(Some("push"), Some(1), &[]);
        stream.fresh_prompt("push");
        stream.notify_window("Fruit ready");
        assert_eq!(received(&lines).last().unwrap()["push"], "Fruit ready");
        assert!(received(&others).iter().all(|line| line.get("push").is_none()));
        stream.turn_end(false, None, false, None);
        stream.notify_window("late");
        assert!(received(&lines).iter().all(|line| line.get("push").is_none()));
        let (late, replay) = Watcher::fake(3);
        stream.watch(late, None);
        assert!(received(&replay).iter().all(|line| line.get("push").is_none()));
    }

    #[test]
    fn windows_receive_live_progress_and_the_follow_up_sender() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        received(&lines);
        stream.event(&Event::ToolStart { id: "t".into(), name: "Video".into(), input: json!({}) }, None);
        stream.event(&Event::ToolProgress { id: "t".into(), text: "2:10".into() }, None);
        stream.event(&Event::FollowUp { source: "bt-1".into(), text: "finished".into() }, None);
        let updates = received(&lines);
        assert_eq!(updates[1]["update"]["status"], "in_progress");
        assert_eq!(updates[1]["update"]["content"][0]["content"]["text"], "2:10");
        assert_eq!(updates[2]["update"]["_meta"]["agent"]["followUp"], "bt-1");
    }

    #[test]
    fn a_window_hears_which_background_shells_run_when_that_changes_and_after_a_replay() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        received(&lines);
        let shells = |lines: &Receiver<String>| received(lines).iter().filter_map(|line| line.get("shells").cloned()).collect::<Vec<_>>();
        stream.shells_changed(vec!["bt-1".into()]);
        stream.shells_changed(vec!["bt-1".into()]);
        assert_eq!(shells(&lines), [json!(["bt-1"])]);
        let (late, replay) = Watcher::fake(2);
        stream.watch(late, None);
        assert_eq!(shells(&replay), [json!(["bt-1"])]);
        stream.reset("s2", false, &[], PathBuf::from("/tmp"), 0);
        assert_eq!(shells(&lines), [json!(["bt-1"])], "a new conversation keeps the shells");
        stream.shells_changed(Vec::new());
        assert_eq!(shells(&lines), [json!([])]);
    }

    #[test]
    fn stopping_requires_the_only_active_unrestricted_controller() {
        let mut stream = stream_with_history();
        assert!(!stream.can_stop_alone(1));
        let (mut owner, _lines) = Watcher::fake(1);
        owner.controls = true;
        stream.watch(owner, None);
        assert!(stream.can_stop_alone(1));
        assert!(!stream.can_stop_alone(2));
        let (observer, _receiver) = Watcher::fake(2);
        stream.watch(observer, None);
        assert!(!stream.can_stop_alone(1));
        stream.unwatch(1);
        assert!(!stream.can_stop_alone(2));
    }

    #[test]
    fn plugin_status_follows_the_current_session_and_transfer_limit_without_replay() {
        let mut stream = stream_with_history();
        let (mut owner, lines) = Watcher::fake(1);
        owner.controls = true;
        owner.plugin_status = true;
        owner.thread_handoff = true;
        stream.watch(owner, None);
        received(&lines);
        let current = || vec![json!({"plugin":"orchard","parts":[{"text":"5h","tone":"ok"}],"labels":[]})];
        stream.plugin_status(Some(1), current);
        assert_eq!(received(&lines), [json!({"plugin_status":current()})]);
        for limit in [json!({"maxMode":"ask"}), json!({"moved":{"host":"studio","session":"abc"}}), json!({"movePending":"studio"})] {
            stream.transfer_changed(limit);
            stream.plugin_status(None, || panic!("restricted threads do not fetch labels"));
            assert!(received(&lines).iter().all(|line| line.get("plugin_status").is_none()));
        }
        stream.transfer_changed(Value::Null);
        stream.plugin_status(None, current);
        assert_eq!(received(&lines).last(), Some(&json!({"plugin_status":current()})));
        stream.reset("private", true, &[], PathBuf::from("/tmp"), 0);
        stream.plugin_status(None, || panic!("private threads do not fetch labels"));
        assert!(received(&lines).iter().all(|line| line.get("plugin_status").is_none()));
        assert!(stream.plugin_status.is_none());
    }

    #[test]
    fn compaction_replays_the_summary_and_resets_the_meter_without_losing_cost() {
        let mut stream = stream_with_history();
        stream.usage = Some((20_000, 200_000, Some(1.0)));
        stream.event(&Event::Compacted { summary: "First line.\nSecond line.".into() }, Some((200_000, Some(1.5))));
        stream.refresh_usage(|| (100_000, Some(1.5), Value::Null));
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        let got = received(&lines);
        let updates = &got[got.len() - 5..];
        assert_eq!(updates[0]["update"]["_meta"]["agent"]["compaction"], true);
        assert_eq!(updates[1]["update"]["title"], "First line.\nSecond line.");
        assert_eq!(updates[2]["update"], crate::acp::usage_update(0, 200_000, Some(1.5)));
        assert_eq!(updates[3]["update"], crate::acp::usage_update(0, 100_000, Some(1.5)));
        assert_eq!(updates[4]["live"], true);
    }

    #[test]
    fn the_accounts_limits_go_out_once_per_change_and_are_cleared_without_an_account() {
        let mut stream = stream_with_history();
        stream.usage = Some((20_000, 200_000, None));
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        received(&lines);
        let windows = vec![crate::api::accounts::Window { title: "Current session".into(), used: 42.0, resets_at: Some(1_797_249_600_000) }];
        let limits = crate::api::accounts::Usage { five_hour: Some(42.0), seven_day: 0.0, resets_at: None, windows, accounts: 1 }.rate_limit();
        stream.refresh_usage(|| (200_000, None, limits.clone()));
        stream.refresh_usage(|| (200_000, None, limits.clone()));
        let got = received(&lines);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["update"]["used"], 20_000);
        assert_eq!(got[0]["update"]["_meta"]["_claude/rateLimit"], json!({"status": "allowed", "unifiedWindows": {"five_hour": {"utilization": 0.42, "resetsAt": 1_797_249_600}}}));
        // The size alone changes: the limits are not repeated.
        stream.refresh_usage(|| (100_000, None, limits));
        assert!(received(&lines)[0]["update"].get("_meta").is_none());
        stream.refresh_usage(|| (100_000, None, Value::Null));
        assert_eq!(received(&lines)[0]["update"]["_meta"]["_claude/rateLimit"]["unifiedWindows"], json!({}));
    }

    #[test]
    fn a_new_window_gets_the_history_as_a_replay_and_then_each_event() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        stream.event(&Event::Text("more".into()), None);
        let got = received(&lines);
        assert_eq!(got[0], json!({"session": "s1", "replay": true}));
        let kinds: Vec<Value> = got[1..].iter().map(|line| line["update"]["sessionUpdate"].clone()).collect();
        assert_eq!(kinds[..4], [json!("user_message_chunk"), Value::Null, json!("agent_message_chunk"), Value::Null]);
        assert_eq!((got[2]["turn"].as_str(), got[4]["turn"].as_str()), (Some("start"), Some("end")));
        assert_eq!(got[5], json!({"live": true}));
        assert_eq!((got[6]["seq"].as_u64(), got[6]["update"]["content"]["text"].as_str()), (Some(4), Some("more")));
    }

    #[test]
    fn a_window_that_reconnects_gets_each_missed_line_once() {
        let mut stream = stream_with_history();
        let pid = u64::from(std::process::id());
        for text in ["a", "b", "c"] {
            stream.event(&Event::Text(text.into()), None);
        }
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, Some((pid, 4)));
        let got = received(&lines);
        assert_eq!(got[0], json!({"session": "s1", "replay": false}));
        let missed: Vec<_> = got[1..got.len() - 1].iter().map(|line| (line["seq"].as_u64().unwrap(), line["update"]["content"]["text"].as_str().unwrap())).collect();
        assert_eq!(missed, [(6, "bc")]);
        // Another process, or a seq from before a reset, gets the replay.
        for resume in [Some((pid + 1, 4)), Some((pid, 99))] {
            let (watcher, lines) = Watcher::fake(2);
            stream.watch(watcher, resume);
            assert_eq!(received(&lines)[0]["replay"], true);
        }
        stream.reset("s2", false, &[], PathBuf::from("/tmp"), 0);
        let (watcher, lines) = Watcher::fake(3);
        stream.watch(watcher, Some((pid, 6)));
        assert_eq!(received(&lines)[0], json!({"session": "s2", "replay": true}));
    }

    /// What a window shows for these lines: neighbouring pieces of one kind join, any other line is an item of its own.
    fn shown(lines: impl IntoIterator<Item = Value>) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = Vec::new();
        for mut line in lines {
            line.as_object_mut().unwrap().remove("seq");
            let kind = line["update"]["sessionUpdate"].as_str().unwrap_or_default().to_string();
            if !matches!(kind.as_str(), "agent_message_chunk" | "agent_thought_chunk") || line["update"].get("_meta").is_some() {
                items.push((String::new(), line.to_string()));
                continue;
            }
            let text = line["update"]["content"]["text"].as_str().unwrap();
            match items.last_mut().filter(|(last, _)| *last == kind) {
                Some((_, all)) => all.push_str(text),
                None => items.push((kind, text.to_string())),
            }
        }
        items
    }

    #[test]
    fn a_replay_joins_streamed_pieces_and_shows_the_same_from_any_seq() {
        let mut stream = stream_with_history();
        let text = |stream: &mut Stream, pieces: &[&str]| pieces.iter().for_each(|piece| stream.event(&Event::Text((*piece).into()), None));
        let thought = |stream: &mut Stream, pieces: &[&str]| pieces.iter().for_each(|piece| stream.event(&Event::Thinking((*piece).into()), None));
        let ask = |stream: &mut Stream| {
            let questions =
                crate::tools::ask::parse(&json!({"questions": [{"question": "Go?", "header": "Go", "options": [{"label": "Yes", "description": ""}, {"label": "No", "description": ""}]}]})).unwrap();
            let files = crate::agent::answer_files::Target { journal: None, at: 0 };
            stream.event(&Event::Ask { questions, files: Some(files), reply: std::sync::mpsc::channel().0 }, None);
        };
        let turn = |stream: &mut Stream| {
            stream.turn_start(Some("go"), Some(1), &[]);
            thought(stream, &["Let", " me", " \"think\"\n"]);
            // A flag, a family and an accent, each cut between its code points.
            text(stream, &["a\\", "\"b", "\u{1f1f5}", "\u{1f1f1}", "\u{1f468}\u{200d}", "\u{1f469}", "e", "\u{301}", "\",\"type\":\"text\"}"]);
            stream.event(&Event::ToolStart { id: "t".into(), name: "Bash".into(), input: json!({"command": "ls"}) }, None);
            text(stream, &["during", " the call"]);
            stream.event(&Event::ToolEnd { id: "t".into(), output: "out".into(), is_error: false, wrote: None }, None);
            text(stream, &["one"]);
            // The end of one message and the start of the next.
            stream.event(&Event::TurnEnd { usage: crate::api::Usage::default(), context_tokens: 10, stop_reason: "end_turn".into() }, Some((200_000, None)));
            text(stream, &["two", " more"]);
            thought(stream, &["hm", "m"]);
            // Any other field, such as a subagent's call, keeps a piece apart.
            for _ in 0..2 {
                stream.push(json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "child"}, "_meta": {"parent": "t"}}}));
            }
            text(stream, &["x", "y"]);
        };
        turn(&mut stream);
        stream.turn_end(false, None, false, None);
        let rewound = [json!({"role": "user", "content": "again"}), json!({"role": "assistant", "content": [{"type": "text", "text": "hello"}]})];
        stream.reset("s1", false, &rewound, PathBuf::from("/tmp"), 0);
        assert!(stream.first > 0);
        turn(&mut stream);
        let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "Run", detail: "ls".into(), grant: "ls".into() };
        stream.event(&Event::Permission { call: None, request, reply: std::sync::mpsc::channel().0 }, None);
        stream.resolve();
        text(&mut stream, &["before", " the question"]);
        ask(&mut stream);
        text(&mut stream, &["after", " it"]);

        let first = stream.first;
        let mut every: Vec<Value> = stream.lines.iter().map(|line| serde_json::from_str(line).unwrap()).collect();
        let (question, form) = stream.question_form.as_ref().unwrap();
        every[*question] = serde_json::from_str(form).unwrap();
        let last = every.last().unwrap()["seq"].as_u64().unwrap();
        for seen in std::iter::once(None).chain((first..=last).map(Some)) {
            let (mut watcher, lines) = Watcher::fake(1);
            watcher.question_attachments = true;
            stream.watch(watcher, seen.map(|seq| (u64::from(std::process::id()), seq)));
            stream.unwatch(1);
            let got = received(&lines);
            assert_eq!((&got[0]["replay"], &got[got.len() - 1]), (&json!(seen.is_none()), &json!({"live": true})));
            let events = &got[1..got.len() - 1];
            let known = seen.map_or(0, |seq| (seq + 1 - first) as usize);
            assert!(events.is_sorted_by(|a, b| a["seq"].as_u64() < b["seq"].as_u64()));
            assert_eq!(events.last().map_or(seen, |line| line["seq"].as_u64()), Some(last));
            assert_eq!(shown(every[..known].iter().chain(events).cloned()), shown(every.clone()), "resumed after {seen:?}");
            assert_eq!(events.len(), shown(events.iter().cloned()).len(), "a run is one line");
        }
    }

    #[test]
    fn a_permission_waits_until_one_answer_resolves_it() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "Run", detail: "ls".into(), grant: "ls".into() };
        stream.event(&Event::Permission { call: None, request, reply: std::sync::mpsc::channel().0 }, None);
        let id = stream.waiting.clone().unwrap();
        stream.resolve();
        stream.resolve();
        let got = received(&lines);
        let request = got.iter().find(|line| line["request"].is_object()).unwrap();
        assert_eq!((request["request"]["id"].as_str(), request["request"]["method"].as_str()), (Some(id.as_str()), Some("session/request_permission")));
        assert_eq!(got.iter().filter(|line| line["resolved"] == id.as_str()).count(), 1);
    }
}
