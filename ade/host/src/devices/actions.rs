//! The Tools drawer: device settings, location, permissions, links, apps and push notifications, as T3 Code's
//! `DeviceActions.ts` maps them to `simctl` and `adb`. An action a device cannot take is missing from
//! `supports`, so the window hides it, and refused here when asked anyway.
//!
//! T3 Code reaches a few more iOS settings (VoiceOver, Reduce Motion, Liquid Glass, color filters, notification
//! permission) through a helper of its device hub that runs inside the simulator; without it they are not offered.

use std::time::Duration;

use serde_json::Value;

use super::control::{android_shell_word, ran};
use super::discover::args;
use super::exec::Exec;
use super::model::{Appearance, Decision, DeviceAction, DeviceSettings, DeviceSummary, ForegroundApp, Orientation, Permission, Platform, TextSize, Toggle, toggle_key};

const LIMIT: Duration = Duration::from_secs(20);

/// The action keys `device` takes, in `DeviceAction::key` form.
pub fn supports(device: &DeviceSummary) -> Vec<String> {
    let mut keys: Vec<String> = ["set_appearance", "set_text_size", "set_permission", "open_url", "launch_app", "terminate_app"].iter().map(|key| key.to_string()).collect();
    match device.platform {
        Platform::Ios => {
            keys.push(format!("set_toggle:{}", toggle_key(Toggle::IncreaseContrast)));
            keys.extend(["set_location", "clear_location", "send_push"].map(String::from));
        }
        Platform::Android => {
            keys.push(format!("set_toggle:{}", toggle_key(Toggle::ReduceMotion)));
            keys.push("set_orientation".into());
            if !device.physical {
                // The emulator console takes a location; a phone has no console. Turning a phone's network off
                // would also cut adb over Wi-Fi, so it is left to the phone.
                keys.extend(["set_location", "clear_location"].map(String::from));
                keys.push(format!("set_toggle:{}", toggle_key(Toggle::NetworkEnabled)));
            }
        }
    }
    keys
}

pub fn validate(action: &DeviceAction) -> Result<(), String> {
    match action {
        DeviceAction::SetLocation { latitude, longitude } => {
            if !(latitude.is_finite() && (-90.0..=90.0).contains(latitude)) || !(longitude.is_finite() && (-180.0..=180.0).contains(longitude)) {
                return Err("Latitude is -90 to 90 and longitude -180 to 180.".into());
            }
        }
        DeviceAction::SetPermission { app_id, .. } | DeviceAction::LaunchApp { app_id } | DeviceAction::TerminateApp { app_id } => valid_app_id(app_id)?,
        DeviceAction::SendPush { app_id, payload } => {
            valid_app_id(app_id)?;
            push_payload(payload)?;
        }
        DeviceAction::OpenUrl { url } => valid_url(url)?,
        _ => {}
    }
    Ok(())
}

/// A bundle id or package name: letters, digits, `.`, `_` and `-`, not starting with `-`.
pub fn valid_app_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty() && id.len() <= 255 && !id.starts_with(['-', '.']) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if ok { Ok(()) } else { Err(format!("{id:?} is not a bundle id or package name, such as com.example.app.")) }
}

/// A link with a scheme, such as `https://…` or `myapp://`, on one line.
pub fn valid_url(url: &str) -> Result<(), String> {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme).unwrap_or("");
    let ok = url.len() <= 4096
        && !scheme.is_empty()
        && scheme.as_bytes()[0].is_ascii_alphabetic()
        && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok { Ok(()) } else { Err(format!("{url:?} is not a link. Use https://… or myapp://…")) }
}

