//! The one seam between ade-core and the web: plain commands, and each window's agent events as one Channel
//! message per frame. The TypeScript side of every type here is generated into `ade/web/src/bindings.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ade_core::agents::{self, Agent, Launch};
use ade_core::event::Event;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Window};

/// One frame at 120 Hz: a burst of events reaches the page at most this often (mechanic 1 in `plans/ade.md`).
const FRAME: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct Update {
    pub session: u32,
    pub event: Event,
}

#[derive(Default)]
pub struct Sessions {
    next: AtomicU32,
    agents: Mutex<HashMap<u32, Arc<Agent>>>,
    /// Each window's coalescer, by window label. A page that reloads subscribes again and replaces its own.
    windows: Mutex<HashMap<String, async_channel::Sender<Update>>>,
    /// The sessions whose turn runs, and the wake hold they keep while any does.
    // shortcut: always held, the `keep_awake` setting reaches this app with the settings in #511.
    running: Mutex<(HashSet<u32>, Option<ade_core::awake::Hold>)>,
}

impl Sessions {
    /// Whether any session's turn runs.
    pub fn working(&self) -> bool {
        !self.running.lock().unwrap().0.is_empty()
    }

    /// Marks `session`'s turn running or ended, and keeps the computer awake while any runs.
    fn set_running(&self, session: u32, running: bool) {
        let mut guard = self.running.lock().unwrap();
        let (sessions, hold) = &mut *guard;
        if running {
            sessions.insert(session);
        } else {
            sessions.remove(&session);
        }
        if sessions.is_empty() {
            *hold = None;
        } else if hold.is_none() {
            *hold = ade_core::awake::hold().map_err(|error| eprintln!("ade: {error}")).ok();
        }
    }
}

#[tauri::command]
pub fn subscribe(window: Window, sessions: State<Sessions>, channel: Channel<Vec<Update>>) {
    let (updates, received) = async_channel::unbounded();
    sessions.windows.lock().unwrap().insert(window.label().to_string(), updates);
    std::thread::spawn(move || coalesce(&received, &channel));
}

/// Starts `command` in `cwd` as a new session whose events go to the calling window.
#[tauri::command]
pub async fn start_session(app: AppHandle, window: Window, command: Vec<String>, cwd: String) -> Result<u32, String> {
    let sessions = app.state::<Sessions>();
    let session = sessions.next.fetch_add(1, Ordering::Relaxed);
    let (events, received) = async_channel::unbounded();
    let label = window.label().to_string();
    let forwarder = app.clone();
    std::thread::spawn(move || {
        while let Ok(event) = received.recv_blocking() {
            let windows = forwarder.state::<Sessions>().windows.lock().unwrap().get(&label).cloned();
            if let Some(updates) = windows {
                let _ = updates.send_blocking(Update { session, event });
            }
        }
    });
    let agent = agents::start(&command, &Launch::default(), &cwd, "", events).await?;
    sessions.agents.lock().unwrap().insert(session, Arc::new(agent));
    Ok(session)
}

/// Sends a text prompt and resolves with ACP's stop reason when the turn ends.
#[tauri::command]
pub async fn send_prompt(sessions: State<'_, Sessions>, session: u32, text: String) -> Result<String, String> {
    let agent = agent(&sessions, session)?;
    sessions.set_running(session, true);
    let answer = agent.prompt(vec![json!({"type": "text", "text": text})]).await;
    sessions.set_running(session, false);
    Ok(answer?.0)
}

#[tauri::command]
pub fn cancel_turn(sessions: State<Sessions>, session: u32) -> Result<(), String> {
    agent(&sessions, session)?.cancel()
}

/// Answers the permission request or question `request` of an `Event::Permission` or `Event::Question`.
#[tauri::command]
pub fn answer(sessions: State<Sessions>, session: u32, request: Value, answer: Value) -> Result<(), String> {
    agent(&sessions, session)?.answer(&request, answer)
}

/// Dropping the agent closes its process.
#[tauri::command]
pub fn close_session(sessions: State<Sessions>, session: u32) {
    sessions.agents.lock().unwrap().remove(&session);
}

fn agent(sessions: &Sessions, session: u32) -> Result<Arc<Agent>, String> {
    sessions.agents.lock().unwrap().get(&session).cloned().ok_or_else(|| format!("No session {session}."))
}

/// The first update after idle goes at once; a burst goes as one message per frame.
fn coalesce(updates: &async_channel::Receiver<Update>, channel: &Channel<Vec<Update>>) {
    while let Ok(first) = updates.recv_blocking() {
        let mut batch = vec![first];
        while !batch.is_empty() {
            batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
            if channel.send(std::mem::take(&mut batch)).is_err() {
                return;
            }
            std::thread::sleep(FRAME);
            batch.extend(std::iter::from_fn(|| updates.try_recv().ok()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/bindings.ts");

    /// The CI check that the web's types follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn bindings_match_the_rust_types() {
        // Every integer the contract sends (seq, milliseconds, counts) stays below 2^53, which a JS number holds exactly.
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<Update>()
                .register::<crate::LaunchInfo>()
                .register::<crate::os::Opened>()
                .register::<ade_core::layout::Layout>()
                .register::<crate::window::SessionInfo>()
                .register::<crate::sidebar::Listing>()
                .register::<ade_core::sidebar::View>()
                .register::<ade_core::sidebar::Filed>()
                .register::<ade_core::sidebar::Card>()
                .register::<crate::thread::Transcript>(),
        );
        // The `_Serialize` shapes are what Rust sends; serde defaults make the `_Deserialize` ones looser.
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        assert!(std::fs::read_to_string(BINDINGS).unwrap() == bindings, "ade/web/src/bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri");
    }
}
