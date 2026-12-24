//! The `attach` adapter: a session that runs in `agent serve` (ADR 0001), read as events (ADR 0006). A command whose
//! second word is `serve` picks it. The window only attaches: closing it leaves the session running, a dropped
//! connection resumes from the last `seq`, and the next start finds the server by its session id and replays it.
//! `agent serve --on <host>` runs it on another computer, reached through `agent connect` (#392).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{acp, text};
use crate::event::{Event, Tokens};
use crate::local_socket;
use crate::workspace::pull_request;

/// `PROTOCOL` of `cli/src/tui/wire.rs`, which refuses a client of another one.
const PROTOCOL: u64 = 5;
const EXPIRED_EDIT: &str = "The connection or document changed.";
/// Startup downloads the mode rules when they are missing, so it can take a few seconds on a slow network.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// The server pings after 5 s without another line; three missed pings mean the connection is gone.
const SILENCE: Duration = Duration::from_secs(15);
const OFFLINE: &str = "The session is offline. Reconnect and try again.";
// An answer accepted by the writer may have reached the server even when its resolution never reaches the window.
const LOST_ANSWER_ACK: &str = "The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again.";

pub struct Attach {
    writer: Arc<Mutex<Connection>>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    server: u64,
    /// A reload replaces the server process in place, keeping the PID but resetting its sequence.
    generation: Option<u64>,
    session: String,
    private: bool,
    panels: bool,
    managed: bool,
    /// Only the desktop mirror of an unrestricted, saved session on the
    /// local machine can receive unsequenced plugin summaries after live.
    plugin_status: bool,
    local_shell: bool,
    status_blocked: bool,
    status_live: bool,
    background: bool,
    /// Old hosts send untagged plugin events and require one pending panel at a time.
    panel_request_ids: bool,
    /// Window handle and the CLI's single-use ticket. Reconnecting invalidates both.
    edit: Option<(u64, u64)>,
    /// This connection's client id, which the server names as `by` on the turns its prompts start.
    client: u64,
    /// The last line's seq, which a reconnect resumes from.
    seq: Option<u64>,
    /// The prompt waiting for its turn to end.
    prompt: Option<async_channel::Sender<Result<String, String>>>,
    /// Which client sent this prompt. A reconnect assigns a new client id before the missing lines arrive.
    prompted_by: Option<u64>,
    prompt_id: Option<u64>,
    waiting_since: Option<Instant>,
    own_turn: bool,
    /// The Tauri window follows the server even for its own prompts. The older window draws them optimistically.
    mirror: bool,
    controls: bool,
    workspace_paths: bool,
    workspace_files: bool,
    workspace_write: bool,
    previous_history: bool,
    question_attachments: bool,
    thread_handoff: bool,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    /// The user's text of the next turn, held until the turn start tells whose prompt it was.
    user: String,
    /// Requests this window answered, whose `resolved` it already shows.
    answered: Vec<String>,
    /// An answer written to a socket isn't necessarily delivered. Only a sequenced resolved
    /// message retires a request in the window, including if another viewer won the race.
    answers: HashMap<String, Answer>,
    offline: bool,
    replaying: bool,
    /// The window let go; the reader stops instead of reconnecting.
    closed: bool,
}

#[derive(Clone, Copy)]
struct Cursor {
    seq: u64,
    generation: Option<u64>,
}

struct Answer {
    sent: Instant,
    reply: async_channel::Sender<Result<(), String>>,
}

impl From<async_channel::Sender<Result<(), String>>> for Answer {
    fn from(reply: async_channel::Sender<Result<(), String>>) -> Self {
        Self { sent: Instant::now(), reply }
    }
}

struct Pending {
    sent: Instant,
    /// The answer comes after the model's own, which has no useful limit. The server always gives one, or the connection ends.
    waits_for_model: bool,
    reply: async_channel::Sender<Result<Value, String>>,
    command: bool,
    /// The command may answer with a file to edit: a memory document or a subagent.
    opens_document: bool,
    panel: Option<Value>,
}

impl Pending {
    fn command(reply: async_channel::Sender<Result<Value, String>>) -> Self {
        Self { sent: Instant::now(), waits_for_model: false, reply, command: true, opens_document: false, panel: None }
    }
}

/// Starts `agent serve` in `cwd`, or finds the one that runs the agent session `resume`, and attaches to it.
pub fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Attach, String> {
    let home = std::env::home_dir().ok_or("No home directory.")?;
    start_in(home, command, cwd, resume, events, Client::default())
}

#[derive(Default)]
struct Client<'a> {
    mirror: bool,
    max_mode: &'a str,
    env: &'a [(String, String)],
    /// MCP servers of the window that the session offers its model while this window is attached.
    tools: &'a [Value],
}

struct Server {
    link: Link,
    panels: bool,
    max_mode: String,
    tools: Vec<Value>,
}

/// Start a window that only draws events confirmed by the session server.
pub fn start_window(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>, launch: &super::Launch, max_mode: &str) -> Result<Attach, String> {
    let home = std::env::home_dir().ok_or("No home directory.")?;
    let max_mode = match max_mode {
        "default" => "ask",
        "acceptEdits" => "accept-edits",
        "bypassPermissions" => "full-access",
        other => other,
    };
    start_in(home, command, cwd, resume, events, Client { mirror: true, max_mode, env: &launch.env, tools: &launch.mcp_servers })
}

fn start_in(home: PathBuf, command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>, client: Client<'_>) -> Result<Attach, String> {
    let (link, (mut writer, mut reader)) = match host(command) {
        Some(host) => {
            let link = Link::On { program: command[0].clone(), host: host.to_string() };
            let target = remote_target(private_command(command), cwd, resume);
            let connected = relay(&link, &target, None, client.max_mode);
            let _ = events.send_blocking(Event::Link { up: connected.is_ok() });
            (link, connected?)
        }
        None => {
            let pid = match running(&home, resume) {
                Some(pid) => pid,
                None if private_command(command) && !resume.is_empty() => return Err("The private session is no longer running. Start a new session. No conversation was saved.".into()),
                None => launch(&home, command, cwd, resume, client.env, START_TIMEOUT)?,
            };
            let connected = connect(&home, pid, None, client.max_mode, client.mirror, client.tools)?;
            (Link::Here(home), connected)
        }
    };
    let panels = client.mirror && matches!(&link, Link::Here(_));
    let mut initial = State { mirror: client.mirror, panels, managed: !client.max_mode.is_empty(), ..State::default() };
    let (greeting, session) = handshake(&mut reader, resume, client.max_mode, private_command(command)).inspect_err(|_| writer.shutdown())?;
    let server = Server { link, panels, max_mode: client.max_mode.to_string(), tools: client.tools.to_vec() };
    apply(&mut initial, &greeting);
    for event in apply(&mut initial, &session) {
        events.send_blocking(event).map_err(|_| "The window has closed.")?;
    }
    let state = Arc::new(Mutex::new(initial));
    let writer = Arc::new(Mutex::new(writer));
    let (thread_writer, thread_state) = (writer.clone(), state.clone());
    std::thread::spawn(move || read(&server, reader, &thread_writer, &thread_state, &events));
    Ok(Attach { writer, state })
}

/// Do not return an agent that cannot read events or that silently opened a different session.
fn handshake(reader: &mut Reader, resume: &str, max_mode: &str, private: bool) -> Result<(Value, Value), String> {
    let mut next = || {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|error| format!("The session server did not answer: {error}"))?;
        let value: Value = serde_json::from_str(&line).map_err(|_| "The session server did not return a valid greeting.")?;
        if let Some(reason) = value["error"].as_str() {
            return Err(reason.to_owned());
        }
        Ok(value)
    };
    let greeting = next()?;
    if !greeting["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "events"))
        || greeting["client"].as_u64().is_none()
        || greeting["server"].as_u64().is_none_or(|pid| pid == 0 || pid > u64::from(u32::MAX))
    {
        return Err("This server cannot send session events. Update Agent CLI and reopen this session.".into());
    }
    if !max_mode.is_empty() && !greeting["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "mode_limit")) {
        return Err(format!("This server cannot enforce the {max_mode} permission limit. Update Agent CLI on the host. No prompt was sent."));
    }
    let session = next()?;
    if private && session["private"] != true {
        return Err("The host did not confirm a private session. Update Agent CLI on the host and reconnect. No prompt was sent.".into());
    }
    let id = session["session"].as_str().filter(|id| !id.is_empty()).ok_or("The server did not identify its session.")?;
    if !resume.is_empty() && id != resume {
        return Err(format!("The server opened {id} instead of {resume}. The original session is unchanged. Check it in Agent CLI and try again."));
    }
    Ok((greeting, session))
}

/// Only an Agent session server has the --no-session storage contract.
pub fn private_command(command: &[String]) -> bool {
    super::attaches(command) && command.iter().skip(2).take_while(|arg| arg.as_str() != "--").any(|arg| arg == "--no-session")
}

/// Insert before the option terminator. Anything after it is positional.
pub fn require_private(command: &mut Vec<String>) {
    if super::attaches(command) && !private_command(command) {
        let end = command.iter().position(|arg| arg == "--").unwrap_or(command.len());
        command.insert(end, "--no-session".into());
    }
}

fn remote_target<'a>(private: bool, cwd: &'a str, resume: &'a str) -> Vec<&'a str> {
    match (private, resume.is_empty()) {
        (true, true) => vec!["--private-cwd", cwd],
        // No cwd fallback: an expired private session cannot be resumed from disk.
        (true, false) => vec!["--session", resume],
        (false, true) => vec!["--cwd", cwd],
        (false, false) => vec!["--session", resume, "--cwd", cwd],
    }
}

/// The computer `agent serve --on <host>` names, when not this one.
pub fn host(command: &[String]) -> Option<&str> {
    let at = command.iter().position(|arg| arg == "--on")?;
    command.get(at + 1).map(String::as_str).filter(|host| *host != "local")
}

/// `command` with its session server on `host`, or here without one.
pub fn on_host(command: &[String], host: Option<&str>) -> Vec<String> {
    let mut command = command.to_vec();
    if let Some(at) = command.iter().position(|arg| arg == "--on") {
        command.drain(at..(at + 2).min(command.len()));
    }
    command.extend(host.into_iter().flat_map(|host| ["--on".to_string(), host.to_string()]));
    command
}

/// The other computers `program connect --hosts` lists, each with whether it is online now.
pub fn hosts(program: &str) -> Vec<(String, bool)> {
    let Ok(output) = isolated(program).args(["connect", "--hosts"]).output() else { return Vec::new() };
    let listed = String::from_utf8_lossy(&output.stdout).into_owned();
    listed.lines().filter_map(|line| line.split_once(' ')).map(|(host, state)| (host.to_string(), state == "online")).collect()
}

/// Where the session server runs: here, under `home`, or on `host`, reached through `program connect`.
enum Link {
    Here(PathBuf),
    On { program: String, host: String },
}

type Reader = BufReader<Box<dyn Read + Send>>;

enum Connection {
    Socket(local_socket::Stream),
    Relay(Child),
}

