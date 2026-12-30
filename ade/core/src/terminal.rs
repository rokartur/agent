//! A terminal: a process on a PTY, its `libghostty-vt` state, and its scrollback on disk (mechanics 11 to 13).
//! A terminal belongs to its worktree, not to a pane: it keeps its process while no pane shows it. Shells, the
//! `terminal` adapter and ACP `terminal/*` requests all start one here.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use libghostty_vt::Terminal as Vt;
use libghostty_vt::effect::{self, ClipboardWrite, Replied};
use libghostty_vt::fmt::{Format, Formatter};
use portable_pty::{Child, ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtyPair, PtySize, native_pty_system};
use serde_json::{Value, json};

use crate::agents::rpc::Rpc;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::prepare_pty;

/// Starts a command on the slave of an open PTY. The caller drops the slave after startup.
pub fn spawn_pty(pair: &PtyPair, builder: CommandBuilder) -> Result<Box<dyn Child + Send + Sync>, String> {
    // Both macOS apps register their early entry point. Standalone library users and
    // test harnesses without that entry point cannot re-exec themselves as an app.
    #[cfg(target_os = "macos")]
    if macos::registered() {
        return macos::spawn(pair, builder).map(|child| Box::new(child) as _).map_err(|error| error.to_string());
    }
    pair.slave.spawn_command(builder).map_err(|error| error.to_string())
}

/// Unix PTY descriptors with a cancellable read. Dropping `stop` wakes a reader blocked on an idle process, so
/// closing the tab can release the last master descriptor and let the kernel hang up the controlling terminal.
#[cfg(unix)]
pub struct PtyReader {
    output: File,
    cancelled: std::os::unix::net::UnixStream,
}

#[cfg(unix)]
impl Read for PtyReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::os::fd::AsRawFd;

        if buf.is_empty() {
            return Ok(0);
        }
        let watch = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut fds = [watch(self.output.as_raw_fd()), watch(self.cancelled.as_raw_fd())];
        loop {
            // SAFETY: poll borrows both live descriptors and writes only the two pollfd entries in this array.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if fds[1].revents != 0 {
                return Ok(0);
            }
            if fds[0].revents != 0 {
                return self.output.read(buf);
            }
        }
    }
}

/// A plain file writer closes without sending input. portable-pty's Unix master writer submits an unfinished
/// command by writing a newline and EOF on drop, even when the user explicitly chose to close the terminal.
#[cfg(unix)]
pub fn pty_io(master: &dyn MasterPty) -> std::io::Result<(PtyReader, File, std::os::unix::net::UnixStream)> {
    use std::os::fd::BorrowedFd;

    let fd = master.as_raw_fd().ok_or_else(|| std::io::Error::other("The terminal has no file descriptor."))?;
    // SAFETY: the master owns this descriptor throughout the duplication. Both files own independent duplicates.
    let output = File::from(unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?);
    let input = output.try_clone()?;
    let (stop, cancelled) = std::os::unix::net::UnixStream::pair()?;
    Ok((PtyReader { output, cancelled }, input, stop))
}

pub const SCROLLBACK_LINES: usize = 5_000;
/// Scrollback on disk: two files of half this size, the older dropped when the newer fills.
pub const SCROLLBACK_BYTES: u64 = 8 * 1024 * 1024;
/// A kept terminal not shown this long drops its parsed scrollback and keeps only the bytes on disk: 16 full terminals
/// held 112 MB (plans/ade.md, Risks 8).
pub const HIDDEN_LIMIT: Duration = Duration::from_secs(600);
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Every running terminal. The reader threads of ACP agents start terminals too, so this is a static, not app state.
static TERMINALS: Mutex<Vec<Arc<Terminal>>> = Mutex::new(Vec::new());
/// Who to tell when a terminal of their worktree starts, goes or changes its activity: panels and sessions, each with
/// its worktree. Per worktree, so nothing wakes for another worktree's terminal, which in tests runs on another
/// test's thread.
static LISTENERS: Mutex<Vec<(String, async_channel::Sender<()>)>> = Mutex::new(Vec::new());
/// `<root>/terminals`, where scrollback lives, and `<root>/ade.sock`, where agent hooks report.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

type CommandExit = Arc<dyn Fn(&Terminal, u32) + Send + Sync>;

enum CommandWake {
    Pending(std::sync::Weak<Rpc>, String),
    Watching(CommandExit),
}

pub struct Terminal {
    pub id: String,
    pub cwd: String,
    /// What the tab shows until the program sets a title: `shell-1`, `agent`, a script's name.
    pub name: String,
    token: String,
    screen: Mutex<Screen>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg(windows)]
    pid: Option<u32>,
    exit: Mutex<Option<ExitStatus>>,
    command_wake: Mutex<Option<CommandWake>>,
    /// Signals the exit and every chunk of output.
    exited: Condvar,
    activity: Mutex<Tracker>,
    scrollback: Mutex<Option<Scrollback>>,
    /// Bytes the terminal state has taken in, so a key can wait for its echo.
    ingested: AtomicU64,
    /// Only a window-owned TUI exports raw PTY output. A remounted xterm replays a bounded tail.
    window_tail: Option<Mutex<(u64, std::collections::VecDeque<u8>)>>,
    /// ACP's `outputByteLimit`: `terminal/output` keeps the end of the output within it.
    output_limit: AtomicUsize,
    changed: (async_channel::Sender<()>, async_channel::Receiver<()>),
    shown: Mutex<Instant>,
}

/// The terminal state behind the terminal's lock.
pub struct Screen {
    pub vt: Vt<'static>,
    /// Counts replacements of `vt`, so a view drops what it holds of the old one: search, selection gesture, colors.
    pub generation: u64,
    parsed: Parsed,
    /// Columns, rows and cell size in pixels from the last resize, for a replacement `vt`.
    size: (u16, u16, u32, u32),
}

