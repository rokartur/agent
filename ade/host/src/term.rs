//! Terminals on a PTY in Rust, drawn by the window, and by xterm.js on the phone page (#495). Output goes to the window as raw bytes, at most
//! one Channel message per frame.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::shell::Channel;
use crate::shell::{AppHandle, State, Window};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

mod browser;

/// The exit code of a launch that only opens a page for a program in a thread; None for any other launch.
pub fn page_command(args: &[String]) -> Option<i32> {
    browser::command(args)
}

/// What the commands of `meta`'s agent get so the pages they open come to its thread. `env` is what the agent starts with.
pub(crate) fn agent_environment(app: &AppHandle, root: &std::path::Path, meta: &ade_core::store::SessionMeta, env: &[(String, String)]) -> Vec<(String, String)> {
    let Some((proof, executable)) = crate::browser::automation::pages::proof(app, meta).zip(std::env::current_exe().ok()) else { return Vec::new() };
    let var = |name: &str| env.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value.into()).or_else(|| std::env::var_os(name));
    let mut added: Vec<_> = browser::environment(root, &executable, var, false).into_iter().filter_map(|(name, value)| Some((name, value.into_string().ok()?))).collect();
    added.push((browser::SOCKET_ENV.into(), root.join("ade.sock").to_string_lossy().into_owned()));
    added.push((browser::SESSION_ENV.into(), proof));
    added
}

type AgentView = std::sync::Weak<ade_core::terminal::Terminal>;
#[derive(Default)]
pub struct Terminals(Mutex<HashMap<(String, u32), Pty>>, Mutex<HashMap<(String, u32), AgentView>>);

impl Terminals {
    fn agent(&self, window: &Window, id: u32) -> Option<std::sync::Arc<ade_core::terminal::Terminal>> {
        self.1.lock().unwrap().get(&(window.label().to_string(), id)).and_then(AgentView::upgrade)
    }

    /// The programs of the terminals that `close_in` ends.
    #[cfg(windows)]
    pub fn pids_in(&self, folder: &std::path::Path) -> Vec<u32> {
        self.0.lock().unwrap().values().filter(|pty| pty.opened_in(folder)).filter_map(|pty| pty.pid).collect()
    }

    /// Ends the terminals opened in `folder` or below it.
    #[cfg(windows)]
    pub fn close_in(&self, folder: &std::path::Path) {
        self.0.lock().unwrap().retain(|_, pty| !pty.opened_in(folder));
    }
}

/// An open terminal's PTY master, which hangs up its program when dropped, and its input end.
struct Pty {
    #[cfg(unix)]
    shell: Option<u32>,
    #[cfg(unix)]
    pending_input: bool,
    #[cfg(unix)]
    input_generation: u64,
    #[cfg(windows)]
    cwd: Option<String>,
    #[cfg(windows)]
    pid: Option<u32>,
    token: String,
    activity: Channel<bool>,
    browser: Channel<String>,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    #[cfg(unix)]
    _stop: std::os::unix::net::UnixStream,
}

#[cfg(windows)]
impl Pty {
    fn opened_in(&self, folder: &std::path::Path) -> bool {
        self.cwd.as_deref().is_some_and(|cwd| ade_core::workspace::inside(cwd, folder))
    }
}

/// The CLI writes short status lines to the same local socket as terminal hooks. Only
/// a shell with the token issued for this exact PTY may change its activity indicator.
pub fn listen(app: &AppHandle, root: &std::path::Path) {
    let statuses = ade_core::terminal::watch_statuses();
    let handle = app.clone();
    crate::shell::task::spawn(async move {
        while statuses.recv().await.is_ok() {
            let _ = handle.emit("session-progress", "");
        }
    });
    let status = app.clone();
    let links = app.clone();
    let peers = app.clone();
    ade_core::terminal::listen_with_peers(
        root.join("ade.sock"),
        move |terminal, token, working| {
            if let Some(channel) = channel(&status, terminal, token, |pty| pty.activity.clone()) {
                let _ = channel.send(working);
            }
        },
        move |terminal, token, url| match terminal {
            browser::SESSION => crate::browser::automation::pages::open(&links, token, url),
            _ => channel(&links, terminal, token, |pty| pty.browser.clone()).is_some_and(|channel| channel.send(url.to_string()).is_ok()),
        },
        move |message| crate::ipc::peers::deliver(&peers, message),
    );
    if let Some(home) = root.parent()
        && let Err(error) = app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().publish_peers(&home.join("peers"), root.join("ade.sock"))
    {
        eprintln!("ade: {}", ade_core::log::redact(&error));
    }
}

