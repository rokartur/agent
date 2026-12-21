//! Terminals for a paired device (MOB-05): the owner's login shell in a session's folder, opened, typed into and
//! read from a phone's browser. It is the widest thing client access gives, a shell as the owner, so it is given
//! narrowly:
//!
//! - only through client access's gate, under `terminal:operate`, which the owner grants at the computer in a
//!   pairing of its own, with a confirmation of its own; a pairing from before that grants nothing (ADR 0009);
//! - only to a device's browser, never to an outside agent or a linked computer;
//! - only over an `https://` address, or from this computer itself;
//! - only for a session a device may see, with no ceiling on its mode, in a project the owner trusted here;
//! - with no program, folder or variable a device could name: the login shell, in the session's folder.
//!
//! The gate answers the first three before it calls this module. They are asked again here, of what the gate hands
//! over (`policy.rs`), and so are the session's on every request, not only when a terminal opens.
//!
//! A terminal belongs to the device that opened it. The window's own terminals (`term.rs`) are another table: a
//! device sees none of them, and the window sees a device's only in the owner's list, where each can be ended. It
//! ends at once when its pairing ends, when client access or terminals go off, and when its session stops
//! qualifying (`registry.rs`). Nothing typed, nothing shown and no terminal's id is logged.
//!
//! Methods (`client_access::extend`), all under `terminal:operate`: `terminal_list`, `terminal_open`,
//! `terminal_write`, `terminal_resize`, `terminal_clear`, `terminal_close`. Output is a stream
//! (`client_access::mount`): `GET /client/v1/x/terminal/<id>/output?after=<count>`, which ends by itself every 30
//! seconds so the next one passes the gate again (`service.rs`).

mod buffer;
mod policy;
mod pty;
mod registry;
mod service;
#[cfg(test)]
mod tests;
mod wire;

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ade_core::store::Store;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::client_access::{self, Caller, Client, Failure, Gate, Head, Kinds, Lost, Methods, Names, Outcome, Reply, Response, Routes, Row, Scope};
use policy::{Gone, Refusal, Standing};
use registry::{Owner, Registry};
use service::{Service, Sessions};

/// A quiet stream says `ping` this often, as client access's own stream does.
const PING: Duration = Duration::from_secs(15);
/// How often terminals past their time, and those of sessions that stopped qualifying, are ended.
const SWEEP: Duration = Duration::from_secs(15);

/// The terminals of paired devices, from `start` on.
struct Terminals(Arc<Service>);

/// The owner's list of the terminals paired devices have open.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct MobileTerminalsView {
    /// Oldest first.
    pub terminals: Vec<MobileTerminalRow>,
    /// The most terminals one device runs, and all devices together.
    pub per_device: u32,
    pub in_all: u32,
    /// A running terminal ends when its device has not asked about it for this many minutes.
    pub idle_minutes: u32,
    /// The time on this computer, for "opened 5 minutes ago".
    pub now: u64,
}

/// A terminal a paired device opened.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct MobileTerminalRow {
    pub terminal: String,
    /// The pairing's id, as the client access page lists it, and the name the owner gave the device.
    pub client: String,
    pub device: String,
    pub session: String,
    /// The session's title; empty when it has none.
    pub title: String,
    /// "Terminal 2": its name on the device.
    pub label: String,
    /// Where its shell started.
    pub folder: String,
    pub running: bool,
    /// How the shell ended: "Exited with code 0.". Empty while it runs.
    pub how: String,
    pub created: u64,
    /// When the device last asked about it.
    pub active: u64,
    /// How many screens show it now.
    pub streams: u32,
}