enum Parsed {
    All,
    /// `vt` is a stand-in with at most a page of scrollback that still answers the program; the output is on disk.
    Dropped,
    /// A thread parses the disk; output since its read collects here.
    Restoring(Vec<u8>),
}

// SAFETY: libghostty-vt keeps no thread-local state, and every access to `vt` goes through `Terminal::screen`'s mutex.
// The effect handler it owns is `Effects`, which is `Send`.
unsafe impl Send for Screen {}

/// What the terminal's programs ask of the terminal while it parses their output.
struct Effects {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// OSC 52: text a program copied, for the window to put on the clipboard.
    clipboard: Option<String>,
    /// The OSC title changed and says the program works (a spinner first) or not.
    title_working: Option<bool>,
}

impl effect::OnPtyWrite for Effects {
    fn on_pty_write(&mut self, _: &Vt<'_>, data: &[u8]) {
        let _ = self.writer.lock().unwrap().write_all(data);
    }
}

impl effect::OnTitleChanged for Effects {
    fn on_title_changed(&mut self, vt: &Vt<'_>) {
        self.title_working = vt.title().ok().map(|title| spinner_first(&String::from_utf8_lossy(title)));
    }
}

impl effect::OnClipboardWrite for Effects {
    fn on_clipboard_write<'t>(&mut self, _: &'t Vt<'_>, write: ClipboardWrite<'t>) -> Replied {
        if let Some(content) = write.contents().find(|content| content.mime.starts_with(b"text/plain")) {
            self.clipboard = Some(String::from_utf8_lossy(content.data).into_owned());
        }
        write.reply(Ok(())).finish()
    }
}

/// vim and other full-screen programs ask who the terminal is before they draw.
impl effect::OnDeviceAttributes for Effects {
    fn on_device_attributes(&mut self, _: &Vt<'_>) -> Option<effect::DeviceAttributes> {
        use effect::{ConformanceLevel, DeviceAttributeFeature as Feature, DeviceType, PrimaryDeviceAttributes, SecondaryDeviceAttributes};
        Some(effect::DeviceAttributes {
            primary: PrimaryDeviceAttributes::new(ConformanceLevel::VT220, &[Feature::COLUMNS_132, Feature::SELECTIVE_ERASE, Feature::ANSI_COLOR]),
            secondary: SecondaryDeviceAttributes { device_type: DeviceType::VT220, firmware_version: 1, rom_cartridge: 0 },
            tertiary: Default::default(),
        })
    }
}

impl effect::OnXtversion for Effects {
    fn on_xtversion<'t>(&mut self, _: &'t Vt<'_>) -> Option<&'t [u8]> {
        Some(b"ade")
    }
}

/// Whether the program in the terminal works, from hooks first and the OSC title when no hook ever reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Working,
    /// Went from working to idle and nobody has looked since: the tab's "done, unread" mark.
    Done,
}

#[derive(Default)]
struct Tracker {
    working: bool,
    unread: bool,
    hooked: bool,
}

/// A change of the working state: from, to.
pub type Transition = (bool, bool);

pub fn init(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
    listen(root.join("ade.sock"), |_, _, _| {});
}

/// Starts `command`, or the user's login shell for `None`, on a PTY in `cwd`. With `keep`, its output is kept on disk,
/// and what a terminal of the same worktree and name kept there is replayed first. A terminal of the same worktree and
/// name that still runs is returned instead of a second process; one that has exited is replaced.
pub fn spawn(cwd: &str, name: &str, command: Option<&[String]>, env: &[(String, String)], keep: bool) -> Result<Arc<Terminal>, String> {
    let id = format!("{:016x}-{name}", fnv(cwd));
    if let Some(open) = find(&id) {
        if open.exit_status().is_none() {
            return Ok(open);
        }
        open.remove(false);
    }
    let token = format!("{:016x}", fnv(&format!("{id}{:?}{}", std::time::SystemTime::now(), std::process::id())));
    let pair = native_pty_system().openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }).map_err(|error| format!("Cannot open a terminal: {error}"))?;
    let mut builder = match command {
        Some(argv) => CommandBuilder::from_argv(argv.iter().map(Into::into).collect()),
        None => CommandBuilder::new_default_prog(),
    };
    for key in crate::agents::onepassword::private_environment() {
        builder.env_remove(key);
    }
    builder.cwd(cwd);
    builder.env("TERM", "xterm-256color");
    builder.env("COLORTERM", "truecolor");
    builder.env("AGENT_TERMINAL_ID", &id);
    builder.env("AGENT_ACTIVITY_TOKEN", &token);
    if let Some(root) = ROOT.get() {
        builder.env("AGENT_SOCKET", root.join("ade.sock"));
    }
    for (key, value) in env {
        builder.env(key, value);
    }
    let reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
    let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(pair.master.take_writer().map_err(|error| error.to_string())?));

    let mut vt = new_vt(80, 24, SCROLLBACK_LINES)?;
    let scrollback = ROOT.get().filter(|_| keep).map(|root| Scrollback::open(&root.join("terminals"), &id));
    if let Some(scrollback) = &scrollback {
        let replay = scrollback.read();
        if !replay.is_empty() {
            vt.vt_write(&replay);
            // Leave a full-screen program the last run left open, reset modes and styles, start on a new line.
            vt.vt_write(b"\x1b[?1049l\x1b[!p\x1b[0m\r\n");
        }
    }
    // After the replay, so a stored query gets no answer from the new process.
    register_effects(&mut vt, &writer)?;
    // Complete fallible setup before starting a process that needs a waiter.
    let program = command.and_then(|args| args.first()).map_or("the shell", String::as_str);
    let mut child = spawn_pty(&pair, builder).map_err(|error| format!("Cannot start {program}: {error}"))?;
    drop(pair.slave);

    let terminal = Arc::new(Terminal {
        id,
        cwd: cwd.into(),
        name: name.into(),
        token,
        screen: Mutex::new(Screen { vt, generation: 0, parsed: Parsed::All, size: (80, 24, 0, 0) }),
        writer,
        killer: Mutex::new(child.clone_killer()),
        master: Mutex::new(pair.master),
        #[cfg(windows)]
        pid: child.process_id(),
        exit: Mutex::new(None),
        command_wake: Mutex::default(),
        exited: Condvar::new(),
        activity: Mutex::default(),
        scrollback: Mutex::new(scrollback),
        ingested: AtomicU64::new(0),
        window_tail: name.starts_with("agent-window-").then(Mutex::default),
        output_limit: AtomicUsize::new(usize::MAX),
        changed: async_channel::bounded(1),
        shown: Mutex::new(Instant::now()),
    });
    // ConPTY keeps the output open until the pseudoconsole closes, so on Windows the read never ends at the exit.
    #[cfg(windows)]
    {
        let waiting = terminal.clone();
        std::thread::spawn(move || waiting.exited_with(child.wait()));
    }
    // Weak: on Windows the read ends only once the last Terminal drops and closes the pseudoconsole.
    let reading = Arc::downgrade(&terminal);
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read) = reader.read(&mut buffer)
            && read > 0
        {
            let Some(terminal) = reading.upgrade() else { break };
            terminal.ingest(&buffer[..read]);
        }
        #[cfg(unix)]
        {
            // A final chunk can arrive after remove(). Release the reader's master
            // before waiting, even if the terminal that would consume it is gone.
            drop(reader);
            let status = child.wait();
            if let Some(terminal) = reading.upgrade() {
                terminal.exited_with(status);
            }
        }
    });
    TERMINALS.lock().unwrap().push(terminal.clone());
    announce(cwd);
    Ok(terminal)
}

