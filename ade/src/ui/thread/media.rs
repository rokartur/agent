//! An attachment as the thread shows it (`media-view.tsx`, `audio-player.tsx` and the models of `media.ts`): a picture
//! opens in a viewer with zoom, a recording and a video play in place, any other file is a chip with its name. Each has the same
//! context menu: copy, open, save.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Div, ElementId, Entity, FocusHandle, Image, ImageFormat, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, Pixels, Point, Role, ScrollEvent, ScrollHandle, SharedString, Size, Stateful, Subscription, Task, Window, canvas, div, img, point, px, size,
};

use crate::host;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::avif;
use crate::ui::files::{self, Heard};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size as ButtonSize, Variant};
use crate::ui::kit::context_menu;
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::menu::{Item, Items};
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;
use crate::ui::voice::sound::{self, Sound};

/// The bars of a waveform.
const BARS: usize = 48;
/// How long a line under an attachment stands after one of its actions.
const NOTICE: Duration = Duration::from_secs(4);
const FRAME: Duration = Duration::from_millis(33);
/// The zoom levels of the viewer: 1 fits the picture into the window.
const ZOOM_LEVELS: [f32; 7] = [1., 1.5, 2., 3., 4., 6., 8.];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Audio,
    Video,
    Text,
    File,
}

pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The extension in lower case, without the dot; empty for none and for a dot file.
fn extension(name: &str) -> String {
    base_name(name).rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

pub fn kind(name: &str) -> Kind {
    match extension(name).as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "bmp" | "heic" | "heif" | "tif" | "tiff" => Kind::Image,
        "wav" | "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" => Kind::Audio,
        "mp4" | "m4v" | "mov" | "webm" | "mkv" => Kind::Video,
        "md" | "txt" | "log" | "json" | "csv" => Kind::Text,
        _ => Kind::File,
    }
}

/// Whether the web drew this picture. A HEIC or TIFF photo is a file with a name, not a broken thumbnail.
fn decodable(name: &str) -> bool {
    matches!(extension(name).as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "bmp")
}

/// The picture of a base64 `data:` address; like `decoded` a call for a background thread.
fn picture_of(url: &str) -> Option<Arc<Image>> {
    let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    decoded(mime, data)
}

fn decoded(mime: &str, data: &str) -> Option<Arc<Image>> {
    let bytes = base64::prelude::BASE64_STANDARD.decode(data).ok()?;
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/bmp" => ImageFormat::Bmp,
        "image/tiff" => ImageFormat::Tiff,
        "image/svg+xml" => ImageFormat::Svg,
        avif::MIME => return avif::image(&bytes).map(Arc::new),
        _ => return None,
    };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// `m:ss`, or `h:mm:ss` from an hour on.
