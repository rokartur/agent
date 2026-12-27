//! Pictures of windows and devices: what the device keeps of its choices, what can be captured, and what a capture
//! sounds like (`snapshot-feedback.ts`, `window-snapshot-model.ts`). The dialogs are in `capture.rs`, the hotkey in
//! `hotkey.rs`.

use std::io::Write as _;
use std::sync::OnceLock;

use ade_host::media::{CaptureSource, DeviceKind, MediaFile, MediaPermissions, MediaSources, Permission, PrivacyPane};
use base64::Engine as _;
use gpui_kit::{App, Image, ImageFormat};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::storage;

const KEY: &str = "ade.snapshots.v1";
const SHORTCUT: [&str; 2] = ["ShiftLeft", "ShiftRight"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sound {
    #[default]
    SoftPop,
    CameraShutter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preferences {
    #[serde(rename = "snapShotEnabled")]
    pub enabled: bool,
    /// The two modifiers whose press together takes a snapshot, by the physical key.
    #[serde(rename = "snapShotShortcut")]
    pub shortcut: [String; 2],
    #[serde(rename = "snapShotIncludeAccessibility")]
    pub include_accessibility: bool,
    #[serde(rename = "snapShotPlaySound")]
    pub play_sound: bool,
    #[serde(rename = "snapShotSound")]
    pub sound: Sound,
    #[serde(rename = "snapShotFlash")]
    pub flash: bool,
    #[serde(rename = "snapShotAnimations")]
    pub animations: bool,
}

/// Whether `code` names a modifier on one side of the keyboard.
pub fn is_modifier(code: &str) -> bool {
    let key = code.strip_suffix("Left").or(code.strip_suffix("Right"));
    key.is_some_and(|key| matches!(key, "Shift" | "Control" | "Alt" | "Meta"))
}

impl Preferences {
    /// Field by field: what is not there or not of its kind takes its default, and a pair that cannot be a shortcut
    /// turns the hotkey off.
    fn read(saved: &Value) -> Preferences {
        let pair: Option<[String; 2]> = serde_json::from_value(saved["snapShotShortcut"].clone()).ok();
        let pair = pair.filter(|[first, second]| first != second && is_modifier(first) && is_modifier(second));
        let not_off = |name: &str| saved[name] != Value::Bool(false);
        Preferences {
            enabled: saved["snapShotEnabled"] == Value::Bool(true) && pair.is_some(),
            shortcut: pair.unwrap_or_else(|| SHORTCUT.map(Into::into)),
            include_accessibility: not_off("snapShotIncludeAccessibility"),
            play_sound: not_off("snapShotPlaySound"),
            sound: serde_json::from_value(saved["snapShotSound"].clone()).unwrap_or_default(),
            flash: not_off("snapShotFlash"),
            animations: not_off("snapShotAnimations"),
        }
    }
}

pub fn preferences(cx: &App) -> Preferences {
    Preferences::read(&storage::load(KEY, cx).unwrap_or_default())
}

pub fn update_preferences(change: impl FnOnce(&mut Preferences), cx: &mut App) -> Preferences {
    let mut next = preferences(cx);
    change(&mut next);
    storage::save(KEY, &next, cx);
    next
}

const RATE: u32 = 48_000;

/// The cue as samples between -1 and 1: a short falling pop, or the two clicks of a shutter.
fn cue(sound: Sound) -> Vec<f32> {
    let seconds = match sound {
        Sound::SoftPop => 0.12,
        Sound::CameraShutter => 0.18,
    };
    let turn = |cycles: f32| (std::f32::consts::TAU * cycles).sin();
    // Noise that is the same in every run.
    let mut seed = 0x2545_f491_u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2. - 1.
    };
    let sample = |index: u32| {
        let t = index as f32 / RATE as f32;
        match sound {
            Sound::SoftPop => 0.19 * turn(530. * t + 1900. * t * t) * (t * 480.).min(1.) * (-t * 48.).exp(),
            Sound::CameraShutter => {
                let (since, pitch) = if t < 0.074 { (t, 1110.) } else { (t - 0.074, 690.) };
                (0.16 * noise() + 0.08 * turn(pitch * since)) * (since * 2400.).min(1.) * (-since * 108.).exp()
            }
        }
    };
    (0..(RATE as f32 * seconds).ceil() as u32).map(sample).collect()
}

/// Writes `line` for an end to end test, in the folder of its fake tools: nobody hears a sound or catches a flight
/// there. False in any other launch.
pub fn told_test(line: &str) -> bool {
    let Some(folder) = std::env::var_os("ADE_MEDIA_TOOLS").filter(|_| ade_host::harness()) else { return false };
    let file = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&folder).join("cues"));
    file.and_then(|mut file| writeln!(file, "{line}")).is_ok()
}