fn new_vt(cols: u16, rows: u16, scrollback_lines: usize) -> Result<Vt<'static>, String> {
    let mut vt = Vt::new(cols, rows).map_err(|error| format!("Cannot create the terminal state: {error:?}"))?;
    // libghostty prunes whole pages of up to a few hundred lines, which can cut below the limit; one page more keeps
    // at least SCROLLBACK_LINES.
    vt.set_scrollback_max_lines(Some(scrollback_lines + 512))
        // The byte limit defaults to one page, a few hundred lines; the line limit is the one that counts.
        .and_then(|vt| vt.set_scrollback_max_bytes(Some(usize::MAX)))
        .and_then(|vt| vt.set_terminfo_name(b"xterm-256color".as_slice()))
        .map_err(|error| format!("{error:?}"))?;
    Ok(vt)
}

fn register_effects(vt: &mut Vt<'static>, writer: &Arc<Mutex<Box<dyn Write + Send>>>) -> Result<(), String> {
    vt.register_effects(Effects { writer: writer.clone(), clipboard: None, title_working: None })
        .and_then(|effects| effects.with_on_pty_write())
        .and_then(|effects| effects.with_on_title_changed())
        .and_then(|effects| effects.with_on_clipboard_write())
        .and_then(|effects| effects.with_on_device_attributes())
        .and_then(|effects| effects.with_on_xtversion())
        .map_err(|error| format!("{error:?}"))?;
    Ok(())
}

/// Drops the parsed scrollback of every terminal kept on disk and not shown for `limit`.
pub fn drop_hidden(limit: Duration) {
    let hidden: Vec<_> = TERMINALS.lock().unwrap().iter().filter(|terminal| terminal.shown.lock().unwrap().elapsed() > limit).cloned().collect();
    for terminal in hidden {
        terminal.drop_parsed();
    }
}

/// The terminals of the worktree `cwd`, oldest first.
pub fn in_dir(cwd: &str) -> Vec<Arc<Terminal>> {
    TERMINALS.lock().unwrap().iter().filter(|terminal| terminal.cwd == cwd).cloned().collect()
}

#[cfg(windows)]
fn below(folder: &Path) -> Vec<Arc<Terminal>> {
    TERMINALS.lock().unwrap().iter().filter(|terminal| crate::workspace::inside(&terminal.cwd, folder)).cloned().collect()
}

/// The programs of the terminals that `close_in` ends.
#[cfg(windows)]
pub fn pids_in(folder: &Path) -> Vec<u32> {
    below(folder).iter().filter_map(|terminal| terminal.pid).collect()
}

/// Ends the terminals that run in `folder` or below it.
#[cfg(windows)]
pub fn close_in(folder: &Path) {
    for terminal in below(folder) {
        terminal.remove(false);
    }
}

pub fn find(id: &str) -> Option<Arc<Terminal>> {
    TERMINALS.lock().unwrap().iter().find(|terminal| terminal.id == id).cloned()
}

/// Gets a message after a terminal of the worktree `cwd` starts, exits, is removed or changes its activity; one message stands
/// for any number.
pub fn watch(cwd: &str) -> async_channel::Receiver<()> {
    let (sender, receiver) = async_channel::bounded(1);
    LISTENERS.lock().unwrap().push((cwd.into(), sender));
    receiver
}

/// A message another session sends one of ADE's threads with SendMessage or `agent message` (`agent/peers.rs`), or
/// a coordinator's `agent crew`: `kind` is `message`, `task` or `gate`.
pub struct PeerMessage {
    pub kind: String,
    pub to: String,
    /// A task's name and the tasks it waits on.
    pub task: String,
    pub after: Vec<String>,
    /// The answers a gate offers.
    pub options: Vec<String>,
    pub from: String,
    pub from_cwd: String,
    pub text: String,
}
#[cfg(not(any(test, feature = "test-support")))]
static PEER_MESSAGES: Mutex<Option<async_channel::Sender<PeerMessage>>> = Mutex::new(None);
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    // cargo test runs each test on its own thread; a shared sender would let one test close another's channel.
    static PEER_MESSAGES: Mutex<Option<async_channel::Sender<PeerMessage>>> = const { Mutex::new(None) };
}
/// As in `agent/peers.rs`: about a million characters.
const MAX_MESSAGE_CHARS: usize = 1_000_000;

