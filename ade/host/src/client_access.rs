//! Client access: the owner's other devices reach this computer's sessions (HOST-01, HOST-03, HOST-04, and the
//! transport of MOB-01 to MOB-08 in `plans/ade-t3-parity.md`), without T3 Connect and without a relay.
//!
//! It is off until the owner turns it on in the settings. On, it listens on 127.0.0.1 (`server`): this module starts
//! no tunnel and no service, and runs no command for the owner. A device arrives through a route the owner made
//! themselves, such as Tailscale HTTPS or an `ssh -L` forward to the port, and under an address the owner declared
//! here; a request under any other name is refused (`address`). Network access, a second switch that is off as well,
//! adds listeners on this computer's addresses of the local networks the owner allowed (`network`). A device pairs with a
//! one-time code, shown as a code, a link and a QR code, for the scopes the owner chose (`scope`); the owner sees
//! every paired device and revokes one with a call that also ends what it has open (`model`, `hub`). A device unused
//! for 30 days pairs again.
//!
//! This is not the session socket of `agent serve` (ADR 0002): that stays a Unix socket for the user's own processes
//! and is not reachable from here. A paired device calls the methods of one closed table (`api::METHODS`), each of
//! which ends in the command the app's own window calls for the same thing (`backend`).
//!
//! Another module serves more of the listener through `mount`, with this one's admission, tokens and scopes.

mod address;
pub mod api;
pub(crate) mod backend;
mod extensions;
pub(crate) mod http;
mod hub;
mod interfaces;
mod last_turns;
mod model;
mod network;
mod outputs;
mod outside;
mod page;
mod qr;
mod queue;
mod scope;
pub(crate) mod secret;
mod sent;
mod server;
mod tasks;
pub(crate) mod uploads;

use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::shell::{AppHandle, State};
use serde::Serialize;

// What a module that mounts routes is written against.
#[allow(unused_imports)]
pub use api::{FULL, Gate, Names, OUTSIDE, Outcome, Routes, asks_first};
#[allow(unused_imports)]
pub use backend::{Failure, Reply};
pub use extensions::{Caller, Kinds, Lost, Methods, Row};
#[allow(unused_imports)]
pub use http::{Head, Response, write_event};
#[allow(unused_imports)]
pub use hub::{End, Follow, Item, Stream};
#[allow(unused_imports)]
pub use model::Client;
#[cfg(unix)]
pub use model::PAIRING_LIFE_MS;
pub use outputs::{SUBMIT, tool as submit_tool};
pub use scope::{Scope, ScopeOption};

/// For the tests of a module that mounts routes: client access turned on over an app that is not there, a pairing in
/// one call, and requests as HTTP text through the same admission, tokens and scopes as the listener's.
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) mod testing {
    pub(crate) use super::api::tests::{Lab, NOW, Request, request};
}

/// The window event that says the settings' view changed: a device paired, connected, left, or was revoked.
pub const CHANGED: &str = "client-access";
/// The window event that says the messages waiting in a session, its payload, changed.
pub const QUEUED: &str = "queued-messages";
/// An outside app or this computer's command line changed the list of projects.
pub const PROJECTS_CHANGED: &str = "projects-changed";
/// The name the records of every session are taken under, beside the windows' own.
const TAP: &str = "client-access";
/// The app's own event for a session whose turn started or ended.
const PROGRESS: &str = "session-progress";

pub struct ClientAccess {
    context: Arc<api::Context>,
    running: Mutex<Option<Running>>,
    /// Why client access is on and not running.
    problem: Mutex<String>,
    interfaces: network::Read,
}

struct Running {
    server: server::Server,
    /// None while network access is off.
    network: Option<network::Network>,
    progress: crate::shell::EventId,
}

/// The client access page of the settings.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ClientAccessView {
    /// The owner turned it on.
    pub enabled: bool,
    /// A browser still requires a separate, confirmed terminal pairing.
    pub terminals: bool,
    /// The listener is up.
    pub running: bool,
    /// The listener's port, kept from the first start on; 0 before it.
    pub port: u16,
    /// `http://127.0.0.1:<port>`, what a forward or a proxy of the owner's points at. Empty before the first start.
    pub local: String,
    /// Why it is on and not running, or why its settings cannot be used. Empty when nothing is wrong.
    pub problem: String,
    /// The settings file cannot be used, so nothing can be changed here.
    pub locked: bool,
    /// Which connections the managed policy refuses, and who set it. Empty when it refuses none or `locked` is set.
    pub restricted: String,
    pub network: NetworkView,
    pub addresses: Vec<AddressView>,
    pub clients: Vec<ClientView>,
    pub pairings: Vec<PairingView>,
    /// What a pairing may be given.
    pub scopes: Vec<ScopeOption>,
    /// This build serves the mobile client. Without it a paired device gets the pairing page alone.
    pub mobile: bool,
    /// A device unused for this many days pairs again.
    pub idle_days: u32,
    /// A pairing code works for this many minutes.
    pub pairing_minutes: u32,
    /// The time on this computer, for "expires in".
    pub now: u64,
}

/// Network access: devices on this computer's local networks reach it without a route of the owner's.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct NetworkView {
    /// The owner allowed a local network. `addresses` says whether this computer is on it now.
    pub enabled: bool,
    /// Why an address on an allowed network has no listener. Empty when nothing is wrong.
    pub problem: String,
    /// This computer's addresses on private networks now.
    pub addresses: Vec<NetworkAddressView>,
}

