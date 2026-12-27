//! `agent app [path]`, the equivalent of T3 Code's `t3 app [path]`: the CLI asks the running app, over a socket only
//! this user can reach, to open a folder as a project. The protocol and its limits are T3 Code's
//! (`apps/desktop/src/app/DesktopAppActivation.ts`, `DesktopAppActivationBroker.ts`, `apps/server/src/cli/app.ts`):
//! one JSON line each way, at most 64 KiB, 5 s to send the request, 15 s for the window to open the project.
//!
//! The CLI's half lives in `cli/`; `client` below is its reference, kept here with the tests that fix the contract.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use ade_core::local_socket::{self, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: u64 = 1;
const MAX_LINE_BYTES: usize = 64 * 1024;
/// How long a connection may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the window has to open the project.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// What the CLI asked for, as the window gets it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ControlRequest {
    pub request_id: String,
    /// An absolute folder on this computer.
    pub workspace_root: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ControlCode {
    InvalidRequest,
    RendererUnavailable,
    EnvironmentUnavailable,
    PlatformMismatch,
    ProjectCreateFailed,
    ThreadOpenFailed,
    RequestTimeout,
    InternalError,
}

/// The window's answer: the project and the session it opened, or why it could not.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
pub struct ControlReply {
    pub request_id: String,
    pub project: Option<String>,
    pub session: Option<String>,
    pub code: Option<ControlCode>,
    pub message: Option<String>,
}

fn failure(request_id: &str, code: ControlCode, message: &str) -> Value {
    json!({ "version": PROTOCOL_VERSION, "requestId": request_id, "ok": false, "code": code, "message": message })
}

impl ControlReply {
    fn line(&self) -> Value {
        match (&self.project, &self.session) {
            (Some(project), Some(session)) => json!({ "version": PROTOCOL_VERSION, "requestId": self.request_id, "ok": true, "projectId": project, "threadId": session }),
            _ => failure(
                &self.request_id,
                self.code.unwrap_or(ControlCode::InternalError),
                self.message.as_deref().filter(|message| !message.trim().is_empty()).unwrap_or("Agent could not open the project."),
            ),
        }
    }
}

/// The request a line holds, or the failure to answer it with.
fn decode(line: &str) -> Result<Value, Value> {
    serde_json::from_str(line).map_err(|_| failure("invalid-request", ControlCode::InvalidRequest, "The desktop app request is not valid JSON."))
}

fn workspace(value: Value) -> Result<ControlRequest, Value> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty() && text.trim() == *text);
    let invalid = || failure(text("requestId").unwrap_or("invalid-request"), ControlCode::InvalidRequest, "The desktop app request is invalid.");
    let (Some(request_id), Some(workspace_root), Some(platform)) = (text("requestId"), text("workspaceRoot"), text("platform")) else { return Err(invalid()) };
    if value.get("version").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) || text("type") != Some("open-workspace") || !matches!(platform, "macos" | "linux" | "windows") {
        return Err(invalid());
    }
    if platform != std::env::consts::OS {
        let message = format!("The command path is for {platform}, but the desktop app runs on {}. Cross-platform path mapping is not supported.", std::env::consts::OS);
        return Err(failure(request_id, ControlCode::PlatformMismatch, &message));
    }
    if !Path::new(workspace_root).is_absolute() {
        return Err(invalid());
    }
    Ok(ControlRequest { request_id: request_id.to_string(), workspace_root: workspace_root.to_string() })
}

struct Pending {
    request: ControlRequest,
    answer: mpsc::Sender<Value>,
    /// The load of the window that took it; None while it waits.
    taken_by: Option<String>,
}

#[derive(Default)]
struct Queue {
    #[cfg(unix)]
    owner: Option<crate::shell::AppHandle>,
    pending: Vec<Pending>,
    closed: bool,
}

/// Requests wait here until the window takes them, one at a time and in arrival order.
#[derive(Default)]
pub struct Broker(Mutex<Queue>);

impl Broker {
    #[cfg(unix)]
    pub fn attach_owner(&self, app: crate::shell::AppHandle) {
        self.0.lock().unwrap().owner = Some(app);
    }

    /// Queues `request`; the receiver gets its one answer.
    fn request(&self, request: ControlRequest) -> Result<mpsc::Receiver<Value>, Value> {
        let mut queue = self.0.lock().unwrap();
        if queue.closed {
            return Err(failure(&request.request_id, ControlCode::RendererUnavailable, "Agent is shutting down."));
        }
        if queue.pending.iter().any(|pending| pending.request.request_id == request.request_id) {
            return Err(failure(&request.request_id, ControlCode::InvalidRequest, "The request id is already in use."));
        }
        let (answer, answered) = mpsc::channel();
        queue.pending.push(Pending { request, answer, taken_by: None });
        Ok(answered)
    }

    /// The next request for the load `page` of the window, or None while it still works on one. A request an earlier load
    /// took and never answered is failed: that load is gone.
    pub fn take(&self, page: &str) -> Option<ControlRequest> {
        let mut queue = self.0.lock().unwrap();
        queue.pending.retain(|pending| match &pending.taken_by {
            Some(taker) if taker != page => {
                let _ = pending.answer.send(failure(&pending.request.request_id, ControlCode::RendererUnavailable, "The Agent window reloaded before it opened the project."));
                false
            }
            _ => true,
        });
        if queue.pending.iter().any(|pending| pending.taken_by.is_some()) {
            return None;
        }
        let next = queue.pending.first_mut()?;
        next.taken_by = Some(page.to_string());
        Some(next.request.clone())
    }

    /// The window's answer to the request it took.
    pub fn complete(&self, reply: &ControlReply) {
        self.settle(&reply.request_id, Some(reply.line()));
    }

    /// Ends a request; with no answer, nobody waits for one any more.
    fn settle(&self, request_id: &str, answer: Option<Value>) {
        let mut queue = self.0.lock().unwrap();
        let Some(index) = queue.pending.iter().position(|pending| pending.request.request_id == request_id) else { return };
        let pending = queue.pending.remove(index);
        if let Some(answer) = answer {
            let _ = pending.answer.send(answer);
        }
    }

    /// Whether a request waits for the window.
    #[cfg(all(test, unix))]
    fn waiting(&self) -> bool {
        self.0.lock().unwrap().pending.iter().any(|pending| pending.taken_by.is_none())
    }

    /// The app quits: every waiting command hears it.
    pub fn close(&self) {
        let mut queue = self.0.lock().unwrap();
        queue.closed = true;
        #[cfg(unix)]
        drop(queue.owner.take());
        for pending in queue.pending.drain(..) {
            let _ = pending.answer.send(failure(&pending.request.request_id, ControlCode::RendererUnavailable, "Agent is shutting down."));
        }
    }
}

/// Where the app listens: a socket named after the app's store, in a folder named after the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub socket: PathBuf,
    pub directory: PathBuf,
}

