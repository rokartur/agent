//! The `copilot` adapter: GitHub Copilot's CLI as the server its official SDK talks to, translated into the events ACP
//! names. Older threads run `copilot --acp` through the `acp` adapter.

pub mod account;
mod config;
mod models;
mod requests;
mod session;
#[cfg(all(test, unix))]
mod tests;
mod tools;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::rpc::{self, Rpc};
use super::{Launch, text};
use crate::event::{Command, ConfigOption, Event, Tokens};
use config::UserSettings;
use models::{Catalog, DEFAULT_AGENT, Picked, fusion_level};
use session::{Answer, Session, Turn};

pub const COMMAND: [&str; 4] = ["copilot", "--headless", "--no-auto-update", "--stdio"];
/// What threads made before the SDK adapter run.
pub const ACP: [&str; 2] = ["copilot", "--acp"];
const TRANSPORT: [&str; 4] = ["--acp", "--headless", "--no-auto-update", "--stdio"];

/// Variables of the app's own that Copilot must not get: a token would replace the login it keeps and is billed for, and
/// it refuses to start with `COPILOT_ASSISTED_APPROVAL`.
pub(super) const WITHHELD_ENV: [&str; 6] = ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "COPILOT_ASSISTED_APPROVAL", "ELECTRON_RUN_AS_NODE", "NODE_DEBUG"];

const PROTOCOL: u64 = 4;
const NOT_SIGNED_IN: &str = "GitHub Copilot is not signed in. Sign in from Settings > Providers, then try again.";
const MISSING_SESSION: &str = "GitHub Copilot no longer has this conversation.";
const INCOMPATIBLE: &str = "This GitHub Copilot CLI version is not compatible with ADE. Update it in Settings > Providers or run `copilot --no-auto-update update`, then try again.";
const IN_USE: &str = "This conversation is open in another GitHub Copilot client, such as the Copilot CLI. Close it there, then send your message again.";
const NO_ACCESS_MODE: &str = "GitHub Copilot does not allow this access mode, usually because of a company policy. It asks before each action instead.";
const COMPANY_RULES: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 3_000 });
const MODELS: Duration = Duration::from_secs(10);

/// The commands of Copilot's that are prompts, with what each does and takes.
const PROMPTS: [(&str, &str, &str); 5] = [
    ("review", "Review your changes with Copilot's code review agent", "What to look at (optional)"),
    ("security-review", "Check your changes for security vulnerabilities", "What to look at (optional)"),
    ("research", "Investigate a topic across GitHub and the web", "The topic"),
    ("rubber-duck", "Get a second opinion on the current work", "The question (optional)"),
    ("init", "Write Copilot instructions for this repository", ""),
];

/// Whether `command` runs Copilot as the server this adapter speaks to.
pub fn speaks(command: &[String]) -> bool {
    command.iter().any(|arg| arg == "--headless")
}

/// Whether both commands run one agent: Copilot's threads from before its server speak ACP.
pub fn same_agent(one: &[String], other: &[String]) -> bool {
    one == other || [one, other].iter().all(|command| *command == ACP || *command == COMMAND)
}

/// The user's own Copilot command `own` for a thread of `command`: what they set is the program, and how ADE talks to
/// it is the thread's. Any other program, such as an ACP bridge of theirs, stays as it is.
pub(super) fn with_transport(own: &[String], command: &[String]) -> Vec<String> {
    let bare = own.len() == 1 && super::name(own).trim_end_matches(".exe").trim_end_matches(".cmd") == "copilot";
    if !bare && !own.iter().any(|arg| arg == "--acp" || arg == "--headless") {
        return own.to_vec();
    }
    own.iter().filter(|arg| !TRANSPORT.contains(&arg.as_str())).chain(&command[1..]).cloned().collect()
}

pub struct Copilot {
    session: Arc<Session>,
    disabled: Vec<String>,
    /// The project's own servers that start only once the project may run what it likes.
    withheld: Vec<String>,
    /// The session lives for one answer and is deleted after it.
    side_turn: bool,
}

