//! Linked environments: this computer working on other computers running Agent, and they on it (HOST-05, HOST-09,
//! HOST-10, HOST-11, HOST-15, HOST-16 of `plans/ade-t3-parity.md`). Off until the owner turns it on, and kept off by
//! `linked_environments: false` in the managed policy.
//!
//! A link goes through client access, the listener this computer already has for its devices: no daemon, no tunnel
//! and no port of its own. The other computer's owner makes a code in its Linked environments; this computer trades
//! it there for a link, which appears under that computer's Authorized clients as kind `link` and can be revoked
//! there or in its Linked environments. Each side forgets or revokes on its own, and the other hears it at its next
//! call. What a link may do is the owner's choice for that link (`access.rs`), checked on the computer that is worked
//! on (`inbound.rs`), never on the one that asks. The session socket stays local (ADR 0002): a link reaches only the
//! routes under `/client/v1/x/links/`.
//!
//! An agent of this computer gets the link tools through `ade --linked-hosts-mcp` (`mcp.rs`), with a token for its
//! own session; a session a link started gets none, so links do not chain.

pub(crate) mod access;
pub(crate) mod acp_bridge;
mod address;
mod agent_updates;
mod batch;
mod devices;
mod health;
mod hosts;
mod inbound;
pub mod mcp;
mod model;
pub mod name;
pub mod owner;
mod peer;
mod place;
mod pr;
mod race;
mod requests;
pub(crate) mod secret;
mod settings;
mod tools;
mod wire;

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::{AppHandle, State};
use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Value, json};

pub use access::{Access, AccessOption};
pub use address::normalize as normalize_address;
pub use batch::{BatchReport, Outcome, Report};
pub use devices::{Device, Devices};
pub use health::Status;
pub use hosts::{Hosts, InboundView, InvitationTicket, InvitationView, LinkResult, LinkView, LinkedHostsView, RouteView, SessionEvent, Sharing};
pub use model::Pr;
pub(crate) use peer::said;
pub use peer::{Forgotten, Linked, There};
pub use place::{Considered, Placement};
pub use requests::{Answer, RequestState, RequestView};
pub(crate) use secret::is_code as is_pairing_code;
pub use settings::{Change, Edit, HostProject, HostSettings};

/// The window event that says the settings' view changed.
pub const CHANGED: &str = "linked-hosts";
/// A followed session of a linked computer changed: `SessionEvent`.
pub const SESSION: &str = "linked-hosts-session";
/// An agent asked to link a computer, or its request was answered: `RequestView`.
pub const REQUEST: &str = "linked-hosts-request";
/// This computer's settings were changed through linked environments: `()`.
pub const SETTINGS: &str = "settings-changed";
/// The key of the managed policy that keeps linked environments off.
pub const KEY: &str = "linked_environments";
/// How often each linked computer is looked at while linked environments are on.
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// The first look, once the app has started.
const FIRST_REFRESH: Duration = Duration::from_secs(20);
/// Sessions of linked computers a window follows at once.
const MAX_FOLLOWS: usize = 8;

pub struct LinkedHosts {
    hosts: Arc<Hosts>,
    root: PathBuf,
    follows: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// The agents' socket listens: it opens with the first session that may use linked environments.
    bridge: Mutex<bool>,
}

/// Why the managed policy keeps linked environments off, if it does. ade-core reads `policy.json` into settings that
/// do not name this key, so a value other than true or false gets there unrefused: it keeps them off, as false does.
pub fn locked_by(policy: &ade_core::policy::Policy) -> Option<String> {
    let owner = policy.owner();
    match policy.settings.get(KEY) {
        None | Some(Value::Bool(true)) => None,
        Some(Value::Bool(false)) => Some(format!("{owner} turns linked environments off on this computer.")),
        Some(_) => Some(format!("{owner} sets {KEY} to something other than true or false, so linked environments stay off on this computer.")),
    }
}

