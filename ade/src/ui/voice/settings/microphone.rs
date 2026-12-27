//! Which microphone hears the user, and trying it (`microphone-tests.tsx`): ten seconds that stay on this device, or a
//! recording that is transcribed.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::{self, DictationMode};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Entity, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Role, SharedString, Subscription, Task, WeakEntity, Window, canvas, div, px, relative};

use super::parts::{alert, ask_again, button, heading, line, section, small, status};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, text};
use crate::query::{self, Held};
use crate::storage;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::tabular;
use crate::ui::voice::controller::{Phase, Sink, Voice, voice};
use crate::ui::voice::dictation::{clock, level_meter};
use crate::ui::voice::prefs;
use crate::ui::voice::sound::{self, Sound};

/// How long the microphone is tried.
const TEST: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(250);
const MOST: usize = 128;

pub struct Microphones {
    project: Option<String>,
    /// Why nothing can be recorded here.
    pub blocked: Option<String>,
    voice: Entity<Voice>,
    devices: Option<(Held<Vec<String>>, Subscription)>,
    recording: Option<Entity<Recording>>,
    text: SharedString,
    /// Ends the test at its limit, and draws its time until then.
    limit: Option<Task<()>>,
    _heard: [Subscription; 3],
}

impl Microphones {
    pub fn new(project: Option<String>, cx: &mut Context<Microphones>) -> Microphones {
        let voice = voice(cx);
        let heard = [
            cx.observe(&voice, |this, voice, cx| {
                let runs = voice.read(cx).mine(cx.entity_id()) && voice.read(cx).started_at.is_some();
                if runs != this.limit.is_some() {
                    this.limit = runs.then(|| Microphones::wait(cx));
                }
                cx.notify();
            }),
            storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify()),
            cx.on_release({
                let me = cx.entity_id();
                move |this: &mut Microphones, cx| {
                    this.voice.update(cx, |voice, cx| {
                        if voice.mine(me) {
                            voice.cancel(cx);
                        }
                    })
                }
            }),
        ];
        Microphones { project, blocked: None, voice, devices: None, recording: None, text: SharedString::default(), limit: None, _heard: heard }
    }

    fn wait(cx: &mut Context<Microphones>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            for _ in 0..TEST.as_millis() / LOOK.as_millis() {
                cx.background_executor().timer(LOOK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                let voice = this.voice.clone();
                // Its end drops this task, so the voice hears of it once this is over.
                cx.defer(move |cx| voice.update(cx, |voice, cx| voice.stop(cx)));
            });
        })
    }

    fn begin(&mut self, mode: DictationMode, window: &Window, cx: &mut Context<Microphones>) {
        (self.recording, self.text) = (None, SharedString::default());
        let me = cx.weak_entity();
        let handle = window.window_handle();
        let set = |me: WeakEntity<Microphones>, change: fn(&mut Microphones, String, &mut Context<Microphones>)| {
            move |text: String, cx: &mut App| drop(me.update(cx, |this, cx| change(this, text, cx)))
        };
        let sink = Sink {
            text: Rc::new(set(me.clone(), |this, text, cx| {
                this.text = text.into();
                cx.notify();
            })),
            audio: Rc::new(move |heard, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.recording = Some(cx.new(|cx| Recording::new(&heard.wav, handle.window_id(), cx)));
                    cx.notify();
                });
            }),
        };
        let (owner, project) = (cx.entity_id(), self.project.clone());
        self.voice.update(cx, |voice, cx| voice.start(owner, mode, project, sink, cx));
        cx.notify();
    }

    fn locate(&mut self, cx: &mut Context<Microphones>) {
        if let Some((held, _)) = &self.devices {
            return ask_again(held, cx);
        }
        let held = query::query("voice-inputs", |_| speech::voice_inputs(), cx);
        // An answer from an earlier visit is old.
        if held.data(cx).is_some() || held.error(cx).is_some() {
            ask_again(&held, cx);
        }
        let watch = query::watch(&held, cx);
        self.devices = Some((held, watch));
        cx.notify();
    }
}

fn place(order: Vec<String>, cx: &mut App) {
    prefs::change(|prefs| prefs.microphones = order, cx);
}

