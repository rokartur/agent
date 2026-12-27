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

    #[test]
    fn booted_simulators_are_listed_with_their_system() {
        let json = r#"{"devices":{
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0":[
                {"udid":"0A1B2C3D-0000-4000-8000-000000000002","name":"iPhone 17 Pro","state":"Booted","isAvailable":true},
                {"udid":"0A1B2C3D-0000-4000-8000-000000000001","name":"iPhone 17","state":"Booted"},
                {"udid":"0A1B2C3D-0000-4000-8000-000000000003","name":"iPad","state":"Shutdown"},
                {"udid":"--bad id","name":"Hostile","state":"Booted"},
                {"name":"No id","state":"Booted"}],
            "com.apple.CoreSimulator.SimRuntime.watchOS-13-1":[
                {"udid":"0A1B2C3D-0000-4000-8000-000000000004","name":"Apple Watch","state":"Booted"}]}}"#;
        let found = simulators(json);
        assert_eq!(
            found.iter().map(|device| (device.name.as_str(), device.detail.as_str(), &device.id[35..])).collect::<Vec<_>>(),
            vec![("Apple Watch", "watchOS 13.1", "4"), ("iPhone 17", "iOS 27.0", "1"), ("iPhone 17 Pro", "iOS 27.0", "2")]
        );
        assert!(found.iter().all(|device| device.kind == DeviceKind::Simulator));
        assert_eq!(simulators("not json"), Vec::new());
        assert_eq!(simulators(r#"{"devices":[]}"#), Vec::new());
        assert_eq!(runtime_name("custom"), "custom");
    }

    #[test]
    fn android_devices_are_listed_and_the_others_explained() {
        let listing = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\nemulator-5554          device product:sdk_gphone64_arm64 model:Pixel_9 device:emu64a transport_id:1\nR58M12ABCDE            unauthorized usb:1-1 transport_id:2\n192.168.0.7:5555       offline\nPLAIN1                 device\n--help                 device\n\n";
        let (devices, notes) = android(listing);
        assert_eq!(
            devices.iter().map(|device| (device.id.as_str(), device.name.as_str(), device.detail.as_str())).collect::<Vec<_>>(),
            vec![("emulator-5554", "Pixel 9", "emulator-5554"), ("PLAIN1", "PLAIN1", "PLAIN1")]
        );
        assert_eq!(notes, vec!["Android device R58M12ABCDE is not authorized: allow USB debugging on it.".to_string(), "Android device 192.168.0.7:5555 is offline.".to_string()]);
        assert_eq!(android(""), (Vec::new(), Vec::new()));
        assert_eq!(android("error: no devices/emulators found"), (Vec::new(), Vec::new()));
    }
}
