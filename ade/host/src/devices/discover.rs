//! Lists a host's devices: iOS Simulators from `simctl`, Android Emulators and phones from `adb`, and emulator images
//! (AVDs) that are not running from `emulator -list-avds`. Listing only reads: it boots, installs and changes nothing.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::exec::Exec;
use super::model::{DeviceSummary, Platform, PlatformAvailability};

const LIST_LIMIT: Duration = Duration::from_secs(30);
const PROP_LIMIT: Duration = Duration::from_secs(10);

/// What a host can run, and with what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// `Darwin`, `Linux` or `Windows`.
    pub os: String,
    pub xcrun: bool,
    pub adb: bool,
    pub emulator: bool,
    /// `axe` or `idb`: taps and typing on iOS Simulators.
    pub ios_input: Option<String>,
}

impl Probe {
    pub fn platforms(&self) -> Vec<PlatformAvailability> {
        let ios = if self.os != "Darwin" {
            Some("iOS Simulators need macOS with Xcode.".to_string())
        } else if !self.xcrun {
            Some("Xcode command line tools were not found.".to_string())
        } else {
            None
        };
        let android = if !self.adb && !self.emulator {
            Some("Android SDK was not found. Install it with Android Studio or set ANDROID_HOME to your SDK directory.".to_string())
        } else if !self.adb {
            Some("Android SDK Platform-Tools are missing. Install them in Android Studio's SDK Manager.".to_string())
        } else {
            None
        };
        vec![
            PlatformAvailability { platform: Platform::Ios, available: ios.is_none(), reason: ios },
            PlatformAvailability { platform: Platform::Android, available: android.is_none(), reason: android },
        ]
    }

    pub fn available(&self, platform: Platform) -> bool {
        self.platforms().iter().any(|availability| availability.platform == platform && availability.available)
    }
}

/// This computer's tools, found on its PATH and Android SDK.
pub fn probe_local(exec: &Exec) -> Probe {
    let Exec::Local(local) = exec else { return Probe::default() };
    let os = match std::env::consts::OS {
        "macos" => "Darwin",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    };
    Probe {
        os: os.into(),
        xcrun: cfg!(target_os = "macos") && local.which("xcrun").is_some(),
        adb: local.which("adb").is_some(),
        emulator: local.which("emulator").is_some(),
        ios_input: ["axe", "idb"].into_iter().find(|tool| local.which(tool).is_some()).map(String::from),
    }
}

/// The script that asks another machine the same.
pub const PROBE_SCRIPT: &str = "printf 'os=%s\\n' \"$(uname -s 2>/dev/null)\"
for tool in xcrun adb emulator axe idb; do
  if command -v \"$tool\" >/dev/null 2>&1; then printf '%s=1\\n' \"$tool\"; fi
done
";

pub fn parse_probe(text: &str) -> Probe {
    let mut probe = Probe::default();
    for line in text.lines() {
        match line.trim().split_once('=') {
            Some(("os", os)) => probe.os = if os.starts_with("MINGW") || os.starts_with("MSYS") || os.starts_with("CYGWIN") { "Windows".into() } else { os.into() },
            Some(("xcrun", "1")) => probe.xcrun = true,
            Some(("adb", "1")) => probe.adb = true,
            Some(("emulator", "1")) => probe.emulator = true,
            Some(("axe", "1")) => probe.ios_input = Some("axe".into()),
            Some(("idb", "1")) if probe.ios_input.is_none() => probe.ios_input = Some("idb".into()),
            _ => {}
        }
    }
    probe
}

/// A host's list, and the platforms whose list may be incomplete with why.
#[derive(Debug, Default)]
pub struct Listing {
    pub devices: Vec<DeviceSummary>,
    pub incomplete: Vec<(Platform, String)>,
    /// Phones `adb` sees but cannot use yet, such as one waiting for the user to allow USB debugging.
    pub waiting: Vec<String>,
}