/// One of this computer's addresses on a private network.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct NetworkAddressView {
    pub address: String,
    /// What a device opens, `http://<address>:<port>`.
    pub origin: String,
    /// The network by its range and its router, such as `192.168.1.0/24@a4:2b:…`: what the owner allows.
    pub network: String,
    /// Agent knows the network's router. Without one it knows the network by its range alone.
    pub router: bool,
    /// What the system calls it, such as `en0`.
    pub interface: String,
    /// A program on this computer made the adapter: for virtual machines, containers or a VPN.
    pub software: bool,
    pub allowed: bool,
    pub listening: bool,
}

/// An address the owner declared.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct AddressView {
    pub origin: String,
    /// Encrypted on the way. Plain `http://` is accepted only inside the owner's own network or tailnet.
    pub https: bool,
}

/// A paired device.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ClientView {
    pub id: String,
    pub label: String,
    /// What the device called itself when it paired.
    pub device: String,
    /// Empty for a device's browser; `agent` for an outside agent.
    pub kind: String,
    /// The scope names it was paired with; one this version does not know grants nothing.
    pub scopes: Vec<String>,
    /// What the owner let an outside app do; null for a device and a linked computer, whose scopes say it.
    pub level: Option<crate::linked_hosts::Access>,
    pub created: u64,
    pub last_seen: u64,
    /// When it has to pair again unless it is used before.
    pub expires: u64,
    /// The address it paired through.
    pub via: String,
    /// Its live connections now.
    pub connected: u32,
}

/// A pairing waiting for its code, without the code.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PairingView {
    pub id: String,
    pub label: String,
    /// Omitted for devices. A dedicated pairing can be cancelled here but only its own dialog shows its code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub scopes: Vec<Scope>,
    /// As in `ClientView`.
    pub level: Option<crate::linked_hosts::Access>,
    /// The origin its link opens.
    pub address: String,
    pub created: u64,
    pub expires: u64,
}

/// A pairing's secret, for the owner's own window: the code to type, the link to open, and the link as a QR code. It
/// has no `Debug`, so it is not printed by accident.
#[derive(Clone, Serialize, specta::Type)]
pub struct PairingTicket {
    pub id: String,
    /// `XXXX-XXXX-XXXX`.
    pub code: String,
    pub link: String,
    pub address: String,
    pub scopes: Vec<Scope>,
    pub expires: u64,
    /// None when the link is too long to draw.
    pub qr: Option<QrCode>,
}

/// A QR code as one SVG path in a square of `size` units, its quiet zone included.
#[derive(Clone, Serialize, specta::Type)]
pub struct QrCode {
    pub size: u32,
    pub path: String,
}

impl ClientAccess {
    /// Reads the settings under `root`, the app's own folder. Nothing listens and nothing is written.
    pub fn open(root: &Path) -> ClientAccess {
        ClientAccess { context: api::Context::new(root), running: Mutex::default(), problem: Mutex::default(), interfaces: Arc::new(interfaces::interfaces) }
    }

    pub fn apply_policy(&self, policy: &ade_core::policy::Policy) -> Result<(), String> {
        // Revoke pairings before starting the listener, even if a later policy allows new devices.
        self.context.access.lock().unwrap().restrict(self.context.now(), policy.allows("local-browser"), policy.allows("remote"), &policy.owner())
    }

    /// Whether a paired device has this thread on its screen.
    pub fn shows(&self, session: &str) -> bool {
        self.context.hub.is_viewed(session)
    }

    fn view(&self) -> ClientAccessView {
        let (running, network_problem) = {
            let running = self.running.lock().unwrap();
            (running.is_some(), running.as_ref().and_then(|running| running.network.as_ref()).map(network::Network::problem).unwrap_or_default())
        };
        let interfaces = (self.interfaces)();
        let connected = self.context.hub.connected();
        let now = self.context.now();
        let mobile = self.context.asset("mobile.html").is_some();
        let access = self.context.access.lock().unwrap();
        let problem = match access.locked() {
            Some(reason) => reason.to_string(),
            None if access.enabled() && !running => self.problem.lock().unwrap().clone(),
            None => String::new(),
        };
        ClientAccessView {
            enabled: access.enabled(),
            terminals: access.terminals(),
            running,
            port: access.port(),
            local: if access.port() == 0 { String::new() } else { address::loopback(access.port()) },
            problem,
            locked: access.locked().is_some(),
            restricted: access.restricted().unwrap_or_default().into(),
            network: NetworkView {
                enabled: !access.networks().is_empty(),
                problem: network_problem,
                addresses: interfaces
                    .into_iter()
                    .map(|found| {
                        let (network, origin) = (found.network(), network::origin(found.lan.ip, access.port()));
                        let listening = access.open_at(&origin);
                        NetworkAddressView {
                            address: found.lan.ip.to_string(),
                            allowed: listening || access.networks().contains(&network),
                            listening,
                            origin,
                            network,
                            router: found.router.is_some(),
                            interface: found.name,
                            software: found.software,
                        }
                    })
                    .collect(),
            },
            addresses: access.addresses().iter().map(|address| AddressView { origin: address.origin(), https: address.https }).collect(),
            clients: access
                .clients()
                .iter()
                .map(|client| ClientView {
                    id: client.id.clone(),
                    label: client.label.clone(),
                    device: client.device.clone(),
                    kind: client.kind.clone(),
                    scopes: client.scopes.iter().filter(|name| name.as_str() != Scope::Terminal.name() || client.allows(Scope::Terminal)).cloned().collect(),
                    level: client.level(),
                    created: client.created,
                    last_seen: client.last_seen,
                    expires: client.expires(),
                    via: client.via.clone(),
                    connected: connected.get(&client.id).copied().unwrap_or(0),
                })
                .collect(),
            pairings: access
                .pairings()
                .iter()
                .filter(|pairing| now < pairing.expires)
                .map(|pairing| PairingView {
                    id: pairing.id.clone(),
                    label: pairing.label.clone(),
                    kind: (!pairing.kind.is_empty()).then(|| pairing.kind.clone()),
                    scopes: pairing.scopes.clone(),
                    level: pairing.level(),
                    address: pairing.address.clone(),
                    created: pairing.created,
                    expires: pairing.expires,
                })
                .collect(),
            scopes: scope::options(),
            mobile,
            idle_days: (model::IDLE_LIFE_MS / (24 * 60 * 60 * 1000)) as u32,
            pairing_minutes: (model::PAIRING_LIFE_MS / (60 * 1000)) as u32,
            now,
        }
    }

