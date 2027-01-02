//! The state of linked environments on this computer and what the settings show of it. The network side of a link
//! is in `peer.rs` (this computer working on another) and `inbound.rs` (another working on this one); what the app
//! does for them goes through `App`, which the tests replace.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::access::{self, Access, AccessOption};
use super::devices::{self, Devices};
use super::health::{self, Status};
use super::model::{self, Inbound, Link, Pr, Store};
use super::place::{self, Candidate, Placement};
use super::requests::{Request, RequestView};
use super::secret;
use super::settings::{self, Change, HostSettings};
use super::wire::Transport;

/// The icons a computer may have, as the environments page offers them.
pub const ICONS: [&str; 8] = ["", "laptop", "desktop", "server", "cloud", "terminal", "home", "box"];
/// Wrong codes allowed in a minute before a computer is told to wait, as client access counts them.
const ATTEMPTS_PER_MINUTE: usize = 10;
/// How long a route that answered is used before the routes are raced again.
pub const ROUTE_KEPT_MS: u64 = 60 * 1000;

/// What the app does for linked environments.
pub trait App: Send + Sync + 'static {
    /// This computer's name, as other computers list it.
    fn name(&self) -> String;
    /// Whether client access listens, so other computers can reach this one, and its declared addresses.
    fn sharing(&self) -> Sharing;
    /// A client access pairing for a link: reading only, labelled `label`. Its id, code and when it ends.
    fn invite(&self, label: &str) -> Result<Ticket, String>;
    fn cancel_invite(&self, pairing: &str);
    /// Revokes a client access client: its token stops working and what it has open ends.
    fn revoke_client(&self, client: &str) -> Result<(), String>;
    /// Everything paired with this computer.
    fn devices(&self) -> Devices;
    /// Caps a session a link started: the loosest mode it may ever run in.
    fn limit(&self, session: &str, max_mode: &str) -> Result<(), String>;
    /// The loosest mode a session may run in now, the managed policy's included; empty for none.
    fn limit_of(&self, session: &str) -> Option<String>;
    /// Sessions with a turn running on this computer.
    fn working(&self) -> u32;
    /// Only episode information, never process details, on the authenticated load route.
    fn pressure(&self) -> Value {
        Value::Null
    }
    /// A pairing for a device of the linked computer's owner, to read and operate, whose link opens `address`, the
    /// one the link came through: its link and when it ends.
    fn pair_device(&self, label: &str, address: &str) -> Result<(String, u64), String>;
    /// A pull request action through this computer's source control access.
    fn forge(&self, method: &str, params: Value) -> Result<Value, String>;
    /// Whether this computer can transcribe a recording for a linked one: `{}`, or a code and why not.
    fn voice(&self) -> Value;
    /// The text of a linked computer's recording, or a code and why there is none. The recording is not kept.
    fn transcribe(&self, wav: &[u8], language: &str, translate: bool, silence_filtering: bool) -> Value;
    /// The permission mode a session of this computer runs in now; empty when it reports none.
    fn mode_of(&self, session: &str) -> String;
    /// The sessions `session` came from: its parent and what it was forked from, and theirs.
    fn ancestors(&self, session: &str) -> Vec<String>;
    /// Puts a message for the agent of `session`, after its turn.
    fn tell(&self, session: &str, text: &str) -> Result<(), String>;
    /// This computer's settings as a linked one may read them, before its access limits them.
    fn settings(&self, project: Option<&str>) -> Result<HostSettings, String>;
    /// Makes a change to them, once `settings::allowed` let it through. `still` is asked while the settings are locked,
    /// just before the write: on an error nothing is written.
    fn change_settings(&self, change: &Change, still: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String>;
    /// Answers a request about the updates of this computer's agent CLIs, once `agent_updates::refused` let it through.
    /// What takes long is started, not waited for.
    fn agent_updates(&self, request: &Value) -> Result<Value, String>;
    /// The settings' view changed, or a request or a followed session did: `what` is the window event.
    fn emit(&self, what: &str, payload: Value);
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
pub struct Sharing {
    /// Client access is on and listening.
    pub on: bool,
    /// Its declared addresses, the ones other computers use.
    pub addresses: Vec<String>,
}

/// A client access pairing, for an invitation.
#[derive(Clone)]
pub struct Ticket {
    pub id: String,
    /// `XXXX-XXXX-XXXX`.
    pub code: String,
    pub expires: u64,
}

/// A code the owner made here for another computer to link with, in memory only: client access keeps its pairings
/// for five minutes, and so does this.
#[derive(Clone, Debug, PartialEq)]
pub struct Invitation {
    pub id: String,
    pub pairing: String,
    pub label: String,
    /// The most a link made with it may do here.
    pub access: Access,
    pub pr: Pr,
    /// It may change this computer's settings (`Inbound::settings`).
    pub settings: bool,
    pub code_sha256: String,
    pub created: u64,
    pub expires: u64,
}

/// An invitation's code, for the owner's own window. No `Debug`, so it is not printed by accident.
#[derive(Clone, Serialize, specta::Type)]
pub struct InvitationTicket {
    pub id: String,
    pub code: String,
    pub label: String,
    pub access: Access,
    pub pr: Pr,
    pub settings: bool,
    /// The addresses to give with it: client access's declared ones.
    pub addresses: Vec<String>,
    pub expires: u64,
}

pub struct Hosts {
    pub(super) store: Mutex<Store>,
    pub(super) invitations: Mutex<Vec<Invitation>>,
    attempts: Mutex<VecDeque<u64>>,
    pub(super) requests: Mutex<Vec<Request>>,
    /// The route each link took last, and when.
    pub(super) winners: Mutex<HashMap<String, (String, u64)>>,
    /// The agent sessions' bridge tokens, by their SHA-256.
    pub(super) agents: Mutex<HashMap<String, String>>,
    pub(super) net: Arc<dyn Transport>,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Why the managed policy keeps linked environments off.
    pub(super) policy: Option<String>,
    app: OnceLock<Arc<dyn App>>,
    /// The thread that looks at each linked computer, and whether it waits for something to look at.
    looker: OnceLock<std::thread::Thread>,
    pub(super) idle: AtomicBool,
}

/// One linked computer, as the settings and the map show it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LinkView {
    pub id: String,
    pub environment: String,
    /// Its name here.
    pub label: String,
    /// The name it gives itself.
    pub own_label: String,
    pub icon: String,
    pub routes: Vec<RouteView>,
    pub access: Access,
    pub pr: Pr,
    pub remote_pr: Pr,
    pub weight: u8,
    pub status: Status,
    /// Why, for a status that is not fine.
    pub detail: String,
    pub created: u64,
    pub reached: u64,
    pub expires: u64,
    /// Days left when it ends within five.
    pub expires_in_days: Option<u32>,
    pub often_offline: bool,
    pub busy: u32,
    /// Sessions this link started there.
    pub started: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct RouteView {
    pub origin: String,
    /// The last call went through it.
    pub in_use: bool,
    /// The computer refused the link's token there.
    pub refused: bool,
}

/// A computer that may work on this one.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct InboundView {
    pub id: String,
    /// Its row under client access's authorized clients.
    pub client: String,
    pub environment: String,
    pub label: String,
    pub access: Access,
    pub pr: Pr,
    /// It may change this computer's settings.
    pub settings: bool,
    pub created: u64,
    pub used: u64,
    pub expires: u64,
    pub started: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct InvitationView {
    pub id: String,
    pub label: String,
    pub access: Access,
    pub pr: Pr,
    pub settings: bool,
    pub expires: u64,
}

/// The linked environments part of the settings.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LinkedHostsView {
    /// The owner turned it on here.
    pub enabled: bool,
    /// Why nothing can be changed: the managed policy, or a file that does not read. Empty when free.
    pub locked: String,
    /// This computer's environment id, empty until it is first turned on.
    pub environment: String,
    pub name: String,
    pub links: Vec<LinkView>,
    pub inbound: Vec<InboundView>,
    pub invitations: Vec<InvitationView>,
    pub requests: Vec<RequestView>,
    /// New sessions may start on linked computers by their load.
    pub balancing: bool,
    pub local_weight: u8,
    pub local_busy: u32,
    pub accesses: Vec<AccessOption>,
    pub icons: Vec<String>,
    /// Client access is on here, so other computers can link to this one.
    pub sharing: Sharing,
    pub link_days: u32,
    pub now: u64,
}