impl LinkedHosts {
    /// Reads the links under `root`, the app's own folder. Nothing is reached and nothing is written.
    pub fn open(root: &Path, policy: &ade_core::policy::Policy) -> LinkedHosts {
        LinkedHosts {
            hosts: Arc::new(Hosts::open(root, Arc::new(wire::Net::new()), Arc::new(ade_core::store::now_ms), locked_by(policy))),
            root: root.to_path_buf(),
            follows: Mutex::default(),
            bridge: Mutex::default(),
        }
    }

    /// Opens the agents' socket, once: an agent session's MCP server reaches linked environments through it.
    fn bridge(&self) -> Result<(), String> {
        let mut open = self.bridge.lock().unwrap();
        if !*open {
            let hosts = self.hosts.clone();
            mcp::listen(&mcp::socket_path(&self.root), move |token, tool, input| {
                let session = hosts.agent_session(&token).ok_or("This thread may not use linked environments. Start a new thread to use them.")?;
                tools::call(&hosts, &session, &tool, &input)
            })
            .map_err(|error| format!("linked environment tools unavailable: {error}"))?;
            *open = true;
        }
        Ok(())
    }
}

/// Connects linked environments to the app: client access's routes, and the looks at each linked computer, which wait
/// without waking while linked environments are off or nothing is linked. The agents' socket opens with the first
/// session that may use it, and this computer's name is looked up when first needed, so a start with linked
/// environments off runs nothing. Called once, at setup, after `client_access::start`.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<LinkedHosts>();
    state.hosts.attach(Arc::new(Adapter { app: app.clone(), name: Mutex::default() }));
    crate::client_access::mount(app, Arc::new(inbound::Links::new(state.hosts.clone())));
    // A link revoked under Authorized clients ends here at once, not at its computer's next call.
    let reconciling = app.clone();
    app.listen(crate::client_access::CHANGED, move |_| {
        let app = reconciling.clone();
        std::thread::spawn(move || reconcile(&app));
    });
    let hosts = state.hosts.clone();
    std::thread::spawn(move || hosts.keep_looking(FIRST_REFRESH, REFRESH));
    Ok(())
}

/// Stops following linked computers' sessions as the app quits.
pub fn stop(app: &AppHandle) {
    if let Some(state) = app.try_state::<LinkedHosts>() {
        for stop in state.follows.lock().unwrap().values() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn reconcile(app: &AppHandle) {
    let Some(view) = ready(crate::client_access::client_access_view(app.state())).and_then(Result::ok) else { return };
    // A list read while client access is off or locked says nothing of who was revoked.
    if !view.enabled || !view.running || view.locked {
        return;
    }
    let present: Vec<String> = view.clients.iter().map(|client| client.id.clone()).collect();
    app.state::<LinkedHosts>().hosts.reconcile_clients(&present);
}

/// The MCP server an agent session gets as it starts, while linked environments are on: `store` and `meta` are the
/// caller's, so a caller that holds the store's lock may call it. A session a link started, or one that came from it,
/// gets none. The agents' socket opens with the first session that gets one.
pub fn agent_mcp_server(app: &AppHandle, store: &Store, meta: &SessionMeta) -> Option<Value> {
    let state = app.try_state::<LinkedHosts>()?;
    if meta.private || state.hosts.active().is_err() || state.hosts.started_by_link(&meta.id, &ancestors(store, meta)) {
        return None;
    }
    if let Err(error) = state.bridge() {
        eprintln!("ade: {}", ade_core::log::redact(&error));
        return None;
    }
    let token = state.hosts.agent_token(&meta.id).ok()?;
    let exe = std::env::current_exe().ok()?;
    Some(mcp::mcp_server(&exe, &mcp::socket_path(&state.root), &token))
}

/// Whether a link from another computer started `meta` or a session it came from.
pub fn from_link(app: &AppHandle, store: &Store, meta: &SessionMeta) -> bool {
    app.try_state::<LinkedHosts>().is_some_and(|state| state.hosts.started_by_link(&meta.id, &ancestors(store, meta)))
}

/// The sessions `meta` came from: its parent and what it was forked from, and theirs.
fn ancestors(store: &Store, meta: &SessionMeta) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut next: Vec<String> = [&meta.parent, &meta.forked_from].into_iter().filter(|id| !id.is_empty()).cloned().collect();
    while let Some(id) = next.pop() {
        if found.contains(&id) || found.len() >= 64 {
            continue;
        }
        if let Some(meta) = store.session(&id) {
            next.extend([meta.parent, meta.forked_from].into_iter().filter(|id| !id.is_empty()));
        }
        found.push(id);
    }
    found
}

/// Runs a command of another module whose body awaits nothing, on any thread: polled once, it is done.
fn ready<F: Future>(future: F) -> Option<F::Output> {
    let mut future = std::pin::pin!(future);
    match future.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(output) => Some(output),
        std::task::Poll::Pending => None,
    }
}