/// The peer messages from now on; a later call takes them over.
pub fn peer_messages() -> async_channel::Receiver<PeerMessage> {
    let (sender, receiver) = async_channel::unbounded();
    with_peer_sender(|slot| *slot = Some(sender));
    receiver
}

#[cfg(not(any(test, feature = "test-support")))]
fn with_peer_sender<R>(f: impl FnOnce(&mut Option<async_channel::Sender<PeerMessage>>) -> R) -> R {
    f(&mut PEER_MESSAGES.lock().unwrap())
}

#[cfg(any(test, feature = "test-support"))]
fn with_peer_sender<R>(f: impl FnOnce(&mut Option<async_channel::Sender<PeerMessage>>) -> R) -> R {
    PEER_MESSAGES.with(|slot| f(&mut slot.lock().unwrap()))
}

fn peer_message(hook: &Value) -> Result<PeerMessage, String> {
    let field = |key: &str| hook[key].as_str().unwrap_or_default().to_string();
    let list = |key: &str| hook[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let message = PeerMessage {
        kind: field("kind"),
        to: field("to"),
        task: field("task"),
        after: list("after"),
        options: list("options"),
        from: field("from"),
        from_cwd: field("from_cwd"),
        text: field("text"),
    };
    if message.to.is_empty() || message.text.trim().is_empty() {
        return Err("an Agent thread takes a message with text only".into());
    }
    if message.kind == "task" && message.task.is_empty() {
        return Err("a task needs a name".into());
    }
    if message.text.chars().count() > MAX_MESSAGE_CHARS {
        return Err("message too large for cross-session delivery".into());
    }
    Ok(message)
}

fn post_message(message: PeerMessage) -> Result<String, String> {
    let sender = with_peer_sender(|slot| slot.clone()).ok_or("Agent has no window open")?;
    sender.try_send(message).map_err(|_| "Agent has no window open".to_string())?;
    Ok("Delivered.".into())
}

/// `agent status` lines, the newest of each folder last, and the sidebars that show them.
static STATUSES: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
static STATUS_WATCHERS: Mutex<Vec<async_channel::Sender<()>>> = Mutex::new(Vec::new());
/// A status is one line of a sidebar row; the rest of a longer one is dropped.
const STATUS_CHARS: usize = 200;

/// The newest status posted from `cwd` or a folder inside it.
pub fn status_for(cwd: &str) -> Option<String> {
    STATUSES.lock().unwrap().iter().rev().find(|(dir, _)| dir.starts_with(cwd)).map(|(_, text)| text.clone())
}

/// Gets a message after a status is posted; one message stands for any number.
pub fn watch_statuses() -> async_channel::Receiver<()> {
    let (sender, receiver) = async_channel::bounded(1);
    STATUS_WATCHERS.lock().unwrap().push(sender);
    receiver
}

fn post_status(dir: &str, text: &str) {
    let text: String = text.lines().next().unwrap_or_default().chars().take(STATUS_CHARS).collect();
    let mut statuses = STATUSES.lock().unwrap();
    statuses.retain(|(posted, _)| posted != Path::new(dir));
    statuses.push((dir.into(), text));
    drop(statuses);
    STATUS_WATCHERS.lock().unwrap().retain(|sender| !matches!(sender.try_send(()), Err(async_channel::TrySendError::Closed(_))));
}

fn announce(cwd: &str) {
    LISTENERS.lock().unwrap().retain(|(dir, sender)| dir != cwd || !matches!(sender.try_send(()), Err(async_channel::TrySendError::Closed(_))));
}

/// Names of shells whose scrollback the worktree `cwd` kept on disk, to reopen them after a restart.
pub fn stored_shells(cwd: &str) -> Vec<String> {
    let Some(root) = ROOT.get() else { return Vec::new() };
    let prefix = format!("{:016x}-shell-", fnv(cwd));
    let mut names: Vec<String> = fs::read_dir(root.join("terminals"))
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| Some(file.strip_prefix(&prefix)?.strip_suffix(".log")?.to_string()))
        .map(|number| format!("shell-{number}"))
        .collect();
    names.sort();
    names
}

