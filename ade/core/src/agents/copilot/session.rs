//! What a session of Copilot's says, as the thread shows it, and the turn it belongs to.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::codex::{Tail, show_output};
use super::super::rpc::{METHOD_NOT_FOUND, Rpc};
use super::config::UserSettings;
use super::models::{Catalog, Picked};
use super::requests::{self, Asked, Verdict};
use super::tools::{self, Call};
use super::{NOT_SIGNED_IN, account, explain, text};
use crate::event::{AgentRun, Event, Limits, PlanEntry, Tokens};

/// Copilot recovers from some errors by itself; one that nothing follows for this long ends the turn.
const ERROR_SETTLE: Duration = Duration::from_millis(if cfg!(test) { 150 } else { 5_000 });
/// Copilot runs a message that came too late as a prompt of its own, which has this long to begin.
const STEER_SETTLE: Duration = Duration::from_millis(if cfg!(test) { 1_000 } else { 10_000 });
/// A turn that only waited for an answer ends this long after it: the work it allowed may still belong to it.
const ANSWER_SETTLE: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1_000 });
const LIMITS_EVERY: Duration = Duration::from_secs(60);

const MISSING_AUTH: &str = "Session was not created with authentication info or custom provider";

pub(super) type Answer = async_channel::Receiver<Result<Value, String>>;

pub(super) struct Session {
    pub rpc: Arc<Rpc>,
    pub id: OnceLock<String>,
    pub cwd: PathBuf,
    pub events: async_channel::Sender<Event>,
    pub state: Mutex<State>,
    /// Closed once Copilot has read the rules of the user's company.
    pub rules: async_channel::Receiver<()>,
    _rules: async_channel::Sender<()>,
    tails: Arc<Mutex<HashMap<String, Tail>>>,
    /// Held over a read of the background work, or of the to-do list, so an older answer never follows a newer one.
    reading: Mutex<()>,
    /// Whether the thread has shown a to-do list.
    planned: Mutex<bool>,
}

#[derive(Default)]
pub(super) struct State {
    pub user: UserSettings,
    pub catalog: Catalog,
    pub picked: Picked,
    pub turn: Option<Turn>,
    pub version: String,
    /// The user trusted the project's folder in Copilot itself.
    pub trusted: bool,
    /// The project's own hooks and servers may run.
    pub project_allowed: bool,
    /// The thread knows the session by its id.
    pub named: bool,
    /// The last prompt Copilot has in the conversation, where a rewind or a fork can go back to.
    pub last_run: String,
    /// Copilot worked since the last prompt was sent.
    pub produced: bool,
    /// The files the user attached, which the agent may read without asking.
    pub files: Vec<PathBuf>,
    /// The thread shows the turn of a prompt, which can begin before the prompt is sent and end after Copilot rests.
    hosted: bool,
    /// Copilot works, in a turn or not.
    awake: bool,
    /// What waits for the user, and the event that shows it.
    asked: HashMap<String, (Asked, Event)>,
    calls: HashMap<String, Call>,
    workers: HashMap<String, Worker>,
    background: Vec<String>,
    /// The messages and thoughts shown while they were written.
    streamed: HashSet<String>,
    /// Whether the thread's last text is a thought, and its id.
    voice: Option<(bool, String)>,
    /// The request of each running tool call whose paths the user allowed.
    allowed: HashMap<String, String>,
    compacting: bool,
    /// The notices this turn has given.
    told: HashSet<String>,
    /// The messages a stopped turn never took in. Copilot would still run them as prompts.
    dropped: HashSet<String>,
    dropped_at: Option<Instant>,
    /// Copilot runs such a message, which is being stopped too: its output belongs to no turn.
    discarding: bool,
    /// Closed once no such message is left, for the prompt that waits for it.
    quiet: Option<async_channel::Sender<()>>,
    limits: Limits,
    limits_read: Option<Instant>,
    failures: u64,
}

pub(super) struct Turn {
    /// The `clientTurnId` of its prompt.
    pub id: String,
    /// No prompt started it: Copilot works by itself, or a subagent asks something while it rests.
    pub own: bool,
    /// The prompt is on its way to Copilot.
    pub delivered: bool,
    /// Copilot put the prompt in the conversation.
    pub heard: bool,
    /// The user asked to compact: there is no prompt, and no end of one.
    pub compacting: bool,
    pub stop: bool,
    pub steers: usize,
    /// The messages sent into the turn that Copilot has not taken in yet.
    pub unread: Vec<String>,
    /// Each sent message by the id Copilot gave it.
    pub sent: HashMap<String, String>,
    /// Copilot rests, and the turn is open only for what still waits for the user.
    idle: bool,
    reason: Option<&'static str>,
    failure: Option<Failure>,
    tokens: Option<Tokens>,
    done: async_channel::Sender<Ended>,
}

struct Failure {
    number: u64,
    text: String,
    context: bool,
    quota: bool,
}

pub(super) struct Ended {
    pub reason: &'static str,
    pub tokens: Option<Tokens>,
    /// The conversation no longer fits the model.
    pub context: bool,
}