const BUSY: &str = "Agent is busy. Try again in a moment.";

/// What the app does for linked environments.
struct Adapter {
    app: AppHandle,
    /// This computer's name, looked up the first time the owner or another computer needs it: a start runs nothing.
    name: Mutex<Option<String>>,
}

/// The name the system gives this computer, or "" when it gives none within two seconds.
fn device_name() -> String {
    let (sent, name) = std::sync::mpsc::channel();
    // It waits on the async runtime's blocking threads: on a thread of its own it may be waited for from any thread.
    std::thread::spawn(move || {
        let _ = sent.send(crate::shell::task::block_on(crate::environments::environment_device_name()));
    });
    name.recv_timeout(Duration::from_secs(2)).ok().flatten().unwrap_or_default()
}

impl Adapter {
    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.app.state::<Mutex<Store>>().inner().lock().unwrap()
    }
}

impl hosts::App for Adapter {
    fn name(&self) -> String {
        if let Ok(Some(name)) = name::saved(&self.app.state::<LinkedHosts>().root) {
            return name;
        }
        let mut known = self.name.lock().unwrap();
        let name = known.get_or_insert_with(device_name);
        if name.trim().is_empty() { "This computer".into() } else { name.clone() }
    }

    fn sharing(&self) -> hosts::Sharing {
        let Some(Ok(view)) = ready(crate::client_access::client_access_view(self.app.state())) else { return hosts::Sharing::default() };
        let mut addresses: Vec<String> = view.addresses.iter().map(|address| address.origin.clone()).collect();
        // This computer's own address reaches it only from itself: a computer linked over loopback is this one.
        if !view.local.is_empty() {
            addresses.push(view.local.clone());
        }
        hosts::Sharing { on: view.enabled && view.running, addresses }
    }

    fn invite(&self, label: &str) -> Result<hosts::Ticket, String> {
        let ticket = crate::client_access::pair(&self.app, "link", label, vec!["orchestration:read".into()], None)?;
        Ok(hosts::Ticket { id: ticket.id, code: ticket.code, expires: ticket.expires })
    }

    fn cancel_invite(&self, pairing: &str) {
        let _ = ready(crate::client_access::client_access_cancel_pairing(self.app.clone(), self.app.state(), pairing.to_string()));
    }

    fn revoke_client(&self, client: &str) -> Result<(), String> {
        ready(crate::client_access::client_access_revoke(self.app.clone(), self.app.state(), client.to_string())).ok_or(BUSY)?.map(drop)
    }

    fn devices(&self) -> Devices {
        let Some(Ok(view)) = ready(crate::client_access::client_access_view(self.app.state())) else { return Devices { now: ade_core::store::now_ms(), devices: Vec::new() } };
        let devices = view.clients.into_iter().map(|client| Device {
            id: client.id,
            label: client.label,
            device: client.device,
            kind: client.kind,
            created: client.created,
            last_seen: client.last_seen,
            connected: client.connected,
        });
        Devices { now: view.now, devices: devices.collect() }
    }

    fn limit(&self, session: &str, max_mode: &str) -> Result<(), String> {
        let mut store = self.store();
        let mut meta = store.session(session).ok_or("The thread is gone.")?;
        if store.running().contains(session) {
            return Err("The thread is already running.".into());
        }
        meta.max_mode = ade_core::policy::tighter(&meta.max_mode, max_mode);
        store.save_session(meta)
    }