fn format_duration(seconds: f64) -> String {
    let whole = if seconds.is_finite() && seconds > 0. { seconds as u64 } else { 0 };
    let (hours, minutes, seconds) = (whole / 3600, whole % 3600 / 60, whole % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The level after `zoom` going in or out; the ends stay where they are.
fn next_zoom(zoom: f32, closer: bool) -> f32 {
    if closer { ZOOM_LEVELS.into_iter().find(|level| *level > zoom).unwrap_or(8.) } else { ZOOM_LEVELS.into_iter().rfind(|level| *level < zoom).unwrap_or(1.) }
}

/// The path from the conversation's folder; None for one outside it.
fn relative_path(path: &str, folder: Option<&str>) -> Option<String> {
    let root = format!("{}/", folder?.replace('\\', "/").trim_end_matches('/'));
    let file = path.replace('\\', "/");
    let drive = root.as_bytes().get(1..3) == Some(b":/") && root.as_bytes()[0].is_ascii_alphabetic();
    let inside = file.starts_with(&root) || drive && file.get(..root.len()).is_some_and(|start| start.eq_ignore_ascii_case(&root));
    let relative = inside.then(|| file[root.len()..].to_string())?;
    (!relative.split('/').any(|part| matches!(part, "" | "." | ".."))).then_some(relative)
}

/// An attachment of a sent prompt, by the path the app's store keeps it at; `roll` moves the thread by the wheel turned
/// over a video.
pub fn attachment(id: impl Into<ElementId>, path: &str, folder: Option<&str>, roll: impl Fn(Pixels, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let (path, relative) = (path.to_string(), relative_path(path, folder));
    window.use_keyed_state(id.into(), cx, move |_, cx| Attachment::new(path, relative, Box::new(roll), cx)).into_any_element()
}

/// A picture an agent sent: a click opens it large.
pub fn picture(id: impl Into<ElementId>, mime: &str, data: &std::rc::Rc<str>, window: &mut Window, cx: &mut App) -> AnyElement {
    // None until it is read, then what came of it.
    let held = window.use_keyed_state(id.into(), cx, |_, cx: &mut Context<Option<Option<Arc<Image>>>>| {
        let (mime, data) = (mime.to_string(), data.to_string());
        let read = cx.background_spawn(async move { decoded(&mime, &data) });
        cx.spawn(async move |held, cx| {
            let image = read.await;
            let _ = held.update(cx, |held, cx| {
                *held = Some(image);
                cx.notify();
            });
        })
        .detach();
        None
    });
    let Some(image) = held.read(cx).clone() else { return div().into_any_element() };
    let Some(image) = image else { return div().flex().child(chip("image.png", None).into_any_element_in(cx)).into_any_element() };
    let fitted = image.clone().use_render_image(window, cx).map(|drawn| {
        let natural = drawn.size(0).map(|side| side.0 as f32);
        let scale = (480. / natural.width).min(360. / natural.height).min(1.);
        natural.map(|side| px(side * scale))
    });
    let shown = image.clone();
    let button = gpui_kit::base::Button::new("picture")
        .accessibility_label("Open image.png")
        .when_some(fitted, |button, fitted| {
            let picture = img(image).w(fitted.width).h(fitted.height).rounded(radius::MD);
            button.child(div().id("image").role(Role::Image).data("tag", "img").data("src", format!("data:{mime};base64,")).child(picture))
        })
        .on_click(move |_, window, cx| view(shown.clone(), "image.png".into(), window, cx));
    // As wide as the picture: a click beside it is not on it. The web's stood on a line of text, whose descent is under it.
    div().flex().items_start().pb(px(6.)).child(button).into_any_element()
}

/// The chip of a file: an icon, its name, and what else it offers.
struct Chip {
    name: SharedString,
    glyph: &'static str,
    children: Vec<AnyElement>,
}

fn chip(name: impl Into<SharedString>, glyph: Option<&'static str>) -> Chip {
    Chip { name: name.into(), glyph: glyph.unwrap_or("file"), children: Vec::new() }
}

impl Chip {
    fn into_any_element_in(self, cx: &App) -> AnyElement {
        let look = look(cx);
        let name = div().id("name").min_w_0().truncate().child(self.name.clone());
        text(div(), 400, 12., 16.)
            .flex()
            .max_w(px(256.))
            .items_center()
            .gap(px(4.))
            .rounded(radius::MD)
            .bg(look.surface_muted)
            .px(px(8.))
            .py(px(4.))
            .text_color(look.text_secondary)
            .child(icon(self.glyph, 14.))
            .child(tip(name, self.name))
            .children(self.children)
            .into_any_element()
    }
}

/// The player of a recording. Its sound is read on the first play, so nothing is loaded for one nobody listens to.
#[derive(Default)]
struct Player {
    state: Playing,
    sound: Option<Box<dyn Sound>>,
    peaks: Vec<f32>,
    duration: f64,
    position: f64,
    claim: Option<u64>,
    task: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Playing {
    #[default]
    Idle,
    Loading,
    Ready,
    Running,
    Paused,
    Error,
}

/// Moves the thread by a turn of the wheel.
type Roll = Box<dyn Fn(Pixels, &mut App)>;

/// A video in its row: a chip until it is played, so that only what plays has a web view.
enum Film {
    Tile,
    Loading,
    Shown(Entity<files::Player>, #[expect(dead_code, reason = "held to hear the player")] [Subscription; 2]),
    /// This window cannot play it.
    Refused,
}

struct Attachment {
    path: String,
    name: SharedString,
    relative: Option<String>,
    preview: Option<Held<Option<Arc<Image>>>>,
    player: Player,
    film: Film,
    roll: Roll,
    notice: Option<(SharedString, Task<()>)>,
    track: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    slider: FocusHandle,
}

impl Attachment {
    fn new(path: String, relative: Option<String>, roll: Roll, cx: &mut Context<Attachment>) -> Attachment {
        let name: SharedString = base_name(&path).to_string().into();
        let preview = decodable(&name).then(|| {
            let asked = path.clone();
            // The preview of a stored attachment never changes, so the answer stays as long as it is held.
            let held = query::query(
                format!("preview/{path}"),
                move |app| {
                    let path = asked.clone();
                    async move { Ok(ade_host::thread::attachment_preview(app.state(), path).await?.as_deref().and_then(picture_of)) }
                },
                cx,
            )
            .fresh_for(query::ALWAYS, cx);
            query::watch(&held, cx).detach();
            held
        });
        let me = Attachment { path, name, relative, preview, player: Player::default(), film: Film::Tile, roll, notice: None, track: Default::default(), slider: cx.focus_handle() };
        cx.on_release(|this, cx| {
            // Only the claim is left to give up: the sound stops with the view.
            if let (Some(claim), Some(window)) = (this.player.claim.take(), cx.active_window()) {
                sound::release(window.window_id(), claim, cx);
            }
        })
        .detach();
        me
    }

    fn image(&self, cx: &App) -> Option<Arc<Image>> {
        self.preview.as_ref()?.data(cx)?.as_ref().clone()
    }

    fn say(&mut self, words: impl Into<SharedString>, cx: &mut Context<Attachment>) {
        let words = words.into();
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        });
        self.notice = (!words.is_empty()).then_some((words, ends));
        cx.notify();
    }

    /// Shows what a command of the host answers.
    fn report(&mut self, answer: Task<Result<String, String>>, cx: &mut Context<Attachment>) {
        cx.spawn(async move |this, cx| {
            let words = answer.await.unwrap_or_else(|error| error);
            let _ = this.update(cx, |this, cx| this.say(words, cx));
        })
        .detach();
    }

    fn open(&mut self, cx: &mut Context<Attachment>) {
        let path = self.path.clone();
        let answer = host::call(move |app| async move { ade_host::media::media_open(app.state(), path).await.map(|()| String::new()) }, cx);
        self.report(answer, cx);
    }

    fn menu(me: &Entity<Attachment>, mut items: Items, cx: &App) -> Items {
        let this = me.read(cx);
        let on = |act: fn(&mut Attachment, &mut Context<Attachment>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| me.update(cx, act)
        };
        if decodable(&this.name) {
            let image = this.image(cx).is_some();
            items = items.item(Item::new("Copy image").disabled(!image).on_select(on(|this, cx| {
                if let Some(image) = this.image(cx) {
                    crate::clipboard::copy_image(&image, cx);
                    this.say("Copied the image.", cx);
                }
            })));
        }
        items = items.item(Item::new("Copy full path").on_select(on(|this, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(this.path.clone()));
            this.say("Copied the path.", cx);
        })));
        if this.relative.is_some() {
            items = items.item(Item::new("Copy relative path").on_select(on(|this, cx| {
                if let Some(relative) = this.relative.clone() {
                    cx.write_to_clipboard(ClipboardItem::new_string(relative));
                    this.say("Copied the relative path.", cx);
                }
            })));
        }
        items.item(Item::new("Open").on_select(on(Attachment::open))).item(Item::new("Save to Downloads").on_select(on(|this, cx| {
            let path = this.path.clone();
            let answer = host::call(move |app| async move { ade_host::media::media_save(app.state(), path).await.map(|saved| format!("Saved to {saved}")) }, cx);
            this.report(answer, cx);
        })))
    }

    // The player.

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Attachment>) {
        match self.player.state {
            Playing::Loading => {}
            Playing::Running => self.pause(cx),
            Playing::Ready | Playing::Paused => self.play(self.player.position, window, cx),
            Playing::Idle | Playing::Error => self.load(window, cx),
        }
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Attachment>) {
        self.player.state = Playing::Loading;
        let path = self.path.clone();
        let read = host::call(
            move |app| async move {
                let bytes = ade_host::media::media_attachment(app.state(), path.clone()).await?;
                let peaks = sound::samples(Path::new(&path)).map(|samples| sound::peaks(&samples, BARS)).unwrap_or_default();
                Ok::<_, String>((bytes, peaks))
            },
            cx,
        );
        self.player.task = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let opened = read.ok().and_then(|(bytes, peaks)| Some((sound::open(&bytes)?, peaks)));
                let Some((sound, peaks)) = opened else {
                    this.player.state = Playing::Error;
                    return cx.notify();
                };
                (this.player.duration, this.player.peaks) = (sound.duration(), peaks);
                this.player.sound = Some(sound);
                this.play(0., window, cx);
            });
        }));
        cx.notify();
    }

    /// Whatever else sounds in the window pauses.
    fn claim(&mut self, window: &mut Window, cx: &mut Context<Attachment>) {
        let me = cx.weak_entity();
        self.release(window, cx);
        self.player.claim = Some(sound::claim(
            window.window_handle().window_id(),
            move |cx| {
                let me = me.clone();
                cx.defer(move |cx| drop(me.update(cx, |this, cx| this.pause(cx))));
            },
            cx,
        ));
    }

    fn play(&mut self, from: f64, window: &mut Window, cx: &mut Context<Attachment>) {
        self.claim(window, cx);
        let Some(sound) = &mut self.player.sound else { return };
        if !sound.play(from) {
            self.player.state = Playing::Error;
            return cx.notify();
        }
        (self.player.state, self.player.position) = (Playing::Running, from);
        self.player.task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let plays = this.update_in(cx, |this, window, cx| {
                    let Some(sound) = this.player.sound.as_ref().filter(|_| this.player.state == Playing::Running) else { return false };
                    let plays = sound.is_playing();
                    this.player.position = if plays { sound.position() } else { 0. };
                    if !plays {
                        this.player.state = Playing::Ready;
                        this.release(window, cx);
                    }
                    cx.notify();
                    plays
                });
                if plays.ok() != Some(true) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn release(&mut self, window: &Window, cx: &mut Context<Attachment>) {
        if let Some(claim) = self.player.claim.take() {
            sound::release(window.window_handle().window_id(), claim, cx);
        }
    }

    fn pause(&mut self, cx: &mut Context<Attachment>) {
        if let Film::Shown(film, _) = &self.film {
            film.read(cx).pause(cx);
        }
        if let Some(sound) = self.player.sound.as_mut().filter(|_| self.player.state == Playing::Running) {
            sound.pause();
            self.player.position = sound.position();
            self.player.state = Playing::Paused;
            cx.notify();
        }
    }

    fn seek(&mut self, to: f64, window: &mut Window, cx: &mut Context<Attachment>) {
        let to = to.clamp(0., self.player.duration);
        match self.player.state {
            Playing::Running => self.play(to, window, cx),
            Playing::Ready | Playing::Paused => {
                (self.player.state, self.player.position) = (Playing::Paused, to);
                cx.notify();
            }
            _ => {}
        }
    }

    fn slide(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Attachment>) {
        let to = match event.keystroke.key.as_str() {
            "left" => self.player.position - 5.,
            "right" => self.player.position + 5.,
            "home" => 0.,
            "end" => self.player.duration,
            _ => return,
        };
        if self.player.duration > 0. {
            cx.stop_propagation();
            self.seek(to, window, cx);
        }
    }

    fn draw_player(&self, cx: &mut Context<Attachment>) -> AnyElement {
        let player = &self.player;
        let (loading, playing, loaded) = (player.state == Playing::Loading, player.state == Playing::Running, player.duration > 0.);
        let look = look(cx);
        let (foreground, secondary, surface, raised) = (look.foreground, look.text_secondary, look.surface, look.surface_raised);
        let played = if loaded { player.position / player.duration } else { 0. };
        let glyph = if loading { spinner(px(16.), foreground).into_any_element() } else { icon(if playing { "pause" } else { "play" }, 16.).into_any_element() };
        let toggle = gpui_kit::base::Button::new("toggle")
            .accessibility_label(format!("{} {}", if playing { "Pause" } else { "Play" }, self.name))
            .disabled(loading)
            .flex()
            .flex_none()
            .size(px(28.))
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(surface)
            .text_color(foreground)
            .when(loading, |button| button.opacity(0.6))
            .when(!loading, |button| button.hover(move |button| button.bg(raised)))
            .child(glyph)
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)));
        let bars = (0..BARS).map(|ix| {
            let peak = player.peaks.get(ix).copied().unwrap_or_default();
            let lit = loaded && (ix as f64) / (BARS as f64) < played;
            div().min_w(px(1.)).flex_1().rounded_full().h(px(24. * (14. + 86. * peak).round() / 100.)).bg(if lit { foreground } else { fade(secondary, 0.4) })
        });
        let measured = self.track.clone();
        let track = self.track.clone();
        let slider = div()
            .id("position")
            // Home and End are its own, not the thread's.
            .key_context("Slider")
            .track_focus(&self.slider)
            .tab_index(0)
            .role(Role::Slider)
            .aria_label(format!("Position in {}", self.name))
            .aria_numeric_value(player.position.round())
            .aria_value(format!("{} of {}", format_duration(player.position), format_duration(player.duration)))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(player.duration.round())
            .aria_disabled(!loaded)
            .relative()
            .flex()
            .h(px(24.))
            .min_w_0()
            .flex_1()
            .items_center()
            .gap(px(1.))
            .when(loaded, |slider| slider.cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let bounds = track.get();
                    if this.player.duration > 0. && bounds.size.width > px(0.) {
                        this.seek(f64::from((event.position.x - bounds.left()) / bounds.size.width) * this.player.duration, window, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(Self::slide))
            .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .children(bars);
        let time = if loaded { format!("{} / {}", format_duration(player.position), format_duration(player.duration)) } else { "–:––".into() };
        let name = div().id("name").truncate().text_color(secondary).child(self.name.clone());
        text(div(), 400, 12., 16.)
            .id("audio")
            .role(Role::Group)
            .aria_label(format!("Audio {}", self.name))
            .flex()
            .flex_col()
            .w(px(288.))
            .max_w_full()
            .gap(px(4.))
            .rounded(radius::XL)
            .bg(look.surface_muted)
            .px(px(10.))
            .py(px(8.))
            .text_color(foreground)
            .child(tip(name, self.name.clone()))
            .child(div().flex().items_center().gap(px(8.)).child(toggle).child(slider).child(div().flex_none().text_color(secondary).font_features(tabular()).child(time)))
            .when(player.state == Playing::Error, |face| face.child(div().id("error").role(Role::Alert).child("This audio could not be played.")))
            .into_any_element()
    }

    fn show_film(&mut self, window: &mut Window, cx: &mut Context<Attachment>) {
        self.film = Film::Loading;
        let path = self.path.clone();
        let read = host::call(move |app| async move { ade_host::media::media_attachment(app.state(), path).await }, cx);
        self.player.task = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.film = match read {
                    Ok(bytes) => {
                        let film = cx.new(|cx| files::Player::inline(&this.name, files::mime(&this.name), Arc::new(bytes), cx));
                        let held = [cx.observe(&film, |_, _, cx| cx.notify()), cx.subscribe_in(&film, window, Self::heard)];
                        Film::Shown(film, held)
                    }
                    Err(_) => Film::Refused,
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn heard(&mut self, _: &Entity<files::Player>, heard: &Heard, window: &mut Window, cx: &mut Context<Attachment>) {
        match heard {
            Heard::Plays => self.claim(window, cx),
            Heard::Rests => self.release(window, cx),
            Heard::Rolled(by) => (self.roll)(px(*by), cx),
            Heard::Failed => {
                self.release(window, cx);
                self.film = Film::Refused;
                cx.notify();
            }
        }
    }

    fn draw_video(&self, cx: &mut Context<Attachment>) -> AnyElement {
        if let Film::Shown(film, _) = &self.film {
            let (width, height) = film.read(cx).room(480., 360.);
            let shown = div().id("film").data("tag", "video").role(Role::Video).aria_label(self.name.clone()).w(px(width)).max_w_full();
            return shown.aspect_ratio(width / height).child(film.clone()).into_any_element();
        }
        let mut chip = chip(self.name.clone(), Some("clapperboard"));
        let button = |label: &'static str| Button::new("video").variant(Variant::Ghost).size_of(ButtonSize::Sm).label(label);
        if matches!(self.film, Film::Refused) {
            chip.children.push(div().id("state").role(Role::Status).flex_none().child("cannot be played here").into_any_element());
            chip.children.push(button("Open").on_click(cx.listener(|this, _, _, cx| this.open(cx))).into_any_element());
        } else {
            let loading = matches!(self.film, Film::Loading);
            chip.children.push(button("Play").loading(loading).on_click(cx.listener(|this, _, window, cx| this.show_film(window, cx))).into_any_element());
        }
        chip.into_any_element_in(cx)
    }
}

impl Render for Attachment {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Attachment>) -> impl IntoElement {
        let me = cx.entity();
        let view = if let Some(image) = self.image(cx) {
            let (shown, name) = (image.clone(), self.name.clone());
            let thumb = gpui_kit::base::Button::new("thumb")
                .accessibility_label(format!("Open {name}"))
                .child(named(&name, &image, window, cx).child(img(image).size(px(64.)).rounded(radius::LG).object_fit(ObjectFit::Cover)));
            thumb.on_click(move |_, window, cx| self::view(shown.clone(), name.clone(), window, cx)).into_any_element()
        } else {
            match kind(&self.name) {
                Kind::Audio => self.draw_player(cx),
                Kind::Video => self.draw_video(cx),
                _ => {
                    // The chip of a plain file opens its menu on a click too.
                    let me = me.clone();
                    let chip = chip(self.name.clone(), None).into_any_element_in(cx);
                    let named = SharedString::from(format!("{} attachment", self.name));
                    let open = move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let me = me.clone();
                        context_menu::open_named(event.position(), Some(named.clone()), move |items, _, cx| Attachment::menu(&me, items, cx), window, cx);
                    };
                    div().id("file").child(chip).on_click(open).into_any_element()
                }
            }
        };
        let notice = self.notice.as_ref().map(|(words, _)| text(div(), 400, 12., 16.).id("notice").role(Role::Status).text_color(look(cx).text_secondary).child(words.clone()));
        let body = div().id("attachment").role(Role::Group).aria_label(format!("{} attachment", self.name)).flex().max_w_full().flex_col().items_end().gap(px(4.)).child(view).children(notice);
        context_menu::named_context_menu(body, Some(format!("{} attachment", self.name).into()), move |items, _, cx| Attachment::menu(&me, items, cx))
    }
}