/// Starts Copilot's server, opens a session or resumes `resume`, and sends every event of it to `events`.
pub async fn start(command: &[String], launch: &Launch, cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Copilot, String> {
    let (rpc, stdout) = Rpc::spawn(command, cwd, &environment(launch))?;
    let rpc = Arc::new(rpc);
    let session = Arc::new(Session::new(rpc.clone(), cwd, events.clone()));
    let reader = session.clone();
    std::thread::spawn(move || {
        rpc::read(&reader.rpc, stdout, &events, |message| {
            reader.handle(message);
            None
        });
        reader.ended();
    });
    open(session, launch, cwd, resume).await.inspect_err(|_| drop(rpc.kill()))
}

/// The variables of the provider's settings, which may carry a token of its own.
fn environment(launch: &Launch) -> Vec<(String, String)> {
    let mut env = launch.env.clone();
    env.retain(|(name, _)| !matches!(name.to_ascii_uppercase().as_str(), "COPILOT_ASSISTED_APPROVAL" | "ELECTRON_RUN_AS_NODE"));
    env.push(("COPILOT_RUNTIME_PROCESS_FILE_LOGGING".into(), "1".into()));
    env
}

async fn answered(answer: Answer) -> Result<Value, String> {
    rpc::result(answer).await.map_err(explain)
}

/// `answer`, given up on after `limit`.
fn within<T: Send + 'static>(answer: async_channel::Receiver<T>, limit: Duration) -> async_channel::Receiver<T> {
    let waiting = answer.clone();
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        waiting.close();
    });
    answer
}

/// Copilot's errors are plain text, which is all that tells these cases apart.
fn explain(error: String) -> String {
    let said = error.to_lowercase();
    if said.contains("session not found") || said.contains("no session with id") {
        return MISSING_SESSION.into();
    }
    if ["not authenticated", "not signed in", "not logged in", "authentication required", "created with authentication info"].iter().any(|text| said.contains(text)) {
        return NOT_SIGNED_IN.into();
    }
    error
}

/// The handshake. An older CLI knows only `ping`, and one older still exits at the unknown option.
async fn connect(rpc: &Rpc) -> Result<(), String> {
    let connected = match rpc::result(rpc.request("connect", json!({"supportedTaskKinds": ["agent", "client", "shell"]}))).await {
        Err(error) if error.to_lowercase().contains("unhandled method") || error.to_lowercase().contains("method not found") => rpc::result(rpc.request("ping", json!({"message": "ade"}))).await,
        connected => connected,
    };
    match connected {
        Ok(answer) if answer["protocolVersion"] == PROTOCOL => Ok(()),
        _ => Err(INCOMPATIBLE.into()),
    }
}

async fn open(session: Arc<Session>, launch: &Launch, cwd: &str, resume: &str) -> Result<Copilot, String> {
    let rpc = session.rpc.clone();
    connect(&rpc).await?;
    if launch.side_turn {
        return open_side_turn(session, cwd).await;
    }
    let listed = within(rpc.request("models.list", json!({})), MODELS);
    let version = rpc.request("status.get", json!({}));
    let user = UserSettings::new(&answered(rpc.request("user.settings.get", json!({}))).await?["settings"]);
    let agents = answered(rpc.request("agents.discover", json!({"projectPaths": [cwd]}))).await?["agents"].as_array().cloned().unwrap_or_default();
    // A resumed session starts its last agent's servers at once, before the trust in the project can be read.
    let withheld = config::project_servers(&agents);
    let forked = match &launch.copilot_fork {
        Some((source, run)) if resume.is_empty() => Some(fork(&rpc, source, run, cwd).await?),
        _ => None,
    };
    let resume = forked.as_deref().unwrap_or(resume);
    if !resume.is_empty() {
        wait_for_others(&rpc, resume).await?;
    }
    let id = if resume.is_empty() { new_id() } else { resume.to_string() };
    let _ = session.id.set(id.clone());
    let (method, mut params) = (if resume.is_empty() { "session.create" } else { "session.resume" }, config::session(&id, cwd, launch, &user, &withheld));
    if !resume.is_empty() {
        params["suppressResumeEvent"] = true.into();
    }
    let opened = match answered(rpc.request(method, params.clone())).await {
        // A company can forbid the sandbox settings a user chose for themselves.
        Err(error) if user.sandbox.is_some() && ["sandbox configuration update violates managed policy", "managed_sandbox_policy_conflict"].iter().any(|text| error.to_lowercase().contains(text)) => {
            if let Some(permissions) = params["permissions"].as_object_mut() {
                permissions.remove("sandbox");
            }
            answered(rpc.request(method, params)).await
        }
        opened => opened,
    };
    opened?;
    session.call("options.update", json!({"git": {"coauthorEnabled": user.coauthor}})).await?;

    let copilot = Copilot { session: session.clone(), disabled: launch.disabled_agent_mcp.clone(), withheld, side_turn: false };
    if copilot.trusted(cwd).await {
        copilot.allow_project().await?;
    } else {
        copilot.withhold_project().await?;
    }
    let listed = match rpc::result(listed).await {
        Ok(listed) => listed,
        Err(error) => {
            let _ = session.events.send(Event::Notice { text: format!("GitHub Copilot did not list its models: {}", explain(error)) }).await;
            Value::Null
        }
    };
    let catalog = Catalog::new(&listed, agents);
    let picked = copilot.current().await?;
    let version = answered(version).await.map(|status| text(&status["version"])).unwrap_or_default();
    let options = {
        let mut state = session.state.lock().unwrap();
        let options = catalog.options(&picked);
        (state.user, state.catalog, state.picked, state.version, state.named) = (user, catalog, picked, version.clone(), !resume.is_empty());
        options
    };
    // Before this the session asks about everything, but its folders include all of the temporary one.
    copilot.set_access("ask").await?;
    let agent_session = if resume.is_empty() { String::new() } else { id };
    let _ = session.events.send(Event::Started { private: false, agent_session, resumed: !resume.is_empty(), version }).await;
    let _ = session.events.send(Event::Config { options }).await;
    let _ = session.events.send(Event::Commands { commands: copilot.commands().await.unwrap_or_default(), transcript: None }).await;
    session.read_limits();
    Ok(copilot)
}