// Never send a URL or activity update to a replacement PTY that reused the same window and id.
fn channel<T>(app: &AppHandle, terminal: &str, token: &str, select: impl FnOnce(&Pty) -> T) -> Option<T> {
    let (window, id) = terminal.rsplit_once(':')?;
    let terminals = app.state::<Terminals>();
    terminals.0.lock().unwrap().get(&(window.to_owned(), id.parse().ok()?)).filter(|pty| pty.token == token).map(select)
}

/// A send per read is 10,000 messages a second at 10 MB/s, more than the Channel carries, so reads inside one frame
/// go out together.
const FRAME: Duration = Duration::from_millis(5);

/// What a terminal's reader hands its sender: output, or how the program ended.
enum Chunk {
    Output(Vec<u8>),
    Ended(String),
}

/// Only an interactive terminal honors the override. Scripts keep their original program and arguments.
fn login_shell(configured: Option<&str>) -> CommandBuilder {
    let mut builder = CommandBuilder::new_default_prog();
    if let Some(shell) = configured.map(str::trim).filter(|s| !s.is_empty()).and_then(resolve_shell) {
        #[cfg(unix)]
        builder.env("SHELL", shell);
        #[cfg(windows)]
        {
            // ComSpec is also used by programs to launch cmd.exe. Leave it intact for child processes.
            builder = CommandBuilder::new(shell);
        }
    }
    let features = builder.get_env("fish_features").and_then(std::ffi::OsStr::to_str).unwrap_or_default();
    if !features.split(',').any(|flag| matches!(flag.trim(), "query-term" | "no-query-term")) {
        let flags = if features.is_empty() { "no-query-term".to_string() } else { format!("{features},no-query-term") };
        builder.env("fish_features", flags);
    }
    builder
}

fn resolve_shell(shell: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(shell);
    let executable = |candidate: std::path::PathBuf| {
        let metadata = candidate.metadata().ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        metadata.is_file().then_some(candidate)
    };
    if path.is_absolute() {
        return executable(path.to_owned());
    }
    // Never resolve an override relative to the repository being opened.
    if path.file_name()? != path.as_os_str() {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|dir| dir.is_absolute()).find_map(|dir| {
        let candidate = dir.join(path);
        #[cfg(windows)]
        if candidate.extension().is_none() {
            return executable(candidate.with_extension("exe"));
        }
        executable(candidate)
    })
}

/// The tab whose output a terminal keeps on disk.
#[derive(serde::Deserialize)]
pub struct History {
    tab: String,
    /// Whether the first message of the output is what the tab kept, empty for a new one.
    restore: bool,
    /// Told when what the tab kept cannot be read.
    #[serde(skip)]
    lost: Option<Channel<()>>,
}

impl History {
    pub fn new(tab: String, restore: bool, lost: Channel<()>) -> Self {
        Self { tab, restore, lost: Some(lost) }
    }
}

const HISTORY_DIR: &str = "terminal-tabs";

fn history_dir(window: &Window) -> std::path::PathBuf {
    window.state::<Mutex<ade_core::store::Store>>().lock().unwrap().root.join(HISTORY_DIR)
}

/// Whether terminal tab `tab` left output on disk, so it can come back after a restart.
pub fn kept_output(root: &std::path::Path, tab: &str) -> bool {
    plain_name(tab) && root.join(HISTORY_DIR).join(format!("{tab}.log")).is_file()
}

