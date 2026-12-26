//! The terminals of agents, a process on a PTY with its `libghostty-vt` state: the `terminal` adapter and ACP
//! `terminal/*` requests start one here, and it keeps its process while no pane shows it. The PTY calls and the output
//! on disk (mechanics 11 to 13) also serve the shells, which only the window's xterm parses.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use libghostty_vt::Terminal as Vt;
use libghostty_vt::effect;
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
    /// macOS forgets what nobody read 0.6 s after the last close. While this end is open, the program's exit waits
    /// for the read instead, and then ends the output here too.
    #[cfg(target_os = "macos")]
    _slave: File,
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
    let reader = PtyReader {
        output,
        cancelled,
        #[cfg(target_os = "macos")]
        _slave: macos::open_slave(master)?,
    };
    Ok((reader, input, stop))
}

const SCROLLBACK_LINES: usize = 5_000;
/// Scrollback on disk: two files of half this size, the older dropped when the newer fills.
const SCROLLBACK_BYTES: u64 = 8 * 1024 * 1024;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Every agent's terminal. The reader threads of ACP agents start terminals too, so this is a static, not app state.
static TERMINALS: Mutex<Vec<Arc<Terminal>>> = Mutex::new(Vec::new());

type CommandExit = Arc<dyn Fn(&Terminal, u32) + Send + Sync>;

enum CommandWake {
    Pending(std::sync::Weak<Rpc>, String),
    Watching(CommandExit),
}

pub struct Terminal {
    pub id: String,
    pub cwd: String,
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
    /// Bytes the terminal state has taken in, so a key can wait for its echo.
    ingested: AtomicU64,
    /// The raw output of a terminal the page draws, a bounded tail for an xterm that mounts again.
    window_tail: Option<Mutex<(u64, std::collections::VecDeque<u8>)>>,
    /// ACP's `outputByteLimit`: `terminal/output` keeps the end of the output within it.
    output_limit: AtomicUsize,
    changed: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

/// The terminal state behind the terminal's lock.
pub struct Screen {
    pub vt: Vt<'static>,
}

// SAFETY: libghostty-vt keeps no thread-local state, and every access to `vt` goes through `Terminal::screen`'s mutex.
// The effect handler it owns is `Effects`, which is `Send`.
unsafe impl Send for Screen {}

/// What the terminal's programs ask of the terminal while it parses their output.
struct Effects {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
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

/// Starts `command` on a PTY in `cwd`; `name` is unique in the app. The page draws a terminal with `page` from its raw
/// output, so this side keeps 1 MiB of that and no scrollback, which would cost 3 MB more for each terminal.
pub fn spawn(cwd: &str, name: &str, command: &[String], env: &[(String, String)], page: bool) -> Result<Arc<Terminal>, String> {
    let id = format!("{:016x}-{name}", fnv(cwd));
    let token = format!("{:016x}", fnv(&format!("{id}{:?}{}", std::time::SystemTime::now(), std::process::id())));
    let pair = native_pty_system().openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }).map_err(|error| format!("Cannot open a terminal: {error}"))?;
    let mut builder = CommandBuilder::from_argv(command.iter().map(Into::into).collect());
    for key in crate::agents::onepassword::private_environment() {
        builder.env_remove(key);
    }
    builder.cwd(cwd);
    builder.env("TERM", "xterm-256color");
    builder.env("COLORTERM", "truecolor");
    builder.env("AGENT_TERMINAL_ID", &id);
    builder.env("AGENT_ACTIVITY_TOKEN", &token);
    for (key, value) in env {
        builder.env(key, value);
    }
    let reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
    let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(pair.master.take_writer().map_err(|error| error.to_string())?));

    // Complete fallible setup before starting a process that needs a waiter.
    let vt = new_vt(if page { 0 } else { SCROLLBACK_LINES }, &writer)?;
    let program = command.first().ok_or("The terminal command is empty.")?;
    let mut child = spawn_pty(&pair, builder).map_err(|error| format!("Cannot start {program}: {error}"))?;
    let slave = pair.slave;
    // On macOS the reader keeps it, see `PtyReader`.
    #[cfg(not(target_os = "macos"))]
    drop(slave);

    let terminal = Arc::new(Terminal {
        id,
        cwd: cwd.into(),
        name: name.into(),
        token,
        screen: Mutex::new(Screen { vt }),
        writer,
        killer: Mutex::new(child.clone_killer()),
        master: Mutex::new(pair.master),
        #[cfg(windows)]
        pid: child.process_id(),
        exit: Mutex::new(None),
        command_wake: Mutex::default(),
        exited: Condvar::new(),
        activity: Mutex::default(),
        ingested: AtomicU64::new(0),
        window_tail: page.then(Mutex::default),
        output_limit: AtomicUsize::new(usize::MAX),
        changed: async_channel::bounded(1),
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
            #[cfg(target_os = "macos")]
            drop(slave);
            let status = child.wait();
            if let Some(terminal) = reading.upgrade() {
                terminal.exited_with(status);
            }
        }
    });
    TERMINALS.lock().unwrap().push(terminal.clone());
    Ok(terminal)
}

