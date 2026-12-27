//! The capture dialogs of the composer's add menu (`window-snapshot-dialogs.tsx`): a picture of a chosen window or
//! device screen, and a recording of one. Choosing a source is the only thing that captures; opening a dialog only lists
//! what could be captured.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::media::{self, CaptureSource, MediaPermissions, MediaSources, PrivacyPane, RecordingInfo};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Task, Window, div, px, rgb};

use super::snapshots::{self, Captured, Group, SourceOption, note_only_notice, permission_hint, source_options};
use crate::host;
use crate::look::{look, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::tabular;
use crate::ui::settings::snapshots::preferences;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Window,
    Device,
}

struct Copy {
    title: &'static str,
    description: &'static str,
    loading: &'static str,
    empty: &'static str,
}

const WINDOW: Copy =
    Copy { title: "Attach a window snapshot", description: "Choose a window to attach its picture and accessible text.", loading: "Loading windows…", empty: "No other windows are available." };
const DEVICE: Copy = Copy {
    title: "Capture a device screen",
    description: "Choose a running simulator or a connected Android device to attach its screen.",
    loading: "Looking for devices…",
    empty: "No simulator is running and no Android device is connected.",
};

/// Whether the build and the settings offer device screens beside windows.
pub fn phones() -> bool {
    ade_host::features::phones()
}

/// The name of the recording dialog, and of the menu item that opens it.
pub fn record_title(phones: bool) -> &'static str {
    if phones { "Record a window or device" } else { "Record a window" }
}

const RECORDING: &str = "Choose what to record. The recording is attached to this message when you stop it.";

fn recording_copy(phones: bool) -> Copy {
    if phones {
        let empty = "There is nothing to record: no other window, running simulator or connected Android device.";
        Copy { title: record_title(true), description: RECORDING, loading: "Looking for windows and devices…", empty }
    } else {
        Copy { title: record_title(false), description: RECORDING, loading: "Loading windows…", empty: "There is nothing to record: no other window is available." }
    }
}

