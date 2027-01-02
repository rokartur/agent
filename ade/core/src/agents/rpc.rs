//! JSON-RPC 2.0 over a child's stdin and stdout, one message per line. Used by the `acp` and `codex` adapters. The
//! `copilot` adapter's messages are framed with a `Content-Length` header, as the Language Server Protocol does.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::event::Event;

pub const METHOD_NOT_FOUND: i64 = -32601;

/// The largest framed message read: Copilot answers with a session's whole history.
const MAX_FRAME: usize = 512 << 20;

/// ADE's own key in a question's schema: its fields' names in the order the agent asks them, which the page reads.
pub const FIELD_ORDER: &str = "x-ade-order";

/// The process groups of the agents running now. Only `end_group` reaps their leaders, so no new group can have the id
/// of one listed here.
#[cfg(unix)]
static GROUPS: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// Set by `terminate_all`. From then on nothing an agent says or fails to say is reported: a turn the quit cuts off
/// stays open in its log, which is what the next start resumes or marks as interrupted.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Ends every agent still running and what it started, as `kill` does: the app is quitting. Most agents end with their
/// input, but not one that ignores it, nor a server it started. Windows ends them with their jobs.
#[cfg(unix)]
pub fn terminate_all() {
    QUITTING.store(true, Ordering::SeqCst);
    // Held to the end, so `end_group` reaps none of them meanwhile and every id stays the group's own.
    let groups = GROUPS.lock().unwrap();
    let signal = |signal| {
        for group in groups.iter() {
            // SAFETY: plain integers; the group is one `spawn` made.
            unsafe { libc::kill(-group, signal) };
        }
    };
    signal(libc::SIGTERM);
    wait_until(|| groups.iter().all(|group| exited(*group)));
    signal(libc::SIGKILL);
}

/// Keeps an agent's reader where it is once the app quits: the process ends with it.
fn hold_when_quitting() {
    while QUITTING.load(Ordering::SeqCst) {
        std::thread::park();
    }
}

pub struct Rpc {
    stdin: Mutex<ChildStdin>,
    framed: bool,
    child: Mutex<Child>,
    next_id: AtomicU64,
    killed: AtomicBool,
    /// The agent was asked to exit by itself, as `session/close` may make it.
    exit_expected: AtomicBool,
    pending: Mutex<HashMap<u64, async_channel::Sender<Result<Value, String>>>>,
    /// The agent and every process it starts; they end with ADE, a crash included.
    #[cfg(windows)]
    job: crate::windows::Job,
}