fn new_vt(scrollback_lines: usize, writer: &Arc<Mutex<Box<dyn Write + Send>>>) -> Result<Vt<'static>, String> {
    let mut vt = Vt::new(80, 24).map_err(|error| format!("Cannot create the terminal state: {error:?}"))?;
    // libghostty prunes whole pages of up to a few hundred lines, which can cut below the limit; one page more keeps
    // at least SCROLLBACK_LINES.
    vt.set_scrollback_max_lines(Some(scrollback_lines + 512))
        // The byte limit defaults to one page, a few hundred lines; the line limit is the one that counts.
        .and_then(|vt| vt.set_scrollback_max_bytes(Some(usize::MAX)))
        .and_then(|vt| vt.set_terminfo_name(b"xterm-256color".as_slice()))
        .map_err(|error| format!("{error:?}"))?;
    vt.register_effects(Effects { writer: writer.clone(), title_working: None })
        .and_then(|effects| effects.with_on_pty_write())
        .and_then(|effects| effects.with_on_title_changed())
        .and_then(|effects| effects.with_on_device_attributes())
        .and_then(|effects| effects.with_on_xtversion())
        .map_err(|error| format!("{error:?}"))?;
    Ok(vt)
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
        terminal.remove();
    }
}

pub fn find(id: &str) -> Option<Arc<Terminal>> {
    TERMINALS.lock().unwrap().iter().find(|terminal| terminal.id == id).cloned()
}

/// A message another session sends one of ADE's threads with SendMessage or `agent message` (`agent/peers.rs`), or
/// a coordinator's `agent crew`: `kind` is `message`, `task` or `gate`.
pub struct PeerMessage {
    pub kind: String,
    pub to: String,
    /// A task's name and the tasks it waits on.
    pub task: String,
    pub after: Vec<String>,
    pub from: String,
    pub from_cwd: String,
    pub text: String,
}

/// As in `agent/peers.rs`: about a million characters.
const MAX_MESSAGE_CHARS: usize = 1_000_000;

