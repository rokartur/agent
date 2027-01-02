//! The `codex` adapter: `codex app-server`, Codex's own JSON-RPC on stdio, translated into the events ACP names.

pub mod apps;
mod goal;
mod integration;
pub mod mcp_tools;
mod sound;
pub mod visual;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::rpc::{self, METHOD_NOT_FOUND, Rpc};
use super::{Launch, text};
use crate::event::{Choice, ConfigOption, Event, Limit, Limits, PermissionOption, PlanEntry, Tokens};

/// How much of a running command's output its tool call shows: the last 4 KiB, from a line start.
const TAIL: usize = 4 << 10;
/// A running command's tail is shown at most this often, so a long command adds a few records to the log, not one
/// per chunk; `item/completed` shows the whole output.
const TAIL_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Default)]
struct Selection {
    model: String,
    effort: String,
    mode: String,
    tier: Option<String>,
    program: Option<String>,
}

pub struct Codex {
    rpc: Arc<Rpc>,
    thread: String,
    state: Arc<State>,
    ended: async_channel::Receiver<Value>,
    turn: Mutex<Turn>,
    /// Codex's models from `model/list`.
    models: Vec<Value>,
    /// The model, the reasoning effort and the collaboration mode the next turn asks for.
    picked: Mutex<Selection>,
    events: async_channel::Sender<Event>,
}

#[derive(Default)]
enum Turn {
    #[default]
    Idle,
    /// `turn/start` is sent and not answered yet; `stop` is set when Stop came before the turn's id.
    Starting {
        stop: bool,
    },
    Running(String),
}

/// An ACP stdio server as Codex's configuration names one. A tool of Agent's own may wait on the person, so it gets an
/// hour where Codex gives a minute.
fn stdio_server(server: &Value) -> Value {
    let mut config = json!({"command": server["command"], "args": server["args"]});
    if let Some(env) = server["env"].as_array().filter(|env| !env.is_empty()) {
        config["env"] = env.iter().filter_map(|each| Some((each["name"].as_str()?.to_string(), each["value"].clone()))).collect::<Map<_, _>>().into();
        config["tool_timeout_sec"] = json!(3600);
    }
    config
}

/// What the reader thread shares with the calls.
struct State {
    managed_chatgpt: bool,
    visual: Option<visual::Policy>,
    mcp_approvals: mcp_tools::Approvals,
    visual_turn: Mutex<Option<String>>,
    supervised: AtomicBool,
    supports_sample: OnceLock<bool>,
    completed: Mutex<Option<String>>,
    /// The session's thread: a notification of another thread, such as a sub-agent's, is dropped.
    thread: OnceLock<String>,
    produced: AtomicBool,
    /// Each open request from Codex by its id: its method and params.
    asked: Mutex<HashMap<String, (String, Value)>>,
    /// The tokens of every request of a turn, summed, by turn id.
    tokens: Mutex<HashMap<String, Tokens>>,
    app_notes: Mutex<apps::AppNotes>,
    /// The diffs of each file change item by item id, which its approval shows.
    changes: Mutex<HashMap<String, Vec<Value>>>,
    /// The turn and the process id of each running command by item id: Stop terminates the background terminals of its turn's commands.
    commands: Mutex<HashMap<String, (String, String)>>,
    /// The output tail of each running command by item id; a timer thread shows a held-back tail, so it is shared.
    tails: Arc<Mutex<HashMap<String, Tail>>>,
    /// The limits Codex last reported, which an error on a used-up plan marks reached.
    limits: Mutex<Limits>,
    /// Where a sound is saved; None keeps none.
    attachments: Option<PathBuf>,
    /// The downloads of sounds: each closes with its update sent.
    sounds: Mutex<Vec<async_channel::Receiver<()>>>,
    /// Every `turn/completed` turn of the thread.
    ended: async_channel::Sender<Value>,
    /// Where a held-back tail goes when its timer fires, and the limits an error marks reached.
    events: async_channel::Sender<Event>,
}

#[derive(Default)]
pub(super) struct Tail {
    pub(super) text: String,
    shown: Option<Instant>,
    /// Output came after `shown` and a timer will show it.
    held: bool,
}

impl State {
    fn new(events: async_channel::Sender<Event>) -> (State, async_channel::Receiver<Value>) {
        let (ended, receiver) = async_channel::unbounded();
        let state = State {
            managed_chatgpt: false,
            visual: None,
            mcp_approvals: Default::default(),
            visual_turn: Mutex::default(),
            supervised: AtomicBool::new(false),
            supports_sample: OnceLock::new(),
            completed: Mutex::default(),
            thread: OnceLock::new(),
            produced: AtomicBool::new(false),
            asked: Mutex::default(),
            tokens: Mutex::default(),
            app_notes: Mutex::default(),
            changes: Mutex::default(),
            commands: Mutex::default(),
            tails: Arc::default(),
            limits: Mutex::default(),
            attachments: None,
            sounds: Mutex::default(),
            ended,
            events,
        };
        (state, receiver)
    }

    /// Completes the commands whose start named no process, as one that waited for approval.
    fn name_processes(&self, terminals: Vec<(String, String)>) {
        let mut commands = self.commands.lock().unwrap();
        for (item, process) in terminals {
            if let Some(command) = commands.get_mut(&item) {
                command.1 = process;
            }
        }
        drop(commands);
        self.background_changed();
    }

    /// Says which commands run. The model knows one by its process id.
    fn background_changed(&self) {
        let running = self.commands.lock().unwrap().values().map(|(_, process)| process.clone()).filter(|process| !process.is_empty()).collect();
        let _ = self.events.send_blocking(Event::Background { running });
    }
}