    /// Prevent a concurrent client access request from starting the listener during the switch.
    pub(crate) fn with_listener_off<T>(&self, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let running = self.running.lock().unwrap();
        if running.is_some() || self.context.access.lock().unwrap().enabled() {
            return Err("Turn off client access before turning on Remote only.".into());
        }
        change()
    }

    /// Starts the listener on the kept port, or on one the system picks the first time. Client access is saved as on
    /// only once it listens.
    fn listen(&self, app: &AppHandle) -> Result<(), String> {
        let root = app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().root.clone();
        let mut running = self.running.lock().unwrap();
        crate::environments::require_local_host(&root)?;
        if running.is_some() {
            return Ok(());
        }
        if let Some(reason) = self.context.access.lock().unwrap().locked() {
            return Err(reason.to_string());
        }
        let port = self.context.access.lock().unwrap().port();
        let started = server::Server::start(self.context.clone(), port).and_then(|server| {
            self.context.access.lock().unwrap().set_enabled(true, Some(server.port()))?;
            Ok(server)
        });
        let server = match started {
            Ok(server) => server,
            Err(problem) => {
                *self.problem.lock().unwrap() = problem.clone();
                return Err(problem);
            }
        };
        self.problem.lock().unwrap().clear();
        self.context.uploads.load(self.context.now());
        *running = Some(Running { network: self.join_networks(server.port()), server, progress: follow(app, &self.context) });
        Ok(())
    }

    /// Listens on the local networks the owner allowed, if any.
    fn join_networks(&self, port: u16) -> Option<network::Network> {
        let on = !self.context.access.lock().unwrap().networks().is_empty();
        on.then(|| network::Network::start(self.context.clone(), port, self.interfaces.clone()))
    }

    /// Allows exactly `networks` and brings the listeners in line.
    fn allow_networks(&self, running: &mut Running, networks: Vec<String>) -> Result<(), String> {
        self.context.access.lock().unwrap().set_networks(networks)?;
        match &running.network {
            Some(network) if !self.context.access.lock().unwrap().networks().is_empty() => network.follow(),
            _ => {
                running.network = None;
                running.network = self.join_networks(running.server.port());
            }
        }
        Ok(())
    }

    /// Opens the listeners on `networks`, beside those already allowed, or closes them all when there are none, and
    /// ends the connections open now. When none of the new ones can be listened on, nothing changes: the listeners
    /// from before never closed, and what is open there goes on.
    fn set_networks(&self, networks: &[String]) -> Result<(), String> {
        let mut running = self.running.lock().unwrap();
        let before = self.context.access.lock().unwrap().networks().to_vec();
        let Some(running) = running.as_mut() else {
            if networks.is_empty() {
                return self.context.access.lock().unwrap().set_networks(Vec::new());
            }
            return Err("Turn client access on first. Nothing was changed.".into());
        };
        let here = (self.interfaces)();
        // The owner agreed to the networks the question named. One this computer left meanwhile is not opened later.
        if networks.iter().any(|network| !here.iter().any(|found| found.network() == *network)) {
            return Err("This computer's network changed. Look at its addresses again. Nothing was changed.".into());
        }
        let mut wanted = if networks.is_empty() { Vec::new() } else { before.clone() };
        wanted.extend(networks.iter().filter(|network| !before.contains(network)).cloned());
        self.allow_networks(running, wanted)?;
        let problem = running.network.as_ref().map(network::Network::problem).unwrap_or_default();
        let opened = || {
            let access = self.context.access.lock().unwrap();
            here.iter().any(|found| networks.contains(&found.network()) && access.open_at(&network::origin(found.lan.ip, access.port())))
        };
        if !networks.is_empty() && !opened() {
            self.allow_networks(running, before)?;
            return Err(format!("{problem} Nothing was changed.").trim_start().into());
        }
        self.context.reconfigured();
        Ok(())
    }

    /// Closes the port and ends what was open. Returns once nothing listens.
    fn silence(&self, app: &AppHandle) {
        let Some(running) = self.running.lock().unwrap().take() else { return };
        app.unlisten(running.progress);
        app.state::<crate::ipc::Sessions>().forget_window(TAP);
        drop(running.network);
        drop(running.server);
        self.context.stopped();
    }