fn peer_message(hook: &Value) -> Result<PeerMessage, String> {
    let field = |key: &str| hook[key].as_str().unwrap_or_default().to_string();
    let after = hook["after"].as_array().into_iter().flatten().filter_map(|task| task.as_str()).map(String::from).collect();
    let message = PeerMessage { kind: field("kind"), to: field("to"), task: field("task"), after, from: field("from"), from_cwd: field("from_cwd"), text: field("text") };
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

impl Terminal {
    pub fn screen(&self) -> MutexGuard<'_, Screen> {
        self.screen.lock().unwrap()
    }

    /// Parses `bytes` as the program's output.
    fn ingest(&self, bytes: &[u8]) {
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
    pub fn wait_for_output(&self, seen: u64, limit: Duration) {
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

    pub fn resize(&self, cols: u16, rows: u16) {
        let _ = self.master.lock().unwrap().resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        let _ = self.screen().vt.resize(cols, rows, 0, 0);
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

    /// Ends the process and forgets the terminal.
    pub fn remove(&self) {
        self.kill();
        TERMINALS.lock().unwrap().retain(|terminal| terminal.id != self.id);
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

/// Mechanic 11: `agent hook` writes one JSON line per event to this socket. A browser handoff is confirmed by the owner
/// of the PTY before the launcher can exit, and a peer gets a refusal at once when the session takes no messages.
pub fn listen(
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
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            read_hooks(stream, &activity, &browser, &deliver);
        }
    });
}

/// Applies each `{"terminal", "token", "state"}` line to its terminal, a wrong token ignored, and keeps each
/// `{"status", "cwd"}` line of `agent status`, and answers each `{"kind": "message", "to", ...}` line of
/// `peers::send` with `{"ok", "message"}`.
pub(crate) fn read_hooks(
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
            terminal.remove();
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
    let terminal = spawn(dir, &name, &argv, &env, false).map_err(|error| (INVALID_PARAMS, error))?;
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
    use std::time::Instant;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn closing_input_never_submits_a_half_typed_command_and_cancellation_releases_the_reader() {
        use std::sync::mpsc;

        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let (mut output, mut input, stop) = pty_io(&*pair.master).unwrap();
        let mut command = CommandBuilder::new("/bin/sh");
        command.args(["-c", "read -r line && printf 'submitted=%s' \"$line\""]);
        let mut child = spawn_pty(&pair, command).unwrap();
        drop(pair.slave);
        input.write_all(b"unfinished").unwrap();
        drop(input);
        let (sent, received) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let result = output.read_to_end(&mut bytes);
            let _ = sent.send((result, bytes));
        });
        // The slave is still open, so the input was not terminated by a newline and EOF.
        let waiting = received.recv_timeout(Duration::from_millis(100));
        drop(stop);
        drop(pair.master);
        let (read, bytes) = received.recv_timeout(Duration::from_secs(3)).unwrap();
        read.unwrap();
        let _ = child.wait();
        assert!(waiting.is_err());
        assert!(!String::from_utf8_lossy(&bytes).contains("submitted="));
    }

    #[cfg(unix)]
    #[test]
    fn output_nobody_read_at_the_exit_is_still_there_later() {
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let (mut output, _input, _stop) = pty_io(&*pair.master).unwrap();
        let mut command = CommandBuilder::new("/bin/echo");
        command.arg("last words");
        let mut child = spawn_pty(&pair, command).unwrap();
        drop(pair.slave);
        std::thread::sleep(Duration::from_millis(1500));
        let mut bytes = Vec::new();
        // Linux ends the output of a PTY with EIO.
        let _ = output.read_to_end(&mut bytes);
        assert_eq!(String::from_utf8_lossy(&bytes), "last words\r\n");
        assert!(child.wait().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn a_screen_that_was_busy_shows_the_last_output_of_a_program_that_ended() {
        let cwd = std::env::temp_dir().join("busy-screen").to_string_lossy().into_owned();
        // Not a shell: macOS keeps the output of one, which opens /dev/tty.
        let script = "$| = 1; select undef, undef, undef, 0.3; print qq(first\\n); select undef, undef, undef, 0.3; print qq(last\\n)";
        let program = ["perl", "-e", script].map(String::from);
        let terminal = spawn(&cwd, "busy", &program, &[], false).unwrap();
        let busy = terminal.screen();
        std::thread::sleep(Duration::from_secs(2));
        drop(busy);
        assert!(terminal.wait().success());
        assert_eq!(terminal.text().trim(), "first\nlast");
        terminal.remove();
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
    fn an_acp_terminal_keeps_5000_lines_and_one_the_page_draws_only_its_raw_tail() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let command = ["sh", "-c", "i=0; while [ $i -lt 6000 ]; do i=$((i+1)); echo line $i; done"].map(String::from);
        let [acp, page] = [false, true].map(|page| {
            let terminal = spawn(&cwd, &format!("lines-{page}"), &command, &[], page).unwrap();
            terminal.wait();
            until("the last line", || terminal.text().contains("line 6000"));
            terminal
        });
        let rows = acp.screen().vt.total_rows().unwrap();
        assert!((5000 + 24..=5000 + 24 + 1024).contains(&rows), "kept {rows} rows");
        assert!(!acp.text().contains("line 100\n"), "line 100 is older than 5,000 lines");
        assert!(acp.window_bytes(&mut 0).is_empty());

        let rows = page.screen().vt.total_rows().unwrap();
        assert!(rows <= 24 + 1024, "kept {rows} rows");
        let raw = String::from_utf8(page.window_bytes(&mut 0)).unwrap();
        assert!(raw.contains("line 1\r\n") && raw.contains("line 6000\r\n"));
        acp.remove();
        page.remove();
    }

    #[test]
    fn scrollback_on_disk_stays_within_8_mib() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut scrollback = Scrollback::open(dir, "big");
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..(3 * SCROLLBACK_BYTES / chunk.len() as u64) {
            scrollback.append(&chunk);
        }
        let on_disk: u64 = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().metadata().unwrap().len()).sum();
        assert!(on_disk <= SCROLLBACK_BYTES, "{on_disk} bytes on disk");
        assert!(on_disk >= SCROLLBACK_BYTES / 2, "the newest output stays");
    }

    #[test]
    fn a_restored_scrollback_ends_with_a_mark_and_goes_with_its_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert!(Scrollback::open(dir, "shell-1").restore().is_empty(), "a new terminal has nothing to restore");
        let mut first = Scrollback::open(dir, "shell-1");
        first.append(b"\x1b[?1049h\x1b[?1000hvim was open");
        Scrollback::open(dir, "shell-2").append(b"closed");
        let restored = String::from_utf8(Scrollback::open(dir, "shell-1").restore()).unwrap();
        assert!(restored.starts_with("\x1b[?1049h\x1b[?1000hvim was open\x1b7\x1b[?1049l"), "{restored:?}");
        assert!(restored.contains("Restored after a restart"));
        assert_eq!(String::from_utf8(first.read()).unwrap(), restored, "the mark is kept for the next restart");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(dir.join("shell-1.log")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        forget_scrollback(dir, &["shell-1".into()]).unwrap();
        let left: Vec<_> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, ["shell-1.log"]);
        forget_scrollback(&dir.join("missing"), &[]).unwrap();
    }

    #[test]
    fn a_hooked_stop_is_one_working_to_idle_transition() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let terminal = spawn(&cwd, "hooked", &long_running(), &[], false).unwrap();
        let line = |state: &str, token: &str| format!("{{\"state\":\"{state}\",\"terminal\":\"{}\",\"token\":\"{token}\"}}\n", terminal.id);
        let send = |lines: String| {
            let (mut writer, reader) = crate::local_socket::pair();
            writer.write_all(lines.as_bytes()).unwrap();
            drop(writer);
            read_hooks(reader, &|_, _, _| {}, &|_, _, _| false, &|_| Err("no window".into()))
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
        terminal.remove();
    }

    #[test]
    fn the_title_spinner_is_the_fallback_activity() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let terminal = spawn(&cwd, "titled", &["sleep".to_string(), "30".to_string()], &[], false).unwrap();
        terminal.ingest("\x1b]0;\u{280b} Thinking\x07".as_bytes());
        assert_eq!(terminal.activity(), Activity::Working);
        terminal.ingest(b"\x1b]0;claude\x07");
        assert_eq!(terminal.activity(), Activity::Done);
        terminal.remove();
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_watch_an_acp_terminal_and_kill_cancels_the_watch() {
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
            terminal.remove();
        }
        rpc.kill();
        other.kill();
    }

    #[test]
    fn acp_terminal_requests_run_a_command_on_a_pty() {
        let (rpc, stdout) = Rpc::spawn(&["cat".into()], ".", &[]).unwrap();
        let rpc = Arc::new(rpc);
        let mut answers = BufReader::new(stdout).lines();
        let mut ask = |id: u64, method: &str, params: Value| {
            assert!(acp(&rpc, ".", &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})));
            serde_json::from_str::<Value>(&answers.next().unwrap().unwrap()).unwrap()
        };
        let cwd = std::env::temp_dir();
        let created = ask(1, "terminal/create", json!({"sessionId": "s", "command": "sh", "args": ["-c", "test -t 1 && echo on a tty; echo $PAGER; exit 3"], "cwd": cwd, "outputByteLimit": 1000}));
        let id = created["result"]["terminalId"].as_str().unwrap().to_string();
        let exited = ask(2, "terminal/wait_for_exit", json!({"sessionId": "s", "terminalId": id}));
        assert_eq!(exited["result"]["exitCode"], 3);
        // The reader takes in all output before it records the exit, so the output is complete now.
        let output = ask(3, "terminal/output", json!({"sessionId": "s", "terminalId": id}));
        assert_eq!(output["result"]["output"].as_str().unwrap().trim(), "on a tty\ncat");
        assert_eq!((output["result"]["truncated"].as_bool(), output["result"]["exitStatus"]["exitCode"].as_u64()), (Some(false), Some(3)));
        ask(5, "terminal/release", json!({"sessionId": "s", "terminalId": id}));
        assert!(find(&id).is_none());
        assert!(!acp(&rpc, ".", &json!({"jsonrpc": "2.0", "id": 6, "method": "fs/read_text_file", "params": {}})));
        rpc.kill();
    }

    #[test]
    fn a_detached_terminal_keeps_its_process() {
        let cwd = std::env::temp_dir().join("detached").to_string_lossy().into_owned();
        let terminal = spawn(&cwd, "detached", &["sleep".to_string(), "30".to_string()], &[], false).unwrap();
        let id = terminal.id.clone();
        drop(terminal);
        std::thread::sleep(Duration::from_millis(100));
        let kept = find(&id).expect("the registry keeps the terminal");
        assert!(kept.exit_status().is_none(), "no pane holds it, and its process still runs");
        kept.remove();
        until("the process to end", || kept.exit_status().is_some());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_last_chunk_after_the_terminal_is_forgotten_still_reaps_its_child() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let script = "trap '' HUP; stty -echo; echo ready; read -r line; sleep 0.1; echo last";
        let terminal = spawn(&cwd, "ade-t3-late-output", &["/bin/sh".into(), "-c".into(), script.into()], &[], false).unwrap();
        until("the child to set its hangup handler", || terminal.ingested() > 0);
        let pid = terminal.master.lock().unwrap().process_group_leader().unwrap();
        terminal.write(b"finish\n");
        terminal.remove();
        drop(terminal);
        let started = Instant::now();
        // SAFETY: signal zero checks whether our child still exists, without sending a signal.
        while unsafe { libc::kill(pid, 0) } == 0 {
            if started.elapsed() > Duration::from_secs(3) {
                // SAFETY: clean up a zombie from this test before reporting the failure.
                let result = unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
                panic!("terminal reader did not reap {pid}, waitpid returned {result}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_key_waits_for_its_echo_and_no_longer_than_the_limit() {
        let cwd = std::env::temp_dir().join("echo-wait").to_string_lossy().into_owned();
        let echoing = spawn(&cwd, "echoing", &["cat".to_string()], &[], false).unwrap();
        let quiet = spawn(&cwd, "quiet", &["sh".into(), "-c".into(), "stty -echo; echo ready; exec cat > /dev/null".into()], &[], false).unwrap();
        // Not the first output: a Windows console sends its own before the shell has started.
        until("the shell to turn echo off", || quiet.text().contains("ready"));
        std::thread::sleep(Duration::from_millis(100));
        let limit = Duration::from_millis(200);

        let seen = echoing.ingested();
        let started = Instant::now();
        echoing.write(b"x");
        echoing.wait_for_output(seen, limit);
        assert!(echoing.ingested() > seen && started.elapsed() < limit, "the echo ends the wait, after {:?}", started.elapsed());

        let seen = quiet.ingested();
        let started = Instant::now();
        quiet.write(b"x");
        quiet.wait_for_output(seen, limit);
        assert_eq!(quiet.ingested(), seen);
        assert!((limit..limit * 2).contains(&started.elapsed()), "without an echo it waits the limit, took {:?}", started.elapsed());
        echoing.remove();
        quiet.remove();
    }

    #[test]
    fn output_keeps_its_end_within_the_limit() {
        assert_eq!(tail("abcdef".into(), 10), ("abcdef".into(), false));
        assert_eq!(tail("abcdef".into(), 3), ("def".into(), true));
        assert_eq!(tail("aé".into(), 1), ("".into(), true));
    }
}