/// Seconds as `1:05`, or `1:01:05` from an hour on.
pub fn duration(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// Takes the captured files and, when the picture is missing, the sentence that says why.
type Files = Rc<dyn Fn(Vec<Captured>, Option<&'static str>, &mut Window, &mut App)>;

/// The sources, asked again at every opening: a list of windows is stale the moment one closes.
#[derive(Default)]
struct Sources {
    listed: Option<Result<MediaSources, SharedString>>,
    permissions: Option<MediaPermissions>,
}

enum Doing {
    Choosing,
    /// The source with this key is being captured, or its recording is starting.
    Starting(String),
    Recording {
        info: RecordingInfo,
        since: Instant,
        _ticks: Task<()>,
    },
    Saving {
        info: RecordingInfo,
        elapsed: u64,
    },
}

/// Either dialog.
struct Capture {
    /// None records.
    mode: Option<Mode>,
    copy: Copy,
    sources: Sources,
    doing: Doing,
    error: SharedString,
    files: Files,
    dialog: Option<Handle>,
}

/// Lets the user choose a window or a device and gives its picture to `files`.
pub fn capture(mode: Mode, files: impl Fn(Vec<Captured>, Option<&'static str>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let copy = if mode == Mode::Window { WINDOW } else { DEVICE };
    open(Some(mode), copy, Rc::new(files), window, cx).update(cx, |_, cx| Capture::load(cx));
}

/// Records a window or a device screen into a video, which `file` gets. Closing the dialog discards the recording.
pub fn record(file: impl Fn(Captured, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let files = move |files: Vec<Captured>, _: Option<&'static str>, window: &mut Window, cx: &mut App| files.into_iter().for_each(|clip| file(clip, window, cx));
    open(None, recording_copy(phones()), Rc::new(files), window, cx).update(cx, |_, cx| Capture::load(cx));
}

fn open(mode: Option<Mode>, copy: Copy, files: Files, window: &mut Window, cx: &mut App) -> Entity<Capture> {
    let title = copy.title;
    let view = cx.new(|cx| {
        cx.on_release(|capture: &mut Capture, cx| capture.discard(cx)).detach();
        Capture { mode, copy, sources: Sources::default(), doing: Doing::Choosing, error: SharedString::default(), files, dialog: None }
    });
    let (asked, closed) = (view.clone(), view.clone());
    let dialog = Dialog::of(&view, |capture, dialog, _, cx| capture.content(dialog, cx))
        .name(title)
        .on_ask(move |_, _, cx| !matches!(asked.read(cx).doing, Doing::Starting(_) | Doing::Saving { .. }))
        .on_close(move |_, cx| closed.update(cx, |capture, cx| capture.discard(cx)))
        .open(window, cx);
    view.update(cx, |capture, _| capture.dialog = Some(dialog));
    view
}

/// The dialog with what it would have found on this computer, for its tests and the comparison with the web. With
/// `saving` it saves a recording, with false it still records.
pub fn sample(mode: Option<Mode>, found: MediaSources, permissions: MediaPermissions, saving: Option<bool>, window: &mut Window, cx: &mut App) {
    let copy = if mode.is_some() { WINDOW } else { recording_copy(false) };
    open(mode, copy, Rc::new(|_, _, _, _| ()), window, cx).update(cx, |capture, cx| {
        capture.sources = Sources { listed: Some(Ok(found)), permissions: Some(permissions) };
        let info = RecordingInfo { id: "sample".into(), name: "Notes".into(), limit_seconds: 180 };
        capture.doing = match saving {
            None => Doing::Choosing,
            Some(true) => Doing::Saving { info, elapsed: 65 },
            Some(false) => Doing::Recording { info, since: cx.background_executor().now() - Duration::from_secs(65), _ticks: Task::ready(()) },
        };
        cx.notify();
    });
}

impl Capture {
    fn load(cx: &mut Context<Capture>) {
        let sources = host::call(|_| media::media_sources(), cx);
        cx.spawn(async move |this, cx| {
            let sources = sources.await;
            let _ = this.update(cx, |this, cx| {
                this.sources.listed = Some(sources.map_err(Into::into));
                cx.notify();
            });
        })
        .detach();
        let permissions = host::blocking(|_| media::media_permissions(None), cx);
        cx.spawn(async move |this, cx| {
            let permissions = permissions.await;
            let _ = this.update(cx, |this, cx| {
                this.sources.permissions = Some(permissions);
                cx.notify();
            });
        })
        .detach();
    }

    fn pick(&mut self, option: SourceOption, window: &mut Window, cx: &mut Context<Capture>) {
        (self.doing, self.error) = (Doing::Starting(option.key), SharedString::default());
        cx.notify();
        match self.mode {
            Some(_) => self.take(option.source, window, cx),
            None => self.start(option.source, window, cx),
        }
    }

    fn take(&mut self, source: CaptureSource, window: &mut Window, cx: &mut Context<Capture>) {
        let choices = matches!(source, CaptureSource::Window { .. }).then(|| preferences(cx));
        if let Some(choices) = &choices {
            snapshots::play(choices);
        }
        let (flash, text) = (choices.as_ref().map(|choices| choices.snap_shot_flash), choices.as_ref().map(|choices| choices.snap_shot_include_accessibility));
        let taken = host::call(move |app| media::media_capture(app, source, flash, text), cx);
        cx.spawn_in(window, async move |this, cx| {
            let taken = taken.await.and_then(Captured::read);
            let _ = this.update_in(cx, |this, window, cx| {
                this.doing = Doing::Choosing;
                match taken {
                    Ok(files) => {
                        let notice = note_only_notice(&files);
                        this.give(files, notice, window, cx);
                    }
                    Err(error) => this.failed(error, cx),
                }
            });
        })
        .detach();
    }

    fn start(&mut self, source: CaptureSource, window: &mut Window, cx: &mut Context<Capture>) {
        let started = host::call(move |app| async move { media::media_record_start(app.state(), source).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| match started {
                Ok(info) => {
                    let ticks = cx.spawn_in(window, async move |this, cx| {
                        loop {
                            cx.background_executor().timer(Duration::from_millis(250)).await;
                            if this.update_in(cx, |this, window, cx| this.tick(window, cx)).is_err() {
                                return;
                            }
                        }
                    });
                    this.doing = Doing::Recording { info, since: cx.background_executor().now(), _ticks: ticks };
                    cx.notify();
                }
                Err(error) => {
                    this.doing = Doing::Choosing;
                    this.failed(error, cx);
                }
            });
        })
        .detach();
    }

    /// At its limit the recorder has stopped by itself: the file is collected without waiting for a click.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Capture>) {
        let Doing::Recording { info, since, .. } = &self.doing else { return };
        if (cx.background_executor().now() - *since).as_secs() >= u64::from(info.limit_seconds) {
            self.stop(window, cx);
        }
        cx.notify();
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Capture>) {
        let Doing::Recording { info, since, .. } = &self.doing else { return };
        let (info, elapsed) = (info.clone(), (cx.background_executor().now() - *since).as_secs());
        let id = info.id.clone();
        (self.doing, self.error) = (Doing::Saving { info, elapsed }, SharedString::default());
        cx.notify();
        let stopped = host::call(
            move |app| async move {
                let clip = media::media_record_stop(app.state(), id).await?;
                let bytes = media::media_clip(app.state(), clip.id)?;
                Ok::<Captured, String>(Captured { name: clip.name, mime: clip.mime, bytes })
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let stopped = stopped.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The app has already dropped a recording it could not finish.
                this.doing = Doing::Choosing;
                match stopped {
                    Ok(clip) => this.give(vec![clip], None, window, cx),
                    Err(error) => this.failed(error, cx),
                }
            });
        })
        .detach();
    }

    fn give(&mut self, files: Vec<Captured>, notice: Option<&'static str>, window: &mut Window, cx: &mut Context<Capture>) {
        let (give, dialog) = (self.files.clone(), self.dialog.clone());
        window.defer(cx, move |window, cx| {
            give(files, notice, window, cx);
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
        });
        cx.notify();
    }

    fn discard(&mut self, cx: &mut App) {
        if let Doing::Recording { info, .. } = std::mem::replace(&mut self.doing, Doing::Choosing) {
            host::call(move |app| async move { media::media_record_cancel(app.state(), info.id).await }, cx).detach();
        }
    }

    fn failed(&mut self, error: impl Into<SharedString>, cx: &mut Context<Capture>) {
        self.error = error.into();
        cx.notify();
    }

    fn settings(&mut self, pane: PrivacyPane, cx: &mut Context<Capture>) {
        if let Err(error) = media::media_open_privacy(pane) {
            self.failed(error, cx);
        }
    }

    fn content(&mut self, dialog: &Handle, cx: &mut Context<Capture>) -> AnyElement {
        let listed = self.sources.listed.as_ref();
        let error = Some(self.error.clone()).filter(|error| !error.is_empty()).or_else(|| listed.and_then(|listed| listed.as_ref().err().cloned()));
        let inside = match &self.doing {
            Doing::Recording { info, since, .. } => {
                let elapsed = (cx.background_executor().now() - *since).as_secs();
                recording_face(&info.name, elapsed, info.limit_seconds.into(), false, dialog, cx)
            }
            Doing::Saving { info, elapsed } => recording_face(&info.name, *elapsed, info.limit_seconds.into(), true, dialog, cx),
            _ => self.choice(cx),
        };
        let column = div().flex().flex_col().gap(px(8.)).children(error.map(|error| div().id("error").role(Role::Alert).child(error))).children(inside);
        div().child(Header::new(dialog).title(self.copy.title).description(self.copy.description)).child(body().child(column)).into_any_element()
    }

    /// The sources to choose from and what stands between the user and a capture.
    fn choice(&self, cx: &mut Context<Capture>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let sources = match &self.sources.listed {
            None => {
                rows.push(div().id("loading").role(Role::Status).child(self.copy.loading).into_any_element());
                None
            }
            Some(listed) => listed.as_ref().ok(),
        };
        if let Some(sources) = sources {
            let only = self.mode.map(|mode| if mode == Mode::Window { Group::Windows } else { Group::Devices });
            let options = source_options(sources, only);
            let busy = if let Doing::Starting(key) = &self.doing { key.as_str() } else { "" };
            rows.push(if options.is_empty() { div().child(self.copy.empty).into_any_element() } else { source_list(options, busy, cx) });
        }
        let hint = self.sources.permissions.as_ref().filter(|_| self.mode != Some(Mode::Device)).and_then(permission_hint);
        let notes = sources.filter(|_| self.mode != Some(Mode::Window)).map(|sources| sources.notes.clone()).unwrap_or_default();
        if hint.is_some() || !notes.is_empty() {
            let hint = hint.map(|(pane, words)| {
                let open = Button::new("settings").variant(Variant::Ghost).size_of(Size::Sm).label("Open settings").on_click(cx.listener(move |this, _, _, cx| this.settings(pane, cx)));
                div().flex().items_center().gap(px(8.)).child(div().min_w_0().child(words)).child(open)
            });
            let shown = text(div(), 400, 12., 16.).flex().flex_col().gap(px(4.)).text_color(look(cx).text_secondary).children(hint).children(notes.into_iter().map(|note| div().child(note)));
            rows.push(shown.into_any_element());
        }
        rows
    }
}