pub fn list(exec: &Exec, host: &str, probe: &Probe, avd_home: Option<&Path>) -> Listing {
    let mut listing = Listing::default();
    if probe.available(Platform::Ios) {
        match exec.run("xcrun", &args(&["simctl", "list", "devices", "available", "--json"]), None, LIST_LIMIT) {
            Ok(out) if out.ok() => match parse_simctl(host, &out.text()) {
                Ok(devices) => listing.devices.extend(devices),
                Err(error) => listing.incomplete.push((Platform::Ios, error)),
            },
            Ok(out) => listing.incomplete.push((Platform::Ios, format!("simctl could not list simulators: {}", out.reason()))),
            Err(error) => listing.incomplete.push((Platform::Ios, error)),
        }
    }
    if probe.available(Platform::Android) {
        let mut running = Vec::new();
        match exec.run("adb", &args(&["devices", "-l"]), None, LIST_LIMIT) {
            Ok(out) if out.ok() => {
                let (ready, waiting) = parse_adb_devices(&out.text());
                listing.waiting = waiting;
                for serial in ready {
                    match exec.run("adb", &args(&["-s", &serial, "shell", "getprop"]), None, PROP_LIMIT) {
                        Ok(props) if props.ok() => running.push(android_device(host, &serial, &parse_getprop(&props.text()))),
                        Ok(props) => listing.incomplete.push((Platform::Android, format!("{serial} did not answer: {}", props.reason()))),
                        Err(error) => listing.incomplete.push((Platform::Android, error)),
                    }
                }
            }
            Ok(out) => listing.incomplete.push((Platform::Android, format!("adb could not list devices: {}", out.reason()))),
            Err(error) => listing.incomplete.push((Platform::Android, error)),
        }
        if probe.emulator {
            match exec.run("emulator", &args(&["-list-avds"]), None, LIST_LIMIT) {
                Ok(out) if out.ok() => {
                    for avd in parse_avds(&out.text()) {
                        // A running emulator is listed by its serial, under its image's name.
                        let name = avd.replace('_', " ");
                        if running.iter().any(|device: &DeviceSummary| !device.physical && device.name == name) {
                            continue;
                        }
                        let version = avd_home.map(|home| avd_version(home, &avd)).unwrap_or_default();
                        listing.devices.push(DeviceSummary { host: host.into(), id: avd, platform: Platform::Android, name, version, booted: false, physical: false });
                    }
                }
                Ok(out) => listing.incomplete.push((Platform::Android, format!("emulator could not list its images: {}", out.reason()))),
                Err(error) => listing.incomplete.push((Platform::Android, error)),
            }
        }
        listing.devices.extend(running);
    }
    listing.devices.sort_by(|a, b| (a.platform, a.physical, !a.booted, &a.name, &a.id).cmp(&(b.platform, b.physical, !b.booted, &b.name, &b.id)));
    listing
}

pub fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

/// `simctl list devices available --json`: the iOS and iPadOS runtimes' simulators. watchOS, tvOS and visionOS are
/// left out, as in T3 Code.
pub fn parse_simctl(host: &str, json: &str) -> Result<Vec<DeviceSummary>, String> {
    let value: Value = serde_json::from_str(json).map_err(|error| format!("simctl answered something other than JSON: {error}"))?;
    let runtimes = value["devices"].as_object().ok_or("simctl's answer has no devices.")?;
    let mut devices = Vec::new();
    for (runtime, list) in runtimes {
        let Some(version) = runtime.rsplit('.').next().and_then(|name| name.strip_prefix("iOS-")) else { continue };
        let version = version.replace('-', ".");
        for device in list.as_array().into_iter().flatten() {
            let (Some(udid), Some(name)) = (device["udid"].as_str(), device["name"].as_str()) else { continue };
            if device["isAvailable"].as_bool() == Some(false) || !valid_udid(udid) {
                continue;
            }
            devices.push(DeviceSummary {
                host: host.into(),
                id: udid.into(),
                platform: Platform::Ios,
                name: name.into(),
                version: version.clone(),
                booted: device["state"].as_str() == Some("Booted"),
                physical: false,
            });
        }
    }
    Ok(devices)
}

