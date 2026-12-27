//! The device's live screen: frames drawn as they come, touches and keys sent back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ade_host::devices::model::{DeviceInput, DeviceSummary, StreamEvent};
use ade_host::devices::{device_stream_start, device_stream_stop};
use ade_host::shell::{AppHandle, Channel};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, FocusHandle, Focusable, Global, Image, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, NoAction, Pixels, RenderImage, Role, SharedString, Subscription,
    Task, Window, black, canvas, div, img, px,
};

use super::model::{self, Spot, Typed, gesture, key_input, pasted_text, screen_label, screen_spot};
use crate::host;
use crate::look::{fade, look, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::focus_visible;

const CONTEXT: &str = "DeviceScreen";
/// Typed characters go together once none came for this long.
const PAUSE: Duration = Duration::from_millis(150);
const GAP: f32 = 8.;

struct Bound;

impl Global for Bound {}

/// The keys the window would take before the screen hears them.
fn bind(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let paste = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
    cx.bind_keys([
        KeyBinding::new("tab", NoAction {}, Some(CONTEXT)),
        KeyBinding::new(paste, kit::Paste, Some(CONTEXT)),
        KeyBinding::new("ctrl-v", kit::Paste, Some(CONTEXT)),
        KeyBinding::new("shift-insert", kit::Paste, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Debug, PartialEq)]
enum Status {
    Connecting,
    Live,
    Stalled(SharedString),
    Ended(Option<SharedString>),
}

/// A stream of the host's. Letting it go ends it, which never powers the device off.
struct Stream {
    app: AppHandle,
    held: Rc<RefCell<Held>>,
    _heard: [Task<()>; 2],
}

#[derive(Default)]
struct Held {
    id: Option<u32>,
    stopped: bool,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut held = self.held.borrow_mut();
        held.stopped = true;
        if let Some(id) = held.id.take() {
            device_stream_stop(self.app.clone(), id);
        }
    }
}

type Sent = Rc<dyn Fn(DeviceInput)>;

pub struct Screen {
    thread: String,
    device: DeviceSummary,
    /// What the device takes; `reason` says why it takes no touches.
    pub touch: bool,
    pub text: bool,
    pub reason: Option<SharedString>,
    send: Sent,
    status: Status,
    picture: Option<(Arc<RenderImage>, u32, u32)>,
    stream: Option<Stream>,
    start: Option<(Spot, Instant)>,
    typed: String,
    flush: Option<Task<()>>,
    /// Where the picture was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// The room the panel gives, and the height of the line under the picture.
    room: Rc<Cell<(Pixels, Pixels)>>,
    line: Rc<Cell<Pixels>>,
    focus: FocusHandle,
    _left: Subscription,
    _gone: Subscription,
}

impl Screen {
    pub fn new(thread: String, device: DeviceSummary, send: impl Fn(DeviceInput) + 'static, window: &mut Window, cx: &mut Context<Screen>) -> Screen {
        bind(cx);
        let focus = cx.focus_handle().tab_stop(true);
        let left = cx.on_blur(&focus, window, |this, _, _| this.flush());
        let gone = cx.on_release(|this, cx| {
            if let Some((image, ..)) = this.picture.take() {
                cx.drop_image(image, None);
            }
        });
        Screen {
            thread,
            device,
            touch: false,
            text: false,
            reason: None,
            send: Rc::new(send),
            status: Status::Connecting,
            picture: None,
            stream: None,
            start: None,
            typed: String::new(),
            flush: None,
            place: Rc::default(),
            room: Rc::default(),
            line: Rc::new(Cell::new(px(20.))),
            focus,
            _left: left,
            _gone: gone,
        }
    }

    /// The screen streams only while it shows.
    pub fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Screen>) {
        match (shown, self.stream.is_some()) {
            (true, false) => self.connect(window, cx),
            (false, true) => self.stream = None,
            _ => {}
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Screen>) {
        self.stream = None;
        self.status = Status::Connecting;
        cx.notify();
        let (frames, images) = Channel::pair();
        let (events, said) = Channel::pair();
        let app = host::app(cx);
        let held: Rc<RefCell<Held>> = Rc::default();
        let answer = {
            let (label, thread, of, id) = (host::label(window, cx), self.thread.clone(), self.device.host.clone(), self.device.id.clone());
            host::call(move |app| async move { device_stream_start(app.caller(&label), app, thread, of, id, frames, events).await }, cx)
        };
        cx.spawn({
            let (held, app) = (held.clone(), app.clone());
            async move |this, cx| match answer.await {
                Ok(id) => {
                    let mut held = held.borrow_mut();
                    if held.stopped { device_stream_stop(app, id) } else { held.id = Some(id) }
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if !held.borrow().stopped {
                            this.say(Status::Ended(Some(error.into())), cx);
                        }
                    });
                }
            }
        })
        .detach();
        let renderer = cx.svg_renderer();
        let drawn = cx.spawn(async move |this, cx| {
            while let Ok(mut bytes) = images.recv().await {
                // Only the newest of those that came meanwhile is worth drawing.
                while let Ok(newer) = images.try_recv() {
                    bytes = newer;
                }
                let renderer = renderer.clone();
                let picture = cx.background_spawn(async move {
                    let frame = model::decode_frame(bytes)?;
                    let image = Image::from_bytes(frame.format, frame.image).to_image_data(renderer).ok()?;
                    Some((image, frame.width, frame.height))
                });
                let Some(picture) = picture.await else { continue };
                let kept = this.update(cx, |this, cx| {
                    if let Some((old, ..)) = this.picture.replace(picture) {
                        cx.drop_image(old, None);
                    }
                    this.say(Status::Live, cx);
                });
                if kept.is_err() {
                    break;
                }
            }
        });
        let heard = cx.spawn(async move |this, cx| {
            while let Ok(event) = said.recv().await {
                let status = match event {
                    StreamEvent::Size { .. } => continue,
                    StreamEvent::Stalled { reason } => Status::Stalled(reason.into()),
                    StreamEvent::Resumed => Status::Live,
                    StreamEvent::Ended { reason } => Status::Ended(reason.map(Into::into)),
                };
                if this.update(cx, |this, cx| this.say(status, cx)).is_err() {
                    break;
                }
            }
        });
        self.stream = Some(Stream { app, held, _heard: [drawn, heard] });
    }

    fn say(&mut self, status: Status, cx: &mut Context<Screen>) {
        self.status = status;
        cx.notify();
    }

    fn flush(&mut self) {
        self.flush = None;
        if !self.typed.is_empty() {
            (self.send)(DeviceInput::Text { text: std::mem::take(&mut self.typed) });
        }
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Screen>) {
        window.prevent_default();
        self.focus.focus(window, cx);
        if self.touch
            && let Some(spot) = screen_spot(event.position, self.place.get()).filter(|spot| spot.on_screen())
        {
            self.start = Some((spot, cx.background_executor().now()));
            cx.notify();
        }
    }

    fn released(&mut self, event: &MouseUpEvent, cx: &mut Context<Screen>) {
        let Some((start, since)) = self.start.take() else { return };
        cx.notify();
        let Some(end) = screen_spot(event.position, self.place.get()) else { return };
        self.flush();
        (self.send)(gesture(start, end.clamped(), cx.background_executor().now().saturating_duration_since(since)));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Screen>) {
        if !self.text && !self.touch {
            return;
        }
        let Some(typed) = key_input(&event.keystroke) else { return };
        window.prevent_default();
        cx.stop_propagation();
        match typed {
            Typed::Text(text) if self.text => {
                self.typed.push_str(&text);
                self.flush = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    let _ = this.update(cx, |this, _| this.flush());
                }));
            }
            Typed::Text(_) => {}
            Typed::Key(key) => {
                self.flush();
                (self.send)(DeviceInput::Key { key });
            }
        }
    }

    /// Types what was copied on the device, as in T3 Code.
    fn paste(&mut self, cx: &mut Context<Screen>) {
        if !self.text {
            return;
        }
        self.flush();
        let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        for text in pasted_text(&copied) {
            (self.send)(DeviceInput::Text { text });
        }
    }

    /// The picture's size: its own while there is room, or smaller in its shape. The web leaves 2rem under it.
    fn size(&self) -> (f32, f32) {
        let Some((_, width, height)) = &self.picture else { return (1., 2.) };
        let (width, height) = (*width as f32, *height as f32);
        let (wide, high) = (f32::from(self.room.get().0), f32::from(self.room.get().1));
        let under = (GAP + f32::from(self.line.get())).max(32.);
        let scale = (wide / width).min((high - under) / height).clamp(0., 1.);
        (width * scale, height * scale)
    }

    fn line(&self, cx: &mut Context<Screen>) -> impl IntoElement + use<> {
        let words: Option<SharedString> = match &self.status {
            Status::Connecting => Some("Connecting video…".into()),
            Status::Live => None,
            Status::Stalled(reason) => Some(format!("Waiting for device video… {reason}").into()),
            Status::Ended(Some(reason)) => Some(format!("Stream failed. {reason}").into()),
            Status::Ended(None) => Some("Stream stopped.".into()),
        };
        let again = matches!(self.status, Status::Ended(_))
            .then(|| Button::new("reconnect").variant(Variant::Ghost).size_of(Size::Sm).label("Reconnect").on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))));
        let reason = self.reason.clone().filter(|_| !self.touch);
        let said = [words.clone(), reason.clone()].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let (kept, view) = (self.line.clone(), cx.entity_id());
        text(div(), 400, 12., 20.)
            .id("device-status")
            .role(Role::Status)
            .aria_label(said)
            .flex_none()
            .max_w_full()
            .min_h(px(20.))
            .text_center()
            .text_color(look(cx).text_muted)
            .child(div().flex().flex_wrap().items_center().justify_center().gap(px(3.)).children(words).children(again))
            .children(reason.map(|reason| div().child(reason)))
            .on_prepaint(move |bounds, _, cx| {
                if kept.replace(bounds.size.height) != bounds.size.height {
                    cx.notify(view);
                }
            })
    }
}

