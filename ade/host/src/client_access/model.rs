//! Who may reach this computer through client access: the switch, the port, the declared addresses and the paired
//! clients, kept in `<app data>/client-access.json`, and the pairings waiting for their code, kept in memory alone.
//! The file is written whole through a temporary file and a rename and is readable by the user only. It holds the
//! SHA-256 of each client's token, never the token. A file a newer Agent wrote, or one that does not read, is left as
//! it is and client access stays off.
//!
//! Every function takes the time, so a test moves the clock instead of waiting.

use std::path::{Path, PathBuf};

use ade_core::store::{read_json, write_json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::address::{Address, Via};
use super::scope::Scope;
use super::secret::{self, Secret};
use crate::linked_hosts::Access as Level;

pub const FILE: &str = "client-access.json";
const VERSION: u64 = 1;
/// T3 Code's: a pairing code works for five minutes.
pub const PAIRING_LIFE_MS: u64 = 5 * 60 * 1000;
/// T3 Code's: a client that was not used for 30 days pairs again.
pub const IDLE_LIFE_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// A client's last use reaches the file once it is this much newer than what the file says.
const SEEN_STEP_MS: u64 = 60 * 60 * 1000;
pub const MAX_CLIENTS: usize = 64;
pub const MAX_PAIRINGS: usize = 16;
pub const MAX_ADDRESSES: usize = 16;
pub const LABEL_MAX: usize = 80;
/// How many ended pairings are remembered, so a device hears why its token stopped working.
const MAX_ENDED: usize = 64;
/// Wrong codes allowed in a burst, and how often one more is.
const ATTEMPTS: u32 = 8;
const ATTEMPT_EVERY_MS: u64 = 5_000;

/// A paired client as the file keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub label: String,
    /// Scope names. One this version does not know grants nothing and is kept for the version that does.
    pub scopes: Vec<String>,
    /// The SHA-256 of its token.
    pub token_sha256: String,
    pub created: u64,
    pub last_seen: u64,
    /// The address it paired through, for its row.
    #[serde(default)]
    pub via: String,
    /// The local network it paired over, where others can read its token: it is let in there and nowhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    /// What the device called itself when it paired.
    #[serde(default)]
    pub device: String,
    /// What the owner's code authorized. An empty value is a device.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// A legacy file can contain unknown scopes. The scope name alone must never grant a shell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub terminal_grant: bool,
    /// Paired since `Scope::Files` says it reads changes: before that the owner agreed to the names of files alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changes_grant: bool,
    /// The loosest permission mode of the sessions an outside app may start and act on. Empty for every other kind,
    /// for an app that only reads, and for one that paired before this was kept: `ceiling` says what that means.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub max_mode: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What an app's saved limit stands for. One that is missing or unknown was never approved as more than supervised.
fn app_level(operates: bool, max_mode: &str) -> Level {
    if !operates {
        return Level::ReadOnly;
    }
    Level::named(max_mode).filter(|level| level.operates()).unwrap_or(Level::Ask)
}

impl Client {
    /// What the owner let an outside app do. None for a device and a linked computer.
    pub fn level(&self) -> Option<Level> {
        (self.kind == "agent").then(|| app_level(self.allows(Scope::Operate), &self.max_mode))
    }

    /// The loosest mode of the sessions an outside app may start and act on. None when the client has no such limit of
    /// its own, or changes nothing.
    pub fn ceiling(&self) -> Option<&'static str> {
        self.level()?.mode()
    }

    pub fn scopes(&self) -> Vec<Scope> {
        self.scopes.iter().filter_map(|name| if name == Scope::Terminal.name() { self.allows(Scope::Terminal).then_some(Scope::Terminal) } else { Scope::named(name) }).collect()
    }

    pub fn allows(&self, scope: Scope) -> bool {
        (scope != Scope::Terminal || (self.kind.is_empty() && self.terminal_grant)) && self.scopes.iter().any(|name| name == scope.name())
    }

    pub fn expires(&self) -> u64 {
        // OAuth clients are promised a fixed lifetime in expires_in. A paired
        // device, by contrast, renews its idle deadline on each use.
        let start = if self.kind == "agent" { self.created } else { self.last_seen };
        start.saturating_add(IDLE_LIFE_MS)
    }
}

/// A token that stopped working, by its SHA-256: the device that still sends it hears why.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Ended {
    token_sha256: String,
    at: u64,
    /// Unused for 30 days; otherwise the owner revoked it or the device signed out.
    #[serde(default)]
    expired: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    version: u64,
    #[serde(default)]
    enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    terminals: bool,
    /// The port of the listener, chosen at the first start and kept, so a forward to it keeps working. 0 before that.
    #[serde(default)]
    port: u16,
    /// Names this computer's access to its clients, which keep their queued work for it alone.
    #[serde(default)]
    environment: String,
    #[serde(default)]
    addresses: Vec<String>,
    /// The local networks the owner lets devices in from, as `Interface::network` names them. Empty while network
    /// access is off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    networks: Vec<String>,
    #[serde(default)]
    clients: Vec<Client>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ended: Vec<Ended>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Stored {
    /// Takes the clients `gone` names off the list and remembers their tokens as ended.
    fn end(&mut self, gone: &[String], expired: bool, now: u64) {
        let (ended, kept): (Vec<Client>, Vec<Client>) = std::mem::take(&mut self.clients).into_iter().partition(|client| gone.contains(&client.id));
        self.clients = kept;
        self.ended.extend(ended.into_iter().map(|client| Ended { token_sha256: client.token_sha256, at: now, expired }));
        self.ended.retain(|ended| now < ended.at.saturating_add(IDLE_LIFE_MS));
        let extra = self.ended.len().saturating_sub(MAX_ENDED);
        self.ended.drain(..extra);
    }
}

