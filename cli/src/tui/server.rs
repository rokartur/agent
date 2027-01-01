//! The session server's side of the socket: one reader and one writer thread per attached terminal.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use crossterm::event::Event as Input;
use serde_json::{Value, json};

use super::palette;
use super::render::{Line, Screen};
use super::wire;
use super::{
    Msg,
    controls::{Limit, Request},
};

/// A terminal that stops reading for this long is dropped, so it cannot stall the session for the others.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// Where a terminal's last frame is. While the writer still has it, newer ones are skipped instead of queued.
const WRITTEN: u8 = 0;
const UNWRITTEN: u8 = 1;
/// Unwritten, and the session drew again since: the writer asks for a new frame once it is done.
const OUTDATED: u8 = 2;

/// One private-socket operation, without opening a terminal or disclosing the conversation.
pub(super) struct StopSession {
    target: Value,
    only_client: Option<u64>,
    /// The window's user did not ask: the session has to be one that a stop loses nothing of.
    pub(super) idle: bool,
    stream: crate::local_socket::Stream,
}

impl StopSession {
    /// `can_stop` gives what the window can resume from, null for a session that it lets go.
    pub(super) fn confirm(mut self, session: &str, can_stop: impl FnOnce(u64) -> Option<Value>) -> bool {
        let mut resume = Value::Null;
        if let Some(client) = self.only_client {
            let Some(from) = can_stop(client) else {
                let _ = writeln!(self.stream, "{}", json!({"error":"This session is shared or restricted. Use /detach to leave it running."}));
                return false;
            };
            resume = from;
        }
        let expected = json!({"session":session,"pid":std::process::id()});
        let matches = !session.is_empty() && self.target == expected;
        let reply = if matches { json!({"stopped":expected,"resume":resume}) } else { json!({"error":"The selected session no longer matches this server. Refresh the list."}) };
        writeln!(self.stream, "{reply}").is_ok() && matches
    }
}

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
    /// Whether an empty paste may read this terminal's clipboard; false for a client older than the silent request,
    /// which would report an empty clipboard as an error.
    pub silent_paste: bool,
    /// Whether this terminal's computer asks for still animations; false from a client too old to say.
    pub reduce_motion: bool,
    /// Whether an OSC 22 hand pointer cursor is currently active on this terminal.
    pointer_active: bool,
    /// Active Kitty graphics protocol thumbnail placements on this terminal.
    kitty: super::thumbnails::KittyState,
    /// The same placements on a terminal that draws Sixel instead.
    sixel: super::sixel::SixelState,
    pub env: HashMap<String, String>,
    screen: Screen,
    /// Escape sequences (title, notifications, progress) that go out ahead of the next frame.
    pending: String,
    /// The writer thread owns it: without a writer no frame is ever skipped.
    frame: Weak<AtomicU8>,
    lines: Sender<String>,
    writer: JoinHandle<()>,
}

/// A window attached for events (ADR 0006): it gets `{"seq", ..}` lines and no frames.
pub struct Watcher {
    pub id: u64,
    pub controls: bool,
    pub panels: bool,
    pub plugin_status: bool,
    pub local_shell: bool,
    pub panel_request_ids: bool,
    pub documents: bool,
    pub workspace_paths: bool,
    pub workspace_files: bool,
    pub workspace_write: bool,
    pub previous_history: bool,
    pub question_attachments: bool,
    pub thread_handoff: bool,
    pub limit: Option<Limit>,
    /// The MCP servers it lends the session, in the shape of an ACP `session/new`.
    pub tools: Option<Value>,
    /// The hash of the journal whose whole history it shows; empty for none.
    pub journal: String,
    mode_guard: Option<String>,
    /// Dropping it ends the connection's writer thread.
    lines: Sender<String>,
    drained: Receiver<()>,
}

impl Watcher {
    pub fn mode_revision(&self, epoch: u64) -> Option<String> {
        self.mode_guard.as_ref().map(|connection| format!("{connection}-{epoch}"))
    }

    pub fn send(&self, line: &str) {
        let _ = self.lines.send(line.to_string());
    }

