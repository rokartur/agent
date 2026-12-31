//! The terminals paired devices have open. A terminal belongs to the device that opened it and to one session: no
//! other device and no window of the app sees it or types into it. It is the owner's login shell in the session's
//! folder, so a device names nothing but the session and the size of its screen.
//!
//! A terminal ends when its shell does, when its device closes it, when the owner ends it at the computer, when the
//! pairing of its device ends, when client access or terminals go off, when its session stops qualifying, and when
//! its device has not asked about it for `IDLE_LIFE_MS`. Each of these hangs up the shell before it returns.
//!
//! The PTY is behind `Spawn`, so a test scripts the program. `pty.rs` is the real one.

use std::collections::{BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::buffer::{Kept, Read};
use super::policy::{ENDED_LIFE_MS, Gone, IDLE_LIFE_MS, KEPT_BYTES, Limit, MAX_PENDING_BYTES, MAX_PER_CLIENT, MAX_RUNNING, MAX_STREAMS, Refusal};

/// The most output one step of a stream carries: a phone draws it before it takes the next.
const PIECE: usize = 48 * 1024;

/// A started shell: where its keys go, and the handle that holds it.
pub struct Shell {
    pub input: Box<dyn Write + Send>,
    pub control: Box<dyn Control>,
}

/// The handle of a running shell. Dropping it hangs the shell up.
pub trait Control: Send {
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String>;
}

pub trait Spawn: Send + Sync {
    /// Starts the owner's login shell in `folder` on a PTY of `cols` by `rows`. What it writes, and how it ends, go
    /// to `sink`.
    fn spawn(&self, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String>;
}

/// Where a shell's reader puts what the program writes, and how it ended.
#[derive(Clone)]
pub struct Sink(Arc<Terminal>);

impl Sink {
    pub fn output(&self, bytes: &[u8]) {
        let mut state = self.0.state.lock().unwrap();
        if state.how.is_some() || state.gone.is_some() {
            return;
        }
        state.kept.push(bytes);
        drop(state);
        self.0.news.notify_all();
    }

    /// The shell ended by itself: "Exited with code 0.".
    pub fn ended(&self, how: String) {
        self.0.finish(how);
    }
}

/// The device that asks: the id of its pairing, and the name the owner gave it.
#[derive(Clone, Copy, Debug)]
pub struct Owner<'a> {
    pub id: &'a str,
    pub label: &'a str,
}

/// A terminal as its device hears of it. `folder` is the folder's name: where it is on the computer stays there.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Summary {
    pub terminal: String,
    pub session: String,
    pub label: String,
    pub folder: String,
    /// `running` or `exited`.
    pub status: &'static str,
    /// How the shell ended, once it has.
    pub how: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub created: u64,
    /// The count of output so far.
    pub seq: u64,
}

/// A terminal as the owner's list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub terminal: String,
    /// The id of the pairing, and the name the owner gave the device.
    pub client: String,
    pub device: String,
    pub session: String,
    pub label: String,
    /// The whole path: the owner's own.
    pub folder: String,
    /// How the shell ended, once it has.
    pub how: Option<String>,
    pub created: u64,
    /// When its device last asked about it.
    pub active: u64,
    /// How many screens show it now.
    pub streams: usize,
}

/// The first word of a stream: where the terminal is, and whether the device's screen leads up to it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Hello {
    pub terminal: String,
    pub status: &'static str,
    pub how: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// The count the output that follows starts after.
    pub seq: u64,
    /// The device clears its screen first: what it shows does not lead up to `seq`.
    pub reset: bool,
}

/// What a stream says next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// What the program wrote; `seq` is the count after it.
    Output { seq: u64, bytes: Vec<u8> },
    /// The device clears its screen and goes on from `seq`: the kept output was cleared, or ran past this stream.
    Cleared { seq: u64 },
    /// The shell ended, after its last output.
    Exited { seq: u64, how: String },
    /// The terminal went away.
    Closed(Gone),
    /// Nothing happened within the wait.
    Quiet,
}

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;
/// A new terminal's id: 32 hex digits no device can guess.
pub type Ids = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;
/// Tells the owner's list that it changed.
pub type Changed = Arc<dyn Fn() + Send + Sync>;

struct Terminal {
    id: String,
    client: String,
    device: String,
    session: String,
    folder: PathBuf,
    /// Its place among the terminals its device opened for the session: "Terminal 2".
    number: usize,
    created: u64,
    state: Mutex<State>,
    /// Wakes the streams: output, a clear, the end.
    news: Condvar,
    input: Mutex<Input>,
    /// Wakes the thread that types into the shell.
    typed: Condvar,
    now: Clock,
    changed: Changed,
}