/// Plays the cue for a capture the user just asked for, once. A result or an error plays nothing.
pub fn play(preferences: &Preferences) {
    if !preferences.play_sound {
        return;
    }
    // The system's player takes a file; one of each sound is made in a run and stays until the system clears its
    // temporary files.
    static FILES: [OnceLock<Option<std::path::PathBuf>>; 2] = [OnceLock::new(), OnceLock::new()];
    let sound = preferences.sound;
    let samples = cue(sound);
    let loudest = samples.iter().fold(0f32, |most, sample| most.max(sample.abs()));
    if told_test(&format!("sound {} {loudest}", samples.len() as u32 * 1000 / RATE)) {
        return;
    }
    let file = FILES[sound as usize].get_or_init(|| {
        let samples: Vec<i16> = samples.iter().map(|sample| (sample * f32::from(i16::MAX)) as i16).collect();
        let file = tempfile::Builder::new().prefix("agent-snapshot-").suffix(".wav").tempfile().ok()?;
        std::fs::write(file.path(), ade_host::speech::pcm::wav(&samples, RATE)).ok()?;
        Some(file.into_temp_path().keep().ok()?)
    });
    let Some(file) = file.as_ref().and_then(|file| file.to_str()) else { return };
    ade_core::sound::play(file);
}

/// A captured file on its way to a composer.
#[derive(Clone, Debug, PartialEq)]
pub struct Captured {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl Captured {
    pub fn read(files: Vec<MediaFile>) -> Result<Vec<Captured>, String> {
        let read = |file: MediaFile| {
            let bytes = base64::engine::general_purpose::STANDARD.decode(&file.data).map_err(|error| error.to_string())?;
            Ok(Captured { name: file.name, mime: file.mime, bytes })
        };
        files.into_iter().map(read).collect()
    }