/// A pairing waiting for its code.
#[derive(Clone, Debug)]
pub struct Pairing {
    pub id: String,
    pub kind: String,
    code: Secret,
    pub label: String,
    pub scopes: Vec<Scope>,
    /// For an outside app, `Client::max_mode` of the client it makes.
    pub max_mode: String,
    /// The origin its link opens.
    pub address: String,
    pub created: u64,
    pub expires: u64,
}

impl Pairing {
    /// `Client::level` of the client it makes.
    pub fn level(&self) -> Option<Level> {
        (self.kind == "agent").then(|| app_level(self.scopes.contains(&Scope::Operate), &self.max_mode))
    }

    /// The code, for the owner's own window.
    pub fn code(&self) -> &Secret {
        &self.code
    }

    /// The link a device opens. The code is in the fragment, which a browser sends to no server and no proxy logs.
    pub fn link(&self) -> String {
        format!("{}/pair#token={}", self.address, self.code.expose())
    }
}

/// Why a device's pairing request failed. One answer covers a wrong, a used and an expired code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairRefusal {
    Invalid,
    /// Too many wrong codes; try again after this many seconds.
    Slow(u64),
    Full,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthRefusal {
    Unknown,
    WrongRoute,
    /// The owner revoked the client, or it signed out.
    Revoked,
    /// The client sat unused for 30 days. When this call removed it, its id is returned to close what it had open;
    /// later calls with its token get an empty id.
    Expired(String),
}

/// One kind of connection the managed policy refuses: this computer's own address or every declared one.
struct Denied {
    loopback: bool,
    reason: String,
}

/// The wrong codes still allowed at one listener.
struct Attempts {
    left: u32,
    at: u64,
}

impl Attempts {
    fn new(now: u64) -> Attempts {
        Attempts { left: ATTEMPTS, at: now }
    }

    /// Whether another wrong code may be tried now; else the seconds until one may.
    fn check(&mut self, now: u64) -> Result<(), u64> {
        let earned = (now.saturating_sub(self.at) / ATTEMPT_EVERY_MS) as u32;
        if earned > 0 {
            self.left = self.left.saturating_add(earned).min(ATTEMPTS);
            self.at += u64::from(earned) * ATTEMPT_EVERY_MS;
        }
        if self.left == ATTEMPTS {
            self.at = now;
        }
        if self.left == 0 {
            return Err((self.at + ATTEMPT_EVERY_MS).saturating_sub(now).div_ceil(1000).max(1));
        }
        Ok(())
    }
}

pub struct Access {
    path: PathBuf,
    stored: Stored,
    /// What the window's settings say, which the file keeps while `serve` runs with its own (`lend`).
    window: Option<Stored>,
    /// Why the file is not used; nothing is written while it is set.
    locked: Option<String>,
    /// The connections the managed policy refuses while the others work, and why.
    denied: Option<Denied>,
    pairings: Vec<Pairing>,
    /// Each client's `last_seen` as the file has it.
    saved_seen: Vec<(String, u64)>,
    /// Those at 127.0.0.1. Guesses from a network never keep a code out there.
    attempts: Attempts,
    /// Those at each listener on a local network, by its origin, from the first code typed there.
    network_attempts: Vec<(String, Attempts)>,
    /// The origins the listeners on local networks answer under now.
    open_at: Vec<String>,
}

impl Access {
    /// Reads the file under `root`. Nothing is written and nothing listens yet.
    pub fn open(root: &Path, now: u64) -> Access {
        let path = root.join(FILE);
        let mut access = Access {
            path,
            stored: Stored { version: VERSION, ..Stored::default() },
            window: None,
            locked: None,
            denied: None,
            pairings: Vec::new(),
            saved_seen: Vec::new(),
            attempts: Attempts::new(now),
            network_attempts: Vec::new(),
            open_at: Vec::new(),
        };
        match read_json::<Value>(&access.path) {
            Ok(None) => {}
            Ok(Some(value)) => match value.get("version").and_then(Value::as_u64) {
                Some(version) if version > VERSION => access.locked = Some("A newer version of Agent saved the client access settings. Update Agent to use them. Nothing was changed.".into()),
                _ => match serde_json::from_value::<Stored>(value) {
                    Ok(stored) if stored.version == VERSION => access.stored = stored,
                    _ => access.locked = Some(format!("{} does not read as client access settings. Move the file away to start again. Nothing was changed.", access.path.display())),
                },
            },
            Err(error) => access.locked = Some(format!("{error}. Client access stays off.")),
        }
        access.saved_seen = access.stored.clients.iter().map(|client| (client.id.clone(), client.last_seen)).collect();
        access
    }

    /// Applies the policy at the start: `local` lets this computer's own address in, `remote` the declared ones and
    /// those of local networks. A client that came the way now refused is revoked and network access is turned off, so
    /// a later policy does not let them back in.
    pub(super) fn restrict(&mut self, now: u64, local: bool, remote: bool, owner: &str) -> Result<(), String> {
        if self.locked.is_some() || (local && remote) {
            return Ok(());
        }
        if local || remote {
            let own = Via::Loopback.shown();
            let ids: Vec<_> = self.stored.clients.iter().filter(|client| (client.via == own) == remote).map(|client| client.id.clone()).collect();
            if !ids.is_empty() || !(remote || self.stored.networks.is_empty()) {
                self.save(|stored| {
                    stored.end(&ids, false, now);
                    if !remote {
                        stored.networks.clear();
                    }
                    Ok(())
                })?;
            }
            let reason = if remote { "allows client access through added addresses only, not through this computer's own." } else { "allows client access through this computer's own address only." };
            self.denied = Some(Denied { loopback: remote, reason: format!("{owner} {reason}") });
            return Ok(());
        }
        if self.stored.enabled || !self.stored.clients.is_empty() || self.stored.terminals {
            let ids: Vec<_> = self.stored.clients.iter().map(|client| client.id.clone()).collect();
            self.save(|stored| {
                stored.end(&ids, false, now);
                stored.enabled = false;
                stored.terminals = false;
                stored.networks.clear();
                Ok(())
            })?;
        }
        self.pairings.clear();
        self.locked = Some(format!("{owner} turned client access off on this computer."));
        Ok(())
    }