impl Terminal {
    pub fn screen(&self) -> MutexGuard<'_, Screen> {
        self.screen.lock().unwrap()
    }

    /// Parses `bytes` as the program's output: the PTY reader calls this, and the output bench.
    pub fn ingest(&self, bytes: &[u8]) {
        if let Some(tail) = &self.window_tail {
            const LIMIT: usize = 1024 * 1024;
            let mut output = tail.lock().unwrap();
            output.0 += bytes.len() as u64;
            let chunk = &bytes[bytes.len().saturating_sub(LIMIT)..];
            let skip = (output.1.len() + chunk.len()).saturating_sub(LIMIT);
            output.1.drain(..skip);
            output.1.extend(chunk);
        }
        let title_working = {
            let mut screen = self.screen();
            screen.vt.vt_write(bytes);
            if let Parsed::Restoring(pending) = &mut screen.parsed {
                pending.extend_from_slice(bytes);
            }
            // Under the screen's lock, so a restore's read of the disk and its pending output never miss a byte.
            if let Some(scrollback) = self.scrollback.lock().unwrap().as_mut() {
                scrollback.append(bytes);
            }
            screen.vt.effect_handler_mut::<Effects>().ok().and_then(|effects| effects.title_working.take())
        };
        if let Some(working) = title_working {
            self.report(working, false);
        }
        self.ingested.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        // Taking the lock orders this after a waiter's check, so `wait_for_output` cannot miss the wakeup.
        drop(self.exit.lock().unwrap());
        self.exited.notify_all();
        let _ = self.changed.0.try_send(());
    }

    fn exited_with(&self, status: std::io::Result<ExitStatus>) {
        let status = status.unwrap_or_else(|_| ExitStatus::with_exit_code(1));
        let code = status.exit_code();
        *self.exit.lock().unwrap() = Some(status);
        let wake = self.command_wake.lock().unwrap().take();
        self.exited.notify_all();
        let _ = self.changed.0.try_send(());
        announce(&self.cwd);
        // Fire outside the terminal locks. A user stopping the command removes
        // the watch before signalling the PTY.
        if let Some(CommandWake::Watching(callback)) = wake {
            callback(self, code);
        }
    }

    pub fn window_bytes(&self, offset: &mut u64) -> Vec<u8> {
        let Some(tail) = &self.window_tail else { return Vec::new() };
        let output = tail.lock().unwrap();
        let delta = output.0.saturating_sub(*offset);
        *offset = output.0;
        let start = output.1.len().saturating_sub(delta.try_into().unwrap_or(usize::MAX));
        output.1.range(start..).copied().collect()
    }
    pub fn ingested(&self) -> u64 {
        self.ingested.load(Ordering::Relaxed)
    }

    /// Returns once output past `seen` bytes arrives, the program exits, or `limit` passes.
    pub fn wait_for_output(&self, seen: u64, limit: std::time::Duration) {
        let exit = self.exit.lock().unwrap();
        let _ = self.exited.wait_timeout_while(exit, limit, |exit| exit.is_none() && self.ingested() == seen);
    }

    /// Gets a message after output arrives or the process exits; one message stands for any number of changes.
    pub fn changed(&self) -> async_channel::Receiver<()> {
        self.changed.1.clone()
    }

    /// Writes keys or pasted text to the program.
    pub fn write(&self, bytes: &[u8]) {
        let _ = self.writer.lock().unwrap().write_all(bytes);
    }

    pub fn resize(&self, cols: u16, rows: u16, cell_width: u32, cell_height: u32) {
        let size = PtySize { rows, cols, pixel_width: (u32::from(cols) * cell_width).min(u16::MAX.into()) as u16, pixel_height: (u32::from(rows) * cell_height).min(u16::MAX.into()) as u16 };
        let _ = self.master.lock().unwrap().resize(size);
        let mut screen = self.screen();
        screen.size = (cols, rows, cell_width, cell_height);
        let _ = screen.vt.resize(cols, rows, cell_width, cell_height);
    }

    /// Marks the terminal as shown now; one that dropped its scrollback parses it again on a thread of its own, and
    /// the view redraws when it is done. Returns `Screen::generation`.
    pub fn show(self: &Arc<Self>) -> u64 {
        *self.shown.lock().unwrap() = Instant::now();
        let mut screen = self.screen();
        if matches!(screen.parsed, Parsed::Dropped) {
            screen.parsed = Parsed::Restoring(Vec::new());
            let terminal = self.clone();
            std::thread::spawn(move || terminal.restore());
        }
        screen.generation
    }

    fn drop_parsed(&self) {
        let mut screen = self.screen();
        // Only a terminal whose output reaches its file can parse it back.
        if !matches!(screen.parsed, Parsed::All) || self.scrollback.lock().unwrap().as_ref().is_none_or(|scrollback| scrollback.file.is_none()) {
            return;
        }
        let (cols, rows, cell_width, cell_height) = screen.size;
        let Ok(mut stand_in) = new_vt(cols, rows, 0) else { return };
        let _ = stand_in.resize(cols, rows, cell_width, cell_height);
        if register_effects(&mut stand_in, &self.writer).is_err() {
            return;
        }
        screen.vt = stand_in;
        screen.parsed = Parsed::Dropped;
        screen.generation += 1;
    }

    fn restore(&self) {
        let replay = {
            let mut screen = self.screen();
            screen.parsed = Parsed::Restoring(Vec::new());
            self.scrollback.lock().unwrap().as_ref().map(Scrollback::read).unwrap_or_default()
        };
        let (cols, rows, ..) = self.screen().size;
        let vt = new_vt(cols, rows, SCROLLBACK_LINES).map(|mut vt| {
            vt.vt_write(&replay);
            vt
        });
        let mut screen = self.screen();
        let Parsed::Restoring(pending) = std::mem::replace(&mut screen.parsed, Parsed::Dropped) else { unreachable!("only a restore leaves Restoring") };
        let Ok(mut vt) = vt else { return };
        vt.vt_write(&pending);
        // After the replay: the stand-in already answered every query in it.
        if register_effects(&mut vt, &self.writer).is_err() {
            return;
        }
        let (cols, rows, cell_width, cell_height) = screen.size;
        let _ = vt.resize(cols, rows, cell_width, cell_height);
        screen.vt = vt;
        screen.parsed = Parsed::All;
        screen.generation += 1;
        drop(screen);
        let _ = self.changed.0.try_send(());
    }

    /// The program's title from OSC 0 or 2, empty when it set none.
    pub fn title(&self) -> String {
        self.screen().vt.title().map(|title| String::from_utf8_lossy(title).into_owned()).unwrap_or_default()
    }

    /// Text a program copied with OSC 52 since the last call.
    pub fn take_clipboard(&self) -> Option<String> {
        self.screen().vt.effect_handler_mut::<Effects>().ok()?.clipboard.take()
    }

    /// The whole screen and scrollback as plain text, soft wraps joined.
    pub fn text(&self) -> String {
        let screen = self.screen();
        let Ok(mut formatter) = Formatter::new(&screen.vt) else { return String::new() };
        let _ = formatter.set_format(Format::Plain).and_then(|formatter| formatter.set_unwrap(true));
        formatter.format_alloc(None).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    pub fn exit_status(&self) -> Option<ExitStatus> {
        self.exit.lock().unwrap().clone()
    }

    /// Blocks until the process exits.
    pub fn wait(&self) -> ExitStatus {
        let exit = self.exit.lock().unwrap();
        let exit = self.exited.wait_while(exit, |exit| exit.is_none()).unwrap();
        exit.clone().expect("the wait ends on an exit status")
    }

    /// The output budget chosen by the ACP client also applies to wake messages.
    pub fn command_tail(&self) -> String {
        let (output, _) = tail(self.text(), self.output_limit.load(Ordering::Relaxed).min(16 << 10));
        let mut lines: Vec<_> = output.lines().rev().filter(|line| !line.trim().is_empty()).take(20).collect();
        lines.reverse();
        lines.join("\n")
    }

    pub fn kill(&self) {
        self.command_wake.lock().unwrap().take();
        let _ = self.killer.lock().unwrap().kill();
    }

    /// Ends the process and forgets the terminal; `forget_scrollback` also deletes what it kept on disk.
    pub fn remove(&self, forget_scrollback: bool) {
        self.kill();
        TERMINALS.lock().unwrap().retain(|terminal| terminal.id != self.id);
        if let Some(scrollback) = self.scrollback.lock().unwrap().take()
            && forget_scrollback
        {
            scrollback.delete();
        }
        announce(&self.cwd);
    }

    pub fn activity(&self) -> Activity {
        let tracker = self.activity.lock().unwrap();
        match (tracker.working, tracker.unread) {
            (true, _) => Activity::Working,
            (false, true) => Activity::Done,
            (false, false) => Activity::Idle,
        }
    }

    /// Clears the "done, unread" mark once the terminal is shown.
    pub fn mark_read(&self) {
        self.activity.lock().unwrap().unread = false;
    }

    /// A report that the program works or waits. Fires only on a change; working to idle sets the unread mark. The
    /// OSC title counts only until a hook has reported.
    pub fn report(&self, working: bool, from_hook: bool) -> Option<Transition> {
        let mut tracker = self.activity.lock().unwrap();
        tracker.hooked |= from_hook;
        if (!from_hook && tracker.hooked) || tracker.working == working {
            return None;
        }
        tracker.working = working;
        tracker.unread = !working;
        drop(tracker);
        let _ = self.changed.0.try_send(());
        announce(&self.cwd);
        Some((!working, working))
    }
}

