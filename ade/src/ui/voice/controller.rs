//! One recording at a time, from the microphone button to words in a draft or a sound file beside it (`voice.ts` and
//! the shared part of `dictation.tsx`). The engines live in the host's `speech`; this is the state every composer, the
//! recorder and the tests of the settings page show, with the phases, short error names and limits of T3 Code.
//!
//! T3 Code: Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::shell::Channel;
use ade_host::speech::{self, DictationEvent, DictationMode, DictationOptions, EngineKind, Speech, VoiceEngine};
use async_channel::{Receiver, Sender};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EntityId, Global, Keystroke, Modifiers, Task};

use super::dictionary::{correct_speech, dictionary, speech_hints};
use super::filler::{Wishes, away_engine, cloud_engine, transcript_words};
use super::prefs::{self, DEFAULT_CLEANUP, DEFAULT_OPENROUTER_MODEL, ShortcutMode};
use crate::host;

/// A recording ends by itself after five minutes, as in T3 Code.
const MAX_RECORDING: Duration = Duration::from_secs(5 * 60);
/// "No speech heard" is a note, not a failure: it goes away by itself.
const NO_SPEECH_CLEAR: Duration = Duration::from_millis(2500);
/// A press this long is one that talks while it lasts.
const HOLD: Duration = Duration::from_millis(300);
pub const LEVEL_BARS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Preparing,
    Recording,
    Transcribing,
    Error,
}

/// The codes of the host's speech with T3 Code's short names.
const ERRORS: [(&str, &str); 11] = [
    ("microphone-blocked", "Mic blocked"),
    ("microphone-missing", "No mic found"),
    ("microphone-failed", "Mic failed"),
    ("speech-blocked", "Speech Recognition blocked"),
    ("unavailable", "Voice input unavailable"),
    ("start-failed", "Could not start"),
    ("no-speech", "No speech heard"),
    ("transcription-failed", "Transcription failed"),
    ("cloud-failed", "Transcription failed"),
    ("environment-failed", "Transcription failed"),
    ("interrupted", "Recording interrupted"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceError {
    pub code: &'static str,
    pub label: &'static str,
    pub message: String,
}

impl VoiceError {
    pub fn new(code: &str, message: &str) -> VoiceError {
        let (code, label) = ERRORS.into_iter().find(|(known, _)| *known == code).unwrap_or(("start-failed", "Could not start"));
        let message = message.trim();
        VoiceError { code, label, message: if message.is_empty() { label } else { message }.into() }
    }

    /// Of a refused start, which reads `code: message`.
    pub fn read(text: &str) -> VoiceError {
        match text.split_once(": ").filter(|(code, _)| ERRORS.iter().any(|(known, _)| known == code)) {
            Some((code, message)) => VoiceError::new(code, message),
            None => VoiceError::new("start-failed", text),
        }
    }
}

/// What to put over `selected` of `draft` for a transcript: the words, with a space where they would otherwise run into
/// the text around them.
pub fn transcript_insertion(draft: &str, selected: std::ops::Range<usize>, transcript: &str) -> String {
    const CLOSING: &str = ".,;:!?)]}%…";
    const OPENING: &str = "([{\"'“‘";
    let words = transcript.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(first) = words.chars().next() else { return String::new() };
    let lead = draft[..selected.start].chars().next_back().is_some_and(|before| !before.is_whitespace() && !OPENING.contains(before)) && !CLOSING.contains(first);
    let trail = draft[selected.end..].chars().next().is_some_and(|after| !after.is_whitespace() && !CLOSING.contains(after));
    format!("{}{words}{}", if lead { " " } else { "" }, if trail { " " } else { "" })
}

/// Why no engine can hear the user: the reason of the one the user chose, else of the last one of this device, which is
/// the one a start without a choice would name.
pub fn unavailable_reason(engines: &[VoiceEngine], chosen: &str) -> Option<String> {
    let reason = |engine: &VoiceEngine| engine.reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()).map(str::to_string);
    let own = engines.iter().find(|engine| engine.id == chosen).and_then(reason);
    own.or_else(|| engines.iter().rev().filter(|engine| engine.kind == EngineKind::Local).find_map(reason))
}

/// Why a start asked for from outside the button, such as `/voice`, began no recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unavailable,
    Disabled,
    Busy,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub reason: Refusal,
    pub message: String,
}

impl Refused {
    pub fn disabled() -> Refused {
        Refused { reason: Refusal::Disabled, message: "The composer cannot take voice input right now.".into() }
    }

    fn busy() -> Refused {
        Refused { reason: Refusal::Busy, message: "Voice input is recording in another thread. Stop it first.".into() }
    }
}

/// The sound of a finished recording.
pub struct Sound {
    pub name: String,
    pub wav: Vec<u8>,
}