/// A tab names a file, so its id may only be a plain file name.
fn plain_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && !id.starts_with('.') && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Deletes what every terminal tab but `tabs` kept on disk.
#[tauri::command]
pub async fn term_forget(window: Window, tabs: Vec<String>) -> Result<(), String> {
    ade_core::terminal::forget_scrollback(&history_dir(&window), &tabs).map_err(|error| error.to_string())
}

/// The colors and font of the user's Ghostty, null without a config of it.
#[tauri::command]
pub async fn ghostty_look() -> Option<ade_core::ghostty::GhosttyLook> {
    ade_core::ghostty::load()
}

/// Starts `command` in a PTY as terminal `id`, in `cwd` when given; its output goes to `output`, and to disk with
/// `history`. An empty command is the user's login shell. When the program ends, after its last output, `exited` gets
/// how: "Exited with code 0.".
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn term_open(
    window: Window,
    terminals: State<Terminals>,
    id: u32,
    command: Vec<String>,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    output: Channel<Vec<u8>>,
    exited: Channel<String>,
    activity: Channel<bool>,
    browser: Channel<String>,
    agent_session: Option<String>,
    history: Option<History>,
) -> Result<(), String> {
    let restore = history.as_ref().is_some_and(|history| history.restore);
    // A tab whose id cannot name a file keeps its output in memory only.
    let history = history.filter(|history| plain_name(&history.tab));
    let key = (window.label().to_owned(), id);
    if let Some(session) = agent_session {
        if !command.is_empty() || terminals.0.lock().unwrap().contains_key(&key) {
            return Err("Choose an unused agent terminal view.".into());
        }
        let term = crate::ipc::tui::attach(window.app_handle(), &session)?;
        term.resize(cols, rows, 0, 0);
        terminals.1.lock().unwrap().insert(key.clone(), std::sync::Arc::downgrade(&term));
        std::thread::spawn(move || {
            let mut offset = 0;
            let mut prior = false;
            loop {
                if !window.state::<Terminals>().agent(&window, id).is_some_and(|active| std::sync::Arc::ptr_eq(&active, &term)) {
                    break;
                }
                let status = term.exit_status();
                let bytes = term.window_bytes(&mut offset);
                if !bytes.is_empty() && output.send(bytes).is_err() {
                    break;
                }
                if let Some(status) = status {
                    let _ = exited.send(how_it_ended(Ok(status)));
                    break;
                }
                let busy = term.activity() == ade_core::terminal::Activity::Working;
                if busy != prior {
                    prior = busy;
                    let _ = activity.send(busy);
                }
                term.wait_for_output(offset, Duration::from_millis(500));
                std::thread::sleep(FRAME);
            }
            window.state::<Terminals>().1.lock().unwrap().retain(|k, v| k != &key || !v.ptr_eq(&std::sync::Arc::downgrade(&term)));
        });
        return Ok(());
    }
    if terminals.1.lock().unwrap().contains_key(&key) {
        return Err("This view belongs to an agent.".into());
    }
    let pair = native_pty_system().openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|error| error.to_string())?;
    let mut builder = match command.split_first() {
        Some((program, args)) => {
            let start = ade_core::agents::how_to_start(program, &[]);
            let mut builder = CommandBuilder::new(start.program);
            builder.args(start.args);
            builder.args(args);
            for (name, value) in start.env {
                builder.env(name, value);
            }
            builder
        }
        None => login_shell(std::env::var("T3CODE_TERMINAL_SHELL").ok().as_deref()),
    };
    if let Some(cwd) = &cwd {
        builder.cwd(cwd);
    }
    use ring::rand::SecureRandom as _;
    let mut random = [0u8; 32];
    ring::rand::SystemRandom::new().fill(&mut random).map_err(|_| "Cannot initialize terminal activity.".to_string())?;
    let token = random.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let socket = window.state::<Mutex<ade_core::store::Store>>().lock().unwrap().root.join("ade.sock");
    if let (Some(root), Ok(executable)) = (socket.parent(), std::env::current_exe()) {
        let added = browser::environment(root, &executable, |name| builder.get_env(name).map(Into::into), command.is_empty());
        for (name, value) in added {
            builder.env(name, value);
        }
    }
    for key in ade_core::agents::onepassword::private_environment() {
        builder.env_remove(key);
    }
    builder.env("AGENT_SOCKET", socket);
    builder.env("AGENT_TERMINAL_ID", format!("{}:{id}", window.label()));
    builder.env("AGENT_ACTIVITY_TOKEN", &token);
    builder.env("TERM", "xterm-256color");
    #[cfg(unix)]
    let (mut reader, writer, stop) = ade_core::terminal::pty_io(&*pair.master).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    let writer = Box::new(writer);
    #[cfg(windows)]
    let mut reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let writer = pair.master.take_writer().map_err(|error| error.to_string())?;
    let mut child = ade_core::terminal::spawn_pty(&pair, builder)?;
    drop(pair.slave);
    let pty = Pty {
        #[cfg(unix)]
        shell: if command.is_empty() { child.process_id() } else { None },
        #[cfg(unix)]
        pending_input: false,
        #[cfg(unix)]
        input_generation: 0,
        #[cfg(windows)]
        cwd,
        #[cfg(windows)]
        pid: child.process_id(),
        token,
        activity,
        browser,
        master: pair.master,
        writer,
        #[cfg(unix)]
        _stop: stop,
    };
    terminals.0.lock().unwrap().insert((window.label().to_owned(), id), pty);
    let (reads, batches) = mpsc::channel::<Chunk>();
    // ConPTY keeps the output open until the pseudoconsole closes, so on Windows the read never ends at the exit.
    #[cfg(windows)]
    {
        let reads = reads.clone();
        std::thread::spawn(move || reads.send(Chunk::Ended(how_it_ended(child.wait()))));
    }
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 || reads.send(Chunk::Output(buffer[..read].to_vec())).is_err() {
                break;
            }
        }
        drop(reader);
        #[cfg(unix)]
        let _ = reads.send(Chunk::Ended(how_it_ended(child.wait())));
    });
    let dir = history_dir(&window);
    std::thread::spawn(move || {
        let lost = history.as_ref().and_then(|history| history.lost.clone());
        let mut kept = history.map(|history| ade_core::terminal::Scrollback::open(&dir, &history.tab));
        if restore {
            if let Some(lost) = lost.filter(|_| kept.as_ref().is_some_and(|kept| kept.unreadable())) {
                let _ = lost.send(());
            }
            let _ = output.send(kept.as_mut().map(|kept| kept.restore()).unwrap_or_default());
        }
        let mut last = Instant::now() - FRAME;
        while let Ok(first) = batches.recv() {
            let (mut batch, mut ended) = match first {
                Chunk::Output(bytes) => (bytes, None),
                Chunk::Ended(how) => (Vec::new(), Some(how)),
            };
            let due = last + FRAME;
            while ended.is_none()
                && let Some(wait) = due.checked_duration_since(Instant::now())
                && let Ok(more) = batches.recv_timeout(wait)
            {
                match more {
                    Chunk::Output(bytes) => batch.extend(bytes),
                    Chunk::Ended(how) => ended = Some(how),
                }
            }
            last = Instant::now();
            if ended.is_some() {
                batch.extend(ade_core::terminal::RESET.as_bytes());
            }
            if let Some(kept) = &mut kept {
                kept.append(&batch);
            }
            if output.send(batch).is_err() {
                return;
            }
            if let Some(how) = ended {
                let _ = exited.send(how);
                return;
            }
        }
    });
    Ok(())
}