/// A push notification's JSON: an object with `aps`, or plain text as its alert.
pub fn push_payload(payload: &str) -> Result<Vec<u8>, String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return Err("Write the notification's text, or its JSON with aps.".into());
    }
    let value = if trimmed.starts_with('{') {
        let value: Value = serde_json::from_str(trimmed).map_err(|error| format!("The notification is not valid JSON: {error}."))?;
        if !value.get("aps").is_some_and(Value::is_object) {
            return Err("The notification's JSON needs an aps object, such as {\"aps\": {\"alert\": \"Hi\"}}.".into());
        }
        value
    } else {
        serde_json::json!({"aps": {"alert": trimmed}})
    };
    let bytes = serde_json::to_vec(&value).map_err(|error| error.to_string())?;
    if bytes.len() > 4096 {
        return Err("A push notification is at most 4 KB.".into());
    }
    Ok(bytes)
}

pub fn run(exec: &Exec, device: &DeviceSummary, action: &DeviceAction) -> Result<(), String> {
    validate(action)?;
    if !supports(device).contains(&action.key()) {
        return Err(format!("{} cannot do this on {}.", device.name, device.platform.name()));
    }
    match device.platform {
        Platform::Ios => ios(exec, &device.id, action),
        Platform::Android => android(exec, &device.id, action),
    }
}

fn simctl(exec: &Exec, words: &[&str], stdin: Option<&[u8]>, what: &str) -> Result<String, String> {
    let mut command = vec!["simctl".to_string()];
    command.extend(words.iter().map(|word| word.to_string()));
    ran(exec.run("xcrun", &command, stdin, LIMIT), what).map(|out| out.text())
}

fn ios_text_size(size: TextSize) -> &'static str {
    match size {
        TextSize::Small => "small",
        TextSize::Default => "large",
        TextSize::Large => "extra-extra-large",
        TextSize::ExtraLarge => "accessibility-large",
    }
}

fn ios_text_size_from(category: &str) -> TextSize {
    match category {
        "small" | "extra-small" | "medium" => TextSize::Small,
        "large" => TextSize::Default,
        "extra-extra-large" | "extra-large" | "extra-extra-extra-large" => TextSize::Large,
        category if category.starts_with("accessibility") => TextSize::ExtraLarge,
        _ => TextSize::Default,
    }
}

fn ios_service(permission: Permission) -> Option<&'static str> {
    Some(match permission {
        Permission::Camera => "camera",
        Permission::Microphone => "microphone",
        Permission::Photos => "photos",
        Permission::Contacts => "contacts",
        Permission::Calendar => "calendar",
        Permission::Reminders => "reminders",
        Permission::Location => "location",
        Permission::Motion => "motion",
        Permission::MediaLibrary => "media-library",
        Permission::Faceid => "faceid",
        Permission::Notifications => return None,
    })
}

fn ios(exec: &Exec, udid: &str, action: &DeviceAction) -> Result<(), String> {
    match action {
        DeviceAction::SetAppearance { value } => simctl(exec, &["ui", udid, "appearance", if *value == Appearance::Dark { "dark" } else { "light" }], None, "Appearance"),
        DeviceAction::SetTextSize { value } => simctl(exec, &["ui", udid, "content_size", ios_text_size(*value)], None, "Text size"),
        DeviceAction::SetToggle { setting: Toggle::IncreaseContrast, value } => {
            simctl(exec, &["ui", udid, "increase_contrast", if *value { "enabled" } else { "disabled" }], None, "Increase Contrast")
        }
        DeviceAction::SetLocation { latitude, longitude } => simctl(exec, &["location", udid, "set", &format!("{latitude},{longitude}")], None, "Location"),
        DeviceAction::ClearLocation => simctl(exec, &["location", udid, "clear"], None, "Location"),
        DeviceAction::SetPermission { app_id, permission, decision } => {
            let service = ios_service(*permission).ok_or("iOS Simulators take notification permission from the app's own prompt.")?;
            let verb = match decision {
                Decision::Grant => "grant",
                Decision::Revoke => "revoke",
                Decision::Reset => "reset",
            };
            simctl(exec, &["privacy", udid, verb, service, app_id], None, "Permission")
        }
        DeviceAction::OpenUrl { url } => simctl(exec, &["openurl", udid, url], None, "Opening the link"),
        DeviceAction::LaunchApp { app_id } => simctl(exec, &["launch", udid, app_id], None, "Launching"),
        DeviceAction::TerminateApp { app_id } => simctl(exec, &["terminate", udid, app_id], None, "Terminating"),
        DeviceAction::SendPush { app_id, payload } => simctl(exec, &["push", udid, app_id, "-"], Some(&push_payload(payload)?), "The push notification"),
        _ => Err("iOS Simulators cannot do this.".into()),
    }
    .map(|_| ())
}