    fn limit_of(&self, session: &str) -> Option<String> {
        let store = self.store();
        store.session(session).map(|meta| ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode))
    }

    fn pressure(&self) -> Value {
        json!(crate::diagnostics::pressure::notices(&self.app))
    }

    fn working(&self) -> u32 {
        self.store().working().min(u32::MAX as usize) as u32
    }

    fn pair_device(&self, label: &str, address: &str) -> Result<(String, u64), String> {
        // A link that came over loopback is this computer's own: its window needs no declared address.
        let address = (!address.is_empty() && !address::parse(address).is_ok_and(|origin| origin.loopback())).then(|| address.to_string());
        let scopes = vec!["orchestration:read".to_string(), "orchestration:operate".to_string()];
        let ticket = ready(crate::client_access::client_access_pair(self.app.clone(), self.app.state(), label.to_string(), scopes, address)).ok_or(BUSY)??;
        Ok((ticket.link, ticket.expires))
    }

    fn forge(&self, method: &str, params: Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Act {
            id: String,
            kind: crate::forge::ForgeKind,
            number: u64,
            action: crate::forge::ForgeAction,
            #[serde(default)]
            confirm: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Ci {
            scope: crate::forge::ForgeScope,
            number: u64,
            action: crate::forge::ForgeCiAction,
        }
        let unreadable = |error: serde_json::Error| format!("The parameters do not read: {error}.");
        match method {
            "forge_act" => {
                let act: Act = serde_json::from_value(params).map_err(unreadable)?;
                let outcome = crate::shell::task::block_on(crate::forge::forge_act(self.app.state(), act.id, act.kind, act.number, act.action, act.confirm))?;
                serde_json::to_value(outcome).map_err(|error| error.to_string())
            }
            "forge_ci" => {
                let ci: Ci = serde_json::from_value(params).map_err(unreadable)?;
                crate::shell::task::block_on(crate::forge::forge_ci(self.app.state(), ci.scope, ci.number, ci.action)).map(Value::String)
            }
            _ => Err("This computer does not share that through a link.".into()),
        }
    }

    fn voice(&self) -> Value {
        crate::speech::lends(&self.app)
    }

    fn transcribe(&self, wav: &[u8], language: &str, translate: bool, silence_filtering: bool) -> Value {
        crate::speech::lend(&self.app, wav, language, translate, silence_filtering)
    }

    fn mode_of(&self, session: &str) -> String {
        let Ok(transcript) = crate::thread::session_records(self.app.state(), self.app.state(), session.to_string()) else { return String::new() };
        let records: Vec<Value> = transcript.records.iter().filter_map(|record| serde_json::to_value(record).ok()).collect();
        tools::mode_from(&records)
    }

    fn ancestors(&self, session: &str) -> Vec<String> {
        let store = self.store();
        store.session(session).map(|meta| ancestors(&store, &meta)).unwrap_or_default()
    }

    fn tell(&self, session: &str, text: &str) -> Result<(), String> {
        let running = {
            let store = self.store();
            store.session(session).ok_or("The thread is gone.")?;
            store.running().contains(session)
        };
        let (app, id, text) = (self.app.clone(), session.to_string(), text.to_string());
        // After the turn that asked, as the composer's queue sends it; or as the next prompt when no turn runs.
        crate::shell::task::spawn(async move {
            let _ =
                if running { crate::ipc::session_action(app, id, crate::ipc::SessionAction::Queue, text).await.map(drop) } else { crate::ipc::send_prompt(app, id, text, Vec::new()).await.map(drop) };
        });
        Ok(())
    }

    fn settings(&self, project: Option<&str>) -> Result<HostSettings, String> {
        settings::read(&self.store(), project)
    }

    fn change_settings(&self, change: &Change, still: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
        {
            let mut store = self.store();
            still()?;
            settings::apply(&mut store, change)?;
            if let settings::Edit::Set { path, .. } = &change.edit {
                crate::settings::stop_unused_forwards(&self.app.state(), &store, path);
            }
        }
        // What follows a change made in this computer's own window, whose open pages read the settings again.
        self.app.state::<crate::providers::Probes>().forget();
        crate::background::follow_settings(&self.app);
        let _ = self.app.emit(SETTINGS, ());
        Ok(())
    }

    fn agent_updates(&self, request: &Value) -> Result<Value, String> {
        crate::providers::maintenance::answer(&self.app, request, true)
    }

    fn emit(&self, what: &str, payload: Value) {
        let _ = self.app.emit(what, payload);
    }
}

