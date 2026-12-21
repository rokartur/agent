//! The session server's side of the socket: one reader and one writer thread per attached terminal.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use crossterm::event::Event as Input;
use serde_json::{Value, json};

use super::Msg;
use super::palette;
use super::render::{Line, Screen};
use super::wire;

/// A terminal that stops reading for this long is dropped, so it cannot stall the session for the others.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// One attached terminal. Every client draws the same frame, sized to the smallest of them, like tmux.
pub struct Client {
    pub id: u64,
    pub size: (usize, usize),
    pub focused: Option<bool>,
    /// Where this terminal's computer sees the session, and where /env can move it.
    pub place: wire::Place,
    /// Whether the terminal's background is light, as it last said; None when it cannot tell.
    pub light: Option<bool>,
    /// Whether this terminal renders East-Asian-ambiguous glyphs (•, ✓, ❯) two columns wide.
    pub ambiguous_wide: bool,
    /// Whether an OSC 22 hand pointer cursor is currently active on this terminal.
    pointer_active: bool,
    /// Active Kitty graphics protocol thumbnail placements on this terminal.
    kitty: super::thumbnails::KittyState,
    env: HashMap<String, String>,
    screen: Screen,
    /// Escape sequences (title, notifications, progress) that go out ahead of the next frame.
    pending: String,
    lines: Sender<String>,
    writer: JoinHandle<()>,
}

/// A window attached for events (ADR 0006): it gets `{"seq", ..}` lines and no frames.
pub struct Watcher {
    pub id: u64,
    /// Dropping it ends the connection's writer thread.
    lines: Sender<String>,
}

impl Watcher {
    pub fn send(&self, line: &str) {
        let _ = self.lines.send(line.to_string());
    }

    #[cfg(test)]
    pub fn fake(id: u64) -> (Watcher, Receiver<String>) {
        let (lines, sent) = mpsc::channel();
        (Watcher { id, lines }, sent)
    }
}

impl Client {
    pub fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    pub fn queue(&mut self, sequence: &str) {
        self.pending.push_str(sequence);
    }

    pub fn invalidate(&mut self) {
        self.screen.invalidate();
    }

    /// Restores the default mouse pointer cursor via OSC 22 if a hand pointer was active.
    pub fn reset_pointer(&mut self) {
        if self.pointer_active {
            self.queue(super::render::OSC22_DEFAULT);
            self.pointer_active = false;
        }
    }

    /// Draws `rows` in the colors the `theme` setting picks for this terminal.
    pub fn draw(&mut self, rows: Vec<Line>, cursor: Option<(u16, u16)>, theme: &str, pointer: bool, placements: &[super::thumbnails::KittyPlacement]) {
        let palette = palette::palette(theme, self.light, |name| self.env(name));
        let host = std::env::var("HOSTNAME").ok().or_else(|| self.env("HOSTNAME"));
        super::render::set_file_link_mode(super::file_links::link_mode(|name| self.env(name), cfg!(windows), host.as_deref()));
        let want_pointer = pointer && super::render::supports_osc22(|name| self.env(name), cfg!(windows));
        if want_pointer != self.pointer_active {
            self.queue(if want_pointer { super::render::OSC22_POINTER } else { super::render::OSC22_DEFAULT });
            self.pointer_active = want_pointer;
        }
        let mut out = std::mem::take(&mut self.pending).into_bytes();
        self.screen.draw(&mut out, rows, cursor, palette).expect("a Vec takes every write");
        if super::thumbnails::supports_kitty_graphics(|name| self.env(name), cfg!(windows)) {
            let gfx = self.kitty.sync(placements);
            out.extend_from_slice(gfx.as_bytes());
        } else if let Some(clear) = self.kitty.clear_all() {
            out.extend_from_slice(clear.as_bytes());
        }
        self.send(json!({"output": String::from_utf8_lossy(&out)}));
    }

