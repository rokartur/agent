//! A video of a tab: its pictures one after the other, with the pointer, its clicks and the browser's keys drawn over
//! them, and the row that starts and ends it (`browser-recording.ts`, `browser-recording-bar.tsx`). The encoder is the
//! web engine's: `recorder.html` runs out of sight for as long as a recording does.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, AsyncWindowContext, ClipboardItem, Context, Role, SharedString, Task, Window, div, px};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{self, Native};
use super::keys::Key;
use super::prefs;
use super::views::row;
use crate::i18n::tr;
use crate::look::look;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;

const PAGE: &str = include_str!("recorder.html");
/// A recording ends when its video has this many bytes; the host takes 64 MiB.
const LIMIT: usize = 60 * 1024 * 1024;
/// How long a key stays in the picture.
const KEY_SHOWS: Duration = Duration::from_millis(1200);
/// How long the encoder may take to begin or to end.
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub fps: u32,
    pub cursor: bool,
    pub clicks: bool,
    pub shortcuts: bool,
}

impl Options {
    pub fn get(cx: &App) -> Options {
        let preferences = prefs::get(cx);
        Options { fps: preferences.recording_frame_rate, cursor: preferences.recording_cursor, clicks: preferences.recording_mouse, shortcuts: preferences.recording_keys }
    }
}

/// How the picture names a key the page reported.
pub fn shortcut_label(key: Key, mac: bool) -> String {
    let command = |keys: &str| format!("{}{keys}", if mac { "⌘" } else { "Ctrl+" });
    let shifted = |keys: &str| command(&format!("{}{keys}", if mac { "⇧" } else { "Shift+" }));
    match key {
        Key::Find => command("F"),
        Key::Address => command("L"),
        Key::Reload => command("R"),
        Key::HardReload => shifted("R"),
        Key::ZoomIn => command("+"),
        Key::ZoomOut => command("−"),
        Key::ZoomReset => command("0"),
        Key::Toggle => shifted("J"),
        Key::Back => if mac { "⌘[" } else { "Alt+←" }.into(),
        Key::Forward => if mac { "⌘]" } else { "Alt+→" }.into(),
        Key::FocusNext => "F6".into(),
        Key::FocusPrevious => "Shift+F6".into(),
    }
}

/// What the page with the encoder says.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Said {
    Ready,
    Drawn,
    /// A picture it could not draw; the next one may do.
    Failed {
        error: String,
    },
    Error {
        error: String,
    },
    Data {
        data: String,
    },
    /// What the video begins with, now that its length is known: it takes the place of what it began with.
    Head {
        data: String,
    },
    Ended,
}

/// A recording under way. It ends when this goes.
pub struct Recording {
    stop: async_channel::Sender<()>,
    key: Rc<RefCell<Option<Pressed>>>,
}

/// A shortcut to write on the pictures.
struct Pressed {
    label: String,
    until: Instant,
    shown: bool,
}

impl Recording {
    pub fn stop(&self) {
        let _ = self.stop.try_send(());
    }

    pub fn key(&self, key: Key) {
        *self.key.borrow_mut() = Some(Pressed { label: shortcut_label(key, cfg!(target_os = "macos")), until: Instant::now() + KEY_SHOWS, shown: false });
    }
}

/// Where a finished video goes, and how large it may get.
pub enum Keep {
    Downloads,
    Agent { limit: usize },
}

/// The path of a video that is done, none when it has no picture.
type Video = Task<Result<Option<String>, String>>;

/// Records the tab until it is told to stop, its video is full, or its page stops answering. `progress` hears of every
/// picture: how many there are and since when. The task has the video's path, none when there was no picture.
pub fn record(
    native: Native,
    options: Options,
    keep: Keep,
    mut progress: impl FnMut(usize, Duration, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Result<(Recording, Video), String> {
    let (say, said) = async_channel::unbounded::<String>();
    let page = crate::pages::helper(PAGE, say, window, cx)?;
    let (stop, stopped) = async_channel::bounded::<()>(1);
    let key: Rc<RefCell<Option<Pressed>>> = Rc::default();
    let recording = Recording { stop, key: key.clone() };
    let limit = match keep {
        Keep::Downloads => LIMIT,
        Keep::Agent { limit } => limit,
    };
    let task = window.spawn(cx, async move |cx| {
        let mut video = Vec::new();
        let made = Maker { native: &native, options, said, stopped, key, limit }.run(&page, &mut video, &mut progress, cx).await;
        // The page with the encoder goes before the video is written.
        let _ = cx.update(|_, _| drop(page));
        if made? == 0 {
            return Ok(None);
        }
        if video.is_empty() {
            return Err("The browser produced no video data.".into());
        }
        let saving = cx.update(|_, cx| native.save(video, matches!(keep, Keep::Agent { .. }), cx)).map_err(|error| error.to_string())?;
        saving.await.map(Some)
    });
    Ok((recording, task))
}

/// Whichever ends first; `one` when both did.
async fn first<T>(one: impl Future<Output = T>, other: impl Future<Output = T>) -> T {
    let (mut one, mut other) = (std::pin::pin!(one), std::pin::pin!(other));
    std::future::poll_fn(|cx| match one.as_mut().poll(cx) {
        std::task::Poll::Pending => other.as_mut().poll(cx),
        ready => ready,
    })
    .await
}

struct Maker<'a> {
    native: &'a Native,
    options: Options,
    said: async_channel::Receiver<String>,
    stopped: async_channel::Receiver<()>,
    key: Rc<RefCell<Option<Pressed>>>,
    limit: usize,
}

type Page = gpui_kit::Entity<gpui_webview::WebView>;

fn run_script(page: &Page, script: String, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|_, cx| {
        if let Err(error) = page.read(cx).raw().evaluate_script(&script) {
            eprintln!("ade: a recording's encoder: {error}");
        }
    });
}