    /// Which connections the managed policy refuses, and why.
    pub fn restricted(&self) -> Option<&str> {
        self.denied.as_ref().map(|denied| denied.reason.as_str())
    }

    /// Whether the managed policy refuses requests that arrive `via`.
    pub fn denies(&self, via: &Via) -> bool {
        self.denied.as_ref().is_some_and(|denied| denied.loopback == (*via == Via::Loopback))
    }

    pub fn locked(&self) -> Option<&str> {
        self.locked.as_deref()
    }

    pub fn enabled(&self) -> bool {
        self.locked.is_none() && self.stored.enabled
    }

    pub fn port(&self) -> u16 {
        self.stored.port
    }

    pub fn environment(&self) -> &str {
        &self.stored.environment
    }

    pub fn clients(&self) -> &[Client] {
        &self.stored.clients
    }

    pub fn terminals(&self) -> bool {
        self.stored.terminals
    }

    /// Turning this off retires the grants themselves. Re-enabling requires a new pairing.
    pub fn set_terminals(&mut self, enabled: bool, confirmed: bool, now: u64) -> Result<Vec<String>, String> {
        if enabled && (!confirmed || !self.enabled()) {
            return Err("Turn client access on and confirm terminal access on this computer first.".into());
        }
        let gone: Vec<_> = self.clients().iter().filter(|client| !enabled && client.terminal_grant).map(|client| client.id.clone()).collect();
        self.save(|stored| {
            if enabled && !stored.terminals {
                // Saved by `serve` while terminals were off here: the device keeps its other rights.
                for client in &mut stored.clients {
                    client.terminal_grant = false;
                    client.scopes.retain(|name| name != Scope::Terminal.name());
                }
            }
            stored.terminals = enabled;
            stored.end(&gone, false, now);
            Ok(())
        })?;
        if !enabled {
            self.pairings.retain(|pairing| !pairing.scopes.contains(&Scope::Terminal));
        }
        Ok(gone)
    }

    pub fn pairings(&self) -> &[Pairing] {
        &self.pairings
    }

    /// The declared addresses that read; one a newer version wrote in a form this one refuses admits nobody.
    pub fn addresses(&self) -> Vec<Address> {
        self.stored.addresses.iter().filter_map(|text| Address::parse(text).ok()).collect()
    }

    /// Applies `change` to a copy and keeps it only once the file holds it.
    fn save(&mut self, change: impl FnOnce(&mut Stored) -> Result<(), String>) -> Result<(), String> {
        if let Some(reason) = &self.locked {
            return Err(reason.clone());
        }
        let mut next = self.stored.clone();
        change(&mut next)?;
        if next.environment.is_empty() {
            next.environment = secret::id()?;
        }
        if next != self.stored {
            self.write(&next)?;
            self.saved_seen = next.clients.iter().map(|client| (client.id.clone(), client.last_seen)).collect();
            self.stored = next;
        }
        Ok(())
    }

    fn write(&self, stored: &Stored) -> Result<(), String> {
        let mut file = stored.clone();
        if let Some(window) = &self.window {
            file.enabled = window.enabled;
            file.terminals = window.terminals;
            file.addresses.clone_from(&window.addresses);
            file.networks.clone_from(&window.networks);
            if window.port != 0 {
                file.port = window.port;
            }
        }
        write_json(&self.path, &serde_json::to_value(&file).map_err(|error| error.to_string())?)
    }

    /// Turns client access on for `serve`: on `port` when one is given, and in from no local network, whatever the
    /// window's settings say. Those stay in the file. Only who is paired is saved.
    pub fn lend(&mut self, port: Option<u16>, terminals: bool) -> Result<(), String> {
        if let Some(reason) = &self.locked {
            return Err(reason.clone());
        }
        self.window = Some(self.stored.clone());
        self.stored.enabled = true;
        self.stored.terminals = terminals;
        self.stored.networks.clear();
        if let Some(port) = port {
            self.stored.port = port;
        }
        Ok(())
    }

    /// Turns client access on or off, on `port` when the listener just chose one.
    pub fn set_enabled(&mut self, enabled: bool, port: Option<u16>) -> Result<(), String> {
        self.save(|stored| {
            stored.enabled = enabled;
            if let Some(port) = port {
                stored.port = port;
            }
            if !enabled {
                // Turning client access on again opens 127.0.0.1 alone, as its question says.
                stored.networks.clear();
            }
            Ok(())
        })?;
        if !enabled {
            // A code made while it was on must not work when it is turned on again later.
            self.pairings.clear();
        }
        Ok(())
    }

    pub fn set_port(&mut self, port: u16) -> Result<(), String> {
        self.save(|stored| {
            stored.port = port;
            Ok(())
        })
    }

    /// The local networks the owner lets devices in from; empty while network access is off.
    pub fn networks(&self) -> &[String] {
        &self.stored.networks
    }

    /// Lets devices in from `networks` and from no other local network.
    pub fn set_networks(&mut self, networks: Vec<String>) -> Result<(), String> {
        if !networks.is_empty() {
            self.permit(false)?;
            if !self.enabled() {
                return Err("Turn client access on first. Nothing was changed.".into());
            }
            if networks.len() > MAX_ADDRESSES {
                return Err(format!("Agent keeps up to {MAX_ADDRESSES} local networks. Turn network access off and on again to start over."));
            }
        }
        self.save(|stored| {
            stored.networks = networks;
            Ok(())
        })
    }

    /// Whether a listener on a local network answers under `origin`.
    pub fn open_at(&self, origin: &str) -> bool {
        self.open_at.iter().any(|open| open == origin)
    }