/// Where the result of one recording goes: the view that started it.
#[derive(Clone)]
pub struct Sink {
    pub text: Rc<dyn Fn(String, &mut App)>,
    pub audio: Rc<dyn Fn(Sound, &mut App)>,
}

/// The host's speech commands, or a test's.
pub trait Microphone {
    fn start(&self, options: DictationOptions, cx: &App) -> (Receiver<DictationEvent>, Task<Result<(), String>>);
    fn stop(&self, cx: &App);
    fn cancel(&self, cx: &App);
    fn sound(&self, cx: &App) -> Result<Vec<u8>, String>;
    /// The language the model in use listens for.
    fn language(&self, cx: &App) -> Task<String>;
    fn engines(&self, cx: &App) -> Task<Vec<VoiceEngine>>;
    fn available(&self, cx: &App) -> Task<bool>;
}

struct Device;

impl Microphone for Device {
    fn start(&self, options: DictationOptions, cx: &App) -> (Receiver<DictationEvent>, Task<Result<(), String>>) {
        let (channel, events) = Channel::pair();
        // Off the window's thread: opening a microphone may ask the user first.
        let started = host::blocking(move |app| speech::dictation_start(app.clone(), app.state(), channel, options), cx);
        (events, started)
    }

    fn stop(&self, cx: &App) {
        speech::dictation_stop(host::state::<Speech>(cx));
    }

    fn cancel(&self, cx: &App) {
        speech::dictation_cancel(host::state::<Speech>(cx));
    }

    fn sound(&self, cx: &App) -> Result<Vec<u8>, String> {
        speech::dictation_audio(host::state::<Speech>(cx))
    }

    fn language(&self, cx: &App) -> Task<String> {
        host::blocking(
            |app| {
                let status = speech::voice_status(app.clone(), app.state());
                if status.model.contains(".en") { "en".into() } else { status.language }
            },
            cx,
        )
    }

    fn engines(&self, cx: &App) -> Task<Vec<VoiceEngine>> {
        host::blocking(|app| speech::voice_status(app.clone(), app.state()).engines, cx)
    }

    fn available(&self, cx: &App) -> Task<bool> {
        host::blocking(|app| speech::dictation_available(app.clone(), app.state()), cx)
    }
}

/// The key that started a recording and may end it by being let go.
struct Press {
    session: usize,
    since: Instant,
    key: Keystroke,
}

/// What ends a press.
pub enum Release<'a> {
    Key(&'a Keystroke),
    Modifiers(Modifiers),
    /// The window lost the keyboard: the key may go up where nobody hears it.
    Away,
}

pub struct Voice {
    pub phase: Phase,
    pub mode: DictationMode,
    pub engine: Option<String>,
    /// The words heard so far, from an engine that reports them live.
    pub partial: String,
    pub levels: Vec<f32>,
    pub started_at: Option<Instant>,
    pub error: Option<VoiceError>,
    /// The transcript a model goes over now; `skip_cleanup` takes it as it is.
    cleaning: Option<String>,
    /// The view whose recording this is, also while its error shows.
    holder: Option<EntityId>,
    project: Option<String>,
    language: String,
    sink: Option<Sink>,
    microphone: Rc<dyn Microphone>,
    /// Counts recordings, so that an earlier one's events are dropped.
    session: usize,
    /// The microphone has answered the start; a stop before that waits for it.
    open: bool,
    stopping: bool,
    /// The engine said its last event while a cleanup still runs.
    ended: bool,
    waiting: Vec<Sender<()>>,
    press: Option<Press>,
    /// The limit of a recording, or the time a note has left.
    _timer: Option<Task<()>>,
    _events: Option<Task<()>>,
    _cleanup: Option<Task<()>>,
}

struct Shared(Entity<Voice>);

impl Global for Shared {}

/// The app's one voice input: one microphone, and so one recording.
pub fn voice(cx: &mut App) -> Entity<Voice> {
    with(Rc::new(Device), cx)
}

fn with(microphone: Rc<dyn Microphone>, cx: &mut App) -> Entity<Voice> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let voice = cx.new(|_| Voice {
        phase: Phase::Idle,
        mode: DictationMode::Transcribe,
        engine: None,
        partial: String::new(),
        levels: Vec::new(),
        started_at: None,
        error: None,
        cleaning: None,
        holder: None,
        project: None,
        language: "auto".into(),
        sink: None,
        microphone,
        session: 0,
        open: false,
        stopping: false,
        ended: false,
        waiting: Vec::new(),
        press: None,
        _timer: None,
        _events: None,
        _cleanup: None,
    });
    cx.set_global(Shared(voice.clone()));
    voice
}