impl Maker<'_> {
    /// The next thing the page says, with its video put in `video` as it comes.
    async fn hear(&self, video: &mut Vec<u8>, cx: &mut AsyncWindowContext) -> Result<Said, String> {
        loop {
            let patience = cx.background_executor().timer(PATIENCE);
            let line = first(async { self.said.recv().await.ok() }, async {
                patience.await;
                None
            })
            .await
            .ok_or("Video encoding failed.")?;
            match serde_json::from_str(&line).map_err(|error| error.to_string())? {
                Said::Data { data } => video.extend(STANDARD.decode(data).map_err(|error| error.to_string())?),
                Said::Head { data } => {
                    let head = STANDARD.decode(data).map_err(|error| error.to_string())?;
                    video[..head.len()].copy_from_slice(&head);
                }
                Said::Error { error } => return Err(error),
                said => return Ok(said),
            }
        }
    }

    /// One picture. One request at a time: pictures never wait in line behind a busy tab.
    async fn picture(&self, page: &Page, video: &mut Vec<u8>, cx: &mut AsyncWindowContext) -> Result<(), String> {
        let tracks = self.options.cursor || self.options.clicks;
        let asked = cx.update(|_, cx| (self.native.capture(cx), tracks.then(|| self.native.pointer(true, cx)))).map_err(|error| error.to_string())?;
        // Both are under way already.
        let shot = asked.0.await;
        let point = match asked.1 {
            Some(point) => point.await.unwrap_or(Value::Null),
            None => Value::Null,
        };
        // As a click, it is on one picture at least, however late that one comes.
        let label = self.key.borrow_mut().as_mut().filter(|key| !key.shown || Instant::now() < key.until).map_or_else(String::new, |key| {
            key.shown = true;
            key.label.clone()
        });
        let options = json!({ "fps": self.options.fps, "cursor": self.options.cursor, "clicks": self.options.clicks, "shortcuts": self.options.shortcuts });
        run_script(page, format!("frame(\"{}\", {point}, {}, {options})", STANDARD.encode(&shot?.data), json!(label)), cx);
        match self.hear(video, cx).await? {
            Said::Failed { error } => Err(error),
            _ => Ok(()),
        }
    }

    /// Takes pictures until the end and has the page finish the video. Says how many there were.
    async fn run(&self, page: &Page, video: &mut Vec<u8>, progress: &mut impl FnMut(usize, Duration, &mut Window, &mut App), cx: &mut AsyncWindowContext) -> Result<usize, String> {
        self.hear(video, cx).await?;
        let (mut frames, mut failures, mut started) = (0, 0, Instant::now());
        let mut failed = None;
        let ended = || !self.stopped.is_empty() || self.stopped.is_closed();
        while !ended() && video.len() < self.limit {
            let before = Instant::now();
            match self.picture(page, video, cx).await {
                Ok(()) => {
                    if frames == 0 {
                        started = Instant::now();
                    }
                    (frames, failures) = (frames + 1, 0);
                    if cx.update(|window, cx| progress(frames, started.elapsed(), window, cx)).is_err() {
                        break;
                    }
                }
                Err(error) if frames == 0 => {
                    failed = Some(error);
                    break;
                }
                Err(_) => {
                    failures += 1;
                    if failures >= 3 {
                        break;
                    }
                }
            }
            let rest = Duration::from_secs_f64(1. / f64::from(self.options.fps.max(1))).saturating_sub(before.elapsed());
            let rest = cx.background_executor().timer(rest);
            let stopped = async {
                let _ = self.stopped.recv().await;
                true
            };
            let rested = async {
                rest.await;
                false
            };
            if first(stopped, rested).await {
                break;
            }
        }
        if self.options.cursor || self.options.clicks {
            let _ = cx.update(|_, cx| self.native.pointer(false, cx).detach());
        }
        if let Some(error) = failed {
            // A tab that was told to stop before its first picture has nothing to complain of.
            return if ended() { Ok(0) } else { Err(error) };
        }
        run_script(page, "halt(false)".into(), cx);
        while !matches!(self.hear(video, cx).await?, Said::Ended) {}
        Ok(frames)
    }
}

