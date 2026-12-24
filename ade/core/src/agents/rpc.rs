//! JSON-RPC 2.0 over a child's stdin and stdout, one message per line. Used by the `acp` and `codex` adapters.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{Value, json};

use crate::event::Event;
use crate::workspace::pull_request;

pub const METHOD_NOT_FOUND: i64 = -32601;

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

/// The name of the agent `command` starts, when it works in the folder it starts in and nowhere else.
pub(super) fn only_in_its_folder(command: &[String]) -> Option<&'static str> {
    let script = Path::new(command.get(1)?).file_name()?;
    [("ade-pi.mjs", "Pi"), ("ade-muse.mjs", "Muse Code")].into_iter().find(|(file, _)| script == *file).map(|(_, name)| name)
}

pub struct Rpc {
    stdin: Mutex<ChildStdin>,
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
        if let Some(name) = only_in_its_folder(command) {
            pull_request::refuse(Path::new(cwd), name)?;
        }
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
        command_line.args(args).envs(env);
        if pull_request::start_in(&mut command_line, Path::new(cwd)).is_some() {
            // The sessions name their folder themselves. Its settings, plugins and tools stay out where an agent has a
            // switch for them: OpenCode the first, Gemini CLI the second, also when the user trusts every folder, and
            // the SDK of `ade-grok.mjs` the last.
            command_line.env("OPENCODE_DISABLE_PROJECT_CONFIG", "1").env("GEMINI_CLI_TRUST_WORKSPACE", "false").env("ADE_PULL_REQUEST", "1");
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command_line, 0);
        // A hidden console of its own: an interrupt its tools send to their whole console then ends no other agent.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command_line, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let mut child = command_line.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|error| format!("Cannot start {}: {error}", command.join(" ")))?;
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
        line.push(b'\n');
        let mut stdin = self.stdin.lock().unwrap();
        stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(|error| format!("The agent is gone: {error}"))
    }
}

/// Reads the agent's `stdout` until it closes: responses resolve their requests, each other message goes to `handle`,
/// and the events it returns go to `events`. Blocks, so an adapter runs it on its own thread.
pub fn read(rpc: &Rpc, stdout: ChildStdout, events: &async_channel::Sender<Event>, mut handle: impl FnMut(&Value) -> Option<Event>) {
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        hold_when_quitting();
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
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