/// The first 24 hex digits of the SHA-256 of `value`: short enough for a Unix socket path.
fn short_hash(value: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, value.as_bytes()).as_ref()[..12].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `<temp>/agent-app-<user id>/<hash of the store path>.sock`; under `/tmp` when the system's temporary folder makes
/// the path longer than a Unix socket address holds.
pub fn address(store: &Path, temp: &Path, user: Option<u32>) -> Address {
    let hash = short_hash(&store.to_string_lossy());
    let folder = format!("agent-app-{}", user.map_or_else(|| hash[..12].to_string(), |user| user.to_string()));
    let name = format!("{hash}.sock");
    let mut directory = temp.join(&folder);
    let limit = if cfg!(target_os = "linux") { 107 } else { 103 };
    if cfg!(unix) && directory.join(&name).as_os_str().len() > limit {
        directory = Path::new("/tmp").join(&folder);
    }
    Address { socket: directory.join(name), directory }
}

#[cfg(unix)]
unsafe extern "C" {
    fn geteuid() -> u32;
}

/// The user this process acts as: the owner of what it creates.
#[cfg(unix)]
pub fn user_id() -> Option<u32> {
    // SAFETY: geteuid takes no arguments and cannot fail.
    Some(unsafe { geteuid() })
}

#[cfg(not(unix))]
pub fn user_id() -> Option<u32> {
    None
}

/// What a request does besides waiting for the window: raise it and tell the window.
pub type Announce = dyn Fn() + Send + Sync;

/// The listening socket. Dropping it stops the listener, which then removes the socket it made.
pub struct Server {
    stop: Arc<AtomicBool>,
    #[cfg(unix)]
    listener: Option<std::thread::JoinHandle<()>>,
    #[cfg(not(unix))]
    address: Address,
}

impl Server {
    pub fn start(address: Address, user: Option<u32>, broker: Arc<Broker>, announce: Arc<Announce>) -> Result<Server, String> {
        let failed = |error: std::io::Error| format!("Could not start the desktop app control socket at {}: {error}", address.socket.display());
        let stop = Arc::new(AtomicBool::new(false));
        let listener = listen(&address, user, stop.clone(), broker, announce).map_err(failed)?;
        #[cfg(unix)]
        {
            Ok(Server { stop, listener: Some(listener) })
        }
        #[cfg(not(unix))]
        {
            drop(listener);
            Ok(Server { stop, address })
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The process may exit as soon as this returns. Let the Unix listener finish its inode-checked cleanup.
        #[cfg(unix)]
        if let Some(listener) = self.listener.take() {
            listener.thread().unpark();
            let _ = listener.join();
        }
        // The blocking listener on Windows needs a connection to leave accept.
        #[cfg(not(unix))]
        let _ = local_socket::connect(&self.address.socket);
    }
}

/// The folder only this user can enter: made with mode 0700, refused when it is a link or someone else's.
#[cfg(unix)]
fn prepare_directory(directory: &Path, user: Option<u32>) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
    match std::fs::DirBuilder::new().recursive(true).mode(0o700).create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = std::fs::symlink_metadata(directory)?;
    if !metadata.is_dir() {
        return Err(std::io::Error::other(format!("{} is not a directory.", directory.display())));
    }
    if user.is_some_and(|user| metadata.uid() != user) {
        return Err(std::io::Error::other(format!("{} is owned by another user.", directory.display())));
    }
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
}

#[cfg(unix)]
fn inode(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::symlink_metadata(path).ok().map(|metadata| metadata.ino())
}

/// Binds under a name of its own first, so the socket other processes find is never half made: `replace` moves it
/// over whatever is at the address; without it, it takes the address only when nothing is there.
#[cfg(unix)]
fn bind(address: &Address, replace: bool) -> std::io::Result<local_socket::Listener> {
    use std::os::unix::fs::PermissionsExt as _;
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.subsec_nanos());
    let staging = address.directory.join(format!("{:x}{unique:x}.tmp", std::process::id()));
    let listener = local_socket::bind(&staging)?;
    let placed = std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600))
        .and_then(|_| if replace { std::fs::rename(&staging, &address.socket) } else { std::fs::hard_link(&staging, &address.socket).and_then(|_| std::fs::remove_file(&staging)) });
    if let Err(error) = placed {
        let _ = std::fs::remove_file(&staging);
        return Err(error);
    }
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// How often the listener looks for a connection, for the stop flag, and whether its socket is still there.
#[cfg(unix)]
const POLL: Duration = Duration::from_millis(200);

#[cfg(unix)]
fn listen(address: &Address, user: Option<u32>, stop: Arc<AtomicBool>, broker: Arc<Broker>, announce: Arc<Announce>) -> std::io::Result<std::thread::JoinHandle<()>> {
    prepare_directory(&address.directory, user)?;
    let mut listener = bind(address, true)?;
    let mut ours = inode(&address.socket);
    let address = address.clone();
    std::thread::Builder::new().name("ade-app-control".into()).spawn(move || {
        let mut reported = false;
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (broker, announce) = (broker.clone(), announce.clone());
                    let _ = std::thread::Builder::new().name("ade-app-control-request".into()).spawn(move || {
                        // macOS hands the listener's non-blocking mode to the connection.
                        if stream.set_nonblocking(false).is_ok() {
                            serve(stream, &broker, announce.as_ref());
                        }
                    });
                    continue;
                }
                Err(error) if error.kind() != std::io::ErrorKind::WouldBlock && !reported => {
                    reported = true;
                    eprintln!("ade: the app control socket at {}: {error}", address.socket.display());
                }
                Err(_) => {}
            }
            std::thread::park_timeout(POLL);
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // A cleaner of temporary files may remove the socket while the app runs. Take the address again when
            // it is free; replacing a socket that is there would let two apps trade the path forever.
            if inode(&address.socket).is_none()
                && prepare_directory(&address.directory, user).is_ok()
                && let Ok(next) = bind(&address, false)
            {
                listener = next;
                ours = inode(&address.socket);
            }
        }
        // Another app may have taken the address since; only this app's own socket is removed.
        if ours.is_some() && inode(&address.socket) == ours {
            let _ = std::fs::remove_file(&address.socket);
        }
    })
}

#[cfg(not(unix))]
fn listen(address: &Address, _: Option<u32>, stop: Arc<AtomicBool>, broker: Arc<Broker>, announce: Arc<Announce>) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::fs::create_dir_all(&address.directory)?;
    // A socket file left by a crash refuses connections; a running app was found by the single-instance hand-off.
    let _ = std::fs::remove_file(&address.socket);
    let listener = local_socket::bind(&address.socket)?;
    let socket = address.socket.clone();
    std::thread::Builder::new().name("ade-app-control".into()).spawn(move || {
        for stream in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(stream) = stream else { continue };
            let (broker, announce) = (broker.clone(), announce.clone());
            let _ = std::thread::Builder::new().name("ade-app-control-request".into()).spawn(move || serve(stream, &broker, announce.as_ref()));
        }
        let _ = std::fs::remove_file(&socket);
    })
}

/// Reads up to the first newline; None when the connection closed or stalled first. Err holds the answer for a
/// request that is too large.
fn read_line(stream: &mut Stream) -> Result<Option<String>, Value> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        if buffer.len() > MAX_LINE_BYTES {
            return Err(failure("invalid-request", ControlCode::InvalidRequest, "The desktop app request is too large."));
        }
        if let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
            return Ok(Some(String::from_utf8_lossy(&buffer[..end]).into_owned()));
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else { return Ok(None) };
        // A command that has gone away makes macOS refuse the limit; the read then ends at once, and so does this.
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(read) if read > 0 => buffer.extend_from_slice(&chunk[..read]),
            _ => return Ok(None),
        }
    }
}