/// Gives client access the terminal methods and the output stream. Called once at setup, before `client_access::start`.
/// Nothing is offered when the methods are refused: a table without them answers `unknown_method`.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let window = app.clone();
    let registry = Registry::new(
        Arc::new(pty::LoginShell),
        Arc::new(ade_core::store::now_ms),
        Arc::new(new_id),
        Arc::new(move || {
            let _ = window.emit("mobile-terminals", ());
        }),
    );
    let service = Arc::new(Service::new(registry, Arc::new(Known(app.clone()))));
    client_access::extend(app, Arc::new(Calls(service.clone())))?;
    client_access::mount(app, Arc::new(Output(service.clone())));
    app.manage(Terminals(service.clone()));
    let sweeper = Arc::downgrade(&service);
    std::thread::Builder::new()
        .name("device-terminal-sweep".into())
        .spawn(move || {
            loop {
                std::thread::sleep(SWEEP);
                let Some(service) = sweeper.upgrade() else { return };
                service.sweep();
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Ends every terminal as the app quits. Client access says `Lost::Access` too; either is enough.
pub fn stop(app: &AppHandle) {
    if let Some(state) = app.try_state::<Terminals>() {
        state.0.registry().end_all(Gone::Stopped);
    }
}

fn view(app: &AppHandle) -> MobileTerminalsView {
    let rows = app.try_state::<Terminals>().map(|state| state.0.registry().view()).unwrap_or_default();
    let titles: Vec<String> = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        rows.iter().map(|row| store.session(&row.session).map(|meta| meta.title).unwrap_or_default()).collect()
    };
    let terminals = rows
        .into_iter()
        .zip(titles)
        .map(|(row, title)| MobileTerminalRow {
            terminal: row.terminal,
            client: row.client,
            device: row.device,
            session: row.session,
            title,
            label: row.label,
            folder: row.folder,
            running: row.how.is_none(),
            how: row.how.unwrap_or_default(),
            created: row.created,
            active: row.active,
            streams: row.streams as u32,
        })
        .collect();
    MobileTerminalsView {
        terminals,
        per_device: policy::MAX_PER_CLIENT as u32,
        in_all: policy::MAX_RUNNING as u32,
        idle_minutes: (policy::IDLE_LIFE_MS / 60_000) as u32,
        now: ade_core::store::now_ms(),
    }
}

#[tauri::command]
pub async fn mobile_terminal_view(app: AppHandle) -> Result<MobileTerminalsView, String> {
    Ok(view(&app))
}

/// The owner ends one terminal of a paired device: its shell is hung up and the device is told why.
#[tauri::command]
pub async fn mobile_terminal_end(app: AppHandle, terminal: String) -> Result<MobileTerminalsView, String> {
    if let Some(state) = app.try_state::<Terminals>() {
        state.0.registry().end(&terminal);
    }
    Ok(view(&app))
}

/// The owner ends every terminal of every paired device. The devices stay paired.
#[tauri::command]
pub async fn mobile_terminal_end_all(app: AppHandle) -> Result<MobileTerminalsView, String> {
    if let Some(state) = app.try_state::<Terminals>() {
        state.0.registry().end_all(Gone::Ended);
    }
    Ok(view(&app))
}

/// 128 random bits as hex: a terminal's id. It names a terminal to the device that owns it and admits nobody.
fn new_id() -> Result<String, String> {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "The system gave no random bytes. Nothing was started.".to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The app's sessions, as the terminals ask about them: read anew for every request.
struct Known(AppHandle);

impl Sessions for Known {
    fn session(&self, id: &str) -> Option<policy::Session> {
        let (meta, limit) = {
            let store = self.0.state::<Mutex<Store>>();
            let store = store.lock().unwrap();
            let meta = store.session(id)?;
            let limit = ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode);
            (meta, limit)
        };
        let folder = PathBuf::from(&meta.cwd);
        // The device's own approvals in ~/.agents/settings.json: a project cannot trust itself.
        let trusted = std::env::home_dir().filter(|home| home.is_absolute()).is_some_and(|home| crate::tool_settings::trusted(&home, &folder));
        Some(policy::Session { private: meta.private || ade_core::agents::attach::private_command(&meta.command), limit, trusted, folder })
    }
}

/// What the gate knows of who asks, for the second asking of what it already answered.
fn standing<'a>(kind: &'a str, client: &Client, sealed: bool) -> Standing<'a> {
    Standing { kind, granted: client.allows(Scope::Terminal), sealed }
}

fn owner(client: &Client) -> Owner<'_> {
    Owner { id: &client.id, label: &client.label }
}

/// A refusal as a method's failure. The gate maps each to the status `Refusal::status` names.
fn failure(refusal: Refusal) -> Failure {
    let message = refusal.message();
    match refusal {
        Refusal::Invalid(_) => Failure::Params(message),
        Refusal::TooMany(_) | Refusal::Full => Failure::Busy(message),
        Refusal::Streams => Failure::Limit(message),
        Refusal::NoSession(_) | Refusal::NoTerminal => Failure::Missing(message),
        Refusal::NotADevice | Refusal::Ungranted | Refusal::Unsealed | Refusal::Limited(_) | Refusal::Untrusted => Failure::Forbidden(message),
        Refusal::NoFolder | Refusal::Unavailable(_) | Refusal::Unresized(_) => Failure::Unavailable(message),
        Refusal::Over => Failure::Refused(message),
    }
}

/// A refusal as the answer of the output route. Its words pass the log's redaction, as a method's failure does.
fn refused(refusal: Refusal) -> Response {
    let (status, code) = refusal.status();
    Response::error(status, code, &ade_core::log::redact(&refusal.message()))
}

/// The six methods client access's table gets.
struct Calls(Arc<Service>);

impl Methods for Calls {
    fn rows(&self) -> Vec<Row> {
        service::METHODS.iter().map(|method| Row { name: method.name, scope: Scope::Terminal, names: if method.of_session { Names::Id } else { Names::None }, kinds: Kinds::DEVICE }).collect()
    }

