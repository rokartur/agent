//! The two files behind the environments page. The host's `~/.agents/settings.json` belongs to the Agent CLI: this
//! reads the four keys that decide where sessions run and whether this computer accepts them, and changes them under
//! the CLI's own lock, keeping every other key. `environments.json` in the app's store is this device's view of the
//! hosts: a label, an icon, the route used to administer one, and its load balancing weight. Neither holds a secret.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const LOCAL: &str = "local";
pub const AUTO: &str = "auto";
/// `DEFAULT_TAILNET_PORT` of `cli/src/settings.rs`.
pub const DEFAULT_PORT: u16 = 24368;
const DEVICE_FILE: &str = "environments.json";
/// Days of presence samples kept per host.
const PRESENCE_DAYS: usize = 14;

/// What the Agent CLI on this computer reads from `~/.agents/settings.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct HostSettings {
    pub serve_tailnet: bool,
    pub port: u16,
    pub environments: Vec<String>,
    pub default_environment: String,
}

pub fn cli_settings(home: &Path) -> PathBuf {
    home.join(".agents").join("settings.json")
}

fn read_document(path: &Path) -> Result<Map<String, Value>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(Value::Object(map)) => Ok(map),
            Ok(Value::Null) => Ok(Map::new()),
            Ok(_) => Err(format!("{} is not a JSON object. Nothing was changed. Fix or remove it by hand, then retry.", path.display())),
            Err(error) => Err(format!("{} is broken: {error}. Nothing was changed. Fix or remove it by hand, then retry.", path.display())),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(format!("Cannot read {}: {error}. Nothing was changed.", path.display())),
    }
}

pub fn host_settings(home: &Path) -> Result<HostSettings, String> {
    Ok(host_settings_of(&read_document(&cli_settings(home))?))
}

/// The defaults are `from_json`'s in `cli/src/settings.rs`.
fn host_settings_of(own: &Map<String, Value>) -> HostSettings {
    let names = |value: Option<&Value>| value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    HostSettings {
        serve_tailnet: own.get("serve_tailnet").and_then(Value::as_bool).unwrap_or(false),
        port: own.get("tailnet_port").and_then(Value::as_u64).and_then(|port| u16::try_from(port).ok()).filter(|port| *port > 0).unwrap_or(DEFAULT_PORT),
        environments: names(own.get("environments")),
        default_environment: own.get("default_environment").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(LOCAL).to_string(),
    }
}

/// Changes the CLI's settings under `settings.json.lock`, the lock every agent process takes before it writes the
/// file, so a `/settings` edit in a terminal and this one cannot lose each other's keys. A key this version does not
/// know stays as it is.
pub fn update_host(home: &Path, change: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>) -> Result<HostSettings, String> {
    let path = cli_settings(home);
    let dir = path.parent().expect("settings.json sits in ~/.agents");
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}. Nothing was changed.", dir.display()))?;
    let lock_path = path.with_extension("json.lock");
    let lock = private().write(true).create(true).truncate(false).open(&lock_path).map_err(|error| format!("Cannot open {}: {error}. Nothing was changed.", lock_path.display()))?;
    lock.lock().map_err(|error| format!("Cannot lock {}: {error}. Nothing was changed.", lock_path.display()))?;
    let mut document = read_document(&path)?;
    let before = document.clone();
    change(&mut document)?;
    if document != before {
        write_private(&path, &format!("{:#}\n", Value::Object(document.clone())))?;
    }
    Ok(host_settings_of(&document))
}

fn private() -> std::fs::OpenOptions {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
}

/// A temp file beside the target, private before anything is written, then renamed over it: a reader sees the old
/// file or the new one. A symlinked settings file, as in a dotfiles checkout, keeps its link.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let path = ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let failed = |error: std::io::Error| format!("Cannot write {}: {error}. The file is unchanged.", path.display());
    let mut out = private().write(true).create(true).truncate(true).open(&temp).map_err(failed)?;
    #[cfg(unix)]
    let restricted = out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600));
    #[cfg(not(unix))]
    let restricted = std::io::Result::Ok(());
    restricted.and_then(|()| out.write_all(text.as_bytes())).and_then(|()| out.sync_all()).and_then(|()| std::fs::rename(&temp, &path)).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        failed(error)
    })
}

/// A Tailscale machine name is the first label of a MagicDNS name. Anything else could be read as an option by the
/// programs the name is handed to.
pub fn valid_name(name: &str) -> Result<(), String> {
    let label = !name.is_empty() && name.len() <= 63 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') && !name.starts_with('-') && !name.ends_with('-');
    if !label {
        return Err(format!("{name:?} is not a Tailscale machine name. Use the name `tailscale status` shows, such as studio. Nothing was changed."));
    }
    if name.eq_ignore_ascii_case(LOCAL) || name.eq_ignore_ascii_case(AUTO) {
        return Err(format!("{name} is reserved: it names this computer or the automatic choice. Nothing was changed."));
    }
    Ok(())
}