/// Whether the command went away before its answer.
fn hung_up(stream: &mut Stream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return true;
    }
    let mut byte = [0u8; 1];
    let gone = match stream.read(&mut byte) {
        Ok(read) => read == 0,
        Err(error) => error.kind() != std::io::ErrorKind::WouldBlock,
    };
    stream.set_nonblocking(false).is_err() || gone
}

/// Waits for the window's answer to `request_id`; None when the command left first.
fn await_answer(stream: &mut Stream, broker: &Broker, request_id: &str, answered: &mpsc::Receiver<Value>, limit: Duration) -> Option<Value> {
    let deadline = Instant::now() + limit;
    loop {
        match answered.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return Some(answer),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) if hung_up(stream) => {
                // The command closed before the window was ready: nobody waits for this one.
                broker.settle(request_id, None);
                return None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                broker.settle(request_id, None);
                return Some(failure(request_id, ControlCode::RequestTimeout, "The desktop app did not finish opening the project in time."));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn serve(mut stream: Stream, broker: &Broker, announce: &Announce) {
    let answer = match read_line(&mut stream).and_then(|line| line.map(|line| decode(&line)).transpose()) {
        Ok(None) => return,
        Err(answer) => answer,
        #[cfg(unix)]
        Ok(Some(value)) if matches!(value["type"].as_str(), Some("client-access" | "workflow" | "link-environments" | "tool" | "usage")) => {
            let app = broker.0.lock().unwrap().owner.clone();
            owner::answer(app.as_ref(), value)
        }
        Ok(Some(value)) => match workspace(value).and_then(|request| {
            let request_id = request.request_id.clone();
            broker.request(request).map(|answered| (request_id, answered))
        }) {
            Err(answer) => answer,
            Ok((request_id, answered)) => {
                announce();
                let Some(answer) = await_answer(&mut stream, broker, &request_id, &answered, REQUEST_TIMEOUT) else { return };
                answer
            }
        },
    };
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let _ = stream.write_all(format!("{answer}\n").as_bytes());
    let _ = stream.flush();
}

/// The CLI's half of the contract, as `cli/` implements it for `agent app [path]`: a port of T3 Code's
/// `apps/server/src/cli/app.ts`. Unlike T3 Code, which answers every failure with "Could not reach…", it says which
/// one happened.
#[cfg(unix)]
pub mod client {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    use super::*;

    /// How long the command waits for the app: the window's 15 s and a margin.
    pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(17);
    /// The app takes its address again within two polls after a cleaner removed the socket; the command waits that
    /// out, and never sends a request twice.
    const RECLAIM_WINDOW: Duration = Duration::from_millis(1200);
    const RETRY: Duration = Duration::from_millis(200);
    #[cfg(test)]
    pub const OVER_SSH: &str = "`agent app` only controls a desktop app on the same machine. It cannot run over SSH.";
    pub const NOT_PRIVATE: &str = "The desktop app socket directory is not private or owned by this user, so nothing was sent to it.";
    pub const UNREACHABLE: &str = "Could not reach the Agent desktop app. Start or update the desktop app on this machine, then run `agent app` again.";
    pub const NO_RESPONSE: &str = "The desktop app did not respond in time. Check the Agent window: the folder may still open there.";

    #[cfg(test)]
    pub struct Environment<'a> {
        pub ssh_connection: Option<&'a str>,
        pub ssh_tty: Option<&'a str>,
        pub cwd: &'a Path,
        pub home: &'a Path,
        pub user: Option<u32>,
        pub timeout: Duration,
    }

    /// `path` as an absolute one: `~` is the home folder, a relative path starts at `cwd`, `.` and `..` are resolved
    /// by name alone, as Node's `path.resolve` does.
    #[cfg(test)]
    pub fn resolve(path: &str, cwd: &Path, home: &Path) -> PathBuf {
        let expanded = match path.strip_prefix('~') {
            Some("") => home.to_path_buf(),
            Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
            _ => cwd.join(path),
        };
        let mut resolved = PathBuf::new();
        for component in expanded.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    resolved.pop();
                }
                other => resolved.push(other),
            }
        }
        resolved
    }

    pub(super) fn connect(address: &Address, user: Option<u32>) -> Result<Stream, String> {
        let started = Instant::now();
        loop {
            let missing = match std::fs::symlink_metadata(&address.directory) {
                Ok(metadata) if metadata.is_dir() && user.is_some_and(|user| metadata.uid() == user) && metadata.permissions().mode() & 0o077 == 0 => false,
                Ok(_) => return Err(NOT_PRIVATE.into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
                Err(_) => return Err(UNREACHABLE.into()),
            };
            let refused = match (!missing).then(|| local_socket::connect(&address.socket)) {
                Some(Ok(stream)) => return Ok(stream),
                Some(Err(error)) => matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused),
                None => true,
            };
            if !refused || started.elapsed() >= RECLAIM_WINDOW {
                return Err(UNREACHABLE.into());
            }
            std::thread::sleep(RETRY);
        }
    }

    pub(super) fn read_response(stream: &mut Stream, timeout: Duration, limit: usize) -> Result<Value, String> {
        let deadline = Instant::now() + timeout;
        let mut buffer = Vec::<u8>::new();
        let mut scanned = 0;
        let mut chunk = [0u8; 4096];
        loop {
            if buffer.len() > limit {
                return Err("The desktop app response is too large.".into());
            }
            if let Some(end) = buffer[scanned..].iter().position(|byte| *byte == b'\n').map(|i| scanned + i) {
                return serde_json::from_slice(&buffer[..end]).map_err(|_| "The desktop app response is not valid JSON.".to_string());
            }
            scanned = buffer.len();
            let left = deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or(NO_RESPONSE)?;
            // macOS refuses a timeout on a socket whose other end has closed (EINVAL). What the app wrote before it
            // closed is still here to read, and the read returns at once, so the refusal is no failure.
            let _ = stream.set_read_timeout(Some(left));
            match stream.read(&mut chunk) {
                Ok(0) => return Err("The desktop app closed the connection.".into()),
                Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err(NO_RESPONSE.into()),
                Err(_) => return Err("The desktop app closed the connection.".into()),
            }
        }
    }

    /// Runs `agent app [path]`: Ok is the line for stdout, Err the one for stderr with exit code 1.
    #[cfg(test)]
    pub fn open_workspace(address: &Address, path: Option<&str>, request_id: &str, environment: &Environment) -> Result<String, String> {
        if environment.ssh_connection.is_some() || environment.ssh_tty.is_some() {
            return Err(OVER_SSH.into());
        }
        let root = resolve(path.unwrap_or("."), environment.cwd, environment.home);
        if !root.is_dir() {
            return Err(format!("{} is not a directory, so nothing was opened.", root.display()));
        }
        let mut stream = connect(address, environment.user)?;
        let request = json!({ "version": PROTOCOL_VERSION, "requestId": request_id, "type": "open-workspace", "workspaceRoot": root.to_string_lossy(), "platform": std::env::consts::OS });
        // Both limits go on before anything is sent, while the app's end is certainly open.
        let limits = stream.set_write_timeout(Some(environment.timeout)).and_then(|_| stream.set_read_timeout(Some(environment.timeout)));
        limits.and_then(|_| stream.write_all(format!("{request}\n").as_bytes())).map_err(|_| UNREACHABLE.to_string())?;
        let response = read_response(&mut stream, environment.timeout, MAX_LINE_BYTES)?;
        let text = |key: &str| response.get(key).and_then(Value::as_str);
        let opened = match response.get("ok").and_then(Value::as_bool) {
            Some(true) => text("projectId").zip(text("threadId")).map(|_| Ok(())),
            Some(false) => text("code").zip(text("message")).map(Err),
            None => None,
        };
        let opened = opened.filter(|_| response.get("version").and_then(Value::as_u64) == Some(PROTOCOL_VERSION) && text("requestId").is_some()).ok_or("The desktop app response is invalid.")?;
        if text("requestId") != Some(request_id) {
            return Err("The desktop app response did not match this request.".into());
        }
        match opened {
            Ok(()) => Ok(format!("Opened {} in Agent.", root.display())),
            Err((code, message)) => Err(format!("Agent could not open {} ({code}): {message}", root.display())),
        }
    }
}