/// Turns off what a program can leave on when it dies: the alternate screen, mouse reports, kitty keys, modes and
/// styles. Saving the cursor first keeps it in place where the main screen was already shown.
pub const RESET: &str = "\x1b7\x1b[?1049l\x1b[?1003l\x1b[?1006l\x1b[!p";

/// Raw output kept on disk in `<id>.old` and `<id>.log`; each holds at most half of `SCROLLBACK_BYTES`.
pub struct Scrollback {
    log: PathBuf,
    old: PathBuf,
    file: Option<File>,
    len: u64,
}

impl Scrollback {
    pub fn open(dir: &Path, id: &str) -> Scrollback {
        let _ = fs::create_dir_all(dir);
        // Terminal output can hold secrets, and new files get the umask's 0644. On Windows they take the ACL of the
        // user's profile.
        #[cfg(unix)]
        let _ = fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let (log, old) = (dir.join(format!("{id}.log")), dir.join(format!("{id}.old")));
        let file = open_log(&log);
        let len = file.as_ref().and_then(|file| file.metadata().ok()).map_or(0, |metadata| metadata.len());
        Scrollback { log, old, file, len }
    }

    fn read(&self) -> Vec<u8> {
        let mut bytes = fs::read(&self.old).unwrap_or_default();
        bytes.extend(fs::read(&self.log).unwrap_or_default());
        bytes
    }

    /// Whether an earlier run of the app kept output that cannot be read now.
    pub fn unreadable(&self) -> bool {
        [&self.old, &self.log].into_iter().any(|path| File::open(path).is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound))
    }

    /// What an earlier run of the app kept, ending in a line that says a new program follows. Empty for a new terminal.
    pub fn restore(&mut self) -> Vec<u8> {
        if self.read().is_empty() {
            return Vec::new();
        }
        self.append(format!("{RESET}\r\n\x1b[J\x1b]2;\x07\x1b[2m── Restored after a restart, new shell below ──\x1b[0m\r\n").as_bytes());
        self.read()
    }

    pub fn append(&mut self, bytes: &[u8]) {
        if self.len + bytes.len() as u64 > SCROLLBACK_BYTES / 2 {
            let _ = fs::rename(&self.log, &self.old);
            // Empty after the rename; one that could not move starts over, so the limit holds.
            self.file = open_log(&self.log).filter(|file| file.set_len(0).is_ok());
            self.len = 0;
        }
        if let Some(file) = &mut self.file
            && file.write_all(bytes).is_ok()
        {
            self.len += bytes.len() as u64;
        }
    }

    fn delete(self) {
        let _ = fs::remove_file(&self.log);
        let _ = fs::remove_file(&self.old);
    }
}

fn open_log(path: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).ok()
}

/// Deletes the output in `dir` of every terminal not in `kept`.
pub fn forget_scrollback(dir: &Path, kept: &[String]) -> std::io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let path = entry?.path();
        if !path.file_stem().is_some_and(|id| kept.iter().any(|kept| id == kept.as_str())) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Mechanic 11: `agent hook` writes one JSON line per event to this socket.
pub fn listen(path: PathBuf, activity: impl Fn(&str, &str, bool) + Send + 'static) {
    listen_with_browser(path, activity, |_, _, _| false)
}

/// A browser handoff needs confirmation from the owner of the PTY before the launcher can exit.
pub fn listen_with_browser(path: PathBuf, activity: impl Fn(&str, &str, bool) + Send + 'static, browser: impl Fn(&str, &str, &str) -> bool + Send + 'static) {
    listen_with_peers(path, activity, browser, post_message);
}

/// A peer gets a refusal synchronously if the session no longer accepts messages.
pub fn listen_with_peers(
    path: PathBuf,
    activity: impl Fn(&str, &str, bool) + Send + 'static,
    browser: impl Fn(&str, &str, &str) -> bool + Send + 'static,
    deliver: impl Fn(PeerMessage) -> Result<String, String> + Send + 'static,
) {
    let _ = fs::remove_file(&path);
    let listener = match crate::local_socket::bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("ade: cannot listen for agent hooks on {}: {error}", path.display());
            return;
        }
    };
    // Only this user may connect: a peer message becomes a prompt. On Windows the socket takes the ACL of the user's
    // profile it sits in.
    #[cfg(unix)]
    if let Err(error) = fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)) {
        eprintln!("ade: cannot make {} private: {error}", path.display());
        return;
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // A client that connects and sends nothing must not stop the next hook.
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
            read_hooks_with(stream, &activity, &browser, &deliver);
        }
    });
}

