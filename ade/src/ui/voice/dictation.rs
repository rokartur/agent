//! The composer's voice input (`dictation.tsx`): a microphone button, and while it records a meter, the words heard so
//! far and the time. The words go into the draft at the caret when the recording ends; Escape drops it; Send while it
//! records ends it, adds its words and sends them (T3 Code's voice input, with the engines of the host's `speech.rs`).
//! `/voice` starts the same recording with the CLI's keys: Enter ends it and leaves the words in the draft, Escape or
//! Ctrl+C drops it. Under an agent's question the same controls write into its answer: only into the field the recording
//! started in, and never into the message.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ade_host::media::{PrivacyPane, media_open_privacy};
use ade_host::speech::{DictationMode, VoiceStatus};
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, ElementId, Entity, EventEmitter, InspectedPart, Keystroke, Pixels, Role, SharedString, Subscription, Task, Toggled, Window, canvas,
    div, px, relative, rgb,
};

use super::controller::{LEVEL_BARS, Phase, Refusal, Refused, Release, Sink, Sound, Voice, VoiceError, transcript_insertion, voice};
use super::mound::{Mound, Places, mound};
use super::prefs::{self, VoiceLook};
use crate::host;
use crate::i18n::tr;
use crate::look::{fade, look, page, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tooltip::{Keys, Tooltip, tip};
use crate::ui::kit::{focus_ring, focus_visible, motion, tabular, unseen};

const MAC: bool = cfg!(target_os = "macos");
pub const AVAILABLE: &str = "dictation-available";
pub const STATUS: &str = "voice-status";
/// The CLI's line for a `/voice` recording, as short as the pill allows.
const VOICE_COMMAND_HINT: &str = "Enter to finish";
/// The errors another try can end.
const RETRIABLE: [&str; 6] = ["transcription-failed", "start-failed", "microphone-failed", "interrupted", "cloud-failed", "environment-failed"];
/// Where the recording was to go is the user's own choice: that it failed there, and what to do, is said in full.
const NAMED: [&str; 2] = ["cloud-failed", "environment-failed"];

fn red() -> gpui_kit::Hsla {
    rgb(0xef4444).into()
}

/// Seconds as `1:05`, or `1:02:05` from an hour on.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// A level as the height of its bar, in percent: quiet speech still shows, loud speech does not clip early.
fn bar_height(level: f32) -> f32 {
    (12. + 88. * level.clamp(0., 1.).powf(0.75)).round()
}

/// The level history as bars, newest on the right. With reduced motion a steady dot stands in for it.
pub fn level_meter(levels: &[f32], cx: &App) -> AnyElement {
    if look(cx).reduced_motion {
        return div().flex_none().size(px(8.)).rounded_full().bg(red()).into_any_element();
    }
    let quiet = std::iter::repeat_n(0., LEVEL_BARS.saturating_sub(levels.len()));
    let newest = &levels[levels.len().saturating_sub(LEVEL_BARS)..];
    let bars = quiet.chain(newest.iter().copied()).map(|level| div().w(px(2.)).h(relative(bar_height(level) / 100.)).rounded_full().bg(red()));
    div().flex().flex_none().h(px(16.)).items_center().gap(px(3.)).children(bars).into_any_element()
}

/// Whether voice input can run at all on this device.
pub fn available(cx: &mut App) -> Held<bool> {
    query::blocking(AVAILABLE, |app| Ok(ade_host::speech::dictation_available(app.clone(), app.state())), cx).fresh_for(Duration::from_secs(10), cx)
}

pub fn status(cx: &mut App) -> Held<VoiceStatus> {
    query::blocking(STATUS, |app| Ok(ade_host::speech::voice_status(app.clone(), app.state())), cx)
}

/// The page of System Settings where the user allows what an error names.
fn blocked(code: &str) -> Option<PrivacyPane> {
    match code {
        "microphone-blocked" => Some(PrivacyPane::Microphone),
        "speech-blocked" => Some(PrivacyPane::SpeechRecognition),
        _ => None,
    }
}

/// Opens the page of System Settings for `code`; None where there is none to open.
pub fn open_settings(code: &str) -> Option<Act> {
    let pane = blocked(code).filter(|_| MAC)?;
    Some(Rc::new(move |_, cx| host::blocking(move |_| media_open_privacy(pane), cx).detach()))
}

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// The microphone button, with what it says for each moment of a recording.
#[derive(IntoElement)]
pub struct VoiceButton {
    id: ElementId,
    pub phase: Phase,
    /// Another composer is recording.
    pub busy: bool,
    pub disabled: bool,
    /// The composer's buttons are squarer and larger than a round one of 28 px.
    pub group: bool,
    click: Act,
}

impl VoiceButton {
    pub fn new(id: impl Into<ElementId>, phase: Phase, click: impl Fn(&mut Window, &mut App) + 'static) -> VoiceButton {
        VoiceButton { id: id.into(), phase, busy: false, disabled: false, group: false, click: Rc::new(click) }
    }

    pub fn busy(mut self, busy: bool) -> VoiceButton {
        self.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> VoiceButton {
        self.disabled = disabled;
        self
    }

    pub fn in_group(mut self) -> VoiceButton {
        self.group = true;
        self
    }
}

impl RenderOnce for VoiceButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let recording = matches!(self.phase, Phase::Preparing | Phase::Recording);
        let transcribing = self.phase == Phase::Transcribing;
        let label = if transcribing {
            "Transcribing voice input"
        } else if recording {
            "Stop voice input"
        } else {
            "Start voice input"
        };
        let hint: SharedString = if self.busy {
            tr("Voice input is recording in another thread", cx)
        } else if recording {
            tr("Stop voice input. Esc discards the recording", cx)
        } else {
            tr(label, cx)
        };
        let keys = (!self.busy && !recording).then(|| Keys::Pressed("shift+mod+d".into()));
        let off = self.disabled || self.busy || transcribing;
        let look = look(cx);
        let (side, corner) = if self.group { (page::px(32.), page::px(12.)) } else { (px(28.), px(14.)) };
        let (over, bright, color) = (look.surface_muted, look.foreground, look.text_secondary);
        let ring = focus_visible(&focus, window).then(|| focus_ring(corner, 0., 1., cx));
        let click = self.click;
        let button = div()
            .id(self.id)
            .track_focus(&focus.tab_stop(!off))
            .role(Role::Button)
            .aria_label(tr(label, cx))
            .aria_toggled(if recording { Toggled::True } else { Toggled::False })
            .aria_disabled(off)
            .relative()
            .flex()
            .flex_none()
            .size(side)
            .items_center()
            .justify_center()
            .rounded(corner)
            .text_color(if recording { red() } else { color })
            .when(recording, |button| button.bg(fade(red(), 0.18)))
            .when(off, |button| button.opacity(0.5))
            .when(!off, |button| button.cursor_pointer().hover(move |style| style.bg(over).text_color(bright)).on_click(move |_, window, cx| click(window, cx)))
            .child(match self.phase {
                Phase::Transcribing => spinner(px(16.), color).into_any_element(),
                Phase::Preparing | Phase::Recording => icon("square", 16.).into_any_element(),
                Phase::Idle | Phase::Error => icon("mic", 16.).into_any_element(),
            })
            .children(ring);
        Tooltip::text(hint).keys(keys).on(button)
    }
}

