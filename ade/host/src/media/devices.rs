//! The devices a capture can come from, read from what `xcrun simctl` and `adb` print.

use super::{DeviceKind, DeviceSource};

/// An id as the tools print it: a simulator's UDID, an Android serial. Anything else is not passed to a tool, so an
/// id can never be read as one of its options.
pub(super) fn plain_id(id: &str) -> bool {
    id.len() <= 128 && id.starts_with(|first: char| first.is_ascii_alphanumeric()) && id.chars().all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch))
}

/// The booted simulators in the JSON of `xcrun simctl list devices booted --json`.
pub(super) fn simulators(json: &str) -> Vec<DeviceSource> {
    let listed: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let Some(runtimes) = listed["devices"].as_object() else { return Vec::new() };
    let mut found = Vec::new();
    for (runtime, devices) in runtimes {
        for device in devices.as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (device["udid"].as_str(), device["name"].as_str()) else { continue };
            if device["state"].as_str() == Some("Booted") && plain_id(id) {
                found.push(DeviceSource { id: id.to_string(), kind: DeviceKind::Simulator, name: name.to_string(), detail: runtime_name(runtime) });
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    found
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-18-2` as `iOS 18.2`.
fn runtime_name(runtime: &str) -> String {
    let short = runtime.rsplit('.').next().unwrap_or(runtime);
    match short.split_once('-') {
        Some((system, version)) => format!("{system} {}", version.replace('-', ".")),
        None => short.to_string(),
    }
}

/// The devices in the output of `adb devices -l` that are ready for a capture, and a note for each that is not.
pub(super) fn android(listing: &str) -> (Vec<DeviceSource>, Vec<String>) {
    let (mut devices, mut notes) = (Vec::new(), Vec::new());
    // adb may first say that it starts its daemon; the devices follow the heading.
    for line in listing.lines().skip_while(|line| !line.starts_with("List of devices")).skip(1) {
        let mut words = line.split_whitespace();
        let (Some(serial), Some(state)) = (words.next(), words.next()) else { continue };
        if !plain_id(serial) {
            continue;
        }
        match state {
            "device" => {
                let model = words.find_map(|word| word.strip_prefix("model:")).map(|model| model.replace('_', " "));
                devices.push(DeviceSource { id: serial.to_string(), kind: DeviceKind::Android, name: model.unwrap_or_else(|| serial.to_string()), detail: serial.to_string() });
            }
            "unauthorized" => notes.push(format!("Android device {serial} is not authorized: allow USB debugging on it.")),
            other => notes.push(format!("Android device {serial} is {other}.")),
        }
    }
    (devices, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_ids_reach_a_tool() {
        for id in ["0A1B2C3D-0000-4000-8000-000000000001", "emulator-5554", "192.168.0.7:5555", "R58M12ABCDE"] {
            assert!(plain_id(id), "{id}");
        }
        for id in ["", "-s", "--help", "a b", "a;rm", "$(x)", "a/b", "é"] {
            assert!(!plain_id(id), "{id}");
        }
        assert!(!plain_id(&"a".repeat(129)));
    }
}
