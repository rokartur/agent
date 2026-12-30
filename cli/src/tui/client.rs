//! The terminal side of an attached session: forwards key, mouse and resize events, writes the frames it gets back.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossterm::event;
use crossterm::terminal;
use serde_json::{Value, json};

use super::{console, wire};
use crate::image;

/// How long the key reader waits for an event before it checks whether the session let go of this terminal.
const INPUT_POLL: Duration = Duration::from_millis(50);

/// How a session lets go of this terminal.
#[derive(Debug, PartialEq)]
pub enum Ending {
    /// The text to print after leaving the screen.
    Exit(String),
    /// /env picked this environment: the terminal starts a new session there.
    Switch { environment: String, private: bool },
    /// /attach picked another running session, by its server's pid on the same computer as this one.
    Attach(u32),
    /// 0.1.113's sidebar picked a session on another computer than the session's, which names that computer
    /// `environment`. `from` is the server this terminal showed, to return to when the other one cannot be reached.
    Goto { environment: String, target: Target, from: Option<u32> },
    /// The connection closed, failed or went silent with no goodbye: the server crashed or dropped this terminal for
    /// not reading, or the network to its computer went. Carries the pid of the session server the client can reattach
    /// to, once it named it.
    Lost(Option<u32>),
}

#[derive(Debug, PartialEq)]
pub enum Target {
    /// A running session, by its id.
    Session(String),
    /// A new session in this directory.
    New(String),
    /// A saved session no server runs, resumed in its directory.
    Resume { id: String, cwd: String },
}

/// The alternate screen attached sessions draw on, kept over /env and reconnects; dropping it gives the terminal back.
pub struct Fullscreen;

impl Fullscreen {
    pub fn enter() -> Result<Self, String> {
        super::enter(&mut std::io::stdout()).map_err(|e| format!("Cannot set up the terminal: {e}"))?;
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            super::leave(&mut std::io::stdout());
            previous_hook(info);
        }));
        Ok(Self)
    }
}

impl Drop for Fullscreen {
    fn drop(&mut self) {
        super::leave(&mut std::io::stdout());
    }
}

/// Shows the session the server on the other end of `reader` and `sender` runs, until it lets go of this terminal.
pub fn attach(reader: impl Read, sender: impl Write + Send + 'static, place: &wire::Place) -> Result<Ending, String> {
    let size = terminal::size().map_err(|e| format!("Cannot read the terminal size: {e}"))?;
    // The key reader and the answers to the server's requests both write lines.
    let sender = Arc::new(Mutex::new(sender));
    let clipboard = own_clipboard(cfg!(any(target_os = "macos", windows)), over_ssh(), std::env::var_os("WAYLAND_DISPLAY").is_some(), std::env::var("DISPLAY").ok().as_deref());
    let hello = wire::hello(size, place, light_background(), measure_ambiguous_wide(), clipboard, super::motion::preferred());
    writeln!(sender.lock().unwrap(), "{hello}").map_err(|e| format!("Cannot reach the session: {e}"))?;
    // Stops with the session, so after /env or a reconnect the next reader is the only one taking keys from the terminal.
    let stop = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let key_lock = Arc::new(Mutex::new(()));
    let keys = std::thread::spawn({
        let (stop, paused, key_lock, sender) = (stop.clone(), paused.clone(), key_lock.clone(), sender.clone());
        move || {
            while !stop.load(Ordering::Relaxed) {
                if paused.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let _guard = key_lock.lock().unwrap();
                if paused.load(Ordering::Acquire) {
                    continue;
                }
                if !console::poll(INPUT_POLL).unwrap_or(false) {
                    continue;
                }
                let Ok(burst) = read_burst() else { return };
                // The system may have switched to light or dark while another window had focus. Asked under the lock: an
                // editor that got the terminal meanwhile would read the answer.
                let light = if burst.contains(&event::Event::FocusGained) { light_background() } else { None };
                drop(_guard);
                let mut lines: String = typed_paste(burst).iter().filter_map(input_message).map(|message| format!("{message}\n")).collect();
                if let Some(light) = light {
                    lines.push_str(&format!("{}\n", json!({"light": light})));
                }
                if sender.lock().unwrap().write_all(lines.as_bytes()).is_err() {
                    return;
                }
            }
        }
    });
    let (silent_pastes, requests) = mpsc::channel();
    // Weak, so a slow clipboard never keeps a finished connection open.
    let answers = Arc::downgrade(&sender);
    std::thread::spawn(move || {
        newest_only(&requests, |request| {
            if let Some(answer) = serve_request(request)
                && let Some(sender) = answers.upgrade()
            {
                let _ = writeln!(sender.lock().unwrap(), "{answer}");
            }
        })
    });
    let ending = show(BufReader::new(reader), &mut std::io::stdout(), |request| {
        let answer = if request["suspend"] == true {
            suspend_terminal(&paused, &key_lock)
        } else if request["edit"].is_object() {
            edit_in_external_editor(&paused, &key_lock, &request["edit"])
        } else if let Some(text) = request["dump_scrollback"].as_str() {
            dump_to_scrollback(&paused, &key_lock, text)
        } else if let Some(uri) = request["open_file"].as_str() {
            open_local_file(&paused, &key_lock, uri)
        } else if let Some(path) = request["reveal"].as_str() {
            if place.environment != crate::tailnet::LOCAL {
                json!({"failed": format!("{path} is on {}", place.environment)})
            } else {
                // Off this thread: xdg-open can last as long as the file manager's window.
                let (path, select, answers) = (path.to_string(), request["select"] == true, Arc::downgrade(&sender));
                std::thread::spawn(move || {
                    if let Err(error) = reveal(&path, select)
                        && let Some(sender) = answers.upgrade()
                    {
                        let _ = writeln!(sender.lock().unwrap(), "{}", json!({"failed": error}));
                    }
                });
                return;
            }
        } else if let Some(name) = request["forget"].as_str() {
            crate::home().and_then(|home| forget_environment(&home, name, &place.environment)).unwrap_or_else(|error| json!({"failed": error}))
        } else if request["paste_image"] == true && !request["silent"].is_null() {
            // Off this thread, which draws the frames.
            let _ = silent_pastes.send(request.clone());
            return;
        } else {
            match serve_request(request) {
                Some(answer) => answer,
                None => return,
            }
        };
        // A failed write means the connection is gone; reading it then ends the session.
        let _ = writeln!(sender.lock().unwrap(), "{answer}");
    });
    stop.store(true, Ordering::Relaxed);
    let _ = keys.join();
    ending
}