/// A small round button at the end of a pill.
fn close(id: &'static str, name: SharedString, keys: Option<Keys>, act: Act, cx: &App) -> AnyElement {
    let look = look(cx);
    let (over, bright) = (look.surface, look.foreground);
    let button = div()
        .id(id)
        .debug_selector(|| id.into())
        .tab_index(0)
        .role(Role::Button)
        .aria_label(name.clone())
        .flex()
        .flex_none()
        .size(px(24.))
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |style| style.bg(over).text_color(bright))
        .on_click(move |_, window, cx| act(window, cx))
        .child(icon("close", 14.));
    Tooltip::text(name).keys(keys).on(button).into_any_element()
}

fn link(id: &'static str, label: SharedString, act: Act, cx: &App) -> AnyElement {
    text(div(), 500, 12., 16.)
        .id(id)
        .tab_index(0)
        .role(Role::Button)
        .flex_none()
        .rounded(px(4.))
        .px(px(4.))
        .text_color(look(cx).foreground)
        .cursor_pointer()
        .hover(|style| style.underline())
        .on_click(move |_, window, cx| act(window, cx))
        .child(label)
        .into_any_element()
}

/// Why voice input did not work, with the next step where there is one. `explain` shows the sentence too, not only to a
/// screen reader and under the pointer.
pub fn note(error: &VoiceError, explain: bool, retry: Option<Act>, settings: Option<Act>, dismiss: Act, cx: &App) -> AnyElement {
    let look = look(cx);
    let full = explain || NAMED.contains(&error.code);
    let more = error.message != error.label;
    let label = tr(error.label, cx);
    let said: SharedString = if more { format!("{label}. {}", tr(&error.message, cx)).into() } else { label.clone() };
    let words = div().min_w_0().child(div().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(look.foreground).when(!full, |name| name.truncate()).child(label));
    let retry = retry.filter(|_| RETRIABLE.contains(&error.code)).map(|retry| link("retry", tr(if error.code == "transcription-failed" { "Retry" } else { "Try again" }, cx), retry, cx));
    let settings = settings.filter(|_| blocked(error.code).is_some()).map(|open| link("settings", tr("Open settings", cx), open, cx));
    let title = tr(&error.message, cx);
    let note = text(div(), 400, 12., 16.)
        .id("voice-note")
        .role(Role::Alert)
        .aria_label(said)
        .flex()
        .min_w_0()
        .max_w_full()
        .items_center()
        .gap(px(6.))
        .rounded(if full { px(8.) } else { px(16.) })
        .bg(look.surface_muted)
        .py(px(4.))
        .pr(px(4.))
        .pl(px(12.))
        .text_color(look.text_secondary)
        .child(div().flex_none().child(icon("triangle-alert", 14.)))
        .child(if full && more { words.child(tr(&error.message, cx)) } else { words })
        .children(retry)
        .children(settings)
        .child(close("dismiss", tr("Dismiss", cx), None, dismiss, cx));
    tip(note, title).into_any_element()
}

