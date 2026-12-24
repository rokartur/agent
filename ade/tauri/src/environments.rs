//! The environments page's commands: the computers sessions can run on, this computer's listener and who it admits,
//! and the routes that administer a host (`ssh`, WSL). None of it needs an account or a relay.
//!
//! The rules are the Agent CLI's (ADR 0002) and stay there. A session reaches another computer only through
//! `agent connect`, on the tailnet, where the host's listener admits the user's own untagged devices. This module
//! decides nothing about that: it reads what the CLI and Tailscale report, changes the four settings the CLI reads,
//! and runs `agent service`. It opens no port, starts no tunnel, and never runs `tailscale serve`, `funnel` or `up`.
//! Reading the page (`environments_view`) touches two local files; only `environments_refresh` asks Tailscale and
//! the hosts.
//!
//! An action that changes a host is planned first: `environment_plan` says what it will do and gives a ticket, and
//! `environment_run` takes only a ticket, once, within five minutes. So no single call from the page starts a
//! listener or stops one, and the words the user confirms are Rust's.
//!
//! Integration (main thread): `mod environments;`, `.manage(environments::Environments::default())`, the commands in
//! `commands.rs` and `capabilities/default.json` (see `plans/ade-t3-evidence/environments.md`).

/// The label in the chat's details card. It is local to this window, never sent to a provider.
#[tauri::command]
pub async fn environment_device_name() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "macos")]
        let name = {
            let result = Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output().ok()?;
            if !result.status.success() {
                return None;
            }
            String::from_utf8(result.stdout).ok()?
        };
        #[cfg(windows)]
        let name = std::env::var("COMPUTERNAME").ok()?;
        #[cfg(not(any(windows, target_os = "macos")))]
        let name = std::fs::read_to_string("/etc/hostname").ok()?;
        let name = name.trim();
        (!name.is_empty() && name.len() <= 255 && !name.chars().any(char::is_control)).then(|| name.to_owned())
    })
    .await
    .ok()
    .flatten()
}

mod askpass;
pub(crate) mod config;
mod jobs;
mod place;
pub(crate) mod ssh;
mod tailscale;
mod wsl;

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ade_core::agents::{self, attach};
use ade_core::store::{self, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

#[cfg(windows)]
pub use askpass::helper as askpass_helper;
use config::{AUTO, Device, HostSettings, LOCAL};
pub use config::{Facts, Route};
pub use jobs::{JobEvent, JobSummary};
pub use place::Considered;
pub use ssh::SshHost;
pub use tailscale::{Backend, Device as TailnetDevice};
pub use wsl::Distro;

/// The event every window hears: one `JobEvent` per line, question and end of a host action.
pub const EVENT: &str = "environment-job";
const TICKET_LIFE: Duration = Duration::from_secs(300);
const TICKETS_KEPT: usize = 16;
const CHECK_LIMIT: Duration = Duration::from_secs(90);
const SERVICE_LIMIT: Duration = Duration::from_secs(120);
/// A first install downloads agent on the host.
const INSTALL_LIMIT: Duration = Duration::from_secs(600);
const ICONS: [&str; 8] = ["", "laptop", "desktop", "server", "cloud", "terminal", "home", "box"];

#[derive(Default)]
pub struct Environments {
    jobs: Arc<jobs::Jobs>,
    tickets: Mutex<Vec<Ticket>>,
    probed: Mutex<Option<Probed>>,
}

struct Ticket {
    id: String,
    action: Action,
    expires: Instant,
}

/// What the last refresh learned from Tailscale, the CLI and the hosts.
#[derive(Clone, Debug)]
struct Probed {
    at: u64,
    agent: String,
    tailscale: tailscale::Status,
    /// The hosts `agent connect --hosts` offers, each with whether it is online.
    hosts: BTreeMap<String, bool>,
    listeners: BTreeMap<String, Listener>,
    service: Service,
    service_log: String,
    listening: bool,
}

/// This computer's listener as `agent service status` words it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Service {
    /// Not asked yet, or agent is not installed.
    Unknown,
    /// Windows: `agent serve --tailnet` runs in a terminal that stays open.
    Unsupported,
    NotInstalled,
    /// The startup file is there and the system has not loaded it.
    NotLoaded,
    Stopped,
    Running {
        pid: u32,
    },
    Failed {
        reason: String,
    },
}