    fn call(&self, caller: &Caller<'_>, method: &str, params: Value) -> Result<Reply, Failure> {
        let client = caller.client();
        self.0.call(standing(caller.kind(), client, caller.encrypted() || caller.loopback()), owner(client), method, params).map(Reply::Json).map_err(failure)
    }

    /// Runs in the thread that revokes, before it returns: the shells are hung up here, and nothing is waited for.
    fn lost(&self, what: &Lost<'_>) {
        let registry = self.0.registry();
        match what {
            Lost::Client { id, .. } => registry.drop_client(id, Gone::Revoked),
            Lost::Access => registry.end_all(Gone::Stopped),
            Lost::Scope(Scope::Terminal) => registry.end_all(Gone::Policy),
            Lost::Scope(_) => 0,
        };
    }
}

/// The stream of one terminal's output.
struct Output(Arc<Service>);

impl Routes for Output {
    fn owns(&self, path: &str) -> bool {
        wire::terminal_of_path(path).is_some()
    }

    fn handle(&self, gate: &Gate<'_>, head: &mut Head, _body: &mut dyn Read) -> Outcome {
        self.stream(gate, head).unwrap_or_else(Outcome::Answer)
    }
}

impl Output {
    fn stream(&self, gate: &Gate<'_>, head: &Head) -> Result<Outcome, Response> {
        if head.method != "GET" {
            return Err(Response::error(405, "method_not_allowed", "A terminal's output is read with GET.").with("Allow", "GET"));
        }
        let Some(terminal) = wire::terminal_of_path(&head.path) else {
            return Err(refused(Refusal::NoTerminal));
        };
        let client = gate.client(head)?;
        gate.require(&client, Scope::Terminal)?;
        let session = self.0.registry().session_of(&client.id, terminal).map_err(refused)?;
        gate.shared(&session)?;
        let sealed = gate.encrypted() || gate.loopback();
        let after = head.query_value("after");
        let (follower, hello) = self.0.follow(standing(&client.kind, &client, sealed), owner(&client), terminal, after.as_deref()).map_err(refused)?;
        // The gate asks about the pairing again before every write: a device that lost it gets not one byte more.
        gate.stream(&client, Scope::Terminal, "text/event-stream", Vec::new(), move |out| {
            let _ = service::stream(&hello, follower, out, Duration::from_millis(policy::STREAM_LIFE_MS), PING);
        })
    }
}

#[cfg(test)]
mod bindings {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/mobile-terminal-bindings.ts");

    /// The web's types for the owner's list follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri`
    /// rewrites them.
    #[test]
    fn mobile_terminal_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<MobileTerminalsView>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/mobile_terminal.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file, as it has no exception for it: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/mobile-terminal-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }

    #[test]
    fn every_refusal_is_a_failure_of_the_status_it_names() {
        let cases = [
            (Refusal::Invalid("x".into()), 400),
            (Refusal::NotADevice, 403),
            (Refusal::Ungranted, 403),
            (Refusal::Unsealed, 403),
            (Refusal::Limited("plan".into()), 403),
            (Refusal::Untrusted, 403),
            (Refusal::NoSession("s".into()), 404),
            (Refusal::NoTerminal, 404),
            (Refusal::Over, 409),
            (Refusal::TooMany(policy::Limit::Device), 409),
            (Refusal::Full, 409),
            (Refusal::Streams, 429),
            (Refusal::NoFolder, 503),
            (Refusal::Unavailable("x".into()), 503),
            (Refusal::Unresized("x".into()), 503),
        ];
        for (refusal, status) in cases {
            assert_eq!(refusal.status().0, status, "{refusal:?}");
            let same = match failure(refusal.clone()) {
                Failure::Params(_) => status == 400,
                Failure::Forbidden(_) => status == 403,
                Failure::Missing(_) => status == 404,
                Failure::Refused(_) | Failure::Busy(_) => status == 409,
                Failure::Limit(_) => status == 429,
                Failure::Unavailable(_) => status == 503,
            };
            assert!(same, "{refusal:?}");
        }
        assert_eq!(failure(Refusal::NoSession("open".into())), Failure::Missing("no session open".into()), "the gate's own words for a session that is not there");
    }

    #[test]
    fn the_table_is_six_methods_of_a_devices_terminal_scope() {
        let names: Vec<&str> = service::METHODS.iter().map(|method| method.name).collect();
        assert_eq!(names, ["terminal_list", "terminal_open", "terminal_write", "terminal_resize", "terminal_clear", "terminal_close"]);
        assert!(service::METHODS.iter().all(|method| method.of_session == matches!(method.name, "terminal_list" | "terminal_open")));
        assert_eq!(Scope::Terminal.name(), "terminal:operate");
    }
}