/// A subagent: the call that started it and, for one that outlives the call, its row.
struct Worker {
    call: String,
    background: bool,
    run: AgentRun,
}

impl Turn {
    pub fn new(id: &str, compacting: bool) -> (Turn, async_channel::Receiver<Ended>) {
        let (done, ended) = async_channel::bounded(1);
        let turn = Turn {
            id: id.into(),
            own: false,
            delivered: false,
            heard: false,
            compacting,
            stop: false,
            steers: 0,
            unread: Vec::new(),
            sent: HashMap::new(),
            idle: false,
            reason: None,
            failure: None,
            tokens: None,
            done,
        };
        (turn, ended)
    }

    /// Steers of it carry the id of the last prompt, so a rewind or a fork counts them to that one.
    fn own(last_run: &str, idle: bool) -> Turn {
        Turn { own: true, delivered: true, heard: true, idle, ..Turn::new(&format!("{last_run}/{}", super::new_id()), false).0 }
    }
}

impl Session {
    pub fn new(rpc: Arc<Rpc>, cwd: &str, events: async_channel::Sender<Event>) -> Session {
        let (sender, rules) = async_channel::bounded(1);
        Session { rpc, id: OnceLock::new(), cwd: cwd.into(), events, state: Mutex::default(), rules, _rules: sender, tails: Arc::default(), reading: Mutex::default(), planned: Mutex::default() }
    }

    pub fn id(&self) -> &str {
        self.id.get().map_or("", String::as_str)
    }

    /// Sends `session.<method>` for this session.
    pub fn send(&self, method: &str, mut params: Value) -> Answer {
        params["sessionId"] = self.id().into();
        self.rpc.request(&format!("session.{method}"), params)
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        super::answered(self.send(method, params)).await
    }