async fn open_side_turn(session: Arc<Session>, cwd: &str) -> Result<Copilot, String> {
    let rpc = session.rpc.clone();
    let listed = within(rpc.request("models.list", json!({})), MODELS);
    let id = isolated(&rpc, cwd).await?;
    let _ = session.id.set(id);
    let copilot = Copilot { session: session.clone(), disabled: Vec::new(), withheld: Vec::new(), side_turn: true };
    let catalog = Catalog::new(&rpc::result(listed).await.unwrap_or_default(), Vec::new());
    let picked = copilot.current().await?;
    let options = catalog.options(&picked);
    {
        let mut state = session.state.lock().unwrap();
        (state.catalog, state.picked, state.named) = (catalog, picked, true);
    }
    let _ = session.events.send(Event::Config { options }).await;
    Ok(copilot)
}

/// Opens a session without tools or anything of the user's setup, and returns its id.
async fn isolated(rpc: &Rpc, cwd: &str) -> Result<String, String> {
    let id = new_id();
    let params = config::isolated(&id, cwd, &servers(rpc, cwd).await?);
    answered(rpc.request("session.create", params)).await?;
    answered(rpc.request("session.options.update", json!({"sessionId": id, "instructions": {"skipCustomInstructions": true}}))).await?;
    Ok(id)
}

/// The user's own MCP servers, which start in every session that does not name them as disabled.
async fn servers(rpc: &Rpc, cwd: &str) -> Result<Vec<String>, String> {
    let found = answered(rpc.request("mcp.discover", json!({"workingDirectory": cwd}))).await?;
    Ok(found["servers"].as_array().into_iter().flatten().map(|server| text(&server["name"])).collect())
}

/// Ends the session `id` and deletes what Copilot kept of it.
async fn discard(rpc: &Rpc, id: &str) {
    let _ = answered(rpc.request("session.detach", json!({"sessionId": id}))).await;
    let _ = answered(rpc.request("session.delete", json!({"sessionId": id}))).await;
}

/// Copies the conversation `source` up to the end of the prompt `run`, and returns the copy's id. The source stays whole.
async fn fork(rpc: &Rpc, source: &str, run: &str, cwd: &str) -> Result<String, String> {
    let mut params = config::isolated(source, cwd, &servers(rpc, cwd).await?);
    params["suppressResumeEvent"] = true.into();
    if let Some(params) = params.as_object_mut() {
        params.remove("systemMessage");
        params.remove("state");
    }
    answered(rpc.request("session.resume", params)).await?;
    let copied = async {
        let history = answered(rpc.request("session.getMessages", json!({"sessionId": source}))).await?;
        let mut params = json!({"sessionId": source});
        if let Some(event) = next_prompt(history["events"].as_array().map_or(&[], Vec::as_slice), run)? {
            params["toEventId"] = event.into();
        }
        let copy = text(&answered(rpc.request("sessions.fork", params)).await?["sessionId"]);
        if copy.is_empty() || copy == source { Err("GitHub Copilot did not copy this conversation.".to_string()) } else { Ok(copy) }
    }
    .await;
    let _ = answered(rpc.request("session.detach", json!({"sessionId": source}))).await;
    copied
}