impl Render for Microphones {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Microphones>) -> impl IntoElement {
        let prefs = prefs::get(cx);
        let order = prefs.microphones;
        let me = cx.entity_id();
        let state = self.voice.read(cx);
        let (mine, busy) = (state.mine(me), state.busy(me));
        let active = mine && state.active();
        let recording = mine && state.phase == Phase::Recording && state.started_at.is_some();
        let error = state.error.as_ref().filter(|_| mine).map(|error| error.message.clone());
        let (cleaning, elapsed) = (state.cleaning(), state.elapsed(cx));
        let meter = active.then(|| level_meter(&state.levels, cx));
        let devices = self.devices.as_ref().map(|(held, _)| held.clone());
        let looking = devices.as_ref().is_some_and(|held| held.read(cx).loading);
        let found = devices.as_ref().and_then(|held| held.data(cx)).cloned();
        let secondary = look(cx).text_secondary;
        let ghost = |id: &'static str, label: &str, cx: &App| Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).label(tr(label, cx));

        let rows: Vec<_> = order
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let named = |source: &str, cx: &App| tr_with(source, &[("name", name)], cx);
                let to = |by: isize| {
                    let mut next = order.clone();
                    let moved = next.remove(at);
                    next.insert(at.saturating_add_signed(by).min(next.len()), moved);
                    move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| place(next.clone(), cx)
                };
                let rest: Vec<String> = order.iter().filter(|one| *one != name).cloned().collect();
                let gone = found.as_ref().is_some_and(|found| !found.contains(name));
                let label = format!("{}. {name} {}", at + 1, if gone { tr("Unavailable", cx) } else { SharedString::default() });
                text(div(), 400, 14., 20.)
                    .id(SharedString::from(name.clone()))
                    .role(Role::ListItem)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .child(div().mr_auto().child(label))
                    .child(ghost("up", "Up", cx).name(named("Move {name} up", cx)).disabled(active || at == 0).on_click(to(-1)))
                    .child(ghost("down", "Down", cx).name(named("Move {name} down", cx)).disabled(active || at + 1 == order.len()).on_click(to(1)))
                    .child(ghost("remove", "Remove", cx).name(named("Remove microphone {name}", cx)).disabled(active).on_click(move |_, _, cx| place(rest.clone(), cx)))
            })
            .collect();
        let others = found.iter().flat_map(|found| found.iter()).filter(|name| !order.contains(name)).map(|name| {
            let mut next = order.clone();
            next.push(name.clone());
            Button::new(SharedString::from(format!("add {name}")))
                .size_of(Size::Sm)
                .variant(Variant::Ghost)
                .label(tr_with("Add microphone {name}", &[("name", name)], cx))
                .disabled(active || order.len() >= MOST)
                .on_click(move |_, _, cx| place(next.clone(), cx))
        });
        let act = |act: fn(&mut Voice, &mut Context<Voice>)| {
            let voice = self.voice.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| voice.update(cx, act)
        };
        let test = div().flex().flex_wrap().items_center().gap(px(8.));
        let test = if active {
            test.children(cleaning.then(|| button("skip", tr("Skip", cx)).on_click(act(|voice, cx| voice.skip_cleanup(cx)))))
                .children(meter)
                .child(line(format!("{} / {} s", elapsed as u64, TEST.as_secs())).font_features(tabular()))
                .child(button("stop", tr("Stop test", cx)).disabled(!recording).on_click(act(|voice, cx| voice.stop(cx))))
                .child(ghost("cancel", "Cancel", cx).on_click(act(|voice, cx| voice.cancel(cx))))
        } else {
            test.child(
                button("microphone", tr("Test microphone", cx))
                    .disabled(busy || self.blocked.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.begin(DictationMode::Audio, window, cx))),
            )
            .child(
                button("transcription", tr("Test transcription", cx))
                    .disabled(busy || prefs.engine == "off")
                    .on_click(cx.listener(|this, _, window, cx| this.begin(DictationMode::Transcribe, window, cx))),
            )
        };
        let unread = devices.as_ref().and_then(|held| held.error(cx)).cloned();
        section("microphones", tr("Microphone tests", cx), 8.)
            .child(heading(tr("Microphone priority", cx)))
            .child(small(tr("Local models and audio recordings use the first connected microphone, then the system default. Apple Speech uses the system default.", cx), cx))
            .child(
                div()
                    .id("order")
                    .role(Role::List)
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(rows)
                    .child(line(tr("System default", cx)).id("system default").role(Role::ListItem).text_color(secondary)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(button("locate", tr("Locate microphones", cx)).disabled(active || looking).on_click(cx.listener(|this, _, _, cx| this.locate(cx))))
                    .children(others),
            )
            .children(unread.map(|error| alert("unread", error, cx)))
            .children(found.as_ref().is_some_and(|found| found.is_empty()).then(|| status("none", tr("No microphones detected.", cx))))
            .child(small(tr("The 10-second microphone test stays on this device. Only the transcription test uses a speech engine.", cx), cx))
            .child(test)
            .children(error.map(|error| alert("error", error, cx)))
            .children((!self.text.is_empty()).then(|| status("heard", self.text.clone())))
            .children(self.recording.clone())
    }
}