const ANDROID_PERMISSIONS: &[(Permission, &[&str])] = &[
    (Permission::Camera, &["android.permission.CAMERA"]),
    (Permission::Microphone, &["android.permission.RECORD_AUDIO"]),
    (Permission::Photos, &["android.permission.READ_MEDIA_IMAGES", "android.permission.READ_EXTERNAL_STORAGE"]),
    (Permission::Contacts, &["android.permission.READ_CONTACTS", "android.permission.WRITE_CONTACTS"]),
    (Permission::Calendar, &["android.permission.READ_CALENDAR", "android.permission.WRITE_CALENDAR"]),
    (Permission::Location, &["android.permission.ACCESS_FINE_LOCATION", "android.permission.ACCESS_COARSE_LOCATION"]),
    (Permission::Notifications, &["android.permission.POST_NOTIFICATIONS"]),
    (Permission::Motion, &["android.permission.ACTIVITY_RECOGNITION"]),
];

/// Android numbers rotations from the display's natural orientation; a landscape-native tablet sits a quarter turn
/// further along.
fn android_rotation(orientation: Orientation, landscape_native: bool) -> (&'static str, &'static str) {
    let orientation = if landscape_native {
        match orientation {
            Orientation::Portrait => Orientation::LandscapeRight,
            Orientation::LandscapeLeft => Orientation::Portrait,
            Orientation::PortraitUpsideDown => Orientation::LandscapeLeft,
            Orientation::LandscapeRight => Orientation::PortraitUpsideDown,
        }
    } else {
        orientation
    };
    // The rotation number, and the emulator accelerometer's gravity for it.
    match orientation {
        Orientation::Portrait => ("0", "0:9.81:0"),
        Orientation::LandscapeLeft => ("1", "9.81:0:0"),
        Orientation::PortraitUpsideDown => ("2", "0:-9.81:0"),
        Orientation::LandscapeRight => ("3", "-9.81:0:0"),
    }
}

/// `wm size` prints the natural size; an `Override size:` line follows it when set, and wins.
pub fn landscape_native(wm_size: &str) -> bool {
    wm_size
        .lines()
        .filter_map(|line| line.split_once("size: ").map(|(_, size)| size.trim()))
        .filter_map(|size| size.split_once('x').and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))))
        .next_back()
        .is_some_and(|(width, height)| width > height)
}