/// Starts `codex app-server`, opens a new thread or resumes `resume`, and sends every event Codex reports to `events`.
pub async fn start(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Codex, String> {
    let (rpc, stdout) = Rpc::spawn(command, cwd, &launch.env)?;
    let rpc = Arc::new(rpc);
    let (mut state, ended) = State::new(events.clone());
    state.visual = launch.codex_visual.clone();
    state.attachments = launch.attachments.clone();
    state.mcp_approvals = mcp_tools::Approvals::new(launch);
    state.managed_chatgpt = launch.codex_chatgpt;
    let state = Arc::new(state);
    let reader = rpc.clone();
    let shared = state.clone();
    let sender = events.clone();
    std::thread::spawn(move || {
        rpc::read(&reader, stdout, &sender, |message| {
            apps::capture(&reader, &shared, message);
            handle(&reader, &shared, message)
        });
        if shared.commands.lock().unwrap().drain().count() > 0 {
            shared.background_changed();
        }
        shared.ended.close();
    });
    open(rpc.clone(), state, ended, cwd, resume, events, launch).await.inspect_err(|_| {
        rpc.kill();
    })
}

/// The handshake: initialize, open the thread, list the models for the pickers.
async fn open(rpc: Arc<Rpc>, state: Arc<State>, ended: async_channel::Receiver<Value>, cwd: &str, resume: &str, events: async_channel::Sender<Event>, launch: &Launch) -> Result<Codex, String> {
    let info = rpc::result(rpc.request("initialize", initialize_params())).await?;
    rpc.notify("initialized", Value::Null)?;
    let (method, mut params) = open_request(cwd, resume);
    let response = rpc::result(rpc.request("configRequirements/read", Value::Null)).await;
    let supervised = match response {
        Ok(requirements) => integration::constrain(&mut params, &requirements)?,
        Err(message) if message.to_lowercase().contains("method not found") || message.contains("-32601") => false,
        Err(_) => return Err("Codex could not read its managed requirements. Check the CLI and try again.".into()),
    };
    state.supervised.store(supervised, Ordering::Release);
    if !supervised && state.visual.is_some() && method == "thread/start" {
        params["dynamicTools"] = json!([visual::spec()]);
    }
    for server in &launch.public_mcp_clients {
        if let Some(name) = server["name"].as_str() {
            params["config"][format!("mcp_servers.{name}")] = json!({"url":server["url"],"oauth":{"client_id":server["oauth"]["clientId"]}});
        }
    }
    for server in &launch.codex_mcp_gateways {
        if let Some(name) = server["name"].as_str() {
            params["config"][format!("mcp_servers.{name}")] = stdio_server(server);
        }
    }
    for name in &launch.disabled_agent_mcp {
        params["config"][format!("mcp_servers.{name}.enabled")] = false.into();
    }
    let disabled_skills = &launch.disabled_skills;
    if !disabled_skills.is_empty() {
        params["config"]["skills"]["config"] = Value::Array(disabled_skills.iter().map(|name| json!({"name":name,"enabled":false})).collect());
    }
    let opened = rpc::result(rpc.request(method, params)).await?;
    let thread = text(&opened["thread"]["id"]);
    let _ = state.thread.set(thread.clone());
    let _ = state.supports_sample.set(supports_sample(&version(&info["userAgent"])));
    let mut models = match list_models(&rpc).await {
        Ok(models) => models,
        Err(error) => {
            let _ = events.send(Event::Notice { text: format!("Codex did not list its models: {error}") }).await;
            Vec::new()
        }
    };
    if state.managed_chatgpt {
        for model in &mut models {
            if let Some(row) = model.as_object_mut() {
                row.remove("serviceTiers");
                row.remove("additionalSpeedTiers");
            }
        }
    }
    if models.iter().any(audio_model) {
        let account = rpc::result(rpc.request("account/read", account_params())).await.unwrap_or_default();
        restrict_audio(&mut models, &account);
    }
    let mode = if opened["collaborationMode"]["mode"] == "plan" { "plan" } else { "code" };
    let mut picked = Selection { model: text(&opened["model"]), effort: text(&opened["reasoningEffort"]), mode: mode.to_string(), ..Default::default() };
    // Without an effort in config.toml Codex 0.174.0 answers `reasoningEffort: null` and runs the model's default.
    if picked.effort.is_empty()
        && let Some(model) = models.iter().find(|model| model["model"] == picked.model.as_str())
    {
        picked.effort = text(&model["defaultReasoningEffort"]);
    }
    let _ = events.send(Event::Started { private: false, agent_session: thread.clone(), resumed: !resume.is_empty(), version: version(&info["userAgent"]) }).await;
    let _ = events.send(Event::Config { options: integration::options(config_options(&models, &picked), supervised) }).await;
    let feedback =
        crate::event::Command { name: "feedback".into(), description: "Send this thread and Codex logs to OpenAI".into(), hint: "Describe the issue (optional)".into(), wait_for_turn: Some(true) };
    let clear = crate::event::Command { name: "clear".into(), description: "Start a fresh session in this thread".into(), wait_for_turn: Some(true), ..Default::default() };
    let _ = events.send(Event::Commands { commands: vec![clear, feedback], transcript: None }).await;
    if supervised {
        let _ = events.send(Event::Notice { text: "Codex is supervised because your organization does not allow full access.".into() }).await;
    }
    Ok(Codex { rpc, thread, state, ended, turn: Mutex::default(), models, picked: Mutex::new(picked), events })
}

impl Codex {
    pub fn can_retry_prompt(&self) -> bool {
        !self.state.produced.load(Ordering::Acquire) && self.state.commands.lock().unwrap().is_empty()
    }
    /// Runs one turn until Codex reports it completed; the result is ACP's stop reason and the turn's tokens.
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        self.run_turn(blocks, false).await
    }

    async fn run_turn(&self, blocks: Vec<Value>, goal: bool) -> Result<(String, Option<Tokens>), String> {
        self.state.completed.lock().unwrap().take();
        self.state.produced.store(false, Ordering::Release);
        let picked = self.picked.lock().unwrap().clone();
        if blocks.iter().any(|b| b["type"] == "audio") && !self.models.iter().any(|m| m["model"] == picked.model && audio_model(m)) {
            return Err("The selected Codex model no longer accepts audio.".into());
        }
        let input: Vec<Value> = blocks.iter().map(user_input).collect();
        let mut params = turn_params(&self.thread, input, &picked);
        if let Some(notes) = &*self.state.app_notes.lock().unwrap() {
            params["additionalContext"] = apps::additional_context(notes);
        }
        {
            let mut turn = self.turn.lock().unwrap();
            if goal && matches!(*turn, Turn::Starting { stop: true }) {
                *turn = Turn::Idle;
                return Ok(("cancelled".into(), None));
            }
            *turn = Turn::Starting { stop: false };
        }
        let started = rpc::result(self.rpc.request("turn/start", params)).await.inspect_err(|_| *self.turn.lock().unwrap() = Turn::Idle)?;
        let id = text(&started["turn"]["id"]);
        let activation = if goal && !matches!(*self.turn.lock().unwrap(), Turn::Starting { stop: true }) { self.goal_status("active").await } else { Ok(()) };
        {
            let mut turn = self.turn.lock().unwrap();
            if activation.is_err() || matches!(*turn, Turn::Starting { stop: true }) {
                self.interrupt(&id);
            }
            *turn = Turn::Running(id.clone());
        }
        let ended = wait_for(&self.ended, &id).await;
        *self.turn.lock().unwrap() = Turn::Idle;
        let tokens = self.state.tokens.lock().unwrap().remove(&id);
        let ended = ended?;
        if ended["error"]["codexErrorInfo"] == "contextWindowExceeded" {
            return Err("Context window exceeded".into());
        }
        let reason = stop_reason(&ended);
        let sounds = std::mem::take(&mut *self.state.sounds.lock().unwrap());
        if reason == "end_turn" {
            for sound in sounds {
                let _ = sound.recv().await;
            }
        }
        if goal && reason != "end_turn" {
            // Esc during activation must not leave the server pursuing this objective.
            if let Ok(current) = self.read_goal().await
                && current["status"] == "active"
            {
                self.goal_status("paused").await?;
            }
        }
        activation?;
        if reason == "end_turn" && self.state.supports_sample.get() == Some(&true) {
            *self.state.completed.lock().unwrap() = Some(id);
        }
        Ok((reason, tokens))
    }

    /// Samples once, against precisely the completed turn. No turn/start, no tools, no transcript entry.
    pub async fn prompt_suggestion(&self) -> Option<String> {
        let turn = self.state.completed.lock().unwrap().take()?;
        let params = json!({
            "threadId":self.thread, "expectedTurnId":turn, "turnTrigger":"automation", "effort":"low",
            "prompt":"Write only the next message the user would naturally send, in their language and style, in fewer than twenty words. Do not use tools, quote notifications or answer the user. Return nothing if there is no clear next step."
        });
        let result = rpc::result(self.rpc.request("thread/sample", params)).await.ok()?;
        result["text"].as_str().map(str::to_owned)
    }

    /// Asks Codex to interrupt the turn, which then ends as interrupted. A turn still starting is interrupted once
    /// Codex names it.
    pub fn cancel(&self) -> Result<(), String> {
        match &mut *self.turn.lock().unwrap() {
            Turn::Running(id) => self.interrupt(id),
            Turn::Starting { stop } => *stop = true,
            Turn::Idle => {}
        }
        Ok(())
    }

    /// Asks Codex which commands run and says it again in full. Blocks on the answer.
    pub fn read_background(&self) -> Result<(), String> {
        self.state.name_processes(terminals(&self.rpc, &self.thread)?);
        Ok(())
    }

    /// Sends `turn/interrupt` and terminates the background terminals of the turn's running commands, which Codex
    /// 0.174.0 otherwise keeps running; a refusal arrives as an error event.
    fn interrupt(&self, turn: &str) {
        let interrupted = self.rpc.request("turn/interrupt", interrupt_params(&self.thread, turn));
        let running: HashSet<String> = self.state.commands.lock().unwrap().iter().filter(|(_, (started, _))| *started == turn).map(|(item, _)| item.clone()).collect();
        let (rpc, thread, events) = (self.rpc.clone(), self.thread.clone(), self.events.clone());
        std::thread::spawn(move || {
            if let Ok(Err(error)) = interrupted.recv_blocking() {
                let _ = events.send_blocking(Event::Error { text: format!("Codex did not stop the turn: {error}") });
            }
            if let Err(error) = terminate(&rpc, &thread, &running) {
                let _ = events.send_blocking(Event::Error { text: format!("Codex did not stop a command: {error}") });
            }
        });
    }

    /// Translates the ACP-shaped `answer` the UI gives into the result Codex's request `request` expects.
    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        let (method, params) = self.state.asked.lock().unwrap().remove(&request.to_string()).ok_or("The agent did not ask this.")?;
        if method == "item/tool/call" {
            return visual::answer(&self.rpc, &self.state, request, &params, &answer);
        }
        if let Some(result) = mcp_tools::answer(&self.state, &params, &answer) {
            return self.rpc.respond(request, Ok(result));
        }
        self.rpc.respond(request, Ok(answer_result(&method, &params, answer)))
    }

    /// Picks the model, the effort or the mode of the next turns; a model without the picked effort falls back to its
    /// default.
    pub fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        let mut picked = self.picked.lock().unwrap();
        match option.id.as_str() {
            "model" => {
                let model = self.models.iter().find(|model| model["model"] == value).ok_or(format!("Codex has no model {value}."))?;
                if picked.model != value {
                    picked.tier = None;
                    picked.program = None;
                }
                picked.model = value.to_string();
                if !efforts(model).contains(&picked.effort) {
                    picked.effort = text(&model["defaultReasoningEffort"]);
                }
            }
            "serviceTier" | "cyberAccessProgram" | "effort" => {
                let allowed = config_options(&self.models, &picked).iter().any(|current| current.id == option.id && current.choices.iter().any(|choice| choice.value == value));
                if !allowed {
                    return Err(format!("{} is unavailable for this Codex model.", option.name));
                }
                match option.id.as_str() {
                    "serviceTier" => picked.tier = Some(value.into()),
                    "cyberAccessProgram" => picked.program = Some(value.into()),
                    _ => picked.effort = value.into(),
                }
            }
            "mode" => picked.mode = value.to_string(),
            _ => return Err(format!("Codex has no picker {}.", option.id)),
        }
        Ok(integration::options(config_options(&self.models, &picked), self.state.supervised.load(Ordering::Acquire)))
    }

    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.rpc.kill()
    }

    #[cfg(any(target_os = "linux", test, feature = "test-support"))]
    pub fn pid(&self) -> u32 {
        self.rpc.pid()
    }
}

fn initialize_params() -> Value {
    // experimentalApi: thread/backgroundTerminals/terminate, which Stop needs, is experimental in Codex 0.174.0.
    // The extension tells MCP servers, through Codex, that their apps are shown.
    let extensions = json!({apps::EXTENSION: {"mimeTypes": [apps::MIME]}});
    json!({"clientInfo": {"name": "ade", "title": "Agent", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true, "extensions": extensions}})
}

fn open_request(cwd: &str, resume: &str) -> (&'static str, Value) {
    if resume.is_empty() {
        return ("thread/start", json!({"cwd": cwd}));
    }
    // ADE keeps its own log; without excludeTurns Codex 0.174.0 sends the whole history and a deprecation notice.
    ("thread/resume", json!({"threadId": resume, "cwd": cwd, "excludeTurns": true}))
}

fn turn_params(thread: &str, input: Vec<Value>, picked: &Selection) -> Value {
    let Selection { model, effort, mode, .. } = picked;
    // Codex 0.180.0 asks no model for a summary of its reasoning unless the turn or the user's config does.
    let mut params = json!({"threadId": thread, "input": input, "summary": "auto"});
    if !model.is_empty() {
        params["model"] = json!(model);
    }
    if !effort.is_empty() {
        params["effort"] = json!(effort);
    }
    if let Some(tier) = &picked.tier {
        params["serviceTier"] = if tier == "default" { Value::Null } else { json!(tier) };
    }
    if let Some(program) = &picked.program {
        params["cyberAccessProgram"] = json!(program);
    }
    // The mode sticks to the thread, so every turn names it; its settings need the model.
    if !model.is_empty() {
        let effort = Some(effort).filter(|effort| !effort.is_empty());
        params["collaborationMode"] = json!({"mode": if mode == "plan" { "plan" } else { "default" }, "settings": {"model": model, "reasoning_effort": effort, "developer_instructions": null}});
    }
    params
}

fn interrupt_params(thread: &str, turn: &str) -> Value {
    json!({"threadId": thread, "turnId": turn})
}

fn terminate_params(thread: &str, process: &str) -> Value {
    json!({"threadId": thread, "processId": process})
}

/// Terminates the background terminals of the command items `running`. Blocks on Codex's answers. A command waiting
/// for approval has no process id in its `item/started`, so the terminals are listed to find each command's.
fn terminate(rpc: &Rpc, thread: &str, running: &HashSet<String>) -> Result<(), String> {
    if running.is_empty() {
        return Ok(());
    }
    for (_, process) in terminals(rpc, thread)?.iter().filter(|(item, _)| running.contains(item)) {
        blocking(rpc.request("thread/backgroundTerminals/terminate", terminate_params(thread, process)))?;
    }
    Ok(())
}

/// The command item and the process id of each background terminal. Blocks on Codex's answers.
fn terminals(rpc: &Rpc, thread: &str) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    let mut cursor = None;
    loop {
        let page = blocking(rpc.request("thread/backgroundTerminals/list", page_params(json!({"threadId": thread}), cursor.as_deref())))?;
        found.extend(page["data"].as_array().into_iter().flatten().map(|terminal| (text(&terminal["itemId"]), text(&terminal["processId"]))));
        let Some(next) = page["nextCursor"].as_str() else { return Ok(found) };
        cursor = Some(next.to_string());
    }
}

fn blocking(answer: async_channel::Receiver<Result<Value, String>>) -> Result<Value, String> {
    answer.recv_blocking().map_err(|_| "The agent exited before it answered.".to_string())?
}

/// Every model of `model/list`, page by page.
async fn list_models(rpc: &Rpc) -> Result<Vec<Value>, String> {
    let mut models = Vec::new();
    let mut cursor = None;
    loop {
        let page = rpc::result(rpc.request("model/list", page_params(json!({}), cursor.as_deref()))).await?;
        models.extend(page["data"].as_array().into_iter().flatten().cloned());
        let Some(next) = page["nextCursor"].as_str() else { return Ok(models) };
        cursor = Some(next.to_string());
    }
}