    /// Sends what is still queued and `{"exit": text}`, then waits until the writer has written it or given up.
    pub fn finish(mut self, text: &str) {
        self.reset_pointer();
        if let Some(clear) = self.kitty.clear_all() {
            self.queue(&clear);
        }
        if !self.pending.is_empty() {
            self.send(json!({"output": self.pending}));
        }
        self.send(json!({"exit": text}));
        self.close();
    }

    /// /env: tells the terminal to start a new session in `environment`, then lets go of it.
    pub fn switch(self, environment: &str) {
        self.send(json!({"switch": environment}));
        self.close();
    }

    /// /attach: tells the terminal to show the session server `pid` instead, lets go of it.
    pub fn attach(self, pid: u32) {
        self.send(json!({"attach": pid}));
        self.close();
    }

    /// /move: tells the terminal to show session `goto` names on another computer instead, lets go of it.
    pub fn goto(self, goto: Value) {
        self.send(json!({"goto": goto}));
        self.close();
    }

    fn close(self) {
        drop(self.lines);
        let _ = self.writer.join();
    }

    /// A send fails only once the writer gave up on this client; its reader then reports `Msg::Detached`.
    pub fn send(&self, message: Value) {
        let _ = self.lines.send(message.to_string());
    }

    /// A client without a terminal, and the lines the session sends it.
    #[cfg(test)]
    pub fn fake(id: u64) -> (Client, Receiver<String>) {
        let (lines, sent) = mpsc::channel();
        let client = Client {
            id,
            size: (80, 24),
            focused: None,
            place: wire::place(&json!({})),
            light: None,
            ambiguous_wide: false,
            pointer_active: false,
            kitty: super::thumbnails::KittyState::default(),
            env: HashMap::new(),
            screen: Screen::new(),
            pending: String::new(),
            lines,
            writer: std::thread::spawn(|| {}),
        };
        (client, sent)
    }
}

/// Listens on `socket`, readable by this user only (on Windows, through the profile directory's ACL), and turns each connection into `Msg::Attached`,
/// `Msg::Input` and `Msg::Detached`.
pub fn listen(socket: &Path, events: Sender<Msg>) -> Result<(), String> {
    let _ = std::fs::remove_file(socket);
    // Left by an earlier server with this pid whose Windows /reload started another; it would send terminals there.
    let _ = std::fs::remove_file(socket.with_extension("reloaded"));
    let listener = crate::local_socket::bind(socket).map_err(|e| format!("Cannot listen on {}: {e}", socket.display()))?;
    crate::process::make_private(socket).map_err(|e| format!("Cannot restrict {}: {e}", socket.display()))?;
    std::thread::spawn(move || {
        for (id, stream) in (0..).zip(listener.incoming().map_while(Result::ok)) {
            let events = events.clone();
            std::thread::spawn(move || serve_client(id, stream, &events));
        }
    });
    Ok(())
}