/// Adds `name` to `environments`, so the host stays offered while it is offline.
pub fn save_environment(home: &Path, name: &str) -> Result<HostSettings, String> {
    valid_name(name)?;
    update_host(home, |document| {
        let mut names: Vec<Value> = document.get("environments").and_then(Value::as_array).cloned().unwrap_or_default();
        if !names.iter().any(|known| known == name) {
            names.push(json!(name));
            document.insert("environments".into(), Value::Array(names));
        }
        Ok(())
    })
}

/// Removes `name` from `environments`; a default that named it goes back to this computer, since the CLI refuses to
/// start on a host it no longer offers.
pub fn forget_environment(home: &Path, name: &str) -> Result<HostSettings, String> {
    update_host(home, |document| {
        if let Some(Value::Array(names)) = document.get_mut("environments") {
            names.retain(|known| known != name);
        }
        if document.get("default_environment").and_then(Value::as_str) == Some(name) {
            document.remove("default_environment");
        }
        Ok(())
    })
}

/// `default_environment`: `local`, `auto`, or one of `offered`.
pub fn set_default(home: &Path, name: &str, offered: &[String]) -> Result<HostSettings, String> {
    if name != LOCAL && name != AUTO && !offered.iter().any(|known| known == name) {
        return Err(format!("{name} is not one of your environments. The default is unchanged."));
    }
    update_host(home, |document| {
        if name == LOCAL {
            document.remove("default_environment");
        } else {
            document.insert("default_environment".into(), json!(name));
        }
        Ok(())
    })
}

/// How this device administers a host that is not reached as a session server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Route {
    /// An `ssh` destination: an alias of `~/.ssh/config` or `user@host`.
    Ssh { target: String },
    /// A WSL distribution of this Windows computer.
    Wsl { distro: String },
}

impl Route {
    /// The key of a host known only by its route, until a check learns its Tailscale name.
    pub fn id(&self) -> String {
        match self {
            Route::Ssh { target } => format!("ssh:{target}"),
            Route::Wsl { distro } => format!("wsl:{distro}"),
        }
    }
}

/// What the last check over a route found on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Facts {
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    /// `agent --version` there, empty when agent is not installed.
    #[serde(default)]
    pub agent: String,
    /// The version `agent update` would install there: empty when agent has the newest, None when it could not say.
    #[serde(default)]
    pub latest: Option<String>,
    /// Why agent there named no version: a build from source, or GitHub refused it. None when it answered.
    #[serde(default)]
    pub update_problem: Option<String>,
    /// `agent service status` there, its first line.
    #[serde(default)]
    pub service: String,
    /// The host's Tailscale machine name, empty when Tailscale is not running there.
    #[serde(default)]
    pub tailscale: String,
    /// agent has no release for its system.
    #[serde(default)]
    pub unsupported: bool,
    /// Unix milliseconds.
    #[serde(default)]
    pub checked: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
    /// The load balancing weight: 100 prefer, 50 normal, 25 less often, 0 manual only. None is normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// Per day (`YYYY-MM-DD`, UTC): how many refreshes looked for the host and how many found it online.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub presence: BTreeMap<String, (u32, u32)>,
    /// What a newer version wrote.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl HostRecord {
    fn empty(&self) -> bool {
        *self == HostRecord::default()
    }
}

/// This device's records, `environments.json` in the app's store.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// New sessions pick a host by weight and load.
    #[serde(default)]
    pub balancing: bool,
    /// Never pick the local host as a fallback for new desktop Agent sessions.
    #[serde(default)]
    pub remote_only: bool,
    #[serde(default)]
    pub hosts: BTreeMap<String, HostRecord>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Device {
    pub fn load(root: &Path) -> Result<Device, String> {
        let path = root.join(DEVICE_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("{} is broken: {error}. Labels, routes and weights were not loaded. Fix or remove the file, then reopen Environments.", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Device::default()),
            Err(error) => Err(format!("Cannot read {}: {error}.", path.display())),
        }
    }

    pub fn save(&mut self, root: &Path) -> Result<(), String> {
        self.hosts.retain(|_, record| !record.empty());
        std::fs::create_dir_all(root).map_err(|error| format!("Cannot create {}: {error}.", root.display()))?;
        let text = serde_json::to_string_pretty(self).expect("the device records serialize");
        write_private(&root.join(DEVICE_FILE), &format!("{text}\n"))
    }

    pub fn host(&mut self, id: &str) -> &mut HostRecord {
        self.hosts.entry(id.to_string()).or_default()
    }

    /// One refresh saw `id` online or not. Old days fall off.
    pub fn observe(&mut self, id: &str, online: bool, day: &str) {
        let record = self.host(id);
        let sample = record.presence.entry(day.to_string()).or_default();
        sample.0 = sample.0.saturating_add(1);
        sample.1 = sample.1.saturating_add(u32::from(online));
        while record.presence.len() > PRESENCE_DAYS {
            record.presence.pop_first();
        }
    }

    /// A check over a route learned the host's Tailscale name: the record moves under that name and keeps its route.
    pub fn bind(&mut self, id: &str, name: &str) -> String {
        if id == name || valid_name(name).is_err() {
            return id.to_string();
        }
        let Some(found) = self.hosts.remove(id) else { return id.to_string() };
        let known = self.host(name);
        if known.label.is_empty() {
            known.label = found.label;
        }
        if known.icon.is_empty() {
            known.icon = found.icon;
        }
        known.route = found.route.or(known.route.take());
        known.facts = found.facts.or(known.facts.take());
        name.to_string()
    }
}