impl Rpc {
    /// Starts `command` in `cwd` with `env` over the app's environment; the caller reads the returned stdout and
    /// passes each message to `route`.
    pub fn spawn(command: &[String], cwd: &str, env: &[(String, String)]) -> Result<(Rpc, ChildStdout), String> {
        let (program, args) = command.split_first().ok_or("The agent command is empty.")?;
        let env = super::secrets(env)?;
        #[cfg(target_os = "macos")]
        crate::prepare_spawn();
        let start = super::how_to_start(program, &env);
        let mut command_line = super::onepassword::child_command(&start.program);
        command_line.args(start.args).envs(start.env.iter().copied());
        if args.first().is_some_and(|s| std::path::Path::new(s).file_name() == Some(std::ffi::OsStr::new("ade-muse.mjs"))) {
            command_line.env_remove("NODE_OPTIONS").env_remove("NODE_PATH").env_remove("META_API_KEY");
        }
        if args.first().is_some_and(|s| std::path::Path::new(s).file_name() == Some(std::ffi::OsStr::new("ade-pi.mjs"))) {
            command_line.env_remove("NODE_OPTIONS").env_remove("NODE_PATH");
        }
        if args.first().is_some_and(|s| std::path::Path::new(s).file_name() == Some(std::ffi::OsStr::new("ade-grok.mjs"))) {
            for name in ["NODE_OPTIONS", "NODE_PATH", "CURSOR_API_KEY", "CURSOR_BACKEND_URL", "CURSOR_WEBSITE_URL"] {
                command_line.env_remove(name);
            }
        }
        if args.first().is_some_and(|s| std::path::Path::new(s).file_name() == Some(std::ffi::OsStr::new("ade-opencode.mjs"))) {
            for name in ["NODE_OPTIONS", "NODE_PATH", "ADE_OPENCODE_PASSWORD"] {
                command_line.env_remove(name);
            }
            if args.get(2).is_some_and(|url| !url.is_empty()) {
                command_line.env_remove("OPENCODE_PASSWORD").env_remove("OPENCODE_SERVER_PASSWORD");
            }
        }
        if matches!(args,[acp,dir,_,data,name] if acp=="acp" && dir=="--gemini-dir" && data=="--app-data-dir" && name=="antigravity-acp") {
            for name in super::ANTIGRAVITY_ENV {
                command_line.env_remove(name);
            }
        }
        let framed = super::copilot::speaks(command);
        if framed {
            for name in super::copilot::WITHHELD_ENV {
                command_line.env_remove(name);
            }
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command_line, 0);
        // A hidden console of its own: an interrupt its tools send to their whole console then ends no other agent.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command_line, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let mut child = command_line
            .args(args)
            .envs(env)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("Cannot start {}: {error}", command.join(" ")))?;
        #[cfg(unix)]
        GROUPS.lock().unwrap().push(child.id() as i32);
        #[cfg(windows)]
        let job = crate::windows::Job::for_child(&child, true).map_err(|error| {
            let _ = child.kill();
            format!("Cannot start {} in a job: {error}", command.join(" "))
        })?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        Ok((
            Rpc {
                stdin: Mutex::new(stdin),
                framed,
                child: Mutex::new(child),
                next_id: AtomicU64::new(1),
                killed: AtomicBool::new(false),
                exit_expected: AtomicBool::new(false),
                pending: Mutex::default(),
                #[cfg(windows)]
                job,
            },
            stdout,
        ))
    }

    /// Sends a request; the returned receiver gets its result or its error message.
    pub fn request(&self, method: &str, params: Value) -> async_channel::Receiver<Result<Value, String>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = async_channel::bounded(1);
        self.pending.lock().unwrap().insert(id, sender);
        if let Err(error) = self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            && !QUITTING.load(Ordering::SeqCst)
        {
            self.pending.lock().unwrap().remove(&id).map(|sender| sender.try_send(Err(error)));
        }
        receiver
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub fn respond(&self, id: &Value, result: Result<Value, (i64, String)>) -> Result<(), String> {
        self.write(&match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    /// Resolves a response to its request. A request or notification from the agent comes back for the caller.
    pub fn route(&self, message: Value) -> Option<Value> {
        if message.get("method").is_some() {
            return Some(message);
        }
        let id = message["id"].as_u64()?;
        let sender = self.pending.lock().unwrap().remove(&id)?;
        let result = match message.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or("The agent answered with an error.").to_string()),
            None => Ok(message["result"].clone()),
        };
        let _ = sender.try_send(result);
        None
    }

    /// Fails every request still waiting, once the agent's stdout has closed.
    pub fn closed(&self) {
        self.pending.lock().unwrap().clear();
    }

    /// True once `kill` or `expect_exit` ran, so the agent's exit was asked for.
    pub fn killed(&self) -> bool {
        self.killed.load(Ordering::Relaxed) || self.exit_expected.load(Ordering::Relaxed)
    }

    #[cfg(any(target_os = "linux", test, feature = "test-support"))]
    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap().id()
    }

    /// The agent's coming exit is asked for, so `killed` reports it before `kill` runs.
    pub fn expect_exit(&self) {
        self.exit_expected.store(true, Ordering::Relaxed);
    }

    /// Ends the agent and its children: its process group on Unix, its job on Windows; a launcher's binary, a shell's
    /// children. Returns at once; the returned thread waits for the group, so a close on the UI thread does not, and a
    /// quit can.
    pub fn kill(&self) -> std::thread::JoinHandle<()> {
        if self.killed.swap(true, Ordering::Relaxed) {
            return std::thread::spawn(|| {});
        }
        #[cfg(unix)]
        {
            let pid = self.child.lock().unwrap().id() as i32;
            unsafe { libc::kill(-pid, libc::SIGTERM) };
            std::thread::spawn(move || end_group(pid))
        }
        #[cfg(windows)]
        {
            self.job.terminate();
            let _ = self.child.lock().unwrap().wait();
            std::thread::spawn(|| {})
        }
    }

    fn write(&self, message: &Value) -> Result<(), String> {
        let mut line = serde_json::to_vec(message).expect("a Value serializes");
        if self.framed {
            line.splice(..0, format!("Content-Length: {}\r\n\r\n", line.len()).into_bytes());
        } else {
            line.push(b'\n');
        }
        let mut stdin = self.stdin.lock().unwrap();
        stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(|error| format!("The agent is gone: {error}"))
    }
}

/// Reads the agent's `stdout` until it closes: responses resolve their requests, each other message goes to `handle`,
/// and the events it returns go to `events`. Blocks, so an adapter runs it on its own thread.
pub fn read(rpc: &Rpc, stdout: ChildStdout, events: &async_channel::Sender<Event>, mut handle: impl FnMut(&Value) -> Option<Event>) {
    let mut stdout = BufReader::new(stdout);
    let mut next = || if rpc.framed { framed(&mut stdout) } else { stdout.by_ref().lines().next().and_then(Result::ok) };
    while let Some(line) = next() {
        hold_when_quitting();
        let Ok(mut message) = serde_json::from_str::<Value>(&line) else { continue };
        keep_field_order(&line, &mut message);
        let Some(incoming) = rpc.route(message) else { continue };
        if let Some(event) = handle(&incoming)
            && events.send_blocking(event).is_err()
        {
            break;
        }
    }
    hold_when_quitting();
    rpc.closed();
    if !rpc.killed() {
        let _ = events.send_blocking(Event::Error { text: "The agent exited.".into() });
    }
}