struct State {
    kept: Kept,
    cols: u16,
    rows: u16,
    /// There while the shell runs.
    control: Option<Box<dyn Control>>,
    /// How the shell ended, and when.
    how: Option<String>,
    ended: u64,
    /// Why the terminal went away, once it has.
    gone: Option<Gone>,
    streams: usize,
    active: u64,
}

/// What was typed and the shell has not taken yet. The thread that writes it holds no lock while it writes, so a
/// program that does not read stops neither a request nor the end of the terminal.
struct Input {
    queue: VecDeque<Vec<u8>>,
    /// Bytes in the queue and in the write under way.
    bytes: usize,
    open: bool,
}

impl Terminal {
    fn running(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.how.is_none() && state.gone.is_none()
    }

    fn label(&self) -> String {
        format!("Terminal {}", self.number)
    }

    fn summary(&self) -> Summary {
        let state = self.state.lock().unwrap();
        Summary {
            terminal: self.id.clone(),
            session: self.session.clone(),
            label: self.label(),
            folder: self.folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            status: status(&state),
            how: state.how.clone(),
            cols: state.cols,
            rows: state.rows,
            created: self.created,
            seq: state.kept.end(),
        }
    }

    fn row(&self) -> Row {
        let state = self.state.lock().unwrap();
        Row {
            terminal: self.id.clone(),
            client: self.client.clone(),
            device: self.device.clone(),
            session: self.session.clone(),
            label: self.label(),
            folder: self.folder.display().to_string(),
            how: state.how.clone(),
            created: self.created,
            active: state.active,
            streams: state.streams,
        }
    }

    /// Its device asked about it.
    fn touch(&self) {
        self.state.lock().unwrap().active = (self.now)();
    }

    /// The shell ended by itself. The terminal stays listed, for its last output.
    fn finish(&self, how: String) {
        // Before the end is told: a device that heard it must not have what it types next accepted and lost.
        self.shut_input();
        let control = {
            let mut state = self.state.lock().unwrap();
            if state.how.is_some() || state.gone.is_some() {
                return;
            }
            state.how = Some(how);
            state.ended = (self.now)();
            state.control.take()
        };
        drop(control);
        self.news.notify_all();
        (self.changed)();
    }

    /// The terminal goes away: its shell is hung up, its output forgotten, and its streams hear why.
    fn leave(&self, why: Gone) {
        let control = {
            let mut state = self.state.lock().unwrap();
            if state.gone.is_some() {
                return;
            }
            state.gone = Some(why);
            state.kept = Kept::new(0);
            state.control.take()
        };
        drop(control);
        self.shut_input();
        self.news.notify_all();
    }

    fn shut_input(&self) {
        let mut input = self.input.lock().unwrap();
        input.open = false;
        input.queue.clear();
        input.bytes = 0;
        drop(input);
        self.typed.notify_all();
    }

    /// Whether the terminal is past its time at `now`.
    fn expired(&self, now: u64) -> bool {
        let state = self.state.lock().unwrap();
        match state.how {
            Some(_) => now.saturating_sub(state.ended) >= ENDED_LIFE_MS,
            None => state.streams == 0 && now.saturating_sub(state.active) >= IDLE_LIFE_MS,
        }
    }
}

fn status(state: &State) -> &'static str {
    if state.how.is_some() { "exited" } else { "running" }
}

/// Writes what was typed into the shell, in order, until the terminal ends or the shell stops taking it.
fn type_into(terminal: Arc<Terminal>, mut shell: Box<dyn Write + Send>) {
    loop {
        let chunk = {
            let mut input = terminal.input.lock().unwrap();
            loop {
                if !input.open {
                    return;
                }
                if let Some(chunk) = input.queue.pop_front() {
                    break chunk;
                }
                input = terminal.typed.wait(input).unwrap();
            }
        };
        let wrote = shell.write_all(&chunk).and_then(|()| shell.flush());
        let mut input = terminal.input.lock().unwrap();
        input.bytes = input.bytes.saturating_sub(chunk.len());
        if wrote.is_err() {
            input.open = false;
            input.queue.clear();
            input.bytes = 0;
            return;
        }
    }
}

/// One stream of a terminal's output. Dropping it leaves the terminal.
pub struct Follower {
    terminal: Arc<Terminal>,
    /// The count of output this stream has sent.
    seen: u64,
    /// The end of the shell was said.
    told: bool,
}

