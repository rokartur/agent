//! Settings → SnapShots: the shortcut that takes a window's picture into a draft, what goes with it, and the permissions
//! macOS asks for (`settings-snapshots.tsx`); the preferences are the ones of `snapshot-feedback.ts`, in the same place.

use std::cell::RefCell;

use ade_host::media::{MediaPermissions, Permission, PrivacyPane, media_open_privacy, media_permissions};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FocusHandle, SharedString, Subscription, Task, Window, div, px};
use serde::{Deserialize, Deserializer, Serialize};

use super::Place;
use super::device::combo;
use super::layout::{Group, Row, Section, Work, block, problem};
use crate::i18n::tr;
use crate::ui::desktop::hotkey::watch;
use crate::ui::keys::{self, Recorded, Recording};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::switch::Switch;
use crate::{host, storage};

const KEY: &str = "ade.snapshots.v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sound {
    #[default]
    SoftPop,
    CameraShutter,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snapshots {
    #[serde(deserialize_with = "or_default")]
    pub snap_shot_enabled: bool,
    /// Two modifier keys held together, by their place on the keyboard: `ShiftLeft`, `MetaRight`.
    #[serde(deserialize_with = "or_default")]
    pub snap_shot_shortcut: Vec<String>,
    #[serde(deserialize_with = "or_on")]
    pub snap_shot_include_accessibility: bool,
    #[serde(deserialize_with = "or_on")]
    pub snap_shot_play_sound: bool,
    #[serde(deserialize_with = "or_default")]
    pub snap_shot_sound: Sound,
    #[serde(deserialize_with = "or_on")]
    pub snap_shot_flash: bool,
    #[serde(deserialize_with = "or_on")]
    pub snap_shot_animations: bool,
}

/// A value that is no longer one is the default, and does not take the others with it.
fn or_default<'de, D: Deserializer<'de>, T: Default + serde::de::DeserializeOwned>(from: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(from)?).unwrap_or_default())
}

fn or_on<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(from)? != false)
}

impl Default for Snapshots {
    fn default() -> Snapshots {
        Snapshots {
            snap_shot_enabled: false,
            snap_shot_shortcut: vec!["ShiftLeft".into(), "ShiftRight".into()],
            snap_shot_include_accessibility: true,
            snap_shot_play_sound: true,
            snap_shot_sound: Sound::SoftPop,
            snap_shot_flash: true,
            snap_shot_animations: true,
        }
    }
}

/// The modifier keys in the order of their bits in the flags macOS sends with an event.
const MODIFIERS: [(u64, &str); 8] =
    [(0x1, "ControlLeft"), (0x2, "ShiftLeft"), (0x4, "ShiftRight"), (0x8, "MetaLeft"), (0x10, "MetaRight"), (0x20, "AltLeft"), (0x40, "AltRight"), (0x2000, "ControlRight")];

/// What this device keeps. A shortcut that is not two different modifiers is the default one, and off.
pub fn preferences(cx: &App) -> Snapshots {
    checked(storage::load(KEY, cx).unwrap_or_default())
}

fn checked(mut kept: Snapshots) -> Snapshots {
    let pair = &kept.snap_shot_shortcut;
    if !(pair.len() == 2 && pair[0] != pair[1] && pair.iter().all(|key| MODIFIERS.iter().any(|(_, name)| name == key))) {
        (kept.snap_shot_enabled, kept.snap_shot_shortcut) = (false, Snapshots::default().snap_shot_shortcut);
    }
    kept
}

pub fn change(cx: &mut App, change: impl FnOnce(&mut Snapshots)) -> Snapshots {
    let mut kept = preferences(cx);
    change(&mut kept);
    storage::save(KEY, &kept, cx);
    kept
}