/// `adb devices -l`: the serials ready to use, and the ones waiting with why.
pub fn parse_adb_devices(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut ready, mut waiting) = (Vec::new(), Vec::new());
    for line in text.lines().skip_while(|line| !line.starts_with("List of devices")).skip(1) {
        let mut words = line.split_whitespace();
        let (Some(serial), Some(state)) = (words.next(), words.next()) else { continue };
        if !valid_serial(serial) {
            continue;
        }
        match state {
            "device" => ready.push(serial.to_string()),
            "unauthorized" => waiting.push(format!("{serial} is waiting for you to allow USB debugging on it.")),
            "offline" => waiting.push(format!("{serial} is offline. Reconnect it, or restart it.")),
            _ => waiting.push(format!("{serial} is not ready: {}.", line.split_whitespace().skip(1).take_while(|word| !word.contains(':')).collect::<Vec<_>>().join(" "))),
        }
    }
    (ready, waiting)
}

/// `getprop`'s `[key]: [value]` lines.
pub fn parse_getprop(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once("]: [")?;
            Some((key.trim().trim_start_matches('[').to_string(), value.trim().trim_end_matches(']').to_string()))
        })
        .collect()
}

pub fn android_device(host: &str, serial: &str, props: &BTreeMap<String, String>) -> DeviceSummary {
    let prop = |key: &str| props.get(key).map(String::as_str).filter(|value| !value.is_empty());
    let avd = prop("ro.boot.qemu.avd_name").or_else(|| prop("ro.kernel.qemu.avd_name"));
    let emulator = serial.starts_with("emulator-") || prop("ro.kernel.qemu") == Some("1") || prop("ro.boot.qemu") == Some("1") || avd.is_some();
    let name = match (avd, prop("ro.product.manufacturer"), prop("ro.product.model")) {
        (Some(avd), _, _) => avd.replace('_', " "),
        (None, Some(maker), Some(model)) if !model.to_lowercase().starts_with(&maker.to_lowercase()) => format!("{} {model}", capitalized(maker)),
        (None, _, Some(model)) => model.to_string(),
        _ => serial.to_string(),
    };
    DeviceSummary { host: host.into(), id: serial.into(), platform: Platform::Android, name, version: prop("ro.build.version.release").unwrap_or("").into(), booted: true, physical: !emulator }
}

/// `samsung` as Android Studio shows it: `Samsung`.
fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// `emulator -list-avds`: one image name a line, among the emulator's own log lines.
pub fn parse_avds(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|line| valid_avd(line)).map(String::from).collect()
}

/// An image's Android version from its `config.ini`, such as `API 35`.
pub fn avd_version(avd_home: &Path, name: &str) -> String {
    let Ok(config) = std::fs::read_to_string(avd_home.join(format!("{name}.avd")).join("config.ini")) else { return String::new() };
    config
        .lines()
        .find_map(|line| line.strip_prefix("image.sysdir.1"))
        .and_then(|value| value.split('/').find_map(|part| part.strip_prefix("android-")))
        .map(|api| format!("API {api}"))
        .unwrap_or_default()
}

/// Where this computer's emulator keeps its images.
pub fn avd_home() -> Option<std::path::PathBuf> {
    if let Some(home) = std::env::var_os("ANDROID_AVD_HOME").filter(|home| !home.is_empty()) {
        return Some(home.into());
    }
    if let Some(user) = std::env::var_os("ANDROID_USER_HOME").filter(|home| !home.is_empty()) {
        return Some(std::path::PathBuf::from(user).join("avd"));
    }
    std::env::home_dir().map(|home| home.join(".android").join("avd"))
}

/// A simulator's UDID: 36 hex digits and dashes.
pub fn valid_udid(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// An adb serial: `emulator-5554`, a USB serial, `10.0.0.5:5555` or an mDNS name such as
/// `adb-R5CT._adb-tls-connect._tcp`. Never something adb or a shell could read as an option or expand.
pub fn valid_serial(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.starts_with('-') && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':' | b'[' | b']'))
}

/// An emulator image's name.
pub fn valid_avd(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && !name.starts_with('-') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}