/// `params` of a listing request, asking for the page after `cursor` when there is one.
fn page_params(mut params: Value, cursor: Option<&str>) -> Value {
    if let Some(cursor) = cursor {
        params["cursor"] = json!(cursor);
    }
    params
}

/// What `codex app-server` says of its login without opening a thread, as the providers page shows it: the account,
/// the models and the usage limits. A step that fails leaves its part empty and says why in `failures`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// The running Codex, from `initialize`'s user agent.
    pub version: String,
    /// `account/read`'s account type, `chatgpt` or `apiKey` among others; empty when no one is signed in.
    pub account: String,
    pub email: String,
    /// The ChatGPT plan, such as `plus` or `pro`.
    pub plan: String,
    /// The ChatGPT workspace, when Codex names one.
    pub workspace: String,
    /// Codex needs a login before it can run a turn.
    pub needs_login: bool,
    /// Every model of `model/list`, as Codex lists them.
    pub models: Vec<Value>,
    /// The limits of a ChatGPT account, from `account/rateLimits/read`.
    pub limits: Option<Limits>,
    /// Each step that failed, as `method: reason`.
    pub failures: Vec<String>,
}

/// Starts `command`, `codex app-server` under an account's `CODEX_HOME`, reads its account, models and limits, and
/// stops it. Nothing logs in or refreshes a token: `account/read` asks for no refresh, and only a ChatGPT account is
/// asked for its limits. Past `deadline` Codex is stopped; what it answered by then is kept, with the wait named.
pub async fn probe(command: &[String], launch: &Launch, cwd: &str, deadline: Duration) -> Result<Probe, String> {
    probe_catalog(command, launch, cwd, deadline, true).await
}

/// A health check may read account state and usage even when catalog updates are disabled.
pub async fn probe_catalog(command: &[String], launch: &Launch, cwd: &str, deadline: Duration, catalog: bool) -> Result<Probe, String> {
    let (probed, late) = bounded_probe(command, launch, cwd, deadline, async |rpc| ask_for_status(rpc, catalog, !launch.codex_chatgpt).await).await;
    let waited = format!("Codex did not answer within {} s.", deadline.as_secs_f64());
    match probed {
        Err(_) if late => Err(waited),
        Ok(mut probe) if late => {
            probe.failures.push(waited);
            Ok(probe)
        }
        probed => probed,
    }
}

pub(super) async fn bounded_probe<T>(command: &[String], launch: &Launch, cwd: &str, deadline: Duration, run: impl AsyncFnOnce(&Rpc) -> Result<T, String>) -> (Result<T, String>, bool) {
    let (rpc, stdout) = match Rpc::spawn(command, cwd, &launch.env) {
        Ok(pair) => pair,
        Err(error) => return (Err(error), false),
    };
    let rpc = Arc::new(rpc);
    let (reader, (events, _unread)) = (rpc.clone(), async_channel::unbounded());
    std::thread::spawn(move || rpc::read(&reader, stdout, &events, |message| refuse(&reader, message)));
    let (done, finished) = std::sync::mpsc::channel::<()>();
    let late = Arc::new(AtomicBool::new(false));
    let watchdog = {
        let (rpc, late) = (rpc.clone(), late.clone());
        std::thread::spawn(move || {
            if finished.recv_timeout(deadline) == Err(RecvTimeoutError::Timeout) {
                late.store(true, Ordering::Relaxed);
            }
            rpc.kill();
        })
    };
    let result = run(&rpc).await;
    drop(done);
    let _ = watchdog.join();
    (result, late.load(Ordering::Relaxed))
}

/// Only for a user-initiated read. The decision must verify the live account
/// and credit before requesting consumption in the same app-server process.
pub async fn credit_request(command: &[String], launch: &Launch, cwd: &str, decide: impl FnOnce(&Value, &Value) -> Result<Option<String>, String>) -> Result<(Value, Value, Value), String> {
    bounded_probe(command, launch, cwd, Duration::from_secs(30), async move |rpc| {
        rpc::result(rpc.request("initialize", initialize_params())).await?;
        rpc.notify("initialized", Value::Null)?;
        let read = rpc::result(rpc.request("account/read", account_params())).await?;
        let account = &read["account"];
        if account["type"] != "chatgpt" {
            return Err("A ChatGPT login is required.".into());
        }
        let rates = rpc::result(rpc.request("account/rateLimits/read", json!({"excludeResetCreditDetails":false}))).await?;
        let outcome = if let Some(key) = decide(account, &rates)? { rpc::result(rpc.request("account/rateLimitResetCredit/consume", json!({"idempotencyKey":key}))).await? } else { Value::Null };
        Ok((account.clone(), rates, outcome))
    })
    .await
    .0
}

/// The probe's requests in order; only `initialize` failing fails the probe.
async fn ask_for_status(rpc: &Rpc, catalog: bool, read_limits: bool) -> Result<Probe, String> {
    let info = rpc::result(rpc.request("initialize", initialize_params())).await?;
    rpc.notify("initialized", Value::Null)?;
    let mut probe = Probe { version: version(&info["userAgent"]), ..Probe::default() };
    match rpc::result(rpc.request("account/read", account_params())).await {
        Ok(read) => {
            let account = &read["account"];
            (probe.account, probe.email, probe.plan, probe.workspace) = (text(&account["type"]), text(&account["email"]), text(&account["planType"]), text(&account["workspaceName"]));
            probe.needs_login = read["requiresOpenaiAuth"] == true && account.is_null();
        }
        Err(error) => probe.failures.push(format!("account/read: {error}")),
    }
    if catalog {
        match list_models(rpc).await {
            Ok(models) => probe.models = models,
            Err(error) => probe.failures.push(format!("model/list: {error}")),
        }
    }
    if read_limits && probe.account == "chatgpt" {
        match rpc::result(rpc.request("account/rateLimits/read", rate_limits_params())).await {
            Ok(read) => probe.limits = Some(limits(&read["rateLimits"])),
            Err(error) => probe.failures.push(format!("account/rateLimits/read: {error}")),
        }
    }
    Ok(probe)
}

/// `account/read` without a token refresh: the probe reads only what the login keeps.
fn account_params() -> Value {
    json!({"refreshToken": false})
}

/// `account/rateLimits/read` as a background poll, without the reset-credit details that take a request of their own.
fn rate_limits_params() -> Value {
    json!({"excludeResetCreditDetails": true})
}

/// A message Codex sends a probe, which opened no thread: a request gets an error, a notification is dropped.
fn refuse(rpc: &Rpc, message: &Value) -> Option<Event> {
    if let Some(id) = message.get("id") {
        let _ = rpc.respond(id, Err((METHOD_NOT_FOUND, format!("Agent does not handle {} while it checks the login", text(&message["method"])))));
    }
    None
}

/// The `turn/completed` turn with id `id`; a turn left over from before is skipped.
async fn wait_for(ended: &async_channel::Receiver<Value>, id: &str) -> Result<Value, String> {
    loop {
        let turn = ended.recv().await.map_err(|_| "The agent exited before the turn ended.".to_string())?;
        if turn["id"] == id {
            return Ok(turn);
        }
    }
}

/// A completed turn's status as ACP's stop reason. A failed turn already showed its `error` notification.
fn stop_reason(turn: &Value) -> String {
    match turn["status"].as_str() {
        Some("completed") => "end_turn",
        Some("interrupted") => "cancelled",
        _ => "error",
    }
    .to_string()
}

/// The version in `initialize`'s user agent, such as `ade/0.174.0 (Mac OS 15.5; arm64) ...`: the running Codex.
fn version(user_agent: &Value) -> String {
    let after_name = user_agent.as_str().and_then(|agent| agent.split_once('/')).map_or("", |(_, rest)| rest);
    after_name.split_whitespace().next().unwrap_or_default().to_string()
}

fn supports_sample(version: &str) -> bool {
    let mut parts = version.split('.');
    matches!((parts.next().and_then(|s| s.parse::<u32>().ok()), parts.next().and_then(|s| s.parse::<u32>().ok())), (Some(0), Some(165..)) | (Some(1..), Some(_)))
}

/// One message from Codex: what the thread shows becomes an event, a request it cannot answer gets an error.
fn handle(rpc: &Rpc, state: &State, message: &Value) -> Option<Event> {
    let method = message["method"].as_str().unwrap_or_default();
    let params = &message["params"];
    let Some(id) = message.get("id") else {
        return apply_notification(state, method, params);
    };
    state.produced.store(true, Ordering::Release);
    let event = match method {
        "item/tool/call" => return visual::request(rpc, state, id, params),
        "item/commandExecution/requestApproval" => command_approval(id, params),
        "item/fileChange/requestApproval" => file_approval(id, params, &state.changes.lock().unwrap()),
        "item/permissions/requestApproval" => permissions_approval(id, params),
        "item/tool/requestUserInput" => user_questions(id, params),
        "mcpServer/elicitation/request" if params["mode"] == "form" => match mcp_tools::request(rpc, state, id, params) {
            Ok(card) => card?,
            Err(()) => integration::form(id, params),
        },
        "mcpServer/elicitation/request" => {
            let _ = rpc.respond(id, Ok(json!({"action":"cancel"})));
            return None;
        }
        _ => {
            eprintln!("ade: refused Codex's request {method}");
            let _ = rpc.respond(id, Err((METHOD_NOT_FOUND, format!("Agent does not handle {method}"))));
            return None;
        }
    };
    state.asked.lock().unwrap().insert(id.to_string(), (method.to_string(), params.clone()));
    Some(event)
}

/// The `codexErrorInfo` of an `error` that ends a turn on a used-up plan or spend limit, where another account can go
/// on. `rateLimitExceeded` is left out: Codex retries it, and a request rate is not a plan's allowance.
pub const QUOTA_ERRORS: [&str; 5] = ["usageLimitExceeded", "apiKeySpendLimitExceeded", "projectSpendLimitExceeded", "organizationSpendLimitExceeded", "gatewaySpendLimitExceeded"];

/// Codex reports a subscription window only when it has a percentage and a length or reset.
pub fn limits(snapshot: &Value) -> Limits {
    let windows = [&snapshot["primary"], &snapshot["secondary"]]
        .into_iter()
        .filter(|window| window["windowDurationMins"].as_u64().unwrap_or_default() > 0 || window["resetsAt"].as_u64().unwrap_or_default() > 0)
        .filter_map(|window| {
            Some(Limit {
                window: crate::event::window(window["windowDurationMins"].as_u64().unwrap_or_default()),
                used: window["usedPercent"].as_f64()?,
                resets_at: window["resetsAt"].as_u64().unwrap_or_default(),
            })
        })
        .collect();
    let credits = &snapshot["credits"];
    let credits = if credits["unlimited"] == true {
        "unlimited".to_string()
    } else if credits["hasCredits"] == true {
        text(&credits["balance"])
    } else {
        String::new()
    };
    Limits { windows, credits, reached: !snapshot["rateLimitReachedType"].is_null() }
}

