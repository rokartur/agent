//! Drives one device: starting and stopping it, its screen, and touches, keys and buttons. Every command is typed:
//! the window sends a gesture, and this module turns it into a fixed program call with checked numbers and ids.
//!
//! Android takes input through `adb shell input`. iOS Simulators have no input command of their own: taps and typing
//! go through AXe (`axe`) or Facebook's idb (`idb`) when the host has one, and the screen is view only without.

use std::path::Path;
use std::time::{Duration, Instant};

use super::discover::{self, args};
use super::exec::{Exec, Output};
use super::model::{DeviceButton, DeviceInput, DeviceKey, DeviceSummary, InputSupport, Platform};

const BOOT_LIMIT: Duration = Duration::from_secs(300);
const COMMAND_LIMIT: Duration = Duration::from_secs(20);
const SCREEN_LIMIT: Duration = Duration::from_secs(15);
/// Text a single input sends at most.
pub const MAX_TEXT: usize = 2000;

pub fn ran(output: Result<Output, String>, what: &str) -> Result<Output, String> {
    let output = output?;
    if output.ok() { Ok(output) } else { Err(format!("{what} failed: {}.", output.reason())) }
}

/// Starts a simulator or an emulator image and waits until it is ready; the id it runs under, which for an image is
/// its emulator's serial.
pub fn boot(exec: &Exec, device: &DeviceSummary, log_dir: &Path) -> Result<String, String> {
    match (device.platform, device.booted, device.physical) {
        (_, true, _) | (_, _, true) => Ok(device.id.clone()),
        (Platform::Ios, false, false) => {
            // `bootstatus -b` boots it and returns once SpringBoard is up.
            let out = exec.run("xcrun", &args(&["simctl", "bootstatus", &device.id, "-b"]), None, BOOT_LIMIT)?;
            if out.ok() { Ok(device.id.clone()) } else { Err(boot_error(device, &out)) }
        }
        (Platform::Android, false, false) => boot_avd(exec, device, log_dir),
    }
}

fn boot_avd(exec: &Exec, device: &DeviceSummary, log_dir: &Path) -> Result<String, String> {
    if !discover::valid_avd(&device.id) {
        return Err(format!("{} is not an emulator image name.", device.id));
    }
    let before = emulator_serials(exec);
    let log = log_dir.join(format!("emulator-{}.log", device.id));
    exec.spawn_detached("emulator", &args(&["-avd", &device.id, "-no-boot-anim"]), &log)?;
    let deadline = Instant::now() + BOOT_LIMIT;
    let mut serial = None;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1000));
        if serial.is_none() {
            for candidate in emulator_serials(exec).into_iter().filter(|candidate| !before.contains(candidate)) {
                if avd_name(exec, &candidate).as_deref() == Some(device.id.as_str()) {
                    serial = Some(candidate);
                }
            }
            continue;
        }
        let serial = serial.as_deref().unwrap_or_default();
        let booted = exec.run("adb", &args(&["-s", serial, "shell", "getprop", "sys.boot_completed"]), None, COMMAND_LIMIT);
        if booted.is_ok_and(|out| out.ok() && out.text().trim() == "1") {
            return Ok(serial.to_string());
        }
    }
    let tail = std::fs::read_to_string(&log).unwrap_or_default();
    let tail: Vec<&str> = tail.lines().rev().take(12).collect();
    let diagnostics = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
    let reason = if diagnostics.contains("No space left") || diagnostics.to_lowercase().contains("not enough space") {
        "There is not enough free disk space on its device host."
    } else if serial.is_none() {
        "The simulator or emulator could not start."
    } else {
        "The device did not become ready in time."
    };
    Err(if diagnostics.trim().is_empty() {
        format!("Device {} failed to boot: {reason} The device host sent no details. Try again or open another device; if it keeps failing, check the device on that host.", device.name)
    } else {
        format!("Device {} failed to boot: {reason}\n\n{diagnostics}", device.name)
    })
}

fn boot_error(device: &DeviceSummary, out: &Output) -> String {
    let reason = if out.timed_out {
        "The device did not become ready in time."
    } else if out.stderr.contains("No space left") || out.stderr.to_lowercase().contains("disk space") {
        "There is not enough free disk space on its device host."
    } else {
        "The simulator or emulator could not start."
    };
    let details: String = out.stderr.trim().chars().take(2000).collect();
    if details.is_empty() {
        format!("Device {} failed to boot: {reason} The device host sent no details. Try again or open another device; if it keeps failing, check the device on that host.", device.name)
    } else {
        format!("Device {} failed to boot: {reason}\n\n{details}", device.name)
    }
}