    /// Takes the origins the listeners on local networks answer under from now on. A pairing whose link opens one that
    /// is gone is cancelled. Whether anything changed.
    pub fn set_open_at(&mut self, origins: Vec<String>) -> bool {
        if origins == self.open_at {
            return false;
        }
        let before = std::mem::replace(&mut self.open_at, origins);
        self.pairings.retain(|pairing| !before.contains(&pairing.address) || self.open_at.contains(&pairing.address));
        self.network_attempts.retain(|(origin, _)| self.open_at.contains(origin));
        true
    }

    pub fn add_address(&mut self, text: &str) -> Result<String, String> {
        let origin = Address::parse(text)?.origin();
        self.permit(false)?;
        let added = origin.clone();
        self.save(move |stored| {
            if stored.addresses.contains(&origin) {
                return Ok(());
            }
            if stored.addresses.len() >= MAX_ADDRESSES {
                return Err(format!("Agent keeps up to {MAX_ADDRESSES} addresses. Remove one first."));
            }
            stored.addresses.push(origin);
            Ok(())
        })?;
        Ok(added)
    }

    /// Refuses a change that needs the kind of connection the managed policy denies.
    fn permit(&self, loopback: bool) -> Result<(), String> {
        match &self.denied {
            Some(denied) if denied.loopback == loopback => Err(denied.reason.clone()),
            _ => Ok(()),
        }
    }

    /// Removes a declared address. Requests under it are refused from now on, and a pairing whose link opens it is
    /// cancelled; clients that paired through it stay paired and work through any other address.
    pub fn remove_address(&mut self, origin: &str) -> Result<(), String> {
        self.save(|stored| {
            stored.addresses.retain(|address| address != origin);
            Ok(())
        })?;
        self.pairings.retain(|pairing| pairing.address != origin);
        Ok(())
    }

    /// Makes a pairing and its one-time code for a link under `address`: a declared origin, or this computer's own.
    pub fn pair(&mut self, label: &str, scopes: Vec<Scope>, address: Option<&str>, now: u64) -> Result<Pairing, String> {
        self.pair_as("", label, scopes, address, now)
    }

    pub fn pair_as(&mut self, kind: &str, label: &str, scopes: Vec<Scope>, address: Option<&str>, now: u64) -> Result<Pairing, String> {
        let allowed = match kind {
            "" => scopes.iter().all(|scope| Scope::ALL.contains(scope)),
            "agent" => scopes == [Scope::Read] || scopes == [Scope::Read, Scope::Operate],
            "link" => scopes == [Scope::Read],
            _ => false,
        };
        if !allowed {
            return Err("That pairing cannot grant these permissions. Nothing was created.".into());
        }
        self.make_pairing(kind, label, scopes, "", address, now)
    }

    /// Makes a pairing for an outside app at `level`: reading alone, or sessions that run in its mode at most.
    pub fn pair_app(&mut self, label: &str, level: Level, address: Option<&str>, now: u64) -> Result<Pairing, String> {
        let scopes = if level.operates() { vec![Scope::Read, Scope::Operate] } else { vec![Scope::Read] };
        self.make_pairing("agent", label, scopes, level.mode().unwrap_or_default(), address, now)
    }

    pub fn pair_terminal(&mut self, label: &str, address: Option<&str>, confirmed: bool, now: u64) -> Result<Pairing, String> {
        if !confirmed || !self.terminals() {
            return Err("Enable terminals and confirm access for this browser first. Nothing was created.".into());
        }
        self.make_pairing("", label, vec![Scope::Read, Scope::Terminal], "", address, now)
    }

    /// Makes a pairing for the owner's own browser, for the terminal that runs `serve`: everything a device may be
    /// given. A shell is among it only where the code travels encrypted or not at all.
    pub fn pair_served(&mut self, address: Option<&str>, now: u64) -> Result<Pairing, String> {
        if self.window.is_none() {
            return Err("Pair a device in Agent's window.".into());
        }
        let mut scopes = Scope::ALL.to_vec();
        if self.terminals() && address.is_none_or(|address| address.starts_with("https://")) {
            scopes.push(Scope::Terminal);
        }
        self.make_pairing("", "", scopes, "", address, now)
    }

    fn make_pairing(&mut self, kind: &str, label: &str, scopes: Vec<Scope>, max_mode: &str, address: Option<&str>, now: u64) -> Result<Pairing, String> {
        if let Some(reason) = &self.locked {
            return Err(reason.clone());
        }
        if !self.stored.enabled || self.stored.port == 0 {
            return Err("Turn client access on first. Nothing was created.".into());
        }
        self.drop_expired_pairings(now);
        if self.pairings.len() >= MAX_PAIRINGS {
            return Err(format!("{MAX_PAIRINGS} pairing links are waiting. Cancel one or wait for it to expire."));
        }
        if self.stored.clients.len() >= MAX_CLIENTS {
            return Err(format!("Agent keeps up to {MAX_CLIENTS} paired clients. Revoke one first."));
        }
        let own = super::address::loopback(self.stored.port);
        let address = match address {
            Some(origin) if origin == own => own,
            Some(origin) if self.open_at(origin) => origin.to_string(),
            Some(origin) => self.addresses().iter().map(Address::origin).find(|declared| declared == origin).ok_or("That address is no longer in the list. Choose another. Nothing was created.")?,
            None => own,
        };
        self.permit(address == super::address::loopback(self.stored.port))?;
        if (kind == "agent" || scopes.contains(&Scope::Terminal) || (!kind.is_empty() && self.open_at(&address)))
            && address != super::address::loopback(self.stored.port)
            && !address.starts_with("https://")
        {
            return Err("Choose an HTTPS address or this computer's local address. Nothing was created.".into());
        }
        let pairing = Pairing {
            id: secret::id()?,
            kind: kind.to_string(),
            code: secret::code()?,
            label: label_of(label)?,
            scopes,
            max_mode: max_mode.to_string(),
            address,
            created: now,
            expires: now + PAIRING_LIFE_MS,
        };
        self.pairings.push(pairing.clone());
        Ok(pairing)
    }