/// A notification of the session's thread as an event, keeping what later messages need in `state`.
fn apply_notification(state: &State, method: &str, params: &Value) -> Option<Event> {
    if params["threadId"].as_str().is_some_and(|thread| state.thread.get().is_some_and(|ours| ours != thread)) {
        return None;
    }
    if state.visual.is_some()
        && let Some(thread) = state.thread.get()
        && params["threadId"] == thread.as_str()
    {
        let turn = params["turn"]["id"].as_str().filter(|id| !id.is_empty());
        match method {
            "turn/started" => *state.visual_turn.lock().unwrap() = turn.map(String::from),
            "turn/completed" => {
                let mut active = state.visual_turn.lock().unwrap();
                if active.as_deref() == turn {
                    *active = None;
                }
            }
            _ => {}
        }
    }
    if method.starts_with("item/") && params["item"]["type"] != "userMessage" {
        state.produced.store(true, Ordering::Release);
    }
    Some(match method {
        "item/agentMessage/delta" | "item/plan/delta" => Event::AgentText { text: text(&params["delta"]) },
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => Event::Thought { text: text(&params["delta"]) },
        "item/reasoning/summaryPartAdded" if params["summaryIndex"].as_u64().is_some_and(|index| index > 0) => Event::Thought { text: "\n\n".into() },
        "item/started" => {
            let item = &params["item"];
            if item["type"] == "fileChange" {
                state.changes.lock().unwrap().insert(text(&item["id"]), changes_content(&item["changes"]));
            }
            if item["type"] == "commandExecution" {
                state.commands.lock().unwrap().insert(text(&item["id"]), (text(&params["turnId"]), text(&item["processId"])));
                state.background_changed();
            }
            tool_call(&if sound::made(item) { sound::plain(item) } else { item.clone() })?
        }
        "item/completed" => {
            let item = &params["item"];
            state.changes.lock().unwrap().remove(&text(&item["id"]));
            if item["type"] == "fileChange" && item["status"] == "completed" {
                for write in item["changes"].as_array().into_iter().flatten().flat_map(writes) {
                    let _ = state.events.send_blocking(write);
                }
            }
            if state.commands.lock().unwrap().remove(&text(&item["id"])).is_some() {
                state.background_changed();
            }
            state.tails.lock().unwrap().remove(&text(&item["id"]));
            if item["type"] == "imageGeneration" {
                return Some(integration::image(item));
            }
            if sound::made(item) {
                return sound::completed(state, item);
            }
            tool_update(item)?
        }
        "item/commandExecution/outputDelta" => show_output(&state.tails, &state.events, text(&params["itemId"]), params["delta"].as_str().unwrap_or_default())?,
        "item/fileChange/patchUpdated" => {
            let content = changes_content(&params["changes"]);
            state.changes.lock().unwrap().insert(text(&params["itemId"]), content.clone());
            Event::ToolUpdate { id: text(&params["itemId"]), status: None, title: None, content: Some(content), output: None, input: None }
        }
        "turn/plan/updated" => {
            Event::Plan { entries: params["plan"].as_array().into_iter().flatten().map(|step| PlanEntry { content: text(&step["step"]), status: status(&step["status"]) }).collect() }
        }
        // An account Codex has no limits for yet reports empty windows on every turn.
        "account/rateLimits/updated" if state.managed_chatgpt => return None,
        "account/rateLimits/updated" => match limits(&params["rateLimits"]) {
            limits if limits == Limits::default() => return None,
            limits => {
                state.limits.lock().unwrap().clone_from(&limits);
                Event::Limits { limits }
            }
        },
        "thread/tokenUsage/updated" => {
            let usage = &params["tokenUsage"];
            add_tokens(state.tokens.lock().unwrap().entry(text(&params["turnId"])).or_default(), &usage["last"]);
            Event::Usage { used: usage["last"]["totalTokens"].as_u64().unwrap_or_default(), size: usage["modelContextWindow"].as_u64().unwrap_or_default(), cost: None }
        }
        "turn/completed" => {
            let _ = state.ended.try_send(params["turn"].clone());
            return None;
        }
        "serverRequest/resolved" => {
            state.asked.lock().unwrap().remove(&params["requestId"].to_string())?;
            Event::Answered { request: params["requestId"].clone(), answer: Value::Null }
        }
        "thread/name/updated" => Event::Title { title: params["threadName"].as_str()?.to_string() },
        "thread/compacted" => Event::Compacted,
        "error" if params["willRetry"] == true => Event::Notice { text: text(&params["error"]["message"]) },
        "error" => {
            // A managed ChatGPT connection reports no windows, so its reached limit names none.
            if params["error"]["codexErrorInfo"].as_str().is_some_and(|info| QUOTA_ERRORS.contains(&info)) {
                let reached = Limits { reached: true, ..state.limits.lock().unwrap().clone() };
                let _ = state.events.send_blocking(Event::Limits { limits: reached });
            }
            Event::Error { text: text(&params["error"]["message"]) }
        }
        "warning" => Event::Notice { text: text(&params["message"]) },
        "configWarning" | "deprecationNotice" => Event::Notice { text: [&params["summary"], &params["details"]].into_iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n") },
        _ => return None,
    })
}

/// Adds one request's `TokenUsageBreakdown` to a turn's tokens. Codex counts cached tokens inside `inputTokens`;
/// `Tokens::input` is the new input only.
fn add_tokens(turn: &mut Tokens, last: &Value) {
    let count = |key: &str| last[key].as_u64().unwrap_or_default();
    turn.input += count("inputTokens").saturating_sub(count("cachedInputTokens"));
    turn.cached += count("cachedInputTokens");
    turn.output += count("outputTokens");
    turn.total += count("totalTokens");
}

/// Adds `delta` to the output of the running command `item`: its new tail, or None while one shown just now holds it back.
pub(super) fn show_output(tails: &Arc<Mutex<HashMap<String, Tail>>>, events: &async_channel::Sender<Event>, item: String, delta: &str) -> Option<Event> {
    let mut running = tails.lock().unwrap();
    let tail = running.entry(item.clone()).or_default();
    tail.text.push_str(delta);
    keep_tail(&mut tail.text);
    if let Some(shown) = tail.shown
        && shown.elapsed() < TAIL_EVERY
    {
        if !tail.held {
            tail.held = true;
            show_later(tails.clone(), events.clone(), item, shown + TAIL_EVERY);
        }
        return None;
    }
    tail.shown = Some(Instant::now());
    tail.held = false;
    Some(tail_update(&item, &tail.text))
}

/// Shows the tail of `item` at `at` if output is still held back then; `item/completed` removing the tail cancels it.
fn show_later(tails: Arc<Mutex<HashMap<String, Tail>>>, events: async_channel::Sender<Event>, item: String, at: Instant) {
    std::thread::spawn(move || {
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        let mut tails = tails.lock().unwrap();
        let Some(tail) = tails.get_mut(&item).filter(|tail| tail.held) else { return };
        tail.held = false;
        tail.shown = Some(Instant::now());
        // Sent under the lock, so it cannot land after the item's completed update.
        let _ = events.send_blocking(tail_update(&item, &tail.text));
    });
}

fn tail_update(item: &str, tail: &str) -> Event {
    Event::ToolUpdate { id: item.to_string(), status: None, title: None, content: Some(vec![content_text(tail)]), output: None, input: None }
}

/// Cuts `tail` to its last `TAIL` bytes, from the start of a line when one begins in them.
fn keep_tail(tail: &mut String) {
    if tail.len() <= TAIL {
        return;
    }
    let cut = tail.ceil_char_boundary(tail.len() - TAIL);
    let line = tail[cut..].find('\n').map(|newline| cut + newline + 1).filter(|&start| start < tail.len());
    tail.drain(..line.unwrap_or(cut));
}

fn command_approval(request: &Value, params: &Value) -> Event {
    let command = params["command"].as_str();
    let title = match (params["reason"].as_str(), command, params["networkApprovalContext"]["host"].as_str()) {
        (Some(reason), _, _) => reason.to_string(),
        (None, Some(command), _) => format!("Run {command}"),
        (None, None, Some(host)) => format!("Allow network access to {host}"),
        (None, None, None) => "Run a command".to_string(),
    };
    let tool = json!({"toolCallId": params["itemId"], "rawInput": {"command": command}});
    Event::Permission { request: request.clone(), title, options: approval_options("Allow this command for the session"), tool }
}

/// A file approval with the diffs of its item. `grantRoot` asks to write anywhere under a directory for the session.
fn file_approval(request: &Value, params: &Value, changes: &HashMap<String, Vec<Value>>) -> Event {
    let content = changes.get(&text(&params["itemId"])).cloned().unwrap_or_default();
    let paths: Vec<&str> = content.iter().filter_map(|diff| diff["path"].as_str()).collect();
    let title = params["reason"].as_str().map_or_else(|| format!("Edit {}", paths.join(", ")), String::from);
    let (title, session) = match params["grantRoot"].as_str() {
        Some(root) => (format!("{title}, and write anywhere under {root} for the session"), format!("Allow writes under {root} for the session")),
        None => (title, "Allow these files for the session".to_string()),
    };
    Event::Permission { request: request.clone(), title, options: approval_options(&session), tool: json!({"toolCallId": params["itemId"], "content": content}) }
}

/// A request for more sandbox access: the paths it reads or writes and the network.
fn permissions_approval(request: &Value, params: &Value) -> Event {
    let permissions = &params["permissions"];
    let file_system = &permissions["fileSystem"];
    let mut wants = Vec::new();
    for access in ["read", "write"] {
        for path in file_system[access].as_array().into_iter().flatten() {
            wants.push(format!("{access} {}", text(path)));
        }
    }
    for entry in file_system["entries"].as_array().into_iter().flatten() {
        let path = &entry["path"];
        wants.push(format!("{} {}", text(&entry["access"]), path["path"].as_str().or(path["pattern"].as_str()).unwrap_or("a special path")));
    }
    if permissions["network"]["enabled"] == true {
        wants.push("network access".into());
    }
    let wants = if wants.is_empty() { "more access".to_string() } else { wants.join(", ") };
    let title = params["reason"].as_str().map_or_else(|| format!("Allow {wants}"), |reason| format!("{reason} ({wants})"));
    Event::Permission { request: request.clone(), title, options: approval_options("Allow for the session"), tool: json!({"toolCallId": params["itemId"], "rawInput": permissions}) }
}

/// Codex's questions as one form: each question a field with its options as choices, and a `<id>_typed` field when
/// it takes an answer of its own.
fn user_questions(request: &Value, params: &Value) -> Event {
    let questions = params["questions"].as_array().cloned().unwrap_or_default();
    let mut properties = Map::new();
    let order: Vec<String> = questions.iter().map(|question| text(&question["id"])).collect();
    for question in &questions {
        let id = text(&question["id"]);
        // writeOnly marks a secret: the composer masks it and the session stores a placeholder for it.
        let typed = if question["isSecret"] == true { json!({"type": "string", "writeOnly": true}) } else { json!({"type": "string"}) };
        let mut field = typed.clone();
        field["title"] = question["header"].clone();
        field["description"] = question["question"].clone();
        if let Some(options) = question["options"].as_array() {
            let choices: Vec<Value> = options.iter().map(|option| json!({"const": option["label"], "title": option["label"], "description": option["description"]})).collect();
            field["oneOf"] = json!(choices);
            if question["isOther"] == true {
                properties.insert(format!("{id}_typed"), typed);
            }
        }
        properties.insert(id, field);
    }
    let message = match questions.as_slice() {
        [only] => text(&only["question"]),
        _ => format!("Codex asks {} questions.", questions.len()),
    };
    Event::Question { request: request.clone(), message, schema: json!({"type": "object", "properties": properties, (rpc::FIELD_ORDER): order}) }
}

/// The result Codex's request `method` with `params` expects for the UI's ACP-shaped `answer`.
fn answer_result(method: &str, params: &Value, answer: Value) -> Value {
    let decision = answer["outcome"]["optionId"].as_str().unwrap_or("cancel");
    match method {
        "mcpServer/elicitation/request" => integration::answer(params, answer),
        "item/tool/requestUserInput" => json!({"answers": user_answers(&params["questions"], &answer)}),
        "item/permissions/requestApproval" if decision == "accept" => json!({"permissions": params["permissions"], "scope": "turn"}),
        "item/permissions/requestApproval" if decision == "acceptForSession" => json!({"permissions": params["permissions"], "scope": "session"}),
        "item/permissions/requestApproval" => json!({"permissions": {}}),
        _ => json!({"decision": decision}),
    }
}

/// The answers of an accepted form by question id: the picked choice and the typed answer; none when not accepted.
fn user_answers(questions: &Value, answer: &Value) -> Map<String, Value> {
    let mut answers = Map::new();
    if answer["action"] != "accept" {
        return answers;
    }
    let content = &answer["content"];
    for question in questions.as_array().into_iter().flatten() {
        let id = text(&question["id"]);
        let given: Vec<&str> = [&content[id.as_str()], &content[format!("{id}_typed").as_str()]].into_iter().filter_map(Value::as_str).filter(|given| !given.is_empty()).collect();
        answers.insert(id, json!({"answers": given}));
    }
    answers
}

/// The decisions Codex takes for an approval, as ACP permission options whose id is the decision itself.
fn approval_options(for_session: &str) -> Vec<PermissionOption> {
    let option = |id: &str, name: &str, kind: &str| PermissionOption { id: id.into(), name: name.into(), kind: kind.into() };
    vec![option("accept", "Allow", "allow_once"), option("acceptForSession", for_session, "allow_always"), option("decline", "Deny", "reject_once")]
}

/// Codex's collaboration modes, `ModeKind` of its schema. Its "default" is "code" here: the composer reads "default" as
/// Claude's ask-before-acting mode, while Codex's approvals come from its approval policy, not from this mode.
const MODES: [(&str, &str, &str); 2] = [("code", "Default", "Work on the task; approvals follow Codex's approval policy."), ("plan", "Plan", "")];

fn audio_model(model: &Value) -> bool {
    model["inputModalities"].as_array().is_some_and(|m| m.iter().any(|input| input == "audio"))
}

/// Managed ChatGPT sessions do not expose native audio, even if a model claims it.
/// If account/read fails the existing dictation path remains available.
fn restrict_audio(models: &mut [Value], account: &Value) {
    if account["account"]["type"] != "apiKey" {
        for model in models {
            if let Some(inputs) = model.get_mut("inputModalities").and_then(Value::as_array_mut) {
                inputs.retain(|input| input != "audio");
            }
        }
    }
}

/// The mode, model and effort pickers: Codex's modes, the listed models, and the efforts the picked model supports.
fn config_options(models: &[Value], picked: &Selection) -> Vec<ConfigOption> {
    let Selection { model, effort, mode, .. } = picked;
    let modes = MODES.iter().map(|(value, name, description)| Choice { value: value.to_string(), name: name.to_string(), description: description.to_string(), audio_input: None }).collect();
    let mut options = vec![ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: mode.clone(), choices: modes, via_mode: false, mode_revision: None }];
    let listed = models.iter().filter(|listed| listed["hidden"] != true || listed["model"] == model.as_str());
    let choices: Vec<Choice> =
        listed.map(|listed| Choice { value: text(&listed["model"]), name: text(&listed["displayName"]), description: String::new(), audio_input: audio_model(listed).then_some(true) }).collect();
    if !choices.is_empty() {
        options.push(ConfigOption { id: "model".into(), name: "Model".into(), category: "model".into(), current: model.clone(), choices, via_mode: false, mode_revision: None });
    }
    let Some(active) = models.iter().find(|listed| listed["model"] == model.as_str()) else { return options };
    let supported = efforts(active);
    if !supported.is_empty() {
        let choices =
            supported.into_iter().map(|value| Choice { name: if value == "persistent" { "Persistent".into() } else { value.clone() }, value, description: String::new(), audio_input: None }).collect();
        options.push(ConfigOption { id: "effort".into(), name: "Effort".into(), category: "thought_level".into(), current: effort.clone(), choices, via_mode: false, mode_revision: None });
    }
    // A provider can expose different options to two accounts on the same model.
    // Use this session's catalog and never carry a paid tier into a different model.
    let choice = |value: &str, name: &str| Choice { value: value.into(), name: name.into(), description: String::new(), audio_input: None };
    let mut tiers = vec![choice("default", "Standard")];
    let entries = active["serviceTiers"].as_array().filter(|rows| !rows.is_empty()).or_else(|| active["additionalSpeedTiers"].as_array());
    for row in entries.into_iter().flatten() {
        let Some(id) = row["id"].as_str().or_else(|| row.as_str()) else { continue };
        if id.is_empty() || tiers.iter().any(|item| item.value == id) {
            continue;
        }
        let mut item = choice(
            id,
            row["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(match id {
                "fast" => "Fast",
                "ultrafast" => "Ultrafast",
                _ => id,
            }),
        );
        item.description = if id == "ultrafast" { "Even faster, more expensive".into() } else { text(&row["description"]) };
        tiers.push(item);
    }
    if tiers.len() > 1 {
        let default = active["defaultServiceTier"].as_str().filter(|id| tiers.iter().any(|tier| tier.value == *id)).unwrap_or("default");
        options.push(ConfigOption {
            id: "serviceTier".into(),
            name: "Service Tier".into(),
            category: "other".into(),
            current: picked.tier.clone().unwrap_or_else(|| default.into()),
            choices: tiers,
            ..Default::default()
        });
    }
    let advertised = &active["availableAccessPrograms"]["cyber"];
    let choices: Vec<_> = [("standard", "Standard"), ("daybreakBlue", "Daybreak Blue"), ("daybreakRed", "Daybreak Red")]
        .into_iter()
        .filter(|(id, _)| advertised.as_array().is_some_and(|values| values.iter().any(|value| value == id)))
        .map(|(id, name)| choice(id, name))
        .collect();
    if choices.len() > 1 && choices[0].value == "standard" {
        options.push(ConfigOption {
            id: "cyberAccessProgram".into(),
            name: "Cyber Access".into(),
            category: "other".into(),
            current: picked.program.clone().unwrap_or_else(|| "standard".into()),
            choices,
            ..Default::default()
        });
    }
    options
}