fn emulator_serials(exec: &Exec) -> Vec<String> {
    exec.run("adb", &args(&["devices"]), None, COMMAND_LIMIT)
        .map(|out| discover::parse_adb_devices(&out.text()).0)
        .unwrap_or_default()
        .into_iter()
        .filter(|serial| serial.starts_with("emulator-"))
        .collect()
}

fn avd_name(exec: &Exec, serial: &str) -> Option<String> {
    let out = exec.run("adb", &args(&["-s", serial, "emu", "avd", "name"]), None, COMMAND_LIMIT).ok()?;
    out.text().lines().next().map(|line| line.trim().to_string()).filter(|name| discover::valid_avd(name))
}

/// Turns a simulator or emulator off. A phone is never powered off from here.
pub fn shutdown(exec: &Exec, device: &DeviceSummary) -> Result<(), String> {
    if device.physical {
        return Err(format!("{} is a phone or tablet; it is not powered off from here.", device.name));
    }
    if !device.booted {
        return Ok(());
    }
    match device.platform {
        Platform::Ios => ran(exec.run("xcrun", &args(&["simctl", "shutdown", &device.id]), None, Duration::from_secs(60)), "Powering off").map(|_| ()),
        Platform::Android => ran(exec.run("adb", &args(&["-s", &device.id, "emu", "kill"]), None, COMMAND_LIMIT), "Powering off").map(|_| ()),
    }
}

/// The screen as an image: JPEG from a simulator, which is smaller, PNG from Android, or PNG when `png` asks.
pub fn screen(exec: &Exec, device: &DeviceSummary, png: bool) -> Result<Vec<u8>, String> {
    let out = match device.platform {
        Platform::Ios => exec.run("xcrun", &args(&["simctl", "io", &device.id, "screenshot", if png { "--type=png" } else { "--type=jpeg" }, "-"]), None, SCREEN_LIMIT)?,
        Platform::Android => exec.run("adb", &args(&["-s", &device.id, "exec-out", "screencap", "-p"]), None, SCREEN_LIMIT)?,
    };
    if !out.ok() {
        return Err(format!("The screen could not be read: {}.", out.reason()));
    }
    if super::frame::size(&out.stdout).is_none() {
        return Err("The screen could not be read: the device tool wrote no image.".into());
    }
    Ok(out.stdout)
}

/// What `device` takes from here.
pub fn input_support(device: &DeviceSummary, ios_input: Option<&str>) -> InputSupport {
    match device.platform {
        Platform::Android => InputSupport {
            touch: true,
            text: true,
            buttons: vec![DeviceButton::Home, DeviceButton::Back, DeviceButton::Recents, DeviceButton::Lock, DeviceButton::VolumeUp, DeviceButton::VolumeDown],
            rotate: true,
            power_off: !device.physical,
            reason: None,
        },
        Platform::Ios => match ios_input {
            Some(_) => InputSupport { touch: true, text: true, buttons: vec![DeviceButton::Home, DeviceButton::Lock], rotate: false, power_off: true, reason: None },
            None => InputSupport {
                touch: false,
                text: false,
                buttons: vec![],
                rotate: false,
                power_off: true,
                reason: Some("Taps and typing on iOS Simulators need AXe (brew install cameroncooke/axe/axe) or idb on the device host. Until then the screen is view only.".into()),
            },
        },
    }
}

/// A point of the screen as a fraction: finite and inside it.
fn fraction(value: f64) -> Result<f64, String> {
    if value.is_finite() && (0.0..=1.0).contains(&value) { Ok(value) } else { Err("A point must lie on the device's screen.".into()) }
}