/// Temporarily leaves raw mode and the alternate screen while the key reader is paused, runs `body`, and re-enters.
fn with_terminal_suspended<T>(paused: &AtomicBool, key_lock: &Mutex<()>, body: impl FnOnce() -> T) -> T {
    paused.store(true, Ordering::Release);
    let _guard = key_lock.lock().unwrap();
    super::leave(&mut std::io::stdout());
    let result = body();
    let _ = super::enter(&mut std::io::stdout());
    paused.store(false, Ordering::Release);
    result
}

#[cfg(unix)]
fn suspend_terminal(paused: &AtomicBool, key_lock: &Mutex<()>) -> Value {
    with_terminal_suspended(paused, key_lock, || {
        // SAFETY: SIGTSTP suspends only this terminal client process; the session server keeps running.
        unsafe { libc::raise(libc::SIGTSTP) };
    });
    json!({"redraw": true})
}

#[cfg(not(unix))]
fn suspend_terminal(_paused: &AtomicBool, _key_lock: &Mutex<()>) -> Value {
    json!({"redraw": true})
}

fn dump_to_scrollback(paused: &AtomicBool, key_lock: &Mutex<()>, text: &str) -> Value {
    with_terminal_suspended(paused, key_lock, || {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "\n{text}\n");
        let _ = out.flush();
    });
    json!({"redraw": true})
}

/// Routes a clicked `file://` URI to the editor (with optional line number), desktop default app, or file manager.
fn open_local_file(paused: &AtomicBool, key_lock: &Mutex<()>, uri: &str) -> Value {
    use super::file_links::{FileRoute, route_file_link};
    let route = match route_file_link(uri) {
        Ok(route) => route,
        Err(error) => return json!({"failed": error}),
    };
    let target_path = match &route {
        FileRoute::Editor { path, .. } | FileRoute::Desktop(path) | FileRoute::Reveal(path) => path,
    };
    if !target_path.exists() {
        return json!({"failed": format!("File no longer exists: {}", target_path.display())});
    }
    match route {
        FileRoute::Editor { path, line } => {
            let Some((program, mut args)) = resolve_editor_command() else {
                return json!({"failed": "No editor found. Set VISUAL or EDITOR."});
            };
            if let Some(n) = line {
                let base = Path::new(&program).file_name().and_then(|s| s.to_str()).unwrap_or(&program).to_ascii_lowercase();
                if matches!(base.as_str(), "code" | "code.cmd" | "cursor" | "windsurf") {
                    args.push("--goto".into());
                    let target = format!("{}:{n}", path.display());
                    let res = with_terminal_suspended(paused, key_lock, || run_editor_on_file(&program, &args, Path::new(&target)));
                    return match res {
                        Ok(_) => json!({"redraw": true}),
                        Err(e) => json!({"failed": e}),
                    };
                }
                args.push(format!("+{n}"));
            }
            let res = with_terminal_suspended(paused, key_lock, || run_editor_on_file(&program, &args, &path));
            match res {
                Ok(_) => json!({"redraw": true}),
                Err(e) => json!({"failed": e}),
            }
        }
        FileRoute::Desktop(path) => match open_desktop_path(&path) {
            Ok(()) => json!({"redraw": true}),
            Err(e) => json!({"failed": e}),
        },
        FileRoute::Reveal(path) => match reveal(&path.display().to_string(), true) {
            Ok(()) => json!({"redraw": true}),
            Err(e) => json!({"failed": e}),
        },
    }
}

fn open_desktop_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = crate::process::command("open").arg(path).status();
    #[cfg(windows)]
    let status = crate::process::command("cmd").args(["/c", "start", ""]).arg(path).status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let status = crate::process::command("xdg-open").arg(path).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("Cannot open {}: opener exited with {s}.", path.display())),
        Err(e) => Err(format!("Cannot open {}: {e}", path.display())),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Desktop {
    Mac,
    Windows,
    Wsl,
    Linux,
}

