//! What the endpoint keeps, and what the owner's window sees of it. On the disk there is one small file: the key that
//! signs client registrations, and the owner's webhook switch with the origins it lists. Everything else lives in
//! memory and ends with the app: sign-ins that wait, authorization codes, the feeds and the subscriptions.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use base64::Engine as _;
use ring::rand::SecureRandom as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::webhooks::{Hooks, Transport};
use super::{events, oauth, tools, webhooks};

pub const FILE: &str = "external-mcp.json";
/// Sessions a client launched under its own request id, kept to find them again.
const LAUNCHES_KEPT: usize = 256;

type Read = Box<dyn Fn(&Path) -> Result<Option<Value>, String> + Send + Sync>;
type Write = Box<dyn Fn(&Path, &Value) -> Result<(), String> + Send + Sync>;

/// How the settings file is read and written: the app's own private, atomic way.
pub struct Disk {
    read: Read,
    write: Write,
}

impl Disk {
    pub fn new(read: impl Fn(&Path) -> Result<Option<Value>, String> + Send + Sync + 'static, write: impl Fn(&Path, &Value) -> Result<(), String> + Send + Sync + 'static) -> Disk {
        Disk { read: Box::new(read), write: Box::new(write) }
    }

    /// A plain file, for the tests.
    #[cfg(test)]
    pub fn plain() -> Disk {
        Disk::new(
            |path| match std::fs::read(path) {
                Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| error.to_string()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            },
            |path, value| std::fs::write(path, serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?).map_err(|error| error.to_string()),
        )
    }
}

pub struct Options {
    pub disk: Disk,
    /// Milliseconds since the Unix epoch, for the work that outlives a request.
    pub clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// How a webhook is sent.
    pub transport: Arc<dyn Transport>,
    /// How often a feed, a stream and a delivery look at the clock.
    pub tick: Duration,
    /// How often `agent_thread_wait` looks at the session.
    pub wait_step: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct WebhookSettings {
    #[serde(default)]
    enabled: bool,
    /// Origins the owner allows a delivery to: `https://host[:port]`, or `http://` on this computer.
    #[serde(default)]
    origins: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Settings {
    /// The key that signs client registrations, in base64. Made on the first registration.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    client_key: String,
    #[serde(default)]
    webhooks: WebhookSettings,
    /// What a later version wrote is kept.
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// A sign-in that waits for the owner.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PendingView {
    pub id: String,
    /// The name the app gave itself. The app chose it: it proves nothing.
    pub app: String,
    /// Where the access goes: the host, and port, of the address the app is sent back to.
    pub redirect: String,
    /// That address is on the computer whose browser opened the sign-in.
    pub loopback: bool,
    /// The scope names the app asked for. The owner's choice decides, not this.
    pub asked: Vec<String>,
    pub created: u64,
    pub expires: u64,
}

/// A webhook subscription a client holds.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SubscriptionView {
    pub id: String,
    /// The paired client it belongs to, as client access lists it.
    pub client: String,
    pub event: String,
    pub url: String,
    pub expires: u64,
    /// 0 before the first delivery.
    pub last_delivery: u64,
    /// Why the last delivery failed; empty when it did not.
    pub last_error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct WebhooksView {
    pub enabled: bool,
    pub origins: Vec<String>,
    pub subscriptions: Vec<SubscriptionView>,
    /// A subscription lasts this long at most before the client renews it.
    pub lease_minutes: u32,
}

/// A tool as the settings list it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ToolView {
    pub name: String,
    pub title: String,
    /// The scope a client needs to see and call it.
    pub scope: String,
    /// It changes this computer's projects or Agent's defaults, so only an app with full access gets it.
    pub full: bool,
    pub read_only: bool,
    /// Client access lets an outside app call every method it needs. A tool without one is offered to no client.
    pub offered: bool,
    /// It reads and acts, and client access keeps its acting from outside apps: here it only reads.
    pub limited: bool,
}

/// What Settings shows of the endpoint.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ExternalMcpView {
    /// Why the settings file cannot be used; empty when nothing is wrong. Nothing here can be changed while it is set.
    pub problem: String,
    pub pending: Vec<PendingView>,
    pub webhooks: WebhooksView,
    pub tools: Vec<ToolView>,
    /// The scope names an outside app may be given, in the order to offer them. No other is accepted.
    pub scopes: Vec<String>,
    /// What the owner may choose for an app, the least first.
    pub levels: Vec<oauth::LevelView>,
    pub events: Vec<String>,
    /// Clients whose milestone feed is open.
    pub feeds: u32,
    /// Event streams open now.
    pub streams: u32,
    /// A sign-in waits for the owner this many minutes.
    pub pending_minutes: u32,
    pub now: u64,
}