impl Connection {
    fn shutdown(&mut self) {
        match self {
            Connection::Socket(stream) => {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            Connection::Relay(child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Write for Connection {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Connection::Socket(stream) => stream.write(bytes),
            Connection::Relay(child) => child.stdin.as_mut().expect("the relay's stdin is piped").write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Connection::Socket(stream) => stream.flush(),
            Connection::Relay(child) => child.stdin.as_mut().expect("the relay's stdin is piped").flush(),
        }
    }
}

impl Attach {
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        let (ended, end) = async_channel::bounded(1);
        let mut message = json!({"prompt": blocks});
        {
            let mut state = self.state.lock().unwrap();
            if state.offline || state.closed {
                return Err(OFFLINE.into());
            }
            if state.prompt.is_some() {
                return Err("A prompt is already in progress.".into());
            }
            if state.controls {
                state.next_id += 1;
                state.prompt_id = Some(state.next_id);
                message["id"] = json!(state.next_id);
            }
            state.waiting_since = Some(Instant::now());
            state.prompted_by = Some(state.client);
            state.prompt = Some(ended);
        }
        if let Err(error) = self.send(&message) {
            self.state.lock().unwrap().finish_prompt(Err(error));
        }
        let stop_reason = end.recv().await.map_err(|_| "The session server stopped.".to_string())??;
        Ok((stop_reason, None))
    }

    /// Work a live CLI is still monitoring after a successful turn.
    pub fn waiting_on_background(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.background && !state.closed && !state.offline
    }

    pub fn closed(&self) -> bool {
        self.state.lock().unwrap().closed
    }

    /// Whether the history the server sent on connecting is over, so what comes now is new.
    pub fn follows(&self) -> Result<bool, String> {
        let state = self.state.lock().unwrap();
        if state.offline || state.closed { Err(OFFLINE.into()) } else { Ok(!state.replaying) }
    }

    /// Whether the server names its pickers. The one for the model comes once its list has loaded, and until then the
    /// server refuses every prompt.
    pub fn names_options(&self) -> bool {
        self.state.lock().unwrap().controls
    }

    /// This is a hint for the window. Dispatch checks the connection again after a reconnect.
    pub fn supports_handoff(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.thread_handoff && !state.private && !state.closed && !state.offline
    }

    /// Only these connections can prove that a new saved conversation came from this one.
    pub fn supports_previous(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.previous_history && !state.private
    }

    /// Control requests are private to the connection. Never resend one on reconnect: it may have taken effect.
    pub async fn control(&self, control: Value) -> Result<Value, String> {
        let (reply, result) = async_channel::bounded(1);
        self.dispatch(control, reply)?;
        result.recv().await.map_err(|_| "Connection lost before confirmation. Check the session before trying again.".to_string())?
    }

    /// The next prompt the session's own small model guesses. None while its `prompt_suggestions` setting is off and from
    /// an older server.
    pub async fn prompt_suggestion(&self) -> Option<String> {
        self.control(json!({"method": "prompt_suggestion"})).await.ok()?["suggestion"].as_str().map(String::from)
    }

    fn dispatch(&self, mut control: Value, reply: async_channel::Sender<Result<Value, String>>) -> Result<(), String> {
        let (id, mut writer) = {
            let mut state = self.state.lock().unwrap();
            state.check_request(&control)?;
            state.next_id += 1;
            let id = state.next_id;
            let text = control["text"].as_str().unwrap_or_default().trim();
            // Side questions and their cancellation are always answered by id, even on old hosts.
            let side_question = text == "/btw" || text.starts_with("/btw ");
            let pending = if control["method"] == "command" && !side_question {
                if state.panels && !state.panel_request_ids && state.pending.values().any(|other| other.command) {
                    return Err("A session command is still running. Wait for its result before starting another.".into());
                }
                let mut pending = Pending::command(reply);
                pending.opens_document = state.panels && ["/memory open ", "/agents new ", "/agents edit "].iter().any(|command| text.starts_with(command));
                if matches!(text, "/memory" | "/agents") || pending.opens_document {
                    state.edit = None;
                    // A late document must never replace a newer editor's single-use ticket.
                    for previous in state.pending.values_mut() {
                        previous.opens_document = false;
                    }
                }
                pending
            } else {
                if control["method"] == "save_memory" {
                    state.authorize_save(&mut control)?;
                }
                let waits_for_model = control["method"] == "rewind" && control["scope"] == "summary";
                Pending { waits_for_model, command: false, ..Pending::command(reply) }
            };
            state.pending.insert(id, pending);
            // Reserve this very connection while checking its ticket. A reconnect
            // takes the locks in the same order. No state lock is held during I/O.
            (id, self.writer.lock().unwrap())
        };
        control["id"] = json!(id);
        let write = writeln!(*writer, "{}", json!({"control": control}));
        drop(writer);
        if let Err(error) = write {
            self.state.lock().unwrap().pending.remove(&id);
            return Err(format!("Cannot reach the session server: {error}"));
        }
        Ok(())
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.send(&json!({"cancel": true}))
    }

    pub async fn answer_confirmed(&self, request: &Value, answer: Value) -> Result<(), String> {
        let (ack, result) = async_channel::bounded(1);
        {
            let mut state = self.state.lock().unwrap();
            if state.offline || state.closed {
                return Err(OFFLINE.into());
            }
            let id = request.as_str().ok_or("Unknown session request.")?;
            if state.answers.contains_key(id) {
                return Err("Waiting for the session to confirm this answer.".into());
            }
            self.send(&json!({"answer": {"id": id, "result": answer}}))?;
            state.answers.insert(id.into(), ack.into());
        }
        result.recv().await.map_err(|_| LOST_ANSWER_ACK.to_string())?
    }

    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        self.send(&json!({"answer": {"id": request, "result": answer}}))?;
        if !state.mirror {
            state.answered.push(text(request));
        }
        Ok(())
    }

    /// The CLI checks all terminals and event clients on its app loop. Old servers reject
    /// this distinct hello (no capabilities or terminal size) without stopping anything.
    pub fn stop_if_alone(&self, session: &str) -> Result<(), String> {
        const REFUSED: &str = "Cannot confirm exclusive access to this local session. Update Agent CLI or use /detach to leave it running.";
        let (pid, client, generation) = {
            let state = self.state.lock().unwrap();
            if !state.panels || !state.controls || state.managed || state.closed || state.offline || state.replaying || session.is_empty() || state.session != session {
                return Err(REFUSED.into());
            }
            (u32::try_from(state.server).map_err(|_| REFUSED)?, state.client, state.generation.ok_or(REFUSED)?)
        };
        let home = std::env::home_dir().ok_or(REFUSED)?;
        let stream = local_socket::connect(&socket(&home, pid)).map_err(|_| REFUSED)?;
        let timeout = Some(Duration::from_secs(2));
        stream.set_read_timeout(timeout).map_err(|_| REFUSED)?;
        stream.set_write_timeout(timeout).map_err(|_| REFUSED)?;
        let target = json!({"session":session,"pid":pid});
        let request = json!({"protocol":PROTOCOL,"stop_if_alone":target,"client":client,"generation":generation});
        writeln!(&stream, "{request}").map_err(|_| REFUSED)?;
        let mut line = String::new();
        BufReader::new(stream.take(4096)).read_line(&mut line).map_err(|_| REFUSED)?;
        let reply: Value = serde_json::from_str(&line).map_err(|_| REFUSED)?;
        if reply["stopped"] != target {
            return Err(REFUSED.into());
        }
        Ok(())
    }

    /// Lets go of the session, which keeps running in its server.
    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.state.lock().unwrap().closed = true;
        self.writer.lock().unwrap().shutdown();
        std::thread::spawn(|| {})
    }

    /// The pid of the server this window is attached to.
    pub fn server(&self) -> u32 {
        self.state.lock().unwrap().server as u32
    }

    fn send(&self, message: &Value) -> Result<(), String> {
        writeln!(self.writer.lock().unwrap(), "{message}").map_err(|error| format!("Cannot reach the session server: {error}"))
    }
}

impl State {
    fn check_request(&self, control: &Value) -> Result<(), String> {
        if !self.controls {
            return Err("The session server does not support this action. Update Agent CLI on the host and reconnect.".into());
        }
        if matches!(control["method"].as_str(), Some("shell_preview" | "shell_run")) {
            if !self.local_shell {
                return Err("Shell commands require an unrestricted local session with an up-to-date Agent CLI.".into());
            }
            if self.offline || self.closed || self.replaying {
                return Err(OFFLINE.into());
            }
        }
        if matches!(control["method"].as_str(), Some("question_upload" | "question_remove" | "question_answer")) {
            if self.offline || self.closed || self.replaying {
                return Err(OFFLINE.into());
            }
            if !self.question_attachments {
                return Err("Update Agent CLI on the host to attach files. You can still answer without files.".into());
            }
        }
        if control["method"] == "workspace_paths" && !self.workspace_paths {
            return Err("Update Agent CLI on the host for directory suggestions. You can still type the full path.".into());
        }
        if control["method"] == "workspace_files" && control["operation"] == "write" && (!self.workspace_write || self.private) {
            return Err("This session does not allow filesystem:write. Your draft is still here. Ask the host to enable editing and reopen the file.".into());
        }
        if control["method"] == "workspace_files" && !(self.mirror && self.workspace_files) {
            return Err("Update Agent CLI on the remote host and reconnect to browse its files.".into());
        }
        if control["method"] == "previous" {
            if self.private {
                return Err("Private sessions do not have a saved history.".into());
            }
            if !self.previous_history {
                return Err("Update Agent CLI on the host and reconnect to view the earlier conversation.".into());
            }
        }
        if control["handoff"].is_object() || control["method"] == "command" && control["text"].as_str().and_then(|text| text.split_whitespace().next()) == Some("/move") {
            if self.private {
                return Err("Private conversations cannot move between computers.".into());
            }
            if !self.mirror || !self.thread_handoff {
                return Err("Update Agent CLI on both computers and reconnect to move this thread safely.".into());
            }
        }
        Ok(())
    }

    fn authorize_save(&mut self, control: &mut Value) -> Result<(), String> {
        let Some((handle, ticket)) = self.edit else { return Err(EXPIRED_EDIT.into()) };
        if !self.panels || self.offline || self.replaying || control["ticket"].as_u64() != Some(handle) {
            return Err(EXPIRED_EDIT.into());
        }
        self.edit = None;
        control["ticket"] = json!(ticket);
        Ok(())
    }

    fn cursor(&self) -> Option<Cursor> {
        self.seq.map(|seq| Cursor { seq, generation: self.generation })
    }

    fn disconnect(&mut self) {
        self.offline = true;
        self.pending.clear();
        self.edit = None;
        self.controls = false;
        for (_, ack) in self.answers.drain() {
            let _ = ack.reply.try_send(Err(LOST_ANSWER_ACK.into()));
        }
    }

    fn finish_prompt(&mut self, result: Result<String, String>) {
        self.prompt_id = None;
        self.waiting_since = None;
        self.prompted_by = None;
        self.own_turn = false;
        if let Some(prompt) = self.prompt.take() {
            let _ = prompt.try_send(result);
        }
    }
}

/// A session server runs agent session `session` of `command`. On another computer the window cannot tell without
/// asking it, so a session that has started there counts.
pub fn serving(command: &[String], session: &str) -> bool {
    if host(command).is_some() {
        return !session.is_empty();
    }
    std::env::home_dir().is_some_and(|home| running(&home, session).is_some())
}

/// The server that runs agent session `session`, from the cards `agent` sessions write to `~/.agents/peers`.
fn running(home: &Path, session: &str) -> Option<u32> {
    if session.is_empty() {
        return None;
    }
    let cards = std::fs::read_dir(home.join(".agents/peers")).ok()?;
    cards.flatten().find_map(|card| {
        let card: Value = serde_json::from_str(&std::fs::read_to_string(card.path()).ok()?).ok()?;
        let pid = u32::try_from(card["pid"].as_u64()?).ok()?;
        (card["session"] == session && socket(home, pid).exists() && alive(pid)).then_some(pid)
    })
}

/// Idle session servers of the app: the socket of each and what asks it to end.
#[cfg(any(windows, test))]
pub struct Servers(Vec<(PathBuf, Value)>);

/// The app's session servers that run in `folder` or below it: `own` knows them by agent session and process id. One in
/// a turn is an error, and so is a session the user started elsewhere: nothing here said that it would end.
#[cfg(windows)]
pub fn servers_in(folder: &Path, own: impl Fn(&str, u32) -> bool) -> Result<Servers, String> {
    servers_of(&std::env::home_dir().ok_or("No home directory.")?, folder, own)
}