    fn ticket(pairing: &model::Pairing) -> PairingTicket {
        let link = if pairing.kind.is_empty() { pairing.link() } else { String::new() };
        let qr = if link.is_empty() { None } else { qr::encode(link.as_bytes()).map(|matrix| QrCode { size: (matrix.size + 2 * qr::QUIET) as u32, path: matrix.path() }) };
        PairingTicket { id: pairing.id.clone(), code: secret::grouped(pairing.code()), link, address: pairing.address.clone(), scopes: pairing.scopes.clone(), expires: pairing.expires, qr }
    }
}

/// Takes what the app says of its sessions for as long as the listener runs: every new record, and each turn that
/// starts or ends. `silence` ends both.
fn follow(app: &AppHandle, context: &Arc<api::Context>) -> crate::shell::EventId {
    let updates = app.state::<crate::ipc::Sessions>().tap(TAP);
    let records = context.clone();
    let spawned = std::thread::Builder::new().name("client-access-records".into()).spawn(move || {
        while let Ok(update) = updates.recv_blocking() {
            records.record(&update);
        }
    });
    if let Err(error) = spawned {
        // The streams then carry no records; a client still reads a transcript when it asks.
        app.state::<crate::ipc::Sessions>().forget_window(TAP);
        eprintln!("ade: client access: no live records: {error}");
    }
    let hub = context.hub.clone();
    app.listen(PROGRESS, move |_| hub.sessions_changed())
}

/// Where the page phones and browsers get is: a folder of files beside the program, built from `ade/web`.
fn web_files() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let beside = if cfg!(target_os = "macos") { exe.parent()?.parent()?.join("Resources/web") } else { exe.parent()?.join("web") };
    let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/dist");
    [Some(beside), cfg!(debug_assertions).then_some(built)].into_iter().flatten().find(|folder| folder.join("mobile.html").is_file())
}

/// The page's files by their path, and nothing the folder does not hold under that very name.
fn assets() -> api::Assets {
    let folder = web_files();
    Box::new(move |path| {
        let plain = std::path::Path::new(path).components().all(|part| matches!(part, std::path::Component::Normal(_)));
        let bytes = std::fs::read(folder.as_ref().filter(|_| plain)?.join(path)).ok()?;
        Some((bytes, "application/octet-stream".into()))
    })
}

/// A turn of session `id` ended: the next message that waits there may go.
pub fn turn_over(app: &AppHandle, id: &str, stop_reason: &str) {
    if let Some(state) = app.try_state::<ClientAccess>() {
        state.context.turn_over(id, stop_reason);
    }
}

/// A message an outside app or this computer's command line left for a session, as the session's own window shows it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
    /// The app that sent it, by the name the owner gave it.
    pub from: String,
    /// It waits for someone to send it on: the turn before it was stopped or failed, or Agent restarted.
    pub held: bool,
    /// Why the session refused it; empty otherwise.
    pub error: String,
}

#[tauri::command]
pub fn queued_messages(state: State<'_, ClientAccess>, session: String) -> Vec<QueuedMessage> {
    state.context.waiting(&session)
}

/// Takes a waiting message out of its session's queue.
#[tauri::command]
pub fn queued_message_cancel(state: State<'_, ClientAccess>, session: String, id: String) -> Result<(), String> {
    state.context.cancel_waiting(&session, &id)
}

/// Sends a waiting message now: into the turn that runs, or as the session's next.
#[tauri::command]
pub async fn queued_message_send(app: AppHandle, session: String, id: String) -> Result<(), String> {
    let context = app.state::<ClientAccess>().context.clone();
    crate::shell::task::spawn_blocking(move || context.send_waiting(&session, &id)).await.map_err(|error| error.to_string())?
}