fn efforts(model: &Value) -> Vec<String> {
    model["supportedReasoningEfforts"].as_array().into_iter().flatten().map(|effort| text(&effort["reasoningEffort"])).collect()
}

/// The ACP tool kind of a Codex item type; None for messages, reasoning and the other items that are not tools.
fn tool_kind(item_type: &str) -> Option<&'static str> {
    Some(match item_type {
        "commandExecution" => "execute",
        "fileChange" => "edit",
        "mcpToolCall" | "dynamicToolCall" => "other",
        "webSearch" => "fetch",
        _ => return None,
    })
}

/// A tool item Codex started, as an ACP tool call.
fn tool_call(item: &Value) -> Option<Event> {
    let item_type = item["type"].as_str()?;
    let kind = tool_kind(item_type)?;
    let (title, input, content) = match item_type {
        "commandExecution" => (text(&item["command"]), json!({"command": item["command"]}), Vec::new()),
        "fileChange" => {
            let paths: Vec<String> = item["changes"].as_array().into_iter().flatten().map(|change| text(&change["path"])).collect();
            (format!("Edit {}", paths.join(", ")), Value::Null, changes_content(&item["changes"]))
        }
        "mcpToolCall" => (format!("{}.{}", text(&item["server"]), text(&item["tool"])), item["arguments"].clone(), Vec::new()),
        "webSearch" => (format!("Search {}", text(&item["query"])), json!({"query": item["query"]}), Vec::new()),
        _ => (text(&item["tool"]), item["arguments"].clone(), Vec::new()),
    };
    let status = item.get("status").map_or_else(|| "in_progress".into(), status);
    Some(Event::ToolCall { id: text(&item["id"]), title, kind: kind.into(), status, input, content, locations: Vec::new(), parent: String::new() })
}

/// A finished tool item: its status, its output and the exit code of a command.
fn tool_update(item: &Value) -> Option<Event> {
    let item_type = item["type"].as_str()?;
    tool_kind(item_type)?;
    let (content, output) = match item_type {
        "commandExecution" => (item["aggregatedOutput"].as_str().map(|output| vec![content_text(output)]), Some(json!({"exitCode": item["exitCode"]}))),
        "mcpToolCall" => (
            item["result"]["content"].as_array().map(|blocks| blocks.iter().map(|block| json!({"type": "content", "content": block})).collect()),
            item.get("error").filter(|error| !error.is_null()).cloned(),
        ),
        _ => (None, None),
    };
    let status = item.get("status").map_or_else(|| "completed".into(), status);
    Some(Event::ToolUpdate { id: text(&item["id"]), status: Some(status), title: None, content, output, input: None })
}

/// Codex's item and step statuses in ACP's words.
fn status(value: &Value) -> String {
    match value.as_str().unwrap_or_default() {
        "inProgress" => "in_progress",
        "failed" | "declined" => "failed",
        other => other,
    }
    .to_string()
}

/// An ACP prompt block as a Codex `UserInput`: text and files as text, images as data URLs.
fn user_input(block: &Value) -> Value {
    match block["type"].as_str().unwrap_or_default() {
        "audio" => json!({"type":"localAudio","path":text(&block["uri"]).trim_start_matches("file://")}),
        "image" => json!({"type": "image", "url": format!("data:{};base64,{}", text(&block["mimeType"]), text(&block["data"]))}),
        "resource" => json!({"type": "text", "text": format!("{}\n\n{}", text(&block["resource"]["uri"]), text(&block["resource"]["text"]))}),
        "resource_link" => json!({"type": "text", "text": text(&block["uri"]).trim_start_matches("file://")}),
        _ => json!({"type": "text", "text": block["text"]}),
    }
}