/// What the send key does while a recording runs: ends it, adds its words and sends the message, or ends it and leaves
/// the words in the draft, as Enter in the CLI's `/voice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Send,
    Stop,
}

/// What the words are for.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Aim {
    #[default]
    Message,
    /// The written answer to an agent's question.
    Answer(Entity<TextareaState>),
    /// An answer without a field for them: nothing is recorded then.
    Nothing,
}

pub enum Heard {
    /// Words for the message, to go in at its caret.
    Words(String),
    /// Words for the answer the recording began in.
    Answer(Entity<TextareaState>, String),
    /// A recording to attach to the message.
    Audio(Sound),
    /// The message goes now, with the words that were just added.
    Send,
    Said(&'static str),
    /// The keyboard goes to the field the words are for.
    Focus,
}

pub struct Dictation {
    voice: Entity<Voice>,
    pub project: Option<String>,
    pub disabled: bool,
    /// The model hears recordings itself.
    pub accepts_audio: bool,
    aim: Aim,
    ends: Ends,
    available: Held<bool>,
    status: Option<Held<VoiceStatus>>,
    mound: Entity<Mound>,
    places: Places,
    owner: gpui_kit::EntityId,
    _tick: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl EventEmitter<Heard> for Dictation {}

impl Dictation {
    pub fn new(project: Option<String>, window: &mut Window, cx: &mut Context<Dictation>) -> Dictation {
        let (voice, available) = (voice(cx), available(cx));
        let heard = vec![
            cx.observe(&voice, |this: &mut Dictation, _, cx| {
                this.tick(cx);
                cx.notify();
            }),
            query::watch(&available, cx),
            // The key may go up where nobody hears it.
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.released(Release::Away, cx);
                }
            }),
            // One that goes away takes its recording with it: no microphone stays open without a button to stop it.
            cx.on_release(|this, cx| {
                let owner = this.owner;
                this.voice.update(cx, |voice, cx| {
                    if voice.mine(owner) {
                        voice.cancel(cx);
                    }
                });
            }),
        ];
        let owner = cx.entity_id();
        Dictation {
            voice,
            project,
            disabled: false,
            accepts_audio: false,
            aim: Aim::default(),
            ends: Ends::Send,
            available,
            status: None,
            mound: cx.new(|_| Mound::new()),
            places: Rc::new(RefCell::new(Vec::new())),
            owner,
            _tick: None,
            _heard: heard,
        }
    }

    /// The time moves on while it records.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let voice = self.voice.read(cx);
        if !voice.mine(self.owner) || voice.phase != Phase::Recording {
            self._tick = None;
        } else if self._tick.is_none() {
            self._tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    pub fn aim(&mut self, aim: Aim, cx: &mut Context<Self>) {
        if self.aim != aim {
            self.aim = aim;
            cx.notify();
        }
    }

    /// Whether its voice input records or transcribes now.
    pub fn recording(&self, cx: &App) -> bool {
        let voice = self.voice.read(cx);
        voice.mine(self.owner) && voice.active()
    }

    /// Whether a click records a sound to attach, in place of words.
    fn raw(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.accepts_audio || self.aim != Aim::Message || !prefs::get(cx).raw_audio {
            return false;
        }
        if self.status.is_none() {
            let status = status(cx);
            self._heard.push(query::watch(&status, cx));
            self.status = Some(status);
        }
        self.status.as_ref().and_then(|status| status.data(cx)).is_some_and(|status| status.recorder.is_none())
    }

    fn off(&self) -> bool {
        self.disabled || self.aim == Aim::Nothing
    }

    fn sink(&self, cx: &Context<Self>) -> Sink {
        let started = self.aim.clone();
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        let aimed = started.clone();
        Sink {
            text: Rc::new(move |words, cx| {
                let _ = this.update(cx, |this, cx| match &started {
                    Aim::Message => cx.emit(Heard::Words(words)),
                    // Words spoken for one answer never land in another field.
                    Aim::Answer(field) if this.aim == started => cx.emit(Heard::Answer(field.clone(), words)),
                    _ => cx.emit(Heard::Said("Voice input was discarded: its answer is no longer shown.")),
                });
            }),
            audio: Rc::new(move |sound, cx| {
                let _ = that.update(cx, |_, cx| {
                    cx.emit(if aimed == Aim::Message { Heard::Audio(sound) } else { Heard::Said("The recording was not kept: an answer takes text only.") });
                });
            }),
        }
    }

    fn begin(&mut self, ends: Ends, cx: &mut Context<Self>) {
        // A click with raw audio on adds a file for review. `/voice` and answers always dictate, and in an answer Enter
        // only ends the recording: sending the answer is its form's own step.
        let audio = ends == Ends::Send && self.raw(cx);
        self.ends = if self.aim == Aim::Message && !audio { ends } else { Ends::Stop };
        let (owner, project, sink) = (self.owner, self.project.clone(), self.sink(cx));
        self.places.borrow_mut().clear();
        self.mound = cx.new(|_| Mound::new());
        self.voice.update(cx, |voice, cx| voice.start(owner, if audio { DictationMode::Audio } else { DictationMode::Transcribe }, project, sink, cx));
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let (mine, busy, phase) = {
            let voice = self.voice.read(cx);
            (voice.mine(self.owner), voice.busy(self.owner), voice.phase)
        };
        if self.off() || busy {
            return;
        }
        match phase {
            Phase::Preparing | Phase::Recording if mine => self.voice.update(cx, |voice, cx| voice.stop(cx)),
            Phase::Transcribing if mine => {}
            _ => {
                self.voice.update(cx, |voice, cx| voice.dismiss(cx));
                self.begin(Ends::Send, cx);
            }
        }
    }

    /// Starts as the button does, for `/voice`: the answer says why it did not. It never changes the draft.
    pub fn start(&mut self, cx: &mut Context<Self>) -> Task<Result<(), Refused>> {
        if self.off() {
            return Task::ready(Err(Refused::disabled()));
        }
        let may = Voice::may_start(&self.voice.clone(), self.owner, cx);
        cx.spawn(async move |this, cx| {
            may.await?;
            // The microphone may still be refused: the command is done once it has answered.
            let (tell, answer) = async_channel::bounded(1);
            let listens = this.update(cx, |this, cx| {
                if !this.recording(cx) {
                    this.begin(Ends::Stop, cx);
                }
                let answered = move |_: &mut Dictation, voice: Entity<Voice>, cx: &mut Context<Dictation>| {
                    let voice = voice.read(cx);
                    let _ = match (voice.phase, &voice.error) {
                        (Phase::Preparing, _) => Ok(()),
                        (Phase::Error, Some(error)) => tell.try_send(Err(Refused { reason: Refusal::Failed, message: error.message.clone() })),
                        _ => tell.try_send(Ok(())),
                    };
                };
                let voice = this.voice.clone();
                answered(this, voice.clone(), cx);
                cx.observe(&voice, answered)
            });
            let Ok(_listens) = listens else { return Ok(()) };
            answer.recv().await.unwrap_or(Ok(()))?;
            let _ = this.update(cx, |_, cx| {
                cx.emit(Heard::Focus);
                cx.emit(Heard::Said("Recording. Enter ends it, Esc or Ctrl+C discards it."));
            });
            Ok(())
        })
    }

    /// Send was asked for while it records: the words first, then the message. False when nothing is recorded.
    pub fn send(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.recording(cx) {
            return false;
        }
        if self.ends == Ends::Stop {
            self.voice.update(cx, |voice, cx| voice.stop(cx));
            return true;
        }
        let finished = self.voice.update(cx, |voice, cx| voice.finish(cx));
        cx.spawn(async move |this, cx| {
            finished.await;
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let _ = this.update(cx, |_, cx| cx.emit(Heard::Send));
        })
        .detach();
        true
    }

    /// A key of the field the words are for, before that field has it. `selected`: something is selected, so Ctrl+C stays
    /// a copy; `sends`: Enter alone sends here; `menu`: a menu over the field has Enter.
    pub fn key(&mut self, stroke: &Keystroke, repeated: bool, selected: bool, sends: bool, menu: bool, cx: &mut Context<Self>) -> bool {
        let held = stroke.modifiers;
        if self.shows(cx) && stroke.key == "d" && held.secondary(cx) && held.shift && !held.alt && held.number_of_modifiers() == 2 {
            if !repeated {
                let before = self.voice.read(cx).session();
                self.toggle(cx);
                self.voice.update(cx, |voice, cx| voice.pressed(before, stroke, cx));
            }
            return true;
        }
        if !self.recording(cx) {
            return false;
        }
        let copies = stroke.key == "c" && held.control && held.number_of_modifiers() == 1 && !selected;
        // The composer would stop the running turn on Escape: the recording takes the key first.
        if stroke.key == "escape" || copies {
            self.voice.update(cx, |voice, cx| voice.cancel(cx));
            return true;
        }
        if stroke.key != "enter" || held.shift || held.alt || menu {
            return false;
        }
        // After `/voice` Enter ends the recording whatever key sends a message.
        if held.platform || held.control || sends || self.ends == Ends::Stop { self.send(cx) } else { false }
    }

    pub fn released(&mut self, release: Release, cx: &mut Context<Self>) {
        self.voice.update(cx, |voice, cx| voice.released(release, cx));
    }

    /// Whether the controls are there: nothing shows when the app has no voice engine.
    pub fn shows(&mut self, cx: &mut Context<Self>) -> bool {
        self.voice.read(cx).mine(self.owner) || self.raw(cx) || (self.available.data(cx).is_some_and(|there| **there) && prefs::get(cx).engine != "off")
    }

    pub fn button(&mut self, group: bool, cx: &mut Context<Self>) -> Option<VoiceButton> {
        if !self.shows(cx) {
            return None;
        }
        let voice = self.voice.read(cx);
        let phase = if voice.mine(self.owner) { voice.phase } else { Phase::Idle };
        let this = cx.weak_entity();
        let button = VoiceButton::new("voice-input", phase, move |_, cx| drop(this.update(cx, |this, cx| this.toggle(cx))));
        let button = button.busy(voice.busy(self.owner)).disabled(self.off());
        Some(if group { button.in_group() } else { button })
    }

    /// What its own recording does, in the word a test asks for.
    pub fn phase_name(&self, cx: &App) -> &'static str {
        let voice = self.voice.read(cx);
        match voice.phase {
            _ if !voice.mine(self.owner) => "idle",
            Phase::Idle => "idle",
            Phase::Preparing => "preparing",
            Phase::Recording => "recording",
            Phase::Transcribing => "transcribing",
            Phase::Error => "error",
        }
    }

    /// Why the last recording failed, for the row of pills over the field or beside an answer's button.
    pub fn error(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let voice = self.voice.read(cx);
        let error = voice.error.clone().filter(|_| voice.mine(self.owner))?;
        let (retry, dismiss) = (cx.weak_entity(), self.voice.clone());
        let retry: Act = Rc::new(move |_, cx| drop(retry.update(cx, |this, cx| this.toggle(cx))));
        let dismiss: Act = Rc::new(move |_, cx| dismiss.update(cx, |voice, cx| voice.dismiss(cx)));
        // Without a page of settings to open, the sentence is all that says what to do.
        Some(note(&error, error.code == "microphone-blocked" && !MAC, Some(retry), open_settings(error.code), dismiss, cx))
    }

    fn phase_words(&self, cx: &App) -> SharedString {
        let voice = self.voice.read(cx);
        let words = match voice.phase {
            _ if voice.cleaning() => "Cleaning transcript…",
            Phase::Preparing => "Starting…",
            Phase::Transcribing => "Transcribing…",
            _ => "Listening…",
        };
        tr(words, cx)
    }

    /// The phase for a screen reader, while the words stand where it was written: they change several times a second and
    /// are not read out one by one.
    fn unseen_phase(&self, cx: &App) -> impl IntoElement + use<> {
        let words = self.phase_words(cx);
        div().id("phase").role(Role::Status).aria_label(words.clone()).absolute().size(px(1.)).child(unseen(words))
    }

    /// What a running recording shows beside the words: the time, a way past the cleanup, the key that ends it and the
    /// button that drops it.
    fn tail(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let voice = self.voice.read(cx);
        let look = look(cx);
        let mut tail = Vec::new();
        if voice.phase == Phase::Recording {
            tail.push(div().flex_none().font_features(tabular()).child(clock(voice.elapsed(cx))).into_any_element());
        }
        if voice.cleaning() {
            let voice = self.voice.clone();
            tail.push(
                div()
                    .id("skip")
                    .tab_index(0)
                    .role(Role::Button)
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .underline()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| voice.update(cx, |voice, cx| voice.skip_cleanup(cx)))
                    .child(tr("Skip", cx))
                    .into_any_element(),
            );
        }
        if voice.phase != Phase::Transcribing {
            if self.ends == Ends::Stop {
                tail.push(div().flex_none().whitespace_nowrap().text_color(look.text_muted).child(tr(VOICE_COMMAND_HINT, cx)).into_any_element());
            }
            let voice = self.voice.clone();
            tail.push(close("discard", tr("Discard recording", cx), Some(Keys::Pressed("escape".into())), Rc::new(move |_, cx| voice.update(cx, |voice, cx| voice.cancel(cx))), cx));
        }
        tail
    }

    fn name(&self, cx: &App) -> SharedString {
        tr(if self.voice.read(cx).mode == DictationMode::Audio { "Audio recording" } else { "Voice input" }, cx)
    }

    /// The recording as a pill beside the button, for an answer.
    pub fn pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.recording(cx) {
            return None;
        }
        let voice = self.voice.read(cx);
        let recording = voice.phase == Phase::Recording;
        let heard = if recording { voice.partial.clone() } else { String::new() };
        let meter = recording.then(|| level_meter(&voice.levels, cx));
        let look = look(cx);
        let phase = (!heard.is_empty()).then(|| self.unseen_phase(cx));
        let words = if heard.is_empty() {
            div().id("phase").role(Role::Status).child(self.phase_words(cx))
        } else {
            // The end of what was heard shows, its beginning leaves on the left.
            div().id("heard").data("tag", "bdi").flex().justify_end().max_w(px(224.)).overflow_hidden().whitespace_nowrap().text_color(look.foreground).child(div().flex_none().child(heard))
        };
        let tail = self.tail(cx);
        let look = crate::look::look(cx);
        let pill = text(div(), 400, 12., 16.).id("voice-pill").role(Role::Group).aria_label(self.name(cx));
        Some(
            pill.flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .rounded_full()
                .bg(look.surface_muted)
                .py(px(4.))
                .pr(px(4.))
                .pl(px(12.))
                .text_color(look.text_secondary)
                .relative()
                .children(meter)
                .children(phase)
                .child(words)
                .children(tail)
                .into_any_element(),
        )
    }

    /// The recording in the place of the message field. `before`: the draft up to the caret, where the words will go.
    pub fn field(&self, before: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.recording(cx) {
            return None;
        }
        let voice = self.voice.read(cx);
        let recording = voice.phase == Phase::Recording;
        let level = if recording { voice.levels.last().copied().unwrap_or(0.) } else { 0. };
        let whole = recording.then(|| voice.partial.clone()).filter(|heard| !heard.is_empty());
        let words: Vec<SharedString> = if recording { voice.partial.split_whitespace().map(|word| word.to_string().into()).collect() } else { Vec::new() };
        let (still, foreground, secondary) = (look(cx).reduced_motion, look(cx).foreground, look(cx).text_secondary);
        let kind = if prefs::get(cx).look == VoiceLook::Characters { VoiceLook::Characters } else { VoiceLook::Dots };
        let phase = (!before.is_empty() || !words.is_empty()).then(|| self.unseen_phase(cx));
        let shown = if before.is_empty() && words.is_empty() {
            text(div(), 400, 14., 24.).id("phase").role(Role::Status).flex_1().min_w_0().child(self.phase_words(cx)).into_any_element()
        } else {
            self.places.borrow_mut().resize(words.len(), None);
            let old = before.split_inclusive(' ').map(|part| div().child(SharedString::from(part.to_string())).into_any_element());
            let new = words.iter().enumerate().map(|(at, word)| {
                let places = self.places.clone();
                let place = canvas(
                    move |bounds, _, _| {
                        if let Some(place) = places.borrow_mut().get_mut(at) {
                            *place = Some(bounds)
                        }
                    },
                    |_, (), _, _| (),
                )
                .absolute()
                .size_full();
                let word_box = div().relative().mr(px(4.)).child(word.clone()).child(place);
                if still {
                    return word_box.into_any_element();
                }
                // It waits for its dots, then fades in out of a blur.
                let curve = motion::easing(motion::EASE_OUT);
                let arrives = move |at: f32| curve.sample(((at * 780. - 420.) / 360.).clamp(0., 1.));
                word_box
                    .with_animation(SharedString::from(format!("{at}{word}")), Animation::new(Duration::from_millis(780)).with_easing(arrives), |word, at| {
                        word.fade_blurred(at, page::px(4. * (1. - at)))
                    })
                    .into_any_element()
            });
            // A long dictation keeps its last lines: the first ones leave over the top.
            let gap = (!before.is_empty()).then(|| div().w(px(4.)).into_any_element());
            let line = page::text(div(), 400, 14., 20.).flex().flex_wrap().flex_none().text_color(foreground).children(old).children(gap).children(new);
            div().flex().flex_col().flex_1().min_w_0().max_h(page::px(60.)).justify_end().overflow_hidden().child(line).into_any_element()
        };
        let mound = mound(&self.mound, kind, level, words, self.places.clone(), window, cx);
        let tail = self.tail(cx);
        let field = text(div(), 400, 12., 24.)
            .id("voice-field")
            .role(Role::Group)
            .aria_label(self.name(cx))
            .relative()
            .flex()
            .w_full()
            .min_w_0()
            .items_start()
            .gap(page::px(8.))
            .pt(page::px(4.))
            .pr(page::px(4.))
            // Beside the unseen phase there is the gap of a flex row.
            .pl(page::px(if phase.is_some() { 16. } else { 8. }))
            .text_color(secondary)
            .child(mound)
            .children(phase)
            .child(shown)
            .children(whole.map(said_whole))
            .children(tail);
        if still {
            return Some(field.min_h(page::px(120.)).into_any_element());
        }
        let curve = motion::easing(motion::EASE_OUT);
        let ease = move |at: f32| curve.sample(at);
        Some(field.with_animation("voice-field", Animation::new(Duration::from_millis(220)).with_easing(ease), |field, at| field.min_h(page::px(32. + 88. * at))).into_any_element())
    }
}