/// Applies each `{"terminal", "token", "state"}` line to its terminal, a wrong token ignored, and keeps each
/// `{"status", "cwd"}` line of `agent status`, and answers each `{"kind": "message", "to", ...}` line of
/// `peers::send` with `{"ok", "message"}`.
pub fn read_hooks(stream: impl Read + Write) -> Vec<Transition> {
    read_hooks_with(stream, &|_, _, _| {}, &|_, _, _| false, &post_message)
}

fn read_hooks_with(
    stream: impl Read + Write,
    activity: &impl Fn(&str, &str, bool),
    browser: &impl Fn(&str, &str, &str) -> bool,
    deliver: &impl Fn(PeerMessage) -> Result<String, String>,
) -> Vec<Transition> {
    let mut transitions = Vec::new();
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if !matches!(reader.read_line(&mut line), Ok(1..)) {
            break;
        }
        let Ok(hook) = serde_json::from_str::<Value>(&line) else { continue };
        if matches!(hook["kind"].as_str(), Some("message" | "task" | "gate")) {
            let reply = peer_message(&hook).and_then(deliver);
            let _ = writeln!(reader.get_mut(), "{}", json!({"ok": reply.is_ok(), "message": reply.unwrap_or_else(|error| error)}));
            continue;
        }
        if let (Some(text), Some(dir)) = (hook["status"].as_str(), hook["cwd"].as_str()) {
            post_status(dir, text);
            continue;
        }
        let (Some(id), Some(token)) = (hook["terminal"].as_str(), hook["token"].as_str()) else { continue };
        if hook["kind"] == "browser" {
            let ok = hook["url"].as_str().is_some_and(|url| (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(char::is_control) && browser(id, token, url));
            let _ = writeln!(reader.get_mut(), "{}", json!({"ok":ok}));
            continue;
        }
        let working = match hook["state"].as_str() {
            Some("working") => true,
            Some("idle") => false,
            _ => continue,
        };
        if let Some(terminal) = find(id) {
            if terminal.token == token {
                transitions.extend(terminal.report(working, true));
            }
        } else {
            activity(id, token, working);
        }
    }
    transitions
}

/// A title that starts with a braille spinner frame, the way agent TUIs show they work.
fn spinner_first(title: &str) -> bool {
    title.chars().next().is_some_and(|first| ('\u{2801}'..='\u{28ff}').contains(&first))
}

/// ACP `terminal/*` from the agent of the session in `cwd`, answered here; false for any other message.
pub fn acp(rpc: &Arc<Rpc>, cwd: &str, message: &Value) -> bool {
    let Some(method) = message["method"].as_str().and_then(|method| method.strip_prefix("terminal/")) else { return false };
    let Some(id) = message.get("id").cloned() else { return true };
    let params = &message["params"];
    if method == "create" {
        let _ = rpc.respond(
            &id,
            acp_create(cwd, params).map(|terminal| {
                if let Some(session) = params["sessionId"].as_str().filter(|s| !s.is_empty()) {
                    *terminal.command_wake.lock().unwrap() = Some(CommandWake::Pending(Arc::downgrade(rpc), session.to_owned()));
                }
                json!({"terminalId": terminal.id})
            }),
        );
        return true;
    }
    let Some(terminal) = params["terminalId"].as_str().and_then(find) else {
        let _ = rpc.respond(&id, Err((INVALID_PARAMS, format!("No terminal {}.", params["terminalId"]))));
        return true;
    };
    let result = match method {
        "output" => {
            let (output, truncated) = tail(terminal.text(), terminal.output_limit.load(Ordering::Relaxed));
            Ok(json!({"output": output, "truncated": truncated, "exitStatus": terminal.exit_status().map(|status| exit_json(&status))}))
        }
        "wait_for_exit" => {
            let rpc = rpc.clone();
            // Off the reader thread, which must keep reading while the command runs.
            std::thread::spawn(move || {
                let status = terminal.wait();
                let _ = rpc.respond(&id, Ok(exit_json(&status)));
            });
            return true;
        }
        "kill" => {
            terminal.kill();
            Ok(json!({}))
        }
        "release" => {
            terminal.remove(true);
            Ok(json!({}))
        }
        _ => Err((METHOD_NOT_FOUND, format!("Method not found: terminal/{method}"))),
    };
    let _ = rpc.respond(&id, result);
    true
}

/// Match both the adapter connection and the session. Two independent ACP
/// clients can use the same cwd, session id and executable.
pub(crate) fn watch_commands(rpc: &Arc<Rpc>, session: &str, callback: CommandExit) {
    for terminal in TERMINALS.lock().unwrap().iter() {
        let mut wake = terminal.command_wake.lock().unwrap();
        if let Some(CommandWake::Pending(owner, id)) = wake.as_ref()
            && id == session
            && owner.ptr_eq(&Arc::downgrade(rpc))
            && terminal.exit_status().is_none()
        {
            *wake = Some(CommandWake::Watching(callback.clone()));
        }
    }
}