fn changes_content(changes: &Value) -> Vec<Value> {
    changes.as_array().into_iter().flatten().map(change_content).collect()
}

/// A file change as an ACP diff. Codex sends an added or deleted file's whole text and an update as a unified diff.
fn change_content(change: &Value) -> Value {
    let diff = change["diff"].as_str().unwrap_or_default();
    let (old, new) = match change["kind"]["type"].as_str() {
        Some("add") => (String::new(), diff.to_string()),
        Some("delete") => (diff.to_string(), String::new()),
        _ => hunk_texts(diff),
    };
    json!({"type": "diff", "path": change["path"], "oldText": old, "newText": new})
}

/// An applied file change as the agent's writes, the agent marks of the review. A deleted file has no lines to mark.
fn writes(change: &Value) -> Vec<Event> {
    let path = PathBuf::from(change["kind"]["move_path"].as_str().map_or_else(|| text(&change["path"]), str::to_string));
    // The review's root is canonical (`/private/var` on macOS), so the path must be too.
    let path = crate::workspace::canonicalize(&path).unwrap_or(path);
    let diff = change["diff"].as_str().unwrap_or_default();
    match change["kind"]["type"].as_str() {
        Some("add") => vec![Event::Wrote { path: path.to_string_lossy().into_owned(), first: 0, removed: 0, added: diff.lines().count(), hashes: crate::review::line_hashes(diff.lines()) }],
        Some("delete") => Vec::new(),
        _ => crate::review::patched(&path, diff),
    }
}

/// The old and the new side of a unified diff's hunks; the lines before the first `@@` are headers.
pub(super) fn hunk_texts(diff: &str) -> (String, String) {
    let (mut old, mut new) = (String::new(), String::new());
    let mut in_hunk = false;
    for line in diff.split_inclusive('\n') {
        if line.starts_with("@@") {
            in_hunk = true;
        } else if !in_hunk {
            continue;
        } else if let Some(added) = line.strip_prefix('+') {
            new.push_str(added);
        } else if let Some(removed) = line.strip_prefix('-') {
            old.push_str(removed);
        } else if let Some(kept) = line.strip_prefix(' ') {
            old.push_str(kept);
            new.push_str(kept);
        }
    }
    (old, new)
}