    pub fn pairing(&mut self, id: &str, now: u64) -> Option<&Pairing> {
        self.drop_expired_pairings(now);
        self.pairings.iter().find(|pairing| pairing.id == id)
    }

    pub fn cancel_pairing(&mut self, id: &str) {
        self.pairings.retain(|pairing| pairing.id != id);
    }

    fn drop_expired_pairings(&mut self, now: u64) {
        self.pairings.retain(|pairing| now < pairing.expires);
    }

    fn attempts(&mut self, via: &Via, now: u64) -> &mut Attempts {
        let Via::Network { origin, .. } = via else { return &mut self.attempts };
        let at = self.network_attempts.iter().position(|(at, _)| at == origin).unwrap_or_else(|| {
            self.network_attempts.push((origin.clone(), Attempts::new(now)));
            self.network_attempts.len() - 1
        });
        &mut self.network_attempts[at].1
    }

    /// Trades the code a device typed for a client and its token. The code works once; the token is returned here and
    /// nowhere else.
    pub fn redeem(&mut self, typed: &str, device: &str, kind: &str, via: &Via, now: u64) -> Result<(Client, Secret), PairRefusal> {
        self.redeem_for(typed, device, kind, false, via, now)
    }

    pub fn redeem_browser(&mut self, typed: &str, device: &str, via: &Via, now: u64) -> Result<(Client, Secret), PairRefusal> {
        self.redeem_for(typed, device, "", true, via, now)
    }

    fn redeem_for(&mut self, typed: &str, device: &str, kind: &str, browser: bool, via: &Via, now: u64) -> Result<(Client, Secret), PairRefusal> {
        if self.locked.is_some() || !self.stored.enabled {
            return Err(PairRefusal::Invalid);
        }
        self.drop_expired_pairings(now);
        // Checked before the code: with none left, a guess learns nothing.
        self.attempts(via, now).check(now).map_err(PairRefusal::Slow)?;
        let digest = secret::typed_code(typed).map(|code| code.digest());
        // Every waiting code is compared, so the time taken does not say which one came close.
        let mut found = None;
        for (at, pairing) in self.pairings.iter().enumerate() {
            if digest.as_deref().is_some_and(|digest| secret::same(digest, &pairing.code.digest())) {
                found = Some(at);
            }
        }
        let Some(at) = found.filter(|&at| {
            let pairing = &self.pairings[at];
            let terminal = pairing.scopes.contains(&Scope::Terminal);
            // A pairing made for a local network's address works there alone, and no other works there: its code and
            // its link cross that network in the clear, so whoever reads them must not get in another way.
            let route = match via {
                Via::Network { origin, .. } => kind.is_empty() && pairing.address == *origin,
                _ => !self.open_at(&pairing.address),
            };
            pairing.kind == kind && route && (!terminal || (browser && self.terminals())) && (!(terminal || kind == "agent") || via.sealed())
        }) else {
            self.attempts(via, now).left -= 1;
            return Err(PairRefusal::Invalid);
        };
        if self.stored.clients.len() >= MAX_CLIENTS {
            return Err(PairRefusal::Full);
        }
        let pairing = self.pairings[at].clone();
        let token = secret::token().map_err(PairRefusal::Failed)?;
        let device = plain(device, LABEL_MAX);
        let label = if pairing.label.is_empty() { if device.is_empty() { "Paired device".to_string() } else { device.clone() } } else { pairing.label.clone() };
        let client = Client {
            id: secret::id().map_err(PairRefusal::Failed)?,
            label,
            scopes: pairing.scopes.iter().map(|scope| scope.name().to_string()).collect(),
            token_sha256: token.digest(),
            created: now,
            last_seen: now,
            via: via.shown(),
            network: via.network().map(str::to_string),
            device,
            kind: pairing.kind,
            terminal_grant: pairing.scopes.contains(&Scope::Terminal),
            changes_grant: pairing.scopes.contains(&Scope::Files),
            max_mode: pairing.max_mode,
            extra: Map::new(),
        };
        let added = client.clone();
        // The code is spent only once the client is in the file: a failed write leaves it usable.
        self.save(move |stored| {
            stored.clients.push(added);
            Ok(())
        })
        .map_err(PairRefusal::Failed)?;
        self.pairings.remove(at);
        Ok((client, token))
    }

    #[cfg(test)]
    pub fn authenticate(&mut self, token: &str, now: u64) -> Result<Client, AuthRefusal> {
        self.authenticate_for(token, now, |_| true)
    }

    /// Marks a token used only if this route accepts its kind and transport.
    pub fn authenticate_for(&mut self, token: &str, now: u64, accepts: impl FnOnce(&Client) -> bool) -> Result<Client, AuthRefusal> {
        if self.locked.is_some() || !self.stored.enabled {
            return Err(AuthRefusal::Unknown);
        }
        let digest = secret::presented_token(token).map(|token| token.digest()).ok_or(AuthRefusal::Unknown)?;
        let mut found = None;
        for (at, client) in self.stored.clients.iter().enumerate() {
            if secret::same(&digest, &client.token_sha256) {
                found = Some(at);
            }
        }
        let Some(at) = found else {
            let mut ended = None;
            for known in &self.stored.ended {
                if secret::same(&digest, &known.token_sha256) && now < known.at.saturating_add(IDLE_LIFE_MS) {
                    ended = Some(known.expired);
                }
            }
            return Err(match ended {
                Some(true) => AuthRefusal::Expired(String::new()),
                Some(false) => AuthRefusal::Revoked,
                None => AuthRefusal::Unknown,
            });
        };
        if now >= self.stored.clients[at].expires() {
            let id = self.stored.clients[at].id.clone();
            let gone = [id.clone()];
            // Refused either way: an expired client that could not be removed from the file is still expired.
            let _ = self.save(|stored| {
                stored.end(&gone, true, now);
                Ok(())
            });
            return Err(AuthRefusal::Expired(id));
        }
        let client = &self.stored.clients[at];
        if !accepts(client) || (client.terminal_grant && (!self.terminals() || !client.allows(Scope::Terminal))) {
            return Err(AuthRefusal::WrongRoute);
        }
        Ok(self.used(at, now))
    }