/// A picture a screen reader names, and the end to end tests ask for its own size.
fn named(name: &SharedString, image: &Arc<Image>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let natural = image.clone().use_render_image(window, cx).map(|drawn| drawn.size(0).width.0);
    // The page had it as a data URL, of which the tests ask the kind.
    div()
        .id("shown")
        .data("src", format_args!("data:{};base64,", image.format().mime_type()))
        .role(Role::Image)
        .aria_label(name.clone())
        .when_some(natural, |shown, width| shown.data("natural-width", width))
}

/// Opens a picture over the window: fitted at first, up to eight times larger with `+`, back with `-` and `0`.
pub fn view(image: Arc<Image>, name: SharedString, window: &mut Window, cx: &mut App) {
    let area = window.viewport_size();
    let viewer = cx.new(|cx| Lightbox { image, name: name.clone(), zoom: 1., scroll: ScrollHandle::new(), drag: None, moved: false, notice: None, area, focus: cx.focus_handle() });
    let (title, named) = (name.clone(), name.clone());
    Dialog::new(move |handle, _, _| {
        let (keys, body) = (viewer.clone(), viewer.clone());
        // On the dialog itself, so the keys zoom wherever its focus is.
        div()
            .flex()
            .flex_col()
            .size_full()
            .on_key_down(move |event, _, cx| keys.update(cx, |viewer, cx| viewer.key(event, cx)))
            .child(Header::new(handle).title(title.clone()))
            .child(dialog::body().flex_1().min_h_0().child(body))
    })
    .name(named)
    .w(area.width * 0.96)
    .max_w(area.width * 0.96)
    .h(area.height * 0.94)
    .open(window, cx);
}