/// The programs that open `path` in the file manager, tried in this order; with `select`, in its folder with `path` selected.
fn reveal_commands(desktop: Desktop, path: &str, select: bool) -> Vec<(&'static str, Vec<String>)> {
    // `open` starts a folder named X.app.
    let select = select || desktop == Desktop::Mac && Path::new(path).extension().is_some();
    match (desktop, select) {
        (Desktop::Mac, true) => vec![("open", vec!["-R".into(), path.into()])],
        (Desktop::Mac, false) => vec![("open", vec![path.into()])],
        (Desktop::Windows, _) => {
            // git writes its paths with slashes, which explorer reads as options.
            let path = path.replace('/', r"\");
            vec![("explorer.exe", vec![format!(r#"{}"{path}""#, if select { "/select," } else { "" })])]
        }
        (Desktop::Wsl, true) => vec![("explorer.exe", vec![format!("/select,{path}")])],
        (Desktop::Wsl, false) => vec![("explorer.exe", vec![path.into()])],
        (Desktop::Linux, true) => {
            let folder = Path::new(path).parent().map_or(path.into(), |folder| folder.display().to_string());
            let mut commands = vec![("xdg-open", vec![folder])];
            if let Some(uri) = super::file_links::path_to_file_uri(path, None, None) {
                let call = ["--session", "--print-reply", "--reply-timeout=3000", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"];
                commands.insert(0, ("dbus-send", call.into_iter().map(String::from).chain([format!("array:string:{uri}"), "string:".into()]).collect()));
            }
            commands
        }
        (Desktop::Linux, false) => vec![("xdg-open", vec![path.into()])],
    }
}

fn reveal(path: &str, select: bool) -> Result<(), String> {
    let desktop = if cfg!(target_os = "macos") {
        Desktop::Mac
    } else if cfg!(windows) {
        Desktop::Windows
    } else if std::env::var_os("WSL_DISTRO_NAME").is_some() {
        Desktop::Wsl
    } else {
        Desktop::Linux
    };
    let headless = if desktop == Desktop::Linux { std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() } else { over_ssh() };
    if headless {
        return Err(format!("No desktop to show {path} on"));
    }
    let mut path = path.to_string();
    if desktop == Desktop::Wsl {
        let output = crate::process::command("wslpath").args(["-w", &path]).output().map_err(|e| format!("Cannot run wslpath: {e}"))?;
        path = String::from_utf8_lossy(&output.stdout).trim_end().to_string();
    }
    let mut failure = String::new();
    for (program, args) in reveal_commands(desktop, &path, select) {
        let mut command = crate::process::command(program);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut command, args.join(" "));
        #[cfg(not(windows))]
        command.args(args);
        match command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status() {
            // explorer exits with 1 also when its window opened.
            Ok(status) if status.success() || program == "explorer.exe" => return Ok(()),
            Ok(status) => failure = format!("{program} exited with {status}"),
            Err(error) => failure = format!("{program}: {error}"),
        }
    }
    Err(format!("Cannot show {path}: {failure}"))
}

/// Opens either a prompt text (via a private 0600 temp `.md` file) or an existing file path in `$VISUAL`/`$EDITOR`.
fn edit_in_external_editor(paused: &AtomicBool, key_lock: &Mutex<()>, spec: &Value) -> Value {
    let Some((program, args)) = resolve_editor_command() else {
        return json!({"edited": {"error": "No editor found. Set VISUAL or EDITOR (for example `code --wait` or `nano`)."}});
    };
    if let Some(path) = spec["path"].as_str() {
        let target = Path::new(path);
        let outcome = with_terminal_suspended(paused, key_lock, || run_editor_on_file(&program, &args, target));
        return match outcome {
            Ok(_) => json!({"edited": {"path": path}}),
            Err(error) => json!({"edited": {"error": error}}),
        };
    }
    let initial = spec["text"].as_str().unwrap_or_default();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let temp_path = std::env::temp_dir().join(format!("agent-prompt-{}-{stamp}.md", std::process::id()));
    let write_res = crate::process::private_file().create(true).write(true).truncate(true).open(&temp_path).and_then(|mut file| file.write_all(initial.as_bytes()));
    if let Err(error) = write_res {
        return json!({"edited": {"error": format!("Cannot create temporary prompt file: {error}")}});
    }
    let outcome = with_terminal_suspended(paused, key_lock, || run_editor_on_file(&program, &args, &temp_path));
    let read_res = std::fs::read_to_string(&temp_path);
    let _ = std::fs::remove_file(&temp_path);
    if spec["readonly"] == true {
        return match outcome {
            Ok(_) => json!({"redraw": true}),
            Err(error) => json!({"edited": {"error": error}}),
        };
    }
    match (outcome, read_res) {
        (Err(error), _) => json!({"edited": {"error": error}}),
        (Ok(_), Err(error)) => json!({"edited": {"error": format!("Cannot read edited prompt: {error}")}}),
        (Ok(elapsed), Ok(raw)) => {
            let text = raw.replace("\r\n", "\n").replace('\r', "\n");
            let unchanged_fast = text == initial && elapsed < Duration::from_millis(300);
            json!({"edited": {"text": text, "unchanged_fast": unchanged_fast}})
        }
    }
}

fn run_editor_on_file(program: &str, args: &[String], path: &Path) -> Result<Duration, String> {
    let started = Instant::now();
    // The external editor needs the user's foreground terminal, unlike background child processes.
    #[allow(clippy::disallowed_methods)]
    let status = std::process::Command::new(program)
        .args(args)
        .arg(path)
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status()
        .map_err(|error| format!("Cannot launch editor `{program}`: {error}"))?;
    if !status.success() {
        return Err(format!("Editor `{program}` exited with {status}."));
    }
    Ok(started.elapsed())
}

fn resolve_editor_command() -> Option<(String, Vec<String>)> {
    for var in ["VISUAL", "EDITOR"] {
        if let Ok(value) = std::env::var(var)
            && let Some(cmd) = split_editor_command(&value)
        {
            return Some(cmd);
        }
    }
    #[cfg(windows)]
    {
        Some(("notepad.exe".into(), Vec::new()))
    }
    #[cfg(not(windows))]
    {
        default_editor(command_in_path)
    }
}

#[cfg(not(windows))]
fn default_editor(installed: impl Fn(&str) -> bool) -> Option<(String, Vec<String>)> {
    let program = ["code", "nano", "vi"].into_iter().find(|name| installed(name))?;
    Some((program.into(), if program == "code" { vec!["--wait".into()] } else { Vec::new() }))
}

#[cfg(not(windows))]
fn command_in_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

/// Splits an editor command line like `code --wait` or `"C:\Program Files\App\ed.exe" --wait` into `(program, args)`.
fn split_editor_command(raw: &str) -> Option<(String, Vec<String>)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some('\'') => current.push(ch),
            Some('"') => {
                if ch == '\\' && !cfg!(windows) {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else {
                    current.push(ch);
                }
            }
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            None if ch == '\\' && !cfg!(windows) => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    let mut iter = parts.into_iter();
    let program = iter.next()?;
    Some((program, iter.collect()))
}

/// Whether a clipboard read here gives the clipboard of the computer the user pastes on. Over ssh macOS and Windows
/// give the host's. On Linux it is the display's, and over ssh only one `ssh -X` forwards is the user's own: it names a
/// host, as in `localhost:10.0`, where the `:0` of the host's desktop, kept in its tmux, does not. Wayland is not
/// forwarded, and `image::from_clipboard` prefers it.
fn own_clipboard(system_clipboard: bool, over_ssh: bool, wayland: bool, x11: Option<&str>) -> bool {
    match (system_clipboard, over_ssh) {
        (true, _) => !over_ssh,
        (false, false) => wayland || x11.is_some(),
        (false, true) => !wayland && x11.is_some_and(|display| display.find(':').is_some_and(|host| host > 0) && !display.starts_with("unix:")),
    }
}

fn over_ssh() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some()
}

/// Probes whether the terminal renders East-Asian-ambiguous `•` two columns wide by writing `\r•` and reading
/// the cursor column before the key reader starts.
fn measure_ambiguous_wide() -> bool {
    let mut out = std::io::stdout();
    if out.write_all(ambiguous_probe(cfg!(windows))).is_err() || out.flush().is_err() {
        return false;
    }
    let col = read_dsr_column(Duration::from_millis(80));
    let _ = out.write_all(b"\r\x1b[K");
    let _ = out.flush();
    col.is_some_and(|c| c >= 3)
}

/// Windows reads the column through the console API, so the terminal's answer to a DSR query there is never
/// read and shows up as typed text, `[12;2R`.
fn ambiguous_probe(windows: bool) -> &'static [u8] {
    if windows { b"\r\xe2\x80\xa2" } else { b"\r\xe2\x80\xa2\x1b[6n" }
}

#[cfg(unix)]
fn read_dsr_column(timeout: Duration) -> Option<u16> {
    parse_dsr_column(&read_answer(terminal_fd(), timeout, |input| parse_dsr_column(input).is_some()))
}

/// The terminal, also when stdin is a pipe.
#[cfg(unix)]
fn terminal_fd() -> std::os::fd::RawFd {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() { libc::STDIN_FILENO } else { libc::STDOUT_FILENO }
}

/// Reads the terminal until `answered`. Reports sent before the answer, such as the mouse moving, come first in it; a
/// byte at a time leaves the input after it whole for the key reader.
#[cfg(unix)]
fn read_answer(fd: std::os::fd::RawFd, timeout: Duration, answered: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let ms = left.as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: `pfd` points to one valid pollfd struct.
        let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
        // A resize sends SIGWINCH.
        if ready < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if ready <= 0 {
            break;
        }
        // SAFETY: `byte` is a 1-byte buffer.
        let n = unsafe { libc::read(fd, byte.as_mut_ptr().cast(), 1) };
        if n <= 0 {
            break;
        }
        buf.push(byte[0]);
        if answered(&buf) {
            break;
        }
    }
    buf
}

#[cfg(not(unix))]
fn read_dsr_column(_timeout: Duration) -> Option<u16> {
    // Windows console API reports cursor position directly without raw DSR escape parsing.
    crossterm::cursor::position().ok().map(|(col, _)| col + 1)
}

/// Parses `\x1b[<row>;<col>R` and returns the 1-based column number.
#[cfg_attr(not(any(unix, test)), allow(dead_code))]
fn parse_dsr_column(bytes: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(bytes).ok()?;
    let start = text.rfind("\x1b[")?;
    let body = text[start + 2..].strip_suffix('R')?;
    let (_, col) = body.split_once(';')?;
    col.parse().ok()
}

/// Whether the terminal's background is light: its answer to OSC 11, else COLORFGBG; None when neither tells.
/// Runs only between reads of the key reader, so the answer does not reach crossterm as keys.
fn light_background() -> Option<bool> {
    let term = std::env::var("TERM").unwrap_or_else(|_| String::from(if cfg!(windows) { "" } else { "dumb" }));
    // GNU Screen passes OSC 11 on and answers DA1 itself, so the color would come later, as typed text.
    let silent = matches!(term.as_str(), "dumb" | "Eterm" | "screen") || term.starts_with("screen.");
    let answer = if silent { None } else { background_answer(BACKGROUND_QUESTION) };
    match answer.as_deref().and_then(osc11_light) {
        Some(light) => Some(light),
        None => colorfgbg_light(&std::env::var("COLORFGBG").ok()?),
    }
}

/// OSC 11, then DA1: every terminal answers that one, so one without OSC 11 costs no timeout.
const BACKGROUND_QUESTION: &str = "\x1b]11;?\x07\x1b[c";

#[cfg(windows)]
use console::background_answer;

#[cfg(unix)]
fn background_answer(question: &str) -> Option<String> {
    let mut out = std::io::stdout();
    out.write_all(question.as_bytes()).and_then(|()| out.flush()).ok()?;
    Some(String::from_utf8_lossy(&read_answer(terminal_fd(), Duration::from_secs(1), told_attributes)).into_owned())
}

/// Whether `input` ends with the answer to DA1, `ESC [ ? numbers c`.
#[cfg(unix)]
fn told_attributes(input: &[u8]) -> bool {
    input.ends_with(b"c") && input.rsplit(|byte| *byte == 0x1b).next().is_some_and(|last| last.starts_with(b"[?"))
}

/// The color in `ESC ] 11 ; rgb:0c0c/0c0c/0c0c`, with one to four digits a channel, or `rgba:`.
fn osc11_light(answer: &str) -> Option<bool> {
    let (_, color) = answer.split_once("]11;rgb")?.1.split_once(':')?;
    let mut channels = color.split(|ch: char| !ch.is_ascii_hexdigit()).map(|hex| {
        let value = u16::from_str_radix(hex, 16).ok()?;
        Some(f32::from(value) / (16f32.powi(hex.len() as i32) - 1.0))
    });
    let (red, green, blue) = (channels.next()??, channels.next()??, channels.next()??);
    Some(0.299 * red + 0.587 * green + 0.114 * blue > 0.5)
}

/// rxvt's "fg;bg" or "fg;default;bg": background 7 and 9 to 15 are light.
fn colorfgbg_light(value: &str) -> Option<bool> {
    let background: u8 = value.rsplit(';').next()?.parse().ok()?;
    Some(matches!(background, 7 | 9..=15))
}

/// The next event and, while the last one is a typed character, the events already queued behind it, through the
/// first that is not one.
fn read_burst() -> std::io::Result<Vec<event::Event>> {
    let mut burst = vec![console::read()?];
    while burst.last().and_then(typed_char).is_some() && console::poll(Duration::ZERO).unwrap_or(false) {
        match console::read()? {
            // Windows reports each key's release too; the session ignores releases.
            event::Event::Key(key) if key.kind == event::KeyEventKind::Release => {}
            input => burst.push(input),
        }
    }
    Ok(burst)
}

/// Typed keys that are a paste become that paste; any other burst passes unchanged. VS Code's terminal types a
/// dropped file's path as keys (`sendPath` sends no bracketed paste), and a Windows console read without its raw
/// input types every paste as keys, Enter for each line break, so keys queued behind a line break are a paste and must
/// not send its first line.
fn typed_paste(mut burst: Vec<event::Event>) -> Vec<event::Event> {
    let text: String = burst.iter().map_while(typed_char).collect();
    let line = text.trim_end_matches('\n');
    let paste = if line.contains('\n') {
        text
    } else if image::pasted_path(line).is_some() || image::pasted_video(line).is_some() {
        line.to_string()
    } else {
        return burst;
    };
    burst.splice(..paste.chars().count(), [event::Event::Paste(paste)]);
    burst
}

fn typed_char(input: &event::Event) -> Option<char> {
    let event::Event::Key(key) = input else { return None };
    if key.kind != event::KeyEventKind::Press {
        return None;
    }
    match key.code {
        event::KeyCode::Char(ch) if super::editor::types_text(key) => Some(ch),
        event::KeyCode::Enter if key.modifiers.is_empty() => Some('\n'),
        event::KeyCode::Tab if key.modifiers.is_empty() => Some('\t'),
        _ => None,
    }
}

/// A terminal event as the line that carries it. A dropped image file is read here, since the path names a file on
/// this computer and the session may run on another one.
fn input_message(input: &event::Event) -> Option<Value> {
    let mut message = json!({"input": wire::encode(input)?});
    if let event::Event::Paste(text) = input
        && let Some(path) = image::pasted_path(text)
    {
        message["image"] = wire::image(image::block(&path), Some(&path));
    }
    Some(message)
}

/// Does on this computer what the session asked for, and returns the answer to send back, if any.
fn serve_request(request: &Value) -> Option<Value> {
    let done = if let Some(text) = request["copy"].as_str() {
        return Some(match copy_to_clipboard(text) {
            Ok(()) => json!({"copied": true}),
            Err(error) => json!({"failed": error}),
        });
    } else if let Some(url) = request["open"].as_str() {
        open_in_browser(url, over_ssh())
    } else if request["paste_image"] == true {
        return Some(clipboard_answer(request, image::from_clipboard()));
    } else {
        let raw = request["raw_mouse"].as_bool()?;
        let mut out = std::io::stdout();
        let res = if raw { crossterm::execute!(out, crossterm::event::DisableMouseCapture) } else { crossterm::execute!(out, crossterm::event::EnableMouseCapture) };
        #[cfg(windows)]
        console::keep();
        return res.err().map(|error| json!({"failed": format!("Cannot toggle mouse capture: {error}")}));
    };
    done.err().map(|error| json!({"failed": error}))
}

/// Passes the newest of the `requests` that wait to `read`, one at a time, so a slow clipboard gathers no readers: the
/// session waits only for the image of its latest one.
fn newest_only(requests: &Receiver<Value>, mut read: impl FnMut(&Value)) {
    while let Ok(request) = requests.recv() {
        read(&requests.try_iter().last().unwrap_or(request));
    }
}

/// The `silent` number goes back with the image, so the session can tell a read it no longer wants.
fn clipboard_answer(request: &Value, image: Result<Value, String>) -> Value {
    let mut answer = json!({"image": wire::image(image, None)});
    if !request["silent"].is_null() {
        answer["silent"] = request["silent"].clone();
    }
    answer
}

/// /env in a session on another computer: removes `name` from this computer's `environments` setting, and answers
/// with the place the terminal now sees.
fn forget_environment(home: &Path, name: &str, environment: &str) -> Result<Value, String> {
    let settings = crate::settings::load(home)?;
    let after = crate::settings::Settings { environments: settings.environments.iter().filter(|saved| *saved != name).cloned().collect(), ..settings.clone() };
    crate::settings::save_change(home, &settings, &after)?;
    Ok(json!({"place": {"environment": environment, "environments": crate::tailnet::environments(&after), "saved": after.environments}}))
}

/// Writes the session's frames to `out` and hands its requests to `requests`, until it lets go of this terminal.
fn show(stream: impl BufRead, out: &mut impl Write, mut requests: impl FnMut(&Value)) -> Result<Ending, String> {
    let mut server = None;
    for line in stream.lines() {
        let Ok(line) = line else { return Ok(Ending::Lost(server)) };
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            // The connection closed in the middle of this line.
            Err(error) if error.is_eof() => return Ok(Ending::Lost(server)),
            Err(error) => return Err(format!("The session sent a broken message: {error}")),
        };
        if let Some(output) = message["output"].as_str() {
            out.write_all(output.as_bytes()).and_then(|()| out.flush()).map_err(|e| format!("Cannot write to the terminal: {e}"))?;
        } else if let Some(text) = message["exit"].as_str() {
            return Ok(Ending::Exit(text.to_string()));
        } else if let Some(environment) = message["switch"].as_str() {
            return Ok(Ending::Switch { environment: environment.into(), private: message["private"] == true });
        } else if let Some(pid) = message["attach"].as_u64().and_then(|pid| u32::try_from(pid).ok()) {
            return Ok(Ending::Attach(pid));
        } else if let Some(environment) = message["goto"]["environment"].as_str() {
            let goto = &message["goto"];
            let target = match (goto["session"].as_str(), goto["cwd"].as_str()) {
                (Some(id), Some(cwd)) if goto["resume"] == true => Target::Resume { id: id.to_string(), cwd: cwd.to_string() },
                (Some(session), _) => Target::Session(session.to_string()),
                (None, Some(cwd)) => Target::New(cwd.to_string()),
                (None, None) => return Err("The session sent a goto without a target.".into()),
            };
            return Ok(Ending::Goto { environment: environment.to_string(), target, from: server });
        } else if let Some(error) = message["error"].as_str() {
            return Err(error.to_string());
        } else if let Some(pid) = message["server"].as_u64() {
            server = u32::try_from(pid).ok();
        } else {
            requests(&message);
        }
    }
    Ok(Ending::Lost(server))
}

/// Writes `text` over the bottom row, where the frame of a session that went quiet shows its status.
pub fn notice(text: &str) -> Result<(), String> {
    let (width, height) = terminal::size().map_err(|e| format!("Cannot read the terminal size: {e}"))?;
    let text: String = text.chars().take(usize::from(width)).collect();
    let mut out = std::io::stdout();
    write!(out, "\x1b[{height};1H\x1b[2K\x1b[7m{text}\x1b[0m").and_then(|()| out.flush()).map_err(|e| format!("Cannot write to the terminal: {e}"))
}

/// Shows `question` on the bottom row and waits for y or n; Esc and Ctrl+C answer no.
pub fn confirm(question: &str) -> Result<bool, String> {
    notice(question)?;
    loop {
        let event::Event::Key(key) = console::read().map_err(|e| format!("Cannot read the terminal: {e}"))? else { continue };
        if key.code == event::KeyCode::Char('c') && key.modifiers.contains(event::KeyModifiers::CONTROL) {
            return Ok(false);
        }
        match key.code {
            event::KeyCode::Char('y' | 'Y') => return Ok(true),
            event::KeyCode::Char('n' | 'N') | event::KeyCode::Esc => return Ok(false),
            _ => {}
        }
    }
}

/// Whether the user pressed Ctrl+C within `wait`. Other keys are dropped: they were typed at a screen that is no longer
/// the session's, which may ask for a permission by now.
pub fn ctrl_c_within(wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while let Some(left) = deadline.checked_duration_since(Instant::now())
        && console::poll(left).unwrap_or(false)
    {
        if let Ok(event::Event::Key(key)) = console::read()
            && key.code == event::KeyCode::Char('c')
            && key.modifiers.contains(event::KeyModifiers::CONTROL)
        {
            return true;
        }
    }
    false
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("pbcopy", &[])
    } else if cfg!(windows) {
        // Not clip.exe: it reads stdin in the console code page and mangles anything past ASCII.
        ("powershell", &["-NoProfile", "-NonInteractive", "-Command", "[Console]::InputEncoding = [Text.UTF8Encoding]::new($false); Set-Clipboard -Value ([Console]::In.ReadToEnd())"])
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-copy", &[])
    } else {
        ("xclip", &["-selection", "clipboard"])
    };
    let mut child = crate::process::command(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot run {program}: {e}"))?;
    // The stdin handle drops before the wait, so the child sees EOF; it is reaped even when the write failed.
    let written = child.stdin.take().unwrap().write_all(text.as_bytes());
    // Bounded: Set-Clipboard waits while another app holds the clipboard open.
    let Some(status) = crate::process::wait_within(&mut child, crate::image::CLIPBOARD_TIMEOUT).map_err(|e| e.to_string())? else {
        return Err(format!("{program} did not finish copying."));
    };
    written.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("{program} exited with {status}"));
    }
    Ok(())
}