type Fail = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The row that records the tab in front.
pub struct Bar {
    native: Native,
    open: bool,
    /// The tab shows a page and is in front.
    active: bool,
    recording: Option<Recording>,
    progress: Option<(usize, u64)>,
    saving: bool,
    saved: Option<String>,
    copied: bool,
    fail: Fail,
}

impl Bar {
    pub fn new(native: Native, fail: impl Fn(String, &mut Window, &mut App) + 'static) -> Bar {
        Bar { native, open: false, active: false, recording: None, progress: None, saving: false, saved: None, copied: false, fail: Rc::new(fail) }
    }

    /// A tab that goes behind another one, or whose page is another one now, ends its recording.
    pub fn follow(&mut self, native: &Native, active: bool, cx: &mut Context<Bar>) {
        if self.native == *native && self.active == active {
            return;
        }
        if let Some(recording) = &self.recording {
            recording.stop();
        }
        (self.native, self.active) = (native.clone(), active);
        cx.notify();
    }

    pub fn show(&mut self, cx: &mut Context<Bar>) {
        self.open = true;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn key(&self, key: Key) {
        if let Some(recording) = &self.recording {
            recording.key(key);
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Bar>) {
        if self.recording.is_some() || !self.active {
            return;
        }
        let bar = cx.weak_entity();
        let heard = bar.clone();
        let progress = move |frames: usize, since: Duration, _: &mut Window, cx: &mut App| {
            let _ = heard.update(cx, |bar, cx| {
                let now = (frames, since.as_secs());
                if bar.progress.is_none_or(|(frames, seconds)| frames == 0 || seconds != now.1) {
                    bar.progress = Some(now);
                    cx.notify();
                }
            });
        };
        let (recording, saved) = match record(self.native.clone(), Options::get(cx), Keep::Downloads, progress, window, cx) {
            Ok(started) => started,
            Err(error) => return (self.fail.clone())(error, window, cx),
        };
        (self.recording, self.progress, self.saved, self.copied) = (Some(recording), Some((0, 0)), None, false);
        cx.notify();
        let fail = self.fail.clone();
        cx.spawn_in(window, async move |_, cx| {
            let saved = saved.await;
            let _ = cx.update(|window, cx| {
                let _ = bar.update(cx, |bar, cx| {
                    (bar.recording, bar.progress, bar.saving) = (None, None, false);
                    if let Ok(Some(path)) = &saved {
                        bar.saved = Some(path.clone());
                    }
                    cx.notify();
                });
                match saved {
                    Ok(Some(_)) => {}
                    Ok(None) => fail(tr("No frames were captured. Nothing was saved.", cx).into(), window, cx),
                    Err(error) => fail(error, window, cx),
                }
            });
        })
        .detach();
    }

    fn reveal(&self, path: String, window: &mut Window, cx: &mut Context<Bar>) {
        let (asked, fail) = (api::reveal(self.native.window.clone(), path, cx), self.fail.clone());
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = asked.await {
                let _ = cx.update(|window, cx| fail(error, window, cx));
            }
        })
        .detach();
    }