struct Lightbox {
    image: Arc<Image>,
    name: SharedString,
    zoom: f32,
    scroll: ScrollHandle,
    /// Where the press and the view were when a drag began.
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    moved: bool,
    notice: Option<(SharedString, Task<()>)>,
    /// The window's size the picture was fitted to; another one fits it again.
    area: Size<Pixels>,
    focus: FocusHandle,
}

impl Lightbox {
    /// Zooms and keeps the place under `at`, or in the middle, where it is.
    fn zoom_to(&mut self, zoom: f32, at: Option<Point<Pixels>>, cx: &mut Context<Lightbox>) {
        let next = zoom.clamp(1., 8.);
        if next == self.zoom {
            return;
        }
        let bounds = self.scroll.bounds();
        let from = at.map_or(point(bounds.size.width / 2., bounds.size.height / 2.), |at| at - bounds.origin);
        let offset = self.scroll.offset();
        let moved = |offset: Pixels, from: Pixels| (from - (from - offset) * (next / self.zoom)).min(px(0.));
        self.scroll.set_offset(point(moved(offset.x, from.x), moved(offset.y, from.y)));
        self.zoom = next;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Lightbox>) {
        let key = &event.keystroke;
        if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
            return;
        }
        let next = match key.key.as_str() {
            "+" | "=" => next_zoom(self.zoom, true),
            "-" => next_zoom(self.zoom, false),
            "0" => 1.,
            _ => return,
        };
        cx.stop_propagation();
        self.zoom_to(next, None, cx);
    }

    fn copy(&mut self, cx: &mut Context<Lightbox>) {
        crate::clipboard::copy_image(&self.image, cx);
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        });
        self.notice = Some(("Copied the image.".into(), ends));
        cx.notify();
    }

    fn draw_bar(&self, cx: &mut Context<Lightbox>) -> impl IntoElement {
        let zoom = self.zoom;
        let look = look(cx);
        let (muted, foreground, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
        let step = |id: &'static str, name: &'static str, hint: &'static str, closer: bool, cx: &mut Context<Lightbox>| {
            let next = next_zoom(zoom, closer);
            let button = gpui_kit::base::Button::new(id)
                .accessibility_label(name)
                .disabled(next == zoom)
                .flex()
                .size(px(28.))
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .text_color(secondary)
                .when(next == zoom, |button| button.opacity(0.4))
                .hover(move |button| button.bg(muted).text_color(foreground))
                .child(icon(id, 16.))
                .on_click(cx.listener(move |this, _, _, cx| this.zoom_to(next, None, cx)));
            tip(button, hint.into())
        };
        let ghost = |id: &'static str, label: &'static str| Button::new(id).variant(Variant::Ghost).size_of(ButtonSize::Sm).label(label);
        text(div(), 400, 12., 16.)
            .id("viewer-bar")
            .role(Role::Toolbar)
            .aria_label("Image viewer")
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(secondary)
            .child(step("zoom-out", "Zoom out", "Zoom out (-)", false, cx))
            .child(div().id("zoom").role(Role::Status).w(px(48.)).text_center().font_features(tabular()).child(format!("{}%", (zoom * 100.).round())))
            .child(step("zoom-in", "Zoom in", "Zoom in (+)", true, cx))
            .child(ghost("fit", "Fit").disabled(zoom == 1.).on_click(cx.listener(|this, _, _, cx| this.zoom_to(1., None, cx))))
            .child(ghost("copy", "Copy image").on_click(cx.listener(|this, _, _, cx| this.copy(cx))))
    }
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Lightbox>) -> impl IntoElement {
        let area = window.viewport_size();
        if area != self.area {
            (self.area, self.zoom) = (area, 1.);
        }
        let most = size(area.width * 0.92, area.height * 0.76);
        let natural = self.image.clone().use_render_image(window, cx).map(|drawn| drawn.size(0).map(|side| px(side.0 as f32)));
        let shown = natural.map(|natural| {
            let scale = (most.width / natural.width).min(most.height / natural.height).min(1.) * self.zoom;
            natural.map(|side| side * scale)
        });
        let across = natural.map(|natural| f32::from(natural.width)).unwrap_or_default();
        let zoomed = self.zoom > 1. && shown.is_some();
        let secondary = look(cx).text_secondary;
        let cursor = match (zoomed, self.drag.is_some()) {
            (false, _) => CursorStyle::PointingHand,
            (_, true) => CursorStyle::ClosedHand,
            _ => CursorStyle::OpenHand,
        };
        let frame = shown.map(|shown| {
            div()
                .id("picture")
                .track_focus(&self.focus)
                .tab_index(0)
                .role(Role::Region)
                .aria_label(format!("{}, zoomable image", self.name))
                .track_scroll(&self.scroll)
                .overflow_scroll()
                .w(shown.width.min(most.width))
                .h(shown.height.min(most.height))
                .rounded(radius::MD)
                .cursor(cursor)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.moved = false;
                        this.focus.focus(window, cx);
                        if this.zoom > 1. {
                            this.drag = Some((event.position, this.scroll.offset()));
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    let Some((from, offset)) = this.drag else { return };
                    if !event.dragging() {
                        this.drag = None;
                        return cx.notify();
                    }
                    let by = event.position - from;
                    this.moved |= by.magnitude() > 4.;
                    let least = -this.scroll.max_offset();
                    this.scroll.set_offset(point((offset.x + by.x).clamp(least.x, px(0.)), (offset.y + by.y).clamp(least.y, px(0.))));
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.drag = None;
                        cx.notify();
                    }),
                )
                .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                    if event.modifiers.control {
                        cx.stop_propagation();
                        let by = event.delta.pixel_delta(window.line_height()).y;
                        this.zoom_to(this.zoom * (f32::from(by) / 100.).exp(), Some(event.position), cx);
                    }
                }))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if this.moved || event.click_count() > 1 {
                        return;
                    }
                    let at = matches!(event, ClickEvent::Mouse(_)).then(|| event.position());
                    this.zoom_to(if this.zoom > 1. { 1. } else { 2. }, at, cx);
                }))
                .child(
                    div()
                        .id("image")
                        .role(Role::Image)
                        .aria_label(self.name.clone())
                        .data("natural-width", across)
                        .flex_none()
                        .w(shown.width)
                        .h(shown.height)
                        .child(img(self.image.clone()).size_full()),
                )
        });
        let notice = self.notice.as_ref().map(|(words, _)| text(div(), 400, 12., 16.).id("notice").role(Role::Status).text_color(secondary).child(words.clone()));
        div().flex().flex_col().size_full().items_center().justify_center().gap(px(8.)).child(self.draw_bar(cx)).children(notice).children(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_extension() {
        assert_eq!(
            ["a.PNG", "x/b.heic", "c.wav", "d.mov", "e.json", "f", ".env", "g.rs"].map(kind),
            [Kind::Image, Kind::Image, Kind::Audio, Kind::Video, Kind::Text, Kind::File, Kind::File, Kind::File]
        );
        assert_eq!(["a.png", "b.heic", "c.svg", "d.webp", "e.avif", "f.tiff"].map(decodable), [true, false, false, true, true, false]);
    }

    #[test]
    fn an_avif_is_a_picture_of_the_thread() {
        let avif = base64::prelude::BASE64_STANDARD.encode(include_bytes!("../../../tests/fixtures/fields.avif"));
        assert_eq!(picture_of(&format!("data:image/avif;base64,{avif}")).unwrap().format(), ImageFormat::Png);
        assert!(decoded("image/avif", "AAAA").is_none());
        assert!(decoded("image/heic", "AAAA").is_none());
    }

    #[test]
    fn a_length_reads_in_minutes_and_hours() {
        assert_eq!([0., 9.9, 61., 3_725., f64::NAN, -4.].map(format_duration), ["0:00", "0:09", "1:01", "1:02:05", "0:00", "0:00"]);
    }

    #[test]
    fn zoom_steps_through_its_levels() {
        assert_eq!([(1., true), (1.7, true), (8., true), (1., false), (1.7, false), (8., false)].map(|(zoom, closer)| next_zoom(zoom, closer)), [1.5, 2., 8., 1., 1.5, 6.]);
    }

    #[test]
    fn a_path_is_relative_only_inside_the_folder() {
        assert_eq!(relative_path("/work/a/b.png", Some("/work/")).as_deref(), Some("a/b.png"));
        assert_eq!(relative_path("c:\\Work\\b.png", Some("C:\\work")).as_deref(), Some("b.png"));
        assert_eq!(relative_path("/work/../b.png", Some("/work")), None);
        assert_eq!(relative_path("/worker/b.png", Some("/work")), None);
        assert_eq!(relative_path("/work/b.png", None), None);
    }
}