pub(super) fn content_text(text: &str) -> Value {
    json!({"type": "content", "content": {"type": "text", "text": text}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::tests::block_on;
    use std::collections::HashSet;
    use std::path::Path;

    /// A real `codex app-server` session, both directions: `> ` lines ADE wrote, `< ` lines Codex wrote.
    const TRANSCRIPT: &str = include_str!("../../../tests/codex-transcript.jsonl");

    #[test]
    fn background_commands_are_named_by_their_process_until_they_end() {
        let (rpc, _) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let (events, received) = async_channel::unbounded();
        let (state, _ended) = State::new(events);
        state.thread.set("th".into()).unwrap();
        let item = |method: &str, id: &str, process: Value| {
            let message = json!({"method": method, "params": {"threadId": "th", "turnId": "t1", "item": {"type": "commandExecution", "id": id, "command": "sleep 9", "processId": process}}});
            handle(&rpc, &state, &message);
            std::iter::from_fn(|| received.try_recv().ok()).last()
        };
        let running = |ids: &[&str]| Some(Event::Background { running: ids.iter().map(|id| id.to_string()).collect() });
        assert_eq!(item("item/started", "a", json!("4242")), running(&["4242"]));
        assert_eq!(item("item/started", "b", Value::Null), running(&["4242"]), "approved, its process is not known yet");
        assert_eq!(item("item/completed", "a", json!("4242")), running(&[]));
        state.name_processes(vec![("b".into(), "4243".into()), ("gone".into(), "1".into())]);
        assert_eq!(received.try_recv().ok(), running(&["4243"]));
        assert_eq!(item("item/completed", "b", json!("4243")), running(&[]));
        rpc.kill();
    }

    #[test]
    fn codex_questions_keep_their_order() {
        let questions = json!({"questions": [
            {"id": "scope", "question": "How far?", "isOther": true, "options": [{"label": "All", "description": ""}]},
            {"id": "name", "question": "Which name?"},
        ]});
        let Event::Question { schema, .. } = user_questions(&json!(1), &questions) else { panic!("a question") };
        assert_eq!(schema[rpc::FIELD_ORDER], json!(["scope", "name"]));
    }

    #[test]
    fn a_server_of_agents_own_keeps_its_secrets_in_env_and_may_wait_for_the_person() {
        let own = json!({"name": "ade-pull-requests", "command": "/agent", "args": ["--pull-request-mcp"], "env": [{"name": "SOCKET", "value": "/s"}, {"name": "TOKEN", "value": "t"}]});
        assert_eq!(stdio_server(&own), json!({"command": "/agent", "args": ["--pull-request-mcp"], "env": {"SOCKET": "/s", "TOKEN": "t"}, "tool_timeout_sec": 3600}));
        assert_eq!(stdio_server(&json!({"command": "x", "args": [], "env": []})), json!({"command": "x", "args": []}));
    }

    fn lines(transcript: &str) -> impl Iterator<Item = (&str, Value)> {
        transcript.lines().map(|line| {
            let (direction, json) = line.split_once(' ').expect("a direction, a space, a message");
            (direction, serde_json::from_str(json).expect("a JSON message"))
        })
    }

    /// The events of Codex's side of `transcript`, on the thread its `thread/start` answer names. ADE's answers to
    /// Codex's requests close them, as `Codex::answer` does.
    fn events(transcript: &str) -> Vec<Event> {
        let (rpc, _) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let (state, _ended) = State::new(quiet());
        let thread = lines(transcript).find_map(|(_, message)| message["result"]["thread"]["id"].as_str().map(String::from)).expect("a thread/start answer");
        state.thread.set(thread).unwrap();
        let mut events = Vec::new();
        for (direction, message) in lines(transcript) {
            if direction == ">" {
                if message.get("method").is_none() {
                    state.asked.lock().unwrap().remove(&message["id"].to_string());
                }
                continue;
            }
            if let Some(incoming) = rpc.route(message) {
                events.extend(handle(&rpc, &state, &incoming));
            }
        }
        rpc.kill();
        events
    }

    /// An event sender whose events nobody reads.
    fn quiet() -> async_channel::Sender<Event> {
        async_channel::unbounded().0
    }

    fn expected() -> Vec<Event> {
        include_str!("../../../tests/codex-events.jsonl").lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    #[test]
    fn a_recorded_transcript_becomes_the_expected_events() {
        assert_eq!(events(TRANSCRIPT), expected());
    }

    /// Codex 0.174.0 `app-server`: a command approved with escalated access runs on, Stop, and ADE's terminate of its
    /// background terminal; recorded by `record_a_stop_transcript`.
    const STOP_TRANSCRIPT: &str = include_str!("../../../tests/codex-stop-transcript.jsonl");

    /// Codex 0.175.0 `app-server`: one turn in plan mode, whose plan streams as a plan item; recorded by
    /// `record_a_plan_transcript`.
    const PLAN_TRANSCRIPT: &str = include_str!("../../../tests/codex-plan-transcript.jsonl");

    /// Codex 0.177.0 `app-server`: the usage limits of a ChatGPT account, its `account/rateLimits/read` answer of
    /// 2026-12-11 as the `account/rateLimits/updated` Codex sends on every turn.
    const LIMITS_TRANSCRIPT: &str = include_str!("../../../tests/codex-limits-transcript.jsonl");

    /// A fake `codex app-server` for the probe: it appends each line it reads to `log`, answers `initialize`, reads
    /// `initialized`, then answers each next request with one of `answers` in turn (`"result":…` or `"error":…`), and
    /// waits.
    fn probe_server(log: &Path, answers: &[&str]) -> Vec<String> {
        let keep = format!(r#"read -r line; printf '%s\n' "$line" >> '{}';"#, log.display());
        let mut script = vec![format!(r#"{keep} echo '{{"id":1,"result":{{"userAgent":"ade/0.179.0 (Mac OS 27.3; arm64)"}}}}';"#), keep.clone()];
        script.extend(answers.iter().enumerate().map(|(index, answer)| format!(r#"{keep} echo '{{"id":{},{answer}}}';"#, index + 2)));
        script.push("exec sleep 60".into());
        vec!["sh".into(), "-c".into(), script.join(" ")]
    }

    /// The methods and params the fake server read, in order.
    fn read_by(log: &Path) -> Vec<(String, Value)> {
        let read = std::fs::read_to_string(log).unwrap();
        read.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).map(|message| (text(&message["method"]), message["params"].clone())).collect()
    }

    fn probe_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-codex-probe-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_probe_reads_the_account_the_models_and_the_limits() {
        let dir = probe_dir("chatgpt");
        let log = dir.join("read.jsonl");
        let answers = [
            r#""result":{"account":{"type":"chatgpt","email":"dev@example.test","planType":"plus","workspaceName":null},"requiresOpenaiAuth":true}"#,
            r#""result":{"data":[{"id":"m","model":"m","displayName":"M","description":"","hidden":false,"isDefault":true,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"medium","description":""}]}],"nextCursor":null}"#,
            r#""result":{"rateLimits":{"primary":{"usedPercent":40,"windowDurationMins":300,"resetsAt":1798876275},"secondary":null,"credits":null,"rateLimitReachedType":null}}"#,
        ];
        let probed = block_on(probe(&probe_server(&log, &answers), &Launch::default(), ".", Duration::from_secs(20))).unwrap();
        assert_eq!((probed.version.as_str(), probed.account.as_str(), probed.email.as_str(), probed.plan.as_str(), probed.needs_login), ("0.179.0", "chatgpt", "dev@example.test", "plus", false));
        assert_eq!(probed.models.iter().map(|model| text(&model["model"])).collect::<Vec<_>>(), ["m"]);
        assert_eq!(probed.limits.unwrap().windows, [Limit { window: "5h".into(), used: 40., resets_at: 1798876275 }]);
        assert!(probed.failures.is_empty(), "{:?}", probed.failures);
        let read = read_by(&log);
        let methods: Vec<&str> = read.iter().map(|(method, _)| method.as_str()).collect();
        assert_eq!(methods, ["initialize", "initialized", "account/read", "model/list", "account/rateLimits/read"]);
        assert_eq!(read[2].1, json!({"refreshToken": false}), "the probe never refreshes a token");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `codex app-server generate-json-schema --experimental` of codex-cli 0.180.0, the bundle of every type; the weekly
    /// `codex-schema` workflow fails when the newest Codex prints another. The transcripts were recorded on 0.174.0 to
    /// 0.177.0, so their messages are checked against the newer schema too; what changed from 0.177.0, and why the
    /// adapter needs none of it, is in `plans/ade-t3-evidence/providers.md`.
    const SCHEMA: &str = include_str!("../../../tests/codex-schema.json");

    /// The definition `name` of the committed schema, at its top level or under `v2`.
    fn definition<'a>(root: &'a Value, name: &str) -> Option<&'a Value> {
        root["definitions"].get(name).or_else(|| root["definitions"]["v2"].get(name))
    }

    /// Checks the adapter against the committed schema, so a protocol change fails here: every message of the
    /// transcript, every request and answer the adapter builds, and every method it matches on.
    #[test]
    fn the_adapter_speaks_the_committed_codex_schema() {
        let root: Value = serde_json::from_str(SCHEMA).unwrap();
        let schemas = |name: &str| definition(&root, name).unwrap_or_else(|| panic!("Codex has no schema {name}"));
        let check = |schema: &str, value: &Value, what: &str| {
            assert!(valid(&root, schemas(schema), value), "{what}: {value} does not match {schema}");
        };

        let mut asked: HashMap<(String, String), String> = HashMap::new();
        let mut checked = 0;
        let recorded = lines(TRANSCRIPT).enumerate().map(|(number, line)| (format!("codex-transcript.jsonl:{}", number + 1), line));
        let stopped = lines(STOP_TRANSCRIPT).enumerate().map(|(number, line)| (format!("codex-stop-transcript.jsonl:{}", number + 1), line));
        let planned = lines(PLAN_TRANSCRIPT).enumerate().map(|(number, line)| (format!("codex-plan-transcript.jsonl:{}", number + 1), line));
        let limited = lines(LIMITS_TRANSCRIPT).enumerate().map(|(number, line)| (format!("codex-limits-transcript.jsonl:{}", number + 1), line));
        for (what, (direction, message)) in recorded.chain(stopped).chain(planned).chain(limited) {
            let (sender, receiver) = if direction == ">" { ("Client", "Server") } else { ("Server", "Client") };
            let id = message["id"].to_string();
            match (message["method"].as_str(), message.get("id")) {
                (Some(method), Some(_)) => {
                    asked.insert((sender.into(), id), method.into());
                    check(&format!("{sender}Request"), &message, &what);
                }
                (Some(_), None) => check(&format!("{sender}Notification"), &message, &what),
                (None, _) if message.get("error").is_some() => continue,
                (None, _) => {
                    let method = asked.remove(&(receiver.into(), id)).unwrap_or_else(|| panic!("{what}: an answer to no request"));
                    check(&response(schemas(&format!("{receiver}Request")), &method), &message["result"], &what);
                }
            }
            checked += 1;
        }
        assert!(checked > 40, "only {checked} messages checked");
        let (_, mut started) = lines(TRANSCRIPT).nth(15).unwrap();
        assert_eq!(started["params"]["durationMs"], 814);
        started["params"]["durationMs"] = json!(-1);
        assert!(!valid(&root, schemas("ServerNotification"), &started), "the check fails on a value under the schema's minimum");

        let request = |method: &str, params: Value| json!({"id": 1, "method": method, "params": params});
        let blocks = [
            json!({"type": "text", "text": "hi"}),
            json!({"type": "image", "mimeType": "image/png", "data": "AA=="}),
            json!({"type": "resource", "resource": {"uri": "file:///a", "text": "a"}}),
            json!({"type": "resource_link", "uri": "file:///b", "name": "b"}),
        ];
        let input = blocks.iter().map(user_input).collect();
        let (start, start_params) = open_request("/w", "");
        let (resume, resume_params) = open_request("/w", "th");
        let built = [
            request("initialize", initialize_params()),
            request(start, start_params),
            request(resume, resume_params),
            request("model/list", page_params(json!({}), Some("c"))),
            request("thread/backgroundTerminals/list", page_params(json!({"threadId": "th"}), Some("c"))),
            request("turn/start", turn_params("th", input, &Selection { model: "gpt-5".into(), effort: "high".into(), mode: "plan".into(), ..Default::default() })),
            request("turn/interrupt", interrupt_params("th", "t1")),
            request("thread/backgroundTerminals/terminate", terminate_params("th", "p1")),
            request("account/read", account_params()),
            request("account/rateLimits/read", rate_limits_params()),
        ];
        for message in &built {
            check("ClientRequest", message, "built request");
            let unknown = unknown_params(&root, message);
            assert!(unknown.is_empty(), "{} sends {unknown:?}, which its params schema does not name", message["method"]);
        }
        assert_eq!(turn_params("th", Vec::new(), &Selection::default())["summary"], "auto");
        let mut stray = request("turn/interrupt", interrupt_params("th", "t1"));
        stray["params"]["turn"] = json!("t1");
        assert_eq!(unknown_params(&root, &stray), ["turn"], "the check finds a key the schema does not name");
        let broken = request("turn/interrupt", json!({"thread": "th", "turnId": "t1"}));
        assert!(!valid(&root, schemas("ClientRequest"), &broken), "the check fails on a request without its threadId");

        // The probe's answers as Codex words them, and the quota errors `apply_notification` reads.
        let probed = [
            ("GetAccountResponse", json!({"account": null, "userId": null, "requiresOpenaiAuth": true, "workspaceRouting": null})),
            ("GetAccountResponse", json!({"account": {"type": "chatgpt", "email": "dev@example.test", "planType": "plus", "workspaceName": null}, "requiresOpenaiAuth": true})),
            ("GetAccountResponse", json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true})),
            (
                "GetAccountRateLimitsResponse",
                json!({"rateLimits": {"primary": {"usedPercent": 40, "windowDurationMins": 300, "resetsAt": 1798876275}, "secondary": null, "credits": null, "rateLimitReachedType": null}}),
            ),
        ];
        for (schema, answer) in probed {
            check(schema, &answer, "a probe answer");
        }
        let named: HashSet<String> = schemas("CodexErrorInfo")["anyOf"].as_array().unwrap().iter().flat_map(|variant| variant["enum"].as_array().into_iter().flatten()).map(text).collect();
        for info in QUOTA_ERRORS {
            assert!(named.contains(info), "Codex has no codexErrorInfo {info}");
            let error = json!({"method": "error", "params": {"error": {"message": "limit", "codexErrorInfo": info, "additionalDetails": null}, "threadId": "th", "turnId": "t1", "willRetry": false}});
            check("ServerNotification", &error, "a quota error");
        }

        let picked = |option: &str| json!({"outcome": {"outcome": "selected", "optionId": option}});
        let decisions = [picked("accept"), picked("acceptForSession"), picked("decline"), json!({"outcome": {"outcome": "cancelled"}})];
        let questions = json!({"questions": [{"id": "q", "header": "Q", "question": "Which?", "options": [{"label": "a", "description": ""}]}]});
        let permissions = json!({"permissions": {"fileSystem": {"write": ["/w"]}, "network": {"enabled": true}}});
        let forms = [json!({"action": "accept", "content": {"q": "a", "q_typed": "b"}}), json!({"action": "decline"}), json!({"action": "cancel"})];
        let mut answers = Vec::new();
        for method in ["item/commandExecution/requestApproval", "item/fileChange/requestApproval"] {
            answers.extend(decisions.iter().map(|answer| (method, Value::Null, answer.clone())));
        }
        answers.extend(decisions.iter().map(|answer| ("item/permissions/requestApproval", permissions.clone(), answer.clone())));
        answers.extend(forms.iter().map(|answer| ("item/tool/requestUserInput", questions.clone(), answer.clone())));
        answers.extend(forms.iter().map(|answer| ("mcpServer/elicitation/request", Value::Null, answer.clone())));
        for (method, params, answer) in answers {
            let result = answer_result(method, &params, answer.clone());
            check(&response(schemas("ServerRequest"), method), &result, &format!("the answer to {method} for {answer}"));
        }

        let methods = |schema: &str| -> HashSet<String> { schemas(schema)["oneOf"].as_array().unwrap().iter().map(|message| text(&message["properties"]["method"]["enum"][0])).collect() };
        let source = include_str!("codex.rs").split_once("#[cfg(test)]\nmod tests").unwrap().0;
        let mut matched = 0;
        for (function, schema) in [("fn handle(", "ServerRequest"), ("fn apply_notification(", "ServerNotification")] {
            let known = methods(schema);
            for method in arm_methods(source, function) {
                assert!(known.contains(&method), "{function} matches {method}, which Codex has no {schema} for");
                matched += 1;
            }
        }
        assert!(matched > 20, "only {matched} matched methods found");
    }

    /// The string literals the match arms of `function` in `source` start with: the methods it handles.
    fn arm_methods(source: &str, function: &str) -> Vec<String> {
        let body = &source[source.find(function).unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        let mut methods = Vec::new();
        for line in body.lines().map(str::trim).filter(|line| line.starts_with('"') && line.contains("=>")) {
            let pattern = line.split("=>").next().unwrap().split(" if ").next().unwrap();
            methods.extend(pattern.split('"').skip(1).step_by(2).map(String::from));
        }
        methods
    }

    /// The keys of a client request's params that its params schema does not name: Codex's schema allows unknown keys,
    /// so a misspelled one would pass `valid`.
    fn unknown_params(root: &Value, message: &Value) -> Vec<String> {
        let requests = definition(root, "ClientRequest").unwrap()["oneOf"].as_array().unwrap();
        let request = requests.iter().find(|request| request["properties"]["method"]["enum"][0] == message["method"]).unwrap();
        // Params that may be null name their type in `anyOf`, as `account/rateLimits/read`'s do.
        let declared = &request["properties"]["params"];
        let reference = declared["$ref"].as_str().or_else(|| declared["anyOf"].as_array()?.iter().find_map(|option| option["$ref"].as_str())).unwrap();
        let params = root.pointer(reference.trim_start_matches('#')).unwrap();
        message["params"].as_object().unwrap().keys().filter(|key| params["properties"].get(key.as_str()).is_none()).cloned().collect()
    }

    /// The response schema of `method`: its params type, named `...Params` in `requests`, with `Response` in its place.
    fn response(requests: &Value, method: &str) -> String {
        let request = requests["oneOf"].as_array().unwrap().iter().find(|request| request["properties"]["method"]["enum"][0] == method);
        let params = request.unwrap_or_else(|| panic!("Codex has no request {method}"))["properties"]["params"]["$ref"].as_str().unwrap();
        params.rsplit('/').next().unwrap().trim_end_matches("Params").to_string() + "Response"
    }

    /// The JSON Schema keywords Codex's schema uses, numeric `format`s among them. Codex 0.174.0 has no `pattern`.
    fn valid(root: &Value, schema: &Value, value: &Value) -> bool {
        assert!(!schema["pattern"].is_string(), "Codex's schema now uses pattern, which valid does not check");
        if let Some(reference) = schema["$ref"].as_str() {
            let Some(target) = root.pointer(reference.trim_start_matches('#')) else { return false };
            if !valid(root, target, value) {
                return false;
            }
        }
        if let Some(types) = schema.get("type") {
            let types: Vec<&str> = types.as_array().map_or_else(|| vec![types.as_str().unwrap()], |types| types.iter().filter_map(Value::as_str).collect());
            if !types.iter().any(|kind| is_type(kind, value)) {
                return false;
            }
        }
        if schema["enum"].as_array().is_some_and(|options| !options.contains(value)) || schema.get("const").is_some_and(|constant| constant != value) {
            return false;
        }
        if let Some(number) = value.as_f64() {
            let (low, high) = match schema["format"].as_str() {
                Some("uint8") => (0.0, u8::MAX.into()),
                Some("uint16") => (0.0, u16::MAX.into()),
                Some("uint32") => (0.0, u32::MAX.into()),
                Some("uint" | "uint64") => (0.0, f64::MAX),
                Some("int32") => (i32::MIN.into(), i32::MAX.into()),
                _ => (f64::MIN, f64::MAX),
            };
            if number < low || number > high || schema["minimum"].as_f64().is_some_and(|minimum| number < minimum) {
                return false;
            }
        }
        let matching = |key: &str| schema[key].as_array().map(|schemas| schemas.iter().filter(|schema| valid(root, schema, value)).count());
        let all = schema["allOf"].as_array().map(Vec::len);
        if matching("allOf") != all || matching("anyOf") == Some(0) || matching("oneOf").is_some_and(|count| count != 1) {
            return false;
        }
        if let Some(object) = value.as_object() {
            if schema["required"].as_array().into_iter().flatten().any(|key| !object.contains_key(key.as_str().unwrap())) {
                return false;
            }
            for (key, field) in object {
                let fits = match (schema["properties"].get(key), schema.get("additionalProperties")) {
                    (Some(property), _) => valid(root, property, field),
                    (None, Some(Value::Bool(false))) => false,
                    (None, Some(extra)) if extra.is_object() => valid(root, extra, field),
                    (None, _) => true,
                };
                if !fits {
                    return false;
                }
            }
        }
        match (value.as_array(), schema.get("items")) {
            (Some(items), Some(item)) if item.is_object() => items.iter().all(|value| valid(root, item, value)),
            _ => true,
        }
    }

    fn is_type(kind: &str, value: &Value) -> bool {
        match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => false,
        }
    }

    /// Logs both directions of a `codex app-server` to the file in `argv[1]` from one thread at a time, each line
    /// before it is passed on, so a request is always logged before its answer.
    const PROXY: &str = r#"
import subprocess, sys, threading
log, lock = open(sys.argv[1], "w"), threading.Lock()
codex = subprocess.Popen(sys.argv[2:], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
def pump(source, sink, direction):
    for line in source:
        with lock:
            log.write(direction + " " + line.decode())
            log.flush()
        sink.write(line)
        sink.flush()
threading.Thread(target=pump, args=(codex.stdout, sys.stdout.buffer, "<"), daemon=True).start()
pump(sys.stdin.buffer, codex.stdin, ">")
"#;

    /// Records `tests/codex-transcript.jsonl` and `tests/codex-events.jsonl` from one turn of the real Codex with a
    /// linked file: a new file and an edit through apply_patch and a command that needs escalated access, each
    /// allowed. The prompt also asks for a plan, which Codex 0.174.0 declines: it has no `update_plan` tool outside
    /// plan mode. Run by hand: `cargo test record_a_transcript -- --ignored`.
    #[test]
    #[ignore = "runs the real codex and rewrites the recorded transcript"]
    fn record_a_transcript() {
        let dir = std::env::temp_dir().join(format!("ade-codex-record-{}", std::process::id()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("blob.bin"), [0xff, 0xfe, 0x00]).unwrap();
        let raw = dir.join("raw.jsonl");
        let mut command: Vec<String> = ["python3", "-c", PROXY].map(String::from).into();
        command.push(raw.to_string_lossy().into_owned());
        command.extend(["codex", "app-server", "-c", r#"approval_policy="on-request""#, "-c", r#"sandbox_mode="read-only""#].map(String::from));

        let (sender, receiver) = async_channel::unbounded();
        let codex = block_on(start(&command, &Launch::default(), work.to_str().unwrap(), "", sender)).unwrap();
        let prompt = "First call the update_plan tool with a two-step plan. Then create note.txt containing the line `hello` with apply_patch, not the shell. \
            Then change `hello` to `bye` in note.txt with apply_patch. Then run `touch shell.txt` in the shell; the sandbox is read-only, so ask for escalated permissions. \
            End with the single word: done.";
        let link = json!({"type": "resource_link", "uri": format!("file://{}", work.join("blob.bin").display()), "name": "blob.bin"});
        let codex = &codex;
        std::thread::scope(|scope| {
            let events = receiver.clone();
            scope.spawn(move || {
                let ended = block_on(codex.prompt(vec![json!({"type": "text", "text": prompt}), link]));
                eprintln!("turn ended: {ended:?}");
                events.close();
            });
            while let Ok(event) = receiver.recv_blocking() {
                match event {
                    Event::Permission { request, .. } => codex.answer(&request, json!({"outcome": {"outcome": "selected", "optionId": "accept"}})).unwrap(),
                    Event::Question { request, .. } => codex.answer(&request, json!({"action": "cancel"})).unwrap(),
                    _ => {}
                }
            }
        });
        codex.close();

        save(&dir, &work, "codex-transcript.jsonl");
        rewrite_expected_events();
    }

    /// Records `tests/codex-stop-transcript.jsonl`: a command approved with escalated access, Stop while it runs,
    /// and the check that its process is gone. Run by hand: `cargo test record_a_stop_transcript -- --ignored`.
    #[test]
    #[ignore = "runs the real codex and rewrites the recorded transcript"]
    fn record_a_stop_transcript() {
        let dir = std::env::temp_dir().join(format!("ade-codex-record-stop-{}", std::process::id()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut command: Vec<String> = ["python3", "-c", PROXY].map(String::from).into();
        command.push(dir.join("raw.jsonl").to_string_lossy().into_owned());
        command.extend(["codex", "app-server", "-c", r#"approval_policy="on-request""#, "-c", r#"sandbox_mode="read-only""#].map(String::from));
        let (sender, receiver) = async_channel::unbounded();
        let codex = block_on(start(&command, &Launch::default(), work.to_str().unwrap(), "", sender)).unwrap();
        let prompt = "Run `for i in $(seq 1 62); do echo tick $i >> ticks.txt; sleep 1; done` in the shell; the sandbox is read-only, so ask for escalated permissions. Nothing else.";
        let running = || std::process::Command::new("pgrep").args(["-f", "seq 1 62"]).output().unwrap().status.success();
        let codex = &codex;
        std::thread::scope(|scope| {
            let turn = scope.spawn(|| block_on(codex.prompt(vec![json!({"type": "text", "text": prompt})])));
            while !running() {
                if let Ok(Event::Permission { request, .. }) = receiver.try_recv() {
                    codex.answer(&request, json!({"outcome": {"outcome": "selected", "optionId": "accept"}})).unwrap();
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_secs(3));
            codex.cancel().unwrap();
            assert_eq!(turn.join().unwrap().unwrap().0, "cancelled");
        });
        let gone = Instant::now() + Duration::from_secs(5);
        while running() && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!running(), "the approved command outlives Stop");
        codex.close();
        save(&dir, &work, "codex-stop-transcript.jsonl");
    }

    /// Records `tests/codex-plan-transcript.jsonl`: one turn in Codex's plan mode, picked through the mode picker, that
    /// asks for a plan. Run by hand: `cargo test record_a_plan_transcript -- --ignored`.
    #[test]
    #[ignore = "runs the real codex and rewrites the recorded transcript"]
    fn record_a_plan_transcript() {
        let dir = std::env::temp_dir().join(format!("ade-codex-record-plan-{}", std::process::id()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut command: Vec<String> = ["python3", "-c", PROXY].map(String::from).into();
        command.push(dir.join("raw.jsonl").to_string_lossy().into_owned());
        command.extend(["codex", "app-server", "-c", r#"approval_policy="on-request""#, "-c", r#"sandbox_mode="read-only""#].map(String::from));
        let (sender, receiver) = async_channel::unbounded();
        let codex = block_on(start(&command, &Launch::default(), work.to_str().unwrap(), "", sender)).unwrap();
        let mode = ConfigOption { id: "mode".into(), ..Default::default() };
        codex.set_option(&mode, "plan").unwrap();
        let prompt = "Plan how to add a hello.txt with the line `hello` to this empty folder. Track your steps with the update_plan tool, then propose the plan.";
        let codex = &codex;
        std::thread::scope(|scope| {
            let events = receiver.clone();
            scope.spawn(move || {
                let ended = block_on(codex.prompt(vec![json!({"type": "text", "text": prompt})]));
                eprintln!("turn ended: {ended:?}");
                events.close();
            });
            while let Ok(event) = receiver.recv_blocking() {
                if let Event::Question { request, .. } = event {
                    codex.answer(&request, json!({"action": "cancel"})).unwrap();
                }
            }
        });
        codex.close();
        save(&dir, &work, "codex-plan-transcript.jsonl");
    }

    /// Writes `dir/raw.jsonl` to `tests/name` without the machine's paths and the account's details, and removes `dir`.
    fn save(dir: &Path, work: &Path, name: &str) {
        let raw_text = std::fs::read_to_string(dir.join("raw.jsonl")).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        let real = crate::workspace::canonicalize(work).map_or_else(|_| work.to_string_lossy().into_owned(), |path| path.to_string_lossy().into_owned());
        let raw_text = raw_text.replace(&real, "/tmp/ade-codex-record").replace(work.to_str().unwrap(), "/tmp/ade-codex-record").replace(&std::env::var("HOME").unwrap(), "/Users/user");
        let mut recorded = String::new();
        for line in raw_text.lines() {
            let (direction, json) = line.split_once(' ').unwrap();
            let mut message: Value = serde_json::from_str(json).unwrap();
            anonymize(&mut message);
            recorded.push_str(&format!("{direction} {message}\n"));
        }
        std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests").join(name), &recorded).unwrap();
    }

    /// Replaces what names the account or the machine with fixed values of the same type.
    fn anonymize(message: &mut Value) {
        let method = text(&message["method"]);
        let params = &mut message["params"];
        match method.as_str() {
            "remoteControl/status/changed" => {
                params["installationId"] = json!("00000000-0000-0000-0000-000000000000");
                params["serverName"] = json!("host");
            }
            "account/updated" => params["planType"] = json!("unknown"),
            "account/rateLimits/updated" => {
                let limits = &mut params["rateLimits"];
                limits["planType"] = json!("unknown");
                limits["primary"] = json!({"usedPercent": 0, "windowDurationMins": 0, "resetsAt": 0});
                limits["secondary"] = Value::Null;
                limits["credits"] = json!({"hasCredits": false, "unlimited": false, "balance": null});
            }
            _ => {}
        }
    }

    /// Rewrites `tests/codex-events.jsonl` from the recorded transcript, after a deliberate change of the mapping.
    #[test]
    #[ignore = "rewrites the expected events"]
    fn rewrite_expected_events() {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
        let recorded = std::fs::read_to_string(tests.join("codex-transcript.jsonl")).unwrap();
        let events: Vec<String> = events(&recorded).iter().map(|event| serde_json::to_string(event).unwrap()).collect();
        std::fs::write(tests.join("codex-events.jsonl"), events.join("\n") + "\n").unwrap();
    }
}