pub struct Shared {
    path: PathBuf,
    disk: Disk,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    pub(super) transport: Arc<dyn Transport>,
    pub(super) tick: Duration,
    pub(super) wait_step: Duration,
    settings: Mutex<Settings>,
    problem: String,
    pub(super) flows: oauth::Flows,
    pub(super) feeds: events::Feeds,
    pub(super) hooks: Hooks,
    /// Client, the client's request id, session.
    launches: Mutex<VecDeque<(String, String, String)>>,
    pub(super) streams: AtomicU32,
    /// Calls of `agent_thread_wait` that wait now.
    pub(super) waits: AtomicU32,
    changed: RwLock<Option<Box<dyn Fn() + Send + Sync>>>,
    stopped: AtomicBool,
    /// New with every start of the app: a cursor of another start says nothing about this one's events.
    pub(super) epoch: String,
    random: ring::rand::SystemRandom,
}

impl Shared {
    /// Reads the settings under `root`. Nothing is written until the owner or a registration changes something.
    pub fn open(root: &Path, options: Options) -> Arc<Shared> {
        let path = root.join(FILE);
        let (settings, problem) = match (options.disk.read)(&path).and_then(|found| found.map(serde_json::from_value::<Settings>).transpose().map_err(|error| format!("{}: {error}", path.display()))) {
            Ok(settings) => (settings.unwrap_or_default(), String::new()),
            Err(reason) => (Settings::default(), format!("Agent cannot read its MCP settings ({reason}). Nothing was changed. Fix or remove the file, then start Agent again.")),
        };
        let epoch = radix36((options.clock)());
        Arc::new(Shared {
            path,
            disk: options.disk,
            clock: options.clock,
            transport: options.transport,
            tick: options.tick,
            wait_step: options.wait_step,
            settings: Mutex::new(settings),
            problem,
            flows: oauth::Flows::default(),
            feeds: events::Feeds::default(),
            hooks: Hooks::default(),
            launches: Mutex::default(),
            streams: AtomicU32::new(0),
            waits: AtomicU32::new(0),
            changed: RwLock::new(None),
            stopped: AtomicBool::new(false),
            epoch,
            random: ring::rand::SystemRandom::new(),
        })
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// Told when what the owner's window shows changed.
    pub fn on_change(&self, changed: impl Fn() + Send + Sync + 'static) {
        *self.changed.write().unwrap() = Some(Box::new(changed));
    }

    pub(super) fn changed(&self) {
        if let Some(changed) = self.changed.read().unwrap().as_ref() {
            changed();
        }
    }

    /// The app is quitting or client access stopped: every feed, stream and delivery ends at its next look.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.hooks.clear();
        self.feeds.wake_all();
    }

    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Random bytes from the system, for a code, an id or a key.
    pub(super) fn random(&self, length: usize) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0u8; length];
        self.random.fill(&mut bytes).map_err(|_| "The system gave no random numbers. Nothing was created.".to_string())?;
        Ok(bytes)
    }

    /// `length` random bytes as text that fits a URL.
    pub(super) fn secret(&self, length: usize) -> Result<String, String> {
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.random(length)?))
    }

    fn save(&self, settings: &Settings) -> Result<(), String> {
        if !self.problem.is_empty() {
            return Err(self.problem.clone());
        }
        let value = serde_json::to_value(settings).map_err(|error| error.to_string())?;
        (self.disk.write)(&self.path, &value).map_err(|reason| format!("Agent could not save its MCP settings ({reason}). Nothing was changed."))
    }

    /// The key client registrations were signed with, if one was ever made. Checking a registration writes nothing:
    /// a request nobody approved cannot make this computer create a file.
    pub(super) fn known_client_key(&self) -> Option<ring::hmac::Key> {
        let settings = self.settings.lock().unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(&settings.client_key).ok().filter(|bytes| bytes.len() == 32)?;
        Some(ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &bytes))
    }

    /// The key client registrations are signed with, made and kept on the first use.
    pub(super) fn client_key(&self) -> Result<ring::hmac::Key, String> {
        let mut settings = self.settings.lock().unwrap();
        let standard = &base64::engine::general_purpose::STANDARD;
        if let Some(bytes) = standard.decode(&settings.client_key).ok().filter(|bytes| bytes.len() == 32) {
            return Ok(ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &bytes));
        }
        let bytes = self.random(32)?;
        let next = Settings { client_key: standard.encode(&bytes), ..settings.clone() };
        self.save(&next)?;
        *settings = next;
        Ok(ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &bytes))
    }

    pub(super) fn webhooks_enabled(&self) -> bool {
        self.settings.lock().unwrap().webhooks.enabled
    }

    pub(super) fn webhook_origins(&self) -> Vec<String> {
        self.settings.lock().unwrap().webhooks.origins.clone()
    }

    /// Turns webhook delivery on or off. Off ends every subscription at once, with no last call to its receiver.
    pub fn set_webhooks(&self, enabled: bool) -> Result<(), String> {
        {
            let mut settings = self.settings.lock().unwrap();
            let mut next = settings.clone();
            next.webhooks.enabled = enabled;
            self.save(&next)?;
            *settings = next;
        }
        if !enabled {
            self.hooks.clear();
        }
        self.changed();
        Ok(())
    }

    /// Lets subscriptions deliver to `url`'s origin.
    pub fn allow_webhook_origin(&self, url: &str) -> Result<(), String> {
        let origin = webhooks::origin_of_setting(url)?;
        {
            let mut settings = self.settings.lock().unwrap();
            if settings.webhooks.origins.contains(&origin) {
                return Ok(());
            }
            if settings.webhooks.origins.len() >= webhooks::MAX_ORIGINS {
                return Err(format!("Agent keeps up to {} webhook receivers. Remove one first. Nothing was changed.", webhooks::MAX_ORIGINS));
            }
            let mut next = settings.clone();
            next.webhooks.origins.push(origin);
            self.save(&next)?;
            *settings = next;
        }
        self.changed();
        Ok(())
    }

    /// Takes an origin off the list: its subscriptions end with this call.
    pub fn forget_webhook_origin(&self, url: &str) -> Result<(), String> {
        let origin = webhooks::origin_of_setting(url).unwrap_or_else(|_| url.trim().to_string());
        {
            let mut settings = self.settings.lock().unwrap();
            let mut next = settings.clone();
            next.webhooks.origins.retain(|known| *known != origin);
            self.save(&next)?;
            *settings = next;
        }
        self.hooks.drop_origin(&origin);
        self.changed();
        Ok(())
    }

    /// The owner ends one subscription: nothing more is delivered for it, with no last call to its receiver.
    pub fn end_subscription(&self, id: &str) -> Result<(), String> {
        if !self.hooks.remove(id) {
            return Err("That subscription has already ended. Nothing was changed.".into());
        }
        self.changed();
        Ok(())
    }

    /// The sign-ins that wait for the owner.
    pub fn pending(&self, now: u64) -> Vec<PendingView> {
        self.flows.waiting(now)
    }

    /// The owner approved sign-in `request` in the window, with a pairing `code` made for it. Nothing is paired yet:
    /// the browser that asked trades the code when it comes back.
    pub fn approve(&self, request: &str, code: &str, now: u64) -> Result<(), String> {
        self.flows.approve(request, code, now)?;
        self.changed();
        Ok(())
    }

    pub fn deny(&self, request: &str, now: u64) -> Result<(), String> {
        self.flows.deny(request, now)?;
        self.changed();
        Ok(())
    }

    /// Remembers the session `client` launched under its own request id.
    pub(super) fn launched(&self, client: &str, request: &str, session: &str) {
        let mut launches = self.launches.lock().unwrap();
        launches.retain(|(owner, known, _)| !(owner == client && known == request));
        if launches.len() >= LAUNCHES_KEPT {
            launches.pop_front();
        }
        launches.push_back((client.into(), request.into(), session.into()));
    }

    pub(super) fn launch_of(&self, client: &str, request: &str) -> Option<String> {
        self.launches.lock().unwrap().iter().find(|(owner, known, _)| owner == client && known == request).map(|(_, _, session)| session.clone())
    }

    /// What Settings shows when client access keeps no method from an outside app.
    #[cfg(test)]
    pub fn view(&self, now: u64) -> ExternalMcpView {
        self.view_with(now, &|_| true, "")
    }

    /// What Settings shows. `offers` says whether client access lets an outside app call a method of its table, and
    /// `max_mode` is the managed policy's limit, empty for none.
    pub fn view_with(&self, now: u64, offers: &dyn Fn(&str) -> bool, max_mode: &str) -> ExternalMcpView {
        let settings = self.settings.lock().unwrap().webhooks.clone();
        ExternalMcpView {
            problem: self.problem.clone(),
            pending: self.pending(now),
            webhooks: WebhooksView { enabled: settings.enabled, origins: settings.origins, subscriptions: self.hooks.views(now), lease_minutes: (webhooks::MAX_TTL_MS / 60_000) as u32 },
            tools: tools::views(offers),
            scopes: oauth::GRANTABLE.iter().map(|scope| scope.name().to_string()).collect(),
            levels: oauth::levels(max_mode),
            events: events::NAMES.iter().map(|name| name.to_string()).collect(),
            feeds: self.feeds.open(),
            streams: self.streams.load(Ordering::SeqCst),
            pending_minutes: (oauth::PENDING_LIFE_MS / 60_000) as u32,
            now,
        }
    }
}