fn serve_client(id: u64, stream: crate::local_socket::Stream, events: &Sender<Msg>) {
    let Ok(reader) = stream.try_clone() else { return };
    // A connection that never says hello would otherwise hold this thread forever.
    let _ = stream.set_read_timeout(Some(HELLO_TIMEOUT));
    let mut lines = BufReader::new(reader).lines();
    let Some(hello) = lines.next().and_then(Result::ok).and_then(|line| serde_json::from_str::<Value>(&line).ok()) else { return };
    let _ = stream.set_read_timeout(None);
    let size = match accepted(&hello) {
        Ok(size) => size,
        Err(error) => {
            let _ = writeln!(&stream, "{}", json!({"error": error}));
            return;
        }
    };
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let (lines_out, outbox) = mpsc::channel::<String>();
    let env = hello["env"].as_object().into_iter().flatten().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string()))).collect();
    let writer = std::thread::spawn(move || {
        write_lines(&outbox, &stream, wire::PING_EVERY);
        // Wakes this client's reader, which then reports the detach.
        let _ = stream.shutdown(std::net::Shutdown::Both);
    });
    let Some(size) = size else {
        let _ = lines_out.send(json!({"server": std::process::id(), "client": id, "capabilities": [wire::EVENTS]}).to_string());
        let resume = (hello["resume"]["server"].as_u64(), hello["resume"]["seq"].as_u64());
        let resume = match resume {
            (Some(server), Some(seq)) => Some((server, seq)),
            _ => None,
        };
        if events.send(Msg::Watching(Watcher { id, lines: lines_out }, resume)).is_err() {
            return;
        }
        for line in lines.map_while(Result::ok) {
            let Some(event) = serde_json::from_str::<Value>(&line).ok().and_then(|message| from_window(id, &message)) else { continue };
            if events.send(event).is_err() {
                return;
            }
        }
        let _ = events.send(Msg::Detached(id));
        return;
    };
    let _ = lines_out.send(json!({"server": std::process::id()}).to_string());
    let client = Client {
        id,
        size: (size.0 as usize, size.1 as usize),
        focused: None,
        place: wire::place(&hello),
        light: hello["light"].as_bool(),
        ambiguous_wide: hello["ambiguous_wide"] == true,
        pointer_active: false,
        kitty: super::thumbnails::KittyState::default(),
        env,
        screen: Screen::new(),
        pending: String::new(),
        lines: lines_out,
        writer,
    };
    if events.send(Msg::Attached(client)).is_err() {
        return;
    }
    for line in lines.map_while(Result::ok) {
        let Some(event) = serde_json::from_str::<Value>(&line).ok().and_then(|message| from_terminal(id, &message)) else { continue };
        if events.send(event).is_err() {
            return;
        }
    }
    let _ = events.send(Msg::Detached(id));
}

/// Writes each line of `outbox` to `out`, and a ping after `ping_every` without one, until either side lets go.
fn write_lines(outbox: &Receiver<String>, mut out: impl Write, ping_every: Duration) {
    loop {
        let line = match outbox.recv_timeout(ping_every) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => json!({"ping": true}).to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if writeln!(out, "{line}").is_err() {
            return;
        }
    }
}

/// What a terminal's line means to the session; None for a line it does not know.
fn from_terminal(id: u64, message: &Value) -> Option<Msg> {
    if let Some(error) = message["failed"].as_str() {
        return Some(Msg::TerminalFailed(error.to_string()));
    }
    if message["copied"] == true {
        return Some(Msg::TerminalCopied);
    }
    if message["redraw"] == true {
        return Some(Msg::Redraw(id));
    }
    if message["edited"].is_object() {
        let edited = &message["edited"];
        return Some(Msg::Edited {
            id,
            text: edited["text"].as_str().map(String::from),
            path: edited["path"].as_str().map(String::from),
            unchanged_fast: edited["unchanged_fast"] == true,
            error: edited["error"].as_str().map(String::from),
        });
    }
    if message["place"].is_object() {
        return Some(Msg::Place(id, wire::place(&message["place"])));
    }
    if let Some(light) = message["light"].as_bool() {
        return Some(Msg::Background(id, light));
    }
    let input = wire::decode(&message["input"]);
    if message["image"].is_null() {
        return input.map(|input| Msg::Input(id, input));
    }
    let image = wire::decode_image(&message["image"]);
    match input {
        Some(Input::Paste(text)) => Some(Msg::Image { id, paste: Some(text), image }),
        Some(input) => Some(Msg::Input(id, input)),
        None => Some(Msg::Image { id, paste: None, image }),
    }
}

/// What a window sends a session server (ADR 0006); None for a line it does not know.
fn from_window(id: u64, message: &Value) -> Option<Msg> {
    if message["prompt"].is_array() {
        return Some(Msg::WindowPrompt(id, message["prompt"].clone()));
    }
    if message["cancel"] == true {
        return Some(Msg::WindowCancel);
    }
    let answer = &message["answer"];
    Some(Msg::WindowAnswer { request: answer["id"].as_str()?.to_string(), result: answer["result"].clone() })
}