fn android(exec: &Exec, serial: &str, action: &DeviceAction) -> Result<(), String> {
    let shell = |words: &[&str], what: &str| {
        let mut command = args(&["-s", serial, "shell"]);
        command.extend(words.iter().map(|word| android_shell_word(word)));
        ran(exec.run("adb", &command, None, LIMIT), what).map(|out| out.text())
    };
    let emu = |words: &[&str], what: &str| {
        let mut command = args(&["-s", serial, "emu"]);
        command.extend(words.iter().map(|word| word.to_string()));
        ran(exec.run("adb", &command, None, LIMIT), what).map(|_| ())
    };
    match action {
        DeviceAction::SetAppearance { value } => shell(&["cmd", "uimode", "night", if *value == Appearance::Dark { "yes" } else { "no" }], "Appearance").map(|_| ()),
        DeviceAction::SetTextSize { value } => {
            let scale = match value {
                TextSize::Small => "0.85",
                TextSize::Default => "1.0",
                TextSize::Large => "1.15",
                TextSize::ExtraLarge => "1.3",
            };
            shell(&["settings", "put", "system", "font_scale", scale], "Text size").map(|_| ())
        }
        DeviceAction::SetToggle { setting: Toggle::ReduceMotion, value } => {
            for key in ["animator_duration_scale", "transition_animation_scale", "window_animation_scale"] {
                shell(&["settings", "put", "global", key, if *value { "0" } else { "1" }], "Reduce Motion")?;
            }
            Ok(())
        }
        DeviceAction::SetToggle { setting: Toggle::NetworkEnabled, value } => {
            let state = if *value { "enable" } else { "disable" };
            shell(&["svc", "wifi", state], "Network")?;
            shell(&["svc", "data", state], "Network").map(|_| ())
        }
        DeviceAction::SetOrientation { value } => {
            let wm = shell(&["wm", "size"], "Orientation").unwrap_or_default();
            let (rotation, gravity) = android_rotation(*value, landscape_native(&wm));
            if serial.starts_with("emulator-") {
                // Locking the rotation turns only the window content on recent images; tilting the emulator's
                // accelerometer turns the display the screen is read from.
                shell(&["settings", "put", "system", "accelerometer_rotation", "1"], "Orientation")?;
                shell(&["cmd", "window", "user-rotation", "free"], "Orientation")?;
                emu(&["sensor", "set", "acceleration", gravity], "Orientation")
            } else {
                shell(&["cmd", "window", "user-rotation", "lock", rotation], "Orientation").map(|_| ())
            }
        }
        DeviceAction::SetLocation { latitude, longitude } => emu(&["geo", "fix", &longitude.to_string(), &latitude.to_string()], "Location"),
        // The emulator cannot clear a location: it keeps the last fix.
        DeviceAction::ClearLocation => Ok(()),
        DeviceAction::SetPermission { app_id, permission, decision } => {
            let names = ANDROID_PERMISSIONS.iter().find(|(known, _)| known == permission).map(|(_, names)| *names).ok_or("Android has no such permission to set here.")?;
            let verb = if *decision == Decision::Grant { "grant" } else { "revoke" };
            // `pm` refuses a permission the app does not declare; Photos names the old and the new one.
            let results: Vec<Result<String, String>> = names.iter().map(|name| shell(&["pm", verb, app_id, name], "Permission")).collect();
            match results.iter().find(|result| result.is_ok()) {
                Some(_) => Ok(()),
                None => results.into_iter().next().unwrap_or(Ok(String::new())).map(|_| ()),
            }
        }
        DeviceAction::OpenUrl { url } => shell(&["am", "start", "-a", "android.intent.action.VIEW", "-d", url], "Opening the link").map(|_| ()),
        DeviceAction::LaunchApp { app_id } => shell(&["monkey", "-p", app_id, "-c", "android.intent.category.LAUNCHER", "1"], "Launching").map(|_| ()),
        DeviceAction::TerminateApp { app_id } => shell(&["am", "force-stop", app_id], "Terminating").map(|_| ()),
        _ => Err("Android devices cannot do this.".into()),
    }
}