    pub fn reloading(self) -> Receiver<()> {
        if self.controls {
            self.send(r#"{"reloading":true}"#);
        }
        self.drained
    }

    #[cfg(test)]
    pub fn fake(id: u64) -> (Watcher, Receiver<String>) {
        let (lines, sent) = mpsc::channel();
        (
            Watcher {
                id,
                lines,
                controls: false,
                panels: false,
                plugin_status: false,
                local_shell: false,
                panel_request_ids: false,
                documents: false,
                workspace_paths: false,
                workspace_files: false,
                workspace_write: false,
                previous_history: false,
                question_attachments: false,
                thread_handoff: false,
                limit: None,
                tools: None,
                journal: String::new(),
                mode_guard: None,
                drained: mpsc::channel().1,
            },
            sent,
        )
    }
}

impl Client {
    pub fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    /// Whether this terminal needs still animations: its AGENT_REDUCE_MOTION, else the `reduce_motion` setting, which
    /// at `auto` leaves it to the terminal's computer.
    pub fn reduced_motion(&self, setting: &str) -> bool {
        self.env("AGENT_REDUCE_MOTION").and_then(|value| super::motion::flag(&value)).unwrap_or(match setting {
            "on" => true,
            "off" => false,
            _ => self.reduce_motion,
        })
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

    /// Whether the writer still has the last frame. It then sends `Msg::CaughtUp` when done, so the skipped one is made up for.
    fn behind(&self) -> bool {
        self.frame.upgrade().is_some_and(|frame| frame.compare_exchange(UNWRITTEN, OUTDATED, Ordering::AcqRel, Ordering::Acquire) != Err(WRITTEN))
    }

    /// Draws `rows` in the colors the `theme` setting picks for this terminal, undimmed where it set AGENT_DIM_BEHIND_DIALOGS=0.
    pub fn draw(&mut self, mut rows: Vec<Line>, cursor: Option<(u16, u16)>, theme: &str, pointer: bool, placements: &[super::thumbnails::KittyPlacement]) {
        if self.behind() {
            return;
        }
        let palette = palette::palette(theme, self.light, |name| self.env(name));
        if self.env("AGENT_DIM_BEHIND_DIALOGS").is_some_and(|value| super::notify::is_off(&value)) {
            rows.iter_mut().flatten().for_each(|s| s.style.dimmed = false);
        }
        let host = std::env::var("HOSTNAME").ok().or_else(|| self.env("HOSTNAME"));
        super::render::set_file_link_mode(super::file_links::link_mode(|name| self.env(name), cfg!(windows), host.as_deref()));
        let want_pointer = pointer && super::render::supports_osc22(|name| self.env(name), cfg!(windows));
        if want_pointer != self.pointer_active {
            self.queue(if want_pointer { super::render::OSC22_POINTER } else { super::render::OSC22_DEFAULT });
            self.pointer_active = want_pointer;
        }
        let mut out = std::mem::take(&mut self.pending).into_bytes();
        let kitty = super::thumbnails::supports_kitty_graphics(|name| self.env(name), cfg!(windows));
        let sixel = if !kitty && super::thumbnails::supports_sixel(|name| self.env(name)) { placements } else { &[] };
        self.screen.forget_rows(&self.sixel.stale_rows(sixel));
        let rewritten = self.screen.draw(&mut out, rows, cursor, palette).expect("a Vec takes every write");
        out.extend_from_slice(self.sixel.sync(sixel, &rewritten).as_bytes());
        if kitty {
            let gfx = self.kitty.sync(placements);
            out.extend_from_slice(gfx.as_bytes());
        } else if let Some(clear) = self.kitty.clear_all() {
            out.extend_from_slice(clear.as_bytes());
        }
        if let Some(frame) = self.frame.upgrade() {
            frame.store(UNWRITTEN, Ordering::Release);
        }
        self.send(json!({"output": String::from_utf8_lossy(&out)}));
    }

    /// Tells the terminal `{"exit": text}`, then lets go of it.
    pub fn finish(mut self, text: &str) {
        self.reset_pointer();
        if let Some(clear) = self.kitty.clear_all() {
            self.queue(&clear);
        }
        self.close(json!({"exit": text}));
    }

    /// /env: tells the terminal to start a new session in `environment`, then lets go of it.
    pub fn switch(self, environment: &str, private: bool) {
        let mut message = json!({"switch": environment});
        if private {
            message["private"] = json!(true);
        }
        self.close(message);
    }

    /// /attach: tells the terminal to show the session server `pid` instead, lets go of it.
    pub fn attach(self, pid: u32) {
        self.close(json!({"attach": pid}));
    }

    /// /move: tells the terminal to show session `goto` names on another computer instead, lets go of it.
    pub fn goto(self, goto: Value) {
        self.close(json!({"goto": goto}));
    }

    /// Sends what is still queued and `goodbye`, then waits until the writer has written it or given up.
    fn close(self, goodbye: Value) {
        if !self.pending.is_empty() {
            self.send(json!({"output": self.pending}));
        }
        self.send(goodbye);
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
        Self::fake_with_env(id, &[])
    }

    /// A terminal whose hello carried these variables.
    #[cfg(test)]
    pub fn fake_with_env(id: u64, env: &[(&str, &str)]) -> (Client, Receiver<String>) {
        let (lines, sent) = mpsc::channel();
        let client = Client {
            id,
            size: (80, 24),
            focused: None,
            place: wire::place(&json!({})),
            light: None,
            ambiguous_wide: false,
            silent_paste: false,
            reduce_motion: false,
            pointer_active: false,
            kitty: super::thumbnails::KittyState::default(),
            sixel: super::sixel::SixelState::default(),
            env: env.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
            screen: Screen::new(),
            pending: String::new(),
            frame: Weak::new(),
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
    // /reload uses exec, so the PID alone cannot tell a new sequence of events from the previous one.
    let generation = crate::process::now_ms();
    std::thread::spawn(move || {
        for (id, stream) in (0..).zip(listener.incoming().map_while(Result::ok)) {
            let events = events.clone();
            std::thread::spawn(move || serve_client(id, generation, stream, &events));
        }
    });
    Ok(())
}

fn serve_client(id: u64, generation: u64, stream: crate::local_socket::Stream, events: &Sender<Msg>) {
    let Ok(reader) = stream.try_clone() else { return };
    // A connection that never says hello would otherwise hold this thread forever.
    let _ = stream.set_read_timeout(Some(HELLO_TIMEOUT));
    let mut lines = BufReader::new(reader).lines();
    let Some(hello) = lines.next().and_then(Result::ok).and_then(|line| serde_json::from_str::<Value>(&line).ok()) else { return };
    let _ = stream.set_read_timeout(None);
    if hello["protocol"] == wire::PROTOCOL
        && hello.get("max_mode").is_none()
        && let Some((kind, target)) = ["stop_if_alone", "stop_if_idle", "stop_session"].into_iter().find_map(|kind| Some((kind, hello.get(kind)?)))
    {
        // Never downgrade the guarded operation to a regular stop. A reload can reuse
        // both the PID and the client number, so bind the request to this generation.
        let only_client = if kind != "stop_session" {
            let Some(client) = hello["client"].as_u64().filter(|_| hello["generation"].as_u64() == Some(generation)) else { return };
            Some(client)
        } else {
            None
        };
        // The socket has sent nothing yet. Only the small acknowledgement is written from the
        // event loop, with a bound even if the caller disappears before reading it.
        if stream.set_write_timeout(Some(Duration::from_millis(100))).is_ok() {
            let _ = events.send(Msg::StopSession(StopSession { target: target.clone(), only_client, idle: kind == "stop_if_idle", stream }));
        }
        return;
    }
    let size = match accepted(&hello) {
        Ok(size) => size,
        Err(error) => {
            let _ = writeln!(&stream, "{}", json!({"error": error}));
            return;
        }
    };
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let (lines_out, outbox) = mpsc::channel::<String>();
    let (finished, drained) = mpsc::channel();
    let env = hello["env"].as_object().into_iter().flatten().filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string()))).collect();
    let frame = Arc::new(AtomicU8::new(WRITTEN));
    let last_frame = Arc::downgrade(&frame);
    let session = events.clone();
    let writer = std::thread::spawn(move || {
        write_lines(&outbox, &stream, wire::PING_EVERY, || {
            if frame.swap(WRITTEN, Ordering::AcqRel) == OUTDATED {
                let _ = session.send(Msg::CaughtUp);
            }
        });
        // Wakes this client's reader, which then reports the detach.
        let _ = stream.shutdown(std::net::Shutdown::Both);
        let _ = finished.send(());
    });
    let Some(size) = size else {
        let controls = wire::offers(&hello, wire::SESSION_CONTROLS);
        let panels = controls && wire::offers(&hello, wire::PLUGIN_PANELS);
        let panel_request_ids = panels && wire::offers(&hello, wire::PANEL_REQUEST_IDS);
        let documents = controls && wire::offers(&hello, wire::MEMORY_DOCUMENTS);
        let workspace_paths = controls && wire::offers(&hello, wire::WORKSPACE_PATHS);
        let workspace_files = controls && wire::offers(&hello, wire::WORKSPACE_FILES);
        let workspace_write = workspace_files && wire::offers(&hello, wire::WORKSPACE_WRITE);
        let previous_history = controls && wire::offers(&hello, wire::PREVIOUS_HISTORY);
        let question_attachments = controls && wire::offers(&hello, wire::QUESTION_ATTACHMENTS);
        let thread_handoff = controls && wire::offers(&hello, wire::THREAD_HANDOFF);
        // The tools are processes on this computer. An older relay passes client_tools on but removes plugin_status,
        // so a hello without it may come from another one.
        let lends = controls && wire::offers(&hello, wire::CLIENT_TOOLS) && wire::offers(&hello, wire::PLUGIN_STATUS);
        let tools = lends.then(|| hello["mcp_servers"].clone()).filter(Value::is_array);
        let mode_guard = (controls && wire::offers(&hello, wire::MODE_GUARD)).then(|| crate::api::oauth::random_hex(12));
        let limit = hello["max_mode"].as_str().and_then(Limit::parse);
        let plugin_status = controls && limit.is_none() && wire::offers(&hello, wire::PLUGIN_STATUS);
        // Older relays already remove plugin_status. Require both host-only capabilities.
        let local_shell = plugin_status && wire::offers(&hello, wire::LOCAL_SHELL);
        let mut capabilities = vec![wire::EVENTS];
        if local_shell {
            capabilities.push(wire::LOCAL_SHELL);
        }
        if controls {
            capabilities.push(wire::SESSION_CONTROLS);
            if limit.is_some() || wire::offers(&hello, wire::MODE_LIMIT) {
                capabilities.push(wire::MODE_LIMIT);
            }
            if mode_guard.is_some() {
                capabilities.push(wire::MODE_GUARD);
            }
            if panels {
                capabilities.push(wire::PLUGIN_PANELS);
                if panel_request_ids {
                    capabilities.push(wire::PANEL_REQUEST_IDS);
                }
            }
            if plugin_status {
                capabilities.push(wire::PLUGIN_STATUS);
            }
            if documents {
                capabilities.push(wire::MEMORY_DOCUMENTS);
            }
            if workspace_paths {
                capabilities.push(wire::WORKSPACE_PATHS);
            }
            if workspace_files {
                capabilities.push(wire::WORKSPACE_FILES);
                if workspace_write {
                    capabilities.push(wire::WORKSPACE_WRITE);
                }
            }
            if previous_history {
                capabilities.push(wire::PREVIOUS_HISTORY);
            }
            if question_attachments {
                capabilities.push(wire::QUESTION_ATTACHMENTS);
            }
            if thread_handoff {
                capabilities.push(wire::THREAD_HANDOFF);
            }
            if tools.is_some() {
                capabilities.push(wire::CLIENT_TOOLS);
            }
        }
        let mut welcome = json!({"server": std::process::id(), "client": id, "capabilities": capabilities});
        if controls {
            welcome["generation"] = json!(generation);
        }
        let _ = lines_out.send(welcome.to_string());
        let same_generation = hello["resume"].get("generation").is_none_or(|value| value.as_u64() == Some(generation));
        let resume = (hello["resume"]["server"].as_u64(), hello["resume"]["seq"].as_u64());
        let resume = match resume {
            (Some(server), Some(seq)) if same_generation => Some((server, seq)),
            _ => None,
        };
        if events
            .send(Msg::Watching(
                Watcher {
                    id,
                    controls,
                    panels,
                    plugin_status,
                    local_shell,
                    panel_request_ids,
                    documents,
                    workspace_paths,
                    workspace_files,
                    workspace_write,
                    previous_history,
                    question_attachments,
                    thread_handoff,
                    limit,
                    tools,
                    journal: hello["resume"]["journal"].as_str().unwrap_or_default().to_string(),
                    mode_guard,
                    lines: lines_out,
                    drained,
                },
                resume,
            ))
            .is_err()
        {
            return;
        }
        for line in lines.map_while(Result::ok) {
            let Some(event) = serde_json::from_str::<Value>(&line).ok().and_then(|message| from_window(id, controls, &message)) else { continue };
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
        silent_paste: hello["silent_paste"] == true,
        reduce_motion: hello["reduce_motion"] == true,
        pointer_active: false,
        kitty: super::thumbnails::KittyState::default(),
        sixel: super::sixel::SixelState::default(),
        env,
        screen: Screen::new(),
        pending: String::new(),
        frame: last_frame,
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
/// Calls `frame_written` after each frame.
fn write_lines(outbox: &Receiver<String>, mut out: impl Write, ping_every: Duration, frame_written: impl Fn()) {
    loop {
        let line = match outbox.recv_timeout(ping_every) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => json!({"ping": true}).to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if writeln!(out, "{line}").is_err() {
            return;
        }
        if line.starts_with(r#"{"output":"#) {
            frame_written();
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
        None => Some(match message["silent"].as_u64() {
            Some(number) => Msg::SilentImage(number, image),
            None => Msg::Image { id, paste: None, image },
        }),
    }
}

/// What a window sends a session server (ADR 0006); None for a line it does not know.
pub(super) fn from_window(id: u64, controls: bool, message: &Value) -> Option<Msg> {
    if let Some(control) = message.get("control") {
        if !controls {
            return None;
        }
        return Some(Msg::WindowControl(Request { client: id, id: control["id"].as_u64()? }, control.clone()));
    }
    if let Some(blocks) = message.get("prompt")
        && (controls || blocks.is_array())
    {
        let request = if controls { Some(message["id"].as_u64()?) } else { None };
        return Some(Msg::WindowPrompt { client: id, id: request, blocks: blocks.clone() });
    }
    if message["cancel"] == true {
        return Some(Msg::WindowCancel);
    }
    let answer = &message["answer"];
    Some(Msg::WindowAnswer { client: id, request: answer["id"].as_str()?.to_string(), result: answer["result"].clone() })
}

/// The terminal size a hello carries, None for a window that asked for events, or why this server refuses the client.
fn accepted(hello: &Value) -> Result<Option<(u16, u16)>, String> {
    if hello["protocol"] != wire::PROTOCOL {
        let theirs = hello["version"].as_str().unwrap_or("unknown");
        return Err(format!("This session runs agent v{}, which cannot talk to agent v{theirs}.", env!("CARGO_PKG_VERSION")));
    }
    if let Some(max_mode) = hello.get("max_mode")
        && (!wire::offers(hello, wire::EVENTS) || !wire::offers(hello, wire::SESSION_CONTROLS) || max_mode.as_str().and_then(Limit::parse).is_none())
    {
        return Err("A managed window needs events, session_controls and a valid max_mode.".into());
    }
    if wire::offers(hello, wire::EVENTS) {
        return Ok(None);
    }
    wire::size(&hello["size"]).map(Some).ok_or_else(|| "The hello carries no terminal size.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_terminal_draws_a_picture_once_again_over_a_changed_row_and_loses_it_with_the_preview() {
        use crate::tui::render::{BRIGHT, span};
        let picture = crate::tui::thumbnails::KittyPlacement { id: 1, row: 1, col: 2, cols: 2, rows: 1, png_base64: crate::image::base64(&crate::image::tests::PIXEL) };
        let (mut client, sent) = Client::fake(1);
        client.env.insert("WT_SESSION".into(), "1".into());
        let mut draw = |under: &str, pictures: &[_]| {
            client.draw(vec![vec![span("top", BRIGHT)], vec![span(under, BRIGHT)]], None, "dark", false, pictures);
            serde_json::from_str::<Value>(&sent.try_recv().unwrap()).unwrap()["output"].as_str().unwrap().to_string()
        };
        let shown = std::slice::from_ref(&picture);
        assert!(draw("a", shown).contains("\x1b7\x1b[2;3H\x1bP0;1;0q"));
        assert!(!draw("a", shown).contains("\x1bP"));
        assert!(draw("b", shown).contains("\x1bP"));
        let gone = draw("b", &[]);
        assert!(gone.contains("\x1b[2;1H\x1b[2K") && !gone.contains("\x1b[1;1H") && !gone.contains("\x1bP"), "{gone:?}");
    }

    #[test]
    fn one_terminal_can_turn_dimming_off() {
        use crate::tui::render::{BRIGHT, dim, span};
        let drawn = |rows: &[Line], value: &str| {
            let (mut client, sent) = Client::fake(1);
            client.env.insert("AGENT_DIM_BEHIND_DIALOGS".into(), value.into());
            client.draw(rows.to_vec(), None, "dark", false, &[]);
            sent.try_recv().unwrap()
        };
        let rows = [vec![span("answer", BRIGHT)]];
        let mut dimmed = rows.clone();
        dim(&mut dimmed);
        assert_eq!(drawn(&dimmed, "0"), drawn(&rows, "0"));
        assert_ne!(drawn(&dimmed, "1"), drawn(&rows, "1"));
    }

    #[test]
    fn a_window_negotiates_controls_and_gets_help_without_a_turn_or_a_terminal() {
        let home = std::env::temp_dir().join(format!("ade-t3-ctrl-{}", std::process::id()));
        let mut app = crate::tui::tests::test_app(&home);
        let path = home.join("w.sock");
        let listener = crate::local_socket::bind(&path).unwrap();
        let mut socket = crate::local_socket::connect(&path).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let stream = listener.incoming().next().unwrap().unwrap();
        let (events, inbox) = mpsc::channel();
        let serving = std::thread::spawn(move || serve_client(7, 42, stream, &events));
        let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
        let mut read = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
        let next = || inbox.recv_timeout(Duration::from_secs(5)).unwrap();
        writeln!(socket, "{}", json!({"protocol": wire::PROTOCOL, "capabilities": ["events", "session_controls"]})).unwrap();
        app.handle(next());
        assert_eq!(read()["capabilities"], json!(["events", "session_controls"]));
        assert_eq!(read()["replay"], true);
        assert_eq!(read()["live"], true);
        let commands = read();
        assert_eq!(commands["update"]["sessionUpdate"], "available_commands_update");
        assert!(commands["update"]["availableCommands"].as_array().unwrap().iter().any(|entry| entry["name"] == "help"));
        assert_eq!(read()["update"]["sessionUpdate"], "config_option_update");
        writeln!(socket, "{}", json!({"control":{"id":42, "method":"command", "text":"/help"}})).unwrap();
        app.handle(next());
        let answer = read();
        assert_eq!(answer["control"]["id"], 42);
        let help = answer["control"]["result"]["text"].as_str().unwrap();
        assert!(help.contains("/changes") && help.contains("/git") && help.contains("/hotkeys"));
        assert!(app.working.is_none());
        socket.shutdown(std::net::Shutdown::Both).unwrap();
        app.handle(next());
        serving.join().unwrap();
        drop(listener);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_hello_of_another_protocol_is_refused_with_both_versions() {
        let error = accepted(&json!({"protocol": wire::PROTOCOL + 1, "version": "9.9.9", "size": [80, 24]})).unwrap_err();
        assert!(error.contains("9.9.9") && error.contains(env!("CARGO_PKG_VERSION")), "{error}");
        assert_eq!(accepted(&json!({"protocol": wire::PROTOCOL, "size": [80, 24]})), Ok(Some((80, 24))));
        assert!(accepted(&json!({"protocol": wire::PROTOCOL})).is_err());
        assert_eq!(accepted(&json!({"protocol": wire::PROTOCOL, "capabilities": ["events"]})), Ok(None));
        for limit in [json!("yolo"), json!("unknown"), json!(null), json!(false)] {
            assert!(accepted(&json!({"protocol":wire::PROTOCOL,"capabilities":["events","session_controls","mode_limit"],"max_mode":limit})).is_err());
        }
        assert!(accepted(&json!({"protocol":wire::PROTOCOL,"capabilities":["events"],"max_mode":"ask"})).is_err());
        assert!(accepted(&json!({"protocol":wire::PROTOCOL,"size":[80,24],"max_mode":"ask"})).is_err());
        assert_eq!(accepted(&json!({"protocol":wire::PROTOCOL,"capabilities":["events","session_controls","mode_limit"],"max_mode":"ask"})), Ok(None));
    }

    #[test]
    fn a_terminal_variable_decides_on_motion_before_the_setting_and_the_system() {
        let client = |variable: Option<&str>, system: bool| {
            let (mut client, _) = Client::fake(1);
            client.env.extend(variable.map(|value| ("AGENT_REDUCE_MOTION".to_string(), value.to_string())));
            client.reduce_motion = system;
            client
        };
        let settings = ["auto", "on", "off"];
        assert_eq!(settings.map(|setting| client(None, false).reduced_motion(setting)), [false, true, false]);
        assert_eq!(settings.map(|setting| client(None, true).reduced_motion(setting)), [true, true, false]);
        assert_eq!(settings.map(|setting| client(Some("1"), false).reduced_motion(setting)), [true; 3]);
        assert_eq!(settings.map(|setting| client(Some("0"), true).reduced_motion(setting)), [false; 3]);
        assert_eq!(settings.map(|setting| client(Some(""), true).reduced_motion(setting)), [true, true, false]);
    }

    #[test]
    fn a_hello_says_whether_to_reduce_motion_and_an_older_one_asks_for_nothing() {
        let attached = |more: Value| {
            let path = std::env::temp_dir().join(format!("agent-motion-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let listener = crate::local_socket::bind(&path).unwrap();
            let mut socket = crate::local_socket::connect(&path).unwrap();
            let stream = listener.incoming().next().unwrap().unwrap();
            let (events, inbox) = mpsc::channel();
            let serving = std::thread::spawn(move || serve_client(7, 42, stream, &events));
            let mut hello = json!({"protocol": wire::PROTOCOL, "size": [80, 24], "env": {}});
            hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            writeln!(socket, "{hello}").unwrap();
            let Ok(Msg::Attached(client)) = inbox.recv_timeout(Duration::from_secs(5)) else { panic!("no terminal attached") };
            let reduced = client.reduced_motion("auto");
            // Closed, not shut down: on a busy Mac a reader once slept through the shutdown of its peer.
            drop(socket);
            serving.join().unwrap();
            let _ = std::fs::remove_file(&path);
            reduced
        };
        assert!(!attached(json!({})));
        assert!(attached(json!({"reduce_motion": true})));
        assert!(!attached(json!({"reduce_motion": true, "env": {"AGENT_REDUCE_MOTION": "0"}})));
    }

    #[test]
    fn a_terminal_that_is_behind_skips_old_frames_and_nothing_else() {
        use crate::tui::render::{BRIGHT, span};
        let path = std::env::temp_dir().join(format!("agent-behind-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = crate::local_socket::bind(&path).unwrap();
        let mut socket = crate::local_socket::connect(&path).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let stream = listener.incoming().next().unwrap().unwrap();
        let (events, inbox) = mpsc::channel();
        std::thread::spawn(move || serve_client(7, 42, stream, &events));
        writeln!(socket, "{}", json!({"protocol": wire::PROTOCOL, "size": [80, 24], "env": {}})).unwrap();
        let next = || inbox.recv_timeout(Duration::from_secs(5)).unwrap();
        let Msg::Attached(mut client) = next() else { panic!("no terminal attached") };
        // Wider than any socket buffer, so the first frame stays unwritten until the terminal reads.
        let draw = |client: &mut Client, n: usize| client.draw(vec![vec![span(format!("{} {n}", "x".repeat(2_000_000)), BRIGHT)]], None, "dark", false, &[]);
        draw(&mut client, 0);
        for n in 1..=20 {
            client.queue(&format!("<{n}>"));
            client.send(json!({"copy": n}));
            draw(&mut client, n);
        }
        let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
        let mut read = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
        assert!(read()["server"].is_u64());
        assert!(read()["output"].as_str().unwrap().contains(" 0\x1b"));
        for n in 1..=20 {
            // Not assert_eq, which would print the 2 MB of an old frame.
            assert!(read() == json!({"copy": n}), "an old frame came before copy {n}");
        }
        assert!(matches!(next(), Msg::CaughtUp));
        draw(&mut client, 20);
        client.queue("<title>");
        let (left, leaving) = mpsc::channel();
        std::thread::spawn(move || {
            client.switch("studio", false);
            left.send(()).unwrap();
        });
        let newest = read()["output"].as_str().unwrap().to_string();
        assert!(newest.starts_with(&(1..=20).map(|n| format!("<{n}>")).collect::<String>()) && newest.contains(" 20\x1b"));
        assert_eq!(read(), json!({"output": "<title>"}));
        assert_eq!(read(), json!({"switch": "studio"}));
        leaving.recv_timeout(Duration::from_secs(5)).unwrap();
        // As a terminal does after a goodbye: on Windows the session's own shutdown does not wake its reader.
        drop((socket, lines));
        assert!(matches!(next(), Msg::Detached(7)));
        assert_eq!(inbox.recv_timeout(Duration::from_secs(5)).err(), Some(RecvTimeoutError::Disconnected));
        std::fs::remove_file(&path).unwrap();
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
        write_lines(&outbox, &mut out, Duration::from_millis(10), || {});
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
        let silent = from_terminal(7, &json!({"image": {"error": "No image in the clipboard"}, "silent": 3}));
        assert!(matches!(silent, Some(Msg::SilentImage(3, Err(_)))));
        assert!(matches!(from_terminal(7, &json!({"failed": "Cannot run pbcopy"})), Some(Msg::TerminalFailed(error)) if error == "Cannot run pbcopy"));
        assert!(matches!(from_terminal(7, &json!({"copied": true})), Some(Msg::TerminalCopied)));
        let place = json!({"place": {"environment": "studio", "environments": ["local", "studio"], "saved": []}});
        assert!(matches!(from_terminal(7, &place), Some(Msg::Place(7, place)) if place.environment == "studio" && place.environments.len() == 2 && place.saved.is_empty()));
        assert!(matches!(from_terminal(7, &json!({"light": true})), Some(Msg::Background(7, true))));
        assert!(from_terminal(7, &json!({"what": 1})).is_none());
    }

    #[test]
    fn a_window_line_becomes_a_prompt_a_cancel_or_an_answer() {
        assert!(matches!(from_window(3, false, &json!({"prompt": [{"type": "text", "text": "hi"}]})), Some(Msg::WindowPrompt {client: 3, id: None, blocks}) if blocks[0]["text"] == "hi"));
        assert!(matches!(from_window(3, false, &json!({"cancel": true})), Some(Msg::WindowCancel)));
        let answer = json!({"answer": {"id": "permission-1", "result": {"outcome": {"optionId": "allow_once"}}}});
        assert!(matches!(from_window(3, false, &answer), Some(Msg::WindowAnswer { client: 3, request, result }) if request == "permission-1" && result["outcome"]["optionId"] == "allow_once"));
        assert!(from_window(3, false, &json!({"input": {}})).is_none());
        let request = json!({"control":{"id":2,"method":"set_option","option":"mode","value":"full-access"}});
        assert!(from_window(3, false, &request).is_none());
        assert!(accepted(&json!({"protocol": wire::PROTOCOL, "capabilities": ["session_controls"]})).is_err());
    }
}