    pub fn image(&self) -> Option<Image> {
        (self.mime == "image/png").then(|| Image::from_bytes(ImageFormat::Png, self.bytes.clone()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Windows,
    Devices,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceOption {
    pub key: String,
    pub group: Group,
    pub label: String,
    pub source: CaptureSource,
}

/// The sources as a flat list for a picker: windows first, then devices; `only` leaves one of the two.
pub fn source_options(sources: &MediaSources, only: Option<Group>) -> Vec<SourceOption> {
    let windows = sources.windows.iter().map(|window| SourceOption { key: format!("window:{}", window.id), group: Group::Windows, label: window.label.clone(), source: CaptureSource::Window { id: window.id } });
    let devices = sources.devices.iter().map(|device| {
        let id = device.id.clone();
        let (kind, source) = match device.kind {
            DeviceKind::Simulator => ("simulator", CaptureSource::Simulator { id }),
            DeviceKind::Android => ("android", CaptureSource::Android { id }),
        };
        SourceOption { key: format!("{kind}:{}", device.id), group: Group::Devices, label: format!("{} — {}", device.name, device.detail), source }
    });
    windows.chain(devices).filter(|option| only.is_none_or(|only| option.group == only)).collect()
}

/// What to tell the user when a window snapshot came back without its picture.
pub fn note_only_notice(files: &[Captured]) -> Option<&'static str> {
    let pictured = files.iter().any(|file| [".png", ".jpg", ".jpeg"].iter().any(|end| file.name.to_lowercase().ends_with(end)));
    (!files.is_empty() && !pictured).then_some("Attached the window note only. Check Screen Recording permission in System Settings, Privacy & Security.")
}

/// The permission to ask for first, with the sentence that explains it; None when nothing is known to be denied.
pub fn permission_hint(permissions: &MediaPermissions) -> Option<(PrivacyPane, &'static str)> {
    if permissions.screen_recording == Permission::Denied {
        return Some((PrivacyPane::ScreenRecording, "Allow Screen Recording for Agent to capture pictures and recordings of windows."));
    }
    (permissions.accessibility == Permission::Denied).then_some((PrivacyPane::Accessibility, "Allow Accessibility for Agent to include the text of a window in its snapshot."))
}

#[cfg(test)]
pub mod tests {
    use ade_host::media::{DeviceSource, WindowSource};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;

    #[gpui_kit::test]
    fn the_choices_are_independent_and_an_unknown_sound_is_ignored(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            let defaults = preferences(cx);
            assert_eq!(
                serde_json::to_value(&defaults).unwrap(),
                json!({
                    "snapShotEnabled": false,
                    "snapShotShortcut": ["ShiftLeft", "ShiftRight"],
                    "snapShotIncludeAccessibility": true,
                    "snapShotPlaySound": true,
                    "snapShotSound": "soft-pop",
                    "snapShotFlash": true,
                    "snapShotAnimations": true,
                })
            );
            let changed = update_preferences(|next| (next.sound, next.play_sound, next.flash) = (Sound::CameraShutter, false, false), cx);
            assert_eq!(preferences(cx), changed);
            assert_eq!(changed, Preferences { sound: Sound::CameraShutter, play_sound: false, flash: false, ..defaults.clone() });
            storage::set(KEY, r#"{"snapShotSound":"unknown"}"#, cx);
            assert_eq!(preferences(cx), defaults);
        });
    }

    #[test]
    fn invalid_saved_shortcuts_cannot_activate_window_capture() {
        for pair in [json!(null), json!(["MetaLeft", "MetaLeft"]), json!(["ShiftRight", "KeyA"]), json!(["ShiftLeft"]), json!(["ShiftLeft", ["MetaRight"]])] {
            assert!(!Preferences::read(&json!({ "snapShotEnabled": true, "snapShotShortcut": pair })).enabled, "{pair}");
        }
        assert!(Preferences::read(&json!({ "snapShotEnabled": true, "snapShotShortcut": ["MetaLeft", "AltRight"] })).enabled);
    }

    #[test]
    fn a_cue_is_short_and_never_loud() {
        for (sound, length) in [(Sound::SoftPop, 5760), (Sound::CameraShutter, 8640)] {
            let samples = cue(sound);
            assert_eq!(samples.len(), length);
            assert_eq!(samples[0], 0.);
            let peak = samples.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
            assert!(peak > 0.05 && peak < 0.25, "{peak}");
        }
    }

    pub fn sources() -> MediaSources {
        let window = |id, app: &str, title: &str, label: &str| WindowSource { id, app: app.into(), title: title.into(), label: label.into() };
        let device = |id: &str, kind, name: &str, detail: &str| DeviceSource { id: id.into(), kind, name: name.into(), detail: detail.into() };
        MediaSources {
            windows: vec![window(41, "Fixture Editor", "notes.txt", "Fixture Editor — notes.txt"), window(42, "Fixture Terminal", "", "Fixture Terminal")],
            devices: vec![device("0A1B2C3D", DeviceKind::Simulator, "iPhone 17", "iOS 27.0"), device("emulator-5554", DeviceKind::Android, "Pixel 9", "emulator-5554")],
            notes: vec!["adb is not installed, so Android devices are not listed.".into()],
        }
    }

    #[test]
    fn windows_and_devices_become_options_with_a_stable_key_and_a_readable_label() {
        let sources = sources();
        let all: Vec<_> = source_options(&sources, None).into_iter().map(|option| (option.key, option.label)).collect();
        let expected = [("window:41", "Fixture Editor — notes.txt"), ("window:42", "Fixture Terminal"), ("simulator:0A1B2C3D", "iPhone 17 — iOS 27.0"), ("android:emulator-5554", "Pixel 9 — emulator-5554")];
        assert_eq!(all, expected.map(|(key, label)| (key.to_string(), label.to_string())));
        assert_eq!(source_options(&sources, Some(Group::Windows)).len(), 2);
        assert_eq!(source_options(&sources, Some(Group::Devices))[1].source, CaptureSource::Android { id: "emulator-5554".into() });
    }

    #[test]
    fn a_snapshot_without_its_picture_says_why_and_a_denied_permission_names_the_pane() {
        let file = |name: &str| Captured { name: name.into(), mime: String::new(), bytes: Vec::new() };
        assert_eq!(note_only_notice(&[file("snapshot-1.md"), file("snapshot-1.PNG")]), None);
        assert!(note_only_notice(&[file("snapshot-1.md")]).unwrap().starts_with("Attached the window note only."));
        assert_eq!(note_only_notice(&[]), None);
        let hint = |screen_recording, accessibility| permission_hint(&MediaPermissions { screen_recording, accessibility, microphone: None, full_disk_access: None }).map(|(pane, _)| pane);
        assert_eq!(hint(Permission::Denied, Permission::Granted), Some(PrivacyPane::ScreenRecording));
        assert_eq!(hint(Permission::Granted, Permission::Denied), Some(PrivacyPane::Accessibility));
        assert_eq!(hint(Permission::Unknown, Permission::Unknown), None);
    }
}