fn source_list(options: Vec<SourceOption>, busy: &str, cx: &mut Context<Capture>) -> AnyElement {
    let rows = options.into_iter().enumerate().map(|(at, option)| {
        let button = Button::new(("source", at)).variant(Variant::Ghost).disabled(!busy.is_empty()).loading(busy == option.key);
        let glyph = if option.group == Group::Windows { "panel-top" } else { "smartphone" };
        button.icon(glyph, 16.).label(option.label.clone()).on_click(cx.listener(move |this, _, window, cx| this.pick(option.clone(), window, cx)))
    });
    div().id("sources").flex().flex_col().items_start().max_h(px(320.)).overflow_y_scroll().children(rows).into_any_element()
}

/// A running recording: what is recorded, for how long, and the two ways to end it.
fn recording_face(name: &str, elapsed: u64, limit: u64, saving: bool, dialog: &Handle, cx: &mut Context<Capture>) -> Vec<AnyElement> {
    let (muted, name, discards) = (look(cx).text_secondary, SharedString::from(name.to_string()), dialog.clone());
    let row = div()
        .id("recording")
        .role(Role::Group)
        .aria_label("Screen recording")
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon("circle-dot", 16.).text_color(rgb(0xef4444)))
        .child(div().id("state").role(Role::Status).flex_none().child(if saving { "Saving the recording…" } else { "Recording…" }))
        .child(div().min_w_0().truncate().text_color(muted).child(name))
        .child(div().ml_auto().flex_none().text_color(muted).font_features(tabular()).child(format!("{} / {}", duration(elapsed.min(limit)), duration(limit))));
    let buttons = div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .child(Button::new("discard").variant(Variant::Ghost).label("Discard").disabled(saving).on_click(move |_, window, cx| discards.close(window, cx)))
        .child(Button::new("stop").variant(Variant::Primary).label("Stop and attach").loading(saving).on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))));
    vec![div().flex().flex_col().gap(px(12.)).child(row).child(buttons).into_any_element()]
}