    /// As `call`, for a thread of its own: the reader would wait for an answer only it can read.
    fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        self.send(method, params).recv_blocking().map_err(|_| "The agent exited before it answered.".to_string())?.map_err(explain)
    }

    fn show(&self, event: Event) {
        let _ = self.events.send_blocking(event);
    }

    /// The thread is about to start the turn of a prompt, which takes over what Copilot began by itself.
    pub fn begin_turn(&self) {
        let mut state = self.state.lock().unwrap();
        self.end_own(&mut state);
        state.hosted = true;
    }

    /// Makes `turn` the one that runs. False when another prompt's still does.
    pub fn open_turn(&self, turn: Turn) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.turn.as_ref().is_some_and(|turn| !turn.own) {
            return false;
        }
        self.end_own(&mut state);
        state.produced = false;
        state.turn = Some(turn);
        // The start of a turn in the thread closes what was asked before it.
        self.ask_again(&state);
        true
    }

    /// Ends a turn that had no prompt, and shows why when it failed.
    pub fn close_turn(&self, done: Result<(), String>) -> String {
        let Some(turn) = self.state.lock().unwrap().turn.take() else { return "cancelled".into() };
        match done {
            _ if turn.stop => "cancelled".into(),
            Ok(()) => "end_turn".into(),
            Err(text) => {
                self.show(Event::Error { text });
                "error".into()
            }
        }
    }

    /// The thread has the end of the prompt's turn. What Copilot went on with, or still asks, gets a turn of its own.
    pub fn end_turn(&self) {
        let mut state = self.state.lock().unwrap();
        state.hosted = false;
        if state.turn.is_none() && (state.awake || !state.asked.is_empty()) {
            self.open_own(&mut state);
            self.ask_again(&state);
        }
    }

    fn ask_again(&self, state: &State) {
        state.asked.values().for_each(|(_, event)| self.show(event.clone()));
    }

    /// What Copilot does and asks without a prompt needs a turn too: the thread shows requests, Stop and tokens of one.
    fn open_own(&self, state: &mut State) {
        if state.turn.is_none() && !state.hosted {
            state.turn = Some(Turn::own(&state.last_run, !state.awake));
            self.show(Event::TurnStart);
        }
    }

    fn end_own(&self, state: &mut State) {
        if let Some(turn) = state.turn.take_if(|turn| turn.own) {
            self.show(Event::TurnEnd { stop_reason: if turn.stop { "cancelled" } else { "end_turn" }.into(), tokens: turn.tokens });
        }
    }

    /// Waits for what a stopped turn left with Copilot to come up and be stopped as well, as long as it may.
    pub async fn quiet(&self) {
        let (quiet, left) = {
            let mut state = self.state.lock().unwrap();
            let left = state.dropped_at.and_then(|at| STEER_SETTLE.checked_sub(at.elapsed()));
            let Some(left) = left.filter(|_| state.discarding || !state.dropped.is_empty()) else { return };
            let (open, quiet) = async_channel::bounded::<()>(1);
            state.quiet = Some(open);
            (quiet, left)
        };
        let _ = super::within(quiet, left).recv().await;
    }

    /// Runs `work` on a thread of its own.
    fn aside(self: &Arc<Self>, work: impl FnOnce(&Arc<Session>) + Send + 'static) {
        let session = self.clone();
        std::thread::spawn(move || work(&session));
    }

    /// One message from Copilot; what it means for the thread goes out through `events`.
    pub fn handle(self: &Arc<Self>, message: &Value) {
        let (method, params) = (message["method"].as_str().unwrap_or_default(), &message["params"]);
        let Some(rpc) = message.get("id") else {
            if method == "session.event" && params["sessionId"] == self.id() {
                self.event(&params["event"]);
            }
            return;
        };
        let named = |kind: &str| format!("{kind}:{}", params["requestId"].as_str().map_or_else(|| rpc.to_string(), str::to_string));
        match method {
            "userInput.request" => {
                let key = named("question");
                let (event, choices) = requests::question(&key, params);
                self.wait_for(key, Asked::Question { rpc: rpc.clone(), choices }, vec![event]);
            }
            "exitPlanMode.request" => {
                let key = named("plan");
                let call = key.clone();
                let events = requests::plan(&key, &call, params);
                self.wait_for(key, Asked::Plan { rpc: rpc.clone(), call, action: requests::plan_action(params) }, events.into());
            }
            "autoModeSwitch.request" => {
                let response = if self.state.lock().unwrap().user.auto_mode { "yes" } else { "no" };
                let _ = self.rpc.respond(rpc, Ok(json!({"response": response})));
            }
            "shellAuthentication.request" => drop(self.rpc.respond(rpc, Ok(json!({"action": "cancel"})))),
            _ => drop(self.rpc.respond(rpc, Err((METHOD_NOT_FOUND, format!("Agent does not handle {method}"))))),
        }
    }

    /// Shows `events`, the last of which the user answers.
    fn wait_for(&self, key: String, asked: Asked, mut events: Vec<Event>) {
        let mut state = self.state.lock().unwrap();
        state.produced = true;
        if state.discarding || state.turn.as_ref().is_some_and(|turn| turn.stop) {
            drop(state);
            return self.reply(asked, &Value::Null);
        }
        self.open_own(&mut state);
        let Some(event) = events.pop() else { return };
        events.into_iter().for_each(|event| self.show(event));
        // Between two turns nobody could answer: the next one asks it.
        if state.turn.is_some() {
            self.show(event.clone());
        }
        state.asked.insert(key, (asked, event));
    }

    /// Whether `kind` tells of a message that is being stopped. Its idle is the end of that.
    fn discards(&self, kind: &str) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.discarding || !(kind.starts_with("assistant.") || kind.starts_with("tool.")) {
            return false;
        }
        if kind == "assistant.idle" {
            state.discarding = false;
            if state.dropped.is_empty() {
                state.quiet = None;
            }
        }
        true
    }

    fn event(self: &Arc<Self>, event: &Value) {
        let (kind, data) = (event["type"].as_str().unwrap_or_default(), &event["data"]);
        match kind {
            "permission.requested" => return self.permission(data),
            "elicitation.requested" => return self.form(data),
            "permission.completed" | "user_input.completed" | "elicitation.completed" => return self.settled(&text(&data["requestId"])),
            "session.background_tasks_changed" => return self.aside(|session| drop(session.read_background())),
            "session.managed_settings_resolved" => {
                self.rules.close();
                return;
            }
            _ => {}
        }
        // A draft of Copilot Fusion's, which it may still throw away.
        if event["ephemeral"] == true && !kind.starts_with("tool.") && data["fusion"].is_object() && data["fusion"]["commitId"].is_null() {
            return;
        }
        if let Some(agent) = event["agentId"].as_str() {
            return self.agent_event(agent, kind, data);
        }
        if self.discards(kind) {
            return;
        }
        if matches!(kind, "assistant.turn_start" | "assistant.message" | "assistant.message_delta" | "assistant.reasoning_delta" | "tool.execution_start") {
            let mut state = self.state.lock().unwrap();
            (state.produced, state.awake) = (true, true);
            self.open_own(&mut state);
            if let Some(turn) = &mut state.turn {
                // The work goes on, so Copilot recovered from the last error.
                (turn.failure, turn.reason, turn.idle) = (None, None, false);
            }
        }
        match kind {
            "user.message" => self.heard(data["clientTurnId"].as_str().unwrap_or_default()),
            "assistant.message_delta" => self.speak(false, &data["messageId"], &data["deltaContent"], false),
            "assistant.message" => self.speak(false, &data["messageId"], &data["content"], true),
            "assistant.reasoning_delta" => self.speak(true, &data["reasoningId"], &data["deltaContent"], false),
            "assistant.reasoning" => self.speak(true, &data["reasoningId"], &data["content"], true),
            "tool.execution_start" => self.tool_started(data, ""),
            "tool.shell_output" => self.tool_said(data),
            "tool.execution_complete" => self.tool_ended(data),
            "assistant.idle" => self.idle(data["aborted"] == true),
            "assistant.usage" => self.used(data),
            "session.usage_info" => {
                if let (Some(used), Some(size)) = (data["currentTokens"].as_u64(), data["tokenLimit"].as_u64()) {
                    self.show(Event::Usage { used, size, cost: None });
                }
            }
            "session.todos_changed" => self.aside(|session| session.read_todos()),
            "session.title_changed" => {
                if let Some(title) = data["title"].as_str().filter(|title| !title.trim().is_empty()) {
                    self.show(Event::Title { title: title.into() });
                }
            }
            "session.mode_changed" => {
                let mut state = self.state.lock().unwrap();
                let picked = &mut state.picked;
                let mode = if data["newMode"] == "plan" { "plan".to_string() } else { picked.access.clone() };
                picked.mode.clone_from(&mode);
                drop(state);
                self.show(Event::Mode { id: mode });
            }
            "session.model_change" => self.model_changed(data),
            "session.compaction_start" => self.state.lock().unwrap().compacting = true,
            "session.compaction_complete" => {
                self.state.lock().unwrap().compacting = false;
                if data["success"] == true {
                    self.show(Event::Compacted);
                }
            }
            "session.warning" => self.warned(data),
            "hook.end" if data["success"] != true => self.hook_failed(data),
            "session.error" => self.failed(data, event["ephemeral"] == true),
            _ => {}
        }
    }

    /// A message of the user's is now part of the conversation.
    fn heard(self: &Arc<Self>, id: &str) {
        let mut state = self.state.lock().unwrap();
        state.voice = None;
        if state.dropped.remove(id) {
            if state.turn.as_ref().is_some_and(|turn| turn.heard && !turn.idle) {
                return;
            }
            state.discarding = true;
            // An abort would take a prompt that is on its way along.
            let alone = state.turn.as_ref().is_none_or(|turn| turn.idle || !(turn.delivered || turn.compacting));
            drop(state);
            if alone {
                self.abort("abort");
            }
            return;
        }
        let Some(turn) = &mut state.turn else { return };
        turn.unread.retain(|steer| steer != id);
        if turn.id != id {
            return;
        }
        turn.heard = true;
        // Copilot ignores a Stop before this point.
        let stop = turn.stop;
        let named = std::mem::replace(&mut state.named, true);
        state.discarding = false;
        state.last_run = id.into();
        let (version, options) = (state.version.clone(), state.catalog.options(&state.picked));
        drop(state);
        if !named {
            // Copilot keeps no session without a prompt, so only now is there one to resume.
            self.show(Event::Started { agent_session: self.id().into(), private: false, resumed: false, version });
            self.show(Event::Config { options });
        }
        if stop {
            self.abort("abort");
        }
    }

    fn speak(&self, thought: bool, id: &Value, said: &Value, whole: bool) {
        let (id, said) = (text(id), said.as_str().unwrap_or_default());
        let mut state = self.state.lock().unwrap();
        if (whole && state.streamed.remove(&id)) || said.is_empty() {
            return;
        }
        let gap = if state.voice.as_ref().is_some_and(|(before, last)| *before == thought && *last != id) { "\n\n" } else { "" };
        state.voice = Some((thought, id.clone()));
        if !whole {
            state.streamed.insert(id);
        }
        drop(state);
        let text = format!("{gap}{said}");
        self.show(if thought { Event::Thought { text } } else { Event::AgentText { text } });
    }

    fn tool_started(&self, data: &Value, parent: &str) {
        let Some((call, event)) = tools::start(data, parent) else { return };
        let mut state = self.state.lock().unwrap();
        state.calls.insert(text(&data["toolCallId"]), call);
        if parent.is_empty() {
            state.voice = None;
        }
        drop(state);
        self.show(event);
    }

    fn tool_said(&self, data: &Value) {
        let id = text(&data["toolCallId"]);
        let known = self.state.lock().unwrap().calls.contains_key(&id);
        if known && let Some(event) = show_output(&self.tails, &self.events, id, data["text"].as_str().unwrap_or_default()) {
            self.show(event);
        }
    }

    fn tool_ended(&self, data: &Value) {
        let id = text(&data["toolCallId"]);
        let call = {
            let mut state = self.state.lock().unwrap();
            state.allowed.remove(&id);
            state.calls.remove(&id)
        };
        let Some(call) = call else { return };
        let tail = self.tails.lock().unwrap().remove(&id);
        for event in tools::complete(&call, data, tail.as_ref().map(|tail| tail.text.as_str()), &self.cwd) {
            self.show(event);
        }
    }

    /// An event of a subagent: its tools show under the call that started it, and what it writes is its own.
    fn agent_event(&self, agent: &str, kind: &str, data: &Value) {
        let mut state = self.state.lock().unwrap();
        if kind == "subagent.started" {
            let parent = data["parentId"].as_str().and_then(|parent| state.workers.get(parent)).is_some_and(|parent| parent.background);
            let call = text(&data["toolCallId"]);
            let asked = state.calls.get(&call).is_some_and(|call| call.in_background());
            let label = [&data["agentDisplayName"], &data["agentName"]].into_iter().filter_map(Value::as_str).find(|name| !name.trim().is_empty()).unwrap_or("Subagent");
            let run = AgentRun { id: agent.into(), label: label.into(), status: "running".into(), model: text(&data["model"]), started: Some(crate::store::now_ms()), ..AgentRun::default() };
            let worker = Worker { call, background: parent || data["executionMode"] == "background" || (data["executionMode"].is_null() && asked), run };
            let row = worker.row();
            state.workers.insert(agent.into(), worker);
            drop(state);
            row.into_iter().for_each(|row| self.show(row));
            return;
        }
        let Some(worker) = state.workers.get_mut(agent) else { return };
        let ended = match kind {
            "tool.execution_start" => {
                worker.run.steps += 1;
                let call = worker.call.clone();
                drop(state);
                return self.tool_started(data, &call);
            }
            "tool.shell_output" => {
                drop(state);
                return self.tool_said(data);
            }
            "tool.execution_complete" => {
                drop(state);
                return self.tool_ended(data);
            }
            "assistant.message" => {
                let said = data["content"].as_str().unwrap_or_default().trim();
                if !said.is_empty() {
                    worker.run.result = said.chars().take(500).collect();
                }
                return;
            }
            "subagent.configured" => {
                worker.run.model = text(&data["model"]);
                None
            }
            "subagent.completed" => Some(if data["cancelled"] == true { "stopped" } else { "completed" }),
            "subagent.failed" => {
                worker.run.result = text(&data["error"]);
                Some("failed")
            }
            _ => return,
        };
        if let Some(status) = ended {
            worker.run.status = status.into();
            worker.run.ended = Some(crate::store::now_ms());
        }
        let row = worker.row();
        drop(state);
        row.into_iter().for_each(|row| self.show(row));
    }

    fn used(&self, data: &Value) {
        let count = |key: &str| data[key].as_u64().unwrap_or_default();
        let (input, output, cached) = (count("inputTokens"), count("outputTokens"), count("cacheReadTokens"));
        let mut state = self.state.lock().unwrap();
        let compacting = state.compacting;
        let Some(turn) = &mut state.turn else { return };
        let tokens = turn.tokens.get_or_insert_default();
        // Copilot counts what it read from and wrote to the cache into the input.
        tokens.input += input.saturating_sub(cached + count("cacheWriteTokens"));
        tokens.cached += cached;
        tokens.output += output;
        tokens.total += input + output;
        drop(state);
        // Copilot ends such a turn as any other.
        let cut = match data["finishReason"].as_str() {
            _ if compacting || !data["fusion"].is_null() => return,
            _ if data["contentFilterTriggered"] == true => "GitHub Copilot's content filter stopped this reply.",
            Some("content_filter") => "GitHub Copilot's content filter stopped this reply.",
            Some("length") => "This reply was cut off because it reached the model's output limit.",
            _ => return,
        };
        self.show(Event::Notice { text: cut.into() });
    }

    /// Copilot can leave the chosen model by itself, and then stays on the one it moved to.
    fn model_changed(&self, data: &Value) {
        let reason = match data["cause"].as_str() {
            Some("rate_limit_auto_switch") => "the chosen model is rate limited",
            Some("refusal_fallback") => "the chosen model declined this request",
            _ => return,
        };
        let model = text(&data["newModel"]);
        let mut state = self.state.lock().unwrap();
        let State { catalog, picked, .. } = &mut *state;
        if model.is_empty() || picked.model == model {
            return;
        }
        let text = format!("GitHub Copilot switched from {} to {} because {reason}.", catalog.model_name(&picked.model), catalog.model_name(&model));
        if catalog.pick_model(picked, &model).is_err() {
            picked.model = model;
        }
        let options = catalog.options(picked);
        drop(state);
        self.show(Event::Config { options });
        self.show(Event::Notice { text });
    }

    fn warned(self: &Arc<Self>, data: &Value) {
        let text = guidance(data);
        let mut state = self.state.lock().unwrap();
        state.failures += 1;
        let number = state.failures;
        let Some(turn) = &mut state.turn else {
            drop(state);
            return self.show(Event::Notice { text });
        };
        let failure = Failure { number, text: text.clone(), context: false, quota: false };
        match data["warningType"].as_str() {
            // Without room for its instructions and tools Copilot goes idle, and reports no error.
            Some("compaction_static_context_blocked") => turn.failure = Some(failure),
            // A message that a hook or the company's policy refuses never becomes part of the conversation.
            Some("policy_blocked") => {
                let refused = match data["originatingMessageId"].as_str() {
                    Some(message) => turn.sent.get(message).cloned().or((!turn.heard).then(|| turn.id.clone())),
                    None => (!turn.heard).then(|| turn.id.clone()),
                };
                if refused.as_ref() == Some(&turn.id) {
                    turn.failure = Some(failure);
                    drop(state);
                    return self.finish(move |turn| turn.failure.as_ref().is_some_and(|failure| failure.number == number), None);
                }
                turn.unread.retain(|steer| Some(steer) != refused.as_ref());
                drop(state);
                self.show(Event::Notice { text });
            }
            _ => {
                drop(state);
                self.show(Event::Notice { text });
            }
        }
    }

    fn hook_failed(&self, data: &Value) {
        let (kind, source) = (text(&data["hookType"]), text(&data["error"]["source"]));
        // One can fail on every tool call.
        if !self.state.lock().unwrap().told.insert(format!("{kind}:{source}")) {
            return;
        }
        let from = if source.trim().is_empty() { String::new() } else { format!(" from {}", source.trim()) };
        let text = format!("A GitHub Copilot {kind} hook{from} failed.\n{}", data["error"]["message"].as_str().unwrap_or_default().trim());
        self.show(Event::Notice { text: text.trim_end().into() });
    }

    fn failed(self: &Arc<Self>, data: &Value, ephemeral: bool) {
        let (kind, code) = (text(&data["errorType"]), text(&data["errorCode"]));
        if kind == "hook" || (kind == "persistence" && ephemeral) {
            return self.show(Event::Notice { text: guidance(data) });
        }
        // The first prompt of someone signed out fails as if its model were missing.
        let signed_out = code == "no_account" || (kind == "query" && data["message"].as_str().is_some_and(|message| message.contains(MISSING_AUTH)));
        let text = if signed_out { NOT_SIGNED_IN.to_string() } else { guidance(data) };
        let mut state = self.state.lock().unwrap();
        state.failures += 1;
        let number = state.failures;
        let Some(turn) = &mut state.turn else {
            drop(state);
            return self.show(Event::Notice { text });
        };
        // Copilot names the allowance that ran out; any other rate limit passes by itself.
        turn.failure = Some(Failure { number, text, context: kind == "context_limit", quota: kind == "quota" || (kind == "rate_limit" && code.starts_with("user_")) });
        drop(state);
        self.later(ERROR_SETTLE, move |turn| turn.failure.as_ref().is_some_and(|failure| failure.number == number));
    }

    fn idle(self: &Arc<Self>, aborted: bool) {
        let mut state = self.state.lock().unwrap();
        state.awake = false;
        // Work from before the prompt ends with an idle of its own.
        let Some(turn) = state.turn.as_ref().filter(|turn| turn.heard && !turn.compacting) else { return };
        let late = turn.unread.clone();
        let stop = turn.stop;
        drop(state);
        if late.is_empty() || stop || aborted {
            return self.finish(|_| true, (aborted && !stop).then_some("cancelled"));
        }
        self.later(STEER_SETTLE, move |turn| late.iter().any(|steer| turn.unread.contains(steer)));
    }

    /// Ends the turn after `wait` if `still` holds for it then.
    fn later(self: &Arc<Self>, wait: Duration, still: impl FnOnce(&Turn) -> bool + Send + 'static) {
        self.aside(move |session| {
            std::thread::sleep(wait);
            session.finish(still, None);
        });
    }

    fn finish(self: &Arc<Self>, when: impl FnOnce(&Turn) -> bool, reason: Option<&'static str>) {
        let mut state = self.state.lock().unwrap();
        let Some(turn) = state.turn.as_mut().filter(|turn| when(turn)) else { return };
        turn.reason = reason.or(turn.reason);
        // A background subagent still waits for the user, who can answer only while the turn is open.
        let stop = turn.stop;
        turn.idle = true;
        if !state.asked.is_empty() && !stop {
            return;
        }
        let Some(turn) = state.turn.take() else { return };
        (state.voice, state.awake) = (None, false);
        state.streamed.clear();
        state.told.clear();
        if turn.stop && !turn.unread.is_empty() {
            state.dropped.extend(turn.unread);
            state.dropped_at = Some(Instant::now());
        }
        let failure = turn.failure.filter(|_| !turn.stop);
        if failure.as_ref().is_some_and(|failure| failure.quota) {
            state.limits.reached = true;
        }
        if let Some(failure) = &failure {
            if failure.quota {
                self.show(Event::Limits { limits: state.limits.clone() });
            }
            // A prompt that no longer fits is sent again by the thread; work of Copilot's own is not.
            if !failure.context || turn.own {
                self.show(Event::Error { text: failure.text.clone() });
            }
        }
        let reason = match turn.reason {
            _ if turn.stop => "cancelled",
            _ if failure.is_some() => "error",
            Some(reason) => reason,
            None => "end_turn",
        };
        if turn.own {
            self.show(Event::TurnEnd { stop_reason: reason.into(), tokens: turn.tokens });
        }
        let _ = turn.done.try_send(Ended { reason, tokens: turn.tokens, context: failure.is_some_and(|failure| failure.context) });
        drop(state);
        self.read_limits();
    }

    /// The process is gone: nothing runs any more, and the prompt that waits gets no end.
    pub fn ended(&self) {
        let mut state = self.state.lock().unwrap();
        if let Some(turn) = state.turn.take().filter(|turn| turn.own) {
            let stopped = turn.stop || self.rpc.killed();
            self.show(Event::TurnEnd { stop_reason: if stopped { "cancelled" } else { "error" }.into(), tokens: turn.tokens });
        }
        (state.awake, state.asked) = (false, HashMap::new());
        let ran = !std::mem::take(&mut state.background).is_empty();
        drop(state);
        if ran {
            self.show(Event::Background { running: Vec::new() });
        }
    }

    /// Stops the turn and the background work, and takes back what the agent asked.
    pub fn stop(self: &Arc<Self>) {
        let mut state = self.state.lock().unwrap();
        state.quiet = None;
        let call = state.turn.as_mut().and_then(|turn| {
            turn.stop = true;
            if turn.compacting { Some("history.abortManualCompaction") } else { (turn.heard && !turn.idle).then_some("abort") }
        });
        let asked = std::mem::take(&mut state.asked);
        let background = state.background.clone();
        drop(state);
        for (key, (asked, _)) in asked {
            self.reply(asked, &Value::Null);
            self.show(Event::Answered { request: key.into(), answer: Value::Null });
        }
        if let Some(call) = call {
            self.abort(call);
        }
        for id in background {
            drop(self.send("tasks.cancel", json!({"id": id})));
        }
        self.finish(|turn| turn.idle, None);
    }

    fn abort(self: &Arc<Self>, method: &'static str) {
        self.aside(move |session| {
            if let Err(error) = session.ask(method, json!({})) {
                session.show(Event::Error { text: format!("GitHub Copilot did not stop the turn: {error}") });
            }
        });
    }

    /// Asks which shells and agents run in the background and says it in full. Blocks on the answer.
    pub fn read_background(&self) -> Result<(), String> {
        let _reading = self.reading.lock().unwrap();
        let tasks = self.ask("tasks.list", json!({}))?;
        let running: Vec<String> =
            tasks["tasks"].as_array().into_iter().flatten().filter(|task| task["status"] == "running" && task["executionMode"] != "sync").map(|task| text(&task["id"])).collect();
        self.state.lock().unwrap().background.clone_from(&running);
        self.show(Event::Background { running });
        Ok(())
    }

    fn read_todos(&self) {
        let mut planned = self.planned.lock().unwrap();
        let Ok(todos) = self.ask("plan.readSqlTodos", json!({})) else { return };
        let entry = |row: &Value| {
            let content = [&row["title"], &row["description"]].into_iter().filter_map(Value::as_str).map(str::trim).find(|content| !content.is_empty())?;
            let status = match row["status"].as_str() {
                Some("done" | "completed") => "completed",
                Some("in_progress") => "in_progress",
                _ => "pending",
            };
            Some(PlanEntry { content: content.into(), status: status.into() })
        };
        let entries: Vec<PlanEntry> = todos["rows"].as_array().into_iter().flatten().filter_map(entry).collect();
        if *planned || !entries.is_empty() {
            *planned = true;
            self.show(Event::Plan { entries });
        }
    }

    /// Reads what is left of the plan, at most once a minute.
    pub fn read_limits(self: &Arc<Self>) {
        let mut state = self.state.lock().unwrap();
        if state.limits_read.is_some_and(|read| read.elapsed() < LIMITS_EVERY) {
            return;
        }
        state.limits_read = Some(Instant::now());
        drop(state);
        self.aside(|session| {
            let asked = [session.rpc.request("account.getQuota", json!({})), session.rpc.request("account.getCurrentAuth", json!({}))];
            let [Ok(Ok(quota)), auth] = asked.map(|answer| answer.recv_blocking()) else { return };
            let auth = auth.ok().and_then(Result::ok).unwrap_or_default();
            let Some(limits) = account::limits(&quota, &auth, crate::store::now_ms() / 1000) else { return };
            session.state.lock().unwrap().limits = limits.clone();
            session.show(Event::Limits { limits });
        });
    }

    fn permission(&self, data: &Value) {
        if data["resolvedByHook"] == true {
            return;
        }
        let (id, request, prompt) = (text(&data["requestId"]), &data["permissionRequest"], &data["promptRequest"]);
        let (call, operation) = (text(&request["toolCallId"]), request.to_string());
        let mut state = self.state.lock().unwrap();
        // Copilot asks about a command's paths first and then about the command, which the user has already seen.
        let again = state.allowed.get(&call) == Some(&operation);
        if again {
            state.allowed.remove(&call);
        }
        let (result, context) = match requests::verdict(data, again || given(prompt, &state.files, &self.cwd)) {
            Verdict::Allow => (requests::allowed_once(), Value::Null),
            Verdict::Reviewed => (requests::allowed_once(), json!({"source": "assisted_approval", "surface": "sdk", "outcome": "auto_approved"})),
            Verdict::Ask { human } => {
                let key = format!("permission:{id}");
                let (event, grant) = requests::permission(&key, data, human);
                drop(state);
                return self.wait_for(key, Asked::Permission { id, grant, path: (prompt["kind"] == "path" && !call.is_empty()).then_some((call, operation)) }, vec![event]);
            }
        };
        drop(state);
        self.settle_permission(&id, result, context);
    }

    fn settle_permission(&self, id: &str, result: Value, context: Value) {
        let mut params = json!({"requestId": id, "result": result});
        if !context.is_null() {
            params["decisionContext"] = context;
        }
        drop(self.send("permissions.handlePendingPermissionRequest", params));
    }

    fn form(&self, data: &Value) {
        let id = text(&data["requestId"]);
        let key = format!("form:{id}");
        let Some((event, consent)) = requests::form(&key, data) else {
            return self.settle_form(&id, json!({"action": "decline"}), false);
        };
        let free = consent && data["mode"] != "url" && self.state.lock().unwrap().picked.access == "full-access";
        if free {
            return self.settle_form(&id, json!({"action": "accept", "content": {}}), false);
        }
        self.wait_for(key, Asked::Form { id, consent }, vec![event]);
    }

    fn settle_form(&self, id: &str, result: Value, user: bool) {
        let mut params = json!({"requestId": id, "result": result});
        if user {
            params["decisionContext"] = requests::by_the_user();
        }
        drop(self.send("ui.handlePendingElicitation", params));
    }

    /// Copilot settled a request without the thread's answer, so nobody waits for one.
    fn settled(self: &Arc<Self>, id: &str) {
        for kind in ["permission", "form", "question", "plan"] {
            let key = format!("{kind}:{id}");
            if self.state.lock().unwrap().asked.remove(&key).is_some() {
                self.show(Event::Answered { request: key.into(), answer: Value::Null });
            }
        }
        self.rest();
    }

    pub fn answer(self: &Arc<Self>, request: &Value, answer: &Value) -> Result<(), String> {
        let (asked, _) = self.state.lock().unwrap().asked.remove(request.as_str().unwrap_or_default()).ok_or("The agent did not ask this.")?;
        self.reply(asked, answer);
        self.rest();
        Ok(())
    }

    /// Nothing waits for the user any more: a turn that was open only for that ends.
    fn rest(self: &Arc<Self>) {
        let state = self.state.lock().unwrap();
        let rests = state.asked.is_empty() && state.turn.as_ref().is_some_and(|turn| turn.idle);
        drop(state);
        if rests {
            self.later(ANSWER_SETTLE, |turn| turn.idle);
        }
    }

    /// Passes `answer` on, which is Null for a request that was taken back.
    fn reply(&self, asked: Asked, answer: &Value) {
        match asked {
            Asked::Permission { id, grant, path } => match requests::permission_result(answer, grant) {
                Some(result) => {
                    if let Some(path) = path.filter(|_| result["kind"] != "reject") {
                        self.state.lock().unwrap().allowed.insert(path.0, path.1);
                    }
                    self.settle_permission(&id, result, requests::by_the_user());
                }
                None => self.settle_permission(&id, json!({"kind": "user-not-available"}), Value::Null),
            },
            Asked::Form { id, consent } => self.settle_form(&id, requests::form_result(answer, consent), !answer.is_null()),
            Asked::Question { rpc, .. } if answer.is_null() => drop(self.rpc.respond(&rpc, Ok(json!({"answer": "The user did not answer.", "wasFreeform": true})))),
            Asked::Question { rpc, choices } => drop(self.rpc.respond(&rpc, Ok(requests::question_result(answer, &choices)))),
            Asked::Plan { rpc, call, action } => {
                let result = requests::plan_result(answer, action);
                let status = if result["approved"] == true { "completed" } else { "failed" };
                self.show(Event::ToolUpdate { id: call, status: Some(status.into()), title: None, content: None, output: None, input: None });
                let _ = self.rpc.respond(&rpc, Ok(result));
            }
        }
    }
}