/// The settings a device reports, and its app in front when it says.
pub fn read(exec: &Exec, device: &DeviceSummary) -> (DeviceSettings, Option<ForegroundApp>) {
    match device.platform {
        Platform::Ios => {
            let ui = |option: &str| simctl(exec, &["ui", &device.id, option], None, option).ok().map(|out| out.trim().to_lowercase());
            let settings = DeviceSettings {
                appearance: match ui("appearance").as_deref() {
                    Some("dark") => Some(Appearance::Dark),
                    Some("light") => Some(Appearance::Light),
                    _ => None,
                },
                text_size: ui("content_size").filter(|size| !size.is_empty() && !size.contains(' ')).map(|size| ios_text_size_from(&size)),
                increase_contrast: ui("increase_contrast").and_then(|value| match value.as_str() {
                    "enabled" => Some(true),
                    "disabled" => Some(false),
                    _ => None,
                }),
                ..DeviceSettings::default()
            };
            (settings, None)
        }
        Platform::Android => {
            let shell = |words: &[&str]| {
                let mut command = args(&["-s", &device.id, "shell"]);
                command.extend(words.iter().map(|word| word.to_string()));
                exec.run("adb", &command, None, LIMIT).ok().filter(|out| out.ok()).map(|out| out.text().trim().to_string())
            };
            let night = shell(&["cmd", "uimode", "night"]);
            let scale = shell(&["settings", "get", "system", "font_scale"]).and_then(|value| value.parse::<f64>().ok());
            let animator = shell(&["settings", "get", "global", "animator_duration_scale"]).filter(|value| value != "null");
            let wifi = shell(&["settings", "get", "global", "wifi_on"]);
            let focus = shell(&["dumpsys", "window"]);
            let settings = DeviceSettings {
                appearance: night.as_deref().and_then(|night| {
                    if night.contains("yes") {
                        Some(Appearance::Dark)
                    } else if night.contains("no") {
                        Some(Appearance::Light)
                    } else {
                        None
                    }
                }),
                text_size: scale.map(|scale| {
                    if scale <= 0.9 {
                        TextSize::Small
                    } else if scale >= 1.25 {
                        TextSize::ExtraLarge
                    } else if scale >= 1.1 {
                        TextSize::Large
                    } else {
                        TextSize::Default
                    }
                }),
                reduce_motion: animator.and_then(|value| value.parse::<f64>().ok()).map(|value| value == 0.0),
                network_enabled: wifi.as_deref().and_then(|wifi| match wifi {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                }),
                ..DeviceSettings::default()
            };
            (settings, focus.as_deref().and_then(focused_package).map(|id| ForegroundApp { id }))
        }
    }
}