/// The linked environments voice input may choose: each link's id and name, and why it cannot be used now. What is
/// known here, read without reaching anyone. None are listed while linked environments are off.
pub(crate) fn voice_places(app: &AppHandle) -> Vec<(String, String, Option<String>)> {
    app.try_state::<LinkedHosts>().map(|state| state.hosts.places()).unwrap_or_default()
}

/// Asks the linked computer `link` through its route `name`, once linked environments are on here.
pub(crate) fn ask(app: &AppHandle, link: &str, name: &str, params: Value) -> Result<Value, String> {
    app.try_state::<LinkedHosts>().ok_or("Linked environments are off.")?.hosts.call(link, name, params)
}

async fn blocking<T: Send + 'static>(hosts: Arc<Hosts>, work: impl FnOnce(&Hosts) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(move || work(&hosts)).await.map_err(|error| error.to_string())?
}

/// A change in the settings, then the view as it is after it.
async fn changed(state: State<'_, LinkedHosts>, work: impl FnOnce(&Hosts) -> Result<(), String> + Send + 'static) -> Result<LinkedHostsView, String> {
    blocking(state.hosts.clone(), move |hosts| {
        work(hosts)?;
        Ok(hosts.view())
    })
    .await
}

#[tauri::command]
pub async fn linked_hosts_view(state: State<'_, LinkedHosts>) -> Result<LinkedHostsView, String> {
    blocking(state.hosts.clone(), |hosts| Ok(hosts.view())).await
}