impl Worker {
    fn row(&self) -> Option<Event> {
        self.background.then(|| Event::Agents { id: self.call.clone(), name: String::new(), task: String::new(), status: self.run.status.clone(), phases: Vec::new(), agents: vec![self.run.clone()] })
    }
}

/// What the agent may do in any access: read a file the user gave it, and hand in the result a program waits for.
fn given(prompt: &Value, files: &[PathBuf], cwd: &Path) -> bool {
    let attached = |path: &str| crate::workspace::canonicalize(cwd.join(path)).is_ok_and(|path| files.contains(&path));
    match prompt["kind"].as_str() {
        Some("mcp") => prompt["serverName"] == "ade-pull-requests" && prompt["toolName"] == "agent_submit_output",
        Some("read") => prompt["resolvedPath"].as_str().or(prompt["path"].as_str()).is_some_and(attached),
        Some("path") => prompt["accessKind"] == "read" && prompt["paths"].as_array().is_some_and(|paths| !paths.is_empty() && paths.iter().all(|path| path.as_str().is_some_and(attached))),
        _ => false,
    }
}

/// Copilot leaves the step to take and the page to open out of the message itself.
fn guidance(data: &Value) -> String {
    let message = text(&data["message"]);
    let step = match data["remediation"].as_str() {
        Some("sign_in") => Some("Sign in from Settings > Providers."),
        Some("switch_account") => Some("Sign in with another account from Settings > Providers."),
        Some("rewind_conversation") => Some("Rewind the conversation to continue."),
        _ => None,
    };
    let url = data["url"].as_str().filter(|url| !message.contains(url));
    [Some(message.as_str()), step, url].into_iter().flatten().collect::<Vec<_>>().join("\n")
}