fn how_it_ended(status: std::io::Result<portable_pty::ExitStatus>) -> String {
    match status {
        Ok(status) => match status.signal() {
            Some(signal) => format!("Ended by {signal}."),
            None => format!("Exited with code {}.", status.exit_code()),
        },
        Err(error) => error.to_string(),
    }
}

#[tauri::command]
pub fn term_write(window: Window, terminals: State<Terminals>, id: u32, data: String) -> Result<(), String> {
    if let Some(term) = terminals.agent(&window, id) {
        term.write(data.as_bytes());
        return Ok(());
    }
    let mut open = terminals.0.lock().unwrap();
    let pty = open.get_mut(&(window.label().to_owned(), id)).ok_or_else(|| format!("No terminal {id}."))?;
    #[cfg(unix)]
    if !data.is_empty() {
        pty.input_generation = pty.input_generation.wrapping_add(1);
        pty.pending_input = !data.ends_with(['\n', '\r']);
    }
    pty.writer.write_all(data.as_bytes()).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn term_resize(window: Window, terminals: State<Terminals>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    if let Some(term) = terminals.agent(&window, id) {
        term.resize(cols, rows, 0, 0);
        return Ok(());
    }
    let open = terminals.0.lock().unwrap();
    let pty = open.get(&(window.label().to_owned(), id)).ok_or_else(|| format!("No terminal {id}."))?;
    pty.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|error| error.to_string())
}