pub fn validate(input: &DeviceInput) -> Result<(), String> {
    match input {
        DeviceInput::Tap { x, y } => fraction(*x).and(fraction(*y)).map(|_| ()),
        DeviceInput::Press { x, y, ms } => {
            fraction(*x)?;
            fraction(*y)?;
            if *ms > 10_000 { Err("A press lasts at most 10 seconds.".into()) } else { Ok(()) }
        }
        DeviceInput::Swipe { from_x, from_y, to_x, to_y, ms } => {
            for value in [from_x, from_y, to_x, to_y] {
                fraction(*value)?;
            }
            if *ms > 10_000 { Err("A swipe lasts at most 10 seconds.".into()) } else { Ok(()) }
        }
        DeviceInput::Text { text } => {
            if text.is_empty() || text.chars().count() > MAX_TEXT {
                return Err(format!("Type 1 to {MAX_TEXT} characters at a time."));
            }
            if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                return Err("Text to type cannot hold control characters.".into());
            }
            Ok(())
        }
        DeviceInput::Key { .. } | DeviceInput::Button { .. } => Ok(()),
    }
}

/// Sends `input` to `device`, whose screen is `size` pixels, through `ios_input` on iOS. `points` is an iOS
/// Simulator's screen in points, which its input tools take.
pub fn send(exec: &Exec, device: &DeviceSummary, input: &DeviceInput, size: (u32, u32), ios_input: Option<&str>, points: Option<(f64, f64)>) -> Result<(), String> {
    validate(input)?;
    match device.platform {
        Platform::Android => android(exec, &device.id, input, size),
        Platform::Ios => {
            let tool = ios_input.ok_or_else(|| input_support(device, None).reason.unwrap_or_default())?;
            let points = points.unwrap_or_else(|| ios_points_guess(&device.name, size));
            ios(exec, tool, &device.id, input, points)
        }
    }
}

fn android(exec: &Exec, serial: &str, input: &DeviceInput, (width, height): (u32, u32)) -> Result<(), String> {
    let px = |x: f64| ((x * width as f64).round() as u32).min(width.saturating_sub(1)).to_string();
    let py = |y: f64| ((y * height as f64).round() as u32).min(height.saturating_sub(1)).to_string();
    let words: Vec<String> = match input {
        DeviceInput::Tap { x, y } => vec!["tap".into(), px(*x), py(*y)],
        DeviceInput::Press { x, y, ms } => vec!["swipe".into(), px(*x), py(*y), px(*x), py(*y), (*ms).max(500).to_string()],
        DeviceInput::Swipe { from_x, from_y, to_x, to_y, ms } => vec!["swipe".into(), px(*from_x), py(*from_y), px(*to_x), py(*to_y), (*ms).max(50).to_string()],
        DeviceInput::Text { text } => return android_text(exec, serial, text),
        DeviceInput::Key { key } => vec!["keyevent".into(), android_key(*key).to_string()],
        DeviceInput::Button { button } => vec!["keyevent".into(), android_button(*button).to_string()],
    };
    let mut command = args(&["-s", serial, "shell", "input"]);
    command.extend(words);
    ran(exec.run("adb", &command, None, COMMAND_LIMIT), "The touch").map(|_| ())
}

/// `input text` takes one word of printable ASCII, with `%s` for a space, which the device's shell reads again; a
/// line break is the Enter key.
fn android_text(exec: &Exec, serial: &str, text: &str) -> Result<(), String> {
    if !text.chars().all(|c| c.is_ascii() && (!c.is_ascii_control() || c == '\n' || c == '\t')) {
        return Err("Android's input takes ASCII text only. Paste other text with the device's own keyboard or clipboard.".into());
    }
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            ran(exec.run("adb", &args(&["-s", serial, "shell", "input", "keyevent", "66"]), None, COMMAND_LIMIT), "Typing")?;
        }
        for (part, chunk) in line.split('\t').enumerate() {
            if part > 0 {
                ran(exec.run("adb", &args(&["-s", serial, "shell", "input", "keyevent", "61"]), None, COMMAND_LIMIT), "Typing")?;
            }
            if chunk.is_empty() {
                continue;
            }
            let word = android_shell_word(&chunk.replace(' ', "%s"));
            ran(exec.run("adb", &args(&["-s", serial, "shell", "input", "text", &word]), None, COMMAND_LIMIT), "Typing")?;
        }
    }
    Ok(())
}

/// `adb shell` joins its arguments and the device's shell parses them again: one quoted word for it.
pub fn android_shell_word(value: &str) -> String {
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&byte)) { value.to_string() } else { format!("'{}'", value.replace('\'', "'\\''")) }
}

fn android_key(key: DeviceKey) -> u32 {
    match key {
        DeviceKey::Enter => 66,
        DeviceKey::Backspace => 67,
        DeviceKey::Delete => 112,
        DeviceKey::Tab => 61,
        DeviceKey::Escape => 111,
        DeviceKey::Space => 62,
        DeviceKey::Up => 19,
        DeviceKey::Down => 20,
        DeviceKey::Left => 21,
        DeviceKey::Right => 22,
    }
}