/// The next message of an output framed with `Content-Length`; None once it closed or stopped being framed.
fn framed(output: &mut impl BufRead) -> Option<String> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if output.read_line(&mut line).ok()? == 0 {
            return None;
        }
        match line.trim_end().split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("content-length") => length = Some(value.trim().parse::<usize>().ok().filter(|length| *length <= MAX_FRAME)?),
            _ if line.trim_end().is_empty() && length.is_some() => break,
            _ => {}
        }
    }
    let mut body = vec![0; length?];
    output.read_exact(&mut body).ok()?;
    String::from_utf8(body).ok()
}

/// Lists the fields of a form the agent asks with, `elicitation/create` or Copilot's `elicitation.requested` event, under
/// `FIELD_ORDER` as `line` has them: a `Value` sorts its keys.
fn keep_field_order(line: &str, message: &mut Value) {
    #[derive(Deserialize)]
    struct Message<P> {
        params: P,
    }
    #[derive(Deserialize)]
    struct Notice {
        event: Asked,
    }
    #[derive(Deserialize)]
    struct Asked {
        data: Params,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params {
        requested_schema: Form,
    }
    #[derive(Deserialize)]
    struct Form {
        properties: Names,
    }
    let request = message.pointer("/params/requestedSchema").is_some();
    let path = if request { "/params/requestedSchema" } else { "/params/event/data/requestedSchema" };
    let Some(schema) = message.pointer_mut(path).and_then(Value::as_object_mut) else { return };
    let asked =
        if request { serde_json::from_str::<Message<Params>>(line).map(|message| message.params) } else { serde_json::from_str::<Message<Notice>>(line).map(|message| message.params.event.data) };
    let Ok(asked) = asked else { return };
    schema.insert(FIELD_ORDER.into(), json!(asked.requested_schema.properties.0));
}

/// An object's keys, as written.
struct Names(Vec<String>);

impl<'de> Deserialize<'de> for Names {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Names, D::Error> {
        struct Keys;
        impl<'de> Visitor<'de> for Keys {
            type Value = Names;
            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Names, A::Error> {
                let mut names = Vec::new();
                while let Some((name, _)) = map.next_entry::<String, IgnoredAny>()? {
                    names.push(name);
                }
                Ok(Names(names))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

/// Whether the agent `pid` exited. It does not reap: until `waitpid` the pid, and so the group id, cannot go to a new
/// process such as another agent's group.
#[cfg(unix)]
fn exited(pid: i32) -> bool {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
    info.si_signo == libc::SIGCHLD
}

/// Waits up to 300 ms, what an agent gets between SIGTERM and SIGKILL.
#[cfg(unix)]
fn wait_until(done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
    while !done() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Waits after `kill`'s SIGTERM for the agent `pid`, SIGKILLs its group, and reaps it.
#[cfg(unix)]
fn end_group(pid: i32) {
    wait_until(|| exited(pid));
    GROUPS.lock().unwrap().retain(|group| *group != pid);
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::waitpid(pid, std::ptr::null_mut(), 0);
    }
}

/// The result of a request, or why it has none.
pub async fn result(receiver: async_channel::Receiver<Result<Value, String>>) -> Result<Value, String> {
    receiver.recv().await.map_err(|_| "The agent exited before it answered.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_keeps_the_order_the_agent_wrote_its_fields_in() {
        let order = |line: &str| {
            let mut message: Value = serde_json::from_str(line).unwrap();
            keep_field_order(line, &mut message);
            message["params"]["requestedSchema"][FIELD_ORDER].clone()
        };
        let form = r#"{"method":"elicitation/create","params":{"requestedSchema":{"properties":{"scope":{"type":"string"},"name":{"title":"x"},"area":{}}}}}"#;
        assert_eq!(order(form), json!(["scope", "name", "area"]));
        for other in [r#"{"params":{"requestedSchema":{"type":"object"}}}"#, r#"{"params":{"requestedSchema":null}}"#, r#"{"params":["x"]}"#, r#"{"result":{}}"#, "7"] {
            assert_eq!(order(other), Value::Null, "{other}");
        }
        let event = r#"{"method":"session.event","params":{"event":{"data":{"requestedSchema":{"properties":{"size":{},"color":{}}}}}}}"#;
        let mut message: Value = serde_json::from_str(event).unwrap();
        keep_field_order(event, &mut message);
        assert_eq!(message["params"]["event"]["data"]["requestedSchema"][FIELD_ORDER], json!(["size", "color"]));
    }

    #[test]
    fn a_framed_output_is_read_by_its_lengths_and_ends_at_a_broken_one() {
        let text = "starting\r\nContent-Length: 9\r\nContent-Type: x\r\n\r\n{\"a\":\"z\"}content-length:2\r\n\r\n{}Content-Length: 99999999999999\r\n\r\n{}";
        let mut output = std::io::Cursor::new(text);
        assert_eq!(framed(&mut output).as_deref(), Some(r#"{"a":"z"}"#));
        assert_eq!(framed(&mut output).as_deref(), Some("{}"));
        assert_eq!(framed(&mut output), None, "no message is that long");
        assert_eq!(framed(&mut std::io::Cursor::new("Content-Length: 5\r\n\r\n{}")), None, "cut off");
    }
}