/// The event of the user's first prompt after `run`, whose own later messages start with its id; None when it was the
/// last.
fn next_prompt<'a>(history: &'a [Value], run: &str) -> Result<Option<&'a str>, String> {
    let prompts =
        history.iter().filter(|event| event["type"] == "user.message" && event["agentId"].is_null()).filter_map(|event| Some((event["data"]["clientTurnId"].as_str()?, event["id"].as_str()?)));
    let mut later = prompts.skip_while(|(turn, _)| *turn != run).peekable();
    later.peek().ok_or("GitHub Copilot could not find this turn in its history.")?;
    Ok(later.find(|(turn, _)| !turn.starts_with(run)).map(|(_, event)| event))
}

/// Copilot lets two processes write one session, and each then misses the other's turns. ADE's own last process for the
/// thread can still be closing.
async fn wait_for_others(rpc: &Rpc, id: &str) -> Result<(), String> {
    for wait in 0..7 {
        if wait > 0 {
            pause(Duration::from_millis(if cfg!(test) { 20 } else { 500 })).await;
        }
        let used = answered(rpc.request("sessions.checkInUse", json!({"sessionIds": [id]}))).await.unwrap_or_default();
        if !used["inUse"].as_array().is_some_and(|used| used.iter().any(|used| used == id)) {
            return Ok(());
        }
    }
    Err(IN_USE.into())
}

async fn pause(length: Duration) {
    let (sender, receiver) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(length);
        drop(sender);
    });
    let _ = receiver.recv().await;
}