impl Follower {
    /// What the stream says next, waiting up to `wait` for it.
    pub fn next(&mut self, wait: Duration) -> Step {
        let until = Instant::now() + wait;
        let mut state = self.terminal.state.lock().unwrap();
        loop {
            if let Some(gone) = state.gone {
                return Step::Closed(gone);
            }
            match state.kept.read(self.seen, PIECE) {
                Read::Lost => {
                    self.seen = state.kept.enter(None).0;
                    return Step::Cleared { seq: self.seen };
                }
                Read::Bytes(bytes) if !bytes.is_empty() => {
                    self.seen += bytes.len() as u64;
                    return Step::Output { seq: self.seen, bytes };
                }
                Read::Bytes(_) => {}
            }
            if !self.told
                && let Some(how) = &state.how
            {
                self.told = true;
                return Step::Exited { seq: self.seen, how: how.clone() };
            }
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else {
                return Step::Quiet;
            };
            state = self.terminal.news.wait_timeout(state, left).unwrap().0;
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        let mut state = self.terminal.state.lock().unwrap();
        state.streams = state.streams.saturating_sub(1);
        drop(state);
        (self.terminal.changed)();
    }
}

pub struct Registry {
    spawn: Arc<dyn Spawn>,
    now: Clock,
    ids: Ids,
    changed: Changed,
    /// Oldest first.
    terminals: Mutex<Vec<Arc<Terminal>>>,
}

impl Registry {
    pub fn new(spawn: Arc<dyn Spawn>, now: Clock, ids: Ids, changed: Changed) -> Registry {
        Registry { spawn, now, ids, changed, terminals: Mutex::new(Vec::new()) }
    }

    /// Starts the login shell in `folder` as a terminal of `session` that belongs to `owner`.
    pub fn open(&self, owner: Owner<'_>, session: &str, folder: &Path, cols: u16, rows: u16) -> Result<Summary, Refusal> {
        let id = (self.ids)().map_err(Refusal::Unavailable)?;
        let now = (self.now)();
        // The place is taken before the shell starts, so two requests at once cannot both pass the limit.
        let terminal = {
            let mut list = self.terminals.lock().unwrap();
            if list.iter().filter(|each| each.client == owner.id && each.running()).count() >= MAX_PER_CLIENT {
                return Err(Refusal::TooMany(Limit::Device));
            }
            if list.iter().filter(|each| each.running()).count() >= MAX_RUNNING {
                return Err(Refusal::TooMany(Limit::Computer));
            }
            let number = 1 + list.iter().filter(|each| each.client == owner.id && each.session == session).map(|each| each.number).max().unwrap_or(0);
            let terminal = Arc::new(Terminal {
                id,
                client: owner.id.to_string(),
                device: owner.label.to_string(),
                session: session.to_string(),
                folder: folder.to_path_buf(),
                number,
                created: now,
                state: Mutex::new(State { kept: Kept::new(KEPT_BYTES), cols, rows, control: None, how: None, ended: 0, gone: None, streams: 0, active: now }),
                news: Condvar::new(),
                input: Mutex::new(Input { queue: VecDeque::new(), bytes: 0, open: true }),
                typed: Condvar::new(),
                now: self.now.clone(),
                changed: self.changed.clone(),
            });
            list.push(terminal.clone());
            terminal
        };
        let started = self.spawn.spawn(folder, cols, rows, Sink(terminal.clone())).and_then(|shell| {
            let typist = terminal.clone();
            let Shell { input, control } = shell;
            std::thread::Builder::new().name("device-terminal-keys".into()).spawn(move || type_into(typist, input)).map_err(|error| error.to_string())?;
            Ok(control)
        });
        let control = match started {
            Ok(control) => control,
            Err(reason) => {
                // Nothing of a terminal that never started stays: not its place, not its number.
                self.terminals.lock().unwrap().retain(|each| !Arc::ptr_eq(each, &terminal));
                terminal.leave(Gone::Closed);
                return Err(Refusal::Unavailable(reason));
            }
        };
        {
            let mut state = terminal.state.lock().unwrap();
            // A shell that ended, or a terminal taken away, while it started: dropping the handle hangs up.
            if state.how.is_none() && state.gone.is_none() {
                state.control = Some(control);
            }
        }
        (self.changed)();
        Ok(terminal.summary())
    }

    /// The terminals `client` has for `session`, oldest first.
    pub fn list(&self, client: &str, session: &str) -> Vec<Summary> {
        self.terminals.lock().unwrap().iter().filter(|each| each.client == client && each.session == session).map(|each| each.summary()).collect()
    }

    /// The session terminal `id` of `client` is for.
    pub fn session_of(&self, client: &str, id: &str) -> Result<String, Refusal> {
        self.find(client, id).map(|terminal| terminal.session.clone())
    }

    /// Types `data` into the shell. It is queued here: a program that does not read never holds the request.
    pub fn write(&self, client: &str, id: &str, data: &[u8]) -> Result<(), Refusal> {
        let terminal = self.find(client, id)?;
        terminal.touch();
        let mut input = terminal.input.lock().unwrap();
        if !input.open {
            return Err(Refusal::Over);
        }
        if input.bytes + data.len() > MAX_PENDING_BYTES {
            return Err(Refusal::Full);
        }
        input.bytes += data.len();
        input.queue.push_back(data.to_vec());
        drop(input);
        terminal.typed.notify_one();
        Ok(())
    }