/// Listens for the kept shortcut, if snapshots are on; a shortcut the system refuses turns them off. The main window
/// calls it once it is open.
pub fn start(cx: &mut App) -> Task<Result<(), String>> {
    let kept = preferences(cx);
    if !kept.snap_shot_enabled {
        return Task::ready(Ok(()));
    }
    let watched = watch(kept.snap_shot_shortcut, cx);
    cx.spawn(async move |cx| {
        let watched = watched.await;
        if watched.is_err() {
            cx.update(|cx| change(cx, |kept| kept.snap_shot_enabled = false));
        }
        watched
    })
}

fn pair_label(pair: &[String]) -> SharedString {
    let words = [("Meta", "⌘"), ("Alt", "⌥"), ("Control", "⌃"), ("Shift", "⇧"), ("Left", " ←"), ("Right", " →")];
    pair.iter().map(|key| words.iter().fold(key.clone(), |key, (word, sign)| key.replace(word, sign))).collect::<Vec<_>>().join(" + ").into()
}

/// The modifier keys that `flags`, those of an event of macOS, say are down.
#[cfg(any(test, target_os = "macos"))]
fn down(flags: u64) -> Vec<&'static str> {
    MODIFIERS.iter().filter(|(bit, _)| flags & bit != 0).map(|(_, name)| *name).collect()
}

thread_local! {
    /// Who records: it hears which modifier keys are down each time one goes down or up.
    static HEARD: RefCell<Option<async_channel::Sender<Vec<&'static str>>>> = const { RefCell::new(None) };
}

#[cfg(any(feature = "driver", all(target_os = "macos", not(test))))]
fn tell(down: Vec<&'static str>) {
    HEARD.with_borrow(|heard| {
        if let Some(heard) = heard {
            let _ = heard.try_send(down);
        }
    });
}

/// The modifier keys a test holds down, by their places.
#[cfg(feature = "driver")]
pub fn held(places: &[&str]) {
    tell(MODIFIERS.iter().map(|(_, name)| *name).filter(|name| places.contains(name)).collect());
}

/// Listens for the modifier keys from now on, for as long as the app runs. gpui tells a window only that Shift is down:
/// not which one, and nothing when the other joins it.
#[cfg(all(target_os = "macos", not(test)))]
fn listen() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_app_kit::NSEvent;
    const FLAGS_CHANGED: u64 = 1 << 12;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let monitor = block2::RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
            // SAFETY: the local monitor only receives NSEvent instances, of type flagsChanged.
            let flags = unsafe { &*event.cast::<NSEvent>() }.modifierFlags();
            tell(down(flags.0 as u64));
            event
        });
        // SAFETY: installed once on the main thread. AppKit copies the block, keeping it for the process lifetime. The
        // unmodified event still reaches its view.
        let _: *mut AnyObject = unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: FLAGS_CHANGED, handler: &*monitor] };
    });
}

/// The host takes snapshots on macOS alone.
#[cfg(not(all(target_os = "macos", not(test))))]
fn listen() {}

#[derive(Default)]
struct Recorder {
    keys: Option<Recording>,
    /// Another app came to the front.
    behind: Option<Subscription>,
    modifiers: Option<Task<()>>,
    /// The saved shortcut no longer listens, so the keys can be pressed.
    armed: bool,
    first: Option<&'static str>,
    failure: SharedString,
}

fn stop(recorder: &Entity<Recorder>, cx: &mut App) {
    if recorder.read(cx).keys.is_none() {
        return;
    }
    recorder.update(cx, |recorder, cx| {
        (recorder.keys, recorder.behind, recorder.modifiers, recorder.armed, recorder.first) = (None, None, None, false, None);
        cx.notify();
    });
    let (started, recorder) = (start(cx), recorder.downgrade());
    cx.spawn(async move |cx| {
        if let Err(error) = started.await {
            let _ = recorder.update(cx, |recorder, cx| {
                recorder.failure = error.into();
                cx.notify();
            });
        }
    })
    .detach();
}