/// A followed session's event: `event` is the stream's (`hello`, `updates`, `sessions`, `prompt`, `ping`, `bye`), or
/// `closed` once it ended, with why in `data` when it failed. `data` is that computer's JSON as it sent it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SessionEvent {
    pub follow: String,
    pub link: String,
    pub event: String,
    pub data: String,
}

/// A link made, and what linking back said when it was asked for: empty when it worked or was not asked.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LinkResult {
    pub linked: super::peer::Linked,
    pub back: String,
}

/// Why a link may not be used, in words an agent and the settings show.
pub fn unusable(link: &Link, now: u64) -> Option<String> {
    let (status, detail, _) = health::of(link, now);
    matches!(status, Status::Expired | Status::Revoked).then_some(detail)
}

impl Hosts {
    pub fn open(root: &Path, net: Arc<dyn Transport>, clock: Arc<dyn Fn() -> u64 + Send + Sync>, policy: Option<String>) -> Hosts {
        Hosts {
            store: Mutex::new(Store::open(root)),
            invitations: Mutex::default(),
            attempts: Mutex::default(),
            requests: Mutex::default(),
            winners: Mutex::default(),
            agents: Mutex::default(),
            net,
            clock,
            policy,
            app: OnceLock::new(),
            looker: OnceLock::new(),
            idle: AtomicBool::new(false),
        }
    }