#[cfg(unix)]
mod owner {
    use super::*;
    use crate::client_access::OwnerRequest;

    #[derive(Serialize, Deserialize)]
    #[serde(tag = "type", deny_unknown_fields)]
    pub(super) enum Command {
        #[serde(rename = "client-access")]
        Access { command: OwnerRequest },
        #[serde(rename = "link-environments")]
        Link { text: String, access: crate::linked_hosts::Access },
        /// A tool an outside app gets, for `thread …` and `project …`.
        #[serde(rename = "tool")]
        Tool { name: String, arguments: Value },
        #[serde(rename = "usage")]
        Usage { args: Vec<String> },
        #[serde(rename = "workflow")]
        Workflow { args: Vec<String> },
    }

    pub(super) fn answer(app: Option<&crate::shell::AppHandle>, mut value: Value) -> Value {
        let id = value["requestId"].as_str().unwrap_or_default().to_owned();
        if value["version"] != PROTOCOL_VERSION || id.is_empty() || id.len() > 128 {
            return failure("invalid-request", ControlCode::InvalidRequest, "Invalid owner request.");
        }
        let Some(app) = app else { return failure(&id, ControlCode::RendererUnavailable, "Agent is shutting down.") };
        if let Some(fields) = value.as_object_mut() {
            fields.remove("version");
            fields.remove("requestId");
        }
        let result = match serde_json::from_value(value) {
            Ok(Command::Link { text, access }) => crate::linked_hosts::owner_link(app, &text, access),
            Ok(Command::Access { command }) => crate::client_access::owner_request(app, command),
            Ok(Command::Tool { name, arguments }) => crate::external_mcp::owner_tool(app, &name, &arguments),
            Ok(Command::Usage { args }) => crate::usage::cli::read(app, &args),
            Ok(Command::Workflow { args }) => crate::automations::workflow_request(app, &args),
            Err(_) => Err("Invalid owner request.".into()),
        };
        match result {
            Ok(data) => json!({"requestId":id, "version":PROTOCOL_VERSION, "ok":true, "data":data}),
            Err(reason) => failure(&id, ControlCode::InvalidRequest, &reason),
        }
    }

    pub(super) fn require_local() -> Result<(), String> {
        if ["SSH_CONNECTION", "SSH_TTY"].iter().any(|key| std::env::var_os(key).is_some()) {
            return Err("Run this command on the computer running Agent.".into());
        }
        Ok(())
    }

    pub(super) fn run(command: Command) -> Result<Value, String> {
        run_at(command, None)
    }

    pub(super) fn run_at(command: Command, root: Option<std::path::PathBuf>) -> Result<Value, String> {
        require_local()?;
        // A batch can wait on several rounds of independent network timeouts.
        // A tool may start an agent and make a worktree.
        let timeout = if matches!(&command, Command::Link { .. } | Command::Tool { .. }) { Duration::from_secs(600) } else { client::RESPONSE_TIMEOUT };
        let limit = match &command {
            Command::Access { .. } | Command::Link { .. } => MAX_LINE_BYTES,
            Command::Tool { .. } | Command::Workflow { .. } | Command::Usage { .. } => 4 << 20,
        };
        let request_id = crate::ipc::new_id();
        let mut request = serde_json::to_value(command).map_err(|e| e.to_string())?;
        request["version"] = json!(PROTOCOL_VERSION);
        request["requestId"] = json!(request_id);
        let line = request.to_string();
        if line.len() >= MAX_LINE_BYTES {
            return Err("The command exceeds 64 KiB.".into());
        }
        let root = root.or_else(|| std::env::home_dir().map(|home| home.join(".agents/app"))).ok_or("Missing home folder.")?;
        let user = user_id();
        let addr = address(&root, &std::env::temp_dir(), user);
        let mut socket = client::connect(&addr, user).map_err(|why| if why == client::UNREACHABLE { "Open Agent on this computer first.".to_string() } else { why })?;
        socket.set_write_timeout(Some(READ_TIMEOUT)).and_then(|_| writeln!(socket, "{line}")).map_err(|e| e.to_string())?;
        let reply =
            client::read_response(&mut socket, timeout, limit).map_err(|why| if why == client::NO_RESPONSE { "Agent did not respond. Check its state before retrying.".to_string() } else { why })?;
        if reply["requestId"] != request_id || reply["version"] != PROTOCOL_VERSION {
            return Err("Update the running Agent app to use this command.".into());
        }
        if reply["ok"] != true {
            return Err(reply["message"].as_str().unwrap_or("The command failed.").into());
        }
        Ok(reply["data"].clone())
    }
}

/// Calls a tool of the running app as this computer's own command line.
pub fn owner_tool(name: &str, arguments: Value) -> Result<Value, crate::host_cli::Failure> {
    use crate::host_cli::Failure;
    #[cfg(unix)]
    let answer = owner::run(owner::Command::Tool { name: name.into(), arguments });
    #[cfg(not(unix))]
    let answer: Result<Value, String> = {
        let _ = (name, arguments);
        Err("Work with threads and projects in Agent's window on this platform.".into())
    };
    let answer = answer.map_err(|reason| Failure::new("unreachable", reason))?;
    match answer.get("error") {
        Some(error) => Err(Failure::new(error["code"].as_str().unwrap_or_default(), error["message"].as_str().unwrap_or("The command failed."))),
        None => Ok(answer["result"].clone()),
    }
}