fn acp_create(cwd: &str, params: &Value) -> Result<Arc<Terminal>, (i64, String)> {
    let command = params["command"].as_str().ok_or((INVALID_PARAMS, "terminal/create needs a command.".to_string()))?;
    let mut argv = vec![command.to_string()];
    argv.extend(params["args"].as_array().into_iter().flatten().filter_map(|arg| arg.as_str().map(String::from)));
    // On a PTY, git and man would page and wait for a key nobody presses.
    let mut env = vec![("PAGER".to_string(), "cat".to_string()), ("GIT_PAGER".to_string(), "cat".to_string())];
    env.extend(params["env"].as_array().into_iter().flatten().filter_map(|pair| Some((pair["name"].as_str()?.to_string(), pair["value"].as_str()?.to_string()))));
    let dir = params["cwd"].as_str().unwrap_or(cwd);
    static NEXT: AtomicU64 = AtomicU64::new(1);
    // The command in the name: the activity bar and a wake name it, and a command sets no title of its own.
    let name = format!("acp-{}: {}", NEXT.fetch_add(1, Ordering::Relaxed), argv.join(" "));
    let terminal = spawn(dir, &name, Some(&argv), &env, false).map_err(|error| (INVALID_PARAMS, error))?;
    if let Some(limit) = params["outputByteLimit"].as_u64() {
        terminal.output_limit.store(limit as usize, Ordering::Relaxed);
    }
    Ok(terminal)
}

fn exit_json(status: &ExitStatus) -> Value {
    json!({"exitCode": status.exit_code(), "signal": status.signal()})
}

/// The last `limit` bytes of `text`, cut at a character boundary, and whether anything was cut.
fn tail(text: String, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text, false);
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    (text[start..].to_string(), true)
}

/// FNV-1a: a stable key for a worktree path in file names, the same on every run.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// One root for the whole test binary: `ROOT` is set once per process.
    fn root() -> PathBuf {
        static TEST_ROOT: OnceLock<PathBuf> = OnceLock::new();
        TEST_ROOT
            .get_or_init(|| {
                let root = std::env::temp_dir().join(format!("ade-terminal-{}", std::process::id()));
                let _ = fs::remove_dir_all(&root);
                fs::create_dir_all(&root).unwrap();
                init(&root);
                root
            })
            .clone()
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A command that runs 30 s and reads no input; Windows has no `sleep`.
    fn long_running() -> Vec<String> {
        let argv: &[&str] = if cfg!(windows) { &["ping", "-n", "30", "127.0.0.1"] } else { &["sleep", "30"] };
        argv.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn a_hooked_stop_is_one_working_to_idle_transition() {
        root();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let terminal = spawn(&cwd, "hooked", Some(&long_running()), &[], false).unwrap();
        let line = |state: &str, token: &str| format!("{{\"state\":\"{state}\",\"terminal\":\"{}\",\"token\":\"{token}\"}}\n", terminal.id);
        let send = |lines: String| {
            let (mut writer, reader) = crate::local_socket::pair();
            writer.write_all(lines.as_bytes()).unwrap();
            drop(writer);
            read_hooks(reader)
        };
        assert_eq!(send(line("working", &terminal.token)), vec![(false, true)]);
        // `agent hook claude Stop` writes this line (see cli/src/hook.rs); a second Stop and a wrong token change nothing.
        assert_eq!(send(line("idle", &terminal.token) + &line("idle", &terminal.token) + &line("working", "wrong")), vec![(true, false)]);
        assert_eq!(terminal.activity(), Activity::Done);
        // The OSC title no longer counts once a hook has reported.
        terminal.ingest("\x1b]0;\u{280b} working\x07".as_bytes());
        assert_eq!(terminal.activity(), Activity::Done);
        terminal.mark_read();
        assert_eq!(terminal.activity(), Activity::Idle);
        terminal.remove(true);
    }

    /// Runs the real `agent hook` when `ADE_AGENT_BIN` names a built `agent`, through the socket ADE listens on.
    #[test]
    fn agent_hook_claude_stop_marks_the_terminal_done() {
        let Some(agent) = std::env::var_os("ADE_AGENT_BIN") else { return };
        let root = root();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let terminal = spawn(&cwd, "agent-hook", Some(&["sleep".to_string(), "30".to_string()]), &[], false).unwrap();
        terminal.report(true, true);
        let status = std::process::Command::new(agent)
            .args(["hook", "claude", "Stop"])
            .env("AGENT_TERMINAL_ID", &terminal.id)
            .env("AGENT_ACTIVITY_TOKEN", &terminal.token)
            .env("AGENT_SOCKET", root.join("ade.sock"))
            .status()
            .unwrap();
        assert!(status.success());
        until("the hook", || terminal.activity() == Activity::Done);
        terminal.remove(true);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_watch_an_acp_terminal_and_kill_cancels_the_watch() {
        root();
        let (rpc, stdout) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let (other, _) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let (rpc, other) = (Arc::new(rpc), Arc::new(other));
        let mut replies = BufReader::new(stdout).lines();
        let cwd = std::env::temp_dir();
        for stop in [false, true] {
            let params = json!({"sessionId":"same","command":"sh","args":["-c","read line; printf result; exit 7"],"cwd":cwd,"outputByteLimit":6});
            assert!(acp(&rpc, ".", &json!({"id":1,"method":"terminal/create","params":params})));
            let created = serde_json::from_str::<Value>(&replies.next().unwrap().unwrap()).unwrap();
            let terminal = find(created["result"]["terminalId"].as_str().unwrap()).unwrap();
            let (send, recv) = std::sync::mpsc::channel();
            let callback = |owner: &'static str| -> CommandExit {
                let send = send.clone();
                Arc::new(move |terminal, code| {
                    let _ = send.send((owner, code, terminal.command_tail()));
                })
            };
            watch_commands(&other, "same", callback("other"));
            watch_commands(&rpc, "other", callback("other"));
            watch_commands(&rpc, "same", callback("mine"));
            watch_commands(&rpc, "same", callback("duplicate"));
            drop(send);
            if stop {
                terminal.kill();
                assert!(matches!(recv.recv_timeout(Duration::from_secs(3)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
            } else {
                terminal.write(b"go\r");
                assert_eq!(recv.recv_timeout(Duration::from_secs(5)).unwrap(), ("mine", 7, "result".into()));
                assert!(recv.try_recv().is_err());
            }
            terminal.remove(true);
        }
        rpc.kill();
        other.kill();
    }
}