    /// Connects the app. Once.
    pub fn attach(&self, app: Arc<dyn App>) {
        let _ = self.app.set(app);
    }

    pub(super) fn app(&self) -> Result<&Arc<dyn App>, String> {
        self.app.get().ok_or_else(|| "Agent is still starting. Try again in a moment.".to_string())
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// Why nothing may change here, if anything stops it.
    pub fn locked(&self) -> Option<String> {
        self.policy.clone().or_else(|| self.store.lock().unwrap().broken.clone())
    }

    /// Linked environments are on, and nothing stops them.
    pub fn active(&self) -> Result<(), String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        if !self.store.lock().unwrap().stored.enabled {
            return Err("Linked environments are off on this computer. Turn them on in Settings → Linked environments.".into());
        }
        Ok(())
    }

    pub fn environment(&self) -> String {
        self.store.lock().unwrap().stored.environment.clone()
    }

    pub(super) fn name(&self) -> String {
        self.app.get().map_or_else(|| "This computer".to_string(), |app| model::plain(&app.name()))
    }

    pub(super) fn emit(&self, what: &str, payload: Value) {
        if let Some(app) = self.app.get() {
            app.emit(what, payload);
        }
    }

    pub(super) fn changed(&self) {
        self.emit(super::CHANGED, Value::Null);
    }

    /// Whether there is anything to look at: linked environments on, and a computer linked from here whose link has
    /// not ended.
    pub fn wants_looks(&self) -> bool {
        let now = self.now();
        self.active().is_ok() && self.store.lock().unwrap().stored.links.iter().any(|link| unusable(link, now).is_none())
    }

    /// Looks at each computer linked from here every `every`, the first time after `first`, on the calling thread, for
    /// as long as the app runs. While linked environments are off or nothing is linked it waits without waking, until
    /// turning them on or a new link wakes it: a computer that never links runs nothing.
    pub fn keep_looking(&self, first: Duration, every: Duration) {
        let _ = self.looker.set(std::thread::current());
        std::thread::park_timeout(first);
        loop {
            if self.wants_looks() {
                self.refresh();
                std::thread::park_timeout(every);
                continue;
            }
            self.idle.store(true, Ordering::SeqCst);
            // Asked again once idle: a change made before the mark shows here, and one made after it wakes the park.
            if !self.wants_looks() {
                std::thread::park();
            }
            self.idle.store(false, Ordering::SeqCst);
        }
    }