pub fn workflow_cli(args: &[String]) -> Option<i32> {
    if args.get(1).is_none_or(|command| command != "workflow") {
        return None;
    }
    if args.get(2).is_none_or(|arg| matches!(arg.as_str(), "--help" | "-h")) {
        println!(
            "workflow start NAME [--input JSON] [--key KEY] | list [--status STATUS] [--tag TAG] [--subject ID] | show RUN | resume RUN | cancel RUN [--reason TEXT]\nworkflow questions [--kind KIND] | signal JSON (--run RUN --wait NAME | --workflow NAME --channel CHANNEL) | withdraw --run RUN --wait NAME [--reason TEXT]\nworkflow hooks | store list | store set KEY JSON"
        );
        return Some(0);
    }
    #[cfg(unix)]
    let result = owner::run(owner::Command::Workflow { args: args[2..].to_vec() });
    #[cfg(not(unix))]
    let result: Result<Value, String> = Err("Manage workflows on the Workflows page on this platform.".into());
    Some(match result {
        Ok(data) => {
            println!("{data}");
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    })
}

const LINK_HELP: &str = "environment link --from FILE|- [--access read-only|approval-required|auto-accept-edits|auto|full-access]\nOne address and pairing code per line. Use - for stdin. Existing links remain unchanged. The default access is approval-required.";

#[cfg(unix)]
fn link_request(args: &[String]) -> Result<owner::Command, String> {
    use crate::linked_hosts::Access;
    owner::require_local()?;
    let (mut file, mut access) = (None, None);
    for pair in args.chunks(2) {
        let [flag, value] = pair else { return Err(LINK_HELP.into()) };
        match flag.as_str() {
            "--from" if file.is_none() && !value.is_empty() && !value.starts_with("--") => file = Some(value),
            "--access" if access.is_none() => access = Some(Access::named(value).ok_or(LINK_HELP)?),
            _ => return Err(LINK_HELP.into()),
        }
    }
    // Read as the invoking process. Never give the desktop a path to open or a code via argv.
    let mut input: Box<dyn Read> = match file.ok_or(LINK_HELP)?.as_str() {
        "-" => Box::new(std::io::stdin()),
        path => {
            use std::os::unix::fs::OpenOptionsExt;
            let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).map_err(|_| "Cannot open the link file.")?;
            if !file.metadata().is_ok_and(|meta| meta.is_file()) {
                return Err("Use a regular link file or - for stdin.".into());
            }
            Box::new(file)
        }
    };
    let mut text = String::new();
    input.by_ref().take(MAX_LINE_BYTES as u64).read_to_string(&mut text).map_err(|_| "Cannot read the link file as UTF-8.")?;
    if text.len() >= MAX_LINE_BYTES {
        return Err("Split the link file into smaller batches.".into());
    }
    Ok(owner::Command::Link { text, access: access.unwrap_or_default() })
}

pub fn link_cli(args: &[String]) -> Option<i32> {
    let [_, area, op, rest @ ..] = args else { return None };
    if area != "environment" || op != "link" {
        return None;
    }
    if matches!(rest,[flag] if matches!(flag.as_str(),"--help"|"-h")) {
        println!("{LINK_HELP}");
        return Some(0);
    }
    #[cfg(unix)]
    let result = link_request(rest).and_then(owner::run);
    #[cfg(not(unix))]
    let result: Result<Value, String> = Err("Use Link several in Settings → Environments on this platform.".into());
    Some(match result {
        Ok(report) => {
            println!("{report}");
            i32::from(report["ok"] != true)
        }
        Err(reason) => {
            eprintln!("{reason}");
            1
        }
    })
}