/// Whether a host's listener answered this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Listener {
    Unknown,
    Up {
        /// Sessions running there.
        sessions: u32,
        /// Of them, with a turn in progress.
        busy: u32,
    },
    Down {
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HostKind {
    /// A computer of the tailnet: sessions can run there.
    Tailnet,
    /// Known by an ssh destination only, until a check learns its Tailscale name.
    Ssh,
    Wsl,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HostView {
    /// The Tailscale name, or `ssh:<target>` / `wsl:<distro>` for a host known by its route only.
    pub id: String,
    /// The name sessions start on, when it has one.
    pub name: Option<String>,
    /// This device's name for it; the id's readable part when none was given.
    pub label: String,
    pub icon: String,
    pub kind: HostKind,
    pub online: bool,
    /// Listed in `environments`, so it stays offered while offline.
    pub saved: bool,
    /// Offered only because it is online now.
    pub discovered: bool,
    pub is_default: bool,
    pub listener: Listener,
    pub route: Option<Route>,
    pub weight: u8,
    pub often_offline: bool,
    pub facts: Option<Facts>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct LocalView {
    /// This computer's Tailscale name, empty when Tailscale does not run.
    pub name: String,
    pub login: String,
    /// None until a refresh asked.
    pub tailscale: Option<Backend>,
    pub addresses: Vec<String>,
    pub tagged: bool,
    pub serve_tailnet: bool,
    pub port: u16,
    pub service: Service,
    pub service_log: String,
    /// Something accepts connections on the listener's port of this computer's Tailscale address.
    pub listening: bool,
    pub weight: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct EnvironmentsView {
    /// `macos`, `linux` or `windows`.
    pub platform: String,
    /// When Tailscale and the hosts were last asked, in Unix milliseconds; None when not yet in this run.
    pub checked: Option<u64>,
    /// `agent --version`, empty when agent is not on PATH.
    pub agent: String,
    pub local: LocalView,
    pub default_environment: String,
    pub balancing: bool,
    pub remote_only: bool,
    pub hosts: Vec<HostView>,
    /// The tailnet's devices as this computer's listener judges them.
    pub devices: Vec<TailnetDevice>,
    pub notices: Vec<String>,
}

/// A change to a host that the user confirms before it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// Reads what a host is and runs, over its route. Changes nothing there.
    Check {
        id: String,
    },
    /// Installs the listener, and agent when the host lacks it. `local` is this computer.
    ServiceInstall {
        id: String,
    },
    ServiceRestart {
        id: String,
    },
    /// Updates agent on another computer, as `agent update` there does. This computer's is `update_cli_start`.
    AgentUpdate {
        id: String,
    },
    /// Stops the listener and removes it from startup; here it also turns `serve_tailnet` off.
    ServiceUninstall {
        id: String,
    },
}

impl Action {
    fn id(&self) -> &str {
        match self {
            Action::Check { id } | Action::ServiceInstall { id } | Action::ServiceRestart { id } | Action::AgentUpdate { id } | Action::ServiceUninstall { id } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Plan {
    /// Given to `environment_run`, once.
    pub ticket: String,
    pub title: String,
    /// What running it does, in order.
    pub effects: Vec<String>,
    /// False for an action that only reads: the page runs it without asking.
    pub confirm: bool,
    /// It takes access away or interrupts work.
    pub danger: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Placement {
    /// `local` or a host's name.
    pub name: String,
    /// What `start_session` takes to start there.
    pub command: Vec<String>,
    pub reason: String,
    pub considered: Vec<Considered>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HandoffTarget {
    pub name: String,
    pub label: String,
    pub icon: String,
    pub online: bool,
    /// Why the session cannot move there now, empty when it can.
    pub blocked: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HandoffView {
    /// Where the session runs now: `local` or a host's name.
    pub source: String,
    /// Why this session cannot move at all, empty when it can.
    pub blocked: String,
    pub targets: Vec<HandoffTarget>,
}

fn home() -> Result<PathBuf, String> {
    std::env::home_dir().ok_or_else(|| "No home directory.".to_string())
}

fn root(store: &State<Mutex<Store>>) -> PathBuf {
    store.lock().unwrap().root.clone()
}

fn agent(args: &[&str]) -> Command {
    let mut command = attach::isolated("agent");
    command.args(args).stdin(std::process::Stdio::null());
    command
}

fn parse_service(output: &str, failed: bool) -> (Service, String) {
    let first = output.lines().next().unwrap_or_default().trim();
    let log = output.lines().find_map(|line| line.trim().strip_prefix("Log: ")).unwrap_or_default().to_string();
    let service = if first.starts_with("Not installed") {
        Service::NotInstalled
    } else if let Some(pid) = first.strip_prefix("Running, pid ").and_then(|rest| rest.trim_end_matches('.').parse().ok()) {
        Service::Running { pid }
    } else if first.starts_with("Installed, not running") {
        Service::Stopped
    } else if first.starts_with("Installed in ") {
        Service::NotLoaded
    } else if first.contains("runs on macOS and Linux only") {
        Service::Unsupported
    } else if failed || !first.is_empty() {
        Service::Failed { reason: ade_core::log::redact(first) }
    } else {
        Service::Unknown
    };
    (service, log)
}

fn service_status() -> (Service, String) {
    match agent(&["service", "status"]).output() {
        Ok(output) => {
            let text = if output.status.success() { String::from_utf8_lossy(&output.stdout) } else { String::from_utf8_lossy(&output.stderr) };
            parse_service(&text, !output.status.success())
        }
        Err(_) => (Service::Unknown, String::new()),
    }
}

/// The sessions `agent connect --sessions` lists, here or on `host`: the CLI checks who owns the host.
fn sessions(host: Option<&str>) -> Result<Vec<Value>, String> {
    let mut command = agent(&["connect", "--sessions"]);
    if let Some(host) = host {
        command.args(["--on", host]);
    }
    let output = command.output().map_err(|error| format!("Cannot run Agent CLI: {error}"))?;
    if !output.status.success() {
        return Err(ade_core::log::redact(String::from_utf8_lossy(&output.stderr).trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Agent CLI did not return a session list. Update Agent CLI.".to_string())
}

fn listener_of(rows: &Result<Vec<Value>, String>) -> Listener {
    match rows {
        Ok(rows) => {
            let running = rows.iter().filter(|row| row["running"] == true);
            Listener::Up { sessions: running.clone().count() as u32, busy: running.filter(|row| row["busy"] == true).count() as u32 }
        }
        Err(reason) => Listener::Down { reason: reason.lines().last().unwrap_or("it did not answer").to_string() },
    }
}

fn listening(addresses: &[String], port: u16) -> bool {
    addresses.iter().filter_map(|address| address.parse::<IpAddr>().ok()).any(|address| TcpStream::connect_timeout(&SocketAddr::new(address, port), Duration::from_millis(400)).is_ok())
}

// Presence, SSH facts and desktop preferences share one document. Serialize read-modify-write sections
// so a refresh that started before the owner chose Remote only cannot put local fallback back on.
static DEVICE_EDIT: Mutex<()> = Mutex::new(());

/// Asks Tailscale, the CLI and each online host. The only place this module reaches past this computer's files.
fn probe(home: &Path, root: &Path) -> Probed {
    let tailscale = tailscale::status();
    let version = agent(&["--version"]).output().ok().filter(|output| output.status.success());
    let agent_version = version.map(|output| String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default().trim().to_string()).unwrap_or_default();
    let installed = !agent_version.is_empty();
    let hosts: BTreeMap<String, bool> = if installed { attach::hosts("agent").into_iter().collect() } else { BTreeMap::new() };
    let (service, service_log) = if installed { service_status() } else { (Service::Unknown, String::new()) };
    let listeners = std::thread::scope(|scope| {
        let asked: Vec<_> =
            hosts.iter().filter(|(name, online)| **online && config::valid_name(name).is_ok()).map(|(name, _)| (name.clone(), scope.spawn(move || listener_of(&sessions(Some(name)))))).collect();
        asked.into_iter().map(|(name, answer)| (name, answer.join().unwrap_or(Listener::Unknown))).collect()
    });
    let port = config::host_settings(home).map(|settings| settings.port).unwrap_or(config::DEFAULT_PORT);
    let listening = listening(&tailscale.addresses, port);
    let _edit = DEVICE_EDIT.lock().unwrap();
    if let Ok(mut device) = Device::load(root) {
        let saved = config::host_settings(home).map(|settings| settings.environments).unwrap_or_default();
        let day = config::day(store::now_ms());
        let known: BTreeSet<String> = saved.into_iter().chain(device.hosts.keys().filter(|id| config::valid_name(id).is_ok()).cloned()).collect();
        for name in known {
            device.observe(&name, hosts.get(&name).copied().unwrap_or(false), &day);
        }
        let _ = device.save(root);
    }
    Probed { at: store::now_ms(), agent: agent_version, tailscale, hosts, listeners, service, service_log, listening }
}

fn view(home: &Path, root: &Path, probed: Option<&Probed>) -> EnvironmentsView {
    let mut notices = Vec::new();
    let settings = config::host_settings(home).unwrap_or_else(|error| {
        notices.push(error);
        HostSettings { serve_tailnet: false, port: config::DEFAULT_PORT, environments: Vec::new(), default_environment: LOCAL.into() }
    });
    let device = Device::load(root).unwrap_or_else(|error| {
        notices.push(error);
        Device::default()
    });
    if probed.is_some_and(|probed| probed.agent.is_empty()) {
        notices.push("Agent CLI is not on PATH. Install it (https://agent.rokartur.com), then refresh. Until then no other computer is listed and this one accepts no session.".into());
    }
    let mut ids: BTreeSet<String> = settings.environments.iter().cloned().collect();
    ids.extend(probed.into_iter().flat_map(|probed| probed.hosts.keys().cloned()));
    ids.extend(device.hosts.iter().filter(|(_, record)| record.route.is_some()).map(|(id, _)| id.clone()));
    ids.remove(LOCAL);
    let empty = config::HostRecord::default();
    let mut hosts: Vec<HostView> = ids
        .into_iter()
        .map(|id| {
            let record = device.hosts.get(&id).unwrap_or(&empty);
            let named = config::valid_name(&id).is_ok();
            let kind = match (&record.route, named) {
                (_, true) => HostKind::Tailnet,
                (Some(Route::Wsl { .. }), false) => HostKind::Wsl,
                _ => HostKind::Ssh,
            };
            let saved = settings.environments.contains(&id);
            let online = probed.and_then(|probed| probed.hosts.get(&id)).copied().unwrap_or(false);
            let fallback = id.split_once(':').map_or(id.as_str(), |(_, rest)| rest);
            HostView {
                name: named.then(|| id.clone()),
                label: if record.label.is_empty() { fallback.to_string() } else { record.label.clone() },
                icon: record.icon.clone(),
                kind,
                online,
                saved,
                discovered: !saved && probed.is_some_and(|probed| probed.hosts.contains_key(&id)),
                is_default: settings.default_environment == id,
                listener: probed.and_then(|probed| probed.listeners.get(&id)).cloned().unwrap_or(Listener::Unknown),
                route: record.route.clone(),
                weight: place::weight(record.weight),
                often_offline: place::often_offline(&record.presence),
                facts: record.facts.clone(),
                id,
            }
        })
        .collect();
    hosts.sort_by(|a, b| (a.kind != HostKind::Tailnet, a.label.to_lowercase(), &a.id).cmp(&(b.kind != HostKind::Tailnet, b.label.to_lowercase(), &b.id)));
    let tailscale = probed.map(|probed| &probed.tailscale);
    EnvironmentsView {
        platform: std::env::consts::OS.to_string(),
        checked: probed.map(|probed| probed.at),
        agent: probed.map(|probed| probed.agent.clone()).unwrap_or_default(),
        local: LocalView {
            name: tailscale.map(|status| status.name.clone()).unwrap_or_default(),
            login: tailscale.map(|status| status.login.clone()).unwrap_or_default(),
            tailscale: tailscale.map(|status| status.backend.clone()),
            addresses: tailscale.map(|status| status.addresses.clone()).unwrap_or_default(),
            tagged: tailscale.is_some_and(|status| status.tagged),
            serve_tailnet: settings.serve_tailnet,
            port: settings.port,
            service: probed.map(|probed| probed.service.clone()).unwrap_or(Service::Unknown),
            service_log: probed.map(|probed| probed.service_log.clone()).unwrap_or_default(),
            listening: probed.is_some_and(|probed| probed.listening),
            weight: place::weight(device.hosts.get(LOCAL).and_then(|record| record.weight)),
        },
        default_environment: settings.default_environment,
        balancing: device.balancing,
        remote_only: device.remote_only,
        hosts,
        devices: tailscale.map(|status| status.devices.clone()).unwrap_or_default(),
        notices,
    }
}

impl Environments {
    fn view(&self, home: &Path, root: &Path) -> EnvironmentsView {
        view(home, root, self.probed.lock().unwrap().as_ref())
    }

    /// Changes the device's records and answers with the page as it is now.
    fn edit(&self, home: &Path, root: &Path, change: impl FnOnce(&mut Device) -> Result<(), String>) -> Result<EnvironmentsView, String> {
        let _edit = DEVICE_EDIT.lock().unwrap();
        let mut device = Device::load(root)?;
        change(&mut device)?;
        device.save(root)?;
        Ok(self.view(home, root))
    }

    fn plan(&self, home: &Path, root: &Path, action: Action) -> Result<Plan, String> {
        let (title, effects, confirm, danger) = describe(home, root, self.probed.lock().unwrap().as_ref(), &action)?;
        if self.jobs.busy(action.id()) {
            return Err(format!("Another action still runs on {}. Wait for it to end or cancel it. Nothing was changed.", action.id()));
        }
        let ticket = crate::ipc::new_id();
        let mut tickets = self.tickets.lock().unwrap();
        tickets.retain(|ticket| ticket.expires > Instant::now());
        if tickets.len() >= TICKETS_KEPT {
            tickets.remove(0);
        }
        tickets.push(Ticket { id: ticket.clone(), action, expires: Instant::now() + TICKET_LIFE });
        Ok(Plan { ticket, title, effects, confirm, danger })
    }

    /// Runs what `ticket` was given for. A ticket runs once: a second call, or one after five minutes, is refused.
    fn run(&self, home: PathBuf, root: PathBuf, sink: jobs::Sink, ticket: &str) -> Result<String, String> {
        let action = {
            let mut tickets = self.tickets.lock().unwrap();
            let at = tickets.iter().position(|known| known.id == ticket).ok_or("This confirmation was already used or is unknown. Open the action again. Nothing was changed.")?;
            let ticket = tickets.remove(at);
            if ticket.expires <= Instant::now() {
                return Err("This confirmation expired. Open the action again. Nothing was changed.".into());
            }
            ticket.action
        };
        let (title, ..) = describe(&home, &root, self.probed.lock().unwrap().as_ref(), &action)?;
        let host = action.id().to_string();
        self.jobs.start(crate::ipc::new_id(), &title, &host, sink, move |job| perform(job, &home, &root, &action))
    }
}

/// How an action reaches its host.
#[derive(Debug, PartialEq, Eq)]
enum Via {
    Local,
    Ssh(String),
    Wsl(String),
}

/// A host with a route is reached by it; a computer of the tailnet without one by `ssh` to its Tailscale name, as
/// `agent service install --on` does.
fn via(device: &Device, id: &str) -> Result<Via, String> {
    if id == LOCAL {
        return Ok(Via::Local);
    }
    match device.hosts.get(id).and_then(|record| record.route.as_ref()) {
        Some(Route::Ssh { target }) => ssh::valid_target(target).map(|()| Via::Ssh(target.clone())),
        Some(Route::Wsl { distro }) => wsl::valid_distro(distro).map(|()| Via::Wsl(distro.clone())),
        None => config::valid_name(id).map(|()| Via::Ssh(id.to_string())).map_err(|_| format!("No host {id}. It may have been removed. Nothing was changed.")),
    }
}

/// Open-in-editor uses the same approved destinations as the Environments page.
/// A session cannot supply its own editor protocol, username or route.
pub(crate) fn editor_destination(state: &Environments, root: &Path, host: &str) -> Result<String, String> {
    let device = Device::load(root)?;
    let settings = config::host_settings(&home()?)?;
    let known = device.hosts.contains_key(host) || settings.environments.iter().any(|name| name == host) || state.probed.lock().unwrap().as_ref().is_some_and(|probe| probe.hosts.contains_key(host));
    if known && let Via::Ssh(target) = via(&device, host)? {
        return Ok(target);
    }
    Err("remote-unavailable: Choose an SSH route for this computer in Environments.".into())
}

/// The title, the effects, whether the user confirms it and whether it is a dangerous one.
fn describe(home: &Path, root: &Path, probed: Option<&Probed>, action: &Action) -> Result<(String, Vec<String>, bool, bool), String> {
    let device = Device::load(root)?;
    let id = action.id();
    if id == LOCAL && matches!(action, Action::ServiceInstall { .. } | Action::ServiceRestart { .. }) {
        require_local(device.remote_only)?;
    }
    let settings = config::host_settings(home)?;
    // Only a host the page lists: a name from anywhere else is not handed to ssh.
    let listed = id == LOCAL || device.hosts.contains_key(id) || settings.environments.iter().any(|name| name == id) || probed.is_some_and(|probed| probed.hosts.contains_key(id));
    if !listed {
        return Err(format!("No host {id}. It may have been removed. Nothing was changed."));
    }
    let via = via(&device, id)?;
    // As the page names it: this device's name for it, else the id's readable part.
    let label = device.hosts.get(id).map(|record| record.label.as_str()).filter(|label| !label.is_empty()).unwrap_or_else(|| id.split_once(':').map_or(id, |(_, rest)| rest));
    let reach = match &via {
        Via::Local => String::new(),
        Via::Ssh(target) => format!("Connects to {target} with ssh. A host key this computer has not seen is shown for you to confirm; a changed one stops the action. No port is forwarded."),
        Via::Wsl(distro) => format!("Runs in the WSL distribution {distro} on this computer."),
    };
    let local = via == Via::Local;
    if local && cfg!(windows) && !matches!(action, Action::Check { .. }) {
        return Err("agent service runs on macOS and Linux only. On Windows run `agent serve --tailnet` in a terminal that stays open. Nothing was changed.".into());
    }
    if local && !agents::program_on_path("agent") {
        return Err("Agent CLI is not on PATH. Install it (https://agent.rokartur.com), then retry. Nothing was changed.".into());
    }
    Ok(match action {
        Action::Check { .. } if local => return Err("This computer is read by Refresh.".into()),
        Action::Check { .. } => (
            format!("Check {label}"),
            vec![reach, "Reads its system, the agent version and whether there is a newer one, the listener's state and its Tailscale name. Changes nothing there.".into()],
            false,
            false,
        ),
        Action::ServiceInstall { .. } if local => {
            let login = probed.map(|probed| probed.tailscale.login.as_str()).filter(|login| !login.is_empty()).unwrap_or("your Tailscale login");
            let admitted = probed.map(|probed| probed.tailscale.devices.iter().filter(|device| device.admitted).count());
            (
                "Accept sessions on this computer".into(),
                vec![
                    "Turns on \"serve_tailnet\" in ~/.agents/settings.json.".into(),
                    format!("Starts the listener now and at every login. It listens on this computer's Tailscale addresses only, port {}, and on no other network.", settings.port),
                    match admitted {
                        Some(count) => format!("Lets in only untagged devices signed in to Tailscale as {login}: {count} now. Tagged devices and other users of a shared tailnet are refused."),
                        None => format!("Lets in only untagged devices signed in to Tailscale as {login}. Tagged devices and other users of a shared tailnet are refused."),
                    },
                    "A session they start runs with this computer's files, shell, accounts and permission mode.".into(),
                ],
                true,
                false,
            )
        }
        Action::ServiceInstall { .. } => (
            format!("Set up {label} as an environment"),
            vec![
                reach,
                format!("Installs agent there from {} when it is missing.", ssh::INSTALLER),
                "Turns on its listener, now and at every login there: it listens on that computer's Tailscale addresses only and lets in only your own untagged devices.".into(),
                "Sessions there use that computer's accounts. Sign in to your providers on it afterwards.".into(),
            ],
            true,
            false,
        ),
        Action::ServiceRestart { .. } => (
            if local { "Restart this computer's listener".into() } else { format!("Restart the listener on {label}") },
            vec![reach, "Restarts the listener. Terminals and windows attached through it reconnect once. Sessions keep running.".into()].into_iter().filter(|line| !line.is_empty()).collect(),
            true,
            false,
        ),
        Action::AgentUpdate { .. } if local => return Err("Update the Agent CLI of this computer in Settings, About. Nothing was changed.".into()),
        Action::AgentUpdate { .. } => (
            format!("Update agent on {label}"),
            vec![
                reach,
                "Downloads the newest release of the channel that computer follows, checks it against its published SHA-256 and replaces agent there. It never installs an older one.".into(),
                "Restarts its listener: terminals and windows attached through it reconnect once. Sessions keep running, on the release they started with.".into(),
                "Changes nothing when the sessions saved there are too large to convert over this connection, and names the command to run on that computer.".into(),
            ],
            true,
            false,
        ),
        Action::ServiceUninstall { .. } if local => (
            "Stop accepting sessions on this computer".into(),
            vec![
                "Stops the listener and removes it from startup.".into(),
                "Turns off \"serve_tailnet\", so a listener started by hand refuses to run too.".into(),
                "Your other computers can no longer start, open or message sessions here. Sessions that run keep running; `agent attach` on this computer reaches them.".into(),
            ],
            true,
            true,
        ),
        Action::ServiceUninstall { .. } => (
            format!("Stop the listener on {label}"),
            vec![
                reach,
                "Stops the listener there and removes it from startup. No computer can start or open a session on it until it is set up again. Sessions that run there keep running.".into(),
                "Its \"serve_tailnet\" setting stays on: to refuse a listener started by hand there too, turn it off in that computer's settings.".into(),
            ],
            true,
            true,
        ),
    })
}

/// Runs `script` in `sh` on the host behind `via`.
fn remote(job: &jobs::Job, home: &Path, via: &Via, script: &str, limit: Duration) -> Result<jobs::Ran, String> {
    match via {
        Via::Local => Err("This computer needs no route.".into()),
        Via::Ssh(target) => {
            let ran = job.run(ssh::command(home, target, true)?, Some(script), true, limit)?;
            // ssh exits 255 for its own failures: the script did not run.
            if ran.code == Some(255) {
                return Err(ssh::failure(target, &ran.reason()));
            }
            Ok(ran)
        }
        Via::Wsl(distro) => job.run(wsl::command(distro)?, Some(script), false, limit),
    }
}

/// Reads a host over its route and keeps what it found; a route that learned the host's Tailscale name becomes that
/// environment's route.
fn check(job: &jobs::Job, home: &Path, root: &Path, id: &str, via: &Via) -> Result<String, String> {
    read(job, home, root, id, via).map(|(summary, _)| summary)
}

/// `check`, with the facts it kept.
fn read(job: &jobs::Job, home: &Path, root: &Path, id: &str, via: &Via) -> Result<(String, Facts), String> {
    let ran = remote(job, home, via, &ssh::check_script(), CHECK_LIMIT)?;
    let found = ssh::facts(&ran.out);
    if !ran.ok() || !found.contains_key("os") {
        return Err(format!(
            "The check of {id} did not finish: {}. Nothing was changed there. A Windows host runs no POSIX shell over ssh: set it up on the host itself with `agent serve --tailnet`.",
            ran.reason()
        ));
    }
    let fact = |name: &str| found.get(name).cloned().unwrap_or_default();
    let (latest, update_problem) = (ssh::offered(&fact("update")), ssh::refused(&fact("update")));
    let facts = Facts {
        os: fact("os"),
        arch: fact("arch"),
        agent: fact("agent"),
        latest,
        update_problem,
        service: fact("service"),
        tailscale: fact("tailscale"),
        unsupported: found.contains_key("unsupported"),
        checked: store::now_ms(),
    };
    let _edit = DEVICE_EDIT.lock().unwrap();
    let mut device = Device::load(root)?;
    device.host(id).facts = Some(facts.clone());
    let bound = if id.contains(':') { device.bind(id, &facts.tailscale) } else { id.to_string() };
    device.save(root)?;
    if facts.unsupported {
        let summary = format!("{} {}: agent has no release for this system, so it cannot be set up. Choose macOS or Linux on arm64 or x86_64.", facts.os, facts.arch);
        return Ok((summary, facts));
    }
    let agent = if facts.agent.is_empty() { "agent is not installed".to_string() } else { facts.agent.clone() };
    let listener = if facts.service.is_empty() { "no listener".to_string() } else { format!("listener: {}", facts.service.trim_end_matches('.')) };
    let name = if facts.tailscale.is_empty() {
        "Tailscale is not running there, so sessions cannot reach it yet".to_string()
    } else if bound != id {
        format!("it is {} on your tailnet and is now listed under that name", facts.tailscale)
    } else {
        format!("Tailscale name {}", facts.tailscale)
    };
    let newer = facts.latest.as_deref().filter(|latest| !latest.is_empty()).map(|latest| format!(" ({latest} is available)"));
    let newer = newer.or_else(|| facts.update_problem.as_ref().map(|problem| format!(" (it cannot update itself now: {})", problem.trim_end_matches('.')))).unwrap_or_default();
    Ok((format!("{} {}; {agent}{newer}; {listener}; {name}.", facts.os, facts.arch), facts))
}

fn perform(job: &jobs::Job, home: &Path, root: &Path, action: &Action) -> Result<String, String> {
    let id = action.id();
    let via = via(&Device::load(root)?, id)?;
    let ran_ok = |ran: jobs::Ran, what: &str, kept: &str| if ran.ok() { Ok(ran) } else { Err(format!("{what} failed: {}. {kept}", ran.reason())) };
    match (action, &via) {
        (Action::Check { .. }, _) => check(job, home, root, id, &via),
        (Action::ServiceInstall { .. }, Via::Local) => {
            ran_ok(job.run(agent(&["service", "install"]), None, false, SERVICE_LIMIT)?, "agent service install", "Fix what it names, then retry.")?;
            Ok("This computer accepts sessions from your other computers now, and after every login.".into())
        }
        (Action::ServiceInstall { .. }, _) => {
            ran_ok(remote(job, home, &via, &ssh::install_script(), INSTALL_LIMIT)?, "The setup", "What it finished stays on the host. Fix what it names, then retry.")?;
            // The page shows what the host runs now; a failed read does not undo the setup.
            let summary = check(job, home, root, id, &via).unwrap_or_else(|error| format!("It could not be read afterwards: {error}"));
            Ok(format!("The listener is set up. {summary} Sign in to your providers on that computer."))
        }
        (Action::ServiceRestart { .. }, Via::Local) => {
            ran_ok(job.run(agent(&["service", "restart"]), None, false, SERVICE_LIMIT)?, "agent service restart", "The listener is as it was.")?;
            Ok("Restarted the listener. Attached terminals and windows reconnect once.".into())
        }
        (Action::ServiceRestart { .. }, _) => {
            ran_ok(remote(job, home, &via, &ssh::service_script("restart"), SERVICE_LIMIT)?, "The restart", "The listener there is as it was.")?;
            Ok("Restarted the listener there.".into())
        }
        (Action::AgentUpdate { .. }, _) => {
            let ran = remote(job, home, &via, &ssh::update_script(), INSTALL_LIMIT)?;
            // Read again either way: an update whose listener did not restart has still replaced agent.
            let now = read(job, home, root, id, &via).map(|(_, facts)| facts.agent);
            let runs = now.as_ref().ok().filter(|now| !now.is_empty()).map_or("Check that computer to see what it has.".to_string(), |now| format!("That computer has {now}."));
            let ran = ran_ok(ran, "The update", &runs)?;
            let before = ssh::facts(&ran.out).remove("before").unwrap_or_default();
            Ok(match now {
                Ok(now) if now == before => format!("{now} there is up to date."),
                Ok(now) => format!("Updated from {before} to {now}. Sessions there keep the release they started with until they are opened again."),
                Err(error) => format!("The update ran. It could not be read afterwards: {error}"),
            })
        }
        (Action::ServiceUninstall { .. }, Via::Local) => {
            ran_ok(job.run(agent(&["service", "uninstall"]), None, false, SERVICE_LIMIT)?, "agent service uninstall", "The listener may still run. Check `agent service status`, then retry.")?;
            let settings = config::update_host(home, |document| {
                document.insert("serve_tailnet".into(), json!(false));
                Ok(())
            })
            .map_err(|error| format!("The listener is stopped and removed from startup, but \"serve_tailnet\" is still on: {error}"))?;
            // Stopped is what the user asked for, so it is checked, not assumed.
            if listening(&tailscale::status().addresses, settings.port) {
                return Err(format!(
                    "The service is removed and \"serve_tailnet\" is off, but something still accepts connections on port {}: a listener started by hand. Stop `agent serve --tailnet` in its terminal, then refresh.",
                    settings.port
                ));
            }
            Ok("This computer accepts no sessions from other computers now. Sessions that run keep running.".into())
        }
        (Action::ServiceUninstall { .. }, _) => {
            ran_ok(remote(job, home, &via, &ssh::service_script("uninstall"), SERVICE_LIMIT)?, "Stopping the listener", "The listener there may still run. Check the host, then retry.")?;
            let _ = check(job, home, root, id, &via);
            Ok("The listener there is stopped and removed from startup.".into())
        }
    }
}

/// The page as the two local files and the last refresh describe it. Asks no other computer.
#[tauri::command]
pub fn environments_view(state: State<Environments>, store: State<Mutex<Store>>) -> Result<EnvironmentsView, String> {
    Ok(state.view(&home()?, &root(&store)))
}

/// Asks Tailscale which devices there are, the CLI which hosts it offers, and each online host whether its listener
/// answers.
#[tauri::command]
pub async fn environments_refresh(app: AppHandle, store: State<'_, Mutex<Store>>) -> Result<EnvironmentsView, String> {
    use tauri::Manager as _;
    let (home, root) = (home()?, root(&store));
    tauri::async_runtime::spawn_blocking(move || {
        let probed = probe(&home, &root);
        let state = app.state::<Environments>();
        *state.probed.lock().unwrap() = Some(probed);
        state.view(&home, &root)
    })
    .await
    .map_err(|error| error.to_string())
}

/// Keeps `name` offered while it is offline.
#[tauri::command]
pub fn environment_save(state: State<Environments>, store: State<Mutex<Store>>, name: String) -> Result<EnvironmentsView, String> {
    let home = home()?;
    config::save_environment(&home, name.trim())?;
    Ok(state.view(&home, &root(&store)))
}

/// Removes host `id` from this device: from `environments` and from its own records. Nothing changes on the host.
#[tauri::command]
pub fn environment_forget(state: State<Environments>, store: State<Mutex<Store>>, id: String, saved_only: Option<bool>) -> Result<EnvironmentsView, String> {
    let (home, root) = (home()?, root(&store));
    if state.jobs.busy(&id) {
        return Err(format!("An action still runs on {id}. Wait for it to end or cancel it. Nothing was removed."));
    }
    config::forget_environment(&home, &id)?;
    // The /env shortcut only forgets a saved name. Keep the route and
    // device-specific settings when the computer is discovered again.
    if saved_only == Some(true) {
        return Ok(state.view(&home, &root));
    }
    state.edit(&home, &root, |device| {
        device.hosts.remove(&id);
        Ok(())
    })
}

/// Where `agent` and new sessions here start by default: `local`, `auto` or an offered host.
#[tauri::command]
pub fn environment_default(state: State<Environments>, store: State<Mutex<Store>>, name: String) -> Result<EnvironmentsView, String> {
    let (home, root) = (home()?, root(&store));
    let offered: Vec<String> = state.view(&home, &root).hosts.into_iter().filter_map(|host| host.name).collect();
    config::set_default(&home, &name, &offered)?;
    Ok(state.view(&home, &root))
}

/// This device's name and icon for host `id`. The host's own name is its Tailscale name and does not change.
#[tauri::command]
pub fn environment_describe(state: State<Environments>, store: State<Mutex<Store>>, id: String, label: String, icon: String) -> Result<EnvironmentsView, String> {
    let label = label.trim().to_string();
    if label.chars().count() > 64 || label.chars().any(char::is_control) {
        return Err("A name is at most 64 characters on one line. Nothing was changed.".into());
    }
    if !ICONS.contains(&icon.as_str()) {
        return Err("Pick one of the offered icons. Nothing was changed.".into());
    }
    let (home, root) = (home()?, root(&store));
    if !state.view(&home, &root).hosts.iter().any(|host| host.id == id) {
        return Err(format!("No host {id}. It may have been removed. Nothing was changed."));
    }
    state.edit(&home, &root, |device| {
        let record = device.host(&id);
        (record.label, record.icon) = (label, icon);
        Ok(())
    })
}

/// Adds a host known by its route, to check and set up from here.
#[tauri::command]
pub fn environment_add_route(state: State<Environments>, store: State<Mutex<Store>>, route: Route, label: String) -> Result<EnvironmentsView, String> {
    match &route {
        Route::Ssh { target } => ssh::valid_target(target)?,
        Route::Wsl { distro } => {
            wsl::allowed(&store.lock().unwrap().policy)?;
            wsl::valid_distro(distro)?;
        }
    }
    let label = label.trim().to_string();
    if label.chars().count() > 64 || label.chars().any(char::is_control) {
        return Err("A name is at most 64 characters on one line. Nothing was changed.".into());
    }
    let (home, root) = (home()?, root(&store));
    state.edit(&home, &root, |device| {
        // An environment that already uses this route is the same host.
        if device.hosts.values().any(|record| record.route.as_ref() == Some(&route)) {
            return Err("This route is already listed. Nothing was changed.".into());
        }
        let record = device.host(&route.id());
        record.route = Some(route);
        record.label = label;
        Ok(())
    })
}

/// Sets or clears the route that administers environment `id`. Without one, `ssh` to its Tailscale name is used.
#[tauri::command]
pub fn environment_set_route(state: State<Environments>, store: State<Mutex<Store>>, id: String, route: Option<Route>) -> Result<EnvironmentsView, String> {
    config::valid_name(&id)?;
    match &route {
        Some(Route::Ssh { target }) => ssh::valid_target(target)?,
        Some(Route::Wsl { distro }) => {
            wsl::allowed(&store.lock().unwrap().policy)?;
            wsl::valid_distro(distro)?;
        }
        None => {}
    }
    let (home, root) = (home()?, root(&store));
    state.edit(&home, &root, |device| {
        device.host(&id).route = route;
        Ok(())
    })
}

/// Host `id`'s load balancing weight on this device; `local` is this computer.
#[tauri::command]
pub fn environment_weight(state: State<Environments>, store: State<Mutex<Store>>, id: String, weight: u8) -> Result<EnvironmentsView, String> {
    if ![place::PREFER, place::NORMAL, place::LESS, place::MANUAL].contains(&weight) {
        return Err("Pick Prefer, Normal, Less often or Manual only. Nothing was changed.".into());
    }
    if id != LOCAL {
        config::valid_name(&id)?;
    }
    let (home, root) = (home()?, root(&store));
    state.edit(&home, &root, |device| {
        device.host(&id).weight = (weight != place::NORMAL).then_some(weight);
        Ok(())
    })
}

#[tauri::command]
pub fn environment_balancing(state: State<Environments>, store: State<Mutex<Store>>, enabled: bool) -> Result<EnvironmentsView, String> {
    let (home, root) = (home()?, root(&store));
    state.edit(&home, &root, |device| {
        device.balancing = enabled;
        Ok(())
    })
}

const REMOTE_ONLY: &str = "Remote only is on. Choose another computer in Environments or turn off Remote only.";

fn require_local(remote_only: bool) -> Result<(), String> {
    if remote_only { Err(REMOTE_ONLY.into()) } else { Ok(()) }
}

pub(crate) fn require_local_host(root: &Path) -> Result<(), String> {
    require_local(Device::load(root)?.remote_only)
}

/// This choice is local to the desktop. It never rewrites the CLI default, stops a service or redirects a draft.
#[tauri::command]
pub fn environment_remote_only(state: State<Environments>, store: State<Mutex<Store>>, access: State<crate::client_access::ClientAccess>, enabled: bool) -> Result<EnvironmentsView, String> {
    let (home, root) = (home()?, root(&store));
    let save = || {
        state.edit(&home, &root, |device| {
            device.remote_only = enabled;
            Ok(())
        })
    };
    if !enabled {
        return save();
    }
    let local = state.view(&home, &root).local;
    if config::host_settings(&home)?.serve_tailnet || local.listening || matches!(local.service, Service::Running { .. }) || state.jobs.busy(LOCAL) {
        return Err("Stop accepting sessions on this computer before turning on Remote only.".into());
    }
    access.with_listener_off(save)
}

/// Sharing & access asks for this device's HTTPS name without inspecting other devices.
#[tauri::command]
pub async fn environment_tailscale_https() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(tailscale::https_origin).await.map_err(|error| error.to_string())?
}

/// The hosts `~/.ssh/config` names, to pick a route from.
#[tauri::command]
pub fn environment_ssh_hosts() -> Result<Vec<SshHost>, String> {
    Ok(ssh::discover(&home()?))
}

#[tauri::command]
pub async fn environment_wsl_distros(store: State<'_, Mutex<Store>>) -> Result<Vec<Distro>, String> {
    wsl::allowed(&store.lock().unwrap().policy)?;
    tauri::async_runtime::spawn_blocking(wsl::distros).await.map_err(|error| error.to_string())?
}

/// What `action` will do, with the ticket that runs it.
#[tauri::command]
pub fn environment_plan(state: State<Environments>, store: State<Mutex<Store>>, action: Action) -> Result<Plan, String> {
    let root = root(&store);
    // A distribution added before the policy came. Without a ticket nothing runs in it.
    if matches!(Device::load(&root)?.hosts.get(action.id()).and_then(|record| record.route.as_ref()), Some(Route::Wsl { .. })) {
        wsl::allowed(&store.lock().unwrap().policy)?;
    }
    state.plan(&home()?, &root, action)
}

/// Starts the action `ticket` was given for; the job's id, whose events arrive as `environment-job`.
#[tauri::command]
pub fn environment_run(app: AppHandle, state: State<Environments>, store: State<Mutex<Store>>, ticket: String) -> Result<String, String> {
    let sink: jobs::Sink = Arc::new(move |event| {
        let _ = app.emit(EVENT, event);
    });
    state.run(home()?, root(&store), sink, &ticket)
}

#[tauri::command]
pub fn environment_jobs(state: State<Environments>) -> Vec<JobSummary> {
    state.jobs.list()
}

/// The events of `job` numbered `after` and later, for a window that reloaded.
#[tauri::command]
pub fn environment_job_events(state: State<Environments>, job: String, after: u64) -> Result<Vec<JobEvent>, String> {
    state.jobs.events(&job, after)
}

#[tauri::command]
pub fn environment_job_cancel(state: State<Environments>, job: String) -> Result<(), String> {
    state.jobs.cancel(&job)
}

/// The user's answer to a question `ssh` asked in `job`, or None to decline it. It goes to `ssh` and nowhere else.
#[tauri::command]
pub async fn environment_job_answer(app: AppHandle, job: String, prompt: String, answer: Option<String>) -> Result<(), String> {
    use tauri::Manager as _;
    tauri::async_runtime::spawn_blocking(move || app.state::<Environments>().jobs.answer(&job, &prompt, answer.as_deref())).await.map_err(|error| error.to_string())?
}

fn launch_command(id: &str, offered: &[String]) -> Result<Vec<String>, String> {
    if id == LOCAL {
        return Ok(crate::cli_sessions::default_command());
    }
    config::valid_name(id)?;
    if !offered.iter().any(|name| name == id) {
        return Err(format!("{id} is not one of your environments. Refresh the list. No session was started."));
    }
    Ok(attach::on_host(&crate::cli_sessions::default_command(), Some(id)))
}

/// The agent command that starts a session on environment `id`, for `start_session`: the page never builds it.
#[tauri::command]
pub fn environment_launch(state: State<Environments>, store: State<Mutex<Store>>, id: String) -> Result<Vec<String>, String> {
    let root = root(&store);
    if id == LOCAL {
        require_local_host(&root)?;
    }
    let offered: Vec<String> = state.view(&home()?, &root).hosts.into_iter().filter_map(|host| host.name).collect();
    launch_command(&id, &offered)
}

fn in_folder(rows: &[Value], cwd: &str) -> bool {
    let cwd = cwd.trim_end_matches('/');
    rows.iter().filter_map(|row| row["cwd"].as_str()).map(|dir| dir.trim_end_matches('/')).any(|dir| dir == cwd || cwd.starts_with(&format!("{dir}/")) || dir.starts_with(&format!("{cwd}/")))
}

fn busy(rows: &[Value]) -> u32 {
    rows.iter().filter(|row| row["running"] == true && row["busy"] == true).count() as u32
}

/// Where a new session in `cwd` starts. With load balancing on, or the default `auto`, the computer with the least
/// load for its weight among those that used the folder before; else the default environment.
#[tauri::command]
pub async fn environment_place(store: State<'_, Mutex<Store>>, cwd: String) -> Result<Placement, String> {
    let (home, root) = (home()?, root(&store));
    tauri::async_runtime::spawn_blocking(move || {
        let settings = config::host_settings(&home)?;
        let device = Device::load(&root)?;
        let hosts: Vec<(String, bool)> = attach::hosts("agent").into_iter().filter(|(name, _)| config::valid_name(name).is_ok()).collect();
        let offered: Vec<String> = hosts.iter().map(|(name, _)| name.clone()).collect();
        if !device.balancing && settings.default_environment != AUTO {
            let name = settings.default_environment;
            if name == LOCAL {
                require_local(device.remote_only)?;
            }
            if name != LOCAL && !hosts.iter().any(|(host, online)| *host == name && *online) {
                require_local(device.remote_only)?;
                return Ok(Placement {
                    name: LOCAL.into(),
                    command: launch_command(LOCAL, &offered)?,
                    reason: format!("The default environment {name} is offline, so the session starts here."),
                    considered: Vec::new(),
                });
            }
            return Ok(Placement {
                command: launch_command(&name, &offered)?,
                reason: if name == LOCAL { "New sessions start on this computer.".into() } else { format!("{name} is the default environment.") },
                name,
                considered: Vec::new(),
            });
        }
        let weight = |id: &str| place::weight(device.hosts.get(id).and_then(|record| record.weight));
        let mut candidates = Vec::new();
        if !device.remote_only {
            let own = sessions(None).unwrap_or_default();
            candidates.push(place::Candidate { name: LOCAL.into(), weight: weight(LOCAL), busy: busy(&own), reachable: true, has_project: true, often_offline: false });
        }
        let asked: Vec<(String, Result<Vec<Value>, String>)> = std::thread::scope(|scope| {
            let asked: Vec<_> = hosts.iter().filter(|(name, online)| *online && weight(name) != place::MANUAL).map(|(name, _)| (name.clone(), scope.spawn(move || sessions(Some(name))))).collect();
            asked.into_iter().map(|(name, answer)| (name, answer.join().unwrap_or_else(|_| Err("it did not answer".into())))).collect()
        });
        for (name, _) in hosts.iter().filter(|(name, online)| !*online || weight(name) == place::MANUAL) {
            candidates.push(place::Candidate { name: name.clone(), weight: weight(name), busy: 0, reachable: false, has_project: false, often_offline: false });
        }
        for (name, rows) in asked {
            let often_offline = device.hosts.get(&name).is_some_and(|record| place::often_offline(&record.presence));
            candidates.push(match rows {
                Ok(rows) => place::Candidate { weight: weight(&name), busy: busy(&rows), reachable: true, has_project: in_folder(&rows, &cwd), often_offline, name },
                Err(_) => place::Candidate { weight: weight(&name), busy: 0, reachable: false, has_project: false, often_offline, name },
            });
        }
        let (name, reason, considered) = place::choose(&candidates);
        if name == LOCAL {
            require_local(device.remote_only)?;
        }
        Ok(Placement { command: launch_command(&name, &offered)?, name, reason, considered })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn handoff(view: &EnvironmentsView, session: Option<&store::SessionMeta>, running: bool) -> HandoffView {
    let Some(meta) = session else { return HandoffView { source: LOCAL.into(), blocked: "This session no longer exists.".into(), targets: Vec::new() } };
    let source = attach::host(&meta.command).unwrap_or(LOCAL).to_string();
    let blocked = if !agents::attaches(&meta.command) {
        "Only an Agent CLI session moves to another computer: it carries the conversation and the checkout. This session runs another agent and stays here."
    } else if meta.private {
        "Private conversations cannot move between computers."
    } else if meta.agent_session.is_empty() || (meta.worked == 0 && meta.title.is_empty()) {
        // The agent names its session as it starts. A turn sets `worked`, and a session opened from the CLI has a title.
        "This session has no saved conversation yet. Send a message first, then move it."
    } else if running || meta.working {
        "The session is working. Wait for the turn to end or stop it, then move it."
    } else {
        ""
    };
    let targets = view
        .hosts
        .iter()
        .filter_map(|host| Some((host, host.name.as_ref()?)))
        .filter(|(_, name)| **name != source)
        .map(|(host, name)| {
            let blocked = match (&host.listener, host.online) {
                (_, false) => "offline".to_string(),
                (Listener::Down { reason }, _) => format!("its listener did not answer: {reason}"),
                _ => String::new(),
            };
            HandoffTarget { name: name.clone(), label: host.label.clone(), icon: host.icon.clone(), online: host.online, blocked }
        })
        .collect();
    HandoffView { source, blocked: blocked.to_string(), targets }
}

/// Whether session `session` can continue on another computer, and on which. The move itself is the CLI's `/move`,
/// sent to the session's server by `session_action`: the server packs the conversation and the checkout and every
/// attached window follows it.
#[tauri::command]
pub fn environment_handoff(state: State<Environments>, store: State<Mutex<Store>>, session: String) -> Result<HandoffView, String> {
    let (home, root) = (home()?, root(&store));
    let (meta, running) = {
        let store = store.lock().unwrap();
        (store.session(&session), store.running().contains(&session))
    };
    Ok(handoff(&state.view(&home, &root), meta.as_ref(), running))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probed() -> Probed {
        let tailscale = tailscale::parse(&tailscale::sample());
        Probed {
            at: 5,
            agent: "agent 0.1.149".into(),
            tailscale,
            hosts: [("studio".to_string(), true), ("mini".to_string(), false)].into(),
            listeners: [("studio".to_string(), Listener::Up { sessions: 2, busy: 1 })].into(),
            service: Service::Running { pid: 42 },
            service_log: "/h/.agents/tailnet.log".into(),
            listening: true,
        }
    }

    #[test]
    fn remote_only_blocks_local_start_and_listener_without_changing_the_cli() {
        let (_temp, home, root) = homes();
        assert!(require_local_host(&root).is_ok());
        let mut device = Device::load(&root).unwrap();
        device.remote_only = true;
        device.save(&root).unwrap();
        assert_eq!(require_local_host(&root).unwrap_err(), REMOTE_ONLY);
        let action = Action::ServiceInstall { id: LOCAL.into() };
        assert_eq!(describe(&home, &root, None, &action).unwrap_err(), REMOTE_ONLY);
        assert!(!config::cli_settings(&home).exists());
    }

    fn homes() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let (home, root) = (temp.path().to_path_buf(), temp.path().join(".agents/app"));
        std::fs::create_dir_all(&root).unwrap();
        (temp, home, root)
    }

    #[test]
    fn the_cli_status_lines_are_read_as_states() {
        assert_eq!(parse_service("Not installed. agent service install starts the listener at login.\n", false), (Service::NotInstalled, String::new()));
        assert_eq!(parse_service("Running, pid 4321.\nLog: /h/.agents/tailnet.log\n", false), (Service::Running { pid: 4321 }, "/h/.agents/tailnet.log".into()));
        assert_eq!(parse_service("Installed, not running.\nLog: journalctl --user -u agent-tailnet.service\n", false).0, Service::Stopped);
        assert_eq!(parse_service("Installed in /h/x.plist, not loaded; agent service install loads it.\n", false).0, Service::NotLoaded);
        assert_eq!(parse_service("agent service runs on macOS and Linux only; on Windows run `agent serve --tailnet` in a terminal that stays open.\n", true).0, Service::Unsupported);
        assert_eq!(parse_service("launchctl failed\n", true).0, Service::Failed { reason: "launchctl failed".into() });
        assert_eq!(parse_service("", false).0, Service::Unknown);
    }

    #[test]
    fn before_a_refresh_the_page_shows_only_local_files_and_says_nothing_was_asked() {
        let (_temp, home, root) = homes();
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(config::cli_settings(&home), r#"{"environments":["studio"],"default_environment":"studio","tailnet_port":2468}"#).unwrap();
        let shown = view(&home, &root, None);
        assert_eq!((shown.checked, shown.local.tailscale.clone(), shown.local.service.clone(), shown.agent.as_str()), (None, None, Service::Unknown, ""));
        assert_eq!((shown.local.serve_tailnet, shown.local.port, shown.default_environment.as_str()), (false, 2468, "studio"));
        assert_eq!(shown.hosts.len(), 1);
        let studio = &shown.hosts[0];
        assert_eq!((studio.id.as_str(), studio.saved, studio.online, studio.is_default, studio.listener.clone(), studio.kind), ("studio", true, false, true, Listener::Unknown, HostKind::Tailnet));
        assert!(shown.devices.is_empty() && shown.notices.is_empty());
    }

    #[test]
    fn a_refresh_merges_saved_discovered_and_routed_hosts_with_this_devices_records() {
        let (_temp, home, root) = homes();
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(config::cli_settings(&home), r#"{"environments":["mini","-evil"],"serve_tailnet":true}"#).unwrap();
        let state = Environments::default();
        *state.probed.lock().unwrap() = Some(probed());
        state
            .edit(&home, &root, |device| {
                device.host("studio").label = "Studio".into();
                device.host("studio").weight = Some(100);
                device.host("ssh:me@box").route = Some(Route::Ssh { target: "me@box".into() });
                device.host("gone").label = "No route, not offered".into();
                Ok(())
            })
            .unwrap();
        let shown = state.view(&home, &root);
        let rows: Vec<_> = shown.hosts.iter().map(|host| (host.id.as_str(), host.label.as_str(), host.kind, host.name.as_deref(), host.online, host.saved, host.discovered, host.weight)).collect();
        assert_eq!(
            rows,
            [
                ("mini", "mini", HostKind::Tailnet, Some("mini"), false, true, false, 50),
                ("studio", "Studio", HostKind::Tailnet, Some("studio"), true, false, true, 100),
                ("-evil", "-evil", HostKind::Ssh, None, false, true, false, 50),
                ("ssh:me@box", "me@box", HostKind::Ssh, None, false, false, false, 50),
            ]
        );
        assert_eq!(shown.hosts[1].listener, Listener::Up { sessions: 2, busy: 1 });
        assert_eq!((shown.local.name.as_str(), shown.local.login.as_str(), shown.local.listening, shown.local.serve_tailnet), ("laptop", "me@example.com", true, true));
        assert_eq!(shown.devices.iter().filter(|device| device.admitted).map(|device| device.name.as_str()).collect::<Vec<_>>(), ["phone", "studio"]);
        // A name from the settings file that could be read as an option is listed, and no command is built for it.
        let offered: Vec<String> = shown.hosts.iter().filter_map(|host| host.name.clone()).collect();
        assert_eq!(launch_command("studio", &offered).unwrap(), ["agent", "serve", "--on", "studio"]);
        assert_eq!(launch_command(LOCAL, &offered).unwrap(), ["agent", "serve"]);
        for refused in ["-evil", "ghost", "auto", "ssh:me@box"] {
            assert!(launch_command(refused, &offered).is_err(), "{refused}");
        }
        assert_eq!(via(&Device::load(&root).unwrap(), "ssh:me@box").unwrap(), Via::Ssh("me@box".into()));
        assert_eq!(via(&Device::load(&root).unwrap(), "studio").unwrap(), Via::Ssh("studio".into()));
        assert!(via(&Device::load(&root).unwrap(), "-evil").is_err());
    }

    #[test]
    fn a_change_runs_only_from_a_ticket_once_and_the_plan_names_what_it_exposes() {
        let (_temp, home, root) = homes();
        let state = Environments::default();
        *state.probed.lock().unwrap() = Some(probed());
        state
            .edit(&home, &root, |device| {
                device.host("ssh:me@box").route = Some(Route::Ssh { target: "me@box".into() });
                Ok(())
            })
            .unwrap();
        let sink: jobs::Sink = Arc::new(|_| {});
        assert!(state.run(home.clone(), root.clone(), sink.clone(), "made-up").unwrap_err().contains("already used or is unknown"));

        assert_eq!(TICKET_LIFE, Duration::from_secs(300));
        let expired = state.plan(&home, &root, Action::ServiceInstall { id: "ssh:me@box".into() }).unwrap();
        state.tickets.lock().unwrap().iter_mut().find(|t| t.id == expired.ticket).unwrap().expires = Instant::now();
        assert_eq!(state.run(home.clone(), root.clone(), sink.clone(), &expired.ticket).unwrap_err(), "This confirmation expired. Open the action again. Nothing was changed.");
        assert!(state.jobs.list().is_empty());

        let update = state.plan(&home, &root, Action::AgentUpdate { id: "ssh:me@box".into() }).unwrap();
        assert!(update.confirm && !update.danger && update.title == "Update agent on me@box", "{update:?}");
        assert!(update.effects.iter().any(|effect| effect.contains("never installs an older one")) && update.effects.iter().any(|effect| effect.contains("names the command to run on that computer")));
        assert!(state.plan(&home, &root, Action::AgentUpdate { id: LOCAL.into() }).is_err());

        let plan = state.plan(&home, &root, Action::ServiceInstall { id: "ssh:me@box".into() }).unwrap();
        assert!(plan.confirm && !plan.danger);
        let text = plan.effects.join("\n");
        for needed in ["ssh", "host key", "No port is forwarded", ssh::INSTALLER, "Tailscale addresses only", "your own untagged devices"] {
            assert!(text.contains(needed), "{needed}: {text}");
        }
        let stop = state.plan(&home, &root, Action::ServiceUninstall { id: "ssh:me@box".into() }).unwrap();
        assert!(stop.danger && stop.effects.iter().any(|effect| effect.contains("stays on")));
        let check = state.plan(&home, &root, Action::Check { id: "ssh:me@box".into() }).unwrap();
        assert_eq!(check.title, "Check me@box");
        assert!(!check.confirm && check.effects.iter().any(|effect| effect.contains("Changes nothing")));
        assert!(state.plan(&home, &root, Action::Check { id: "nobody:here".into() }).is_err());
        // A well-formed name the page does not list is not handed to ssh; one Tailscale reported is.
        assert!(state.plan(&home, &root, Action::ServiceInstall { id: "ghost".into() }).unwrap_err().contains("No host ghost"));
        assert!(state.plan(&home, &root, Action::Check { id: "studio".into() }).unwrap().effects[0].contains("Connects to studio with ssh"));
        assert!(state.plan(&home, &root, Action::Check { id: LOCAL.into() }).is_err());

        // An expired ticket is refused and is gone.
        state.tickets.lock().unwrap().iter_mut().find(|ticket| ticket.id == stop.ticket).unwrap().expires = Instant::now() - Duration::from_secs(1);
        assert!(state.run(home.clone(), root.clone(), sink.clone(), &stop.ticket).unwrap_err().contains("expired"));
        assert!(state.run(home.clone(), root.clone(), sink.clone(), &stop.ticket).unwrap_err().contains("already used"));
        assert_eq!(state.tickets.lock().unwrap().len(), 4);
        for _ in 0..TICKETS_KEPT + 3 {
            state.plan(&home, &root, Action::Check { id: "ssh:me@box".into() }).unwrap();
        }
        assert_eq!(state.tickets.lock().unwrap().len(), TICKETS_KEPT);
    }

    #[test]
    fn a_session_moves_only_when_it_is_an_idle_saved_cli_session_and_never_to_where_it_is() {
        let (_temp, home, root) = homes();
        let state = Environments::default();
        let mut seen = probed();
        seen.hosts.insert("down".into(), true);
        seen.listeners.insert("down".into(), Listener::Down { reason: "refused".into() });
        *state.probed.lock().unwrap() = Some(seen);
        let shown = state.view(&home, &root);
        let meta = |command: &[&str], session: &str, working: bool| store::SessionMeta {
            id: "s".into(),
            command: command.iter().map(|word| word.to_string()).collect(),
            agent_session: session.into(),
            title: "Asked something".into(),
            working,
            ..Default::default()
        };
        let cli = meta(&["agent", "serve"], "abc-1", false);
        let moved = handoff(&shown, Some(&cli), false);
        assert_eq!((moved.source.as_str(), moved.blocked.as_str()), ("local", ""));
        let targets: Vec<_> = moved.targets.iter().map(|target| (target.name.as_str(), target.blocked.as_str())).collect();
        assert_eq!(targets, [("down", "its listener did not answer: refused"), ("mini", "offline"), ("studio", "")]);
        let remote = handoff(&shown, Some(&meta(&["agent", "serve", "--on", "studio"], "abc-1", false)), false);
        assert_eq!(remote.source, "studio");
        assert!(!remote.targets.iter().any(|target| target.name == "studio"));
        assert!(handoff(&shown, Some(&meta(&["claude-code-acp"], "abc-1", false)), false).blocked.contains("Only an Agent CLI session"));
        assert!(handoff(&shown, Some(&meta(&["agent", "serve"], "", false)), false).blocked.contains("no saved conversation"));
        // The agent has started and named its session, but nobody has asked it anything.
        let unasked = store::SessionMeta { title: String::new(), ..cli.clone() };
        assert!(handoff(&shown, Some(&unasked), false).blocked.contains("no saved conversation"));
        assert_eq!(handoff(&shown, Some(&store::SessionMeta { worked: 5, ..unasked }), false).blocked, "");
        let private = store::SessionMeta { private: true, ..cli.clone() };
        assert!(handoff(&shown, Some(&private), false).blocked.contains("Private"));
        assert!(handoff(&shown, Some(&cli), true).blocked.contains("is working"));
        assert!(handoff(&shown, Some(&meta(&["agent", "serve"], "abc-1", true)), false).blocked.contains("is working"));
        assert!(handoff(&shown, None, false).blocked.contains("no longer exists"));
    }

    #[test]
    fn a_folder_counts_as_used_by_its_own_sessions_and_those_inside_or_above_it() {
        let rows =
            vec![json!({"cwd": "/w/app", "running": true, "busy": true}), json!({"cwd": "/w/other/", "running": false, "busy": true}), json!({"cwd": "/w/app2", "running": true, "busy": false})];
        assert!(in_folder(&rows, "/w/app") && in_folder(&rows, "/w/app/src") && in_folder(&rows, "/w") && in_folder(&rows, "/w/other"));
        assert!(!in_folder(&rows, "/w/ap") && !in_folder(&rows, "/elsewhere"));
        assert_eq!(busy(&rows), 1);
        assert_eq!(listener_of(&Ok(rows)), Listener::Up { sessions: 2, busy: 1 });
        assert_eq!(listener_of(&Err("line one\nstudio did not answer".into())), Listener::Down { reason: "studio did not answer".into() });
    }

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/environment-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn environment_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<EnvironmentsView>()
                .register::<Action>()
                .register::<Plan>()
                .register::<JobEvent>()
                .register::<JobSummary>()
                .register::<Placement>()
                .register::<HandoffView>()
                .register::<SshHost>()
                .register::<Distro>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/environments.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file, as it has no exception for it: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap()) == plain(&bindings),
            "ade/web/src/environment-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }
}