/// Calls `ask` with the gate of this computer's own command line, which works with client access off, and with the
/// client it is there.
pub fn as_owner<T>(app: &AppHandle, ask: impl FnOnce(&Gate<'_>, &Client) -> T) -> T {
    let context = app.state::<ClientAccess>().context.clone();
    let (gate, client) = api::owner_gate(&context);
    ask(&gate, &client)
}

/// Calls `ask` as `session`, a thread of this computer, which works with client access off.
pub fn as_thread<T>(app: &AppHandle, session: &str, ask: impl FnOnce(&Gate<'_>, &Client) -> T) -> Result<T, String> {
    let context = app.state::<ClientAccess>().context.clone();
    let (gate, client) = api::thread_gate(&context, session).map_err(|_| "Agent is still starting. Try again shortly.")?;
    Ok(ask(&gate, &client))
}

/// Refuses to send a scheduled run's prompt into the turn of a session that runs looser than `limit`.
pub fn within_limit(app: &AppHandle, session: &str, limit: &str) -> Result<(), String> {
    api::within_limit(&backend::App::new(app), session, limit)
}

/// Takes the result the agent of `session` hands in for its turn, whose message asked for one as data.
pub fn submit_output(app: &AppHandle, session: &str, input: &serde_json::Value) -> Result<serde_json::Value, String> {
    let text = input["json"].as_str().ok_or("`json` is the result as JSON text.")?;
    app.state::<ClientAccess>().context.outputs.submit(session, text)
}

/// What `serve` opens for as long as it runs. The window's own settings stay as they are.
#[cfg(unix)]
#[derive(Debug, PartialEq)]
pub struct Opening {
    /// The listener's port; the one kept from before when none is given.
    pub port: Option<u16>,
    /// Lets a local network in: that of this address of the computer, or its only one when the text is empty.
    pub lan: Option<String>,
    /// The address of a route the owner made, such as Tailscale HTTPS.
    pub address: Option<String>,
    pub terminals: bool,
}

/// Starts the listener for `serve`. The address its pairing links open; None for this computer's own.
#[cfg(unix)]
pub fn serve(app: &AppHandle, opening: &Opening) -> Result<Option<String>, String> {
    let state = app.state::<ClientAccess>();
    if state.context.asset("mobile.html").is_none() {
        return Err("This build carries no page for a browser. Run `bun run build` in ade/web first.".into());
    }
    let mut address = None;
    {
        let mut access = state.context.access.lock().unwrap();
        access.lend(opening.port, opening.terminals)?;
        if let Some(url) = &opening.address {
            address = Some(access.add_address(url)?);
        }
    }
    state.listen(app)?;
    if let Some(asked) = &opening.lan {
        let found = local_network((state.interfaces)(), asked)?;
        state.set_networks(&[found.network()])?;
        let port = state.context.access.lock().unwrap().port();
        address.get_or_insert_with(|| network::origin(found.lan.ip, port));
    }
    Ok(address)
}

/// The interface whose network `--lan` lets in. One is picked only where there is nothing to choose from, as in the
/// window's question.
#[cfg(unix)]
fn local_network(found: Vec<interfaces::Interface>, asked: &str) -> Result<interfaces::Interface, String> {
    if !asked.is_empty() {
        return found.into_iter().find(|one| one.lan.ip.to_string() == asked).ok_or_else(|| format!("{asked} is not an address of this computer on a private network."));
    }
    let hardware = found.iter().any(|one| !one.software);
    let picked: Vec<_> = found.into_iter().filter(|one| !(hardware && one.software)).collect();
    let Some(first) = picked.first() else { return Err("This computer has no address on a private network.".into()) };
    if picked.iter().any(|one| one.network() != first.network()) {
        let choices: Vec<String> = picked.iter().map(|one| format!("--lan={} ({})", one.lan.ip, one.name)).collect();
        return Err(format!("This computer is on more than one local network. Choose one: {}.", choices.join(", ")));
    }
    Ok(first.clone())
}

/// A pairing for the terminal that runs `serve`, and its link as a QR code in text.
#[cfg(unix)]
pub fn invite(app: &AppHandle, address: Option<&str>, colors: bool) -> Result<(PairingTicket, String), String> {
    let ticket = issue(app, |access, now| access.pair_served(address, now))?;
    let qr = qr::encode(ticket.link.as_bytes()).map(|matrix| matrix.blocks(colors)).unwrap_or_default();
    Ok((ticket, qr))
}

/// The listener's port; 0 before the first start.
pub fn port(app: &AppHandle) -> u16 {
    app.state::<ClientAccess>().context.access.lock().unwrap().port()
}

/// Connects client access to the app, and starts the listener when the owner had it on. Called once, at setup. For
/// `serve` the listener starts with what its command line says (`serve`), after everything else.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<ClientAccess>();
    let window = app.clone();
    state.context.attach(
        Arc::new(backend::App::new(app)),
        assets(),
        Box::new(move || {
            let _ = window.emit(CHANGED, ());
        }),
    );
    let hub = state.context.hub.clone();
    app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().on_list_change(move || hub.sessions_changed());
    if app.state::<crate::Launch>().served || !state.context.access.lock().unwrap().enabled() {
        return Ok(());
    }
    state.listen(app)
}

/// Closes the listener as the app quits, and writes when each device was last used.
pub fn stop(app: &AppHandle) {
    if let Some(state) = app.try_state::<ClientAccess>() {
        state.silence(app);
        state.context.access.lock().unwrap().flush();
    }
}

/// Lets another module answer more of the listener's address space: the paths its `Routes::owns` claims, outside
/// the built-in ones. It gets each request after admission, with a `Gate` to this module's tokens and methods.
#[allow(dead_code, reason = "the seam for a module that mounts routes, such as an MCP endpoint")]
pub fn mount(app: &AppHandle, routes: Arc<dyn Routes>) {
    app.state::<ClientAccess>().context.mount(routes);
}

/// Installs a complete module before the listener starts.
pub fn extend(app: &AppHandle, methods: Arc<dyn Methods>) -> Result<(), String> {
    app.state::<ClientAccess>().context.extensions.extend(methods)
}

pub fn emit(app: &AppHandle, name: &str, data: serde_json::Value) {
    app.state::<ClientAccess>().context.emit(name, data);
}

pub fn offers_as(app: &AppHandle, kind: &str, method: &str) -> bool {
    app.state::<ClientAccess>().context.offers_as(kind, method)
}

/// Codes issued by a mounted module are only redeemable through that module.
pub fn pair(app: &AppHandle, kind: &str, label: &str, scopes: Vec<String>, address: Option<String>) -> Result<PairingTicket, String> {
    let scopes = scope::chosen(&scopes)?;
    issue(app, |access, now| access.pair_as(kind, label, scopes, address.as_deref(), now))
}

/// A code for an outside app, which may do what `level` says.
pub fn pair_app(app: &AppHandle, label: &str, level: crate::linked_hosts::Access, address: Option<String>) -> Result<PairingTicket, String> {
    issue(app, |access, now| access.pair_app(label, level, address.as_deref(), now))
}

fn issue(app: &AppHandle, make: impl FnOnce(&mut model::Access, u64) -> Result<model::Pairing, String>) -> Result<PairingTicket, String> {
    let state = app.state::<ClientAccess>();
    if state.running.lock().unwrap().is_none() {
        return Err("Turn client access on first. Nothing was created.".into());
    }
    let pairing = make(&mut state.context.access.lock().unwrap(), state.context.now())?;
    let _ = app.emit(CHANGED, ());
    Ok(ClientAccess::ticket(&pairing))
}

fn changed(app: &AppHandle, state: &ClientAccess) -> ClientAccessView {
    let _ = app.emit(CHANGED, ());
    state.view()
}

#[tauri::command]
pub async fn client_access_view(state: State<'_, ClientAccess>) -> Result<ClientAccessView, String> {
    Ok(state.view())
}

/// Turns client access on or off. Off closes the port at once and ends every live connection; the paired devices stay
/// paired and reach this computer again when it is turned back on.
#[tauri::command]
pub async fn client_access_enable(app: AppHandle, state: State<'_, ClientAccess>, enabled: bool) -> Result<ClientAccessView, String> {
    if enabled {
        if !state.context.attached() {
            return Err("Agent is still starting. Try again in a moment.".into());
        }
        state.listen(&app)?;
    } else {
        state.context.access.lock().unwrap().set_enabled(false, None)?;
        state.silence(&app);
    }
    Ok(changed(&app, &state))
}

/// Moves the listener to `port`. A running listener restarts there: live connections end, and a forward or a proxy
/// to the old port has to be pointed at the new one. When the new port cannot be used, nothing changes.
#[tauri::command]
pub async fn client_access_set_port(app: AppHandle, state: State<'_, ClientAccess>, port: u16) -> Result<ClientAccessView, String> {
    if port < 1024 {
        return Err("Choose a port from 1024 to 65535. Nothing was changed.".into());
    }
    let mut running = state.running.lock().unwrap();
    let old = state.context.access.lock().unwrap().port();
    if port != old {
        match running.as_mut() {
            None => state.context.access.lock().unwrap().set_port(port)?,
            Some(running) => {
                // The new port is taken before the old one is given up.
                let server = server::Server::start(state.context.clone(), port).map_err(|problem| format!("{problem} It still runs on port {old}."))?;
                state.context.access.lock().unwrap().set_port(port)?;
                drop(std::mem::replace(&mut running.server, server));
                running.network = None;
                running.network = state.join_networks(port);
                state.context.reconfigured();
            }
        }
    }
    drop(running);
    Ok(changed(&app, &state))
}

/// Lets the devices of the local networks `networks` reach client access, as `NetworkAddressView::network` names them,
/// or turns network access off when there are none: the port closes there with the call and what is open ends.
#[tauri::command]
pub async fn client_access_set_networks(app: AppHandle, state: State<'_, ClientAccess>, networks: Vec<String>) -> Result<ClientAccessView, String> {
    state.set_networks(&networks)?;
    Ok(changed(&app, &state))
}

/// Declares an address devices use to reach this computer: requests under it are answered from now on.
#[tauri::command]
pub async fn client_access_add_address(app: AppHandle, state: State<'_, ClientAccess>, url: String) -> Result<ClientAccessView, String> {
    state.context.access.lock().unwrap().add_address(&url)?;
    Ok(changed(&app, &state))
}

/// Removes a declared address: requests under it are refused from now on, its waiting pairing links are cancelled,
/// and the live connections end. Devices that paired through it stay paired and work through any other address.
#[tauri::command]
pub async fn client_access_remove_address(app: AppHandle, state: State<'_, ClientAccess>, url: String) -> Result<ClientAccessView, String> {
    state.context.access.lock().unwrap().remove_address(&url)?;
    state.context.reconfigured();
    Ok(changed(&app, &state))
}

/// Makes a pairing for one device with `scopes`, and returns its code, link and QR code. The link opens `address`: a
/// declared one, or this computer's own when none is given.
#[tauri::command]
pub async fn client_access_pair(app: AppHandle, state: State<'_, ClientAccess>, label: String, scopes: Vec<String>, address: Option<String>) -> Result<PairingTicket, String> {
    if state.running.lock().unwrap().is_none() {
        return Err("Turn client access on first. Nothing was created.".into());
    }
    let scopes = scope::chosen(&scopes)?;
    let pairing = state.context.access.lock().unwrap().pair(&label, scopes, address.as_deref(), state.context.now())?;
    let _ = app.emit(CHANGED, ());
    Ok(ClientAccess::ticket(&pairing))
}

/// A separate opt-in. Turning it off retires all waiting and active terminal grants.
#[tauri::command]
pub async fn client_access_set_terminals(app: AppHandle, state: State<'_, ClientAccess>, enabled: bool, confirmed: bool) -> Result<ClientAccessView, String> {
    if enabled && (state.running.lock().unwrap().is_none() || !state.context.offers_as("", "terminal_open")) {
        return Err("Turn on client access with terminal support first.".into());
    }
    state.context.set_terminals(enabled, confirmed)?;
    Ok(changed(&app, &state))
}

/// Issues a browser code for viewing sessions and operating terminals only.
#[tauri::command]
pub async fn client_access_pair_terminal(app: AppHandle, state: State<'_, ClientAccess>, label: String, address: Option<String>, confirmed: bool) -> Result<PairingTicket, String> {
    if state.running.lock().unwrap().is_none() || !state.context.offers_as("", "terminal_open") {
        return Err("Turn on client access with terminal support first.".into());
    }
    let pairing = state.context.access.lock().unwrap().pair_terminal(&label, address.as_deref(), confirmed, state.context.now())?;
    let _ = app.emit(CHANGED, ());
    Ok(ClientAccess::ticket(&pairing))
}

/// The code, link and QR code of a device pairing that still waits, to show them again.
#[tauri::command]
pub async fn client_access_ticket(state: State<'_, ClientAccess>, id: String) -> Result<PairingTicket, String> {
    let now = state.context.now();
    let mut access = state.context.access.lock().unwrap();
    access.pairing(&id, now).filter(|pairing| pairing.kind.is_empty()).map(ClientAccess::ticket).ok_or_else(|| "This pairing link was used or has expired. Create a new one.".to_string())
}

#[tauri::command]
pub async fn client_access_cancel_pairing(app: AppHandle, state: State<'_, ClientAccess>, id: String) -> Result<ClientAccessView, String> {
    state.context.access.lock().unwrap().cancel_pairing(&id);
    Ok(changed(&app, &state))
}

/// Revokes a device: its token stops working with this call and what it has open ends.
#[tauri::command]
pub async fn client_access_revoke(app: AppHandle, state: State<'_, ClientAccess>, id: String) -> Result<ClientAccessView, String> {
    let now = state.context.now();
    state.context.access.lock().unwrap().revoke(&id, now)?;
    state.context.drop_client(&id, hub::End::Revoked);
    Ok(changed(&app, &state))
}

/// Revokes every device and cancels every waiting pairing.
#[tauri::command]
pub async fn client_access_revoke_all(app: AppHandle, state: State<'_, ClientAccess>) -> Result<ClientAccessView, String> {
    let now = state.context.now();
    let ids = state.context.access.lock().unwrap().revoke_all(now)?;
    for id in &ids {
        state.context.drop_client(id, hub::End::Revoked);
    }
    Ok(changed(&app, &state))
}

#[tauri::command]
pub async fn client_access_rename(app: AppHandle, state: State<'_, ClientAccess>, id: String, label: String) -> Result<ClientAccessView, String> {
    state.context.access.lock().unwrap().rename(&id, &label)?;
    Ok(changed(&app, &state))
}

/// Local commands can request review, list or remove access. Only the window can grant it.
#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairReview {
    label: String,
    scopes: Vec<String>,
    address: Option<String>,
}