impl Voice {
    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Preparing | Phase::Recording | Phase::Transcribing)
    }

    /// Whether what shows is of `owner`: its own recording, or the error of its last one.
    pub fn mine(&self, owner: EntityId) -> bool {
        self.holder == Some(owner) && self.phase != Phase::Idle
    }

    /// Another view records.
    pub fn busy(&self, owner: EntityId) -> bool {
        !self.mine(owner) && self.active()
    }

    pub fn cleaning(&self) -> bool {
        self.cleaning.is_some()
    }

    /// Seconds since the recording started.
    pub fn elapsed(&self, cx: &App) -> f64 {
        self.started_at.map_or(0., |at| cx.background_executor().now().saturating_duration_since(at).as_secs_f64())
    }

    /// Starts a recording for `owner` unless one runs. A refusal becomes the error that shows.
    pub fn start(&mut self, owner: EntityId, mode: DictationMode, project: Option<String>, sink: Sink, cx: &mut Context<Voice>) {
        if self.active() {
            return;
        }
        self.reset();
        self.session += 1;
        self.press = None;
        (self.phase, self.mode, self.holder) = (Phase::Preparing, mode, Some(owner));
        (self.sink, self.project, self.language) = (Some(sink), project, "auto".into());
        (self.open, self.stopping, self.ended) = (false, false, false);
        let prefs = prefs::get(cx);
        let transcribes = mode == DictationMode::Transcribe;
        if transcribes && prefs.engine == "off" {
            return self.fail(VoiceError::new("unavailable", "Transcription is turned off."), cx);
        }
        let session = self.session;
        if transcribes && prefs.remove_fillers != Some(false) {
            let language = self.microphone.language(cx);
            cx.spawn(async move |this, cx| {
                let language = language.await;
                let _ = this.update(cx, |voice, _| {
                    if voice.session == session {
                        voice.language = language;
                    }
                });
            })
            .detach();
        }
        let cloud = cloud_engine(&prefs.engine);
        let options = DictationOptions {
            mode,
            engine: (prefs.engine != "auto" && prefs.engine != "off").then_some(prefs.engine),
            language: None,
            translate: Some(transcribes && prefs.translate),
            acceleration: Some(prefs.acceleration),
            unload_timeout: Some(prefs.unload_timeout),
            streaming: Some(prefs.streaming),
            microphones: Some(prefs.microphones),
            silence_filtering: Some(prefs.silence_filtering != Some(false)),
            words: cloud.then(|| speech_hints(self.project.as_deref(), cx)),
            cloud_model: cloud.then(|| prefs.openrouter_model.unwrap_or_else(|| DEFAULT_OPENROUTER_MODEL.into())),
        };
        let (events, started) = self.microphone.start(options, cx);
        self._events = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |voice, cx| voice.heard(session, event, cx)).is_err() {
                    return;
                }
            }
        }));
        cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |voice, cx| {
                if voice.session != session {
                    // Dropped before the microphone opened: it must not stay open for nobody.
                    if started.is_ok() && !voice.active() {
                        voice.microphone.cancel(cx);
                    }
                    return;
                }
                voice.open = true;
                match started {
                    Err(error) => voice.fail(VoiceError::read(&error), cx),
                    Ok(()) if voice.stopping => voice.microphone.stop(cx),
                    Ok(()) => {}
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Ends the recording and asks for its result.
    pub fn stop(&mut self, cx: &mut Context<Voice>) {
        if self.stopping || !matches!(self.phase, Phase::Preparing | Phase::Recording) {
            return;
        }
        self.stopping = true;
        self._timer = None;
        if self.open {
            self.microphone.stop(cx);
        }
    }

    /// Drops the recording and its result.
    pub fn cancel(&mut self, cx: &mut Context<Voice>) {
        if !self.active() {
            return;
        }
        // A new number makes every later event of this recording stale.
        self.session += 1;
        self.end(cx);
        self.microphone.cancel(cx);
    }

    /// Ends the recording; the task is done once its result is where it goes, so that Send can include it.
    pub fn finish(&mut self, cx: &mut Context<Voice>) -> Task<()> {
        if !self.active() {
            return Task::ready(());
        }
        let (done, finished) = async_channel::bounded(1);
        self.waiting.push(done);
        self.stop(cx);
        cx.background_spawn(async move {
            let _ = finished.recv().await;
        })
    }

    /// Clears a shown error.
    pub fn dismiss(&mut self, cx: &mut Context<Voice>) {
        if self.phase == Phase::Error {
            self.reset();
            cx.notify();
        }
    }

    /// Takes the transcript as it was heard.
    pub fn skip_cleanup(&mut self, cx: &mut Context<Voice>) {
        if let Some(raw) = self.cleaning.clone() {
            self.cleaned(raw, cx);
        }
    }

    /// The dictation key went down and toggled the recording: `before` is the number of the one until then.
    pub fn pressed(&mut self, before: usize, key: &Keystroke, cx: &mut Context<Voice>) {
        self.press = None;
        if prefs::get(cx).shortcut_mode != ShortcutMode::Toggle && self.session != before && self.active() {
            self.press = Some(Press { session: self.session, since: cx.background_executor().now(), key: key.clone() });
        }
    }

    pub fn session(&self) -> usize {
        self.session
    }

    /// Something was let go: a press that was held, or any press in the mode that only holds, ends its recording. macOS
    /// may leave out a letter's key-up while Command is down, so any modifier of the chord counts too.
    pub fn released(&mut self, release: Release, cx: &mut Context<Voice>) {
        self.released_at(release, cx.background_executor().now(), cx);
    }

    /// The same for one who only looks at the keys now and then: `down` is when they were last seen down.
    pub fn released_at(&mut self, release: Release, down: Instant, cx: &mut Context<Voice>) {
        let Some(press) = &self.press else { return };
        let ends = match release {
            Release::Key(up) => up.key == press.key.key,
            Release::Modifiers(now) => !press.key.modifiers.is_subset_of(&now),
            Release::Away => true,
        };
        if !ends {
            return;
        }
        let held = prefs::get(cx).shortcut_mode == ShortcutMode::Hold || down.saturating_duration_since(press.since) >= HOLD;
        let mine = press.session == self.session;
        self.press = None;
        if held && mine {
            self.stop(cx);
        }
    }

    /// For a command instead of a click: whether `owner` may start now, asked of the engines. It never writes to a
    /// draft, so whatever is refused leaves it as it was.
    pub fn may_start(this: &Entity<Voice>, owner: EntityId, cx: &mut App) -> Task<Result<(), Refused>> {
        // One microphone: its own dictation goes on, anything else that records must end first.
        let running = move |voice: &Voice| voice.active().then(|| if voice.mine(owner) && voice.mode == DictationMode::Transcribe { Ok(()) } else { Err(Refused::busy()) });
        if let Some(answer) = running(this.read(cx)) {
            return Task::ready(answer);
        }
        let microphone = this.read(cx).microphone.clone();
        let available = microphone.available(cx);
        let this = this.clone();
        cx.spawn(async move |cx| {
            if !available.await {
                let engines = cx.update(|cx| microphone.engines(cx)).await;
                let chosen = cx.update(|cx| prefs::get(cx).engine);
                let message = unavailable_reason(&engines, &chosen).unwrap_or_else(|| "Voice input is not available on this device.".into());
                return Err(Refused { reason: Refusal::Unavailable, message });
            }
            // The answer took a moment, in which another composer may have started.
            cx.update(|cx| running(this.read(cx))).unwrap_or(Ok(()))
        })
    }

    fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.engine = None;
        self.partial.clear();
        self.levels.clear();
        self.started_at = None;
        self.error = None;
        self.cleaning = None;
        self.sink = None;
        self._timer = None;
        self._cleanup = None;
    }

    fn end(&mut self, cx: &mut Context<Voice>) {
        self.reset();
        for waiting in self.waiting.drain(..) {
            let _ = waiting.try_send(());
        }
        cx.notify();
    }

    fn fail(&mut self, error: VoiceError, cx: &mut Context<Voice>) {
        let (note, session) = (error.code == "no-speech", self.session);
        self.end(cx);
        (self.phase, self.error) = (Phase::Error, Some(error));
        if note {
            self._timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NO_SPEECH_CLEAR).await;
                let _ = this.update(cx, |voice, cx| {
                    if voice.session == session {
                        voice.dismiss(cx);
                    }
                });
            }));
        }
    }

    fn heard(&mut self, session: usize, event: DictationEvent, cx: &mut Context<Voice>) {
        if session != self.session || !self.active() {
            return;
        }
        match event {
            DictationEvent::Started { engine } => {
                (self.phase, self.engine, self.started_at) = (Phase::Recording, Some(engine), Some(cx.background_executor().now()));
                self._timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(MAX_RECORDING).await;
                    let _ = this.update(cx, |voice, cx| voice.stop(cx));
                }));
            }
            DictationEvent::Level { level } => {
                self.levels.push(if level.is_nan() { 0. } else { level.clamp(0., 1.) });
                let older = self.levels.len().saturating_sub(LEVEL_BARS);
                self.levels.drain(..older);
            }
            DictationEvent::Partial { text } => self.partial = text,
            DictationEvent::Transcribing => {
                self.phase = Phase::Transcribing;
                self.levels.clear();
            }
            DictationEvent::Final { text } => self.transcribed(text.trim(), cx),
            DictationEvent::Audio { name, .. } => match self.microphone.sound(cx) {
                Ok(wav) => {
                    if let Some(sink) = self.sink.clone() {
                        cx.defer(move |cx| (sink.audio)(Sound { name, wav }, cx));
                    }
                }
                Err(error) => self.fail(VoiceError::new("transcription-failed", &error), cx),
            },
            DictationEvent::Error { code, message } => self.fail(VoiceError::new(&code, &message), cx),
            DictationEvent::Stopped if self.cleaning.is_some() => self.ended = true,
            DictationEvent::Stopped => self.end(cx),
        }
        cx.notify();
    }

    fn transcribed(&mut self, raw: &str, cx: &mut Context<Voice>) {
        if raw.is_empty() {
            return;
        }
        let prefs = prefs::get(cx);
        let engine = self.engine.clone().unwrap_or_default();
        let cue = prefs.correction_word.unwrap_or_default();
        let model = prefs.cleanup_model.filter(|model| !model.is_empty() && (matches!(engine.as_str(), "whisper" | "fake" | "apple") || away_engine(&engine)));
        let own = self.project.as_deref().map(|project| dictionary(Some(project), cx)).unwrap_or_default();
        let personal = dictionary(None, cx);
        let wishes = Wishes { language: &self.language, remove_fillers: prefs.remove_fillers != Some(false), cue: &cue, cleanup: model.is_some() };
        let words = transcript_words(raw, &engine, &wishes, |text| correct_speech(text, &personal, &own));
        let Some(model) = model.filter(|_| !words.is_empty()) else { return self.deliver(words, cx) };
        let (text, prompt) = (words.clone(), prefs.cleanup_prompt.unwrap_or_else(|| DEFAULT_CLEANUP.into()));
        let cleanup = host::call(move |app| async move { speech::voice_cleanup(app.state(), model, text, prompt, cue).await }, cx);
        self.clean(words, cleanup, cx);
    }

    /// Waits for the model that goes over `words`; without its answer they stay as they are.
    fn clean(&mut self, words: String, cleanup: Task<Result<String, String>>, cx: &mut Context<Voice>) {
        self.phase = Phase::Transcribing;
        self.cleaning = Some(words.clone());
        self._cleanup = Some(cx.spawn(async move |this, cx| {
            let text = cleanup.await.unwrap_or(words);
            let _ = this.update(cx, |voice, cx| voice.cleaned(text, cx));
        }));
        cx.notify();
    }

    fn cleaned(&mut self, text: String, cx: &mut Context<Voice>) {
        if self.cleaning.take().is_none() {
            return;
        }
        self.deliver(text, cx);
        if self.ended {
            self.end(cx);
        }
        cx.notify();
    }

    fn deliver(&mut self, text: String, cx: &mut Context<Voice>) {
        if text.trim().is_empty() {
            return;
        }
        if let Some(sink) = self.sink.clone() {
            cx.defer(move |cx| (sink.text)(text, cx));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;

    /// A microphone that does what the test says and writes down what it was asked.
    #[derive(Default)]
    pub struct Fake {
        pub log: RefCell<Vec<String>>,
        pub events: RefCell<Vec<Sender<DictationEvent>>>,
        pub refuses: RefCell<Option<String>>,
        pub engines: RefCell<Vec<VoiceEngine>>,
        pub unavailable: RefCell<bool>,
    }

    impl Fake {
        pub fn say(&self, event: DictationEvent) {
            let _ = self.events.borrow().last().unwrap().try_send(event);
        }

        pub fn started(&self) {
            self.say(DictationEvent::Started { engine: "fake".into() });
        }
    }

    impl Microphone for Fake {
        fn start(&self, options: DictationOptions, _: &App) -> (Receiver<DictationEvent>, Task<Result<(), String>>) {
            let engine = options.engine.map(|engine| format!(" {engine}")).unwrap_or_default();
            self.log.borrow_mut().push(format!("start {}{engine}", if options.mode == DictationMode::Audio { "audio" } else { "transcribe" }));
            let (sender, events) = async_channel::unbounded();
            self.events.borrow_mut().push(sender);
            (events, Task::ready(self.refuses.borrow().clone().map_or(Ok(()), Err)))
        }

        fn stop(&self, _: &App) {
            self.log.borrow_mut().push("stop".into());
        }

        fn cancel(&self, _: &App) {
            self.log.borrow_mut().push("cancel".into());
        }

        fn sound(&self, _: &App) -> Result<Vec<u8>, String> {
            Ok(vec![7; 3244])
        }

        fn language(&self, _: &App) -> Task<String> {
            Task::ready("en".into())
        }

        fn engines(&self, _: &App) -> Task<Vec<VoiceEngine>> {
            Task::ready(self.engines.borrow().clone())
        }

        fn available(&self, _: &App) -> Task<bool> {
            Task::ready(!*self.unavailable.borrow())
        }
    }

    /// The app's voice input over a fake microphone.
    pub fn fake(cx: &mut TestAppContext) -> (Entity<Voice>, Rc<Fake>) {
        let microphone = Rc::new(Fake::default());
        let voice = cx.update(|cx| with(microphone.clone(), cx));
        (voice, microphone)
    }

    type Got = Rc<RefCell<Vec<String>>>;

    fn sink() -> (Sink, Got) {
        let got = Got::default();
        let (text, audio) = (got.clone(), got.clone());
        let sink = Sink {
            text: Rc::new(move |words, _| text.borrow_mut().push(format!("text {words}"))),
            audio: Rc::new(move |sound, _| audio.borrow_mut().push(format!("audio {} {}", sound.name, sound.wav.len()))),
        };
        (sink, got)
    }

    fn setup(cx: &mut TestAppContext) -> (Entity<Voice>, Rc<Fake>, EntityId) {
        crate::host::tests::host(cx, |_| {});
        let (voice, microphone) = fake(cx);
        let owner = cx.new(|_| ()).entity_id();
        (voice, microphone, owner)
    }

    fn begin(voice: &Entity<Voice>, owner: EntityId, mode: DictationMode, cx: &mut TestAppContext) -> Got {
        let (sink, got) = sink();
        voice.update(cx, |voice, cx| voice.start(owner, mode, None, sink, cx));
        cx.run_until_parked();
        got
    }

    fn done(microphone: &Fake, text: &str, cx: &mut TestAppContext) {
        microphone.say(DictationEvent::Final { text: text.into() });
        microphone.say(DictationEvent::Stopped);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_dictation_goes_from_start_to_text_once(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        let got = begin(&voice, owner, DictationMode::Transcribe, cx);
        assert_eq!(voice.read_with(cx, |voice, _| (voice.phase, voice.started_at)), (Phase::Preparing, None));
        microphone.started();
        for level in [0.4, 7., f32::NAN] {
            microphone.say(DictationEvent::Level { level });
        }
        microphone.say(DictationEvent::Partial { text: "hello wor".into() });
        cx.run_until_parked();
        voice.read_with(cx, |voice, _| {
            assert_eq!((voice.phase, voice.engine.as_deref(), voice.partial.as_str(), voice.levels.as_slice()), (Phase::Recording, Some("fake"), "hello wor", &[0.4, 1., 0.][..]));
            assert!(voice.started_at.is_some());
        });
        voice.update(cx, |voice, cx| voice.stop(cx));
        microphone.say(DictationEvent::Transcribing);
        cx.run_until_parked();
        assert_eq!(voice.read_with(cx, |voice, _| (voice.phase, voice.levels.len())), (Phase::Transcribing, 0));
        done(&microphone, " hello world ", cx);
        assert_eq!(*got.borrow(), ["text hello world"]);
        assert_eq!(voice.read_with(cx, |voice, _| (voice.phase, voice.partial.clone(), voice.started_at)), (Phase::Idle, String::new(), None));
        assert_eq!(*microphone.log.borrow(), ["start transcribe", "stop"]);
    }

    #[gpui_kit::test]
    fn a_second_start_is_ignored_and_a_dropped_recording_writes_nothing(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        voice.update(cx, |voice, cx| voice.cancel(cx));
        let first = begin(&voice, owner, DictationMode::Transcribe, cx);
        microphone.started();
        begin(&voice, owner, DictationMode::Audio, cx);
        assert_eq!(voice.read_with(cx, |voice, _| voice.mode), DictationMode::Transcribe);
        voice.update(cx, |voice, cx| voice.cancel(cx));
        let second = begin(&voice, owner, DictationMode::Transcribe, cx);
        microphone.started();
        let old = microphone.events.borrow()[0].clone();
        let _ = old.try_send(DictationEvent::Final { text: "old words".into() });
        let _ = old.try_send(DictationEvent::Stopped);
        cx.run_until_parked();
        assert!(first.borrow().is_empty() && second.borrow().is_empty());
        assert_eq!(voice.read_with(cx, |voice, _| voice.phase), Phase::Recording);
        assert_eq!(*microphone.log.borrow(), ["start transcribe", "cancel", "start transcribe"]);
    }

    #[gpui_kit::test]
    fn a_recording_ends_by_itself_after_five_minutes(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        let got = begin(&voice, owner, DictationMode::Transcribe, cx);
        microphone.started();
        cx.run_until_parked();
        cx.executor().advance_clock(MAX_RECORDING - Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(microphone.log.borrow().len(), 1);
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(*microphone.log.borrow(), ["start transcribe", "stop"]);
        done(&microphone, "long talk", cx);
        assert_eq!(*got.borrow(), ["text long talk"]);
    }

    #[gpui_kit::test]
    fn finish_waits_for_the_words_and_a_sound_arrives_as_a_file(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        let got = begin(&voice, owner, DictationMode::Transcribe, cx);
        microphone.started();
        cx.run_until_parked();
        let seen = Rc::new(RefCell::new(None));
        let (finished, after, heard) = (voice.update(cx, |voice, cx| voice.finish(cx)), got.clone(), seen.clone());
        cx.spawn(async move |_| {
            finished.await;
            *heard.borrow_mut() = Some(after.borrow().clone());
        })
        .detach();
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), None);
        done(&microphone, "send this", cx);
        assert_eq!(*seen.borrow(), Some(vec!["text send this".to_string()]));

        let got = begin(&voice, owner, DictationMode::Audio, cx);
        microphone.started();
        microphone.say(DictationEvent::Audio { name: "voice.wav".into(), seconds: 0.1 });
        microphone.say(DictationEvent::Stopped);
        cx.run_until_parked();
        assert_eq!(*got.borrow(), ["audio voice.wav 3244"]);
        assert_eq!(voice.read_with(cx, |voice, _| voice.phase), Phase::Idle);
    }

    #[gpui_kit::test]
    fn an_error_stays_until_it_is_dismissed_and_silence_goes_by_itself(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        *microphone.refuses.borrow_mut() = Some("microphone-blocked: Allow Microphone.".into());
        begin(&voice, owner, DictationMode::Transcribe, cx);
        assert_eq!(voice.read_with(cx, |voice, _| voice.error.clone()), Some(VoiceError { code: "microphone-blocked", label: "Mic blocked", message: "Allow Microphone.".into() }));
        *microphone.refuses.borrow_mut() = None;
        begin(&voice, owner, DictationMode::Transcribe, cx);
        assert_eq!(voice.read_with(cx, |voice, _| (voice.phase, voice.error.clone())), (Phase::Preparing, None));
        microphone.started();
        microphone.say(DictationEvent::Error { code: "transcription-failed".into(), message: "busy".into() });
        microphone.say(DictationEvent::Stopped);
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(voice.read_with(cx, |voice, _| voice.phase), Phase::Error);
        voice.update(cx, |voice, cx| voice.dismiss(cx));
        assert_eq!(voice.read_with(cx, |voice, _| voice.phase), Phase::Idle);

        begin(&voice, owner, DictationMode::Transcribe, cx);
        microphone.say(DictationEvent::Error { code: "no-speech".into(), message: String::new() });
        cx.run_until_parked();
        assert_eq!(voice.read_with(cx, |voice, _| voice.error.clone().unwrap().message), "No speech heard");
        cx.executor().advance_clock(NO_SPEECH_CLEAR);
        cx.run_until_parked();
        assert_eq!(voice.read_with(cx, |voice, _| voice.phase), Phase::Idle);
    }

    #[test]
    fn an_error_of_any_shape_has_a_name_and_a_sentence() {
        assert_eq!(VoiceError::read("something odd: with a colon"), VoiceError { code: "start-failed", label: "Could not start", message: "something odd: with a colon".into() });
        assert_eq!(VoiceError::read("unavailable: Download the model.").code, "unavailable");
    }

    #[gpui_kit::test]
    fn a_cleanup_writes_one_text_however_it_ends(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        for (action, written) in [("done", Some("corrected")), ("skip", Some("draft")), ("fail", Some("draft")), ("cancel", None)] {
            let got = begin(&voice, owner, DictationMode::Transcribe, cx);
            microphone.started();
            cx.run_until_parked();
            let (answer, cleaned) = async_channel::bounded::<Result<String, String>>(1);
            voice.update(cx, |voice, cx| {
                let cleanup = cx.background_spawn(async move { cleaned.recv().await.unwrap_or_else(|_| Err("gone".into())) });
                voice.clean("draft".into(), cleanup, cx);
            });
            microphone.say(DictationEvent::Stopped);
            cx.run_until_parked();
            assert!(voice.read_with(cx, |voice, _| voice.phase == Phase::Transcribing && voice.cleaning()), "{action}");
            match action {
                "done" => drop(answer.try_send(Ok("corrected".into()))),
                "fail" => drop(answer.try_send(Err("no model".into()))),
                "skip" => voice.update(cx, |voice, cx| voice.skip_cleanup(cx)),
                _ => voice.update(cx, |voice, cx| voice.cancel(cx)),
            }
            let _ = answer.try_send(Ok("late".into()));
            cx.run_until_parked();
            assert_eq!(*got.borrow(), written.map(|text| format!("text {text}")).into_iter().collect::<Vec<_>>(), "{action}");
            assert!(!voice.read_with(cx, |voice, _| voice.active()), "{action}");
        }
    }

    #[gpui_kit::test]
    fn a_held_key_records_while_it_is_down_and_a_short_press_goes_on(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        let chord = Keystroke::parse("cmd-shift-d").unwrap();
        let press = |cx: &mut TestAppContext| {
            let before = voice.read_with(cx, |voice, _| voice.session());
            begin(&voice, owner, DictationMode::Transcribe, cx);
            voice.update(cx, |voice, cx| voice.pressed(before, &chord, cx));
        };
        press(cx);
        microphone.started();
        cx.run_until_parked();
        voice.update(cx, |voice, cx| voice.released(Release::Key(&chord), cx));
        assert_eq!(microphone.log.borrow().len(), 1);
        voice.update(cx, |voice, cx| voice.cancel(cx));
        press(cx);
        microphone.started();
        cx.run_until_parked();
        cx.executor().advance_clock(HOLD);
        voice.update(cx, |voice, cx| voice.released(Release::Modifiers(Modifiers::command()), cx));
        assert_eq!(microphone.log.borrow().last().unwrap(), "stop");
        voice.update(cx, |voice, cx| voice.cancel(cx));
        // Looked at late, a short press is still short.
        press(cx);
        microphone.started();
        cx.run_until_parked();
        let down = cx.executor().now();
        cx.executor().advance_clock(HOLD);
        voice.update(cx, |voice, cx| voice.released_at(Release::Modifiers(Modifiers::none()), down, cx));
        assert!(voice.read_with(cx, |voice, _| voice.active() && !voice.stopping));
    }

    #[gpui_kit::test]
    fn a_command_is_refused_with_a_reason_and_never_ends_anothers_recording(cx: &mut TestAppContext) {
        let (voice, microphone, owner) = setup(cx);
        let other = cx.new(|_| ()).entity_id();
        let ask = |cx: &mut TestAppContext| {
            let answer = cx.update(|cx| Voice::may_start(&voice, owner, cx));
            cx.run_until_parked();
            ade_host::shell::task::block_on(answer)
        };
        assert_eq!(ask(cx), Ok(()));
        begin(&voice, other, DictationMode::Transcribe, cx);
        assert_eq!(ask(cx).unwrap_err().reason, Refusal::Busy);
        voice.update(cx, |voice, cx| voice.cancel(cx));
        begin(&voice, owner, DictationMode::Transcribe, cx);
        assert_eq!(ask(cx), Ok(()));
        voice.update(cx, |voice, cx| voice.cancel(cx));
        *microphone.unavailable.borrow_mut() = true;
        assert_eq!(ask(cx), Err(Refused { reason: Refusal::Unavailable, message: "Voice input is not available on this device.".into() }));
        *microphone.engines.borrow_mut() = vec![engine("whisper", EngineKind::Local, Some("  No model. "))];
        assert_eq!(ask(cx).unwrap_err().message, "No model.");
    }

    fn engine(id: &str, kind: EngineKind, reason: Option<&str>) -> VoiceEngine {
        VoiceEngine { id: id.into(), kind, label: id.into(), available: reason.is_none(), live: false, reason: reason.map(Into::into) }
    }

    #[test]
    fn the_reason_is_the_chosen_engines_or_the_last_of_this_device() {
        let engines = [engine("apple", EngineKind::Local, Some("speech")), engine("whisper", EngineKind::Local, Some("ffmpeg")), engine("openai", EngineKind::Cloud, Some("key"))];
        let reason = |chosen: &str| unavailable_reason(&engines, chosen).unwrap();
        assert_eq!([reason("auto"), reason("apple"), reason("openai")], ["ffmpeg", "speech", "key"]);
        assert_eq!(unavailable_reason(&engines[..1], "whisper").as_deref(), Some("speech"));
        assert_eq!(unavailable_reason(&[engine("fake", EngineKind::Local, None)], "auto"), None);
    }

    #[test]
    fn a_transcript_stands_apart_from_the_words_around_it() {
        let insert = |draft: &str, words: &str, at: std::ops::Range<usize>| format!("{}{}{}", &draft[..at.start], transcript_insertion(draft, at.clone(), words), &draft[at.end..]);
        for (draft, words, at, after) in [
            ("", "  hello world ", 0..0, "hello world"),
            ("Fix the bug", "in the parser", 11..11, "Fix the bug in the parser"),
            ("Fix the bug ", "in the parser", 12..12, "Fix the bug in the parser"),
            ("Fix  parser", "the", 4..4, "Fix the parser"),
            ("Fixparser", "the", 3..3, "Fix the parser"),
            ("line one\n", "line two", 9..9, "line one\nline two"),
            ("Done", ", then test", 4..4, "Done, then test"),
            ("(", "note", 1..1, "(note"),
            ("say .", "this", 4..4, "say this."),
            ("Fix the old parser", "new", 8..11, "Fix the new parser"),
            ("abc", "   ", 3..3, "abc"),
        ] {
            assert_eq!(insert(draft, words, at), after);
        }
    }
}