#[cfg(test)]
mod tests {
    use ade_host::media::{Permission, WindowSource};
    use gpui_kit::{TestAppContext, VisualTestContext};

    use super::super::stage::{Stage, press, says, stage, wait};
    use super::*;

    #[test]
    fn a_duration_reads_as_a_clock() {
        assert_eq!([duration(0), duration(65), duration(3665)], ["0:00", "1:05", "1:01:05"]);
        assert_eq!((record_title(true), record_title(false)), ("Record a window or device", "Record a window"));
    }

    /// The dialog without its look at the real windows of this computer.
    fn shown(mode: Option<Mode>, cx: &mut TestAppContext) -> (Stage, Entity<Capture>, &mut VisualTestContext) {
        let (stage, cx) = stage(cx, Vec::new(), |_, _| {}, |_, _| None);
        let copy = if mode.is_some() { WINDOW } else { recording_copy(false) };
        let view = cx.update(|window, cx| open(mode, copy, Rc::new(|_, _, _, _| ()), window, cx));
        (stage, view, cx)
    }

    fn windows(names: &[&str]) -> MediaSources {
        let window = |(at, name): (usize, &&str)| WindowSource { id: at as u32 + 1, app: name.to_string(), title: String::new(), label: name.to_string() };
        MediaSources { windows: names.iter().enumerate().map(window).collect(), devices: Vec::new(), notes: Vec::new() }
    }

    fn change(view: &Entity<Capture>, cx: &mut VisualTestContext, change: impl FnOnce(&mut Capture)) {
        view.update(cx, |view, cx| {
            change(view);
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_capture_lists_its_sources_or_says_what_is_missing(cx: &mut TestAppContext) {
        let (_stage, view, cx) = shown(Some(Mode::Window), cx);
        assert!(says("Attach a window snapshot", cx) && says("Loading windows…", cx));
        change(&view, cx, |view| view.sources.listed = Some(Ok(windows(&[]))));
        assert!(says("No other windows are available.", cx) && !says("Loading windows…", cx));
        let refused = MediaPermissions { screen_recording: Permission::Denied, accessibility: Permission::Granted, microphone: None, full_disk_access: None };
        change(&view, cx, |view| {
            view.sources.listed = Some(Ok(windows(&["Notes", "Safari"])));
            view.sources.permissions = Some(refused);
        });
        assert!(says("Notes", cx) && says("Safari", cx) && says("Open settings", cx));
        change(&view, cx, |view| view.sources.listed = Some(Err("The list failed.".into())));
        assert!(says("The list failed.", cx) && !says("Notes", cx));
    }

    #[gpui_kit::test]
    fn a_recording_shows_its_time_and_cannot_be_left_while_it_is_saved(cx: &mut TestAppContext) {
        let (_stage, view, cx) = shown(None, cx);
        let info = RecordingInfo { id: "r".into(), name: "Notes".into(), limit_seconds: 180 };
        change(&view, cx, |view| view.doing = Doing::Saving { info: info.clone(), elapsed: 65 });
        assert!(says("Saving the recording…", cx) && says("1:05 / 3:00", cx));
        cx.simulate_keystrokes("escape");
        assert!(says("Saving the recording…", cx));
        // A recording that ran past its limit shows the limit.
        change(&view, cx, |view| view.doing = Doing::Saving { info, elapsed: 500 });
        assert!(says("3:00 / 3:00", cx));
        change(&view, cx, |view| view.doing = Doing::Choosing);
        press("Close dialog", cx);
        wait(cx, 500);
        assert!(!says("Record a window", cx));
    }
}