impl PairReview {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut label = None;
        let mut scopes = Vec::new();
        let mut address = None;
        for pair in args.chunks(2) {
            let [flag, value] = pair else { return Err("Expected a value after each pairing option.".into()) };
            if value.is_empty() || value.starts_with("--") {
                return Err("Missing pairing option value.".into());
            }
            match flag.as_str() {
                "--label" if label.is_none() => label = Some(value.clone()),
                "--scope" => scopes.push(value.clone()),
                "--address" if address.is_none() => address = Some(value.clone()),
                _ => return Err("Usage: pair [--scope PERMISSION]… [--label NAME] [--address ORIGIN]".into()),
            }
        }
        let review = Self { label: label.unwrap_or_default(), scopes, address };
        review.validate()?;
        Ok(review)
    }
    fn validate(&self) -> Result<Vec<scope::Scope>, String> {
        if self.label.chars().any(char::is_control) || self.label.chars().count() > model::LABEL_MAX {
            return Err("Use a one-line label of up to 80 characters.".into());
        }
        scope::chosen(&self.scopes).map_err(|_| "Unknown pairing scope. Use pair --help to see available permissions.".into())
    }
    fn show(self, app: &AppHandle, state: &ClientAccess) -> Result<serde_json::Value, String> {
        let scopes = self.validate()?;
        if app.state::<crate::Launch>().served {
            return Err("Agent runs without a window here. Press Ctrl-C and start `serve` again for a new code, or send its process SIGUSR1.".into());
        }
        let view = state.view();
        if !view.running || view.locked {
            return Err("Turn on client access in Sharing & access first.".into());
        }
        let address = self.address.unwrap_or_default();
        if !address.is_empty() && !view.addresses.iter().any(|a| a.origin == address) && !view.network.addresses.iter().any(|a| a.listening && a.origin == address) {
            return Err("Choose an address already listed in Sharing & access.".into());
        }
        let request = serde_json::json!({"label":self.label,"scopes":scopes,"address":address});
        app.emit_to("main", "review-client-pairing", request).map_err(|_| "Cannot request pairing in the main window.")?;
        crate::desktop::raise(app);
        Ok(serde_json::json!({"requested":true,"message":"Review the permissions in the Agent window. No pairing code was issued by this command."}))
    }
}