fn record(recorder: &Entity<Recorder>, focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    focus.focus(window, cx);
    let heard = recorder.downgrade();
    let keys = keys::record(window, cx, move |recorded, _, cx| {
        // Every other key is no part of the shortcut and runs nothing.
        if recorded == Recorded::Cancelled
            && let Some(recorder) = heard.upgrade()
        {
            cx.defer(move |cx| stop(&recorder, cx));
        }
    });
    listen();
    let (told, hears) = async_channel::unbounded();
    HEARD.set(Some(told));
    recorder.update(cx, |recorder, cx| {
        let modifiers = cx.spawn(async move |recorder, cx| {
            while let Ok(down) = hears.recv().await {
                let Some(recorder) = recorder.upgrade() else { return };
                // In a turn of its own: the last key ends the recording, and this task with it.
                cx.update(|cx| cx.defer(move |cx| pressed(&recorder, &down, cx)));
            }
        });
        // The keys belong to another app as soon as it has the front.
        let behind = cx.observe_window_activation(window, |_, window, cx| {
            #[cfg(feature = "driver")]
            if crate::e2e::FRONT.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            if !window.is_window_active() {
                let recorder = cx.entity();
                cx.defer(move |cx| stop(&recorder, cx));
            }
        });
        *recorder = Recorder { keys: Some(keys), behind: Some(behind), modifiers: Some(modifiers), ..Recorder::default() };
        cx.notify();
    });
    let (paused, recorder) = (watch(Vec::new(), cx), recorder.clone());
    cx.spawn(async move |cx| {
        let paused = paused.await;
        recorder.update(cx, |recorder, cx| {
            if recorder.keys.is_some() {
                match paused {
                    Ok(()) => recorder.armed = true,
                    Err(error) => (recorder.keys, recorder.failure) = (None, error.into()),
                }
                cx.notify();
            }
        });
    })
    .detach();
}