/// The UTC day of `ms`, `YYYY-MM-DD`, by the civil-from-days algorithm: no time zone data is needed for a counter.
pub fn day(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_unknown_keys_and_a_private_file_and_leaves_a_broken_file_alone() {
        let home = tempfile::tempdir().unwrap();
        let path = cli_settings(home.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"model":"m","from_a_newer_agent":{"a":[1,2]},"environments":["studio"],"default_environment":"studio","plugin_settings":{"token":"sk-test-not-a-real-key"}}"#)
            .unwrap();
        let after = save_environment(home.path(), "mini").unwrap();
        assert_eq!(after.environments, ["studio", "mini"]);
        assert_eq!(save_environment(home.path(), "mini").unwrap().environments, ["studio", "mini"]);
        let after = forget_environment(home.path(), "studio").unwrap();
        assert_eq!((after.environments.as_slice(), after.default_environment.as_str()), (&["mini".to_string()][..], LOCAL));
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["from_a_newer_agent"], json!({"a":[1,2]}));
        assert_eq!(written["plugin_settings"]["token"], "sk-test-not-a-real-key");
        assert_eq!(written["model"], "m");
        assert!(written.get("default_environment").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(set_default(home.path(), "ghost", &["mini".into()]).is_err());
        assert_eq!(set_default(home.path(), AUTO, &[]).unwrap().default_environment, AUTO);
        assert_eq!(set_default(home.path(), "mini", &["mini".into()]).unwrap().default_environment, "mini");

        std::fs::write(&path, "{ not json").unwrap();
        assert!(save_environment(home.path(), "studio").unwrap_err().contains("Nothing was changed"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        assert!(host_settings(home.path()).is_err());
    }

    #[test]
    fn a_missing_file_reads_as_the_cli_defaults_and_no_port_is_opened_by_reading() {
        let home = tempfile::tempdir().unwrap();
        let settings = host_settings(home.path()).unwrap();
        assert_eq!(settings, HostSettings { serve_tailnet: false, port: DEFAULT_PORT, environments: Vec::new(), default_environment: LOCAL.into() });
        assert!(!cli_settings(home.path()).exists());
    }

    #[test]
    fn a_name_that_could_be_an_option_or_a_reserved_word_is_refused() {
        for name in ["", "-oProxyCommand=x", "a b", "studio.tail.ts.net", "local", "AUTO", "a/b", "x;y", "trailing-"] {
            assert!(valid_name(name).is_err(), "{name}");
        }
        for name in ["studio", "mac-mini-2", "A1"] {
            assert!(valid_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn the_device_file_keeps_what_it_does_not_know_and_binds_a_route_to_the_name_a_check_learned() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(DEVICE_FILE),
            r#"{"balancing":true,"later":1,"hosts":{"ssh:box":{"label":"Box","route":{"kind":"ssh","target":"box"},"later":[2]},"studio":{"icon":"server"}}}"#,
        )
        .unwrap();
        let mut device = Device::load(root.path()).unwrap();
        assert_eq!(device.bind("ssh:box", "studio"), "studio");
        assert_eq!(device.bind("ssh:gone", "studio"), "ssh:gone");
        let studio = &device.hosts["studio"];
        assert_eq!((studio.label.as_str(), studio.icon.as_str(), studio.route.clone()), ("Box", "server", Some(Route::Ssh { target: "box".into() })));
        for at in 0..20u64 {
            device.observe("studio", at % 2 == 0, &day(at * 86_400_000));
        }
        assert_eq!(device.hosts["studio"].presence.len(), PRESENCE_DAYS);
        device.host("empty");
        device.save(root.path()).unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(root.path().join(DEVICE_FILE)).unwrap()).unwrap();
        assert_eq!((&saved["later"], &saved["balancing"]), (&json!(1), &json!(true)));
        assert!(saved["hosts"].get("empty").is_none() && saved["hosts"].get("ssh:box").is_none());
        assert_eq!(Device::load(root.path()).unwrap(), device);
    }

    #[test]
    fn days_are_utc_calendar_days() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_798_761_600_000), "2027-01-01");
        assert_eq!(day(1_709_164_800_000), "2024-02-29");
    }
}