    /// Marks client `id` used now, as holding a stream open is; refused once it is no longer paired.
    pub fn touch(&mut self, id: &str, now: u64) -> Result<(), AuthRefusal> {
        if self.locked.is_some() || !self.stored.enabled {
            return Err(AuthRefusal::Unknown);
        }
        let at = self.stored.clients.iter().position(|client| client.id == id).ok_or(AuthRefusal::Unknown)?;
        if now >= self.stored.clients[at].expires() {
            return Err(AuthRefusal::Expired(id.to_string()));
        }
        self.used(at, now);
        Ok(())
    }

    /// Moves a client's last use to `now`, and writes it once it is an hour past what the file says.
    fn used(&mut self, at: usize, now: u64) -> Client {
        self.stored.clients[at].last_seen = now.max(self.stored.clients[at].last_seen);
        let client = self.stored.clients[at].clone();
        let saved = self.saved_seen.iter().find(|(id, _)| *id == client.id).map_or(0, |(_, seen)| *seen);
        if client.last_seen >= saved + SEEN_STEP_MS {
            self.flush();
        }
        client
    }

    /// Writes the clients' last use, which `authenticate` keeps in memory between steps. Best effort: a client whose
    /// last use is not written only expires a little early.
    pub fn flush(&mut self) {
        if self.locked.is_some() {
            return;
        }
        let current: Vec<(String, u64)> = self.stored.clients.iter().map(|client| (client.id.clone(), client.last_seen)).collect();
        if current == self.saved_seen {
            return;
        }
        match self.write(&self.stored) {
            Ok(()) => self.saved_seen = current,
            Err(error) => eprintln!("ade: client access: {}", ade_core::log::redact(&error)),
        }
    }

    /// Removes the clients that sat unused for 30 days and the pairings past their five minutes; the ids of the
    /// removed clients.
    pub fn prune(&mut self, now: u64) -> Vec<String> {
        self.drop_expired_pairings(now);
        let expired: Vec<String> = self.stored.clients.iter().filter(|client| now >= client.expires()).map(|client| client.id.clone()).collect();
        if expired.is_empty() {
            return expired;
        }
        let gone = expired.clone();
        match self.save(move |stored| {
            stored.end(&gone, true, now);
            Ok(())
        }) {
            Ok(()) => expired,
            Err(_) => Vec::new(),
        }
    }

    /// Revokes a client: its token stops working with this call. Whether there was one.
    pub fn revoke(&mut self, id: &str, now: u64) -> Result<bool, String> {
        if !self.stored.clients.iter().any(|client| client.id == id) {
            return Ok(false);
        }
        let gone = [id.to_string()];
        self.save(|stored| {
            stored.end(&gone, false, now);
            Ok(())
        })?;
        Ok(true)
    }

    /// Revokes every client and cancels every pairing; the ids of the clients.
    pub fn revoke_all(&mut self, now: u64) -> Result<Vec<String>, String> {
        let ids: Vec<String> = self.stored.clients.iter().map(|client| client.id.clone()).collect();
        self.save(|stored| {
            stored.end(&ids, false, now);
            Ok(())
        })?;
        self.pairings.clear();
        Ok(ids)
    }

    pub fn rename(&mut self, id: &str, label: &str) -> Result<(), String> {
        let label = label_of(label)?;
        if label.is_empty() {
            return Err("A client needs a name.".into());
        }
        self.save(|stored| {
            let client = stored.clients.iter_mut().find(|client| client.id == id).ok_or("That client is no longer paired.")?;
            client.label = label;
            Ok(())
        })
    }
}

/// Text from a page or a device as one line of at most `max` characters.
pub fn plain(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect()
}