/// What the microphone heard, to listen to.
struct Recording {
    sound: Option<Box<dyn Sound>>,
    window: gpui_kit::WindowId,
    claim: Option<u64>,
    /// Draws the place while it plays.
    plays: Option<Task<()>>,
    track: Rc<Cell<Bounds<Pixels>>>,
    focus: gpui_kit::FocusHandle,
}

impl Recording {
    fn new(wav: &[u8], window: gpui_kit::WindowId, cx: &mut Context<Recording>) -> Recording {
        cx.on_release(|this: &mut Recording, cx| this.release(cx)).detach();
        Recording { sound: sound::open(wav), window, claim: None, plays: None, track: Rc::default(), focus: cx.focus_handle() }
    }

    fn release(&mut self, cx: &mut App) {
        if let Some(claim) = self.claim.take() {
            sound::release(self.window, claim, cx);
        }
    }

    fn play(&mut self, from: f64, cx: &mut Context<Recording>) {
        self.release(cx);
        let me = cx.weak_entity();
        let pause = move |cx: &mut App| {
            let me = me.clone();
            cx.defer(move |cx| drop(me.update(cx, |this, cx| this.pause(cx))));
        };
        self.claim = Some(sound::claim(self.window, pause, cx));
        let Some(sound) = &mut self.sound else { return };
        if !sound.play(from) {
            self.sound = None;
            return cx.notify();
        }
        self.plays = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let goes_on = this.update(cx, |this, cx| {
                    let plays = this.sound.as_ref().is_some_and(|sound| sound.is_playing());
                    cx.notify();
                    if !plays {
                        this.release(cx);
                        this.plays = None;
                    }
                    plays
                });
                if goes_on.ok() != Some(true) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn pause(&mut self, cx: &mut Context<Recording>) {
        if let Some(sound) = &mut self.sound {
            sound.pause();
        }
        self.plays = None;
        cx.notify();
    }

    fn position(&self) -> (f64, f64) {
        self.sound.as_ref().map_or((0., 0.), |sound| (sound.position().min(sound.duration()), sound.duration()))
    }

    fn toggle(&mut self, cx: &mut Context<Recording>) {
        if self.plays.is_some() {
            return self.pause(cx);
        }
        let (at, whole) = self.position();
        self.play(if at + 0.05 >= whole { 0. } else { at }, cx);
    }

    fn slide(&mut self, event: &KeyDownEvent, cx: &mut Context<Recording>) {
        let (at, whole) = self.position();
        let to = match event.keystroke.key.as_str() {
            "left" => at - 1.,
            "right" => at + 1.,
            "home" => 0.,
            _ => return,
        };
        cx.stop_propagation();
        self.play(to.clamp(0., whole), cx);
    }
}

impl Render for Recording {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Recording>) -> impl IntoElement {
        let name = tr("Test recording", cx);
        let (at, whole) = self.position();
        let playing = self.plays.is_some();
        let (foreground, secondary) = (look(cx).foreground, look(cx).text_secondary);
        let part = if whole > 0. { (at / whole) as f32 } else { 0. };
        let toggle = Button::new("toggle").size_of(Size::Sm).variant(Variant::Ghost)
            .px(px(6.))
            .icon(if playing { "pause" } else { "play" }, 16.).name(format!("{} {name}", if playing { "Pause" } else { "Play" }));
        let (measured, track) = (self.track.clone(), self.track.clone());
        let slider = div()
            .id("position")
            .track_focus(&self.focus)
            .tab_index(0)
            .role(Role::Slider)
            .aria_label(format!("Position in {name}"))
            .aria_numeric_value(at.round())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(whole.round())
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(24.))
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let bounds = track.get();
                    if bounds.size.width > px(0.) {
                        let whole = this.position().1;
                        this.play(f64::from((event.position.x - bounds.left()) / bounds.size.width) * whole, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event, _, cx| this.slide(event, cx)))
            .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .child(div().w_full().h(px(4.)).rounded_full().bg(fade(secondary, 0.3)).child(div().h_full().w(relative(part)).rounded_full().bg(foreground)));
        let player = text(div(), 400, 12., 16.).id("recording").role(Role::Group).aria_label(name).flex().items_center().gap(px(8.)).w(px(300.)).max_w_full();
        if self.sound.is_none() {
            return player.child(div().id("error").role(Role::Alert).child("This audio could not be played."));
        }
        player.child(toggle.on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))).child(slider).child(
            div().flex_none().text_color(secondary).font_features(tabular()).child(format!("{} / {}", clock(at), clock(whole))),
        )
    }
}