    fn running(&self, (frames, seconds): (usize, u64), cx: &mut Context<Bar>) -> [AnyElement; 2] {
        let said = tr(
            match (self.saving, frames) {
                (true, _) => "Saving recording…",
                (_, 0) => "Starting recording…",
                _ => "Recording",
            },
            cx,
        );
        let danger = look(cx).danger;
        let status = div().id("recording").role(Role::Status).flex().items_center().gap(px(8.)).font_features(tabular()).child(div().size(px(8.)).rounded_full().bg(danger)).child(format!(
            "{said} {}:{:02}",
            seconds / 60,
            seconds % 60
        ));
        let stop = Button::new("stop").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Stop recording", cx)).disabled(self.saving).on_click(cx.listener(|bar, _, _, cx| {
            bar.saving = true;
            if let Some(recording) = &bar.recording {
                recording.stop();
            }
            cx.notify();
        }));
        [status.into_any_element(), stop.into_any_element()]
    }

    fn done(&self, path: &str, cx: &mut Context<Bar>) -> [AnyElement; 4] {
        let said: SharedString = format!("{} · {path}", tr("Recording saved", cx)).into();
        let status = tip(div().id("saved").role(Role::Status).flex_1().min_w_0().truncate().child(said), path.to_string().into());
        let button = |id: &'static str, variant, label: &'static str, cx: &App| Button::new(id).variant(variant).size_of(Size::Sm).label(tr(label, cx));
        let (copied, revealed) = (path.to_string(), path.to_string());
        let copy = button("copy", Variant::Secondary, if self.copied { "Copied" } else { "Copy path" }, cx).on_click(cx.listener(move |bar, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            bar.copied = true;
            cx.notify();
        }));
        let show = button("reveal", Variant::Secondary, "Show in folder", cx).on_click(cx.listener(move |bar, _, window, cx| bar.reveal(revealed.clone(), window, cx)));
        let again = button("again", Variant::Ghost, "Record again", cx).on_click(cx.listener(|bar, _, _, cx| {
            bar.saved = None;
            cx.notify();
        }));
        [status.into_any_element(), copy.into_any_element(), show.into_any_element(), again.into_any_element()]
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Bar>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let parts: Vec<AnyElement> = match (self.progress, self.saved.clone()) {
            (Some(progress), _) => self.running(progress, cx).into(),
            (None, Some(path)) => self.done(&path, cx).into(),
            (None, None) => {
                let start = Button::new("start").size_of(Size::Sm).label(tr("Start recording", cx)).disabled(!self.active).on_click(cx.listener(|bar, _, window, cx| bar.start(window, cx)));
                vec![controls(cx), start.into_any_element()]
            }
        };
        let close = self.progress.is_none().then(|| {
            Button::new("close").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Close", cx)).on_click(cx.listener(|bar, _, _, cx| {
                (bar.open, bar.saved) = (false, None);
                cx.notify();
            }))
        });
        let surface = look(cx).surface;
        row(cx).id("tab-recording").role(Role::Group).aria_label(tr("Tab recording", cx)).flex_wrap().bg(surface).children(parts).children(close).into_any_element()
    }
}

/// What a recording shows, kept for this device: in the tab's row and in Settings.
pub fn controls(cx: &mut App) -> AnyElement {
    let options = Options::get(cx);
    let look = look(cx);
    let (border, surface) = (look.border, look.surface);
    let rate = Select::new("fps", tr("Frames per second", cx), options.fps.to_string())
        .options([30, 60].map(|fps: u32| Choice::new(fps.to_string(), format!("{fps} FPS"))))
        .on_change(|value, _, cx| {
            let rate = if value == "60" { 60 } else { 30 };
            prefs::change(cx, |preferences| preferences.recording_frame_rate = rate);
        })
        .native()
        .w(px(67.))
        .h(px(26.))
        .min_h(px(26.))
        .rounded_none()
        .border_color(border)
        .bg(surface)
        .pl(px(8.))
        .pr(px(16.))
        .text_size(px(12.))
        .line_height(px(16.));
    let choice = |id: &'static str, label: &'static str, on: bool, set: fn(&mut prefs::Preferences, bool), cx: &App| {
        let label = tr(label, cx);
        NativeCheck::new(id, label.clone(), on, move |on, _, cx| prefs::change(cx, |preferences| set(preferences, on))).gap(px(4.)).label(label)
    };
    crate::look::text(div(), 400, 12., 16.)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(rate)
        .child(choice("cursor", "Cursor", options.cursor, |preferences, on| preferences.recording_cursor = on, cx))
        .child(choice("clicks", "Clicks", options.clicks, |preferences, on| preferences.recording_mouse = on, cx))
        .child(choice("shortcuts", "Browser shortcuts", options.shortcuts, |preferences, on| preferences.recording_keys = on, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_named_as_the_computer_names_it() {
        assert_eq!([Key::HardReload, Key::Back, Key::ZoomOut].map(|key| shortcut_label(key, true)), ["⌘⇧R", "⌘[", "⌘−"]);
        assert_eq!([Key::HardReload, Key::Back, Key::FocusPrevious].map(|key| shortcut_label(key, false)), ["Ctrl+Shift+R", "Alt+←", "Shift+F6"]);
    }

    #[test]
    fn what_the_encoder_says_reads_back() {
        let read = |line: &str| serde_json::from_str::<Said>(line).unwrap();
        assert!(matches!(read(r#"{"kind":"drawn"}"#), Said::Drawn));
        assert!(matches!(read(r#"{"kind":"data","data":"AAA="}"#), Said::Data { data } if data == "AAA="));
        assert!(matches!(read(r#"{"kind":"failed","error":"no"}"#), Said::Failed { .. }));
    }
}