impl Focusable for Screen {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Screen>) -> impl IntoElement {
        let (width, height) = self.size();
        let line = self.line(cx);
        let look = look(cx);
        let ground = if self.picture.is_some() && self.status == Status::Live { black() } else { fade(look.foreground, 0.08) };
        let accent = look.accent;
        let ring = focus_visible(&self.focus, window).then(|| div().absolute().inset(px(-2.)).rounded(px(22.)).border(px(2.)).border_color(accent));
        let (place, held, view) = (self.place.clone(), self.start.is_some(), cx.entity());
        let measure = canvas(
            move |bounds, _, _| place.set(bounds),
            move |_, (), window, _| {
                if held {
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() && event.button == MouseButton::Left {
                            view.update(cx, |this, cx| this.released(event, cx));
                        }
                    });
                }
            },
        );
        let screen = div()
            .id("device-screen")
            .when(self.status == Status::Live, |screen| screen.data("live", true))
            .when_some(self.picture.as_ref(), |screen, (_, width, height)| screen.data("frame", format!("{width}x{height}")))
            .role(Role::Canvas)
            .aria_label(screen_label(&self.device))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(20.))
            .bg(ground)
            .cursor_default()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &kit::Paste, _, cx| this.paste(cx)))
            .children(self.picture.as_ref().map(|(image, ..)| img(image.clone()).size_full().rounded(px(20.))))
            .child(measure.absolute().inset_0())
            .children(ring);
        let (room, id) = (self.room.clone(), cx.entity_id());
        let inside = div().size_full().flex().flex_col().items_center().justify_center().gap(px(GAP)).child(screen).child(line).on_prepaint(move |bounds, _, cx| {
            let size = (bounds.size.width, bounds.size.height);
            if room.replace(size) != size {
                cx.notify(id);
            }
        });
        div().flex().flex_1().min_w_0().min_h_0().p(px(12.)).child(inside)
    }
}