/// The terminal size a hello carries, None for a window that asked for events, or why this server refuses the client.
fn accepted(hello: &Value) -> Result<Option<(u16, u16)>, String> {
    if hello["protocol"] != wire::PROTOCOL {
        let theirs = hello["version"].as_str().unwrap_or("unknown");
        return Err(format!("This session runs agent v{}, which cannot talk to agent v{theirs}.", env!("CARGO_PKG_VERSION")));
    }
    if hello["capabilities"].as_array().is_some_and(|names| names.iter().any(|name| name == wire::EVENTS)) {
        return Ok(None);
    }
    wire::size(&hello["size"]).map(Some).ok_or_else(|| "The hello carries no terminal size.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hello_of_another_protocol_is_refused_with_both_versions() {
        let error = accepted(&json!({"protocol": wire::PROTOCOL + 1, "version": "9.9.9", "size": [80, 24]})).unwrap_err();
        assert!(error.contains("9.9.9") && error.contains(env!("CARGO_PKG_VERSION")), "{error}");
        assert_eq!(accepted(&json!({"protocol": wire::PROTOCOL, "size": [80, 24]})), Ok(Some((80, 24))));
        assert!(accepted(&json!({"protocol": wire::PROTOCOL})).is_err());
        assert_eq!(accepted(&json!({"protocol": wire::PROTOCOL, "capabilities": ["events"]})), Ok(None));
    }

    #[test]
    fn a_quiet_session_pings_its_terminal() {
        let (lines, outbox) = mpsc::channel();
        lines.send("{\"output\":\"a\"}".to_string()).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(lines);
        });
        let mut out = Vec::new();
        write_lines(&outbox, &mut out, Duration::from_millis(10));
        let out = String::from_utf8(out).unwrap();
        assert!(out.starts_with("{\"output\":\"a\"}\n{\"ping\":true}\n"), "{out}");
    }

    #[test]
    fn a_terminal_line_becomes_input_an_image_or_a_failure() {
        let paste = json!({"type": "paste", "text": "/a.png"});
        assert!(matches!(from_terminal(7, &json!({"input": paste})), Some(Msg::Input(7, Input::Paste(text))) if text == "/a.png"));
        let dropped = from_terminal(7, &json!({"input": paste, "image": {"error": "too big"}}));
        assert!(matches!(dropped, Some(Msg::Image { id: 7, paste: Some(text), image: Err(error) }) if text == "/a.png" && error == "too big"));
        let clipboard = from_terminal(7, &json!({"image": {"error": "No image in the clipboard"}}));
        assert!(matches!(clipboard, Some(Msg::Image { id: 7, paste: None, image: Err(_) })));
        assert!(matches!(from_terminal(7, &json!({"failed": "Cannot run pbcopy"})), Some(Msg::TerminalFailed(error)) if error == "Cannot run pbcopy"));
        assert!(matches!(from_terminal(7, &json!({"copied": true})), Some(Msg::TerminalCopied)));
        let place = json!({"place": {"environment": "studio", "environments": ["local", "studio"], "saved": []}});
        assert!(matches!(from_terminal(7, &place), Some(Msg::Place(7, place)) if place.environment == "studio" && place.environments.len() == 2 && place.saved.is_empty()));
        assert!(matches!(from_terminal(7, &json!({"light": true})), Some(Msg::Background(7, true))));
        assert!(from_terminal(7, &json!({"what": 1})).is_none());
    }

    #[test]
    fn a_window_line_becomes_a_prompt_a_cancel_or_an_answer() {
        assert!(matches!(from_window(3, &json!({"prompt": [{"type": "text", "text": "hi"}]})), Some(Msg::WindowPrompt(3, blocks)) if blocks[0]["text"] == "hi"));
        assert!(matches!(from_window(3, &json!({"cancel": true})), Some(Msg::WindowCancel)));
        let answer = json!({"answer": {"id": "permission-1", "result": {"outcome": {"optionId": "allow_once"}}}});
        assert!(matches!(from_window(3, &answer), Some(Msg::WindowAnswer { request, result }) if request == "permission-1" && result["outcome"]["optionId"] == "allow_once"));
        assert!(from_window(3, &json!({"input": {}})).is_none());
    }
}
