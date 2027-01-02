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

/// `PROTOCOL` of `cli/src/tui/wire.rs`, which refuses a client of another one.
const PROTOCOL: u64 = 5;
const EXPIRED_EDIT: &str = "The connection or document changed.";
/// Startup downloads the mode rules when they are missing, so it can take a few seconds on a slow network.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// The server pings after 5 s without another line; three missed pings mean the connection is gone.
const SILENCE: Duration = Duration::from_secs(15);
const OFFLINE: &str = "The thread is offline. Reconnect and try again.";
const STILL_STOPPING: &str = "The session server is still stopping. Try again in a moment.";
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
    /// The last prompt failed after it was sent, so the server may have taken it.
    unconfirmed: bool,
    waiting_since: Option<Instant>,
    own_turn: bool,
    /// The window follows the server even for its own prompts. The window of 0.1.138 drew them optimistically.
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
    /// An idle stop was acknowledged, but the server outlived the exit deadline.
    exit_pending: bool,
    /// Held while `stop_if_idle` waits for its answer. The state itself stays free: a server that hangs takes 2 s.
    asking: Arc<Mutex<()>>,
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

impl Cursor {
    fn of(self, pid: u32) -> Value {
        let mut from = json!({"server": pid, "seq": self.seq});
        if let Some(generation) = self.generation {
            from["generation"] = json!(generation);
        }
        from
    }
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
    /// What `stop_if_idle` gave for the history this window shows.
    journal: Option<&'a str>,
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
    start_in(home, command, cwd, resume, events, Client { mirror: true, max_mode, env: &launch.env, tools: &launch.mcp_servers, journal: launch.journal.as_deref() })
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
                None if private_command(command) && !resume.is_empty() => return Err("The private thread is no longer running. Start a new thread. No conversation was saved.".into()),
                None => launch(&home, command, cwd, resume, client.env)?,
            };
            let connected = connect(&home, pid, client.journal.map(|journal| json!({"journal": journal})), client.max_mode, client.mirror, client.tools)?;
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
        return Err("This server cannot send thread events. Update Agent CLI and reopen this thread.".into());
    }
    if !max_mode.is_empty() && !greeting["capabilities"].as_array().is_some_and(|caps| caps.iter().any(|cap| cap == "mode_limit")) {
        return Err(format!("This server cannot enforce the {max_mode} permission limit. Update Agent CLI on the host. No prompt was sent."));
    }
    let session = next()?;
    if private && session["private"] != true {
        return Err("The host did not confirm a private thread. Update Agent CLI on the host and reconnect. No prompt was sent.".into());
    }
    let id = session["session"].as_str().filter(|id| !id.is_empty()).ok_or("The server did not identify its thread.")?;
    if !resume.is_empty() && id != resume {
        return Err(format!("The server opened {id} instead of {resume}. The original thread is unchanged. Check it in Agent CLI and try again."));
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
            state.unconfirmed = false;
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

    /// Whether the last prompt failed after it was sent: sent again, its work could be done twice.
    pub fn unconfirmed(&self) -> bool {
        self.state.lock().unwrap().unconfirmed
    }

    /// Work a live CLI is still monitoring after a successful turn.
    pub fn waiting_on_background(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.background && !state.closed && !state.offline
    }

    pub fn closed(&self) -> bool {
        self.state.lock().unwrap().closed
    }

    /// A closed connection can be replaced unless a new start could rediscover the retiring server.
    pub fn ready_to_restart(&self) -> Result<bool, String> {
        let state = self.state.lock().unwrap();
        if state.exit_pending && alive(state.server as u32) {
            return Err(STILL_STOPPING.into());
        }
        Ok(state.closed)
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
        result.recv().await.map_err(|_| "Connection lost before confirmation. Check the thread before trying again.".to_string())?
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
        self.send(&json!({"cancel": true})).inspect_err(|_| {
            let mut state = self.state.lock().unwrap();
            state.unconfirmed = state.prompt.is_some();
        })
    }

    pub async fn answer_confirmed(&self, request: &Value, answer: Value) -> Result<(), String> {
        let (ack, result) = async_channel::bounded(1);
        {
            let mut state = self.state.lock().unwrap();
            if state.offline || state.closed {
                return Err(OFFLINE.into());
            }
            let id = request.as_str().ok_or("Unknown thread request.")?;
            if state.answers.contains_key(id) {
                return Err("Waiting for the thread to confirm this answer.".into());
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
        let home = std::env::home_dir().ok_or("No home directory.")?;
        self.ask_to_stop(&home, "stop_if_alone", session).map(drop)
    }

    /// `stop_if_alone` that a server also refuses while a stop would lose anything. Returns once its process is gone:
    /// until then the next start would find it by its card. Gives the hash of the journal when this window has all of it,
    /// so that the next server need not send the history again.
    pub fn stop_if_idle(&self, session: &str) -> Result<Option<String>, String> {
        self.stop_idle_in(&std::env::home_dir().ok_or("No home directory.")?, session, START_TIMEOUT)
    }

    fn stop_idle_in(&self, home: &Path, session: &str, exit_timeout: Duration) -> Result<Option<String>, String> {
        let asking = self.state.lock().unwrap().asking.clone();
        let answer = asking.lock().unwrap();
        let (pid, resume) = self.ask_to_stop(home, "stop_if_idle", session)?;
        let journal = {
            let mut state = self.state.lock().unwrap();
            if state.server != u64::from(pid) || state.session != session || state.prompt.is_some() || !state.pending.is_empty() {
                return Err("The thread was used while its server stopped.".into());
            }
            state.closed = true;
            resume["journal"].as_str().filter(|_| state.seq.is_some() && state.seq == resume["seq"].as_u64()).map(String::from)
        };
        drop(answer);
        let deadline = Instant::now() + exit_timeout;
        while alive(pid) {
            if Instant::now() >= deadline {
                self.state.lock().unwrap().exit_pending = true;
                return Err(STILL_STOPPING.into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(journal)
    }

    /// Attached to `session` of a server that stops once it has read a prompt.
    #[cfg(all(unix, any(test, feature = "test-support")))]
    pub fn stops_at_a_prompt(session: &str, events: async_channel::Sender<Event>) -> Attach {
        let (window, server) = local_socket::pair();
        let reader: Reader = BufReader::new(Box::new(window.try_clone().unwrap()));
        let state = State { mirror: true, server: u64::from(u32::MAX / 2), session: session.into(), ..State::default() };
        let attach = Attach { writer: Arc::new(Mutex::new(Connection::Socket(window))), state: Arc::new(Mutex::new(state)) };
        let (writer, state) = (attach.writer.clone(), attach.state.clone());
        std::thread::spawn(move || {
            let gone = Server { link: Link::Here(PathBuf::from("/nonexistent")), panels: false, max_mode: String::new(), tools: Vec::new() };
            read(&gone, reader, &writer, &state, &events);
        });
        std::thread::spawn(move || BufReader::new(server).read_line(&mut String::new()));
        attach
    }

    /// Attached to `session` of a server that does not run.
    #[cfg(all(unix, any(test, feature = "test-support")))]
    pub fn unanswered(session: &str) -> Attach {
        let state = State { panels: true, controls: true, server: u64::from(u32::MAX / 2), generation: Some(7), session: session.into(), ..State::default() };
        Attach { writer: Arc::new(Mutex::new(Connection::Socket(local_socket::pair().0))), state: Arc::new(Mutex::new(state)) }
    }

    fn ask_to_stop(&self, home: &Path, hello: &str, session: &str) -> Result<(u32, Value), String> {
        const REFUSED: &str = "Cannot confirm exclusive access to this local thread. Update Agent CLI or use /detach to leave it running.";
        let (pid, client, generation) = {
            let state = self.state.lock().unwrap();
            if !state.panels || !state.controls || state.managed || state.closed || state.offline || state.replaying || session.is_empty() || state.session != session {
                return Err(REFUSED.into());
            }
            (u32::try_from(state.server).map_err(|_| REFUSED)?, state.client, state.generation.ok_or(REFUSED)?)
        };
        let stream = local_socket::connect(&socket(home, pid)).map_err(|_| REFUSED)?;
        let timeout = Some(Duration::from_secs(2));
        stream.set_read_timeout(timeout).map_err(|_| REFUSED)?;
        stream.set_write_timeout(timeout).map_err(|_| REFUSED)?;
        let target = json!({"session":session,"pid":pid});
        let mut request = json!({"protocol":PROTOCOL,"client":client,"generation":generation});
        request[hello] = target.clone();
        writeln!(&stream, "{request}").map_err(|_| REFUSED)?;
        let mut line = String::new();
        BufReader::new(stream.take(4096)).read_line(&mut line).map_err(|_| REFUSED)?;
        let mut reply: Value = serde_json::from_str(&line).map_err(|_| REFUSED)?;
        if reply["stopped"] != target {
            return Err(REFUSED.into());
        }
        Ok((pid, reply["resume"].take()))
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
                return Err("Shell commands require an unrestricted local thread with an up-to-date Agent CLI.".into());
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
            return Err("This thread does not allow filesystem:write. Your draft is still here. Ask the host to enable editing and reopen the file.".into());
        }
        if control["method"] == "workspace_files" && !(self.mirror && self.workspace_files) {
            return Err("Update Agent CLI on the remote host and reconnect to browse its files.".into());
        }
        if control["method"] == "previous" {
            if self.private {
                return Err("Private threads do not have a saved history.".into());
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

    /// Ends the wait for a prompt the server may have taken.
    fn lose_prompt(&mut self, error: String) {
        self.unconfirmed = self.prompt.is_some();
        self.finish_prompt(Err(error));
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
            return Err(format!("The Agent CLI session \"{name}\" is open in this folder, and this app does not end it. Nothing was removed. End it with /exit and try again."));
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

fn launch(home: &Path, command: &[String], cwd: &str, resume: &str, env: &[(String, String)]) -> Result<u32, String> {
    let (program, args) = command.split_first().ok_or("The agent command is empty.")?;
    let mut args: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if !resume.is_empty() {
        args.extend(["--resume", resume]);
    }
    let pid = start_server(program, &args, cwd, super::secrets(env)?)?;
    let deadline = Instant::now() + START_TIMEOUT;
    while local_socket::connect(&socket(home, pid)).is_err() {
        // The server writes why it stopped to its log, next to its socket.
        if !alive(pid) {
            let log = std::fs::read_to_string(socket(home, pid).with_extension("log")).unwrap_or_default();
            return Err(format!("{program} serve stopped before it listened. {}", log.trim()));
        }
        if Instant::now() > deadline {
            return Err(format!("{program} serve {pid} did not listen within {} s.", START_TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(pid)
}

/// Web views and system frameworks open sockets outside Rust. An attached session may outlive the window, but must not keep
/// its profile, debugger or sockets alive. Leave the spawn error pipe intact until exec.
pub fn isolated(program: &str) -> Command {
    // A pre_exec callback forces std to fork. On macOS the XPC cleanup of Apple's frameworks can deadlock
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
fn start_server(program: &str, args: &[&str], cwd: &str, env: Vec<(String, String)>) -> Result<u32, String> {
    let output = isolated("/bin/sh")
        .envs(env)
        .args([
            "-c",
            r#"command -v -- "$0" >/dev/null || exit 127
"$0" serve "$@" </dev/null >/dev/null 2>&1 & echo $!"#,
            &super::built_in::resolved(program),
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("Cannot start {program} serve: {error}"))?;
    if output.status.code() == Some(127) {
        return Err(format!("Cannot start {program} serve: {program} was not found on PATH."));
    }
    String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|_| format!("Cannot start {program} serve: sh exited with {}.", output.status))
}

/// A child outlives the window on Windows; on a hidden console of its own, as `agent serve` starts its own servers.
#[cfg(windows)]
pub(super) fn start_server(program: &str, args: &[&str], cwd: &str, env: Vec<(String, String)>) -> Result<u32, String> {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    let start = super::how_to_start(program, &env);
    let child = super::onepassword::child_command(&start.program)
        .args(start.args)
        .envs(start.env.iter().copied())
        .envs(env)
        .arg("serve")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Cannot start {program} serve: {error}"))?;
    Ok(child.id())
}

/// Says hello for events, resuming from `resume` when given.
fn connect(home: &Path, pid: u32, resume: Option<Value>, max_mode: &str, panels: bool, tools: &[Value]) -> Result<(Connection, Reader), String> {
    let stream = local_socket::connect(&socket(home, pid)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    writeln!(&stream, "{}", hello(resume, max_mode, panels, tools)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    stream.set_read_timeout(Some(SILENCE)).map_err(|error| error.to_string())?;
    let reader: Reader = BufReader::new(Box::new(stream.try_clone().map_err(|error| error.to_string())?));
    Ok((Connection::Socket(stream), reader))
}

fn hello(resume: Option<Value>, max_mode: &str, panels: bool, tools: &[Value]) -> Value {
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
    if let Some(resume) = resume {
        hello["resume"] = resume;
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
    let stdin = child.stdin.as_mut().expect("the relay's stdin is piped");
    let _ = writeln!(stdin, "{}", hello(resume.map(|(pid, cursor)| cursor.of(pid)), max_mode, false, &[]));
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
        // A server that agreed to stop may be gone before `closed` is set.
        let asking = state.lock().unwrap().asking.clone();
        drop(asking.lock().unwrap());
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
                "The session server stopped. Your saved conversation is available. Reopen the thread to reconnect.".into()
            }
        });
        let _ = events.send_blocking(Event::Error { text });
    }
    state.closed = true;
    state.pending.clear();
    state.lose_prompt(failure.unwrap_or_else(|| "The session server stopped.".into()));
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
                connect(home, pid, seq.map(|cursor| cursor.of(pid)), &server.max_mode, server.panels, &server.tools)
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
        state.lose_prompt("Agent did not confirm the prompt. Check the conversation before sending it again.".into());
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
        let _ = pending.reply.try_send(Err("Agent did not confirm the action in time. Check the thread before trying again.".into()));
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
            let text = "The host did not confirm private storage for the new thread. The connection was closed. Reconnect to a private thread.".to_string();
            state.lose_prompt(text.clone());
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
                state.lose_prompt("The server replaced the history. Check the replay before sending again.".into());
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
        return vec![Event::Link { up: true }];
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
    if let Some(shells) = line["shells"].as_array() {
        return vec![Event::Background { running: shells.iter().take(256).filter_map(Value::as_str).map(str::to_owned).collect() }];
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
    fn the_session_does_not_inherit_the_windows_open_descriptors() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let file = std::fs::File::open("/dev/null").unwrap();
        // An inheritable descriptor like the ones opened outside std.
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
    fn a_server_that_does_not_confirm_the_stop_keeps_its_window() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".agents/serve")).unwrap();
        let attach = Attach::unanswered("s1");
        let pid = attach.server();
        assert!(attach.stop_idle_in(home.path(), "s1", START_TIMEOUT).is_err() && !attach.closed(), "no server");
        assert_eq!(attach.ready_to_restart(), Ok(false));
        let listener = local_socket::bind(&socket(home.path(), pid)).unwrap();
        let ask = |reply: &'static str| {
            let listener = listener.try_clone().unwrap();
            let server = std::thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut hello = String::new();
                BufReader::new(&stream).read_line(&mut hello).unwrap();
                let _ = writeln!(&stream, "{reply}");
                serde_json::from_str::<Value>(&hello).unwrap()
            });
            (attach.stop_idle_in(home.path(), "s1", START_TIMEOUT), server.join().unwrap())
        };
        // An older server answers the unknown hello with an error; one that crashes says nothing.
        for reply in [r#"{"error":"The hello carries no terminal size."}"#, "", r#"{"stopped":{"session":"s2","pid":1}}"#] {
            assert!(ask(reply).0.is_err() && !attach.closed(), "{reply}");
        }
        const STOPPED: &str = r#"{"stopped":{"session":"s1","pid":2147483647}}"#;
        let (reply, _result) = async_channel::bounded(1);
        attach.state.lock().unwrap().pending.insert(1, Pending::command(reply));
        assert!(ask(STOPPED).0.is_err() && !attach.closed(), "a command was sent meanwhile");
        attach.state.lock().unwrap().pending.clear();
        let (stopped, hello) = ask(STOPPED);
        assert_eq!((stopped, attach.closed()), (Ok(None), true));
        assert_eq!(attach.ready_to_restart(), Ok(true));
        assert_eq!(hello, json!({"protocol":PROTOCOL,"stop_if_idle":{"session":"s1","pid":pid},"client":0,"generation":7}));

        // The last line the server sent is not the last one this window has.
        const RESUME: &str = r#"{"stopped":{"session":"s1","pid":2147483647},"resume":{"seq":5,"journal":"sha256:a"}}"#;
        for (seq, journal) in [(4, None), (5, Some("sha256:a".to_string()))] {
            let mut state = attach.state.lock().unwrap();
            (state.closed, state.seq) = (false, Some(seq));
            drop(state);
            assert_eq!(ask(RESUME).0, Ok(journal), "{seq}");
        }
    }

    #[test]
    fn a_server_that_acknowledges_a_stop_but_stays_alive_cannot_be_reattached() {
        let home = tempfile::tempdir().unwrap();
        let attach = Attach::unanswered("stopping");
        // The child stays alive until wait closes its input. Keep the card and socket through both checks.
        let mut child = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let pid = child.id();
        attach.state.lock().unwrap().server = u64::from(pid);
        let target = json!({"session":"stopping","pid":pid});
        std::fs::create_dir_all(home.path().join(".agents/serve")).unwrap();
        let peers = home.path().join(".agents/peers");
        std::fs::create_dir_all(&peers).unwrap();
        std::fs::write(peers.join("worker.json"), target.to_string()).unwrap();
        let listener = local_socket::bind(&socket(home.path(), pid)).unwrap();
        let stopped = std::thread::scope(|scope| {
            let question = scope.spawn(|| attach.stop_idle_in(home.path(), "stopping", Duration::ZERO));
            let (stream, _) = listener.accept().unwrap();
            let mut hello = String::new();
            BufReader::new(&stream).read_line(&mut hello).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&hello).unwrap()["stop_if_idle"], target);
            writeln!(&stream, "{}", json!({"stopped":target})).unwrap();
            question.join().unwrap()
        });
        assert_eq!(running(home.path(), "stopping"), Some(pid));
        assert_eq!(stopped, Err(STILL_STOPPING.into()));
        assert!(attach.closed());
        assert_eq!(attach.ready_to_restart(), Err(STILL_STOPPING.into()));
        assert!(child.wait().unwrap().success());
        assert_eq!(running(home.path(), "stopping"), None);
        assert_eq!(attach.ready_to_restart(), Ok(true));
    }

    /// A phone gets every record the window gets, so a history that came again would hold up the first reply on it.
    #[test]
    fn a_window_that_has_the_journal_gets_a_turn_that_began_meanwhile_and_no_history() {
        let home = tempfile::tempdir().unwrap();
        for folder in ["serve", "peers"] {
            std::fs::create_dir_all(home.path().join(".agents").join(folder)).unwrap();
        }
        let pid = std::process::id();
        std::fs::write(home.path().join(format!(".agents/peers/{pid}.json")), json!({"pid": pid, "session": "s1"}).to_string()).unwrap();
        let listener = local_socket::bind(&socket(home.path(), pid)).unwrap();
        let (events, received) = async_channel::unbounded();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (stream, _) = listener.accept().unwrap();
                let mut hello = String::new();
                BufReader::new(&stream).read_line(&mut hello).unwrap();
                for line in [
                    json!({"server": pid, "client": 1, "generation": 7, "capabilities": ["events", "session_controls"]}),
                    json!({"session": "s1", "replay": false}),
                    json!({"seq": 5}),
                    json!({"seq": 6, "update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "now"}}}),
                    json!({"seq": 7, "turn": "start"}),
                    json!({"live": true}),
                ] {
                    writeln!(&stream, "{line}").unwrap();
                }
                (stream, serde_json::from_str::<Value>(&hello).unwrap())
            });
            let command = ["agent".to_string(), "serve".to_string()];
            let client = Client { mirror: true, journal: Some("sha256:a"), ..Client::default() };
            let attach = start_in(home.path().into(), &command, "/tmp", "s1", events, client).unwrap();
            let (_stream, hello) = server.join().unwrap();
            assert_eq!(hello["resume"], json!({"journal": "sha256:a"}));
            let mut seen = Vec::new();
            while !matches!(seen.last(), Some(Event::Link { up: true })) {
                seen.push(received.recv_blocking().unwrap());
            }
            assert!(matches!(&seen[..], [Event::Started { .. }, Event::User { text, .. }, Event::TurnStart, Event::Link { .. }] if text == "now"), "{seen:?}");
            assert_eq!(attach.state.lock().unwrap().seq, Some(7), "the next stop compares it");
            attach.close();
        });
    }

    #[test]
    fn a_server_that_hangs_holds_up_only_the_question() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".agents/serve")).unwrap();
        let attach = Attach::unanswered("s1");
        // Connects through the backlog, as to a stopped process, and never answers.
        let _hung = local_socket::bind(&socket(home.path(), attach.server())).unwrap();
        std::thread::scope(|scope| {
            let question = scope.spawn(|| attach.stop_idle_in(home.path(), "s1", START_TIMEOUT));
            let mut slowest = Duration::ZERO;
            let mut looks = 0;
            while !question.is_finished() {
                let start = Instant::now();
                assert!(!attach.closed());
                slowest = slowest.max(start.elapsed());
                looks += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(question.join().unwrap().is_err());
            assert!(looks > 10 && slowest < Duration::from_secs(1), "{looks} looks, the slowest took {slowest:?}");
        });
    }

    #[test]
    fn a_connection_that_ends_during_the_question_is_not_lost_when_the_server_agreed() {
        let home = tempfile::tempdir().unwrap();
        let attach = Attach::unanswered("s1");
        let server = Server { link: Link::Here(home.path().into()), panels: true, max_mode: String::new(), tools: Vec::new() };
        let (events, received) = async_channel::unbounded();
        let asking = attach.state.lock().unwrap().asking.clone();
        let answer = asking.lock().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| read(&server, BufReader::new(Box::new(std::io::empty())), &attach.writer, &attach.state, &events));
            std::thread::sleep(Duration::from_millis(50));
            attach.state.lock().unwrap().closed = true;
            drop(answer);
        });
        assert!(received.try_recv().is_err(), "the window reports a lost server");
    }

    #[test]
    fn only_a_prompt_that_was_sent_and_got_no_answer_is_unconfirmed() {
        let prompted = |ends: &dyn Fn(&mut State)| {
            let (window, _server) = local_socket::pair();
            let state = State { mirror: true, controls: true, server: 1, session: "s1".into(), ..State::default() };
            let attach = Attach { writer: Arc::new(Mutex::new(Connection::Socket(window))), state: Arc::new(Mutex::new(state)) };
            let mut prompt = std::pin::pin!(attach.prompt(vec![json!({"type": "text", "text": "hi"})]));
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(prompt.as_mut().poll(&mut context).is_pending());
            ends(&mut attach.state.lock().unwrap());
            let ended = prompt.as_mut().poll(&mut context);
            assert!(matches!(ended, std::task::Poll::Ready(Err(_))), "{ended:?}");
            attach.unconfirmed()
        };
        assert!(!prompted(&|state| _ = apply(state, &json!({"control": {"id": 1, "error": "No model is ready."}}))), "the server refused it");
        assert!(prompted(&|state| _ = apply(state, &json!({"session": "s1", "replay": true}))), "the history was replaced");
        assert!(prompted(&|state| {
            state.waiting_since = Instant::now().checked_sub(START_TIMEOUT);
            apply(state, &json!({"live": true}));
        }));

        let (events, received) = async_channel::unbounded();
        let attach = Attach::stops_at_a_prompt("s1", events);
        assert!(crate::agents::tests::block_on(attach.prompt(Vec::new())).is_err() && attach.unconfirmed());
        assert!(matches!(received.recv_blocking(), Ok(Event::Link { up: false })));
        assert!(crate::agents::tests::block_on(attach.prompt(Vec::new())).is_err() && !attach.unconfirmed(), "never sent");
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
    }

    #[test]
    fn running_shells_are_told_by_id_and_do_not_end_the_wait_of_a_background_turn() {
        let mut state = State { mirror: true, background: true, ..State::default() };
        assert_eq!(apply(&mut state, &json!({"shells": ["bt-1", 2, "bt-3"]})), [Event::Background { running: vec!["bt-1".into(), "bt-3".into()] }]);
        assert!(state.background);
        assert_eq!(apply(&mut state, &json!({"shells": []})), [Event::Background { running: Vec::new() }]);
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
}