/// A number in base 36, the shortest plain text for it.
pub(super) fn radix36(mut number: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(number % 36) as usize]);
        number /= 36;
        if number == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Text from outside as one line of at most `max` characters.
pub(super) fn plain(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect()
}

/// A time as RFC 3339 in UTC with milliseconds, as the wire formats here write it.
pub(super) fn iso(ms: u64) -> String {
    let (days, rest) = ((ms / 86_400_000) as i64, ms % 86_400_000);
    // Days since 1970-01-01 to a date of the Gregorian calendar (Howard Hinnant's `civil_from_days`).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/external-mcp-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn external_mcp_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<ExternalMcpView>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/external_mcp/state.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file, as it has no exception for it: layout and separators are not compared.
        let bare = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            bare(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == bare(&bindings),
            "ade/web/src/external-mcp-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }

    #[test]
    fn a_time_is_written_as_utc_with_milliseconds() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_800_000_000_000), "2027-01-15T08:00:00.000Z");
        assert_eq!(iso(951_782_399_999), "2000-02-28T23:59:59.999Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z", "2000 is a leap year");
        assert_eq!(iso(4_107_542_400_000), "2100-03-01T00:00:00.000Z", "2100 is not");
        assert_eq!(iso(1_709_251_199_000), "2024-02-29T23:59:59.000Z");
    }

    #[test]
    fn text_from_outside_is_one_bounded_line() {
        assert_eq!(plain("  Claude\u{7}\n Code\t ", 80), "Claude Code");
        assert_eq!(plain("żółć", 2), "żó");
        assert_eq!(radix36(0), "0");
        assert_eq!(radix36(35), "z");
        assert_eq!(radix36(36), "10");
    }

    #[test]
    fn a_settings_file_that_does_not_read_locks_the_settings_and_is_not_written_over() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(FILE), b"{ not json").unwrap();
        let options = || Options { disk: Disk::plain(), clock: Arc::new(|| 1), transport: Arc::new(webhooks::NoTransport), tick: Duration::from_millis(1), wait_step: Duration::from_millis(1) };
        let shared = Shared::open(root.path(), options());
        assert!(shared.view(1).problem.contains("cannot read"), "{}", shared.view(1).problem);
        // Negative: nothing can be changed, and the owner's file is left as it is.
        assert!(shared.set_webhooks(true).is_err() && shared.allow_webhook_origin("https://hooks.example.test").is_err() && shared.client_key().is_err());
        assert_eq!(std::fs::read(root.path().join(FILE)).unwrap(), b"{ not json");
        // A healthy start writes nothing until something changes, and keeps what a later version wrote.
        let fresh = tempfile::tempdir().unwrap();
        let shared = Shared::open(fresh.path(), options());
        assert!(shared.view(1).problem.is_empty() && !shared.view(1).webhooks.enabled);
        assert!(std::fs::read_dir(fresh.path()).unwrap().next().is_none(), "opening writes nothing");
        std::fs::write(fresh.path().join(FILE), br#"{"webhooks": {"enabled": false, "origins": []}, "later": {"x": 1}}"#).unwrap();
        let shared = Shared::open(fresh.path(), options());
        shared.set_webhooks(true).unwrap();
        let kept: Value = serde_json::from_slice(&std::fs::read(fresh.path().join(FILE)).unwrap()).unwrap();
        assert_eq!((kept["later"]["x"].as_u64(), kept["webhooks"]["enabled"].as_bool()), (Some(1), Some(true)));
    }
}