fn pressed(recorder: &Entity<Recorder>, down: &[&'static str], cx: &mut App) {
    if !recorder.read(cx).armed {
        return;
    }
    let first = recorder.read(cx).first;
    let second = first.and_then(|first| down.contains(&first).then(|| down.iter().find(|key| **key != first)).flatten());
    if let (Some(first), Some(second)) = (first, second) {
        change(cx, |kept| kept.snap_shot_shortcut = vec![first.into(), (*second).into()]);
        return stop(recorder, cx);
    }
    recorder.update(cx, |recorder, cx| {
        recorder.first = down.first().copied();
        cx.notify();
    });
}

pub(super) fn rows(_: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let kept = preferences(cx);
    let recorder = window.use_keyed_state("recorder", cx, |_, cx| {
        // Leaving the page while it records puts the saved shortcut back.
        cx.on_release(|recorder: &mut Recorder, cx| {
            if recorder.keys.take().is_some() {
                start(cx).detach();
            }
        })
        .detach();
        Recorder::default()
    });
    let focus = window.use_keyed_state("recorder focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let (recording, armed, first, failure) = {
        let recorder = recorder.read(cx);
        (recorder.keys.is_some(), recorder.armed, recorder.first, recorder.failure.clone())
    };
    if recording && !focus.is_focused(window) {
        let recorder = recorder.clone();
        cx.defer(move |cx| stop(&recorder, cx));
    }
    let work = Work::of("configure", window, cx);
    let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
    let configure = {
        let (work, recorder) = (work.clone(), recorder.clone());
        move |edit: Box<dyn FnOnce(&mut Snapshots)>, _: &mut Window, cx: &mut App| {
            recorder.update(cx, |recorder, _| recorder.failure = SharedString::default());
            let next = change(cx, edit);
            let watched = watch(if next.snap_shot_enabled { next.snap_shot_shortcut } else { Vec::new() }, cx);
            let watched = cx.spawn(async move |cx| {
                let watched = watched.await;
                if watched.is_err() {
                    cx.update(|cx| change(cx, |kept| kept.snap_shot_enabled = false));
                }
                watched
            });
            Work::run(&work, |_| watched, |_, _| {}, cx);
        }
    };

    let title = tr("Enable SnapShots", cx);
    let turn = configure.clone();
    let switch = Switch::new("switch", kept.snap_shot_enabled)
        .name(title.clone())
        .disabled(busy || recording)
        .on_change(move |on, window, cx| turn(Box::new(move |kept| kept.snap_shot_enabled = on), window, cx));
    let enabled = Row::new(title).id("snap-shot-enabled").description(tr("Use a shortcut in another app to attach its front window to a local draft. Nothing is sent.", cx)).control(switch);

    let label = match first {
        _ if !(recording && armed) => pair_label(&kept.snap_shot_shortcut),
        Some(first) => format!("{} + …", pair_label(&[first.into()])).into(),
        None => tr("Recording shortcut…", cx),
    };
    let toggle = recorder.clone();
    let held = focus.clone();
    let button =
        Button::new("record").variant(Variant::Secondary).size_of(Size::Sm).track_focus(&focus).name(tr("Record snapshot shortcut", cx)).label(label).disabled(busy).on_click(move |_, window, cx| {
            if toggle.read(cx).keys.is_some() {
                stop(&toggle, cx);
            } else {
                record(&toggle, &held, window, cx);
            }
        });
    let reset = Button::new("reset").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Reset shortcut", cx)).disabled(busy || recording);
    let reset = reset.on_click(move |_, window, cx| configure(Box::new(|kept| kept.snap_shot_shortcut = Snapshots::default().snap_shot_shortcut), window, cx));
    let words = if recording && armed { "Hold two modifier keys together. Press Escape to cancel." } else { "Arrows indicate the left and right sides of the keyboard." };
    let shortcut = Row::new(tr("Snapshot shortcut", cx)).id("snap-shot-shortcut").description(tr(words, cx)).control(div().flex().items_center().gap(px(8.)).child(button).child(reset));

    let failure = if failure.is_empty() { error } else { failure };
    let failure = (!failure.is_empty()).then(|| block().child(problem(failure, cx)));
    let toggle = |id: &'static str, title: &str, words: &str, on: bool, set: fn(&mut Snapshots) -> &mut bool, cx: &App| {
        let title = tr(title, cx);
        let switch = Switch::new("switch", on).name(title.clone()).on_change(move |on, _, cx| drop(change(cx, |kept| *set(kept) = on)));
        Row::new(title).id(id).description(tr(words, cx)).control(switch)
    };
    let text = toggle(
        "snap-shot-accessibility",
        "Include accessibility text",
        "Describe the captured window's elements and text in its note.",
        kept.snap_shot_include_accessibility,
        |kept| &mut kept.snap_shot_include_accessibility,
        cx,
    );
    let title = tr("Snapshot sound", cx);
    let sounds = vec![(None, tr("Off", cx)), (Some(Sound::SoftPop), tr("Pop", cx)), (Some(Sound::CameraShutter), tr("Click", cx))];
    let sound = combo(title.clone(), kept.snap_shot_play_sound.then_some(kept.snap_shot_sound), sounds, false, |sound, cx| {
        change(cx, |kept| {
            kept.snap_shot_play_sound = sound.is_some();
            kept.snap_shot_sound = sound.unwrap_or(kept.snap_shot_sound);
        });
    });
    let sound = Row::new(title).id("snap-shot-sound").description(tr("Choose the sound played when capture starts.", cx)).control(sound);
    let flash = toggle("snap-shot-flash", "Flash captured window", "Show a gentle cue on the captured window.", kept.snap_shot_flash, |kept| &mut kept.snap_shot_flash, cx);
    let animations = toggle("snap-shot-animations", "Animate snapshots", "Animate captured windows into your draft.", kept.snap_shot_animations, |kept| &mut kept.snap_shot_animations, cx);

    let group = Group::new().child(enabled).child(shortcut).children(failure).child(text).child(sound).child(flash).child(animations);
    let section = Section::new(tr("SnapShots", cx)).id("snap-shot").child(group).child(mac_access(window, cx));
    vec![section.into_any_element()]
}