/// The package of `mCurrentFocus` or `mFocusedApp` in `dumpsys window`.
pub fn focused_package(dump: &str) -> Option<String> {
    for line in dump.lines() {
        let Some(rest) = line.split("mCurrentFocus=").nth(1).or_else(|| line.split("mFocusedApp=").nth(1)) else { continue };
        // `Window{1a2b u0 com.example/com.example.Main}` or `ActivityRecord{… u0 com.example/.Main t12}`.
        let package = rest.split_whitespace().find_map(|word| word.split_once('/').map(|(package, _)| package.to_string()));
        if let Some(package) = package.filter(|package| valid_app_id(package).is_ok()) {
            return Some(package);
        }
    }
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::devices::exec::tests::fake_tools;

    fn device(platform: Platform, physical: bool) -> DeviceSummary {
        let id = match (platform, physical) {
            (Platform::Ios, _) => "6F1E2B5C-0A6B-4E2D-9C8B-1D2E3F4A5B6C",
            (Platform::Android, false) => "emulator-5554",
            (Platform::Android, true) => "R5CT1234",
        };
        DeviceSummary { host: "local".into(), id: id.into(), platform, name: "Device".into(), version: String::new(), booted: true, physical }
    }

    fn logged(tool: &str, reply: &str) -> (tempfile::TempDir, Exec, std::path::PathBuf) {
        let log = tempfile::NamedTempFile::new().unwrap().into_temp_path().keep().unwrap();
        let body = format!("echo \"{tool} $*\" >> '{log}'\nif [ \"$2\" = push ]; then /bin/cat >> '{log}'; echo >> '{log}'; fi\n{reply}", log = log.display());
        let (dir, local) = fake_tools(&[(tool, &body)]);
        (dir, Exec::Local(local), log)
    }

    #[test]
    fn ios_actions_run_simctl_with_typed_arguments() {
        let (_dir, exec, log) = logged("xcrun", "");
        let sim = device(Platform::Ios, false);
        run(&exec, &sim, &DeviceAction::SetAppearance { value: Appearance::Dark }).unwrap();
        run(&exec, &sim, &DeviceAction::SetTextSize { value: TextSize::ExtraLarge }).unwrap();
        run(&exec, &sim, &DeviceAction::SetPermission { app_id: "com.example.app".into(), permission: Permission::Camera, decision: Decision::Grant }).unwrap();
        run(&exec, &sim, &DeviceAction::SendPush { app_id: "com.example.app".into(), payload: "Hello".into() }).unwrap();
        let udid = &sim.id;
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            format!(
                "xcrun simctl ui {udid} appearance dark\nxcrun simctl ui {udid} content_size accessibility-large\nxcrun simctl privacy {udid} grant camera com.example.app\nxcrun simctl push {udid} com.example.app -\n{{\"aps\":{{\"alert\":\"Hello\"}}}}\n"
            )
        );
    }

    #[test]
    fn android_actions_quote_every_word_for_the_devices_shell() {
        let (_dir, exec, log) = logged("adb", "");
        let emulator = device(Platform::Android, false);
        run(&exec, &emulator, &DeviceAction::OpenUrl { url: "myapp://x?a=1&b='2'".into() }).unwrap();
        run(&exec, &emulator, &DeviceAction::SetLocation { latitude: 52.2297, longitude: 21.0122 }).unwrap();
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "adb -s emulator-5554 shell am start -a android.intent.action.VIEW -d 'myapp://x?a=1&b='\\''2'\\'''\nadb -s emulator-5554 emu geo fix 21.0122 52.2297\n"
        );
    }

    #[test]
    fn what_a_platform_lacks_is_hidden_and_refused() {
        let (_dir, exec, log) = logged("adb", "");
        let phone = device(Platform::Android, true);
        let keys = supports(&phone);
        assert!(!keys.contains(&"set_location".to_string()) && !keys.contains(&"set_toggle:network_enabled".to_string()) && !keys.contains(&"send_push".to_string()));
        assert!(run(&exec, &phone, &DeviceAction::SetToggle { setting: Toggle::NetworkEnabled, value: false }).is_err());
        assert!(run(&exec, &phone, &DeviceAction::SendPush { app_id: "com.x".into(), payload: "x".into() }).is_err());
        assert!(!supports(&device(Platform::Ios, false)).contains(&"set_orientation".to_string()));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "", "nothing ran");
    }

    #[test]
    fn bad_input_runs_nothing() {
        let (_dir, exec, log) = logged("xcrun", "");
        let sim = device(Platform::Ios, false);
        for action in [
            DeviceAction::LaunchApp { app_id: "-x".into() },
            DeviceAction::LaunchApp { app_id: "a b".into() },
            DeviceAction::OpenUrl { url: "no scheme".into() },
            DeviceAction::SetLocation { latitude: 91.0, longitude: 0.0 },
            DeviceAction::SendPush { app_id: "com.x".into(), payload: "{\"alert\": 1}".into() },
        ] {
            assert!(run(&exec, &sim, &action).is_err(), "{action:?}");
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "");
    }

    #[test]
    fn a_rotation_follows_the_displays_natural_orientation() {
        assert!(!landscape_native("Physical size: 1080x2400\n"));
        assert!(landscape_native("Physical size: 2560x1600\n"));
        assert!(!landscape_native("Physical size: 2560x1600\nOverride size: 1600x2560\n"));
        assert_eq!(android_rotation(Orientation::LandscapeLeft, false).0, "1");
        assert_eq!(android_rotation(Orientation::Portrait, true).0, "3");
    }

    #[test]
    fn settings_and_the_app_in_front_are_read_back() {
        let reply = "case \"$*\" in\n*uimode*) echo 'Night mode: yes';;\n*font_scale*) echo 1.15;;\n*animator_duration_scale*) echo 0;;\n*wifi_on*) echo 1;;\n*dumpsys*) echo '  mCurrentFocus=Window{1a2b u0 com.example.shop/com.example.shop.Main}';;\nesac";
        let (_dir, exec, _log) = logged("adb", reply);
        let (settings, app) = read(&exec, &device(Platform::Android, false));
        assert_eq!(settings.appearance, Some(Appearance::Dark));
        assert_eq!(settings.text_size, Some(TextSize::Large));
        assert_eq!(settings.reduce_motion, Some(true));
        assert_eq!(settings.network_enabled, Some(true));
        assert_eq!(app, Some(ForegroundApp { id: "com.example.shop".into() }));
        assert_eq!(focused_package("mFocusedApp=ActivityRecord{9f u0 com.android.launcher3/.Launcher t1}"), Some("com.android.launcher3".into()));
    }
}