pub fn auth_cli(args: &[String]) -> Option<i32> {
    if args.get(1).is_some_and(|command| command == "usage") {
        if args.get(2).is_none_or(|value| matches!(value.as_str(), "--help" | "-h")) {
            println!("usage limits [--base-dir DIR]\nusage tokens|cost [--since YYYY-MM-DD] [--until YYYY-MM-DD] [--base-dir DIR]");
            return Some(0);
        }
        #[cfg(unix)]
        let result = crate::usage::cli::target(&args[2..]).and_then(|(root, args)| owner::run_at(owner::Command::Usage { args }, root));
        #[cfg(not(unix))]
        let result: Result<Value, String> = Err("Open Usage in Agent on this platform.".into());
        return Some(match result {
            Ok(report) => {
                println!("{report}");
                0
            }
            Err(reason) => {
                eprintln!("{reason}");
                1
            }
        });
    }
    if args.get(1).is_some_and(|command| command == "mcp") {
        let json = match &args[2..] {
            [op] if op == "url" => false,
            [op, flag] if op == "url" && flag == "--json" => true,
            _ => {
                eprintln!("Usage: mcp url [--json]");
                return Some(2);
            }
        };
        #[cfg(unix)]
        let result = owner::run(owner::Command::Access { command: crate::client_access::OwnerRequest::McpUrl });
        #[cfg(not(unix))]
        let result: Result<Value, String> = Err("Copy the MCP URL in Settings → Client access on this platform.".into());
        return Some(match result {
            Ok(data) if data["url"].is_string() => {
                eprintln!("Only apps on this computer can reach this URL.");
                if json {
                    println!("{data}");
                } else {
                    println!("{}", data["url"].as_str().unwrap_or_default());
                }
                0
            }
            Ok(_) => {
                eprintln!("The application returned no MCP URL.");
                1
            }
            Err(error) => {
                eprintln!("{error}");
                1
            }
        });
    }
    let pair = args.get(1).is_some_and(|command| command == "pair");
    if !pair && args.get(1).is_none_or(|command| command != "auth") {
        return None;
    }
    if pair && args.get(2).is_some_and(|arg| matches!(arg.as_str(), "-h" | "--help")) {
        println!(
            "pair [--label NAME] [--scope PERMISSION]… [--address ORIGIN]\nReview pairing in the Agent window. Permissions: orchestration:read (required), orchestration:operate, source-control:write, diagnostics:read, filesystem:read. Use an existing address or omit it for local access."
        );
        return Some(0);
    }
    #[cfg(unix)]
    let result = if pair { crate::client_access::OwnerRequest::review(&args[2..]) } else { crate::client_access::OwnerRequest::parse(&args[2..]) }
        .and_then(|command| owner::run(owner::Command::Access { command }));
    #[cfg(not(unix))]
    let result: Result<Value, String> = Err("Manage clients in Settings → Client access on this platform.".into());
    Some(match result {
        Ok(data) => {
            println!("{data}");
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead as _, BufReader};
    use std::os::unix::fs::PermissionsExt as _;

    use super::client::{Environment, NO_RESPONSE, NOT_PRIVATE, OVER_SSH, UNREACHABLE, open_workspace, resolve};
    use super::*;

    #[test]
    fn only_workflow_responses_may_exceed_the_workspace_limit() {
        let data = "x".repeat(MAX_LINE_BYTES + 512);
        for limit in [MAX_LINE_BYTES, 4 << 20] {
            let (mut reader, mut writer) = Stream::pair().unwrap();
            let line = json!({"data":data});
            let sender = std::thread::spawn(move || writeln!(writer, "{line}"));
            let reply = client::read_response(&mut reader, Duration::from_secs(3), limit);
            drop(reader);
            let _ = sender.join().unwrap();
            if limit == MAX_LINE_BYTES {
                assert!(reply.unwrap_err().contains("too large"));
            } else {
                assert_eq!(reply.unwrap()["data"], data);
            }
        }
    }

    #[test]
    fn owner_commands_reject_mixed_payloads_and_invalid_identifiers() {
        use crate::client_access::OwnerRequest;
        for id in ["", "abc", &"z".repeat(32), &"1".repeat(33)] {
            assert!(OwnerRequest::parse(&["session".into(), "revoke".into(), id.into()]).is_err());
        }
        let mixed = json!({"type":"client-access","command":"sessions","args":["list"]});
        assert!(serde_json::from_value::<owner::Command>(mixed).is_err());
    }

    struct App {
        temp: tempfile::TempDir,
        address: Address,
        broker: Arc<Broker>,
        announced: mpsc::Receiver<()>,
        server: Server,
    }

    /// A folder under /tmp: the system's own temporary folder is long enough on macOS to push the socket path past
    /// its limit, and the address would then move to the shared `/tmp/agent-app-<user>`.
    fn scratch() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("ade-desktop-control-").tempdir_in("/tmp").unwrap()
    }

    fn app() -> App {
        let temp = scratch();
        let address = address(&temp.path().join("store"), temp.path(), user_id());
        assert!(address.socket.starts_with(temp.path()), "the test would use the real socket folder");
        let broker = Arc::new(Broker::default());
        let (announce, announced) = mpsc::channel();
        let announce = Mutex::new(announce);
        let server = Server::start(
            address.clone(),
            user_id(),
            broker.clone(),
            Arc::new(move || {
                let _ = announce.lock().unwrap().send(());
            }),
        )
        .unwrap();
        App { temp, address, broker, announced, server }
    }

    fn environment(cwd: &Path) -> Environment<'_> {
        Environment { ssh_connection: None, ssh_tty: None, cwd, home: Path::new("/nonexistent-home"), user: user_id(), timeout: Duration::from_secs(10) }
    }

    /// One line in, one line out, as any program on this user's account could send it.
    fn raw(address: &Address, line: &[u8]) -> Value {
        let mut stream = local_socket::connect(&address.socket).unwrap();
        // The app stops reading a request that is too large, so the end of it may not be taken.
        let _ = stream.write_all(line);
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer).unwrap();
        serde_json::from_str(&answer).unwrap()
    }

    fn request_line(id: &str, root: &str) -> String {
        format!("{}\n", json!({ "version": 1, "requestId": id, "type": "open-workspace", "workspaceRoot": root, "platform": std::env::consts::OS }))
    }

    fn opened(request_id: &str) -> ControlReply {
        ControlReply { request_id: request_id.into(), project: Some("/work/project".into()), session: Some("s1".into()), code: None, message: None }
    }

    /// Leaves a socket file at `path` that nobody listens on, as a crash does. Closing a listener does not make one
    /// at once in a process that starts programs on other threads, as the tests beside these do: a program that is
    /// being started holds a copy of every open socket until it runs, and the closed listener takes connections for
    /// that long. So the file is made again until a connection to it is refused; nothing can listen on it after that.
    fn abandoned_socket(path: &Path) {
        for _ in 0..100 {
            let _ = std::fs::remove_file(path);
            drop(local_socket::bind(path).unwrap());
            if local_socket::connect(path).is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionRefused) {
                return;
            }
        }
        panic!("every listener closed at {} still took a connection", path.display());
    }

    #[test]
    fn the_address_is_private_to_the_user_and_the_store_and_fits_a_socket_path() {
        let near = address(Path::new("/home/me/.agents/app"), Path::new("/tmp"), Some(501));
        assert_eq!(near.directory, Path::new("/tmp/agent-app-501"));
        let name = near.socket.file_name().unwrap().to_str().unwrap().to_string();
        assert!(name.len() == 29 && name.ends_with(".sock") && name[..24].bytes().all(|byte| byte.is_ascii_hexdigit()), "{name}");
        assert_eq!(name[..24], short_hash("/home/me/.agents/app"));
        // SHA-256 of "abc", so the CLI can check its own hash against a known value.
        assert_eq!(short_hash("abc"), "ba7816bf8f01cfea414140de");
        // Another store or another user never shares a socket.
        assert_ne!(address(Path::new("/home/me/other"), Path::new("/tmp"), Some(501)).socket, near.socket);
        assert_ne!(address(Path::new("/home/me/.agents/app"), Path::new("/tmp"), Some(502)).directory, near.directory);
        // macOS's per-user temporary folder is long; past the limit the path moves under /tmp.
        let long = Path::new("/var/folders/zz/abcdefghijklmnopqrstuvwxyz0123456789/T/a-longer-folder-name-than-fits");
        let far = address(Path::new("/home/me/.agents/app"), long, Some(501));
        assert_eq!(far.directory, Path::new("/tmp/agent-app-501"));
        assert!(far.socket.as_os_str().len() <= 103);
        let usual = Path::new("/var/folders/3x/abcdefghijklmnopqrstuvwxyz0123/T");
        assert!(address(Path::new("/home/me/.agents/app"), usual, Some(501)).directory.starts_with(usual));
        // Without a user id the folder is named after the store.
        assert_eq!(address(Path::new("/home/me/.agents/app"), Path::new("/tmp"), None).directory, Path::new("/tmp").join(format!("agent-app-{}", &name[..12])));
    }

    #[test]
    fn a_request_line_is_checked_before_the_window_hears_of_it() {
        let os = std::env::consts::OS;
        let line = |value: Value| decode(&value.to_string()).and_then(workspace);
        let good = json!({ "version": 1, "requestId": "r1", "type": "open-workspace", "workspaceRoot": "/work/project", "platform": os });
        assert_eq!(line(good.clone()), Ok(ControlRequest { request_id: "r1".into(), workspace_root: "/work/project".into() }));
        let invalid = |id: &str| Err(failure(id, ControlCode::InvalidRequest, "The desktop app request is invalid."));
        let with = |key: &str, value: Value| {
            let mut changed = good.clone();
            changed[key] = value;
            changed
        };
        assert_eq!(decode("{not json").and_then(workspace), Err(failure("invalid-request", ControlCode::InvalidRequest, "The desktop app request is not valid JSON.")));
        assert_eq!(line(json!([1])), invalid("invalid-request"));
        assert_eq!(line(with("version", json!(2))), invalid("r1"));
        assert_eq!(line(with("type", json!("open-thread"))), invalid("r1"));
        assert_eq!(line(with("requestId", json!(" "))), invalid("invalid-request"));
        assert_eq!(line(with("requestId", json!(7))), invalid("invalid-request"));
        assert_eq!(line(with("workspaceRoot", json!(""))), invalid("r1"));
        assert_eq!(line(with("workspaceRoot", json!("relative/path"))), invalid("r1"));
        assert_eq!(line(with("platform", json!("plan9"))), invalid("r1"));
        let other = if os == "linux" { "macos" } else { "linux" };
        let mismatch = format!("The command path is for {other}, but the desktop app runs on {os}. Cross-platform path mapping is not supported.");
        assert_eq!(line(with("platform", json!(other))), Err(failure("r1", ControlCode::PlatformMismatch, &mismatch)));
    }

    #[test]
    fn the_window_answer_becomes_the_line_the_cli_reads() {
        assert_eq!(opened("r1").line(), json!({ "version": 1, "requestId": "r1", "ok": true, "projectId": "/work/project", "threadId": "s1" }));
        let failed = ControlReply { request_id: "r2".into(), project: None, session: None, code: Some(ControlCode::ThreadOpenFailed), message: Some("No agent is set up.".into()) };
        assert_eq!(failed.line(), json!({ "version": 1, "requestId": "r2", "ok": false, "code": "thread-open-failed", "message": "No agent is set up." }));
        // A project without its session is no success, and a reply that names no reason still gets one.
        let half = ControlReply { request_id: "r3".into(), project: Some("/work".into()), session: None, code: None, message: Some(" ".into()) };
        assert_eq!(half.line(), failure("r3", ControlCode::InternalError, "Agent could not open the project."));
        let codes = [
            ControlCode::InvalidRequest,
            ControlCode::RendererUnavailable,
            ControlCode::EnvironmentUnavailable,
            ControlCode::PlatformMismatch,
            ControlCode::ProjectCreateFailed,
            ControlCode::ThreadOpenFailed,
            ControlCode::RequestTimeout,
            ControlCode::InternalError,
        ];
        let names = codes.map(|code| serde_json::to_value(code).unwrap());
        let expected = ["invalid-request", "renderer-unavailable", "environment-unavailable", "platform-mismatch", "project-create-failed", "thread-open-failed", "request-timeout", "internal-error"];
        assert_eq!(names.to_vec(), expected.map(Value::from).to_vec());
    }

    #[test]
    fn the_cli_resolves_its_path_as_t3_code_does() {
        let (cwd, home) = (Path::new("/work/project/sub"), Path::new("/home/me"));
        assert_eq!(resolve(".", cwd, home), Path::new("/work/project/sub"));
        assert_eq!(resolve("..", cwd, home), Path::new("/work/project"));
        assert_eq!(resolve("../other/./x/", cwd, home), Path::new("/work/project/other/x"));
        assert_eq!(resolve("/abs/../root", cwd, home), Path::new("/root"));
        assert_eq!(resolve("/../..", cwd, home), Path::new("/"));
        assert_eq!(resolve("~", cwd, home), Path::new("/home/me"));
        assert_eq!(resolve("~/code/app", cwd, home), Path::new("/home/me/code/app"));
        // Only a leading `~` alone or before a slash is the home folder.
        assert_eq!(resolve("~other", cwd, home), Path::new("/work/project/sub/~other"));
    }

    #[test]
    fn the_cli_opens_a_folder_in_the_running_app() {
        let app = app();
        let project = app.temp.path().join("project");
        std::fs::create_dir_all(project.join("sub")).unwrap();
        let mode = |path: &Path| std::fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&app.address.directory), mode(&app.address.socket)), (0o700, 0o600));

        let (address, cwd) = (app.address.clone(), project.join("sub"));
        let command = std::thread::spawn(move || open_workspace(&address, Some(".."), "request-1", &environment(&cwd)));
        app.announced.recv_timeout(Duration::from_secs(5)).expect("the window is raised and told");
        let request = app.broker.take("page-1").expect("the request waits for the window");
        assert_eq!(request, ControlRequest { request_id: "request-1".into(), workspace_root: project.to_string_lossy().into_owned() });
        assert_eq!(app.broker.take("page-1"), None, "one request at a time");
        app.broker.complete(&opened("request-1"));
        assert_eq!(command.join().unwrap(), Ok(format!("Opened {} in Agent.", project.display())));
        assert!(!app.broker.waiting());

        // The window could not open it: the command says why, with the code.
        let (address, cwd) = (app.address.clone(), project.clone());
        let command = std::thread::spawn(move || open_workspace(&address, None, "request-2", &environment(&cwd)));
        app.announced.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.broker.waiting());
        let request = app.broker.take("page-1").unwrap();
        app.broker.complete(&ControlReply {
            request_id: request.request_id,
            project: None,
            session: None,
            code: Some(ControlCode::ProjectCreateFailed),
            message: Some("The folder is not readable.".into()),
        });
        assert_eq!(command.join().unwrap(), Err(format!("Agent could not open {} (project-create-failed): The folder is not readable.", project.display())));
        drop(app.server);
    }

    #[test]
    fn requests_reach_the_window_in_arrival_order_and_a_reload_fails_the_one_it_held() {
        let broker = Broker::default();
        let ask = |id: &str| broker.request(ControlRequest { request_id: id.into(), workspace_root: format!("/{id}") });
        let (first, second) = (ask("a").unwrap(), ask("b").unwrap());
        assert_eq!(ask("a").unwrap_err(), failure("a", ControlCode::InvalidRequest, "The request id is already in use."));
        assert_eq!(broker.take("page-1").unwrap().request_id, "a");
        assert_eq!(broker.take("page-1"), None);
        // The window reloads: the request it held is failed, the next one is handed out.
        assert_eq!(broker.take("page-2").unwrap().request_id, "b");
        assert_eq!(first.try_recv(), Ok(failure("a", ControlCode::RendererUnavailable, "The Agent window reloaded before it opened the project.")));
        // An answer to a request that is gone changes nothing.
        broker.complete(&opened("a"));
        assert_eq!(second.try_recv(), Err(mpsc::TryRecvError::Empty));
        broker.close();
        assert_eq!(second.try_recv(), Ok(failure("b", ControlCode::RendererUnavailable, "Agent is shutting down.")));
        assert_eq!(ask("c").unwrap_err(), failure("c", ControlCode::RendererUnavailable, "Agent is shutting down."));
    }

    #[test]
    fn a_malformed_or_oversized_request_gets_an_answer_and_never_reaches_the_window() {
        let app = app();
        assert_eq!(raw(&app.address, b"{oops\n"), failure("invalid-request", ControlCode::InvalidRequest, "The desktop app request is not valid JSON."));
        assert_eq!(raw(&app.address, b"{\"requestId\":\"r9\"}\n"), failure("r9", ControlCode::InvalidRequest, "The desktop app request is invalid."));
        let huge = vec![b'x'; MAX_LINE_BYTES + 4096];
        assert_eq!(raw(&app.address, &huge), failure("invalid-request", ControlCode::InvalidRequest, "The desktop app request is too large."));
        assert!(!app.broker.waiting() && app.announced.try_recv().is_err());
        // The same id twice at once: the second command is told, the first keeps waiting.
        let mut first = local_socket::connect(&app.address.socket).unwrap();
        first.write_all(request_line("twice", "/work").as_bytes()).unwrap();
        app.announced.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(raw(&app.address, request_line("twice", "/work").as_bytes()), failure("twice", ControlCode::InvalidRequest, "The request id is already in use."));
        assert!(app.broker.waiting() && app.announced.try_recv().is_err());
        drop(app.server);
    }

    #[test]
    fn a_command_that_goes_away_is_forgotten_and_a_window_that_never_answers_times_out() {
        let app = app();
        let mut stream = local_socket::connect(&app.address.socket).unwrap();
        stream.write_all(request_line("gone", "/work").as_bytes()).unwrap();
        app.announced.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(app.broker.waiting());
        drop(stream);
        let started = Instant::now();
        while app.broker.waiting() {
            assert!(started.elapsed() < Duration::from_secs(5), "the request stayed queued");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(app.broker.take("page-1"), None);

        // The window took the request and never answered: the command hears it at the limit, and a late answer is dropped.
        let (mut ours, _theirs) = Stream::pair().unwrap();
        let answered = app.broker.request(ControlRequest { request_id: "slow".into(), workspace_root: "/work".into() }).unwrap();
        assert_eq!(app.broker.take("page-1").unwrap().request_id, "slow");
        let answer = await_answer(&mut ours, &app.broker, "slow", &answered, Duration::from_millis(300));
        assert_eq!(answer, Some(failure("slow", ControlCode::RequestTimeout, "The desktop app did not finish opening the project in time.")));
        app.broker.complete(&opened("slow"));
        assert_eq!(app.broker.take("page-1"), None);
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(15));
        drop(app.server);
    }

    #[test]
    fn the_cli_refuses_over_ssh_a_folder_that_is_not_private_and_a_path_that_is_no_folder() {
        let app = app();
        let cwd = app.temp.path().to_path_buf();
        std::fs::write(cwd.join("file.txt"), "x").unwrap();
        let open = |environment: &Environment, path: Option<&str>| open_workspace(&app.address, path, "r", environment);
        assert_eq!(open(&Environment { ssh_connection: Some("10.0.0.1 22 10.0.0.2 22"), ..environment(&cwd) }, None), Err(OVER_SSH.into()));
        assert_eq!(open(&Environment { ssh_tty: Some("/dev/ttys001"), ..environment(&cwd) }, None), Err(OVER_SSH.into()));
        assert_eq!(open(&environment(&cwd), Some("file.txt")), Err(format!("{} is not a directory, so nothing was opened.", cwd.join("file.txt").display())));
        assert_eq!(open(&environment(&cwd), Some("missing")), Err(format!("{} is not a directory, so nothing was opened.", cwd.join("missing").display())));
        // Another user could enter the folder: the command does not connect at all.
        for mode in [0o750, 0o705, 0o701, 0o770] {
            std::fs::set_permissions(&app.address.directory, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(open(&environment(&cwd), None), Err(NOT_PRIVATE.into()), "{mode:o}");
        }
        std::fs::set_permissions(&app.address.directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        // A folder owned by someone else, and a command that cannot tell who it runs as.
        assert_eq!(open(&Environment { user: user_id().map(|user| user + 1), ..environment(&cwd) }, None), Err(NOT_PRIVATE.into()));
        assert_eq!(open(&Environment { user: None, ..environment(&cwd) }, None), Err(NOT_PRIVATE.into()));
        assert!(!app.broker.waiting() && app.announced.try_recv().is_err(), "none of these reached the app");
        drop(app.server);
    }

    #[test]
    fn the_cli_says_so_when_no_app_listens_or_the_app_never_answers() {
        let temp = scratch();
        let nobody = address(&temp.path().join("store"), temp.path(), user_id());
        let cwd = temp.path().to_path_buf();
        assert_eq!(open_workspace(&nobody, None, "r", &environment(&cwd)), Err(UNREACHABLE.into()));
        // A socket file nobody listens on, as a crash leaves it.
        prepare_directory(&nobody.directory, user_id()).unwrap();
        abandoned_socket(&nobody.socket);
        assert_eq!(open_workspace(&nobody, None, "r", &environment(&cwd)), Err(UNREACHABLE.into()));

        // The window never takes the request: the command gives up at its own limit and says what may still happen.
        let app = app();
        let started = Instant::now();
        let impatient = Environment { timeout: Duration::from_millis(600), ..environment(&cwd) };
        assert_eq!(open_workspace(&app.address, None, "slow", &impatient), Err(NO_RESPONSE.into()));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(client::RESPONSE_TIMEOUT, Duration::from_secs(17));
        drop(app.server);
    }

    #[test]
    fn the_cli_rejects_an_answer_that_is_not_the_apps() {
        let temp = scratch();
        let address = address(&temp.path().join("store"), temp.path(), user_id());
        prepare_directory(&address.directory, user_id()).unwrap();
        let listener = local_socket::bind(&address.socket).unwrap();
        let cwd = temp.path().to_path_buf();
        let answers: [(&[u8], &str); 6] = [
            (b"{nope\n", "The desktop app response is not valid JSON."),
            (b"{\"version\":1,\"requestId\":\"r\",\"ok\":true}\n", "The desktop app response is invalid."),
            (b"{\"version\":2,\"requestId\":\"r\",\"ok\":true,\"projectId\":\"p\",\"threadId\":\"t\"}\n", "The desktop app response is invalid."),
            (b"{\"version\":1,\"requestId\":\"other\",\"ok\":true,\"projectId\":\"p\",\"threadId\":\"t\"}\n", "The desktop app response did not match this request."),
            (b"", "The desktop app closed the connection."),
            (&[b'x'; MAX_LINE_BYTES + 1], "The desktop app response is too large."),
        ];
        for (answer, expected) in answers {
            let (result, request) = std::thread::scope(|scope| {
                let server = scope.spawn(|| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut request = String::new();
                    BufReader::new(stream.try_clone().unwrap()).read_line(&mut request).unwrap();
                    let _ = stream.write_all(answer);
                    request
                });
                let result = open_workspace(&address, None, "r", &environment(&cwd));
                (result, server.join().unwrap())
            });
            assert_eq!(result, Err(expected.to_string()));
            // What the command sent is the contract's request line.
            let sent = json!({ "version": 1, "requestId": "r", "type": "open-workspace", "workspaceRoot": cwd.to_string_lossy(), "platform": std::env::consts::OS });
            assert_eq!(serde_json::from_str::<Value>(&request).unwrap(), sent);
        }
    }

    #[test]
    fn the_app_takes_its_address_again_after_a_cleaner_removed_it_and_never_steals_one() {
        let App { temp, address, broker, announced, server: first } = app();
        std::fs::remove_file(&address.socket).unwrap();
        // The command waits out the moment the app needs.
        let (target, cwd) = (address.clone(), temp.path().to_path_buf());
        let command = std::thread::spawn(move || open_workspace(&target, None, "back", &environment(&cwd)));
        announced.recv_timeout(Duration::from_secs(5)).expect("the app listens at its address again");
        let request = broker.take("page-1").unwrap();
        broker.complete(&opened(&request.request_id));
        assert_eq!(command.join().unwrap(), Ok(format!("Opened {} in Agent.", temp.path().display())));

        // A second app on the same store takes the address over; the first leaves that socket alone when it stops.
        let second = Server::start(address.clone(), user_id(), Arc::new(Broker::default()), Arc::new(|| {})).unwrap();
        let taken = inode(&address.socket);
        assert!(taken.is_some());
        drop(first);
        assert_eq!(inode(&address.socket), taken, "the first app removed a socket that was not its own");
        drop(second);
        assert!(!address.socket.exists(), "shutdown returned before the socket was removed");
    }

    #[test]
    fn a_directory_that_is_a_link_a_file_or_another_users_is_refused() {
        let temp = scratch();
        let real = temp.path().join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let start = |directory: PathBuf, user: Option<u32>| Server::start(Address { socket: directory.join("a.sock"), directory }, user, Arc::new(Broker::default()), Arc::new(|| {}));
        let refused = start(link.clone(), user_id()).err().expect("a linked folder is refused");
        assert_eq!(refused, format!("Could not start the desktop app control socket at {}: {} is not a directory.", link.join("a.sock").display(), link.display()));
        let file = temp.path().join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(start(file.clone(), user_id()).err().expect("a file is refused").ends_with("is not a directory."));
        let other = start(real.clone(), user_id().map(|user| user + 1)).err().expect("another user's folder is refused");
        assert!(other.ends_with(&format!("{} is owned by another user.", real.display())), "{other}");
        assert!(!real.join("a.sock").exists() && std::fs::read(&file).unwrap() == b"x", "nothing was made or replaced");
        // A folder left open to others is closed before the socket goes in.
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o777)).unwrap();
        let server = start(real.clone(), user_id()).unwrap();
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o700);
        drop(server);
    }
}