fn label_of(text: &str) -> Result<String, String> {
    let label = plain(text, usize::MAX);
    if label.chars().count() > LABEL_MAX {
        return Err(format!("A name is at most {LABEL_MAX} characters."));
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn on(root: &Path) -> Access {
        let mut access = Access::open(root, NOW);
        access.set_enabled(true, Some(4242)).unwrap();
        access
    }

    fn paired(access: &mut Access, scopes: &[Scope], now: u64) -> (Client, Secret) {
        let pairing = access.pair("Phone", scopes.to_vec(), None, now).unwrap();
        let code = pairing.code().expose().to_string();
        access.redeem(&code, "Safari on iPhone", "", &Via::Loopback, now).unwrap()
    }

    #[test]
    fn serve_opens_its_own_way_in_and_leaves_the_windows_settings_in_the_file() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        access.add_address("https://my-mac.example.ts.net").unwrap();
        access.set_networks(vec!["192.168.1.0/24".into()]).unwrap();
        access.set_enabled(false, None).unwrap();
        let file = || -> Value { serde_json::from_str(&std::fs::read_to_string(root.path().join(FILE)).unwrap()).unwrap() };
        let window = file();
        assert!(access.pair_served(None, NOW).is_err(), "only `serve` makes these");

        access.lend(Some(5000), true).unwrap();
        assert!(access.enabled() && access.terminals() && access.networks().is_empty());
        assert_eq!(access.port(), 5000);
        access.add_address("https://other.example.ts.net").unwrap();
        let pairing = access.pair_served(None, NOW).unwrap();
        assert!(pairing.scopes.contains(&Scope::Terminal) && Scope::ALL.iter().all(|scope| pairing.scopes.contains(scope)));
        let (client, token) = access.redeem_browser(pairing.code().expose(), "Safari", &Via::Loopback, NOW).unwrap();
        let kept = file();
        for setting in ["enabled", "terminals", "port", "networks", "addresses"] {
            assert_eq!(kept[setting], window[setting], "{setting}");
        }
        assert_eq!(kept["clients"][0]["id"], client.id.as_str(), "who is paired stays");

        let mut window = Access::open(root.path(), NOW);
        window.set_enabled(true, Some(5001)).unwrap();
        assert_eq!(window.authenticate(token.expose(), NOW), Err(AuthRefusal::WrongRoute));
        window.set_terminals(true, true, NOW).unwrap();
        assert_eq!(window.authenticate(token.expose(), NOW).unwrap().scopes(), Scope::ALL, "a shell takes a new pairing");

        let mut closed = on(tempfile::tempdir().unwrap().path());
        closed.lend(None, false).unwrap();
        assert!(!closed.pair_served(None, NOW).unwrap().scopes.contains(&Scope::Terminal));
    }

    #[test]
    fn the_file_is_private_and_holds_no_token_and_no_code() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        access.add_address("https://my-mac.example.ts.net").unwrap();
        let waiting = access.pair("Tablet", vec![Scope::Read], Some("https://my-mac.example.ts.net"), NOW).unwrap();
        let (client, token) = paired(&mut access, &[Scope::Read, Scope::Operate], NOW);
        let text = std::fs::read_to_string(root.path().join(FILE)).unwrap();
        assert!(!text.contains(token.expose()), "the token is not in the file");
        assert!(!text.contains(waiting.code().expose()), "a waiting code is not in the file");
        assert!(text.contains(&token.digest()) && text.contains(&client.id));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(root.path().join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let stored: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(stored["version"], 1);
        assert_eq!(stored["enabled"], true);
        assert_eq!(stored["port"], 4242);
        assert_eq!(stored["addresses"], serde_json::json!(["https://my-mac.example.ts.net"]));
        assert_eq!(stored["clients"][0]["scopes"], serde_json::json!(["orchestration:read", "orchestration:operate"]));
        assert_eq!(stored["environment"].as_str().unwrap().len(), 32);
        // Neither prints: a Debug of the pairing or the token shows no secret.
        assert!(!format!("{waiting:?}").contains(waiting.code().expose()));
        assert!(!format!("{token:?}").contains(token.expose()));
    }

    #[test]
    fn a_code_pairs_one_device_once() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        let pairing = access.pair("  Living room\tiPad ", vec![Scope::Read, Scope::Diagnostics], None, NOW).unwrap();
        assert_eq!(pairing.label, "Living roomiPad");
        assert_eq!(pairing.link(), format!("http://127.0.0.1:4242/pair#token={}", pairing.code().expose()));
        assert_eq!(pairing.expires, NOW + PAIRING_LIFE_MS);
        let typed = secret::grouped(pairing.code()).to_lowercase();
        let (client, token) = access.redeem(&typed, "Safari on iPad", "", &Via::Declared("https://my-mac.example.ts.net".into()), NOW + 1000).unwrap();
        assert_eq!((client.label.as_str(), client.device.as_str(), client.via.as_str()), ("Living roomiPad", "Safari on iPad", "https://my-mac.example.ts.net"));
        assert_eq!(client.scopes(), [Scope::Read, Scope::Diagnostics]);
        assert!(access.pairings().is_empty(), "the code is spent");
        assert_eq!(access.redeem(&typed, "Another", "", &Via::Loopback, NOW + 2000), Err(PairRefusal::Invalid), "a second device gets nothing");
        assert_eq!(access.authenticate(token.expose(), NOW + 3000).unwrap().id, client.id);
        assert_eq!(access.clients().len(), 1);
        // The owner chooses the kind when creating the code. A different route cannot spend it.
        let pairing = access.pair_as("agent", "Outside app", vec![Scope::Read], None, NOW).unwrap();
        let code = pairing.code().expose().to_string();
        for kind in ["", "agent\n", "link"] {
            assert_eq!(access.redeem(&code, "app", kind, &Via::Loopback, NOW), Err(PairRefusal::Invalid));
        }
        let (agent, _) = access.redeem(&code, "app", "agent", &Via::Loopback, NOW).unwrap();
        assert_eq!((agent.kind.as_str(), client.kind.as_str()), ("agent", ""));
        let stored: Value = read_json(&root.path().join(FILE)).unwrap().unwrap();
        assert_eq!((&stored["clients"][1]["kind"], stored["clients"][0].get("kind")), (&serde_json::json!("agent"), None));
    }

    #[test]
    fn grants_are_bound_to_the_kind_and_terminals_need_a_fresh_confirmed_browser_pairing() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        assert!(!access.terminals());
        assert!(access.pair_terminal("Phone", None, true, NOW).is_err());
        assert!(access.set_terminals(true, false, NOW).is_err());
        access.set_terminals(true, true, NOW).unwrap();
        assert!(access.pair_terminal("Phone", None, false, NOW).is_err());
        for kind in ["", "agent", "link", "unknown"] {
            assert!(access.pair_as(kind, "", vec![Scope::Read, Scope::Terminal], None, NOW).is_err());
        }
        for (kind, scope) in [("agent", Scope::Files), ("agent", Scope::Diagnostics), ("agent", Scope::SourceControl), ("link", Scope::SourceControl), ("link", Scope::Operate), ("other", Scope::Read)]
        {
            assert!(access.pair_as(kind, "", vec![Scope::Read, scope], None, NOW).is_err());
        }
        let lan = access.add_address("http://192.168.1.12:3000").unwrap();
        assert!(access.pair_terminal("Phone", Some(&lan), true, NOW).is_err());
        assert!(access.pair_as("agent", "App", vec![Scope::Read], Some(&lan), NOW).is_err());
        let (device, _) = paired(&mut access, &Scope::ALL, NOW);
        assert!(!device.allows(Scope::Terminal));
        let code = access.pair_terminal("Phone", None, true, NOW).unwrap();
        let typed = code.code().expose();
        assert_eq!(access.redeem(typed, "", "", &Via::Loopback, NOW), Err(PairRefusal::Invalid));
        assert_eq!(access.redeem_browser(typed, "", &Via::Declared(lan), NOW), Err(PairRefusal::Invalid));
        let (phone, token) = access.redeem_browser(typed, "", &Via::Loopback, NOW).unwrap();
        assert_eq!(phone.scopes(), [Scope::Read, Scope::Terminal]);
        let mut access = Access::open(root.path(), NOW);
        assert!(access.terminals());
        assert!(access.authenticate(token.expose(), NOW).unwrap().allows(Scope::Terminal));
        access.pair_terminal("Later", None, true, NOW).unwrap();
        let ordinary = access.pair("", vec![Scope::Read], None, NOW).unwrap();
        assert_eq!(access.set_terminals(false, false, NOW).unwrap(), [phone.id]);
        assert_eq!(access.clients()[0].id, device.id);
        assert_eq!(access.pairings().len(), 1);
        assert_eq!(access.pairings()[0].id, ordinary.id);
        access.set_terminals(true, true, NOW).unwrap();
        assert_eq!(access.authenticate(token.expose(), NOW), Err(AuthRefusal::Revoked));
    }

    #[test]
    fn wrong_codes_run_out_and_come_back_slowly() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        let pairing = access.pair("Phone", vec![Scope::Read], None, NOW).unwrap();
        let code = pairing.code().expose().to_string();
        for _ in 0..ATTEMPTS {
            assert_eq!(access.redeem("ABCD2345WXYZ", "", "", &Via::Loopback, NOW), Err(PairRefusal::Invalid));
        }
        // Out of attempts, even the right code is not looked at, so a flood of guesses learns nothing.
        assert_eq!(access.redeem(&code, "", "", &Via::Loopback, NOW), Err(PairRefusal::Slow(5)));
        assert_eq!(access.redeem("not a code", "", "", &Via::Loopback, NOW + 3_000), Err(PairRefusal::Slow(2)));
        assert_eq!(access.pairings().len(), 1, "the waiting code is untouched");
        assert!(access.redeem(&code, "", "", &Via::Loopback, NOW + 5_000).is_ok(), "one attempt came back");
        // A right code costs no attempt: the next wrong one is still answered as wrong.
        assert_eq!(access.redeem("ABCD2345WXYZ", "", "", &Via::Loopback, NOW + 5_000), Err(PairRefusal::Invalid));
        assert_eq!(access.redeem("ABCD2345WXYZ", "", "", &Via::Loopback, NOW + 5_000), Err(PairRefusal::Slow(5)));
        // Long quiet fills the bucket again, and no further.
        for _ in 0..ATTEMPTS {
            assert_eq!(access.redeem("ABCD2345WXYZ", "", "", &Via::Loopback, NOW + 3_600_000), Err(PairRefusal::Invalid));
        }
        assert!(matches!(access.redeem("ABCD2345WXYZ", "", "", &Via::Loopback, NOW + 3_600_000), Err(PairRefusal::Slow(_))));
    }

    #[test]
    fn a_revoked_client_is_refused_at_once() {
        let root = tempfile::tempdir().unwrap();
        let mut access = on(root.path());
        let (first, first_token) = paired(&mut access, &[Scope::Read], NOW);
        let (second, second_token) = paired(&mut access, &[Scope::Read], NOW);
        assert!(access.authenticate(first_token.expose(), NOW).is_ok());
        assert_eq!(access.revoke(&first.id, NOW), Ok(true));
        assert_eq!(access.authenticate(first_token.expose(), NOW), Err(AuthRefusal::Revoked), "the device hears why");
        assert_eq!(access.authenticate(second_token.expose(), NOW).unwrap().id, second.id, "the other client is untouched");
        assert_eq!(access.revoke(&first.id, NOW), Ok(false));
        // The file agrees, so a restart does not bring the client back.
        let mut again = Access::open(root.path(), NOW);
        assert_eq!(again.authenticate(first_token.expose(), NOW), Err(AuthRefusal::Revoked));
        assert!(again.authenticate(second_token.expose(), NOW).is_ok());
        let waiting = again.pair("Tablet", vec![Scope::Read], None, NOW).unwrap();
        assert_eq!(again.revoke_all(NOW).unwrap(), [second.id.as_str()]);
        assert_eq!(again.authenticate(second_token.expose(), NOW), Err(AuthRefusal::Revoked));
        assert_eq!(again.redeem(waiting.code().expose(), "", "", &Via::Loopback, NOW), Err(PairRefusal::Invalid), "revoking all cancels the waiting links too");
        // What is remembered of an ended pairing is the hash of a dead token, and only for 30 days.
        let text = std::fs::read_to_string(root.path().join(FILE)).unwrap();
        assert!(text.contains(&first_token.digest()) && !text.contains(first_token.expose()) && !text.contains(&first.id), "{text}");
        let (third, _) = paired(&mut again, &[Scope::Read], NOW + IDLE_LIFE_MS);
        assert_eq!(again.revoke(&third.id, NOW + IDLE_LIFE_MS), Ok(true));
        assert_eq!(again.authenticate(first_token.expose(), NOW + IDLE_LIFE_MS), Err(AuthRefusal::Unknown), "after 30 days the old token is just unknown");
        // The list of ended tokens does not grow without end.
        for _ in 0..MAX_ENDED + 3 {
            let (client, _) = paired(&mut again, &[Scope::Read], NOW + IDLE_LIFE_MS);
            again.revoke(&client.id, NOW + IDLE_LIFE_MS).unwrap();
        }
        let stored: Value = read_json(&root.path().join(FILE)).unwrap().unwrap();
        assert_eq!(stored["ended"].as_array().unwrap().len(), MAX_ENDED);
    }
}
