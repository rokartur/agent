//! The `attach` adapter: a session that runs in `agent serve` (ADR 0001), read as events (ADR 0006). A command whose
//! second word is `serve` picks it. The window only attaches: closing it leaves the session running, a dropped
//! connection resumes from the last `seq`, and the next start finds the server by its session id and replays it.
//! `agent serve --on <host>` runs it on another computer, reached through `agent connect` (#392).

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
/// Startup downloads the mode rules when they are missing, so it can take a few seconds on a slow network.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// The server pings after 5 s without another line; three missed pings mean the connection is gone.
const SILENCE: Duration = Duration::from_secs(15);

pub struct Attach {
    writer: Arc<Mutex<Connection>>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    server: u64,
    /// This connection's client id, which the server names as `by` on the turns its prompts start.
    client: u64,
    /// The last line's seq, which a reconnect resumes from.
    seq: Option<u64>,
    /// The prompt waiting for its turn to end.
    prompt: Option<async_channel::Sender<Result<String, String>>>,
    /// The user's text of the next turn, held until the turn start tells whose prompt it was.
    user: String,
    /// Requests this window answered, whose `resolved` it already shows.
    answered: Vec<String>,
    replaying: bool,
    /// The window let go; the reader stops instead of reconnecting.
    closed: bool,
    reader_finished: bool,
}

/// Starts `agent serve` in `cwd`, or finds the one that runs the agent session `resume`, and attaches to it.
pub fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Attach, String> {
    let home = std::env::home_dir().ok_or("No home directory.")?;
    start_in(home, command, cwd, resume, events)
}

fn start_in(home: PathBuf, command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Attach, String> {
    let (link, (writer, reader)) = match host(command) {
        Some(host) => {
            let link = Link::On { program: command[0].clone(), host: host.to_string() };
            let target = if resume.is_empty() { vec!["--cwd", cwd] } else { vec!["--session", resume, "--cwd", cwd] };
            let connected = relay(&link, &target, None);
            let _ = events.send_blocking(Event::Link { up: connected.is_ok() });
            (link, connected?)
        }
        None => {
            let pid = match running(&home, resume) {
                Some(pid) => pid,
                None => launch(&home, command, cwd, resume)?,
            };
            let connected = connect(&home, pid, None)?;
            (Link::Here(home), connected)
        }
    };
    let state = Arc::new(Mutex::new(State::default()));
    let writer = Arc::new(Mutex::new(writer));
    let (thread_writer, thread_state) = (writer.clone(), state.clone());
    std::thread::spawn(move || read(&link, reader, &thread_writer, &thread_state, &events));
    Ok(Attach { writer, state })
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
    let Ok(output) = Command::new(program).args(["connect", "--hosts"]).output() else { return Vec::new() };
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
        self.state.lock().unwrap().prompt = Some(ended);
        self.send(&json!({"prompt": blocks}))?;
        let stop_reason = end.recv().await.map_err(|_| "The session server stopped.".to_string())??;
        Ok((stop_reason, None))
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.send(&json!({"cancel": true}))
    }

    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        self.state.lock().unwrap().answered.push(text(request));
        self.send(&json!({"answer": {"id": request, "result": answer}}))
    }

    /// Lets go of the session, which keeps running in its server.
    pub fn close(&self) -> std::thread::JoinHandle<()> {
        self.state.lock().unwrap().closed = true;
        self.writer.lock().unwrap().shutdown();
        std::thread::spawn(|| {})
    }

    /// The reader has exhausted its reconnect attempts and a fresh attachment is needed.
    pub fn reader_finished(&self) -> bool {
        self.state.lock().unwrap().reader_finished
    }

    /// The pid of the server this window is attached to.
    pub fn server(&self) -> u32 {
        self.state.lock().unwrap().server as u32
    }

    fn send(&self, message: &Value) -> Result<(), String> {
        writeln!(self.writer.lock().unwrap(), "{message}").map_err(|error| format!("Cannot reach the session server: {error}"))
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

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(windows)]
use crate::windows::alive;

fn socket(home: &Path, pid: u32) -> PathBuf {
    home.join(format!(".agents/serve/{pid}.sock"))
}