    /// Wakes the looks if they wait for something to look at: linked environments were turned on, or a computer linked.
    pub(super) fn wake(&self) {
        if self.idle.load(Ordering::SeqCst)
            && let Some(looker) = self.looker.get()
        {
            looker.unpark();
        }
    }

    /// Turns linked environments on or off here. Off stops every check and call, and refuses every other computer at
    /// once; the links stay and work again when it is turned back on.
    pub fn enable(&self, on: bool) -> Result<(), String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        let environment = if on && self.environment().is_empty() { secret::id()? } else { String::new() };
        self.store.lock().unwrap().change(|stored, _| {
            stored.enabled = on;
            if stored.environment.is_empty() {
                stored.environment = environment;
            }
            Ok(())
        })?;
        if on {
            self.wake();
        } else {
            self.invitations.lock().unwrap().clear();
            self.winners.lock().unwrap().clear();
        }
        self.changed();
        Ok(())
    }

    pub fn view(&self) -> LinkedHostsView {
        let now = self.now();
        self.prune(now);
        // Asked of the app before this module's store is locked: the app's own lock may be held by a caller that
        // then asks this module, as an agent session does when it starts.
        let (sharing, local_busy) = self.app.get().map_or((Sharing::default(), 0), |app| (app.sharing(), app.working()));
        let name = self.name();
        let store = self.store.lock().unwrap();
        let stored = &store.stored;
        let links = stored.links.iter().map(|link| link_view(link, now)).collect();
        let inbound = stored
            .inbound
            .iter()
            .map(|inbound| InboundView {
                id: inbound.id.clone(),
                client: inbound.client.clone(),
                environment: inbound.environment.clone(),
                label: inbound.label.clone(),
                access: inbound.access,
                pr: inbound.pr,
                settings: inbound.settings,
                created: inbound.created,
                used: inbound.used,
                expires: inbound.used.max(inbound.created) + model::LINK_LIFE_MS,
                started: inbound.started.len() as u32,
            })
            .collect();
        let invitations = self
            .invitations
            .lock()
            .unwrap()
            .iter()
            .filter(|invitation| invitation.expires > now)
            .map(|invitation| InvitationView {
                id: invitation.id.clone(),
                label: invitation.label.clone(),
                access: invitation.access,
                pr: invitation.pr,
                settings: invitation.settings,
                expires: invitation.expires,
            })
            .collect();
        let requests = self.requests.lock().unwrap().iter().map(Request::view).collect();
        let locked = self.policy.clone().or_else(|| store.broken.clone()).unwrap_or_default();
        let local_weight = stored.extra.get("local_weight").and_then(Value::as_u64).map_or(model::NORMAL, |weight| place::weight(weight.min(255) as u8));
        LinkedHostsView {
            enabled: stored.enabled && locked.is_empty(),
            locked,
            environment: stored.environment.clone(),
            name,
            links,
            inbound,
            invitations,
            requests,
            balancing: stored.balancing,
            local_weight,
            local_busy,
            accesses: access::options(),
            icons: ICONS.iter().map(|icon| icon.to_string()).collect(),
            sharing,
            link_days: (model::LINK_LIFE_MS / model::DAY_MS) as u32,
            now,
        }
    }

    /// Each link's id and name, and why it cannot be used now, from what is known here. None while this is off.
    pub fn places(&self) -> Vec<(String, String, Option<String>)> {
        if self.active().is_err() {
            return Vec::new();
        }
        let now = self.now();
        let reason = |link: &Link| {
            unusable(link, now).or_else(|| (!link.access.operates()).then(|| format!("The link to {} reads only, so it cannot transcribe there. Link it again with more access.", link.shown())))
        };
        self.store.lock().unwrap().stored.links.iter().map(|link| (link.id.clone(), link.shown().to_string(), reason(link))).collect()
    }

    /// Drops what ended: invitations past their five minutes and links that ended long enough ago.
    fn prune(&self, now: u64) {
        self.invitations.lock().unwrap().retain(|invitation| invitation.expires > now);
        let mut store = self.store.lock().unwrap();
        if store.stored.ended.iter().any(|ended| ended.at + model::ENDED_KEPT_MS <= now) {
            let _ = store.change(|stored, _| {
                stored.ended.retain(|ended| ended.at + model::ENDED_KEPT_MS > now);
                Ok(())
            });
        }
    }

    // This computer's own settings for each link.

    fn edit_link<T>(&self, id: &str, change: impl FnOnce(&mut Link) -> Result<T, String>) -> Result<T, String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        let result = self.store.lock().unwrap().change(|stored, _| {
            let link = stored.links.iter_mut().find(|link| link.id == id).ok_or("This linked environment is no longer in the list.")?;
            change(link)
        })?;
        self.changed();
        Ok(result)
    }

    /// Names a linked computer here, and gives it an icon. An empty name brings back its own.
    pub fn describe(&self, id: &str, name: &str, icon: &str) -> Result<(), String> {
        let name = model::plain(name);
        if !ICONS.contains(&icon) {
            return Err("Choose one of the icons offered.".into());
        }
        self.edit_link(id, |link| {
            link.name = if name == link.label { String::new() } else { name };
            link.icon = icon.to_string();
            Ok(())
        })
    }

    pub fn weigh(&self, id: &str, weight: u8) -> Result<(), String> {
        if ![model::PREFER, model::NORMAL, model::LESS, model::MANUAL].contains(&weight) {
            return Err("Choose Prefer, Normal, Less often or Manual only.".into());
        }
        if id == place::HERE {
            if let Some(reason) = self.locked() {
                return Err(reason);
            }
            self.store.lock().unwrap().change(|stored, _| {
                stored.extra.insert("local_weight".into(), Value::from(weight));
                Ok(())
            })?;
            self.changed();
            return Ok(());
        }
        self.edit_link(id, |link| {
            link.weight = weight;
            Ok(())
        })
    }

    pub fn balance(&self, on: bool) -> Result<(), String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        self.store.lock().unwrap().change(|stored, _| {
            stored.balancing = on;
            Ok(())
        })?;
        self.changed();
        Ok(())
    }

    /// Pull request sharing with a linked computer, as this computer allows it.
    pub fn share_prs(&self, id: &str, pr: Pr) -> Result<(), String> {
        self.edit_link(id, |link| {
            link.pr = pr;
            Ok(())
        })
    }

    /// Removes a route of a link. The last one stays: a link needs a way to its computer.
    pub fn remove_route(&self, id: &str, origin: &str) -> Result<(), String> {
        self.edit_link(id, |link| {
            if !link.routes.iter().any(|route| route == origin) {
                return Err("That route is no longer in the list.".into());
            }
            if link.routes.len() == 1 {
                return Err("A linked environment needs one route at least. Add another before removing this one.".into());
            }
            link.routes.retain(|route| route != origin);
            link.refused.retain(|route| route != origin);
            if link.route == origin {
                link.route.clear();
            }
            Ok(())
        })?;
        self.winners.lock().unwrap().remove(id);
        Ok(())
    }

    /// Puts a link's routes in the order given, the preferred first.
    pub fn reorder_routes(&self, id: &str, routes: &[String]) -> Result<(), String> {
        self.edit_link(id, |link| {
            let mut given = routes.to_vec();
            let mut known = link.routes.clone();
            given.sort();
            known.sort();
            if given != known {
                return Err("The routes changed meanwhile. Reopen the list and order them again.".into());
            }
            link.routes = routes.to_vec();
            Ok(())
        })?;
        self.winners.lock().unwrap().remove(id);
        Ok(())
    }

    /// Where a new session starts when this computer balances its load: here or a linked computer, by weight.
    pub fn place(&self) -> Placement {
        let now = self.now();
        let view = self.view();
        let mut candidates =
            vec![Candidate { id: place::HERE.into(), name: view.name.clone(), weight: view.local_weight, busy: view.local_busy, reachable: true, operates: true, often_offline: false }];
        if view.enabled && view.balancing {
            let store = self.store.lock().unwrap();
            for link in &store.stored.links {
                let usable = unusable(link, now).is_none();
                candidates.push(Candidate {
                    id: link.id.clone(),
                    name: link.shown().to_string(),
                    weight: place::weight(link.weight),
                    busy: link.busy,
                    reachable: usable && link.reached > 0 && link.reached >= link.failed,
                    operates: link.access.operates(),
                    often_offline: place::often_offline(&link.presence),
                });
            }
        }
        place::choose(&candidates)
    }

    // The other side: invitations and the computers linked to this one.

    /// Makes a code another computer links to this one with: a client access pairing that reads only, and what this
    /// computer allows the link, kept here for five minutes. The code is shown once, to the owner.
    pub fn invite(&self, label: &str, most: Access, pr: Pr, settings: bool) -> Result<InvitationTicket, String> {
        self.active()?;
        let app = self.app()?.clone();
        let sharing = app.sharing();
        if !sharing.on {
            return Err("Turn on client access first: other computers reach this one through it. Nothing was created.".into());
        }
        let label = model::plain(label);
        let ticket = app.invite(if label.is_empty() { "Linked environment" } else { &label })?;
        let code_sha256 = secret::code_digest(&ticket.code).ok_or("Client access made a code this version does not read. Nothing was created.")?;
        let invitation = Invitation { id: secret::id()?, pairing: ticket.id.clone(), label: label.clone(), access: most, pr, settings, code_sha256, created: self.now(), expires: ticket.expires };
        self.invitations.lock().unwrap().push(invitation.clone());
        self.changed();
        Ok(InvitationTicket { id: invitation.id, code: ticket.code, label, access: most, pr, settings, addresses: sharing.addresses, expires: ticket.expires })
    }

    pub fn cancel_invite(&self, id: &str) {
        let taken = {
            let mut invitations = self.invitations.lock().unwrap();
            let at = invitations.iter().position(|invitation| invitation.id == id);
            at.map(|at| invitations.remove(at))
        };
        if let (Some(invitation), Some(app)) = (taken, self.app.get()) {
            app.cancel_invite(&invitation.pairing);
        }
        self.changed();
    }

    /// Counts a wrong code: Err with the seconds to wait once there were too many in a minute.
    pub(super) fn attempt(&self, now: u64) -> Result<(), u64> {
        let mut attempts = self.attempts.lock().unwrap();
        while attempts.front().is_some_and(|at| at + 60_000 <= now) {
            attempts.pop_front();
        }
        if attempts.len() >= ATTEMPTS_PER_MINUTE {
            return Err((attempts.front().copied().unwrap_or(now) + 60_000).saturating_sub(now).div_ceil(1000).max(1));
        }
        Ok(())
    }

    pub(super) fn wrong_code(&self, now: u64) {
        self.attempts.lock().unwrap().push_back(now);
    }

    /// The waiting invitation a typed code belongs to, without using it.
    pub(super) fn invitation_of(&self, code: &str, now: u64) -> Option<Invitation> {
        let digest = secret::code_digest(code)?;
        let invitations = self.invitations.lock().unwrap();
        // Every waiting code is compared, so the time taken does not say which one came close.
        let mut found = None;
        for invitation in invitations.iter().filter(|invitation| invitation.expires > now) {
            if secret::same(&invitation.code_sha256, &digest) {
                found = Some(invitation.clone());
            }
        }
        found
    }

    pub(super) fn take_invitation(&self, id: &str) {
        self.invitations.lock().unwrap().retain(|invitation| invitation.id != id);
    }

    /// Keeps a computer that just linked to this one. One that was linked before is replaced, and its old client
    /// access client revoked: a new link renews, it does not add.
    pub(super) fn add_inbound(&self, inbound: Inbound, client_token: &str) -> Result<(), String> {
        let replaced: Vec<Inbound> = self.store.lock().unwrap().change(|stored, secrets| {
            let (old, kept): (Vec<Inbound>, Vec<Inbound>) = std::mem::take(&mut stored.inbound).into_iter().partition(|known| known.environment == inbound.environment);
            stored.inbound = kept;
            for old in &old {
                stored.ended.push(model::Ended { id: old.id.clone(), token_sha256: old.token_sha256.clone(), at: inbound.created, reason: "unlinked".into() });
            }
            secrets.inbound.insert(inbound.id.clone(), client_token.to_string());
            stored.inbound.push(inbound.clone());
            Ok(old)
        })?;
        if let Some(app) = self.app.get() {
            for old in replaced {
                let _ = app.revoke_client(&old.client);
            }
        }
        self.changed();
        Ok(())
    }

    /// The computer a link token belongs to and the client access token it stands for; or why it does not work.
    pub(super) fn inbound_of(&self, token: &str) -> Result<(Inbound, String), &'static str> {
        let digest = secret::digest(token);
        let store = self.store.lock().unwrap();
        let mut found = None;
        for inbound in &store.stored.inbound {
            if secret::same(&inbound.token_sha256, &digest) {
                found = Some(inbound.clone());
            }
        }
        if let Some(inbound) = found {
            let client_token = store.secrets.inbound.get(&inbound.id).cloned().ok_or("unknown")?;
            return Ok((inbound, client_token));
        }
        Err(match store.stored.ended.iter().find(|ended| secret::same(&ended.token_sha256, &digest)).map(|ended| ended.reason.as_str()) {
            Some("revoked") => "revoked",
            Some("expired") => "expired",
            Some(_) => "unlinked",
            None => "unknown",
        })
    }

    pub(super) fn inbound_by_id(&self, id: &str) -> Option<Inbound> {
        self.store.lock().unwrap().stored.inbound.iter().find(|inbound| inbound.id == id).cloned()
    }

    /// Why the link `id` ended here, if it did.
    pub(super) fn ended_reason(&self, id: &str) -> Option<String> {
        self.store.lock().unwrap().stored.ended.iter().rev().find(|ended| !id.is_empty() && ended.id == id).map(|ended| ended.reason.clone())
    }

    /// Pull request sharing with a computer linked to this one, as this computer allows it.
    pub fn share_prs_inbound(&self, id: &str, pr: Pr) -> Result<(), String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        self.store.lock().unwrap().change(|stored, _| {
            let inbound = stored.inbound.iter_mut().find(|inbound| inbound.id == id).ok_or("That computer is no longer linked to this one.")?;
            inbound.pr = pr;
            Ok(())
        })?;
        self.changed();
        Ok(())
    }

    /// Takes back a linked computer's right to change this one's settings. It is given only with an invitation.
    pub fn withdraw_settings(&self, id: &str) -> Result<(), String> {
        if let Some(reason) = self.locked() {
            return Err(reason);
        }
        self.store.lock().unwrap().change(|stored, _| {
            let inbound = stored.inbound.iter_mut().find(|inbound| inbound.id == id).ok_or("That computer is no longer linked to this one.")?;
            inbound.settings = false;
            Ok(())
        })?;
        self.changed();
        Ok(())
    }

    /// The settings of the linked computer `id`, or of this one, as this window shows them beside each other.
    pub fn settings_of(&self, id: Option<&str>, project: Option<&str>) -> Result<HostSettings, String> {
        match id {
            Some(id) => self.call(id, settings::READ, json!({"project": project})).map(settings::answered),
            None => self.app()?.settings(project),
        }
    }

    /// Changes one setting of the linked computer `id`, or of this one. Sent once: what was not changed is said, and
    /// not tried again later.
    pub fn change_settings(&self, id: Option<&str>, change: &Change) -> Result<(), String> {
        settings::sendable(change)?;
        match id {
            Some(id) => self.call(id, settings::CHANGE, serde_json::to_value(change).map_err(|error| error.to_string())?).map(drop),
            None => {
                settings::allowed(Access::Full, change).map_err(|refused| refused.message)?;
                self.app()?.change_settings(change, &mut || Ok(()))
            }
        }
    }

    /// The devices that can open the linked computer `id`.
    pub fn devices_of(&self, id: &str) -> Result<Devices, String> {
        devices::answered(self.call(id, devices::READ, json!({}))?)
    }

    /// Cuts `client` off the linked computer `id`. Sent once: a computer that did not answer is said, never assumed done.
    pub fn revoke_device(&self, id: &str, client: &str) -> Result<(), String> {
        self.call(id, devices::REVOKE, json!({"client": client})).map(drop)
    }

    /// Ends a computer's link to this one: `reason` is what it hears.
    pub(super) fn end_inbound(&self, id: &str, reason: &str) {
        let now = self.now();
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(at) = stored.inbound.iter().position(|inbound| inbound.id == id) {
                let gone = stored.inbound.remove(at);
                stored.ended.push(model::Ended { id: gone.id, token_sha256: gone.token_sha256, at: now, reason: reason.to_string() });
            }
            Ok(())
        });
        self.changed();
    }

    /// The owner revokes a computer's link to this one: its client access client goes too, which ends what it has
    /// open.
    pub fn revoke_inbound(&self, id: &str) -> Result<(), String> {
        let inbound = self.inbound_by_id(id).ok_or("That computer is no longer linked to this one.")?;
        self.end_inbound(id, "revoked");
        self.app()?.revoke_client(&inbound.client)
    }

    /// Ends the links whose client access client is gone from `present`, the clients client access lists now: the
    /// owner revoked it under Authorized clients, or it was not used for 30 days.
    pub fn reconcile_clients(&self, present: &[String]) {
        let now = self.now();
        let gone: Vec<(String, &'static str)> = self
            .store
            .lock()
            .unwrap()
            .stored
            .inbound
            .iter()
            .filter(|inbound| !present.contains(&inbound.client))
            .map(|inbound| (inbound.id.clone(), if inbound.used.max(inbound.created) + model::LINK_LIFE_MS <= now { "expired" } else { "revoked" }))
            .collect();
        for (id, reason) in gone {
            self.end_inbound(&id, reason);
        }
    }

    pub(super) fn touch_inbound(&self, id: &str, started: Option<&str>) {
        let now = self.now();
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(inbound) = stored.inbound.iter_mut().find(|inbound| inbound.id == id) {
                // A day's precision is enough for 30 days, and spares a write per request.
                if started.is_some() || inbound.used + 60 * 60 * 1000 <= now {
                    inbound.used = now;
                }
                if let Some(session) = started
                    && !inbound.started.iter().any(|known| known == session)
                {
                    inbound.started.push(session.to_string());
                    if inbound.started.len() > model::MAX_STARTED {
                        inbound.started.remove(0);
                    }
                }
            }
            Ok(())
        });
    }

    /// Whether a session of this computer was started by a link, or came from one that was: its agent gets no link
    /// tools of its own, so links do not chain.
    pub fn started_by_link(&self, session: &str, ancestors: &[String]) -> bool {
        let store = self.store.lock().unwrap();
        store.stored.inbound.iter().any(|inbound| inbound.started.iter().any(|started| started == session || ancestors.contains(started)))
    }
}

pub fn link_view(link: &Link, now: u64) -> LinkView {
    let (status, detail, expires_in_days) = health::of(link, now);
    LinkView {
        id: link.id.clone(),
        environment: link.environment.clone(),
        label: link.shown().to_string(),
        own_label: link.label.clone(),
        icon: link.icon.clone(),
        routes: link.routes.iter().map(|origin| RouteView { origin: origin.clone(), in_use: *origin == link.route, refused: link.refused.contains(origin) }).collect(),
        access: link.access,
        pr: link.pr,
        remote_pr: link.remote_pr,
        weight: place::weight(link.weight),
        status,
        detail,
        created: link.created,
        reached: link.reached,
        expires: link.expires,
        expires_in_days,
        often_offline: place::often_offline(&link.presence),
        busy: link.busy,
        started: link.started.len() as u32,
    }
}