/// A foreground shell alone is insufficient: a background job still needs its terminal.
#[cfg(unix)]
fn idle_shell(snapshot: &str, pid: u32) -> bool {
    let mut idle = false;
    for line in snapshot.lines() {
        let mut fields = line.split_whitespace();
        let process = fields.next().and_then(|v| v.parse::<u32>().ok());
        let parent = fields.next().and_then(|v| v.parse::<u32>().ok());
        if parent == Some(pid) || parent.is_none() || process.is_none() {
            return false;
        }
        if process == Some(pid) {
            let state = fields.next().unwrap_or_default();
            let name = fields.next().unwrap_or_default().rsplit('/').next().unwrap_or_default().trim_start_matches('-');
            idle = state.starts_with(['S', 'I']) && matches!(name, "zsh" | "fish" | "bash" | "sh" | "dash" | "ksh");
        }
    }
    idle
}

/// Check and close in one operation. Unknown process state keeps the terminal open.
#[tauri::command]
pub async fn term_settle(window: Window, terminals: State<'_, Terminals>, ids: Vec<u32>) -> Result<Vec<u32>, String> {
    #[cfg(not(unix))]
    {
        let _ = (window, terminals, ids);
        Ok(Vec::new())
    }
    #[cfg(unix)]
    {
        let label = window.label().to_string();
        let candidates: Vec<_> = {
            let open = terminals.0.lock().unwrap();
            ids.into_iter()
                .filter_map(|id| {
                    let key = (label.clone(), id);
                    let pty = open.get(&key)?;
                    let pid = pty.shell?;
                    (!pty.pending_input).then(|| (key, pid, pty.token.clone(), pty.input_generation))
                })
                .collect()
        };
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let Ok(Some(snapshot)) = crate::shell::task::spawn_blocking(|| {
            let output = std::process::Command::new("/bin/ps").args(["-A", "-o", "pid=", "-o", "ppid=", "-o", "stat=", "-o", "comm="]).env("LC_ALL", "C").output().ok()?;
            output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
        })
        .await
        else {
            return Ok(Vec::new());
        };
        let mut closed = Vec::new();
        for (key, pid, token, generation) in candidates {
            if !idle_shell(&snapshot, pid) {
                continue;
            }
            let mut open = terminals.0.lock().unwrap();
            if open.get(&key).is_some_and(|pty| pty.token == token && pty.input_generation == generation && !pty.pending_input && pty.master.process_group_leader() == Some(pid as i32)) {
                open.remove(&key);
                closed.push(key.1);
            }
        }
        Ok(closed)
    }
}

/// Dropping the PTY master hangs up its program.
#[tauri::command]
pub fn term_close(window: Window, terminals: State<Terminals>, id: u32) {
    terminals.1.lock().unwrap().remove(&(window.label().to_owned(), id));
    terminals.0.lock().unwrap().remove(&(window.label().to_owned(), id));
}