fn mac_access(window: &mut Window, cx: &mut App) -> AnyElement {
    let check = Work::of("check", window, cx);
    let open = Work::of("open", window, cx);
    let found = window.use_keyed_state("access", cx, |_, _| None::<MediaPermissions>);
    let button = {
        let (check, found) = (check.clone(), found.clone());
        Button::new("check").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Check access", cx)).disabled(check.read(cx).busy).on_click(move |_, _, cx| {
            let found = found.clone();
            let done = move |access, cx: &mut App| {
                found.update(cx, |found, cx| {
                    *found = Some(access);
                    cx.notify();
                })
            };
            Work::run(&check, |cx| host::blocking(|_| Ok(media_permissions(Some(true))), cx), done, cx);
        })
    };
    let words = "Check access without requesting permissions. Full Disk Access is an estimate and is optional for snapshots.";
    let mut group = Group::new().child(Row::new(tr("macOS permissions", cx)).id("snap-shot-mac-access").description(tr(words, cx)).control(button));
    let panes = found.read(cx).as_ref().map(|access| {
        [
            ("snap-shot-screen_recording-permission", "Screen Recording", PrivacyPane::ScreenRecording, Some(access.screen_recording)),
            ("snap-shot-accessibility-permission", "Accessibility", PrivacyPane::Accessibility, Some(access.accessibility)),
            ("snap-shot-microphone-permission", "Microphone", PrivacyPane::Microphone, access.microphone),
            ("snap-shot-full_disk_access-permission", "Full Disk Access", PrivacyPane::FullDiskAccess, access.full_disk_access),
        ]
    });
    for (id, title, pane, state) in panes.into_iter().flatten() {
        let words = match state {
            Some(Permission::Granted) => "Access granted",
            Some(Permission::Denied) => "Access denied. Enable Agent in Privacy & Security, then check again.",
            _ => "Status unknown. Check Privacy & Security in System Settings.",
        };
        let (title, open) = (tr(title, cx), open.clone());
        let button = Button::new("open").variant(Variant::Ghost).size_of(Size::Sm).name(title.clone()).label(tr("Open System Settings", cx)).disabled(open.read(cx).busy);
        let button = button.on_click(move |_, _, cx| Work::run(&open, move |cx| host::blocking(move |_| media_open_privacy(pane), cx), |_, _| {}, cx));
        group = group.child(Row::new(title).id(id).description(tr(words, cx)).control(button));
    }
    let failed = !check.read(cx).error.is_empty() || !open.read(cx).error.is_empty();
    let failed = failed.then(|| block().child(problem(tr("Open System Settings manually and select Privacy & Security.", cx), cx)));
    group.children(failed).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_read_value_by_value() {
        let read = |text: &str| checked(serde_json::from_str(text).unwrap());
        assert_eq!(read("{}"), Snapshots::default());
        let kept = read(r#"{"snapShotEnabled": true, "snapShotShortcut": ["MetaLeft", "MetaRight"], "snapShotSound": "camera-shutter", "snapShotFlash": false, "snapShotPlaySound": 1}"#);
        assert_eq!((kept.snap_shot_enabled, kept.snap_shot_sound, kept.snap_shot_flash, kept.snap_shot_play_sound), (true, Sound::CameraShutter, false, true));
        assert_eq!(pair_label(&kept.snap_shot_shortcut), "⌘ ← + ⌘ →");
        for shortcut in [r#"["ShiftLeft", "ShiftLeft"]"#, r#"["KeyA", "ShiftLeft"]"#, "7"] {
            let kept = read(&format!(r#"{{"snapShotEnabled": true, "snapShotShortcut": {shortcut}, "snapShotSound": "bell"}}"#));
            assert_eq!(kept, Snapshots::default(), "{shortcut}");
        }
    }

    #[test]
    fn an_event_s_flags_say_which_side_is_down() {
        assert_eq!(down(0x2_0002), ["ShiftLeft"]);
        assert_eq!(down(0x2_0006), ["ShiftLeft", "ShiftRight"]);
        assert_eq!(down(0x4_2000), ["ControlRight"]);
        assert!(down(0).is_empty());
    }
}