/// Turns linked environments on or off here. Off refuses every other computer at once and stops every look; the links
/// stay, and work again when it is turned back on.
#[tauri::command]
pub async fn linked_hosts_enable(state: State<'_, LinkedHosts>, enabled: bool) -> Result<LinkedHostsView, String> {
    if !enabled {
        for stop in state.follows.lock().unwrap().values() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    changed(state, move |hosts| hosts.enable(enabled)).await
}

/// Links this computer to the one at `address` with a pairing code made there. With `back`, that computer is linked to
/// this one too, with that access, as T3 Code's "Also link back" does.
#[tauri::command]
pub async fn linked_hosts_link(state: State<'_, LinkedHosts>, address: String, code: String, access: Access, pr: Pr, back: Option<Access>) -> Result<LinkResult, String> {
    blocking(state.hosts.clone(), move |hosts| {
        let linked = hosts.link(&address, &code, access, pr, None).map_err(|failure| failure.message().to_string())?;
        let back = match back {
            Some(back) => hosts.link_back(&linked.id, back).err().unwrap_or_default(),
            None => String::new(),
        };
        Ok(LinkResult { linked, back })
    })
    .await
}

/// "Link several…": one computer a line, `address code`, four at a time.
#[tauri::command]
pub async fn linked_hosts_link_batch(state: State<'_, LinkedHosts>, text: String, access: Access, pr: Pr) -> Result<BatchReport, String> {
    blocking(state.hosts.clone(), move |hosts| {
        hosts.active()?;
        Ok(hosts.link_batch(&text, access, pr))
    })
    .await
}

/// Forgets a link here and tells the other computer, which ends it there too when it answers.
#[tauri::command]
pub async fn linked_hosts_forget(state: State<'_, LinkedHosts>, id: String) -> Result<Forgotten, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.forget(&id)).await
}

#[tauri::command]
pub async fn linked_hosts_describe(state: State<'_, LinkedHosts>, id: String, name: String, icon: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.describe(&id, &name, &icon)).await
}

/// How often new sessions start on a linked computer, or here with `local`, when the load is balanced.
#[tauri::command]
pub async fn linked_hosts_weigh(state: State<'_, LinkedHosts>, id: String, weight: u8) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.weigh(&id, weight)).await
}

#[tauri::command]
pub async fn linked_hosts_balance(state: State<'_, LinkedHosts>, enabled: bool) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.balance(enabled)).await
}

/// Pull request sharing with a linked computer, as this computer allows it.
#[tauri::command]
pub async fn linked_hosts_share_prs(state: State<'_, LinkedHosts>, id: String, pr: Pr) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.share_prs(&id, pr)).await
}

/// Adds a route to a link, kept once it proves it leads to that computer.
#[tauri::command]
pub async fn linked_hosts_add_route(state: State<'_, LinkedHosts>, id: String, address: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.add_route(&id, &address)).await
}

#[tauri::command]
pub async fn linked_hosts_remove_route(state: State<'_, LinkedHosts>, id: String, address: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.remove_route(&id, &address)).await
}

#[tauri::command]
pub async fn linked_hosts_reorder_routes(state: State<'_, LinkedHosts>, id: String, routes: Vec<String>) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.reorder_routes(&id, &routes)).await
}

/// Looks at every linked computer now: which route answers and how busy it is.
#[tauri::command]
pub async fn linked_hosts_check(state: State<'_, LinkedHosts>) -> Result<LinkedHostsView, String> {
    changed(state, |hosts| {
        hosts.active()?;
        hosts.refresh();
        Ok(())
    })
    .await
}

/// A code another computer links to this one with, for the access, pull request sharing and right to change this
/// computer's settings given, shown once.
#[tauri::command]
pub async fn linked_hosts_invite(state: State<'_, LinkedHosts>, label: String, access: Access, pr: Pr, settings: Option<bool>) -> Result<InvitationTicket, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.invite(&label, access, pr, settings.unwrap_or(false))).await
}

/// Takes back a linked computer's right to change this one's settings.
#[tauri::command]
pub async fn linked_hosts_withdraw_settings(state: State<'_, LinkedHosts>, id: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.withdraw_settings(&id)).await
}

/// The settings of a linked computer, or of this one without an `id`, that can be changed from another computer.
#[tauri::command]
pub async fn linked_hosts_settings(state: State<'_, LinkedHosts>, id: Option<String>, project: Option<String>) -> Result<HostSettings, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.settings_of(id.as_deref(), project.as_deref())).await
}

/// Changes one of them. Nothing is retried: what the computer refused, or that it did not answer, is the error.
#[tauri::command]
pub async fn linked_hosts_change_settings(state: State<'_, LinkedHosts>, id: Option<String>, change: Change) -> Result<(), String> {
    blocking(state.hosts.clone(), move |hosts| hosts.change_settings(id.as_deref(), &change)).await
}

/// The devices that can open the linked computer `id`.
#[tauri::command]
pub async fn linked_hosts_devices(state: State<'_, LinkedHosts>, id: String) -> Result<Devices, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.devices_of(&id)).await
}

/// Revokes one of them there. An error says it may still have access.
#[tauri::command]
pub async fn linked_hosts_revoke_device(state: State<'_, LinkedHosts>, id: String, client: String) -> Result<(), String> {
    blocking(state.hosts.clone(), move |hosts| hosts.revoke_device(&id, &client)).await
}

#[tauri::command]
pub async fn linked_hosts_cancel_invite(state: State<'_, LinkedHosts>, id: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| {
        hosts.cancel_invite(&id);
        Ok(())
    })
    .await
}

/// Revokes a computer's link to this one, and its client access client with it.
#[tauri::command]
pub async fn linked_hosts_revoke_inbound(state: State<'_, LinkedHosts>, id: String) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.revoke_inbound(&id)).await
}

/// Pull request sharing with a computer linked to this one, as this computer allows it.
#[tauri::command]
pub async fn linked_hosts_inbound_pr(state: State<'_, LinkedHosts>, id: String, pr: Pr) -> Result<LinkedHostsView, String> {
    changed(state, move |hosts| hosts.share_prs_inbound(&id, pr)).await
}