/// A version 4 UUID, which Copilot takes for a session and a turn.
fn new_id() -> String {
    use ring::rand::SecureRandom;
    let mut bytes = [0; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

impl Copilot {
    /// Runs one turn until Copilot is idle again; the result is ACP's stop reason and the turn's tokens.
    pub async fn prompt(&self, mut blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        let command = config::command(&blocks);
        let compact = command.as_ref().filter(|(_, name, _)| name.eq_ignore_ascii_case("compact") && blocks.iter().all(|block| block["type"] == "text"));
        let (turn, ended) = Turn::new(&new_id(), compact.is_some());
        let id = turn.id.clone();
        if !self.session.open_turn(turn) {
            return Err("GitHub Copilot still works on the last message.".into());
        }
        self.session.quiet().await;
        if self.stopped() {
            return Ok((self.session.close_turn(Ok(())), None));
        }
        if let Some((_, _, instructions)) = compact {
            let done = self.compact(instructions).await;
            return Ok((self.session.close_turn(done), None));
        }
        if let Some((at, name, rest)) = command {
            match self.written(&name, &rest).await {
                Ok(Written::Prompt(prompt)) => blocks[at]["text"] = prompt.into(),
                Ok(Written::Said(text)) => {
                    let _ = self.session.events.send(Event::AgentText { text }).await;
                    return Ok((self.session.close_turn(Ok(())), None));
                }
                Ok(Written::Unknown) => {}
                Err(error) => return Ok((self.session.close_turn(Err(error)), None)),
            }
        }
        let prompt = config::prompt(&blocks);
        self.session.state.lock().unwrap().files.extend(prompt.files.iter().filter_map(|file| crate::workspace::canonicalize(file).ok()));
        if self.stopped() {
            return Ok((self.session.close_turn(Ok(())), None));
        }
        // A queued message waits until every background shell and agent has ended.
        let params = json!({"prompt": prompt.text, "attachments": prompt.attachments, "mode": "immediate", "clientTurnId": id});
        let sent = self.session.send("send", params);
        if let Some(turn) = &mut self.session.state.lock().unwrap().turn {
            turn.delivered = true;
        }
        let sent = answered(sent).await.inspect_err(|_| drop(self.session.state.lock().unwrap().turn.take()))?;
        self.sent(&sent, &id);
        let ended = ended.recv().await.map_err(|_| "The agent exited before the turn ended.".to_string())?;
        if self.side_turn {
            discard(&self.session.rpc, self.session.id()).await;
        }
        if ended.context {
            return Err("Context window exceeded".into());
        }
        Ok((ended.reason.into(), ended.tokens))
    }

    fn stopped(&self) -> bool {
        self.session.state.lock().unwrap().turn.as_ref().is_some_and(|turn| turn.stop)
    }

    /// The thread is about to show the start of a prompt's turn.
    pub fn begin_turn(&self) {
        self.session.begin_turn();
    }

    /// The thread has shown the end of the prompt's turn.
    pub fn end_turn(&self) {
        self.session.end_turn();
    }

    /// Whether the turn that runs is one no prompt started.
    pub fn works_alone(&self) -> bool {
        self.session.state.lock().unwrap().turn.as_ref().is_some_and(|turn| turn.own)
    }

    fn sent(&self, answer: &Value, id: &str) {
        if let Some(turn) = &mut self.session.state.lock().unwrap().turn {
            turn.sent.insert(text(&answer["messageId"]), id.into());
        }
    }

    async fn compact(&self, instructions: &str) -> Result<(), String> {
        let params = if instructions.is_empty() { json!({}) } else { json!({"customInstructions": instructions}) };
        match self.session.call("history.compact", params).await {
            Ok(done) if done["success"] == true => Ok(()),
            Ok(_) => Err("GitHub Copilot could not compact this conversation.".into()),
            Err(error) if error.to_lowercase().contains("nothing to compact") => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// The prompt that `/name rest` stands for, which only Copilot can write out.
    async fn written(&self, name: &str, rest: &str) -> Result<Written, String> {
        let names: Vec<String> = self.commands().await?.into_iter().map(|command| command.name).filter(|name| name != "compact").collect();
        let Some(name) = config::known_command(&names, name) else { return Ok(Written::Unknown) };
        let written = self.session.call("commands.invoke", json!({"name": name, "input": rest})).await?;
        match written["kind"].as_str() {
            Some("agent-prompt") => Ok(Written::Prompt(text(&written["prompt"]))),
            // What is missing to run it, such as its topic.
            Some("text") => Ok(Written::Said(text(&written["text"]))),
            Some("completed") => Ok(Written::Said(written["message"].as_str().map_or_else(|| format!("/{name} gave the agent nothing to do."), str::to_string))),
            _ => Err(format!("/{name} works only in Copilot's own CLI.")),
        }
    }

    /// The commands of Copilot's that work in a thread: its prompts and the skills it found.
    async fn commands(&self) -> Result<Vec<Command>, String> {
        let listed = self.session.call("commands.list", json!({"includeSkills": true, "includeBuiltins": true})).await?;
        let command = |name: &str, description: &str, hint: &str, wait: bool| Command { name: name.into(), description: description.into(), hint: hint.into(), wait_for_turn: Some(wait) };
        let mut commands = vec![command("compact", "Summarize the conversation to free up context", "What to keep (optional)", true)];
        for row in listed["commands"].as_array().into_iter().flatten() {
            let name = text(&row["name"]);
            match row["kind"].as_str() {
                Some("skill") => commands.push(command(&name, &text(&row["description"]), &text(&row["input"]["hint"]), false)),
                Some("builtin") => commands.extend(PROMPTS.iter().filter(|(prompt, ..)| *prompt == name).map(|(name, description, hint)| command(name, description, hint, false))),
                _ => {}
            }
        }
        Ok(commands)
    }

    /// Sends `text` into the running turn. False when none runs that could take it.
    pub async fn steer(&self, text: &str) -> Result<bool, String> {
        let id = {
            let mut state = self.session.state.lock().unwrap();
            let Some(turn) = state.turn.as_mut().filter(|turn| turn.delivered && !turn.stop && !turn.compacting) else { return Ok(false) };
            turn.steers += 1;
            let id = format!("{}/steer/{}", turn.id, turn.steers);
            turn.unread.push(id.clone());
            id
        };
        match self.session.call("send", json!({"prompt": text, "mode": "immediate", "clientTurnId": id})).await {
            Ok(answer) => {
                self.sent(&answer, &id);
                Ok(true)
            }
            Err(error) => {
                if let Some(turn) = &mut self.session.state.lock().unwrap().turn {
                    turn.unread.retain(|steer| *steer != id);
                }
                Err(error)
            }
        }
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.session.stop();
        Ok(())
    }

    pub fn answer(&self, request: &Value, answer: &Value) -> Result<(), String> {
        self.session.answer(request, answer)
    }

    pub fn read_background(&self) -> Result<(), String> {
        self.session.read_background()
    }

    /// Nothing came of the last prompt yet, so sending it again repeats no work.
    pub fn can_retry_prompt(&self) -> bool {
        !self.session.state.lock().unwrap().produced
    }

    /// The session and the last prompt it has, where a rewind or a fork can go back to.
    pub fn checkpoint(&self) -> Option<(String, String)> {
        let run = self.session.state.lock().unwrap().last_run.clone();
        (!run.is_empty()).then(|| (self.session.id().to_string(), run))
    }

    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.session.rpc.kill()
    }

    #[cfg(any(target_os = "linux", test, feature = "test-support"))]
    pub fn pid(&self) -> u32 {
        self.session.rpc.pid()
    }

    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        let (catalog, before) = {
            let state = self.session.state.lock().unwrap();
            (state.catalog.clone(), state.picked.clone())
        };
        let mut picked = before.clone();
        match option.id.as_str() {
            "mode" => {
                let plan = value == "plan";
                if plan != (before.mode == "plan") {
                    self.session.call("mode.set", json!({"mode": if plan { "plan" } else { "interactive" }})).await?;
                }
                // A plan the user asked for is made with every action asked about.
                picked.access = self.set_access(if plan { "ask" } else { value }).await?;
                picked.mode = if plan { value.into() } else { picked.access.clone() };
            }
            "agent" => {
                self.select_agent(value).await?;
                picked.agent = value.into();
                // An agent can bring a model of its own; the one picked here stays.
                self.switch(&catalog, &picked).await?;
            }
            id => {
                match id {
                    "model" => catalog.pick_model(&mut picked, value)?,
                    "effort" => picked.effort = value.into(),
                    "contextWindow" => picked.context = value.into(),
                    "autoTier" => picked.tier = value.into(),
                    _ => return Err(format!("GitHub Copilot has no picker {id}.")),
                }
                self.switch(&catalog, &picked).await?;
            }
        }
        let mut state = self.session.state.lock().unwrap();
        state.picked = picked;
        Ok(catalog.options(&state.picked))
    }

    async fn switch(&self, catalog: &Catalog, picked: &Picked) -> Result<(), String> {
        let params = catalog.switch(picked);
        if params["autoTier"].as_str().is_some_and(fusion_level) {
            self.session.call("options.update", json!({"experiments": {"enableExperimentalMode": true}})).await?;
        }
        let switched = self.session.call("model.switchTo", params).await?;
        if matches!(switched["status"].as_str(), Some("applied" | "unchanged")) { Ok(()) } else { Err("GitHub Copilot did not switch to the chosen model.".into()) }
    }

    async fn select_agent(&self, id: &str) -> Result<(), String> {
        if id == DEFAULT_AGENT {
            return self.session.call("agent.deselect", json!({})).await.map(drop);
        }
        let has = |agents: &Value| agents["agents"].as_array().is_some_and(|agents| agents.iter().any(|agent| agent["id"] == id));
        if !has(&self.session.call("agent.list", json!({})).await?) {
            // Its file can be newer than the session, and reading it again starts its servers.
            let agents = self.session.call("agent.reload", json!({})).await?;
            if !self.project_allowed() {
                self.withhold_project().await?;
            }
            if !has(&agents) {
                return Err(format!("This project has no GitHub Copilot agent named \"{id}\". Choose another agent."));
            }
        }
        self.session.call("agent.select", json!({"name": id})).await.map(drop)
    }

    /// What the session runs with, which a resumed one brings from its last time.
    async fn current(&self) -> Result<Picked, String> {
        let model = self.session.call("model.getCurrent", json!({})).await?;
        let agent = self.session.call("agent.getCurrent", json!({})).await?;
        let mode = self.session.call("mode.get", json!({})).await?;
        let mode = mode.as_str().or(mode["mode"].as_str()).unwrap_or("interactive");
        // The mode where Copilot goes on alone is never one of ADE's.
        if !matches!(mode, "interactive" | "plan") {
            self.session.call("mode.set", json!({"mode": "interactive"})).await?;
        }
        let or = |value: &Value, default: &str| value.as_str().filter(|value| !value.is_empty()).unwrap_or(default).to_string();
        Ok(Picked {
            mode: if mode == "plan" { "plan" } else { "ask" }.into(),
            access: "ask".into(),
            model: or(&model["modelId"], models::AUTO),
            effort: text(&model["reasoningEffort"]),
            context: or(&model["contextTier"], "default"),
            tier: text(&model["autoTier"]),
            agent: or(&agent["agent"]["id"], DEFAULT_AGENT),
        })
    }

    /// Sets what the agent may do without asking, and returns what a company left of it.
    async fn set_access(&self, access: &str) -> Result<String, String> {
        let full = access == "full-access";
        if !full && !self.session.state.lock().unwrap().trusted && self.project_allowed() {
            self.withhold_project().await?;
        }
        let wanted = config::permission_mode(access);
        let mut effective = self.permission_mode(wanted).await?;
        if effective != wanted {
            // Copilot also refuses a mode while it still reads the company's rules.
            let rules = self.session.rules.clone();
            std::thread::spawn(move || {
                std::thread::sleep(COMPANY_RULES);
                rules.close();
            });
            let _ = self.session.rules.recv().await;
            effective = self.permission_mode(wanted).await?;
        }
        let access = if effective == wanted { access } else { "ask" };
        let rules = self.session.state.lock().unwrap().user.rules(access, &effective);
        if self.session.call("permissions.configure", rules).await?["success"] != true {
            return Err("GitHub Copilot could not apply the permission rules of this thread.".into());
        }
        if effective != wanted {
            let _ = self.session.events.send(Event::Notice { text: NO_ACCESS_MODE.into() }).await;
        } else if full && !self.project_allowed() {
            self.allow_project().await?;
        }
        Ok(access.into())
    }

    async fn permission_mode(&self, mode: &str) -> Result<String, String> {
        let set = text(&self.session.call("permissions.setMode", json!({"mode": mode})).await?["mode"]);
        if set != mode && set != "manual" { Err("GitHub Copilot could not apply the permission mode of this thread.".into()) } else { Ok(set) }
    }

    /// Whether the user trusted the project's folder in Copilot itself.
    async fn trusted(&self, cwd: &str) -> bool {
        let root = self.session.call("metadata.getWorkingDirectoryContext", json!({"cwd": cwd})).await;
        // Hooks load from the repository's root, so trust in a folder inside it is not enough.
        let Ok(path) = root.map(|root| root["gitRoot"].as_str().unwrap_or(cwd).to_string()) else { return false };
        let trusted = self.session.call("permissions.folderTrust.isTrusted", json!({"path": path})).await.is_ok_and(|answer| answer["trusted"] == true);
        self.session.state.lock().unwrap().trusted = trusted;
        trusted
    }

    fn project_allowed(&self) -> bool {
        self.session.state.lock().unwrap().project_allowed
    }

    /// Lets the project's own hooks, language servers and agents' MCP servers run.
    async fn allow_project(&self) -> Result<(), String> {
        self.session.call("options.update", json!({"hooks": {"enableRepositoryHooks": true}, "tools": {"excludedTools": []}})).await?;
        for server in self.withheld.iter().filter(|server| !self.disabled.contains(server)) {
            self.session.call("mcp.enable", json!({"serverName": server})).await?;
        }
        self.session.state.lock().unwrap().project_allowed = true;
        Ok(())
    }

    async fn withhold_project(&self) -> Result<(), String> {
        self.session.call("options.update", json!({"hooks": {"enableRepositoryHooks": false}, "tools": {"excludedTools": ["lsp"]}})).await?;
        let agents = self.session.call("agent.list", json!({})).await?;
        for server in config::project_servers(agents["agents"].as_array().map_or(&[], Vec::as_slice)) {
            self.session.call("mcp.disable", json!({"serverName": server})).await?;
        }
        self.session.state.lock().unwrap().project_allowed = false;
        Ok(())
    }
}

/// What a typed command turned out to be.
enum Written {
    Prompt(String),
    Said(String),
    Unknown,
}