/// Over ssh the opener would start a browser on the ssh host, not on the computer of the terminal.
fn open_in_browser(url: &str, over_ssh: bool) -> Result<(), String> {
    if !crate::api::oauth::is_web_link(url) {
        return Err(format!("Not a web link: {url}"));
    }
    if over_ssh {
        return Err(format!("Over ssh, Cmd+click or Ctrl+click the link to open it: {url}"));
    }
    if !cfg!(target_os = "macos") {
        return crate::api::oauth::spawn_browser(url);
    }
    // output() and not status(): open's stderr would draw over the alternate screen.
    let output = crate::process::command("open").arg(url).output().map_err(|e| format!("Cannot run open: {e}"))?;
    if !output.status.success() {
        return Err(format!("open {url} failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn reports_around_the_terminals_answer_leave_none_of_it_for_the_key_reader() {
        use std::os::fd::AsRawFd;
        let after = "\x1b[<35;7;7Mx";
        for before in ["", "\x1b[I", "\x1b[I\x1b[<35;100;30M", "c", "\x1b[13;28;13;0;32;1_", "\x1b[<35;100;30M".repeat(9).as_str()] {
            for (question, answer) in [("color", "\x1b]11;rgb:f0f0/f0f0/f0f0\x1b\\\x1b[?61;4;6;42c"), ("column", "\x1b[12;3R")] {
                let (mut terminal, mut input) = std::io::pipe().unwrap();
                write!(input, "{before}{answer}{after}").unwrap();
                drop(input);
                let (fd, wait) = (terminal.as_raw_fd(), Duration::from_secs(5));
                if question == "color" {
                    let read = read_answer(fd, wait, told_attributes);
                    assert_eq!(osc11_light(&String::from_utf8_lossy(&read)), Some(true), "{before:?}");
                } else {
                    let read = read_answer(fd, wait, |input| parse_dsr_column(input).is_some());
                    assert_eq!(parse_dsr_column(&read), Some(3), "{before:?}");
                }
                let mut left = String::new();
                terminal.read_to_string(&mut left).unwrap();
                assert_eq!(left, after, "{question} {before:?}");
            }
        }
    }

    #[test]
    fn each_desktop_opens_a_folder_and_selects_a_file() {
        let commands = |desktop, path, select| reveal_commands(desktop, path, select).into_iter().map(|(program, args)| format!("{program} {}", args.join(" "))).collect::<Vec<_>>();
        assert_eq!(commands(Desktop::Mac, "/w/mój plik", true), ["open -R /w/mój plik"]);
        assert_eq!(commands(Desktop::Mac, "/w", false), ["open /w"]);
        assert_eq!(commands(Desktop::Mac, "/w.app", false), ["open -R /w.app"]);
        assert_eq!(commands(Desktop::Windows, "C:/w/mój plik.rs", true), [r#"explorer.exe /select,"C:\w\mój plik.rs""#]);
        assert_eq!(commands(Desktop::Windows, "C:/w", false), [r#"explorer.exe "C:\w""#]);
        assert_eq!(commands(Desktop::Wsl, r"\\wsl.localhost\u\w", false), [r"explorer.exe \\wsl.localhost\u\w"]);
        assert_eq!(commands(Desktop::Linux, "/w", false), ["xdg-open /w"]);
        let linux = commands(Desktop::Linux, "/w/a, b", true);
        assert!(linux[0].starts_with("dbus-send ") && linux[0].ends_with("ShowItems array:string:file:///w/a%2C%20b string:"), "{linux:?}");
        assert_eq!(linux[1], "xdg-open /w");
    }

    #[test]
    fn osc_11_names_a_light_or_dark_background() {
        assert_eq!(osc11_light("\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\"), Some(false));
        assert_eq!(osc11_light("\x1b]11;rgb:fd/f6/e3\x07"), Some(true));
        assert_eq!(osc11_light("\x1b]11;rgba:ffff/ffff/ffff/8000\x07"), Some(true));
        assert_eq!(osc11_light("\x1b[?61;4c"), None);
        assert_eq!(osc11_light("\x1b]11;rgb:12/\x07"), None);
    }

    #[test]
    fn colorfgbg_names_a_light_or_dark_background() {
        assert_eq!(colorfgbg_light("0;15"), Some(true));
        assert_eq!(colorfgbg_light("15;default;0"), Some(false));
        assert_eq!(colorfgbg_light("15;8"), Some(false));
        assert_eq!(colorfgbg_light("default;default"), None);
    }

    #[test]
    fn frames_go_to_the_terminal_until_exit() {
        let mut out = Vec::new();
        let stream = "{\"output\":\"a\\u001b[2Kb\"}\n{\"output\":\"c\"}\n{\"exit\":\"bye\"}\n{\"output\":\"never\"}\n";
        assert_eq!(show(stream.as_bytes(), &mut out, |_| panic!("no request was sent")), Ok(Ending::Exit("bye".into())));
        assert_eq!(out, b"a\x1b[2Kbc");
        for private in [false, true] {
            let switch = if private { json!({"switch":"studio","private":true}) } else { json!({"switch":"studio"}) };
            assert_eq!(show(format!("{switch}\n").as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Switch { environment: "studio".into(), private }));
        }
        assert_eq!(show("{\"attach\":42}\n".as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Attach(42)));
        let goto = "{\"server\":7}\n{\"goto\":{\"environment\":\"studio\",\"session\":\"abc\"}}\n";
        assert_eq!(show(goto.as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Goto { environment: "studio".into(), target: Target::Session("abc".into()), from: Some(7) }));
        let new = "{\"goto\":{\"environment\":\"local\",\"cwd\":\"/p\"}}\n";
        assert_eq!(show(new.as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Goto { environment: "local".into(), target: Target::New("/p".into()), from: None }));
        let resume = "{\"goto\":{\"environment\":\"pi\",\"session\":\"abc\",\"cwd\":\"/p\",\"resume\":true}}\n";
        let resumed = Target::Resume { id: "abc".into(), cwd: "/p".into() };
        assert_eq!(show(resume.as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Goto { environment: "pi".into(), target: resumed, from: None }));
    }

    #[test]
    fn requests_between_frames_reach_this_computer() {
        let mut out = Vec::new();
        let mut requests = Vec::new();
        let stream = "{\"output\":\"a\"}\n{\"copy\":\"x\"}\n{\"output\":\"b\"}\n{\"paste_image\":true}\n";
        assert_eq!(show(stream.as_bytes(), &mut out, |request| requests.push(request.clone())), Ok(Ending::Lost(None)));
        assert_eq!(out, b"ab");
        assert_eq!(requests, [json!({"copy": "x"}), json!({"paste_image": true})]);
    }

    #[test]
    fn a_dropped_image_file_travels_with_its_paste() {
        let dir = std::env::temp_dir().join(format!("agent-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, crate::image::tests::PIXEL).unwrap();
        let dropped = input_message(&event::Event::Paste(format!("'{}'", path.display()))).unwrap();
        assert_eq!(dropped["image"]["path"], json!(path.display().to_string()));
        assert!(dropped["image"]["data"].as_str().is_some_and(|data| !data.is_empty()), "{dropped}");
        assert!(input_message(&event::Event::Paste("just text".into())).unwrap().get("image").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_empty_paste_reaches_the_session_as_it_came() {
        for text in ["", " ", "\n"] {
            let paste = event::Event::Paste(text.into());
            assert_eq!(input_message(&paste), Some(json!({"input": {"type": "paste", "text": text}})));
            assert_eq!(typed_paste(vec![paste]), [event::Event::Paste(text.into())]);
        }
    }

    #[test]
    fn an_empty_paste_reads_only_the_clipboard_of_the_computer_it_was_pressed_on() {
        // macOS and Windows, then Linux.
        let forwarded = Some("localhost:10.0");
        assert!(own_clipboard(true, false, false, None) && !own_clipboard(true, true, false, None));
        assert!(!own_clipboard(true, true, false, forwarded), "osascript reads the ssh host's clipboard, also under ssh -X");
        assert!(own_clipboard(false, false, true, None) && own_clipboard(false, false, false, Some(":0")) && !own_clipboard(false, false, false, None));
        assert!(own_clipboard(false, true, false, forwarded) && !own_clipboard(false, true, false, None));
        for host_desktop in [":0", ":0.0", "unix:0"] {
            assert!(!own_clipboard(false, true, false, Some(host_desktop)), "{host_desktop}");
        }
        assert!(!own_clipboard(false, true, true, forwarded), "wl-paste would read the host's");
    }

    #[test]
    fn empty_pastes_made_during_a_slow_clipboard_read_leave_only_the_last_one_to_read() {
        let (sender, requests) = mpsc::channel();
        sender.send(json!(1)).unwrap();
        let (mut sender, mut read) = (Some(sender), Vec::new());
        newest_only(&requests, |request| {
            read.push(request.clone());
            if let Some(sender) = sender.take() {
                for number in 2..=4 {
                    sender.send(json!(number)).unwrap();
                }
            }
        });
        assert_eq!(read, [1, 4]);
    }

    #[test]
    fn a_silent_clipboard_answer_carries_its_number_and_a_ctrl_v_answer_none() {
        let miss = || Err("No image in the clipboard".to_string());
        assert_eq!(clipboard_answer(&json!({"paste_image": true}), miss()), json!({"image": {"error": "No image in the clipboard"}}));
        assert_eq!(clipboard_answer(&json!({"paste_image": true, "silent": 3}), miss()), json!({"image": {"error": "No image in the clipboard"}, "silent": 3}));
    }

    #[test]
    fn a_typed_burst_naming_an_image_becomes_its_paste() {
        let dir = std::env::temp_dir().join(format!("agent-typed-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("CleanShot 2026-11-14 at 8.23.47 PM@2x.png");
        std::fs::write(&path, crate::image::tests::PIXEL).unwrap();
        // crossterm marks an uppercase character with SHIFT.
        let shifted = |ch: char| if ch.is_uppercase() { event::KeyModifiers::SHIFT } else { event::KeyModifiers::NONE };
        let keys = |text: &str| text.chars().map(|ch| event::Event::Key(event::KeyEvent::new(event::KeyCode::Char(ch), shifted(ch)))).collect::<Vec<_>>();
        let quoted = format!("'{}'", path.display());
        let mut burst = keys(&quoted);
        burst.push(event::Event::Key(event::KeyCode::Enter.into()));
        assert_eq!(typed_paste(burst), [event::Event::Paste(quoted), event::Event::Key(event::KeyCode::Enter.into())]);
        let missing = format!("'{}'", dir.join("gone.png").display());
        assert_eq!(typed_paste(keys(&missing)), keys(&missing));
        assert_eq!(typed_paste(keys("hello")), keys("hello"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keys_queued_behind_a_line_break_are_a_paste_not_a_send() {
        let enter = || event::Event::Key(event::KeyCode::Enter.into());
        let key = |ch, modifiers| event::Event::Key(event::KeyEvent::new(event::KeyCode::Char(ch), modifiers));
        let typed = |text: &str| text.chars().map(|ch| if ch == '\n' { enter() } else { key(ch, event::KeyModifiers::NONE) }).collect::<Vec<_>>();
        assert_eq!(typed_paste(typed("a\nb\n")), [event::Event::Paste("a\nb\n".into())]);
        // A Windows console read without its raw input types `ą` from a paste as the AltGr key that makes it.
        let mut alt_gr = typed("x\n");
        alt_gr.push(key('ą', event::KeyModifiers::CONTROL | event::KeyModifiers::ALT));
        assert_eq!(typed_paste(alt_gr), [event::Event::Paste("x\ną".into())]);
        assert_eq!(typed_paste(typed("hi\n")), typed("hi\n"), "a typed line and its Enter still send it");
        let mut shortcut = typed("a\n");
        shortcut.push(key('c', event::KeyModifiers::CONTROL));
        assert_eq!(typed_paste(shortcut.clone()), shortcut);
    }

    /// One test for both: the clipboard is shared and tests run in parallel.
    #[cfg(windows)]
    #[test]
    fn the_windows_clipboard_takes_text_past_ascii_and_gives_an_image() {
        let powershell = |script: &str| crate::process::command("powershell").args(["-NoProfile", "-STA", "-Command", script]).output().unwrap();
        assert_eq!(serve_request(&json!({"copy": "zażółć 🦀"})), Some(json!({"copied": true})));
        let read = powershell("[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); Get-Clipboard -Raw");
        assert_eq!(String::from_utf8(read.stdout).unwrap().trim_end(), "zażółć 🦀");

        let put = powershell("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; [Windows.Forms.Clipboard]::SetImage((New-Object Drawing.Bitmap 3, 2))");
        assert!(put.status.success(), "{}", String::from_utf8_lossy(&put.stderr));
        let pasted = serve_request(&json!({"paste_image": true})).unwrap();
        assert!(pasted["image"]["data"].as_str().is_some_and(|data| !data.is_empty()), "{pasted}");
    }

    #[test]
    fn only_a_failed_or_asked_for_request_is_answered() {
        assert_eq!(serve_request(&json!({"open": "file:///etc/passwd"})), Some(json!({"failed": "Not a web link: file:///etc/passwd"})));
        assert_eq!(serve_request(&json!({"open": "https://a.test/\" C:\\x.exe"})), Some(json!({"failed": "Not a web link: https://a.test/\" C:\\x.exe"})));
        assert_eq!(serve_request(&json!({"unknown": 1})), None);
        assert!(open_in_browser("https://a.test/", true).is_err_and(|error| error.starts_with("Over ssh")));
    }

    #[test]
    fn forgetting_an_environment_removes_only_it_from_this_computers_settings() {
        let home = std::env::temp_dir().join(format!("agent-forget-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(home.join(".agents/settings.json"), json!({"environments": ["studio", "laptop"]}).to_string()).unwrap();
        let answer = forget_environment(&home, "studio", "laptop").unwrap();
        let saved = crate::settings::load(&home).unwrap().environments;
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(saved, ["laptop"]);
        assert_eq!(answer["place"]["environment"], "laptop");
        assert_eq!(answer["place"]["saved"], json!(["laptop"]));
        assert!(answer["place"]["environments"].as_array().unwrap().contains(&json!("laptop")));
    }

    #[test]
    fn parse_dsr_column_detects_ambiguous_wide_advance() {
        assert_eq!(parse_dsr_column(b"\x1b[1;3R"), Some(3));
        assert_eq!(parse_dsr_column(b"\x1b[12;2R"), Some(2));
        assert_eq!(parse_dsr_column(b"junk\x1b[5;3R"), Some(3));
        assert_eq!(parse_dsr_column(b""), None);
        assert_eq!(parse_dsr_column(b"\x1b[1;2"), None);
    }

    #[test]
    fn ambiguous_probe_queries_the_cursor_only_where_the_answer_is_read() {
        assert!(ambiguous_probe(false).ends_with(b"\x1b[6n"));
        assert!(!ambiguous_probe(true).windows(4).any(|bytes| bytes == b"\x1b[6n"));
    }

    #[cfg(not(windows))]
    #[test]
    fn without_visual_and_editor_the_first_installed_one_opens_and_none_is_an_error() {
        let with = |installed: &[&str]| default_editor(|name| installed.contains(&name));
        assert_eq!(with(&["vi", "nano", "code"]), Some(("code".into(), vec!["--wait".into()])));
        assert_eq!(with(&["vi", "nano"]), Some(("nano".into(), Vec::new())));
        assert_eq!(with(&["vi"]), Some(("vi".into(), Vec::new())));
        assert_eq!(with(&[]), None);
    }

    #[test]
    fn split_editor_command_handles_args_and_quoted_paths() {
        assert_eq!(split_editor_command("code --wait"), Some(("code".into(), vec!["--wait".into()])));
        assert_eq!(
            split_editor_command("  \"/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code\" --wait "),
            Some(("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code".into(), vec!["--wait".into()]))
        );
        assert_eq!(split_editor_command("nvim"), Some(("nvim".into(), Vec::new())));
        assert_eq!(split_editor_command("   "), None);
    }

    #[test]
    fn a_refusal_is_an_error_and_a_dropped_connection_is_lost() {
        assert_eq!(show("{\"error\":\"too old\"}\n".as_bytes(), &mut Vec::new(), |_| {}), Err("too old".into()));
        assert_eq!(show("{\"output\":\"a\"}\n".as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Lost(None)));
        let named = "{\"server\":4242}\n{\"ping\":true}\n{\"output\":\"a\"}\n";
        assert_eq!(show(named.as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Lost(Some(4242))));
        let cut = "{\"server\":4242}\n{\"output\":\"a\\u00";
        assert_eq!(show(cut.as_bytes(), &mut Vec::new(), |_| {}), Ok(Ending::Lost(Some(4242))));
        assert!(show("{\"output\"!}\n".as_bytes(), &mut Vec::new(), |_| {}).is_err());
    }
}