fn android_button(button: DeviceButton) -> u32 {
    match button {
        DeviceButton::Home => 3,
        DeviceButton::Back => 4,
        DeviceButton::Recents => 187,
        DeviceButton::Lock => 26,
        DeviceButton::VolumeUp => 24,
        DeviceButton::VolumeDown => 25,
    }
}

/// A simulator's screen in points from its pixels: iPhones draw 3 pixels a point, iPads and the oldest iPhones 2.
pub fn ios_points_guess(name: &str, (width, height): (u32, u32)) -> (f64, f64) {
    let two = name.contains("iPad") || ["iPhone SE", "iPhone 8", "iPhone 11", "iPhone XR"].iter().any(|model| name.starts_with(model) && !name.contains("Pro"));
    let scale = if two { 2.0 } else { 3.0 };
    (width as f64 / scale, height as f64 / scale)
}

/// The simulator's screen in points as its input tool measures it.
pub fn ios_points(exec: &Exec, tool: &str, udid: &str) -> Option<(f64, f64)> {
    let out = match tool {
        "axe" => exec.run("axe", &args(&["describe-ui", "--udid", udid]), None, COMMAND_LIMIT).ok()?,
        _ => exec.run("idb", &args(&["describe", "--udid", udid, "--json"]), None, COMMAND_LIMIT).ok()?,
    };
    if !out.ok() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let (width, height) = match tool {
        "axe" => {
            let root = if value.is_array() { &value[0] } else { &value };
            (root["frame"]["width"].as_f64()?, root["frame"]["height"].as_f64()?)
        }
        _ => (value["screen_dimensions"]["width_points"].as_f64()?, value["screen_dimensions"]["height_points"].as_f64()?),
    };
    (width > 0.0 && height > 0.0).then_some((width, height))
}

fn ios(exec: &Exec, tool: &str, udid: &str, input: &DeviceInput, (width, height): (f64, f64)) -> Result<(), String> {
    let pt = |value: f64, size: f64| format!("{:.0}", (value * size).clamp(0.0, size));
    let (x, y) = (|v: f64| pt(v, width), |v: f64| pt(v, height));
    let seconds = |ms: u32| format!("{:.2}", ms as f64 / 1000.0);
    let run = |words: Vec<String>, stdin: Option<&[u8]>| ran(exec.run(tool, &words, stdin, COMMAND_LIMIT), "The touch").map(|_| ());
    let udid_args = |mut words: Vec<String>| {
        words.extend(["--udid".into(), udid.to_string()]);
        words
    };
    match (tool, input) {
        ("axe", DeviceInput::Tap { x: tx, y: ty }) => run(udid_args(vec!["tap".into(), "-x".into(), x(*tx), "-y".into(), y(*ty)]), None),
        ("axe", DeviceInput::Press { x: tx, y: ty, ms }) => {
            run(udid_args(vec!["touch".into(), "-x".into(), x(*tx), "-y".into(), y(*ty), "--down".into()]), None)?;
            std::thread::sleep(Duration::from_millis((*ms).clamp(300, 10_000) as u64));
            run(udid_args(vec!["touch".into(), "-x".into(), x(*tx), "-y".into(), y(*ty), "--up".into()]), None)
        }
        ("axe", DeviceInput::Swipe { from_x, from_y, to_x, to_y, ms }) => run(
            udid_args(vec![
                "swipe".into(),
                "--start-x".into(),
                x(*from_x),
                "--start-y".into(),
                y(*from_y),
                "--end-x".into(),
                x(*to_x),
                "--end-y".into(),
                y(*to_y),
                "--duration".into(),
                seconds((*ms).max(50)),
            ]),
            None,
        ),
        ("axe", DeviceInput::Text { text }) => run(udid_args(vec!["type".into(), "--stdin".into()]), Some(text.as_bytes())),
        ("axe", DeviceInput::Key { key }) => run(udid_args(vec!["key".into(), ios_key(*key).to_string()]), None),
        ("axe", DeviceInput::Button { button }) => match button {
            DeviceButton::Home => run(udid_args(vec!["button".into(), "home".into()]), None),
            DeviceButton::Lock => run(udid_args(vec!["button".into(), "lock".into()]), None),
            other => Err(format!("iOS Simulators have no {other:?} button here.")),
        },
        (_, DeviceInput::Tap { x: tx, y: ty }) => run(udid_args(vec!["ui".into(), "tap".into(), x(*tx), y(*ty)]), None),
        (_, DeviceInput::Press { x: tx, y: ty, ms }) => run(udid_args(vec!["ui".into(), "tap".into(), x(*tx), y(*ty), "--duration".into(), seconds((*ms).clamp(300, 10_000))]), None),
        (_, DeviceInput::Swipe { from_x, from_y, to_x, to_y, ms }) => {
            run(udid_args(vec!["ui".into(), "swipe".into(), x(*from_x), y(*from_y), x(*to_x), y(*to_y), "--duration".into(), seconds((*ms).max(50))]), None)
        }
        // The text follows `--`, so idb never reads it as an option; the device comes before it.
        (_, DeviceInput::Text { text }) => run(vec!["ui".into(), "text".into(), "--udid".into(), udid.to_string(), "--".into(), text.clone()], None),
        (_, DeviceInput::Key { key }) => run(udid_args(vec!["ui".into(), "key".into(), ios_key(*key).to_string()]), None),
        (_, DeviceInput::Button { button }) => match button {
            DeviceButton::Home => run(udid_args(vec!["ui".into(), "button".into(), "HOME".into()]), None),
            DeviceButton::Lock => run(udid_args(vec!["ui".into(), "button".into(), "LOCK".into()]), None),
            other => Err(format!("iOS Simulators have no {other:?} button here.")),
        },
    }
}