/// Where a new session would start when the load is balanced, and why.
#[tauri::command]
pub async fn linked_hosts_place(state: State<'_, LinkedHosts>) -> Result<Placement, String> {
    blocking(state.hosts.clone(), |hosts| Ok(hosts.place())).await
}

/// What this window asks about the updates of a linked computer's agent CLIs.
pub(crate) fn agent_updates(app: &AppHandle, id: &str, request: &Value) -> Result<Value, String> {
    agent_updates::run(&app.state::<LinkedHosts>().hosts, id, request)
}

/// Read only for a host the owner is currently viewing. Do not refresh idle links.
pub(crate) fn pressure(app: &AppHandle, id: &str) -> Result<crate::diagnostics::pressure::HostPressure, String> {
    use crate::diagnostics::pressure::{HostPressure, PressureNotice};
    let state = app.state::<LinkedHosts>();
    let status = state.hosts.call(id, "load", json!({}))?;
    let mut report = HostPressure::default();
    for row in status["pressure"].as_array().into_iter().flatten().take(4) {
        if let Ok(notice) = serde_json::from_value::<PressureNotice>(row.clone())
            && !report.notices.iter().any(|item| item.kind == notice.kind)
        {
            report.notices.push(notice);
        }
    }
    Ok(report)
}

#[tauri::command]
pub async fn linked_hosts_sessions(state: State<'_, LinkedHosts>, id: String) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.call(&id, "sessions", json!({}))).await
}

#[tauri::command]
pub async fn linked_hosts_projects(state: State<'_, LinkedHosts>, id: String) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.call(&id, "projects", json!({}))).await
}

/// Starts a session on a linked computer for the owner of this one: it runs in no more than the link's access there.
#[tauri::command]
pub async fn linked_hosts_start(state: State<'_, LinkedHosts>, id: String, prompt: String, cwd: String, command: Vec<String>) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| {
        let started = hosts.call(&id, "start", json!({"command": command, "cwd": cwd, "ceiling": "full-access", "requestId": secret::id()?, "prompt": prompt, "key": secret::id()?}))?;
        if let (Some(link), Some(session)) = (hosts.resolve(&id), started["session"].as_str()) {
            hosts.remember_started(&link, session);
        }
        Ok(started)
    })
    .await
}

#[tauri::command]
pub async fn linked_hosts_send(state: State<'_, LinkedHosts>, id: String, session: String, text: String) -> Result<(), String> {
    blocking(state.hosts.clone(), move |hosts| hosts.call(&id, "send", json!({"id": session, "text": text, "ceiling": "full-access", "key": secret::id()?})).map(drop)).await
}

#[tauri::command]
pub async fn linked_hosts_stop(state: State<'_, LinkedHosts>, id: String, session: String) -> Result<(), String> {
    blocking(state.hosts.clone(), move |hosts| hosts.call(&id, "stop", json!({"id": session})).map(drop)).await
}

#[tauri::command]
pub async fn linked_hosts_records(state: State<'_, LinkedHosts>, id: String, session: String, after: Option<u64>) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.call(&id, "records", json!({"id": session, "after": after}))).await
}

/// Follows sessions of a linked computer: each change arrives as a `linked-hosts-session` event of the returned id.
#[tauri::command]
pub async fn linked_hosts_follow(app: AppHandle, state: State<'_, LinkedHosts>, id: String, sessions: Vec<String>) -> Result<String, String> {
    state.hosts.active()?;
    let follow = secret::id()?;
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut follows = state.follows.lock().unwrap();
        if follows.len() >= MAX_FOLLOWS {
            return Err(format!("A window follows up to {MAX_FOLLOWS} threads of linked computers at once. Close one first."));
        }
        follows.insert(follow.clone(), stop.clone());
    }
    let (hosts, key) = (state.hosts.clone(), follow.clone());
    std::thread::spawn(move || {
        let emit = |event: &str, data: &str| {
            let _ = app.emit(SESSION, SessionEvent { follow: key.clone(), link: id.clone(), event: event.to_string(), data: data.to_string() });
        };
        let ended = hosts.follow(&id, &sessions, &mut |event, data| {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            emit(event, data);
            true
        });
        emit("closed", &ended.err().unwrap_or_default());
        app.state::<LinkedHosts>().follows.lock().unwrap().remove(&key);
    });
    Ok(follow)
}