    pub fn resize(&self, client: &str, id: &str, cols: u16, rows: u16) -> Result<(), Refusal> {
        let terminal = self.find(client, id)?;
        terminal.touch();
        let mut state = terminal.state.lock().unwrap();
        let Some(control) = state.control.as_mut() else {
            return Err(Refusal::Over);
        };
        control.resize(cols, rows).map_err(Refusal::Unresized)?;
        state.cols = cols;
        state.rows = rows;
        Ok(())
    }

    /// Forgets the kept output. The open streams clear their screens.
    pub fn clear(&self, client: &str, id: &str) -> Result<(), Refusal> {
        let terminal = self.find(client, id)?;
        terminal.touch();
        terminal.state.lock().unwrap().kept.clear();
        terminal.news.notify_all();
        Ok(())
    }

    pub fn close(&self, client: &str, id: &str) -> Result<(), Refusal> {
        match self.take(|each| each.id == id && each.client == client, Gone::Closed) {
            0 => Err(Refusal::NoTerminal),
            _ => Ok(()),
        }
    }

    /// A stream of terminal `id` for a device that has seen `seen` bytes of its output.
    pub fn follow(&self, client: &str, id: &str, seen: Option<u64>) -> Result<(Follower, Hello), Refusal> {
        let terminal = self.find(client, id)?;
        let hello = {
            let mut state = terminal.state.lock().unwrap();
            if state.gone.is_some() {
                return Err(Refusal::NoTerminal);
            }
            state.active = (self.now)();
            if state.streams >= MAX_STREAMS {
                return Err(Refusal::Streams);
            }
            state.streams += 1;
            let (seq, reset) = state.kept.enter(seen);
            Hello { terminal: terminal.id.clone(), status: status(&state), how: state.how.clone(), cols: state.cols, rows: state.rows, seq, reset }
        };
        (self.changed)();
        Ok((Follower { seen: hello.seq, told: false, terminal }, hello))
    }

    /// The pairing of `client` ended: its terminals go now. Safe to say twice, and of a device that has none.
    pub fn drop_client(&self, client: &str, why: Gone) -> usize {
        self.take(|each| each.client == client, why)
    }

    pub fn drop_session(&self, session: &str, why: Gone) -> usize {
        self.take(|each| each.session == session, why)
    }

    /// The owner ends terminal `id` at the computer.
    pub fn end(&self, id: &str) -> bool {
        self.take(|each| each.id == id, Gone::Ended) > 0
    }

    /// Every terminal goes: the owner ended them all, or client access or terminals went off.
    pub fn end_all(&self, why: Gone) -> usize {
        self.take(|_| true, why)
    }

    /// Ends what is past its time and what belongs to a session `eligible` no longer lets have a terminal. Answers
    /// how many went.
    pub fn sweep(&self, eligible: &dyn Fn(&str) -> bool) -> usize {
        // The sessions are asked about without the list held: the answer reads the app's store.
        let sessions: BTreeSet<String> = self.terminals.lock().unwrap().iter().map(|each| each.session.clone()).collect();
        let lost: BTreeSet<String> = sessions.into_iter().filter(|session| !eligible(session)).collect();
        let now = (self.now)();
        self.take(|each| lost.contains(&each.session), Gone::Session) + self.take(|each| each.expired(now), Gone::Expired)
    }

    /// Every terminal, for the owner's list.
    pub fn view(&self) -> Vec<Row> {
        self.terminals.lock().unwrap().iter().map(|each| each.row()).collect()
    }

    /// Terminal `id` when it is `client`'s. Another device's is as missing as one that never was.
    fn find(&self, client: &str, id: &str) -> Result<Arc<Terminal>, Refusal> {
        self.terminals.lock().unwrap().iter().find(|each| each.id == id && each.client == client).cloned().ok_or(Refusal::NoTerminal)
    }

    /// Takes the terminals `pick` names off the list and ends them for `why`.
    fn take(&self, pick: impl Fn(&Terminal) -> bool, why: Gone) -> usize {
        let taken: Vec<Arc<Terminal>> = {
            let mut list = self.terminals.lock().unwrap();
            let (taken, kept) = std::mem::take(&mut *list).into_iter().partition(|each| pick(each));
            *list = kept;
            taken
        };
        for terminal in &taken {
            terminal.leave(why);
        }
        if !taken.is_empty() {
            (self.changed)();
        }
        taken.len()
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        self.end_all(Gone::Stopped);
    }
}