/// Tells the end to end tests the words heard as one text: they are drawn one by one.
fn said_whole(words: String) -> impl IntoElement {
    let tell = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        if window.is_inspected() {
            window.inspects_part(InspectedPart { data: vec![("tag", "bdi".into()), ("again", String::new())], text: Some(words), bounds, ..Default::default() }, |_| {});
        }
    };
    canvas(tell, |_, (), _, _| {}).absolute().size_0()
}

/// Writes words at the caret of a field, with the spaces they need around them. False when there was nothing to write.
pub fn insert(field: &Entity<TextareaState>, words: &str, window: &mut Window, cx: &mut App) -> bool {
    field.update(cx, |field, cx| {
        let words = transcript_insertion(&field.value(), field.selected_range(), words);
        let any = !words.is_empty();
        if any {
            field.replace(SharedString::from(words), window, cx);
        }
        any
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Explained;

    impl gpui_kit::Render for Explained {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let error = VoiceError::new("microphone-blocked", "Allow Microphone for Agent in System Settings, Privacy & Security.");
            let note = note(&error, true, None, None, Rc::new(|_, _| {}), cx);
            div().flex().flex_col().w(px(300.)).child(div().flex().flex_none().flex_col().items_center().child(note))
        }
    }

    #[gpui_kit::test]
    fn a_note_that_explains_wraps_its_sentence_and_keeps_its_button(cx: &mut gpui_kit::TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        let (_, cx) = cx.add_window_view(|window, cx| {
            crate::look::install(crate::look::Choice::default(), window, cx);
            Explained
        });
        cx.run_until_parked();
        let button = cx.debug_bounds("dismiss").unwrap();
        assert!(button.right() <= px(300.), "{button:?}");
    }

    #[test]
    fn a_bar_shows_quiet_speech_and_does_not_clip_early() {
        assert_eq!([0., 0.1, 0.5, 1., 7.].map(bar_height), [12., 28., 64., 100., 100.]);
        assert_eq!([0., 9.9, 61., 3_725., -4.].map(clock), ["0:00", "0:09", "1:01", "1:02:05", "0:00"]);
    }
}