#[tauri::command]
pub async fn linked_hosts_unfollow(state: State<'_, LinkedHosts>, follow: String) -> Result<(), String> {
    if let Some(stop) = state.follows.lock().unwrap().remove(&follow) {
        stop.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// The agents' requests to link a computer: those of `session`, or every one.
#[tauri::command]
pub async fn linked_hosts_requests(state: State<'_, LinkedHosts>, session: Option<String>) -> Result<Vec<RequestView>, String> {
    blocking(state.hosts.clone(), move |hosts| {
        Ok(match session {
            Some(session) => hosts.requests_of(&session),
            None => hosts.view().requests,
        })
    })
    .await
}

/// The owner's answer to an agent's request: link a computer, choose one already linked, or decline.
#[tauri::command]
pub async fn linked_hosts_answer_request(state: State<'_, LinkedHosts>, id: String, answer: Answer) -> Result<RequestView, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.answer_request(&id, answer)).await
}

/// Reads or changes pull requests through a linked computer, when both computers share them for this link.
#[tauri::command]
pub async fn linked_hosts_pr(state: State<'_, LinkedHosts>, id: String, method: String, params: Value) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.pr_call(&id, &method, params)).await
}

/// A one-time pairing link for this window on a linked computer, for a link with full access: the window opens it.
#[tauri::command]
pub async fn linked_hosts_connect(state: State<'_, LinkedHosts>, id: String) -> Result<Value, String> {
    blocking(state.hosts.clone(), move |hosts| hosts.connect(&id)).await
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod adapter_tests {
    use super::*;

    #[test]
    fn a_policy_that_does_not_say_true_keeps_them_off_and_nobody_turns_them_on() {
        let policy = |settings: Value| ade_core::policy::Policy { settings, ..Default::default() };
        // Free: the policy says nothing about them, or says true. They are still off until the owner turns them on.
        for settings in [Value::Null, json!({}), json!({"keep_awake": false}), json!({"linked_environments": true})] {
            assert_eq!(locked_by(&policy(settings.clone())), None, "{settings}");
            let root = tempfile::tempdir().unwrap();
            let links = LinkedHosts::open(root.path(), &policy(settings.clone()));
            assert!(!links.hosts.view().enabled && links.hosts.active().is_err(), "off until the owner turns them on: {settings}");
            links.hosts.enable(true).unwrap();
            assert!(links.hosts.view().enabled && links.hosts.active().is_ok(), "{settings}");
        }
        // Locked: false, and every value that is not true or false, which ade-core reads without refusing it.
        for value in [json!(false), json!("no"), json!("false"), json!("true"), json!(0), json!(1), Value::Null, json!({}), json!([])] {
            let settings = json!({"linked_environments": value});
            let reason = locked_by(&policy(settings.clone())).unwrap_or_else(|| panic!("{value} must keep them off"));
            assert!(reason.starts_with(&policy(Value::Null).owner()), "{reason}");
            assert!(reason.contains(if value == json!(false) { "turns linked environments off" } else { "stay off" }), "{value}: {reason}");
            // Turned on here before the policy came: the policy still wins, and they cannot be turned on or off.
            let root = tempfile::tempdir().unwrap();
            LinkedHosts::open(root.path(), &policy(Value::Null)).hosts.enable(true).unwrap();
            let links = LinkedHosts::open(root.path(), &policy(settings));
            let view = links.hosts.view();
            assert_eq!((view.enabled, view.locked.as_str()), (false, reason.as_str()), "{value}");
            assert_eq!(links.hosts.active().unwrap_err(), reason, "{value}");
            assert_eq!(links.hosts.enable(true).unwrap_err(), reason, "{value}");
            assert_eq!(links.hosts.enable(false).unwrap_err(), reason, "nothing changes here while the policy holds");
            assert!(!links.hosts.view().enabled);
        }
    }
}