/// USB HID usage codes, which both iOS tools take.
fn ios_key(key: DeviceKey) -> u32 {
    match key {
        DeviceKey::Enter => 40,
        DeviceKey::Escape => 41,
        DeviceKey::Backspace => 42,
        DeviceKey::Tab => 43,
        DeviceKey::Space => 44,
        DeviceKey::Delete => 76,
        DeviceKey::Right => 79,
        DeviceKey::Left => 80,
        DeviceKey::Down => 81,
        DeviceKey::Up => 82,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::devices::exec::tests::fake_tools;

    fn android_device(physical: bool) -> DeviceSummary {
        DeviceSummary {
            host: "local".into(),
            id: if physical { "R5CT1234".into() } else { "emulator-5554".into() },
            platform: Platform::Android,
            name: "Pixel".into(),
            version: "15".into(),
            booted: true,
            physical,
        }
    }

    fn ios_device() -> DeviceSummary {
        DeviceSummary {
            host: "local".into(),
            id: "6F1E2B5C-0A6B-4E2D-9C8B-1D2E3F4A5B6C".into(),
            platform: Platform::Ios,
            name: "iPhone 17 Pro".into(),
            version: "26.2".into(),
            booted: true,
            physical: false,
        }
    }

    /// Fake tools that log each call, one line of arguments each.
    fn logging(names: &[&str]) -> (tempfile::TempDir, Exec, std::path::PathBuf) {
        let log = tempfile::NamedTempFile::new().unwrap().into_temp_path().keep().unwrap();
        let scripts: Vec<(String, String)> =
            names.iter().map(|name| (name.to_string(), format!("echo \"{name} $*\" >> '{}'\nif [ \"$1\" = type ]; then /bin/cat >> '{}'; fi", log.display(), log.display()))).collect();
        let borrowed: Vec<(&str, &str)> = scripts.iter().map(|(name, body)| (name.as_str(), body.as_str())).collect();
        let (dir, local) = fake_tools(&borrowed);
        (dir, Exec::Local(local), log)
    }

    #[test]
    fn android_gestures_become_input_commands_in_screen_pixels() {
        let (_dir, exec, log) = logging(&["adb"]);
        let device = android_device(false);
        send(&exec, &device, &DeviceInput::Tap { x: 0.5, y: 0.25 }, (1080, 2400), None, None).unwrap();
        send(&exec, &device, &DeviceInput::Swipe { from_x: 0.5, from_y: 0.9, to_x: 0.5, to_y: 0.1, ms: 300 }, (1080, 2400), None, None).unwrap();
        send(&exec, &device, &DeviceInput::Button { button: DeviceButton::Recents }, (1080, 2400), None, None).unwrap();
        send(&exec, &device, &DeviceInput::Text { text: "hi there\nok".into() }, (1080, 2400), None, None).unwrap();
        let calls = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            calls.lines().collect::<Vec<_>>(),
            [
                "adb -s emulator-5554 shell input tap 540 600",
                "adb -s emulator-5554 shell input swipe 540 2160 540 240 300",
                "adb -s emulator-5554 shell input keyevent 187",
                "adb -s emulator-5554 shell input text hi%sthere",
                "adb -s emulator-5554 shell input keyevent 66",
                "adb -s emulator-5554 shell input text ok",
            ]
        );
    }

    #[test]
    fn a_point_off_the_screen_or_odd_text_runs_nothing() {
        let (_dir, exec, log) = logging(&["adb"]);
        let device = android_device(true);
        for input in [DeviceInput::Tap { x: 1.5, y: 0.0 }, DeviceInput::Tap { x: f64::NAN, y: 0.0 }, DeviceInput::Text { text: "\u{7}".into() }, DeviceInput::Text { text: "zażółć".into() }] {
            assert!(send(&exec, &device, &input, (1080, 2400), None, None).is_err(), "{input:?}");
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "");
    }

    #[test]
    fn ios_input_goes_through_axe_in_points_and_typing_through_stdin() {
        let (_dir, exec, log) = logging(&["axe"]);
        let device = ios_device();
        send(&exec, &device, &DeviceInput::Tap { x: 0.5, y: 0.5 }, (1206, 2622), Some("axe"), Some((402.0, 874.0))).unwrap();
        send(&exec, &device, &DeviceInput::Text { text: "it's $(id)".into() }, (1206, 2622), Some("axe"), Some((402.0, 874.0))).unwrap();
        send(&exec, &device, &DeviceInput::Button { button: DeviceButton::Home }, (1206, 2622), Some("axe"), None).unwrap();
        assert!(send(&exec, &device, &DeviceInput::Button { button: DeviceButton::Back }, (1206, 2622), Some("axe"), None).is_err());
        let calls = std::fs::read_to_string(&log).unwrap();
        let udid = &device.id;
        assert_eq!(calls, format!("axe tap -x 201 -y 437 --udid {udid}\naxe type --stdin --udid {udid}\nit's $(id)axe button home --udid {udid}\n"));
    }

    #[test]
    fn an_ios_simulator_without_an_input_tool_is_view_only() {
        let (_dir, exec, log) = logging(&["xcrun"]);
        let support = input_support(&ios_device(), None);
        assert!(!support.touch && support.reason.as_deref().unwrap().contains("AXe"));
        assert!(send(&exec, &ios_device(), &DeviceInput::Tap { x: 0.1, y: 0.1 }, (1206, 2622), None, None).unwrap_err().contains("view only"));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "");
        assert!(!input_support(&android_device(true), None).power_off, "a phone is never powered off from here");
    }

    #[test]
    fn closing_never_powers_a_phone_off_and_power_off_stops_an_emulator() {
        let (_dir, exec, log) = logging(&["adb", "xcrun"]);
        assert!(shutdown(&exec, &android_device(true)).is_err());
        shutdown(&exec, &android_device(false)).unwrap();
        shutdown(&exec, &ios_device()).unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("adb -s emulator-5554 emu kill\nxcrun simctl shutdown {}\n", ios_device().id));
    }

    #[test]
    fn a_screen_is_read_as_an_image_or_the_read_fails() {
        let png = crate::devices::frame::png(4, 8);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("screen.png");
        std::fs::write(&file, &png).unwrap();
        let script = format!("[ \"$3\" = exec-out ] && /bin/cat '{}'", file.display());
        let (_tools, local) = fake_tools(&[("adb", &script), ("xcrun", "echo 'An error was encountered processing the command' >&2; exit 148")]);
        let exec = Exec::Local(local);
        assert_eq!(screen(&exec, &android_device(false), false).unwrap(), png);
        assert!(screen(&exec, &ios_device(), false).unwrap_err().contains("An error was encountered"));
    }

    #[test]
    fn points_are_guessed_from_the_model_when_the_tool_cannot_say() {
        assert_eq!(ios_points_guess("iPhone 17 Pro", (1206, 2622)), (402.0, 874.0));
        assert_eq!(ios_points_guess("iPad Pro 13-inch (M5)", (2064, 2752)), (1032.0, 1376.0));
        assert_eq!(ios_points_guess("iPhone SE (3rd generation)", (750, 1334)), (375.0, 667.0));
    }
}