#[cfg(any(windows, test))]
fn servers_of(home: &Path, folder: &Path, own: impl Fn(&str, u32) -> bool) -> Result<Servers, String> {
    let mut servers = Vec::new();
    for card in std::fs::read_dir(home.join(".agents/peers")).into_iter().flatten().flatten() {
        let Some(card) = std::fs::read_to_string(card.path()).ok().and_then(|card| serde_json::from_str::<Value>(&card).ok()) else { continue };
        let Some(pid) = card["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()).filter(|pid| alive(*pid)) else { continue };
        if !card["cwd"].as_str().is_some_and(|cwd| crate::workspace::inside(cwd, folder)) {
            continue;
        }
        let (session, title) = (text(&card["session"]), text(&card["title"]));
        let name = if title.is_empty() { &session } else { &title };
        if card["busy"] == true {
            return Err(format!("The Agent CLI session \"{name}\" works in this folder. Nothing was removed. Wait for its turn to end."));
        }
        if !own(&session, pid) {
            // A session that another one started has no terminal. Once the app has it open, a removal ends it.
            let end = if text(&card["started_by"]).is_empty() {
                "End it with /exit"
            } else {
                "Another session started it. Open it with \"Open Agent CLI session\" in the command palette, which lets this app end it,"
            };
            return Err(format!("The Agent CLI session \"{name}\" is open in this folder, and this app does not end it. Nothing was removed. {end} and try again."));
        }
        servers.push((socket(home, pid), json!({"protocol": PROTOCOL, "stop_session": {"session": session, "pid": pid}})));
    }
    Ok(Servers(servers))
}

#[cfg(windows)]
impl Servers {
    /// Asks each server to end.
    pub fn stop(self) {
        for (socket, request) in self.0 {
            let Ok(stream) = local_socket::connect(&socket) else { continue };
            // The server answers right before it ends. Whoever deletes the folder waits for that.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = writeln!(&stream, "{request}").and_then(|()| BufReader::new(&stream).read_line(&mut String::new()));
        }
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(windows)]
use crate::windows::alive;

fn socket(home: &Path, pid: u32) -> PathBuf {
    home.join(format!(".agents/serve/{pid}.sock"))
}

fn launch(home: &Path, command: &[String], cwd: &str, resume: &str, env: &[(String, String)], limit: Duration) -> Result<u32, String> {
    let (program, args) = command.split_first().ok_or("The agent command is empty.")?;
    let mut args: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if !resume.is_empty() {
        args.extend(["--resume", resume]);
    }
    let started = start_server(program, &args, cwd, super::secrets(env)?)?;
    let deadline = Instant::now() + limit;
    let mut seen = std::collections::HashSet::from([started.pid]);
    loop {
        let running = started.running();
        if let Some(pid) = running.iter().find(|pid| local_socket::connect(&socket(home, **pid)).is_ok()) {
            return Ok(*pid);
        }
        let ended = running.is_empty();
        seen.extend(running);
        if !ended && Instant::now() <= deadline {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        // The server writes why it stopped to its log, next to its socket.
        let log = seen.iter().find_map(|pid| std::fs::read_to_string(socket(home, *pid).with_extension("log")).ok()).unwrap_or_default();
        if !ended {
            started.stop();
            return Err(format!("{program} serve did not listen within {} s and was stopped. {}", limit.as_secs(), log.trim()).trim_end().to_string());
        }
        // An Agent CLI without `--cwd` refuses it before it has a log.
        let why = if log.trim().is_empty() && pull_request::of(Path::new(cwd)).is_some() { "A pull request's worktree needs a newer Agent CLI. Update it and try again." } else { log.trim() };
        return Err(format!("{program} serve stopped before it listened. {why}"));
    }
}

/// What `start_server` started. On Windows that may be a batch file or a script that runs the server, so the server is
/// any process of its job.
pub(crate) struct Started {
    pid: u32,
    /// None when what started has already ended.
    #[cfg(windows)]
    job: Option<crate::windows::Job>,
}

impl Started {
    /// The processes that may be the server; none once it ended.
    pub(crate) fn running(&self) -> Vec<u32> {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            return job.processes();
        }
        if alive(self.pid) { vec![self.pid] } else { Vec::new() }
    }

    fn stop(&self) {
        // SAFETY: plain integers; the process is the one just started.
        #[cfg(unix)]
        unsafe {
            libc::kill(self.pid as i32, libc::SIGTERM);
        }
        #[cfg(windows)]
        match &self.job {
            Some(job) => job.terminate(),
            None => crate::windows::terminate(self.pid),
        }
    }
}

/// CEF opens sockets outside Rust. An attached session may outlive the window, but must not keep
/// its profile, debugger or sockets alive. Leave the spawn error pipe intact until exec.
pub fn isolated(program: &str) -> Command {
    // A pre_exec callback forces std to fork. On macOS CEF's XPC cleanup can deadlock
    // in the child before that callback even runs. Leave std on its posix_spawn path.
    #[cfg(target_os = "macos")]
    {
        crate::prepare_spawn();
        super::onepassword::child_command(program)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::process::CommandExt as _;
        let mut command = super::onepassword::child_command(program);
        // SAFETY: set_fds_cloexec is async-signal-safe and acts only on the forked child.
        unsafe {
            command.pre_exec(|| {
                close_fds::set_fds_cloexec(3, &[]);
                Ok(())
            });
        }
        command
    }
    #[cfg(windows)]
    super::command(program)
}

/// sh starts the server in the background and exits, so the server is no child of the window and outlives it.
#[cfg(unix)]
pub(crate) fn start_server(program: &str, args: &[&str], cwd: &str, env: Vec<(String, String)>) -> Result<Started, String> {
    let mut command = isolated("/bin/sh");
    command.envs(env).args([
        "-c",
        r#"command -v -- "$0" >/dev/null || exit 127
"$0" serve "$@" </dev/null >/dev/null 2>&1 & echo $!"#,
        program,
    ]);
    if let Some(found) = pull_request::start_in(&mut command, Path::new(cwd)) {
        command.arg("--cwd").arg(found.dir);
    }
    let output = command.args(args).output().map_err(|error| format!("Cannot start {program} serve: {error}"))?;
    if output.status.code() == Some(127) {
        return Err(format!("Cannot start {program} serve: {program} was not found on PATH."));
    }
    let pid = String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|_| format!("Cannot start {program} serve: sh exited with {}.", output.status))?;
    Ok(Started { pid })
}

/// A child outlives the window on Windows; on a hidden console of its own, as `agent serve` starts its own servers.
#[cfg(windows)]
pub(crate) fn start_server(program: &str, args: &[&str], cwd: &str, env: Vec<(String, String)>) -> Result<Started, String> {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    let start = super::how_to_start(program, &env);
    let mut command = super::onepassword::child_command(&start.program);
    command.args(start.args).envs(start.env.iter().copied()).envs(env).arg("serve");
    if let Some(found) = pull_request::start_in(&mut command, Path::new(cwd)) {
        command.arg("--cwd").arg(found.dir);
    }
    let child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Cannot start {program} serve: {error}"))?;
    Ok(Started { pid: child.id(), job: crate::windows::Job::for_server(&child).ok() })
}

/// Says hello for events, resuming after `seq` of server `pid` when given.
fn connect(home: &Path, pid: u32, cursor: Option<Cursor>, max_mode: &str, panels: bool, tools: &[Value]) -> Result<(Connection, Reader), String> {
    let stream = local_socket::connect(&socket(home, pid)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    writeln!(&stream, "{}", hello(pid, cursor, max_mode, panels, tools)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    stream.set_read_timeout(Some(SILENCE)).map_err(|error| error.to_string())?;
    let reader: Reader = BufReader::new(Box::new(stream.try_clone().map_err(|error| error.to_string())?));
    Ok((Connection::Socket(stream), reader))
}

fn hello(pid: u32, cursor: Option<Cursor>, max_mode: &str, panels: bool, tools: &[Value]) -> Value {
    let mut caps = vec!["events", "session_controls", "mode_guard", "workspace_paths", "workspace_files", "workspace_write", "thread_handoff", "previous_history", "question_attachments"];
    if !max_mode.is_empty() {
        caps.push("mode_limit");
    }
    if panels {
        caps.extend(["plugin_panels", "memory_documents", "panel_request_ids"]);
        if max_mode.is_empty() {
            caps.push("local_shell");
        }
    }
    // A relay removes `plugin_status`: with it a session server knows that the tools come from its own computer. It
    // shows a limited window no status all the same.
    if (panels && max_mode.is_empty()) || !tools.is_empty() {
        caps.push("plugin_status");
    }
    if !tools.is_empty() {
        caps.push("client_tools");
    }
    let mut hello = json!({"protocol": PROTOCOL, "version": env!("CARGO_PKG_VERSION"), "capabilities":caps});
    if !tools.is_empty() {
        hello["mcp_servers"] = json!(tools);
    }
    if !max_mode.is_empty() {
        hello["max_mode"] = json!(max_mode);
    }
    if let Some(cursor) = cursor {
        hello["resume"] = json!({"server": pid, "seq": cursor.seq});
        if let Some(generation) = cursor.generation {
            hello["resume"]["generation"] = json!(generation);
        }
    }
    hello
}

/// `program connect --on host target`, which relays its stdin and stdout to the server and does the tailnet's owner
/// checks; it ends when the connection goes silent, so its stdout needs no timeout here.
fn relay(link: &Link, target: &[&str], resume: Option<(u32, Cursor)>, max_mode: &str) -> Result<(Connection, Reader), String> {
    let Link::On { program, host } = link else { unreachable!("only a host is reached through a relay") };
    let mut child = isolated(program)
        .args(["connect", "--on", host])
        .args(target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start {program} connect: {error}"))?;
    let (pid, seq) = resume.map_or((0, None), |(pid, seq)| (pid, Some(seq)));
    let stdin = child.stdin.as_mut().expect("the relay's stdin is piped");
    let _ = writeln!(stdin, "{}", hello(pid, seq, max_mode, false, &[]));
    let mut reader: Reader = BufReader::new(Box::new(child.stdout.take().expect("the relay's stdout is piped")));
    // An empty first read is a relay that could not reach the host; its stderr says why.
    if reader.fill_buf().map_or(true, |buffer| buffer.is_empty()) {
        let mut why = String::new();
        let _ = child.stderr.take().expect("the relay's stderr is piped").read_to_string(&mut why);
        let _ = child.wait();
        return Err(format!("Cannot reach {host}: {}", why.trim().trim_start_matches("error: ")));
    }
    Ok((Connection::Relay(child), reader))
}

/// Turns the server's lines into events until the window lets go; a dropped connection to a server that still
/// runs, as after its /reload, resumes from the last seq.
fn read(server: &Server, mut reader: Reader, writer: &Mutex<Connection>, state: &Mutex<State>, events: &async_channel::Sender<Event>) {
    let mut failure = None;
    loop {
        for line in (&mut reader).lines().map_while(Result::ok) {
            let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
            let (batch, closed) = {
                let mut state = state.lock().unwrap();
                (apply(&mut state, &line), state.closed)
            };
            for event in batch {
                if events.send_blocking(event).is_err() {
                    return;
                }
            }
            if closed {
                writer.lock().unwrap().shutdown();
                break;
            }
        }
        let (pid, cursor, expected, closed, private) = {
            let mut state = state.lock().unwrap();
            state.disconnect();
            (state.server as u32, state.cursor(), state.session.clone(), state.closed, state.private)
        };
        if closed || pid == 0 {
            break;
        }
        let _ = events.send_blocking(Event::Link { up: false });
        match reconnect(server, pid, cursor, state) {
            Some((mut connection, mut next)) => {
                let handshake = handshake(&mut next, &expected, &server.max_mode, private);
                let (greeting, session) = match handshake {
                    Ok(hello) => hello,
                    Err(error) => {
                        connection.shutdown();
                        // Keep this reason visible: an unexpected session is not an ordinary stop.
                        failure = Some(error);
                        break;
                    }
                };
                let mut state = state.lock().unwrap();
                if state.closed {
                    connection.shutdown();
                    break;
                }
                let mut writer = writer.lock().unwrap();
                writer.shutdown();
                *writer = connection;
                reader = next;
                apply(&mut state, &greeting);
                for event in apply(&mut state, &session) {
                    let _ = events.send_blocking(event);
                }
                let _ = events.send_blocking(Event::Link { up: true });
            }
            None => break,
        }
    }
    let mut state = state.lock().unwrap();
    if !state.closed {
        let text = failure.clone().unwrap_or_else(|| {
            if state.private {
                "The private session server stopped. This view stays available until you quit. Copy anything you need before closing the window.".into()
            } else {
                "The session server stopped. Your saved conversation is available. Reopen the session to reconnect.".into()
            }
        });
        let _ = events.send_blocking(Event::Error { text });
    }
    state.closed = true;
    state.pending.clear();
    state.finish_prompt(Err(failure.unwrap_or_else(|| "The session server stopped.".into())));
}

/// The server that took over from `pid`: Windows has no exec, so /reload starts one under a pid of its own, which the
/// old one names here before it exits.
fn successor(home: &Path, pid: u32) -> Option<u32> {
    std::fs::read_to_string(socket(home, pid).with_extension("reloaded")).ok()?.trim().parse().ok()
}

/// The server again while its process or the one that took over runs, for at most `START_TIMEOUT`.
fn reconnect(server: &Server, mut pid: u32, seq: Option<Cursor>, state: &Mutex<State>) -> Option<(Connection, Reader)> {
    let deadline = Instant::now() + START_TIMEOUT;
    let link = &server.link;
    while Instant::now() < deadline && !state.lock().unwrap().closed {
        let connected = match link {
            Link::Here(home) => {
                // Looked at before the file, which a server that has exited had already written.
                let running = alive(pid);
                match successor(home, pid) {
                    Some(next) => pid = next,
                    None if running => {}
                    None => return None,
                }
                connect(home, pid, seq, &server.max_mode, server.panels, &server.tools)
            }
            // shortcut: a host whose server has stopped is retried until the deadline, as the relay's exit does not
            // tell a refusal from a dropped network; give `agent connect` an exit code for refusals if that wait bites.
            Link::On { .. } => relay(link, &["--server", &pid.to_string()], seq.map(|seq| (pid, seq)), &server.max_mode),
        };
        if let Ok(connected) = connected {
            return Some(connected);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// The unsequenced Page message is a one-shot request from the CLI, never a general link opener.
/// A remote CLI must not direct a local browser to a different process on this computer.
fn page_address(url: &str, local: bool) -> bool {
    use std::net::{IpAddr, SocketAddr};
    let Some((host, path)) = url.strip_prefix("http://").and_then(|s| s.split_once('/')) else { return false };
    let Ok(addr) = host.parse::<SocketAddr>() else { return false };
    let Some((token, number)) = path.split_once('/') else { return false };
    let allowed = match addr.ip() {
        IpAddr::V4(ip) => (local && ip.is_loopback()) || matches!(ip.octets(), [100, 64..=127, ..]),
        IpAddr::V6(ip) => (local && ip.is_loopback()) || matches!(ip.segments(), [0xfd7a, 0x115c, 0xa1e0, ..]),
    };
    allowed
        && addr.port() != 0
        && addr.to_string() == host
        && token.len() == 32
        && token.bytes().all(|c| c.is_ascii_hexdigit())
        && number.bytes().all(|c| c.is_ascii_digit())
        && number.parse::<u64>().is_ok_and(|n| n > 0)
}

/// What one server line shows. A prompt of this window is already the thread's own User and TurnStart, and its turn
/// end answers `prompt`; in a replay every line shows.
fn apply(state: &mut State, line: &Value) -> Vec<Event> {
    // Pings at least every five seconds bound the wait even on an otherwise idle connection.
    if state.waiting_since.is_some_and(|sent| sent.elapsed() >= START_TIMEOUT) {
        state.finish_prompt(Err("Agent did not confirm the prompt. Check the conversation before sending it again.".into()));
    }
    state.answers.retain(|_, pending| {
        if pending.sent.elapsed() < START_TIMEOUT {
            return true;
        }
        let _ = pending.reply.try_send(Err("Agent did not confirm the answer in time. Check whether the question is still open before trying again.".into()));
        false
    });
    state.pending.retain(|_, pending| {
        if pending.waits_for_model || pending.sent.elapsed() < START_TIMEOUT {
            return true;
        }
        let _ = pending.reply.try_send(Err("Agent did not confirm the action in time. Check the session before trying again.".into()));
        false
    });
    if line["reloading"] == true {
        state.status_live = false;
        state.seq = None;
        return Vec::new();
    }
    if let Some(status) = line.get("plugin_status") {
        if state.plugin_status
            && state.status_live
            && !state.status_blocked
            && !state.closed
            && !state.offline
            && !state.replaying
            && !state.private
            && line.as_object().is_some_and(|fields| fields.len() == 1)
        {
            return acp::attached_plugin_status(status).into_iter().collect();
        }
        return Vec::new();
    }
    if let Some(proposal) = line.get("moveProposal") {
        if state.mirror
            && state.thread_handoff
            && state.controls
            && state.panels
            && !state.managed
            && !state.private
            && !state.closed
            && !state.replaying
            && !state.offline
            && line.as_object().is_some_and(|fields| fields.len() == 1)
            && let Some(value @ ("offer" | "cancel" | "ready")) = proposal.as_str()
        {
            return vec![Event::MoveProposal { state: value.into() }];
        }
        return Vec::new();
    }
    if let Some(body) = line["push"].as_str() {
        if state.mirror && state.panels && !state.managed && !state.private && !state.closed && !state.replaying && !state.offline && line.get("seq").is_none() {
            let text: String = body.chars().filter(|ch| !ch.is_control()).take(120).collect();
            if !text.trim().is_empty() {
                return vec![Event::Push { text }];
            }
        }
        return Vec::new();
    }
    if let Some(url) = line["open"].as_str() {
        return if state.mirror && !state.closed && !state.replaying && !state.offline && line.get("seq").is_none() && page_address(url, state.panels) {
            vec![Event::OpenPage { url: url.to_owned() }]
        } else {
            Vec::new()
        };
    }
    if let Some(panel) = line.get("plugin_panel") {
        if state.panels && !state.replaying && line.get("seq").is_none() {
            let target = if state.panel_request_ids {
                line["panel_request"].as_u64().and_then(|id| state.pending.get_mut(&id)).filter(|pending| pending.command)
            } else if line.get("panel_request").is_none() {
                state.pending.values_mut().find(|pending| pending.command)
            } else {
                None
            };
            if let Some(pending) = target {
                pending.panel = panel.is_object().then(|| panel.clone());
            } else if line.get("panel_request").is_none() && panel.is_object() && panel["rows"].as_array().is_some_and(Vec::is_empty) {
                return vec![Event::Notice { text: "A plugin opened a panel in Agent CLI.".into() }];
            }
        }
        return Vec::new();
    }
    let control = &line["control"];
    if let Some(id) = control["id"].as_u64() {
        let mut result = control["error"].as_str().map_or_else(|| Ok(control["result"].clone()), |error| Err(error.to_string()));
        if let Some(pending) = state.pending.remove(&id) {
            if let Ok(Value::Object(body)) = &mut result {
                // This field is filled only from the local, ephemeral panel event.
                body.remove("panel");
                if let Some(mut document) = body.remove("document")
                    && pending.opens_document
                    && state.panels
                    && !state.replaying
                    && !state.offline
                    && let Some(ticket) = document["ticket"].as_u64()
                {
                    // CLI tickets can recur when a process restarts. A handle never
                    // crosses adapters and also avoids a lossy u64 round trip in JS.
                    use std::sync::atomic::{AtomicU64, Ordering};
                    static NEXT_EDIT: AtomicU64 = AtomicU64::new(1);
                    let handle = NEXT_EDIT.fetch_add(1, Ordering::Relaxed);
                    state.edit = Some((handle, ticket));
                    document["ticket"] = json!(handle);
                    body.insert("document".into(), document);
                }
                if let Some(panel) = pending.panel {
                    body.insert("panel".into(), panel);
                }
            }
            let _ = pending.reply.try_send(result);
        } else if state.prompt_id == Some(id)
            && let Err(error) = result
        {
            state.finish_prompt(Err(error));
        }
        return Vec::new();
    }
    if let Some(seq) = line["seq"].as_u64() {
        if state.seq.is_some_and(|last| seq <= last) {
            return Vec::new();
        }
        state.seq = Some(seq);
    }
    if let Some(server) = line["server"].as_u64() {
        state.generation = line["generation"].as_u64();
        state.offline = false;
        (state.server, state.client) = (server, line["client"].as_u64().unwrap_or_default());
        state.workspace_paths = line["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "workspace_paths"));
        state.controls = line["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "session_controls"));
        let offered = |name: &str| line["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == name));
        state.workspace_files = state.mirror && state.controls && offered("workspace_files");
        state.workspace_write = state.workspace_files && offered("workspace_write");
        state.previous_history = state.mirror && state.controls && offered("previous_history");
        state.question_attachments = state.mirror && state.controls && offered("question_attachments");
        state.thread_handoff = state.mirror && state.controls && offered("thread_handoff");
        state.local_shell = state.mirror && state.controls && state.panels && !state.managed && offered("local_shell");
        state.plugin_status = state.mirror && state.controls && state.panels && !state.managed && offered("plugin_status");
        state.status_live = false;
        state.status_blocked = true;
        state.panel_request_ids =
            state.panels && state.controls && line["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "plugin_panels") && caps.iter().any(|cap| cap == "panel_request_ids"));
        return Vec::new();
    }
    if let Some(session) = line["session"].as_str().filter(|id| !id.is_empty()) {
        // An in-band replacement needs the same guarantee as a fresh handshake.
        if state.private && line["private"] != true {
            state.closed = true;
            let text = "The host did not confirm private storage for the new session. The connection was closed. Reconnect to a private session.".to_string();
            state.finish_prompt(Err(text.clone()));
            return vec![Event::Error { text }];
        }
        if state.session != session || line["replay"] == true {
            state.edit = None;
            state.background = false;
        }
        state.session = session.to_owned();
        state.replaying = line["replay"] == true;
        state.status_blocked = ["maxMode", "movePending", "moved"].iter().any(|key| line.get(*key).is_some());
        if state.replaying {
            state.status_live = false;
            state.answers.clear();
            state.seq = None;
            state.user.clear();
            state.answered.clear();
            if state.prompt.is_some() {
                state.finish_prompt(Err("The server replaced the history. Check the replay before sending again.".into()));
            }
        }
        state.private |= line["private"] == true;
        let started = Event::Started { private: state.private, agent_session: session.to_string(), resumed: false, version: String::new() };
        let mut events = if state.replaying { vec![Event::Replay, started] } else { vec![started] };
        if state.mirror
            && state.workspace_paths
            && let Some(cwd) = line["cwd"].as_str().filter(|path| !path.is_empty() && !path.contains(char::is_control))
        {
            events.push(Event::WorkspaceChanged { cwd: cwd.into() });
        }
        if state.thread_handoff && !state.private {
            events.push(Event::TransferChanged { transfer: crate::event::ThreadTransfer::from_status(line) });
        }
        return events;
    }
    if line["live"] == true {
        state.replaying = false;
        state.status_live = !state.session.is_empty();
        return Vec::new();
    }
    if let Some(text) = line["steered"].as_str() {
        return vec![Event::Notice { text: format!("Steered: {text}") }];
    }
    let update = &line["update"];
    if update["sessionUpdate"] == "user_message_chunk" {
        state.user.push_str(update["content"]["text"].as_str().unwrap_or_default());
        return Vec::new();
    }
    if update.is_object() {
        // The server sends its account's limits with the context use, as Claude Code's bridge does.
        let limits = acp::claude_limits(update).map(|limits| Event::Limits { limits });
        return limits.into_iter().chain(acp::event(update)).chain(acp::attached_write(update)).collect();
    }
    let request = &line["request"];
    if request.is_object() {
        return acp::request(request["method"].as_str().unwrap_or_default(), &request["id"], &request["params"]).into_iter().collect();
    }
    if let Some(id) = line["resolved"].as_str() {
        if let Some(ack) = state.answers.remove(id) {
            let _ = ack.reply.try_send(Ok(()));
        }
        if !state.replaying
            && let Some(index) = state.answered.iter().position(|answered| answered == id)
        {
            state.answered.remove(index);
            return Vec::new();
        }
        return vec![Event::Answered { request: json!(id), answer: Value::Null }];
    }
    if line["background"] == false {
        state.background = false;
    }
    match line["turn"].as_str() {
        Some("start") => {
            state.background = false;
            let user = std::mem::take(&mut state.user);
            state.own_turn = !state.replaying && state.prompt.is_some() && line["by"].as_u64() == Some(state.prompted_by.unwrap_or(state.client));
            if state.own_turn {
                state.waiting_since = None;
            }
            if state.own_turn && !state.mirror {
                return Vec::new();
            }
            let mut events = Vec::new();
            let attachments: Vec<String> = line["attachments"].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(String::from)).collect();
            if !user.is_empty() || !attachments.is_empty() {
                events.push(Event::User { text: user, attachments });
            }
            events.push(Event::TurnStart);
            events
        }
        Some("end") => {
            state.answers.clear();
            let mut stop_reason = text(&line["stopReason"]);
            let error = line["error"].as_str();
            state.background = error.is_none() && line["background"] == true;
            if state.own_turn {
                if !state.mirror {
                    state.finish_prompt(error.map_or_else(|| Ok(stop_reason.clone()), |error| Err(error.to_string())));
                    return Vec::new();
                }
                state.finish_prompt(Ok(if error.is_some() { "error".to_string() } else { stop_reason.clone() }));
            }
            let mut events = Vec::new();
            if let Some(error) = error {
                events.push(Event::Error { text: error.to_string() });
                stop_reason = "error".into();
            }
            let tokens =
                serde_json::from_value::<Tokens>(line["tokens"].clone()).ok().filter(|t| t.input.checked_add(t.cached).and_then(|n| n.checked_add(t.output)).is_some_and(|minimum| minimum <= t.total));
            if let (Some(elapsed_ms), Some(session_ms)) = (line["elapsedMs"].as_u64(), line["sessionMs"].as_u64())
                && elapsed_ms <= session_ms
            {
                events.push(Event::TurnTiming { elapsed_ms, session_ms });
            }
            events.push(Event::TurnEnd { stop_reason, tokens });
            events
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// Not a test of its own: the program that `a_server_that_a_wrapper_starts_is_found_or_stopped` starts as a server.
    #[test]
    fn the_wrapped_server() {
        let Some(home) = std::env::var_os("ADE_TEST_WRAPPED_SERVER").map(PathBuf::from) else { return };
        let pid = std::process::id();
        std::fs::write(home.join("pid"), pid.to_string()).unwrap();
        let _listener = (!home.join("silent").exists()).then(|| local_socket::bind(&socket(&home, pid)).unwrap());
        std::thread::sleep(Duration::from_secs(120));
    }

    #[test]
    fn a_server_that_a_wrapper_starts_is_found_or_stopped() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".agents/serve")).unwrap();
        let wrapper = home.path().join(if cfg!(windows) { "wrapped.cmd" } else { "wrapped" });
        let server = format!("\"{}\" --exact agents::attach::start_tests::the_wrapped_server", std::env::current_exe().unwrap().display());
        std::fs::write(&wrapper, if cfg!(windows) { format!("@{server}\r\n") } else { format!("#!/bin/sh\nexec {server}\n") }).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&wrapper, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let start = |limit: u64| {
            let env = [("ADE_TEST_WRAPPED_SERVER".to_string(), home.path().to_string_lossy().into_owned())];
            launch(home.path(), &[wrapper.to_string_lossy().into_owned(), "serve".into()], &home.path().to_string_lossy(), "", &env, Duration::from_secs(limit))
        };
        let server = || std::fs::read_to_string(home.path().join("pid")).unwrap().parse::<u32>().unwrap();
        let ended = |pid: u32| crate::workspace::test_support::wait_for("the server to end", || !alive(pid));

        let found = start(30).unwrap();
        assert_eq!(found, server());
        assert!(alive(found), "the server outlives its start");
        #[cfg(unix)]
        // SAFETY: plain integers; the process is the one just started.
        unsafe {
            libc::kill(found as i32, libc::SIGKILL)
        };
        #[cfg(windows)]
        crate::windows::terminate(found);
        ended(found);

        std::fs::write(home.path().join("silent"), "").unwrap();
        let error = start(5).unwrap_err();
        assert!(error.contains("did not listen within 5 s and was stopped"), "{error}");
        ended(server());
    }
}

// Each test drives a fake server written in sh.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn concurrent_plugin_replies_follow_the_request_id_and_never_steal_another_panels_rows() {
        let (window, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut state = State { panels: true, ..State::default() };
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls","plugin_panels","panel_request_ids"]}));
        let attach = Attach { writer: Arc::new(Mutex::new(Connection::Socket(window))), state: Arc::new(Mutex::new(state)) };
        let send = |text: &str| {
            let (reply, result) = async_channel::bounded(1);
            attach.dispatch(json!({"method":"command","text":text}), reply).map(|()| result)
        };
        let older = send("/old").unwrap();
        let newer = send("/new").unwrap();
        let memory = send("/memory open old").unwrap();
        let current = send("/memory open current").unwrap();
        let state = &mut attach.state.lock().unwrap();
        let panel = |title: &str| json!({"title":title,"rows":[{"label":title}]});
        for line in [
            json!({"panel_request":2,"plugin_panel":panel("second")}),
            json!({"panel_request":1,"plugin_panel":panel("first")}),
            json!({"panel_request":0,"plugin_panel":panel("unrelated")}),
            json!({"panel_request":"2","plugin_panel":panel("malformed")}),
            json!({"panel_request":88,"plugin_panel":null}),
            json!({"plugin_panel":panel("untagged")}),
            json!({"seq":7,"panel_request":1,"plugin_panel":null}),
        ] {
            assert!(apply(state, &line).is_empty());
        }
        for id in [4, 2, 3, 1] {
            apply(state, &json!({"control":{"id":id,"result":{"text":"ok","document":{"ticket":id}}}}));
        }
        assert_eq!(newer.try_recv().unwrap().unwrap()["panel"], panel("second"));
        assert_eq!(older.try_recv().unwrap().unwrap()["panel"], panel("first"));
        assert!(memory.try_recv().unwrap().unwrap().get("document").is_none());
        assert!(current.try_recv().unwrap().unwrap()["document"].is_object());
        assert_eq!(state.edit.unwrap().1, 4);
        assert!(matches!(apply(state, &json!({"plugin_panel":{"rows":[]}})).as_slice(), [Event::Notice { .. }]));
        // A reconnect may downgrade to an old host. Never let a delayed tagged panel
        // satisfy the one outstanding anonymous command on that connection.
        apply(state, &json!({"server":42,"client":4,"capabilities":["events","session_controls","plugin_panels"]}));
        assert!(!state.panel_request_ids);
        let (reply, result) = async_channel::bounded(1);
        state.pending.insert(5, Pending::command(reply));
        apply(state, &json!({"plugin_panel":panel("legacy")}));
        apply(state, &json!({"panel_request":5,"plugin_panel":panel("stale")}));
        apply(state, &json!({"control":{"id":5,"result":{}}}));
        assert_eq!(result.try_recv().unwrap().unwrap()["panel"], panel("legacy"));
    }

    #[test]
    fn a_private_side_question_can_be_cancelled_before_its_reply_without_stealing_a_plugin_panel() {
        let (window, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let state = State { controls: true, panels: true, ..State::default() };
        let attach = Attach { writer: Arc::new(Mutex::new(Connection::Socket(window))), state: Arc::new(Mutex::new(state)) };
        let send = |text: &str| {
            let (reply, result) = async_channel::bounded(1);
            attach.dispatch(json!({"method":"command","text":text}), reply).map(|()| result)
        };
        let question = send("/btw Which row?").unwrap();
        let cancel = send("/btw cancel").unwrap();
        let plugin = send("/records").unwrap();
        assert!(send("/btwrong").is_err());
        assert!(send("/help").is_err());
        let state = &mut attach.state.lock().unwrap();
        apply(state, &json!({"plugin_panel":{"rows":[{"label":"private"}]}}));
        apply(state, &json!({"control":{"id":2,"result":{"text":"Closed."}}}));
        apply(state, &json!({"control":{"id":3,"result":{"text":"Selected."}}}));
        apply(state, &json!({"control":{"id":1,"error":"Side conversation cancelled."}}));
        assert_eq!(cancel.try_recv().unwrap().unwrap(), json!({"text":"Closed."}));
        assert_eq!(plugin.try_recv().unwrap().unwrap()["panel"]["rows"][0]["label"], "private");
        assert_eq!(question.try_recv().unwrap().unwrap_err(), "Side conversation cancelled.");
    }

    #[test]
    fn the_servers_account_limits_arrive_with_its_context_use() {
        let update = json!({"sessionUpdate":"usage_update","used":20000,"size":200000,
            "_meta":{"_claude/rateLimit":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.42,"resetsAt":99},"month":{"utilization":0.5,"resetsAt":0}}}}});
        let events = apply(&mut State::default(), &json!({"seq":0,"update":update}));
        let [Event::Limits { limits }, Event::Usage { used: 20000, size: 200000, .. }] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!(limits.windows.iter().map(|window| (window.window.as_str(), window.used.round(), window.resets_at)).collect::<Vec<_>>(), [("5h", 42.0, 99), ("month", 50.0, 0)]);
        assert!(!limits.reached);
    }

    #[test]
    fn attached_writes_survive_replay_and_coexist_with_the_tool_output_exactly_once() {
        let mut state = State::default();
        apply(&mut state, &json!({"session":"a","replay":true}));
        for (seq, path) in [(7, "/root/one.md"), (8, r"C:\work\two.md")] {
            let line = json!({"seq":seq,"update":{
                "sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed",
                "_meta":{"agent":{"wrote":{"path":path,"first":1,"removed":2,"added":1,"hashes":[0xcbf43926_u32]}}},
                "content":[{"type":"diff","path":"/root/stale.md","oldText":"old","newText":"new"}]
            }});
            let events = apply(&mut state, &line);
            assert!(matches!(events.as_slice(), [Event::ToolUpdate { content: Some(content), .. },
                Event::Wrote { path: file, first: 1, removed: 2, added: 1, hashes }]
                if content.len() == 1 && file == path && hashes == &[0xcbf43926_u32]));
            assert!(apply(&mut state, &line).is_empty());
            apply(&mut state, &json!({"live":true}));
        }
    }

    #[test]
    fn attached_writes_from_older_servers_use_the_diff_instead_of_reading_the_file_again() {
        for (old, new, first, removed, hashes) in
            [(None, "123456789\n", 0, 0, vec![0xcbf43926_u32]), (Some("before\nold\nafter\n"), "before\n\nafter\n", 1, 1, vec![0]), (Some("a\nb\n"), "a\n", 1, 1, vec![])]
        {
            let line = json!({"update":{
                "sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed",
                "content":[{"type":"diff","path":"/missing/file.md","oldText":old,"newText":new}]
            }});
            let events = apply(&mut State::default(), &line);
            assert!(matches!(events.as_slice(), [Event::ToolUpdate { .. },
                Event::Wrote { path, first: start, removed: count, added, hashes: actual }]
                if path == "/missing/file.md" && *start == first && *count == removed && *added == hashes.len() && actual == &hashes));
        }
    }

    #[test]
    fn attached_writes_keep_large_file_membership_without_inflating_unbounded_vectors() {
        let line = |added| {
            json!({"update":{
                "sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed",
                "_meta":{"agent":{"wrote":{"path":"/root/one.md","first":2,"removed":1,"added":added,"hashes":[]}}}
            }})
        };
        let long = apply(&mut State::default(), &line(65_537));
        assert!(matches!(long.last(), Some(Event::Wrote { first: 2, added: 65_537, hashes, .. }) if hashes.is_empty()));
        let huge = apply(&mut State::default(), &line(crate::review::PATCH_LIMIT));
        assert!(matches!(huge.last(), Some(Event::Wrote { path, first: 0, removed: 0, added: 0, .. }) if path == "/root/one.md"));
    }

    #[test]
    fn attached_writes_ignore_failures_and_malformed_marks_without_hiding_the_tool() {
        let line = json!({"update":{
            "sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed",
            "_meta":{"agent":{"wrote":{"path":"/root/one.md","first":1,"removed":2,"added":1,"hashes":[0]}}},
            "content":[{"type":"diff","path":"/root/one.md","oldText":"old","newText":"new"}]
        }});
        for (key, value) in [
            ("path", json!("relative")),
            ("path", json!("/root/../escape.md")),
            ("path", json!("/root/\0")),
            ("first", json!(u64::MAX)),
            ("removed", json!(-1)),
            ("added", json!(u64::MAX)),
            ("hashes", json!([u64::MAX])),
            ("hashes", json!([])),
            ("hashes", json!([0, 0])),
        ] {
            let mut bad = line.clone();
            bad["update"]["_meta"]["agent"]["wrote"][key] = value;
            assert!(matches!(apply(&mut State::default(), &bad).as_slice(), [Event::ToolUpdate { .. }]));
        }
        let mut failed = line;
        failed["update"]["status"] = json!("failed");
        assert!(matches!(apply(&mut State::default(), &failed).as_slice(), [Event::ToolUpdate { .. }]));
    }

    #[test]
    fn connecting_in_private_mode_requires_confirmation_from_the_host() {
        for private in [true, false] {
            let greeting = json!({"capabilities":["events"],"server":123,"client":3});
            let session = json!({"session":"a","private":private});
            let mut reader: Reader = BufReader::new(Box::new(std::io::Cursor::new(format!("{greeting}\n{session}\n"))));
            assert_eq!(handshake(&mut reader, "a", "", true).is_ok(), private);
        }
    }

    #[test]
    fn a_private_remote_session_never_falls_back_to_start_or_disk_resume() {
        assert_eq!(remote_target(true, "/tmp/test", ""), ["--private-cwd", "/tmp/test"]);
        assert_eq!(remote_target(true, "/tmp/test", "live"), ["--session", "live"]);
        assert_eq!(remote_target(false, "/tmp/test", "saved"), ["--session", "saved", "--cwd", "/tmp/test"]);
    }

    #[test]
    fn private_is_known_before_playing_a_single_prompt_or_replacing_the_session() {
        let mut state = State::default();
        for replay in [true, false] {
            let events = apply(&mut state, &json!({"session":"temporary","private":true,"replay":replay}));
            assert_eq!(serde_json::to_value(events.last().unwrap()).unwrap()["private"], true);
        }
        let started = apply(&mut State::default(), &json!({"session":"old","replay":false}));
        assert!(serde_json::to_value(&started[0]).unwrap().get("private").is_none());
    }

    #[test]
    fn a_replacement_session_must_confirm_private_storage_again() {
        for replacement in [json!({"session":"next"}), json!({"session":"next","private":false})] {
            let mut state = State::default();
            apply(&mut state, &json!({"session":"private","private":true}));
            let events = apply(&mut state, &replacement);
            assert!(state.closed);
            assert_eq!(state.session, "private");
            assert!(matches!(events.as_slice(), [Event::Error {text}] if text.contains("private")));
        }
    }

    #[test]
    fn shell_reviews_require_a_current_unrestricted_local_window() {
        let control = json!({"method":"shell_preview","text":"!pwd"});
        for (panels, managed) in [(true, false), (false, false), (true, true)] {
            let mut state = State { mirror: true, panels, managed, ..State::default() };
            apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls","local_shell"]}));
            apply(&mut state, &json!({"session":"work","replay":true}));
            assert!(state.check_request(&control).is_err());
            apply(&mut state, &json!({"live":true}));
            assert_eq!(state.check_request(&control).is_ok(), panels && !managed);
            apply(&mut state, &json!({"server":42,"client":4,"capabilities":["events","session_controls"]}));
            assert!(state.check_request(&json!({"method":"shell_run","ticket":42})).is_err());
        }
    }

    #[test]
    fn a_window_lends_tools_only_when_it_has_some() {
        let tools = [json!({"name":"window","command":"/bin/true","args":[],"env":[]})];
        let lent = hello(42, None, "", true, &tools);
        assert!(lent["capabilities"].as_array().unwrap().contains(&json!("client_tools")));
        assert_eq!(lent["mcp_servers"], json!(tools));
        let limited = hello(42, None, "ask", true, &tools);
        assert!(["plugin_status", "client_tools"].iter().all(|name| limited["capabilities"].as_array().unwrap().contains(&json!(name))));
        let plain = hello(42, None, "", true, &[]);
        assert!(!plain.to_string().contains("client_tools") && plain.get("mcp_servers").is_none());
    }

    #[test]
    fn plugin_status_is_live_and_local_and_never_treated_as_an_acp_transcript_item() {
        let offered = |mode: &str, local| hello(42, None, mode, local, &[])["capabilities"].as_array().unwrap().iter().any(|name| name == "plugin_status");
        assert!(offered("", true));
        assert!(!offered("", false) && !offered("ask", true) && !offered("full-access", true));
        let greeting = json!({"server":42,"client":3,"capabilities":["events","session_controls","plugin_status"]});
        let row = json!({"plugin":"orchard","parts":[{"text":"5h ","tone":""},{"text":"42%","tone":"ok"}],"labels":[{"provider":"anthropic","account":"Local","label":"Orchard"}]});
        let status = json!({"plugin_status":[row]});
        let mut state = State { mirror: true, panels: true, ..State::default() };
        assert!(apply(&mut state, &status).is_empty());
        apply(&mut state, &greeting);
        assert!(apply(&mut state, &status).is_empty());
        apply(&mut state, &json!({"session":"work","replay":true}));
        assert!(apply(&mut state, &status).is_empty());
        apply(&mut state, &json!({"live":true}));
        assert_eq!(serde_json::to_value(apply(&mut state, &status)).unwrap(), json!([{"type":"plugin_status","plugins":[row]}]));
        assert_eq!(apply(&mut state, &json!({"plugin_status":[]})), [Event::PluginStatus { plugins: Vec::new() }]);
        assert!(apply(&mut state, &json!({"seq":7,"plugin_status":[row]})).is_empty());
        assert!(state.seq.is_none());
        assert!(acp::event(&json!({"sessionUpdate":"plugin_status","plugins":[row]})).is_none());
        for field in [json!({"maxMode":"ask"}), json!({"movePending":"studio"}), json!({"moved":{"host":"studio","session":"next"}}), json!({"private":true})] {
            let mut session = field;
            session["session"] = json!("work");
            apply(&mut state, &session);
            assert!(apply(&mut state, &status).is_empty());
        }
        for (local, managed, capability) in [(false, false, true), (true, true, true), (true, false, false)] {
            let mut state = State { mirror: true, panels: local, managed, ..State::default() };
            if capability {
                apply(&mut state, &greeting);
            } else {
                apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls"]}));
            }
            apply(&mut state, &json!({"session":"work","replay":false}));
            apply(&mut state, &json!({"live":true}));
            assert!(apply(&mut state, &status).is_empty());
        }
    }

    #[test]
    fn unsafe_or_malformed_plugin_status_never_reaches_a_window() {
        let mut state = State { mirror: true, panels: true, ..State::default() };
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls","plugin_status"]}));
        apply(&mut state, &json!({"session":"work","replay":false}));
        apply(&mut state, &json!({"live":true}));
        let status =
            json!({"plugin_status":[{"plugin":"orchard","parts":[{"text":"5h ","tone":"warn"},{"text":"75%","tone":"error"}],"labels":[{"provider":"local","account":"Annual","label":"Fresh"}]}]});
        assert_eq!(apply(&mut state, &status).len(), 1);
        let unsafe_text = [
            "sk-fake",
            "uf_test_value",
            "12345678-9abc-4def-8012-3456789abcde",
            "123456789abc4def80123456789abcde",
            "Bearer test-value",
            "api key abc",
            "Refresh_token demo",
            "password short",
            "Authorization example",
            "ya29.short",
            "xoxb-fake",
            "test\nunsafe",
            "\u{202e}unsafe",
            &"x".repeat(129),
        ];
        for (case, bad) in unsafe_text.into_iter().enumerate() {
            for pointer in [
                "/plugin_status/0/plugin",
                "/plugin_status/0/parts/0/text",
                "/plugin_status/0/parts/0/tone",
                "/plugin_status/0/labels/0/provider",
                "/plugin_status/0/labels/0/label",
                "/plugin_status/0/labels/0/account",
            ] {
                let mut invalid = status.clone();
                *invalid.pointer_mut(pointer).unwrap() = json!(bad);
                assert!(apply(&mut state, &invalid).is_empty(), "case {case}, {pointer}");
            }
        }
        for (first, last) in [("s", "k-sample"), ("Bea", "rer fixture"), ("api", "key value"), ("12345678-9abc-4def-", "8012-3456789abcde")] {
            let mut split = status.clone();
            split["plugin_status"][0]["parts"][0]["text"] = json!(first);
            split["plugin_status"][0]["parts"][1]["text"] = json!(last);
            assert!(apply(&mut state, &split).is_empty());
        }
        let mut malformed = status.clone();
        malformed["plugin_status"][0]["parts"][0]["tone"] = json!("magenta");
        assert!(apply(&mut state, &malformed).is_empty());
        assert!(apply(&mut state, &json!({"plugin_status":vec![status["plugin_status"][0].clone();33]})).is_empty());
    }

    #[test]
    fn pushes_require_a_live_unrestricted_local_connection_and_are_not_replayed() {
        let local = || State { mirror: true, panels: true, ..State::default() };
        let push = json!({"push":"First\nsecond"});
        assert!(matches!(apply(&mut local(), &push).as_slice(),[Event::Push{text}] if text=="Firstsecond"));
        for mut state in [
            State { managed: true, ..local() },
            State { private: true, ..local() },
            State { panels: false, ..local() },
            State { offline: true, ..local() },
            State { replaying: true, ..local() },
            State { closed: true, ..local() },
        ] {
            assert!(apply(&mut state, &push).is_empty());
        }
        assert!(apply(&mut local(), &json!({"seq":7,"push":"old"})).is_empty());
    }

    #[test]
    fn the_cli_reports_uncached_usage_and_active_session_time() {
        let mut state = State { mirror: true, ..State::default() };
        let updates = apply(&mut state, &json!({"turn":"end","stopReason":"max_tokens","tokens":{"input":10,"output":9,"cached":40,"total":61},"elapsedMs":1200,"sessionMs":3400}));
        assert!(
            matches!(updates.as_slice(), [Event::TurnTiming{elapsed_ms:1200, session_ms:3400},Event::TurnEnd{tokens:Some(Tokens{input:10,output:9,cached:40,total:61}),stop_reason}] if stop_reason=="max_tokens")
        );
    }

    #[test]
    fn a_page_is_a_live_request_not_a_link_from_replayed_or_arbitrary_content() {
        let local = "http://127.0.0.1:4891/0123456789abcdef0123456789abcdef/1";
        let peer = "http://100.64.1.1:4891/0123456789abcdef0123456789abcdef/2";
        let mut state = State { mirror: true, panels: true, ..State::default() };
        for url in [local, peer] {
            let events = apply(&mut state, &json!({"open":url}));
            assert_eq!(events.len(), 1);
            assert_eq!(serde_json::to_value(&events[0]).unwrap(), json!({"type":"open_page","url":url}));
        }
        for url in ["file:///tmp/x.html", "https://example.test/", "http://127.0.0.1:8080/unknown/0", "http://192.0.2.1:4891/0123456789abcdef0123456789abcdef/1"] {
            assert!(apply(&mut state, &json!({"open":url})).is_empty());
        }
        state.panels = false;
        assert!(apply(&mut state, &json!({"open":local})).is_empty());
        assert_eq!(apply(&mut state, &json!({"open":peer})).len(), 1);
        state.replaying = true;
        assert!(apply(&mut state, &json!({"open":peer})).is_empty());
        state.replaying = false;
        assert!(apply(&mut state, &json!({"seq":7,"open":peer})).is_empty());
    }

    #[test]
    fn an_exec_changes_the_generation_without_changing_the_server_pid() {
        let mut state = State::default();
        apply(&mut state, &json!({"server":42,"client":3,"generation":81}));
        apply(&mut state, &json!({"session":"a","replay":true}));
        apply(&mut state, &json!({"live":true}));
        apply(&mut state, &json!({"seq":7,"session":"b","replay":false}));
        assert_eq!(state.session, "b");
        let message = hello(42, state.cursor(), "ask", true, &[]);
        assert_eq!(message["resume"], json!({"server":42,"seq":7,"generation":81}));
        assert_eq!(
            message["capabilities"],
            json!([
                "events",
                "session_controls",
                "mode_guard",
                "workspace_paths",
                "workspace_files",
                "workspace_write",
                "thread_handoff",
                "previous_history",
                "question_attachments",
                "mode_limit",
                "plugin_panels",
                "memory_documents",
                "panel_request_ids"
            ])
        );
        apply(&mut state, &json!({"reloading":true}));
        assert!(state.cursor().is_none());
        apply(&mut state, &json!({"server":42,"client":1,"generation":82}));
        apply(&mut state, &json!({"session":"b","replay":true}));
        assert!(!apply(&mut state, &json!({"seq":1,"turn":"start"})).is_empty());
        let greeting = hello(42, state.cursor(), "", false, &[]);
        assert_eq!(greeting["resume"], json!({"server":42,"seq":1,"generation":82}));
        assert_eq!(
            greeting["capabilities"],
            json!(["events", "session_controls", "mode_guard", "workspace_paths", "workspace_files", "workspace_write", "thread_handoff", "previous_history", "question_attachments"])
        );
        apply(&mut state, &json!({"server":42,"client":2}));
        assert_eq!(hello(42, state.cursor(), "", false, &[])["resume"], json!({"server":42,"seq":1}));
    }

    #[test]
    fn a_plugin_panel_is_returned_only_to_the_local_command_that_requested_it() {
        let mut state = State { panels: true, ..Default::default() };
        let (reply, result) = async_channel::bounded(1);
        state.pending.insert(3, Pending::command(reply));
        let panel = json!({"title":"Decide","rows":[{"command":"/plugins select 14 0","label":"A","detail":"one"}]});
        assert!(apply(&mut state, &json!({"plugin_panel":panel})).is_empty());
        assert!(apply(&mut state, &json!({"control":{"id":3,"result":{"text":"ok"}}})).is_empty());
        assert_eq!(result.try_recv().unwrap().unwrap()["panel"], panel);
        assert_eq!(state.seq, None);
        for (local, line) in [(false, json!({"plugin_panel":panel})), (true, json!({"seq":5,"plugin_panel":panel}))] {
            state.panels = local;
            let (reply, result) = async_channel::bounded(1);
            state.pending.insert(4, Pending::command(reply));
            apply(&mut state, &line);
            apply(&mut state, &json!({"control":{"id":4,"result":{"text":"ok"}}}));
            assert_eq!(result.try_recv().unwrap().unwrap(), json!({"text":"ok"}));
        }
    }

    #[test]
    fn memory_documents_do_not_arrive_in_an_unrelated_command_or_from_a_remote_host() {
        for local in [true, false] {
            let mut state = State { panels: local, ..Default::default() };
            let (reply, result) = async_channel::bounded(1);
            state.pending.insert(2, Pending::command(reply));
            let doc = json!({"ticket":8,"path":"/tmp/doc.md","content":"private"});
            apply(&mut state, &json!({"control":{"id":2,"result":{"text":"ok","document":doc}}}));
            assert_eq!(result.try_recv().unwrap().unwrap(), json!({"text":"ok"}));
        }
    }

    #[test]
    fn memory_handles_are_single_use_and_bound_to_the_original_connection() {
        let open = |state: &mut State| {
            let (reply, result) = async_channel::bounded(1);
            state.pending.insert(9, Pending { opens_document: true, ..Pending::command(reply) });
            let doc = json!({"ticket":u64::MAX,"path":"/tmp/doc.md","content":"private"});
            apply(state, &json!({"control":{"id":9,"result":{"document":doc}}}));
            result.try_recv().unwrap().unwrap()["document"]["ticket"].as_u64().unwrap()
        };
        let mut state = State { panels: true, ..Default::default() };
        let stale = open(&mut state);
        state.disconnect();
        assert!(state.authorize_save(&mut json!({"ticket":stale})).is_err());
        state.offline = false;
        let handle = open(&mut state);
        assert!(state.authorize_save(&mut json!({"ticket":stale})).is_err());
        let mut message = json!({"ticket":handle});
        state.authorize_save(&mut message).unwrap();
        assert_eq!(message["ticket"], u64::MAX);
        assert!(state.authorize_save(&mut json!({"ticket":handle})).is_err());
    }

    #[test]
    fn an_unconfirmed_answer_cannot_wait_forever_on_a_healthy_connection() {
        let mut state = State::default();
        let (reply, result) = async_channel::bounded(1);
        state.answers.insert("q".into(), Answer { sent: Instant::now() - START_TIMEOUT, reply });
        apply(&mut state, &json!({"ping":true}));
        assert!(result.try_recv().unwrap().is_err());
        assert!(state.answers.is_empty());
        assert!(matches!(apply(&mut state, &json!({"seq":3,"resolved":"q"})).as_slice(), [Event::Answered { .. }]));
    }

    #[test]
    fn a_control_times_out_unless_it_waits_for_the_model_and_a_lost_connection_ends_both() {
        let mut state = State::default();
        let mut replies = Vec::new();
        for (id, waits_for_model) in [(1, false), (2, true)] {
            let (reply, result) = async_channel::bounded(1);
            state.pending.insert(id, Pending { waits_for_model, sent: Instant::now() - START_TIMEOUT, ..Pending::command(reply) });
            replies.push(result);
        }
        apply(&mut state, &json!({"ping":true}));
        assert!(replies[0].try_recv().unwrap().is_err());
        assert!(replies[1].try_recv().is_err() && state.pending.contains_key(&2));
        state.disconnect();
        assert!(!matches!(replies[1].try_recv(), Err(async_channel::TryRecvError::Empty)));
        assert!(state.pending.is_empty());
    }

    #[test]
    fn only_a_resolution_confirms_the_answer_and_a_lost_connection_releases_waiters() {
        let mut state = State { mirror: true, ..Default::default() };
        let (ack, result) = async_channel::bounded(1);
        state.answers.insert("q".into(), ack.into());
        apply(&mut state, &json!({"seq":7,"resolved":"other"}));
        assert!(result.try_recv().is_err());
        let shown = apply(&mut state, &json!({"seq":8,"resolved":"q"}));
        assert_eq!(result.try_recv(), Ok(Ok(())));
        assert!(matches!(shown.as_slice(), [Event::Answered {request,answer}] if request=="q" && answer.is_null()));
        let (ack, result) = async_channel::bounded(1);
        state.answers.insert("p".into(), ack.into());
        state.disconnect();
        assert_eq!(result.try_recv(), Ok(Err("The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again.".into())));
        assert!(state.answers.is_empty());
    }

    #[test]
    fn steering_is_visible_once_and_does_not_start_a_new_turn() {
        let mut state = State::default();
        let entry = json!({"seq":7,"steered":"check tests"});
        let output = lines(&mut state, &[entry.clone(), entry]);
        assert!(matches!(output.as_slice(), [Event::Notice { text }] if text.contains("check tests")));
    }

    #[test]
    fn a_window_follows_a_windows_reload_to_the_new_pid() {
        let home = PathBuf::from(format!("/tmp/ade-t3-successor-{}", std::process::id()));
        let (old, new) = (999_999_999, std::process::id());
        let address = socket(&home, new);
        std::fs::create_dir_all(address.parent().unwrap()).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(&address).unwrap();
        let server = Server { link: Link::Here(home.clone()), panels: false, max_mode: String::new(), tools: Vec::new() };
        let state = Mutex::new(State::default());
        assert!(reconnect(&server, old, None, &state).is_none(), "a server that stopped has no successor");
        std::fs::write(socket(&home, old).with_extension("reloaded"), new.to_string()).unwrap();
        let connected = reconnect(&server, old, None, &state);
        std::fs::remove_dir_all(home).unwrap();
        assert!(connected.is_some());
    }

    #[test]
    fn missing_server_fails_without_waiting_for_a_socket() {
        let error = start_server("ade-unknown-executable-6517", &[], "/", Vec::new()).err().unwrap();
        assert!(error.contains("not found on PATH"), "{error}");
    }

    #[test]
    fn the_session_does_not_inherit_the_windows_open_descriptors() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let file = std::fs::File::open("/dev/null").unwrap();
        // An inheritable descriptor like the ones CEF opens outside std.
        let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 100) };
        assert!(fd >= 100);
        let _owned = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut child = isolated("sh");
        child.args(["-c", &format!("test ! -e /dev/fd/{fd}")]);
        assert!(child.status().unwrap().success());
        // The parent can still use the descriptor.
        assert_ne!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, -1);
    }

    #[test]
    fn a_rejected_prompt_can_be_retried_but_a_failed_turn_is_not_resubmitted() {
        let (reply, result) = async_channel::bounded(1);
        let mut state = State { mirror: true, prompt: Some(reply), prompt_id: Some(1), prompted_by: Some(4), ..Default::default() };
        apply(&mut state, &json!({"control":{"id":1,"error":"busy"}}));
        assert_eq!(result.try_recv(), Ok(Err("busy".to_string())));
        let (reply, result) = async_channel::bounded(1);
        state.prompt = Some(reply);
        state.prompted_by = Some(4);
        let output = lines(&mut state, &[json!({"turn":"start","by":4}), json!({"turn":"end","error":"quota"})]);
        assert!(matches!(output.as_slice(), [Event::TurnStart, Event::Error { .. }, Event::TurnEnd { stop_reason, .. }] if stop_reason == "error"));
        assert_eq!(result.try_recv(), Ok(Ok("error".to_string())));
    }

    fn lines(state: &mut State, lines: &[Value]) -> Vec<Event> {
        lines.iter().flat_map(|line| apply(state, line)).collect()
    }

    #[test]
    fn background_state_expires_on_completion_failure_or_a_legacy_turn() {
        let mut state = State::default();
        for next in [json!({"background":false}), json!({"turn":"start"}), json!({"turn":"end","background":true,"error":"failed"}), json!({"turn":"end"}), json!({"session":"next","replay":true})] {
            apply(&mut state, &json!({"turn":"end","background":true}));
            assert!(state.background);
            apply(&mut state, &next);
            assert!(!state.background, "{next}");
        }
    }

    #[test]
    fn a_repeated_chunk_after_reconnect_is_ignored_but_a_new_replay_can_start_at_zero() {
        let chunk = json!({"seq":0, "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"once"}}});
        let mut state = State::default();
        let got = lines(
            &mut state,
            &[
                json!({"server":1,"client":3,"capabilities":["events"]}),
                json!({"session":"a","replay":true}),
                chunk.clone(),
                json!({"live":true}),
                json!({"server":1,"client":4,"capabilities":["events"]}),
                json!({"session":"a","replay":false}),
                chunk.clone(),
                json!({"live":true}),
                json!({"server":2,"client":5,"capabilities":["events"]}),
                json!({"session":"a","replay":true}),
                chunk,
            ],
        );
        assert_eq!(got.iter().filter(|event| matches!(event, Event::AgentText { .. })).count(), 2);
    }

    #[test]
    fn answer_files_are_sent_only_to_a_negotiated_window_connection() {
        let offer = json!({"server":42,"client":3,"capabilities":["events","session_controls","question_attachments"]});
        for method in ["question_upload", "question_remove", "question_answer"] {
            let mut state = State { mirror: true, ..State::default() };
            let request = json!({"method":method});
            apply(&mut state, &offer);
            assert!(state.check_request(&request).is_ok());
            state.private = true;
            assert!(state.check_request(&request).is_ok());
            state.offline = true;
            assert_eq!(state.check_request(&request).unwrap_err(), OFFLINE);
            apply(&mut state, &json!({"server":42,"client":4,"capabilities":["events","session_controls"]}));
            assert!(state.check_request(&request).is_err());
            state.mirror = false;
            apply(&mut state, &offer);
            assert!(state.check_request(&request).is_err());
        }
    }

    #[test]
    fn history_reads_require_a_saved_window_session_and_a_current_negotiation() {
        let mut state = State { mirror: true, ..State::default() };
        let previous = json!({"method":"previous"});
        let offer = json!({"server":42,"client":3,"capabilities":["events","session_controls","previous_history"]});
        apply(&mut state, &offer);
        assert!(state.check_request(&previous).is_ok());
        state.private = true;
        assert!(state.check_request(&previous).is_err());
        state.private = false;
        apply(&mut state, &json!({"server":42,"client":4,"capabilities":["events","session_controls"]}));
        assert!(state.check_request(&previous).is_err());
        state.mirror = false;
        apply(&mut state, &offer);
        assert!(state.check_request(&previous).is_err());
    }

    #[test]
    fn workspace_edits_are_never_inferred_from_read_access_or_an_old_connection() {
        let mut state = State { mirror: true, ..Default::default() };
        let request = json!({"method":"workspace_files","operation":"write","path":"one.md","revision":"r","text":"two"});
        let read = json!({"server":1,"capabilities":["session_controls","workspace_files"]});
        let edit = json!({"server":2,"capabilities":["session_controls","workspace_files","workspace_write"]});
        apply(&mut state, &read);
        assert!(state.check_request(&request).is_err());
        apply(&mut state, &edit);
        assert!(state.check_request(&request).is_ok());
        state.private = true;
        assert!(state.check_request(&request).is_err());
        state.private = false;
        apply(&mut state, &read);
        assert!(state.check_request(&request).is_err());
        apply(&mut state, &json!({"server":3,"capabilities":["session_controls","workspace_write"]}));
        assert!(state.check_request(&request).is_err());
    }

    #[test]
    fn window_extensions_are_negotiated_again_after_reconnect() {
        let mut state = State { mirror: true, ..State::default() };
        let list = json!({"method":"workspace_files","operation":"list","cwd":"/work"});
        let transfer = json!({"method":"command","text":"  /move   studio"});
        let status = json!({"session":"source","movePending":"studio"});
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls"]}));
        assert!(state.check_request(&list).is_err());
        assert!(state.check_request(&transfer).is_err());
        assert_eq!(apply(&mut state, &status).len(), 1);
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls","workspace_files","thread_handoff"]}));
        assert!(state.check_request(&list).is_ok());
        assert!(state.check_request(&transfer).is_ok());
        assert!(matches!(&apply(&mut state,&status)[..], [Event::Started{..},Event::TransferChanged{transfer}] if transfer.move_pending.as_deref()==Some("studio")));
        state.private = true;
        assert!(state.check_request(&transfer).is_err());
        state.private = false;
        apply(&mut state, &json!({"server":42,"client":4,"capabilities":["events","session_controls"]}));
        assert!(state.check_request(&list).is_err());
        assert!(state.check_request(&transfer).is_err());
        assert!(state.check_request(&json!({"method":"command","text":"/movie"})).is_ok());
    }

    #[test]
    fn only_a_negotiated_server_can_move_a_window_to_a_worktree() {
        let mut state = State { mirror: true, ..State::default() };
        let moved = json!({"session":"second","replay":false,"cwd":"/checkouts/topic"});
        let old = apply(&mut state, &moved);
        assert!(matches!(&old[..], [Event::Started { .. }]));
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls","workspace_paths"]}));
        let new = apply(&mut state, &moved);
        assert!(matches!(&new[..],[Event::Started{agent_session,..}, Event::WorkspaceChanged{cwd}] if agent_session=="second" && cwd=="/checkouts/topic"));
        let invalid = apply(&mut state, &json!({"session":"other","cwd":"bad\npath","replay":true}));
        assert!(matches!(&invalid[..], [Event::Replay, Event::Started { .. }]));
        apply(&mut state, &json!({"server":42,"client":3,"capabilities":["events","session_controls"]}));
        let downgraded = apply(&mut state, &moved);
        assert!(matches!(&downgraded[..], [Event::Started { .. }]));
    }

    #[test]
    fn reconnect_rejects_the_original_id_after_the_server_changed_sessions() {
        reconnect_after_handoff("original");
    }

    #[test]
    fn losing_the_handoff_reply_never_resends_the_command_to_the_new_session() {
        reconnect_after_handoff("replacement");
    }

    /// Drive the real reader through EOF and the next socket's handshake. The first server
    /// has already performed the handoff but closes before acknowledging the private command.
    fn reconnect_after_handoff(resumed: &str) {
        use std::os::unix::net::{UnixListener, UnixStream};
        let pid = std::process::id();
        let home = PathBuf::from(format!("/tmp/ade-t3-handoff-{resumed}-{pid}"));
        let address = socket(&home, pid);
        std::fs::create_dir_all(address.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(&address).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = Server { link: Link::Here(home.clone()), panels: false, max_mode: String::new(), tools: Vec::new() };
        let (window, first) = UnixStream::pair().unwrap();
        first.set_read_timeout(Some(SILENCE)).unwrap();
        let mut first = BufReader::new(first);
        let reader: Reader = BufReader::new(Box::new(window.try_clone().unwrap()));
        let initial = State { server: u64::from(pid), session: "original".into(), client: 1, generation: Some(81), controls: true, ..State::default() };
        let attach = Attach { writer: Arc::new(Mutex::new(Connection::Socket(window))), state: Arc::new(Mutex::new(initial)) };
        let (events, received) = async_channel::unbounded();
        let (writer, state) = (attach.writer.clone(), attach.state.clone());
        let thread = std::thread::spawn(move || read(&server, reader, &writer, &state, &events));
        let read_message = |peer: &mut BufReader<UnixStream>| -> Value {
            let mut line = String::new();
            peer.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        let (reply, result) = async_channel::bounded(1);
        attach.dispatch(json!({"method":"command","text":"/handoff"}), reply).unwrap();
        assert_eq!(read_message(&mut first)["control"]["text"], "/handoff");
        writeln!(first.get_mut(), "{}", json!({"session":"replacement","replay":true})).unwrap();
        writeln!(first.get_mut(), "{}", json!({"seq":0,"turn":"start"})).unwrap();
        writeln!(first.get_mut(), "{}", json!({"seq":1,"turn":"end","stopReason":"end_turn"})).unwrap();
        writeln!(first.get_mut(), "{}", json!({"live":true})).unwrap();
        drop(first);

        let deadline = Instant::now() + SILENCE;
        let mut second = loop {
            match listener.accept() {
                Ok((stream, _)) => break BufReader::new(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => panic!("No reconnect after a handoff: {error}"),
            }
        };
        second.get_ref().set_read_timeout(Some(SILENCE)).unwrap();
        assert_eq!(read_message(&mut second)["resume"], json!({"server":pid,"seq":1,"generation":81}));
        assert!(result.is_closed() && result.is_empty());
        writeln!(second.get_mut(), "{}", json!({"server":pid,"client":2,"generation":81,"capabilities":["events","session_controls"]})).unwrap();
        writeln!(second.get_mut(), "{}", json!({"session":resumed,"replay":false})).unwrap();
        let mut errors = Vec::new();
        loop {
            assert!(Instant::now() < deadline, "No outcome after a handoff");
            match received.try_recv() {
                Ok(Event::Link { up: true }) => {
                    assert_eq!(resumed, "replacement");
                    let (reply, _result) = async_channel::bounded(1);
                    attach.dispatch(json!({"method":"command","text":"/help"}), reply).unwrap();
                    // This must be the first message after hello. The previous request may have had a side effect.
                    assert_eq!(read_message(&mut second)["control"], json!({"method":"command","text":"/help","id":2}));
                    attach.close().join().unwrap();
                    break;
                }
                Ok(Event::Error { text }) => errors.push(text),
                Ok(Event::Started { agent_session, .. }) => assert_eq!(agent_session, "replacement"),
                Ok(_) => {}
                Err(async_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(10)),
                Err(async_channel::TryRecvError::Closed) => break,
            }
        }
        thread.join().unwrap();
        assert_eq!(attach.state.lock().unwrap().session, "replacement");
        if resumed == "original" {
            assert_eq!(errors.len(), 1);
            assert!(errors[0].contains("opened original instead of replacement"), "{errors:?}");
        } else {
            assert!(errors.is_empty(), "{errors:?}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_reconnect_between_a_prompt_and_its_turn_start_preserves_the_prompt() {
        let mut state = State::default();
        let shown = lines(
            &mut state,
            &[
                json!({"session":"a","replay":true}),
                json!({"live":true}),
                json!({"seq":0,"update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"from a terminal"}}}),
                json!({"session":"a","replay":false}),
                json!({"seq":1,"turn":"start"}),
                json!({"live":true}),
            ],
        );
        assert!(shown.contains(&Event::User { text: "from a terminal".into(), attachments: vec![] }));
    }

    #[test]
    fn a_replay_shows_every_turn_and_a_live_prompt_of_this_window_shows_once() {
        let mut state = State::default();
        let opening = [
            json!({"server": 9, "client": 2, "capabilities": ["events"]}),
            json!({"session": "s1", "replay": true}),
            json!({"seq": 0, "update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "hi"}}}),
            json!({"seq": 1, "turn": "start"}),
            json!({"seq": 2, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hello"}}}),
            json!({"seq": 3, "turn": "end", "stopReason": "end_turn"}),
            json!({"live": true}),
        ];
        let shown = lines(&mut state, &opening);
        assert!(matches!(&shown[..], [Event::Replay, Event::Started { .. }, Event::User { text, .. }, Event::TurnStart, Event::AgentText { .. }, Event::TurnEnd { .. }] if text == "hi"), "{shown:?}");

        let (ended, end) = async_channel::bounded(1);
        state.prompt = Some(ended);
        let own = [
            json!({"seq": 4, "update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "again"}}}),
            json!({"seq": 5, "turn": "start", "by": 2}),
            json!({"seq": 6, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}}}),
            json!({"seq": 7, "turn": "end", "stopReason": "end_turn"}),
        ];
        let shown = lines(&mut state, &own);
        assert!(matches!(&shown[..], [Event::AgentText { text }] if text == "ok"), "{shown:?}");
        assert_eq!(end.try_recv(), Ok(Ok("end_turn".to_string())));
        assert_eq!(state.seq, Some(7));
    }

    #[test]
    fn a_folder_in_which_others_run_a_session_is_not_vacated() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("tree");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::create_dir_all(home.path().join(".agents/peers")).unwrap();
        let folder = crate::workspace::canonicalize(folder).unwrap();
        let card = |name: &str, card: Value| std::fs::write(home.path().join(".agents/peers").join(name), card.to_string()).unwrap();
        let servers = |own: &[&str]| servers_of(home.path(), &folder, |session, _| own.contains(&session)).map(|servers| servers.0.len());
        let mine = |busy: bool| json!({"pid": std::process::id(), "session": "s1", "title": "Mine", "cwd": folder, "busy": busy});
        card("1.json", mine(false));
        // One elsewhere and one whose process is gone ask nothing.
        card("2.json", json!({"pid": std::process::id(), "session": "s2", "cwd": home.path(), "busy": true}));
        card("3.json", json!({"pid": u32::MAX / 2, "session": "s3", "cwd": folder, "busy": true}));
        assert_eq!(servers(&["s1"]), Ok(1));
        card("1.json", mine(true));
        assert!(servers(&["s1"]).unwrap_err().contains("\"Mine\" works in this folder"));
        card("1.json", mine(false));
        card("4.json", json!({"pid": std::process::id(), "session": "s4", "title": "", "cwd": folder.join("sub"), "busy": false}));
        let refused = servers(&["s1"]).unwrap_err();
        assert!(refused.contains("\"s4\" is open in this folder, and this app does not end it") && refused.contains("Nothing was removed"), "{refused}");
        assert!(refused.contains("End it with /exit"), "{refused}");
        card("4.json", json!({"pid": std::process::id(), "session": "s4", "title": "", "cwd": folder.join("sub"), "busy": false, "started_by": "s9"}));
        let refused = servers(&["s1"]).unwrap_err();
        assert!(refused.contains("\"Open Agent CLI session\" in the command palette") && !refused.contains("/exit"), "{refused}");
        // What the text says to do: the app has the session now.
        assert_eq!(servers(&["s1", "s4"]), Ok(2));
    }

    /// A session server with a four-line history: `hi`, `hello`. The first window's prompt gets one line, then the
    /// connection drops; the window reconnects and gets the rest. A later window gets it all as a replay.
    fn fake_server(home: &Path) {
        use std::os::unix::net::UnixListener;
        let pid = std::process::id();
        std::fs::create_dir_all(home.join(".agents/serve")).unwrap();
        std::fs::create_dir_all(home.join(".agents/peers")).unwrap();
        std::fs::write(home.join(format!(".agents/peers/{pid}.json")), json!({"pid": pid, "session": "s1"}).to_string()).unwrap();
        let listener = UnixListener::bind(socket(home, pid)).unwrap();
        let chunk = |kind: &str, text: &str| json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}});
        let log = [
            json!({"seq": 0, "update": chunk("user_message_chunk", "hi")}),
            json!({"seq": 1, "turn": "start"}),
            json!({"seq": 2, "update": chunk("agent_message_chunk", "hello")}),
            json!({"seq": 3, "turn": "end", "stopReason": "end_turn"}),
            json!({"seq": 4, "update": chunk("user_message_chunk", "go")}),
            json!({"seq": 5, "turn": "start", "by": 1}),
            json!({"seq": 6, "update": chunk("agent_message_chunk", "a")}),
            json!({"seq": 7, "update": chunk("agent_message_chunk", "b")}),
            json!({"seq": 8, "turn": "end", "stopReason": "end_turn"}),
        ];
        std::thread::spawn(move || {
            for (client, stream) in (1..).zip(listener.incoming()) {
                let stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let hello: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
                let send = |line: &Value| writeln!(&stream, "{line}").unwrap();
                send(&json!({"server": pid, "client": client, "capabilities": ["events"]}));
                match (client, hello["resume"]["seq"].as_u64()) {
                    (1, None) => {
                        send(&json!({"session": "s1", "replay": true}));
                        log[..4].iter().for_each(send);
                        send(&json!({"live": true}));
                        let prompt: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
                        assert_eq!(prompt["prompt"][0]["text"], "go");
                        log[4..7].iter().for_each(send);
                    }
                    (2, Some(6)) => {
                        send(&json!({"session": "s1", "replay": false}));
                        log[7..].iter().for_each(send);
                        send(&json!({"live": true}));
                        let _ = lines.next();
                    }
                    (3, None) => {
                        send(&json!({"session": "s1", "replay": true}));
                        log.iter().for_each(send);
                        send(&json!({"live": true}));
                        let _ = lines.next();
                    }
                    other => panic!("unexpected hello {other:?}"),
                }
            }
        });
    }

    /// The next `count` events the thread shows, past the connection's ups and downs.
    fn shown(received: &async_channel::Receiver<Event>, count: usize) -> Vec<String> {
        let mut shown = Vec::new();
        while shown.len() < count {
            shown.push(match received.recv_blocking().unwrap() {
                Event::Link { .. } => continue,
                Event::User { text, .. } => format!("user {text}"),
                Event::AgentText { text } => format!("agent {text}"),
                Event::Started { agent_session, .. } => format!("started {agent_session}"),
                Event::TurnEnd { .. } => "end".into(),
                event => format!("{event:?}"),
            });
        }
        shown
    }

    #[test]
    fn a_window_reopened_while_its_session_streams_shows_every_event_once() {
        let home = PathBuf::from(format!("/tmp/ade-attach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        fake_server(&home);
        reopen(home, &["agent".to_string(), "serve".to_string()]);
    }

    /// The same session on another computer: a stand-in for `agent connect` relays to the fake server with `nc`.
    #[test]
    fn a_window_reopened_while_a_session_on_another_computer_streams_shows_every_event_once() {
        use std::os::unix::fs::PermissionsExt;
        let home = PathBuf::from(format!("/tmp/ade-attach-relay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        fake_server(&home);
        let program = home.join("agent");
        std::fs::write(&program, format!("#!/bin/sh\nexec nc -U {}\n", socket(&home, std::process::id()).display())).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        reopen(home.clone(), &[program.display().to_string(), "serve".into(), "--on".into(), "studio".into()]);
    }

    fn reopen(home: PathBuf, command: &[String]) {
        let (events, received) = async_channel::unbounded();
        let first = start_in(home.clone(), command, "/", "s1", events, Client::default()).unwrap();
        assert_eq!(shown(&received, 6), ["Replay", "started s1", "user hi", "TurnStart", "agent hello", "end"]);
        let ended = crate::agents::tests::block_on(first.prompt(vec![json!({"type": "text", "text": "go"})]));
        assert_eq!(ended, Ok(("end_turn".to_string(), None)), "the prompt ends across the dropped connection");
        assert_eq!(shown(&received, 3), ["agent a", "started s1", "agent b"]);
        first.close();

        let (events, received) = async_channel::unbounded();
        let second = start_in(home.clone(), command, "/", "s1", events, Client::default()).unwrap();
        let replay = shown(&received, 11);
        assert_eq!(replay, ["Replay", "started s1", "user hi", "TurnStart", "agent hello", "end", "user go", "TurnStart", "agent a", "agent b", "end"]);
        second.close();
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_turn_typed_in_a_terminal_shows_its_prompt_and_its_end() {
        let mut state = State { client: 2, ..State::default() };
        let typed = [
            json!({"seq": 0, "update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "from the terminal"}}}),
            json!({"seq": 1, "turn": "start", "by": null}),
            json!({"seq": 2, "turn": "end", "stopReason": "cancelled"}),
        ];
        let shown = lines(&mut state, &typed);
        assert!(matches!(&shown[..], [Event::User { text, .. }, Event::TurnStart, Event::TurnEnd { stop_reason, .. }] if text == "from the terminal" && stop_reason == "cancelled"), "{shown:?}");
    }

    #[test]
    fn move_proposals_are_live_local_and_never_accept_a_model_destination() {
        let local = || State { mirror: true, controls: true, panels: true, thread_handoff: true, ..State::default() };
        let mut state = local();
        for action in ["offer", "cancel", "ready"] {
            let line = json!({"moveProposal":action});
            assert_eq!(apply(&mut state, &line), [Event::MoveProposal { state: action.into() }]);
            for mut denied in [
                State { private: true, ..local() },
                State { managed: true, ..local() },
                State { panels: false, ..local() },
                State { thread_handoff: false, ..local() },
                State { replaying: true, ..local() },
                State { offline: true, ..local() },
            ] {
                assert!(apply(&mut denied, &line).is_empty());
            }
        }
        for line in [json!({"moveProposal":"offer","host":"other"}), json!({"moveProposal":"offer","seq":1}), json!({"moveProposal":"confirm"})] {
            assert!(apply(&mut state, &line).is_empty());
        }
    }

    #[test]
    fn a_request_this_window_answered_is_resolved_once() {
        let mut state = State::default();
        let params = json!({"toolCall": {"title": "Run ls"}, "options": [{"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"}]});
        let asked = apply(&mut state, &json!({"seq": 0, "request": {"id": "permission-0", "method": "session/request_permission", "params": params}}));
        assert!(matches!(&asked[..], [Event::Permission { request, title, .. }] if *request == json!("permission-0") && title == "Run ls"));
        state.answered.push("permission-0".into());
        assert!(apply(&mut state, &json!({"seq": 1, "resolved": "permission-0"})).is_empty());
        let elsewhere = apply(&mut state, &json!({"seq": 2, "resolved": "question-1"}));
        assert!(matches!(&elsewhere[..], [Event::Answered { request, answer: Value::Null }] if *request == json!("question-1")));
    }
}