#[derive(serde::Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OwnerRequest {
    McpUrl,
    Review(PairReview),
    Pairings,
    Sessions,
    Cancel(String),
    Revoke(String),
}

impl OwnerRequest {
    fn valid(id: &str) -> bool {
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
    }

    pub fn review(args: &[String]) -> Result<Self, String> {
        PairReview::parse(args).map(Self::Review)
    }

    pub fn parse(args: &[String]) -> Result<Self, String> {
        match args {
            [area, op] if area == "pairing" && op == "list" => Ok(Self::Pairings),
            [area, op] if area == "session" && op == "list" => Ok(Self::Sessions),
            [area, op, id] if area == "pairing" && op == "revoke" && Self::valid(id) => Ok(Self::Cancel(id.clone())),
            [area, op, id] if area == "session" && op == "revoke" && Self::valid(id) => Ok(Self::Revoke(id.clone())),
            _ => Err("Usage: auth <pairing|session> <list|revoke ID>".into()),
        }
    }
}

pub(crate) fn owner_request(app: &AppHandle, command: OwnerRequest) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let state = app.state::<ClientAccess>();
    let now = state.context.now();
    let id = match command {
        OwnerRequest::McpUrl => {
            let view = state.view();
            if !view.enabled || !view.running || view.locked || view.local.is_empty() {
                return Err("Turn on client access in Agent before requesting the MCP URL.".into());
            }
            // Configured public addresses require a separate route. Only this listener is known to be up.
            return Ok(json!({"url": format!("{}/mcp", view.local), "connect": false}));
        }
        OwnerRequest::Review(review) => return review.show(app, &state),
        OwnerRequest::Pairings => return Ok(json!(state.view().pairings)),
        OwnerRequest::Sessions => return Ok(json!(state.view().clients)),
        OwnerRequest::Cancel(id) | OwnerRequest::Revoke(id) if !OwnerRequest::valid(&id) => return Err("Invalid client or pairing ID.".into()),
        OwnerRequest::Cancel(id) => {
            let mut access = state.context.access.lock().unwrap();
            if access.pairing(&id, now).is_none() {
                return Err("No such pending pairing.".into());
            }
            access.cancel_pairing(&id);
            id
        }
        OwnerRequest::Revoke(id) => {
            if !state.context.access.lock().unwrap().revoke(&id, now)? {
                return Err("No such paired client.".into());
            }
            state.context.drop_client(&id, hub::End::Revoked);
            id
        }
    };
    let _ = app.emit(CHANGED, ());
    Ok(json!({"revoked":id}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/client-access-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
    #[test]
    fn client_access_bindings_match_the_rust_types() {
        let types =
            specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<ClientAccessView>().register::<PairingTicket>().register::<QueuedMessage>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/client_access.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file, as it has no exception for it: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/client-access-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
        );
    }

    #[cfg(unix)]
    #[test]
    fn serve_picks_a_network_only_where_there_is_one() {
        let on = |name: &str, ip: [u8; 4], software: bool| interfaces::Interface { name: name.into(), lan: address::Lan { ip: ip.into(), prefix: 24 }, router: None, software };
        let (home, work, docker) = (on("en0", [192, 168, 1, 5], false), on("en1", [10, 0, 0, 5], false), on("docker0", [172, 17, 0, 1], true));
        let pick = |found: &[&interfaces::Interface], asked: &str| local_network(found.iter().map(|one| (*one).clone()).collect(), asked).map(|one| one.name);
        assert_eq!(pick(&[&docker, &home], "").as_deref(), Ok("en0"));
        assert_eq!(pick(&[&docker], "").as_deref(), Ok("docker0"));
        assert_eq!(pick(&[&home, &work], "10.0.0.5").as_deref(), Ok("en1"));
        assert!(pick(&[&home, &work], "").unwrap_err().contains("--lan=10.0.0.5"));
        assert!(pick(&[&home], "0.0.0.0").is_err() && pick(&[&home], "203.0.113.7").is_err() && pick(&[], "").is_err());
    }

    #[test]
    fn cli_pairing_defaults_to_read_only_and_refuses_terminal_access() {
        let review = PairReview::parse(&[]).unwrap();
        assert_eq!(review.validate().unwrap(), [scope::Scope::Read]);
        for invalid in [vec!["--scope", "terminal:operate"], vec!["--label", "a", "--label", "b"], vec!["--scope"], vec!["--label", "two\nlines"], vec!["--scope", "unsupported"]] {
            assert!(PairReview::parse(&invalid.into_iter().map(str::to_string).collect::<Vec<_>>()).is_err());
        }
    }

    #[test]
    fn pending_outside_codes_have_only_metadata_and_retain_the_owners_exact_scope_choice() {
        let root = tempfile::tempdir().unwrap();
        let state = ClientAccess::open(root.path());
        let now = state.context.now();
        let mut access = state.context.access.lock().unwrap();
        access.set_enabled(true, Some(41234)).unwrap();
        access.pair("Phone", vec![Scope::Read], None, now).unwrap();
        let agent = access.pair_as("agent", "Application", vec![Scope::Read, Scope::Operate], None, now).unwrap();
        let link = access.pair_as("link", "Computer", vec![Scope::Read], None, now).unwrap();
        drop(access);
        let shown = serde_json::to_value(state.view()).unwrap();
        assert!(shown["pairings"][0].get("kind").is_none());
        for (index, pairing) in [(1, &agent), (2, &link)] {
            let metadata = &shown["pairings"][index];
            assert_eq!(metadata["kind"], pairing.kind);
            assert_eq!(metadata["id"], pairing.id);
            assert_eq!(metadata["scopes"], serde_json::to_value(&pairing.scopes).unwrap());
            assert!(metadata.get("code").is_none() && metadata.get("link").is_none() && metadata.get("qr").is_none());
            let ticket = ClientAccess::ticket(pairing);
            assert!(ticket.link.is_empty() && ticket.qr.is_none());
            assert!(!shown.to_string().contains(&ticket.code));
        }
        let mut access = state.context.access.lock().unwrap();
        let (client, _) = access.redeem(agent.code().expose(), "", "agent", &address::Via::Loopback, now).unwrap();
        assert_eq!(client.scopes, ["orchestration:read", "orchestration:operate"]);
        assert_eq!(client.scopes(), [Scope::Read, Scope::Operate]);
        drop(access);
        let view = state.view();
        assert!(view.pairings.iter().all(|pairing| pairing.id != agent.id));
        assert_eq!(view.clients[0].kind, "agent");
        assert_eq!(view.clients[0].scopes, client.scopes);
    }
}