fn launch(home: &Path, command: &[String], cwd: &str, resume: &str) -> Result<u32, String> {
    let (program, args) = command.split_first().ok_or("The agent command is empty.")?;
    let mut args: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if !resume.is_empty() {
        args.extend(["--resume", resume]);
    }
    let pid = start_server(program, &args, cwd)?;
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

/// sh starts the server in the background and exits, so the server is no child of the window and outlives it.
#[cfg(unix)]
fn start_server(program: &str, args: &[&str], cwd: &str) -> Result<u32, String> {
    let output = Command::new("sh")
        .args(["-c", r#""$0" serve "$@" </dev/null >/dev/null 2>&1 & echo $!"#, program])
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("Cannot start {program} serve: {error}"))?;
    String::from_utf8_lossy(&output.stdout).trim().parse().map_err(|_| format!("Cannot start {program} serve: sh exited with {}.", output.status))
}

/// A child outlives the window on Windows; on a hidden console of its own, as `agent serve` starts its own servers.
#[cfg(windows)]
fn start_server(program: &str, args: &[&str], cwd: &str) -> Result<u32, String> {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    let child = Command::new(program)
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

/// Says hello for events, resuming after `seq` of server `pid` when given.
fn connect(home: &Path, pid: u32, seq: Option<u64>) -> Result<(Connection, Reader), String> {
    let stream = local_socket::connect(&socket(home, pid)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    writeln!(&stream, "{}", hello(pid, seq)).map_err(|error| format!("Cannot reach session server {pid}: {error}"))?;
    stream.set_read_timeout(Some(SILENCE)).map_err(|error| error.to_string())?;
    let reader: Reader = BufReader::new(Box::new(stream.try_clone().map_err(|error| error.to_string())?));
    Ok((Connection::Socket(stream), reader))
}

fn hello(pid: u32, seq: Option<u64>) -> Value {
    let mut hello = json!({"protocol": PROTOCOL, "version": env!("CARGO_PKG_VERSION"), "capabilities": ["events"]});
    if let Some(seq) = seq {
        hello["resume"] = json!({"server": pid, "seq": seq});
    }
    hello
}

/// `program connect --on host target`, which relays its stdin and stdout to the server and does the tailnet's owner
/// checks; it ends when the connection goes silent, so its stdout needs no timeout here.
fn relay(link: &Link, target: &[&str], resume: Option<(u32, u64)>) -> Result<(Connection, Reader), String> {
    let Link::On { program, host } = link else { unreachable!("only a host is reached through a relay") };
    let mut child = Command::new(program)
        .args(["connect", "--on", host])
        .args(target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start {program} connect: {error}"))?;
    let (pid, seq) = resume.map_or((0, None), |(pid, seq)| (pid, Some(seq)));
    let stdin = child.stdin.as_mut().expect("the relay's stdin is piped");
    let _ = writeln!(stdin, "{}", hello(pid, seq));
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
fn read(link: &Link, mut reader: Reader, writer: &Mutex<Connection>, state: &Mutex<State>, events: &async_channel::Sender<Event>) {
    loop {
        for line in (&mut reader).lines().map_while(Result::ok) {
            let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
            for event in apply(&mut state.lock().unwrap(), &line) {
                if events.send_blocking(event).is_err() {
                    return;
                }
            }
        }
        let (pid, seq, closed) = {
            let state = state.lock().unwrap();
            (state.server as u32, state.seq, state.closed)
        };
        if closed || pid == 0 {
            break;
        }
        let remote = matches!(link, Link::On { .. });
        if remote {
            let _ = events.send_blocking(Event::Link { up: false });
        }
        match reconnect(link, pid, seq) {
            Some((connection, next)) => {
                let mut writer = writer.lock().unwrap();
                writer.shutdown();
                *writer = connection;
                reader = next;
                if remote {
                    let _ = events.send_blocking(Event::Link { up: true });
                }
            }
            None => break,
        }
    }
    let prompt = {
        let mut state = state.lock().unwrap();
        state.reader_finished = true;
        state.prompt.take()
    };
    if let Some(prompt) = prompt {
        let _ = prompt.send_blocking(Err("The session server stopped.".into()));
    }
}

/// The server again while its process runs, for at most `START_TIMEOUT`.
fn reconnect(link: &Link, pid: u32, seq: Option<u64>) -> Option<(Connection, Reader)> {
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        let connected = match link {
            Link::Here(home) if alive(pid) => connect(home, pid, seq),
            Link::Here(_) => return None,
            // shortcut: a host whose server has stopped is retried until the deadline, as the relay's exit does not
            // tell a refusal from a dropped network; give `agent connect` an exit code for refusals if that wait bites.
            Link::On { .. } => relay(link, &["--server", &pid.to_string()], seq.map(|seq| (pid, seq))),
        };
        if let Ok(connected) = connected {
            return Some(connected);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// What one server line shows. A prompt of this window is already the thread's own User and TurnStart, and its turn
/// end answers `prompt`; in a replay every line shows.
fn apply(state: &mut State, line: &Value) -> Vec<Event> {
    if let Some(seq) = line["seq"].as_u64() {
        state.seq = Some(seq);
    }
    if let Some(server) = line["server"].as_u64() {
        (state.server, state.client) = (server, line["client"].as_u64().unwrap_or_default());
        return Vec::new();
    }
    if let Some(session) = line["session"].as_str() {
        state.replaying = line["replay"] == true;
        state.user.clear();
        let started = Event::Started { agent_session: session.to_string(), resumed: false, version: String::new() };
        return if state.replaying { vec![Event::Replay, started] } else { vec![started] };
    }
    if line["live"] == true {
        state.replaying = false;
        return Vec::new();
    }
    let update = &line["update"];
    if update["sessionUpdate"] == "user_message_chunk" {
        state.user.push_str(update["content"]["text"].as_str().unwrap_or_default());
        return Vec::new();
    }
    if update.is_object() {
        return acp::event(update).into_iter().collect();
    }
    let request = &line["request"];
    if request.is_object() {
        return acp::request(request["method"].as_str().unwrap_or_default(), &request["id"], &request["params"]).into_iter().collect();
    }
    if let Some(id) = line["resolved"].as_str() {
        if !state.replaying
            && let Some(index) = state.answered.iter().position(|answered| answered == id)
        {
            state.answered.remove(index);
            return Vec::new();
        }
        return vec![Event::Answered { request: json!(id), answer: Value::Null }];
    }
    match line["turn"].as_str() {
        Some("start") => {
            let user = std::mem::take(&mut state.user);
            if !state.replaying && line["by"].as_u64() == Some(state.client) && state.prompt.is_some() {
                return Vec::new();
            }
            let mut events = Vec::new();
            if !user.is_empty() {
                events.push(Event::User { text: user, attachments: Vec::new() });
            }
            events.push(Event::TurnStart);
            events
        }
        Some("end") => {
            let stop_reason = text(&line["stopReason"]);
            if !state.replaying
                && let Some(prompt) = state.prompt.take()
            {
                let ended = line["error"].as_str().map_or(Ok(stop_reason), |error| Err(error.to_string()));
                let _ = prompt.send_blocking(ended);
                return Vec::new();
            }
            vec![Event::TurnEnd { stop_reason, tokens: None }]
        }
        _ => Vec::new(),
    }
}

// Each test drives a fake server written in sh.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn lines(state: &mut State, lines: &[Value]) -> Vec<Event> {
        lines.iter().flat_map(|line| apply(state, line)).collect()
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
        let first = start_in(home.clone(), command, "/", "s1", events).unwrap();
        assert_eq!(shown(&received, 6), ["Replay", "started s1", "user hi", "TurnStart", "agent hello", "end"]);
        let ended = crate::agents::tests::block_on(first.prompt(vec![json!({"type": "text", "text": "go"})]));
        assert_eq!(ended, Ok(("end_turn".to_string(), None)), "the prompt ends across the dropped connection");
        assert_eq!(shown(&received, 3), ["agent a", "started s1", "agent b"]);
        first.close();

        let (events, received) = async_channel::unbounded();
        let second = start_in(home.clone(), command, "/", "s1", events).unwrap();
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
