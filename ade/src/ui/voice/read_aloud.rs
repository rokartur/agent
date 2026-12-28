//! Reading a reply aloud (`read-aloud.ts`, `read-aloud-sound.ts`, `read-aloud-bar.tsx`), at T3 Code's four speeds. The
//! voice is the system's, or one the app makes the sound of: a local model or a cloud provider, as chosen in Settings.
//! A window has one reader; the thread, the bar over the composer and every reply's button show it.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, App, Context, Entity, Global, Role, SharedString, Task, WeakEntity, Window, WindowId, div, px};

use super::reading::{self, Chunk, SPEECH_CHUNK, SPEEDS, SpokenWord};
use super::sound::{self, Sound, System, Told};
use super::{prefs, prefs::MediaPrefs};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::select::{self, Select};
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{self, Go, Page};

/// What a device reads with once local voices are chosen, until another is.
pub const DEFAULT_LOCAL_VOICE: &str = "kokoro-82m";
const SET_UP: &str = "Set up reading aloud in Settings → Voice.";
const NO_SOUND: &str = "The sound does not play. Check the sound output of this computer and try again.";
const FAILED: &str = "Could not read aloud.";
/// Pieces of sound kept; one is a few sentences, under 2 MB.
const KEPT: usize = 24;
/// How often the word that sounds is looked for.
const LOOK: Duration = Duration::from_millis(60);
/// How long a sound that plays may stay at one place: opening the output of a computer without a working sound device
/// can hang for minutes.
const STUCK: Duration = Duration::from_secs(10);
/// How long a reading that starts amid a piece waits for the places of its words.
const PLACING: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Error,
}

/// What a voice tells the reader of the piece it says.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Started,
    /// It reached the word at this place of the piece.
    Word(Range<usize>),
    Ended,
    /// With what the user is told; None for the reader's own words.
    Failed(Option<SharedString>),
    /// The voice is not set up and the user was led to where it is, so there is nothing to say.
    NotSetUp,
}

type Tell = Rc<dyn Fn(Event, &mut App)>;

/// What speaks.
trait Voice {
    /// Says `text` from `from`, a place in it.
    fn speak(&mut self, text: &str, from: usize, rate: f64, tell: Tell, cx: &mut App);
    fn cancel(&mut self, cx: &mut App);
    fn pause(&mut self, cx: &mut App);
    fn resume(&mut self, cx: &mut App);
    /// Whether it makes a sound first and plays it then; the rest is for one that does.
    fn is_made(&self) -> bool {
        false
    }
    fn has(&self, _text: &str, _: &App) -> bool {
        false
    }
    /// Makes the sound of `text` ahead of its turn.
    fn prepare(&mut self, _text: &str, _: &mut App) {}
    /// Changes the speed of what plays now.
    fn set_rate(&mut self, _rate: f64, _: &mut App) {}
    /// The reading is over.
    fn done(&mut self, _: &mut App) {}
}

pub struct Reader {
    window: WindowId,
    pub status: Status,
    /// Which reply is read: `<session>-<row>`.
    pub owner: Option<SharedString>,
    /// The view no longer follows the word.
    pub detached: bool,
    /// Whether the reading leaves out code, as it did when it began.
    pub skip_code: bool,
    /// The whole spoken text, and the word that is said in it.
    pub text: SharedString,
    pub word: Range<usize>,
    /// What the voice was last given to say.
    saying: SharedString,
    pub rate: f64,
    pub error: SharedString,
    chunks: Vec<Chunk>,
    voice: Option<Box<dyn Voice>>,
    /// Which engine `voice` is, to make another once the choice changed.
    engine: String,
    /// Counts pieces, so that what a cancelled one tells is dropped.
    token: u64,
    claim: Option<u64>,
    /// The speed changed while paused: the piece starts again at the new speed on a resume.
    restart: bool,
    /// The reply a click found nothing to read in.
    nothing: Option<SharedString>,
    handle: Option<AnyWindowHandle>,
}

/// The reader of each window.
#[derive(Default)]
struct Readers(HashMap<WindowId, Entity<Reader>>);

impl Global for Readers {}

/// The window's reader.
pub fn reader(window: &Window, cx: &mut App) -> Entity<Reader> {
    // What a closed window was reading goes silent, as it did with the page.
    if !cx.has_global::<Readers>() {
        cx.on_window_closed(|cx, closed| {
            if let Some(reader) = cx.global_mut::<Readers>().0.remove(&closed) {
                reader.update(cx, |reader, cx| reader.stop(None, cx));
            }
        })
        .detach();
    }
    let handle = window.window_handle();
    let id = handle.window_id();
    if let Some(reader) = cx.default_global::<Readers>().0.get(&id) {
        return reader.clone();
    }
    let rate = prefs::get(cx).read_aloud_rate;
    let reader = cx.new(|_| Reader::new(id, rate, Some(handle)));
    cx.default_global::<Readers>().0.insert(id, reader.clone());
    reader
}

fn engine_of(prefs: &MediaPrefs) -> &str {
    prefs.read_aloud_engine.as_deref().unwrap_or("system")
}

/// Whether to offer reading, as the choice in Settings stands now.
pub fn available(cx: &App) -> bool {
    engine_of(&prefs::get(cx)) != "off"
}

impl Reader {
    fn new(window: WindowId, rate: f64, handle: Option<AnyWindowHandle>) -> Reader {
        Reader {
            window,
            status: Status::Idle,
            owner: None,
            detached: false,
            skip_code: true,
            text: SharedString::default(),
            word: 0..0,
            saying: SharedString::default(),
            rate,
            error: SharedString::default(),
            chunks: Vec::new(),
            voice: None,
            engine: String::new(),
            token: 0,
            claim: None,
            restart: false,
            nothing: None,
            handle,
        }
    }

    pub fn is(&self, owner: &str) -> bool {
        self.owner.as_deref() == Some(owner)
    }

    /// The word being said, for a caption.
    pub fn said(&self) -> SharedString {
        self.text.get(self.word.clone()).unwrap_or_default().to_string().into()
    }

    /// The engine chosen in Settings; false when reading is off.
    fn choose(&mut self, cx: &mut Context<Reader>) -> bool {
        let prefs = prefs::get(cx);
        let engine = engine_of(&prefs);
        if engine == "off" {
            return false;
        }
        let kind = if engine == "system" { "system" } else { "made" };
        if self.voice.is_none() || self.engine != kind && self.engine != "test" {
            if let Some(mut voice) = self.voice.take() {
                voice.cancel(cx);
            }
            self.engine = kind.into();
            self.voice = Some(if kind == "system" { Box::<Spoken>::default() } else { Box::new(Made(cx.new(|_| Sounds { window: self.handle, ..Default::default() }))) });
        }
        true
    }

    /// Reads the reply `markdown` for `owner` in place of any reading; false when there is nothing to read.
    pub fn read(&mut self, owner: &str, markdown: &str, cx: &mut Context<Reader>) -> bool {
        let text = reading::speakable_text(markdown, prefs::get(cx).skip_code_blocks);
        let read = self.read_text(owner, text.into(), 0, cx);
        if !read {
            self.nothing = Some(owner.to_string().into());
            cx.notify();
        }
        read
    }

    /// Reads `text` as it is, from the place `from`.
    pub fn read_text(&mut self, owner: &str, text: SharedString, from: usize, cx: &mut Context<Reader>) -> bool {
        self.nothing = None;
        let reads = self.owner.is_some();
        if reads && let Some(voice) = &mut self.voice {
            voice.cancel(cx);
        }
        if !self.choose(cx) {
            return false;
        }
        let made = self.voice.as_ref().is_some_and(|voice| voice.is_made());
        let chunks = if made { reading::speech_pieces(&text) } else { reading::speech_chunks(&text, SPEECH_CHUNK) };
        if chunks.is_empty() {
            return false;
        }
        self.begin(owner, text, chunks, from, cx);
        true
    }

    fn begin(&mut self, owner: &str, text: SharedString, chunks: Vec<Chunk>, from: usize, cx: &mut Context<Reader>) {
        self.token += 1;
        self.release(cx);
        self.restart = false;
        (self.chunks, self.owner, self.text) = (chunks, Some(owner.to_string().into()), text);
        (self.detached, self.error, self.skip_code) = (false, SharedString::default(), prefs::get(cx).skip_code_blocks);
        self.claim(cx);
        self.speak(from.min(self.text.len().saturating_sub(1)), false, cx);
    }

    fn claim(&mut self, cx: &mut Context<Reader>) {
        let me = cx.weak_entity();
        let window = self.window;
        // Pausing the sound before may be this reader's own, which is being changed now: only the claim is given up.
        self.release(cx);
        self.claim = Some(sound::claim(
            window,
            move |cx| {
                cx.defer({
                    let me = me.clone();
                    move |cx| drop(me.update(cx, |this, cx| this.pause(cx)))
                })
            },
            cx,
        ));
    }

    fn release(&mut self, cx: &mut Context<Reader>) {
        if let Some(claim) = self.claim.take() {
            sound::release(self.window, claim, cx);
        }
    }

    fn rest(&mut self, status: Status, error: SharedString, cx: &mut Context<Reader>) {
        self.token += 1;
        self.release(cx);
        if let Some(voice) = &mut self.voice {
            voice.done(cx);
        }
        self.chunks.clear();
        self.restart = false;
        (self.status, self.owner, self.text, self.word, self.error) = (status, None, SharedString::default(), 0..0, error);
        cx.notify();
    }

    /// Speaks from `offset` of the text to the end of its piece, then the pieces after it.
    fn speak(&mut self, offset: usize, goes_on: bool, cx: &mut Context<Reader>) {
        let at = self.chunks.iter().position(|chunk| offset < chunk.end());
        let (Some(at), Some(mut voice)) = (at, self.voice.take()) else { return self.rest(Status::Idle, SharedString::default(), cx) };
        let chunk = self.chunks[at].clone();
        let from = offset.max(chunk.start);
        self.token += 1;
        let token = self.token;
        // Sound that is here already goes on without a word of preparing.
        if !(goes_on && voice.has(&chunk.text, cx)) {
            self.status = Status::Loading;
        }
        self.word = from..from;
        self.saying = chunk.text[from - chunk.start..].to_string().into();
        let me = cx.weak_entity();
        let tell: Tell = Rc::new(move |event, cx| drop(me.update(cx, |this, cx| this.hear(token, at, event, cx))));
        voice.speak(&chunk.text, from - chunk.start, self.rate, tell, cx);
        self.voice = Some(voice);
        cx.notify();
    }

    fn hear(&mut self, token: u64, at: usize, event: Event, cx: &mut Context<Reader>) {
        if token != self.token {
            return;
        }
        let next = self.chunks.get(at + 1).cloned();
        match event {
            Event::Started => {
                if self.status == Status::Loading {
                    self.status = Status::Playing;
                }
                if let (Some(next), Some(voice)) = (next, &mut self.voice) {
                    voice.prepare(&next.text, cx);
                }
            }
            Event::Word(word) => {
                let from = self.chunks[at].start + word.start;
                // Some voices give no length: the word then goes on to the next blank.
                let length = if word.is_empty() { reading::word_length(&self.text, from) } else { word.len() };
                self.word = from..from + length;
                #[cfg(feature = "driver")]
                sound::heard::word(&self.said());
            }
            Event::Ended => match next {
                Some(next) => self.speak(next.start, true, cx),
                None => self.rest(Status::Idle, SharedString::default(), cx),
            },
            Event::NotSetUp => self.rest(Status::Idle, SharedString::default(), cx),
            Event::Failed(why) => self.rest(Status::Error, why.unwrap_or_else(|| FAILED.into()), cx),
        }
        cx.notify();
    }

    /// Stops the reading; with an owner, only when it is that owner's.
    pub fn stop(&mut self, owner: Option<&str>, cx: &mut Context<Reader>) {
        let Some(reads) = &self.owner else {
            if self.status == Status::Error && owner.is_none() {
                self.rest(Status::Idle, SharedString::default(), cx);
            }
            return;
        };
        if owner.is_some_and(|owner| owner != reads.as_ref()) {
            return;
        }
        if let Some(voice) = &mut self.voice {
            voice.cancel(cx);
        }
        self.rest(Status::Idle, SharedString::default(), cx);
    }

    pub fn pause(&mut self, cx: &mut Context<Reader>) {
        if !matches!(self.status, Status::Playing | Status::Loading) {
            return;
        }
        if let Some(voice) = &mut self.voice {
            voice.pause(cx);
        }
        self.status = Status::Paused;
        cx.notify();
    }

    pub fn resume(&mut self, cx: &mut Context<Reader>) {
        if self.status != Status::Paused {
            return;
        }
        self.claim(cx);
        let restart = std::mem::take(&mut self.restart);
        let Some(voice) = &mut self.voice else { return };
        if restart {
            voice.cancel(cx);
            return self.speak(self.word.start, false, cx);
        }
        voice.resume(cx);
        self.status = Status::Playing;
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Reader>) {
        if self.status == Status::Paused { self.resume(cx) } else { self.pause(cx) }
    }

    /// Whether the thread keeps the word in view.
    pub fn follow(&mut self, follows: bool, cx: &mut Context<Reader>) {
        if self.owner.is_some() && self.detached == follows {
            self.detached = !follows;
            cx.notify();
        }
    }

    pub fn set_rate(&mut self, rate: f64, cx: &mut Context<Reader>) {
        if !SPEEDS.contains(&rate) || rate == self.rate {
            return;
        }
        prefs::change(|prefs| prefs.read_aloud_rate = rate, cx);
        self.rate = rate;
        cx.notify();
        if self.owner.is_none() {
            return;
        }
        let Some(voice) = &mut self.voice else { return };
        if voice.is_made() {
            return voice.set_rate(rate, cx);
        }
        if self.status == Status::Paused {
            self.restart = true;
            return;
        }
        voice.cancel(cx);
        self.speak(self.word.start, false, cx);
    }
}

/// A voice of the system.
#[derive(Default)]
struct Spoken {
    voice: Option<System>,
    paused: Rc<Cell<bool>>,
    heard: Option<Task<()>>,
}

impl Voice for Spoken {
    fn speak(&mut self, text: &str, from: usize, rate: f64, tell: Tell, cx: &mut App) {
        let part = text[from..].to_string();
        let chosen = prefs::get(cx).read_aloud_voice;
        // Never another voice in place of the one the person chose.
        let Some((voice, told)) = System::speak(&part, chosen.as_deref(), rate as f32) else {
            return cx.defer(move |cx| tell(Event::Failed(None), cx));
        };
        self.voice = Some(voice);
        self.paused = Rc::default();
        let paused = self.paused.clone();
        self.heard = Some(cx.spawn(async move |cx| {
            let mut estimate: Option<Task<()>> = None;
            while let Ok(event) = told.recv().await {
                match event {
                    Told::Started => {
                        cx.update(|cx| tell(Event::Started, cx));
                        estimate = Some(cx.update(|cx| estimated(part.clone(), from, rate, paused.clone(), tell.clone(), cx)));
                    }
                    Told::Word(at, length) => {
                        estimate = None;
                        let place = |units: usize| from + place_of(&part, units);
                        cx.update(|cx| tell(Event::Word(place(at)..place(at + length)), cx));
                    }
                    Told::Ended => {
                        drop(estimate.take());
                        return cx.update(|cx| tell(Event::Ended, cx));
                    }
                }
            }
        }));
    }

    fn cancel(&mut self, _: &mut App) {
        (self.voice, self.heard) = (None, None);
    }

    fn pause(&mut self, _: &mut App) {
        self.paused.set(true);
        if let Some(voice) = &self.voice {
            voice.pause();
        }
    }

    fn resume(&mut self, _: &mut App) {
        self.paused.set(false);
        if let Some(voice) = &self.voice {
            voice.resume();
        }
    }
}

/// The byte at `units` UTF-16 units into `text`.
fn place_of(text: &str, units: usize) -> usize {
    let mut passed = 0;
    text.char_indices()
        .find(|(_, char)| {
            let here = passed >= units;
            passed += char.len_utf16();
            here
        })
        .map_or(text.len(), |(at, _)| at)
}

/// Some voices tell of no words. Then the places are guessed, until the first one that is told.
fn estimated(text: String, from: usize, rate: f64, paused: Rc<Cell<bool>>, tell: Tell, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let wait = |ms: f64| cx.background_executor().timer(Duration::from_secs_f64(ms / 1000.));
        wait(120.).await;
        for word in reading::words(&text) {
            while paused.get() {
                wait(120.).await;
            }
            let letters = text[word.clone()].chars().count() as f64;
            cx.update(|cx| tell(Event::Word(from + word.start..from + word.end), cx));
            wait((220. + letters * 34.).min(780.) / rate).await;
        }
    })
}

type Times = Vec<Option<(f64, f64)>>;

/// The sound of a piece.
struct Piece {
    wav: Option<Rc<Vec<u8>>>,
    words: Rc<Vec<SpokenWord>>,
    /// When the words are heard, None for one that is estimated; missing until the word timing has told.
    times: Option<Rc<Times>>,
    placing: Option<Task<()>>,
    _made: Option<Task<()>>,
}

/// The piece whose turn it is.
struct Turn {
    key: String,
    from: usize,
    tell: Tell,
    /// Its sound waits for the places of its words, no longer than this lasts.
    waits: Option<Task<()>>,
    /// Its words, once it plays.
    look: Option<Task<()>>,
    told: Option<usize>,
}

/// A voice whose sound the app makes. Each piece of a reply comes as a WAV. The next one is asked for while one plays,
/// and the last ones are kept, so that a jump back to a word, or another speed, is neither waited nor paid for twice.
#[derive(Default)]
struct Sounds {
    window: Option<AnyWindowHandle>,
    pieces: HashMap<String, Piece>,
    /// Their keys, the one used last at the end.
    order: VecDeque<String>,
    player: Option<Box<dyn Sound>>,
    turn: Option<Turn>,
    /// The host's name for the reading that runs; empty without one.
    reading: String,
    readings: u64,
    /// Whether the voice of this reading can read, asked once.
    ready: Option<Rc<async_lock::OnceCell<Result<(), Refused>>>>,
    paused: bool,
    rate: f64,
}

#[derive(Clone, Debug)]
enum Refused {
    NotSetUp,
    Because(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
struct Choice {
    engine: String,
    model: Option<String>,
    voice: Option<String>,
}

impl Choice {
    fn now(cx: &App) -> Choice {
        let prefs = prefs::get(cx);
        let engine = engine_of(&prefs).to_string();
        let own = prefs.read_aloud_choices.as_ref().and_then(|choices| choices.get(&engine)).cloned().unwrap_or_default();
        let model = if engine == "local" { Some(own.model.unwrap_or_else(|| DEFAULT_LOCAL_VOICE.into())) } else { own.model };
        Choice { engine, model, voice: own.voice }
    }

    fn key(&self, text: &str) -> String {
        [&self.engine, self.model.as_deref().unwrap_or_default(), self.voice.as_deref().unwrap_or_default(), text].join("\n")
    }

    /// Whether the voice can read: a local one is on this device, a provider has its key.
    async fn can_read(self, app: ade_host::shell::AppHandle) -> Result<bool, String> {
        use ade_host::speech::{self, KeySource, ModelState};
        if self.engine == "local" {
            let models = speech::reading::read_aloud_models(app.state());
            return Ok(models.models.iter().any(|model| Some(&model.id) == self.model.as_ref() && model.state == ModelState::Installed));
        }
        let cloud = speech::voice_cloud(app).await?;
        Ok(cloud.providers.iter().any(|provider| provider.id.id() == self.engine && provider.key != KeySource::None))
    }
}

struct Made(Entity<Sounds>);

impl Voice for Made {
    fn speak(&mut self, text: &str, from: usize, rate: f64, tell: Tell, cx: &mut App) {
        self.0.update(cx, |sounds, cx| {
            sounds.quiet();
            (sounds.paused, sounds.rate) = (false, rate);
            let key = sounds.make(text, cx);
            sounds.turn = Some(Turn { key: key.clone(), from, tell, waits: None, look: None, told: None });
            if sounds.pieces.get(&key).is_some_and(|piece| piece.wav.is_some()) {
                sounds.arrived(&key, cx);
            }
        });
    }

    fn cancel(&mut self, cx: &mut App) {
        self.done(cx);
    }

    fn pause(&mut self, cx: &mut App) {
        self.0.update(cx, |sounds, _| {
            sounds.paused = true;
            if let Some(player) = &mut sounds.player {
                player.pause();
            }
        });
    }

    fn resume(&mut self, cx: &mut App) {
        self.0.update(cx, |sounds, cx| {
            sounds.paused = false;
            if let Some(from) = sounds.player.as_ref().map(|player| player.position()) {
                sounds.start(from, cx);
            }
        });
    }

    fn is_made(&self) -> bool {
        true
    }

    fn has(&self, text: &str, cx: &App) -> bool {
        self.0.read(cx).pieces.get(&Choice::now(cx).key(text)).is_some_and(|piece| piece.wav.is_some())
    }

    fn prepare(&mut self, text: &str, cx: &mut App) {
        self.0.update(cx, |sounds, cx| drop(sounds.make(text, cx)));
    }

    fn set_rate(&mut self, rate: f64, cx: &mut App) {
        self.0.update(cx, |sounds, _| {
            sounds.rate = rate;
            if let Some(player) = &mut sounds.player {
                player.set_rate(rate as f32);
            }
        });
    }

    fn done(&mut self, cx: &mut App) {
        self.0.update(cx, |sounds, cx| sounds.done(cx));
    }
}

impl Sounds {
    fn quiet(&mut self) {
        (self.player, self.turn) = (None, None);
    }

    fn done(&mut self, cx: &mut Context<Sounds>) {
        self.quiet();
        if self.reading.is_empty() {
            return;
        }
        let reading = std::mem::take(&mut self.reading);
        self.ready = None;
        // What was still being made, or its words found, comes to nothing: the next reading asks for its own.
        self.pieces.retain(|_, piece| {
            piece.placing = None;
            piece.wav.is_some()
        });
        self.order.retain(|key| self.pieces.contains_key(key));
        host::blocking(move |app| ade_host::speech::reading::read_aloud_stop(app.state(), reading), cx).detach();
    }

    /// Asks for the sound of `text`, unless it is here or on its way, and names it.
    fn make(&mut self, text: &str, cx: &mut Context<Sounds>) -> String {
        let choice = Choice::now(cx);
        let key = choice.key(text);
        if self.reading.is_empty() {
            self.readings += 1;
            self.reading = format!("{}-{}-{}", std::process::id(), cx.entity_id(), self.readings);
        }
        self.order.retain(|kept| *kept != key);
        self.order.push_back(key.clone());
        if self.pieces.contains_key(&key) {
            return key;
        }
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.pieces.remove(&old);
            }
        }
        let (words, reading, said) = (Rc::new(reading::spoken_words(text)), self.reading.clone(), text.to_string());
        let ready = self.ready.get_or_insert_with(Rc::default).clone();
        let (window, wanted) = (self.window, key.clone());
        let made = cx.spawn(async move |this: WeakEntity<Sounds>, cx| {
            let set_up = ready
                .get_or_init(async || {
                    let asks = choice.clone();
                    match cx.update(|cx| host::call(move |app| asks.can_read(app), cx)).await {
                        Ok(true) => Ok(()),
                        Ok(false) => Err(cx.update(|cx| lead_to_settings(window, cx))),
                        Err(why) => Err(Refused::Because(why.into())),
                    }
                })
                .await
                .clone();
            let made = match set_up {
                Ok(()) => {
                    let say = move |app| ade_host::speech::reading::read_aloud_speak(app, reading, choice.engine, choice.model, choice.voice, said);
                    cx.update(|cx| host::call(say, cx)).await.map_err(|why| Refused::Because(why.into()))
                }
                Err(refused) => Err(refused),
            };
            let _ = this.update(cx, |this, cx| this.came(&wanted, made, cx));
        });
        self.pieces.insert(key.clone(), Piece { wav: None, words, times: None, placing: None, _made: Some(made) });
        key
    }

    fn came(&mut self, key: &str, made: Result<Vec<u8>, Refused>, cx: &mut Context<Sounds>) {
        match made {
            Ok(wav) => {
                if let Some(piece) = self.pieces.get_mut(key) {
                    piece.wav = Some(Rc::new(wav));
                }
                self.place(key, cx);
                self.arrived(key, cx);
            }
            Err(refused) => {
                self.pieces.remove(key);
                self.order.retain(|kept| kept != key);
                if let Some(tell) = self.turn.as_ref().filter(|turn| turn.key == key).map(|turn| turn.tell.clone()) {
                    let event = match refused {
                        Refused::NotSetUp => Event::NotSetUp,
                        Refused::Because(why) => Event::Failed(Some(why)),
                    };
                    cx.defer(move |cx| tell(event, cx));
                }
            }
        }
    }

    /// Finds the words of a piece. What failed or had no model is asked again when the sound plays again: the model may
    /// have come since.
    fn place(&mut self, key: &str, cx: &mut Context<Sounds>) {
        let Some(piece) = self.pieces.get_mut(key).filter(|piece| piece.times.is_none() && piece.placing.is_none()) else { return };
        let Some(wav) = piece.wav.clone() else { return };
        // The key ends with the text itself.
        let text = key.splitn(4, '\n').nth(3).unwrap_or_default();
        let spelled: Vec<Option<String>> = piece.words.iter().map(|word| reading::spelling(&text[word.range.clone()])).collect();
        let asked = spelled.iter().flatten().cloned().collect::<Vec<_>>();
        if asked.is_empty() {
            return;
        }
        let (reading, key, count) = (self.reading.clone(), key.to_string(), asked.len());
        let wav = wav.to_vec();
        let found = host::call(move |app| ade_host::speech::reading::read_aloud_words(app, reading, asked.join(" "), wav), cx);
        piece.placing = Some(cx.spawn(async move |this, cx| {
            let found = found.await.ok().flatten().filter(|found| found.len() == count);
            let _ = this.update(cx, |this, cx| {
                let Some(piece) = this.pieces.get_mut(&key) else { return };
                piece.placing = None;
                if let Some(found) = found {
                    let mut found = found.into_iter();
                    piece.times = Some(Rc::new(spelled.iter().map(|word| word.as_ref().and_then(|_| found.next()).map(|span| (f64::from(span.0), f64::from(span.1)))).collect()));
                }
                if this.turn.as_ref().is_some_and(|turn| turn.key == key && turn.waits.is_some()) {
                    this.play(cx);
                }
            });
        }));
    }

    /// The sound of `key` is here: it plays when it is its turn.
    fn arrived(&mut self, key: &str, cx: &mut Context<Sounds>) {
        if self.turn.as_ref().is_none_or(|turn| turn.key != key) {
            return;
        }
        self.place(key, cx);
        let placing = self.pieces.get(key).is_some_and(|piece| piece.placing.is_some());
        let Some(turn) = self.turn.as_mut().filter(|turn| turn.from > 0 && placing) else { return self.play(cx) };
        turn.waits = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PLACING).await;
            let _ = this.update(cx, |this, cx| this.play(cx));
        }));
    }

    fn play(&mut self, cx: &mut Context<Sounds>) {
        let Some(turn) = &mut self.turn else { return };
        // Dropped in its own run when it is the timer that ended.
        if let Some(waits) = turn.waits.take() {
            waits.detach();
        }
        if self.player.is_some() {
            return;
        }
        let Some(piece) = self.pieces.get(&turn.key) else { return };
        let Some(mut player) = piece.wav.as_ref().and_then(|wav| sound::open(wav)) else {
            let tell = turn.tell.clone();
            return cx.defer(move |cx| tell(Event::Failed(None), cx));
        };
        player.set_rate(self.rate as f32);
        let first = piece.words.iter().rposition(|word| word.range.start <= turn.from).filter(|_| turn.from > 0);
        let from = first.map_or(0., |first| starts(piece, player.duration())[first]);
        self.player = Some(player);
        if self.paused {
            // A resume plays it from there.
            if let Some(player) = &mut self.player {
                player.play(from);
                player.pause();
            }
            return;
        }
        self.start(from, cx);
    }

    fn start(&mut self, from: f64, cx: &mut Context<Sounds>) {
        let (Some(turn), Some(player)) = (&mut self.turn, &mut self.player) else { return };
        let tell = turn.tell.clone();
        if !player.play(from) {
            return cx.defer(move |cx| tell(Event::Failed(Some(NO_SOUND.into())), cx));
        }
        cx.defer(move |cx| tell(Event::Started, cx));
        turn.look = Some(cx.spawn(async move |this, cx| {
            let (mut seen, mut place, mut still) = (Instant::now(), from, Duration::ZERO);
            loop {
                cx.background_executor().timer(LOOK).await;
                let going = this.update(cx, |this, cx| {
                    let now = this.player.as_ref().map_or(place, |player| player.position());
                    // One look counts at most a second: a computer that slept has not waited for the sound.
                    still = if now == place && !this.paused { still + seen.elapsed().min(Duration::from_secs(1)) } else { Duration::ZERO };
                    (seen, place) = (Instant::now(), now);
                    this.look(still >= STUCK, cx)
                });
                if going.ok() != Some(true) {
                    return;
                }
            }
        }));
    }

    /// Tells the word that sounds, or that the sound came to its end; false once there is no more to look for.
    fn look(&mut self, stuck: bool, cx: &mut Context<Sounds>) -> bool {
        let (Some(turn), Some(player)) = (&mut self.turn, &self.player) else { return false };
        let tell = turn.tell.clone();
        if self.paused {
            return true;
        }
        if stuck {
            cx.defer(move |cx| tell(Event::Failed(Some(NO_SOUND.into())), cx));
            return false;
        }
        // Asked for first: a sound that ends in between is at its start again, and the mark would go back with it.
        let place = player.position();
        if !player.is_playing() {
            cx.defer(move |cx| tell(Event::Ended, cx));
            return false;
        }
        let Some(piece) = self.pieces.get(&turn.key) else { return false };
        // The times may come while it plays, and then the estimate gives way to them.
        let at = starts(piece, player.duration()).iter().rposition(|start| *start <= place);
        if at.is_some() && at != turn.told {
            turn.told = at;
            #[cfg(feature = "driver")]
            sound::heard::place(place);
            let word = piece.words[at.unwrap_or_default()].range.clone();
            cx.defer(move |cx| tell(Event::Word(word), cx));
        }
        true
    }
}

fn starts(piece: &Piece, duration: f64) -> Vec<f64> {
    reading::word_starts(&piece.words, duration, piece.times.as_ref().map(|times| times.as_slice()))
}

/// Opens the settings where the voice is set up. A thread's own window has no settings to open, so there it is said.
fn lead_to_settings(window: Option<AnyWindowHandle>, cx: &mut App) -> Refused {
    let led = window.and_then(|window| {
        let lead = |_, window: &mut Window, cx: &mut App| {
            let main = host::label(window, cx) == "main";
            if main {
                nav::go(Go::Page(Page::Settings(Some("/settings/voice#read-aloud".into()))), window, cx);
            }
            main
        };
        window.update(cx, lead).ok()
    });
    if led == Some(true) { Refused::NotSetUp } else { Refused::Because(SET_UP.into()) }
}

/// What the button beside a reply says for the reader's state.
fn button_label(reader: &Reader, id: &str) -> &'static str {
    match reader.status {
        _ if !reader.is(id) => "Read aloud",
        Status::Paused => "Resume reading",
        _ => "Stop reading",
    }
}

fn icon_button(id: &'static str, label: impl Into<SharedString>, glyph: Option<&str>, lit: bool, cx: &App) -> gpui_kit::base::Button {
    let look = look(cx);
    let (muted, foreground, secondary, label) = (look.surface_muted, look.foreground, look.text_secondary, label.into());
    let button = gpui_kit::base::Button::new(id)
        .accessibility_label(label.clone())
        .flex()
        .flex_none()
        .size(px(28.))
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .text_color(if lit { foreground } else { secondary })
        .hover(move |button| button.bg(muted).text_color(foreground))
        .map(|button| match glyph {
            Some(glyph) => button.child(icon(glyph, 16.)),
            None => button.child(spinner(px(16.), if lit { foreground } else { secondary })),
        });
    tip(button, label)
}

/// Reads the reply `text`, its Markdown, aloud; `id` tells this reply from the others. None where there is no voice.
pub fn button(reader: &Entity<Reader>, id: &str, text: SharedString, cx: &App) -> Option<gpui_kit::AnyElement> {
    if !available(cx) {
        return None;
    }
    let state = reader.read(cx);
    let mine = state.is(id);
    let glyph = match state.status {
        _ if !mine => Some("volume-2"),
        Status::Paused => Some("play"),
        Status::Loading => None,
        _ => Some("square"),
    };
    let nothing = (state.nothing.as_deref() == Some(id)).then(|| self::text(div(), 400, 12., 16.).id("nothing").role(Role::Status).text_color(look(cx).text_secondary).child("Nothing to read here."));
    let (label, reader, id) = (button_label(state, id), reader.clone(), id.to_string());
    let button = icon_button("read-aloud", label, glyph, mine, cx).aria_toggled(mine.into()).on_click(move |_, _, cx| {
        reader.update(cx, |reader, cx| {
            if !reader.is(&id) {
                reader.read(&id, &text, cx);
            } else if reader.status == Status::Paused {
                reader.resume(cx);
            } else {
                reader.stop(Some(&id), cx);
            }
        });
    });
    Some(div().flex().items_center().gap(px(8.)).child(button).children(nothing).into_any_element())
}

/// The bar of the reply being read, for the space over the composer; None while nothing is read.
pub fn bar(window: &Window, cx: &mut App) -> Option<gpui_kit::AnyElement> {
    use crate::ui::kit::native_check::NativeCheck;
    let reader = reader(window, cx);
    let state = reader.read(cx);
    if state.status == Status::Idle {
        return None;
    }
    let saying = state.saying.clone();
    let (failed, paused, rate, detached) = (state.status == Status::Error, state.status == Status::Paused, state.rate, state.detached);
    let words: SharedString = match state.status {
        Status::Error => tr(&state.error, cx),
        Status::Loading => "Preparing to read".into(),
        Status::Playing => "Reading aloud".into(),
        Status::Paused => "Paused".into(),
        Status::Idle => SharedString::default(),
    };
    let said = if state.status == Status::Playing { state.said() } else { SharedString::default() };
    let skips = prefs::get(cx).skip_code_blocks;
    let act = |act: fn(&mut Reader, &mut Context<Reader>)| {
        let reader = reader.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| reader.update(cx, act)
    };
    let look = look(cx);
    let (foreground, surface) = (look.foreground, look.surface);
    let toggle = (!failed).then(|| {
        let (label, glyph) = if paused { ("Resume reading", "play") } else { ("Pause reading", "pause") };
        icon_button("toggle", label, Some(glyph), false, cx).on_click(act(|reader, cx| reader.toggle(cx)))
    });
    let status = div().id("status").role(if failed { Role::Alert } else { Role::Status }).map(|status| if failed { status.min_w_0().text_color(foreground) } else { status.flex_none() }).child(words);
    let controls = (!failed).then(|| {
        let back = detached.then(|| {
            let label = tr("Return to word", cx);
            gpui_kit::base::Button::new("return")
                .accessibility_label(label.clone())
                .rounded(radius::SM)
                .px(px(4.))
                .hover(move |button| button.bg(surface))
                .child(label)
                .on_click(act(|reader, cx| reader.follow(true, cx)))
        });
        let speeds = {
            let reader = reader.clone();
            Select::new("speed", "Read-aloud speed", rate.to_string())
                .options(SPEEDS.map(|speed| select::Choice::new(speed.to_string(), format!("{speed}×"))))
                .on_change(move |speed, _, cx| {
                    if let Ok(speed) = speed.parse() {
                        reader.update(cx, |reader, cx| reader.set_rate(speed, cx));
                    }
                })
                .native()
                .flex_none()
                .h(px(20.))
                .min_h(px(20.))
                .rounded(radius::MD)
                .border_0()
                .bg(surface)
                .w(px(56.))
                .pl(px(4.))
                .pr(px(20.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(foreground)
        };
        let skip = NativeCheck::new("skip-code", "Skip code", skips, |skip, _, cx| prefs::change(|prefs| prefs.skip_code_blocks = skip, cx)).flex_none().gap(px(4.)).label("Skip code");
        div().flex().flex_none().items_center().gap(px(8.)).children(back).child(skip).child(speeds)
    });
    let close = icon_button("stop", if failed { "Dismiss" } else { "Stop reading" }, Some("close"), false, cx).on_click(act(|reader, cx| reader.stop(None, cx)));
    let bar = text(div(), 400, 12., 16.)
        .id("read-aloud-bar")
        .data("spoken", &saying)
        .role(Role::Toolbar)
        .aria_label("Read aloud")
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .rounded(radius::XL)
        .bg(look.surface_muted)
        .px(px(8.))
        .py(px(4.))
        .text_color(look.text_secondary)
        .children(toggle)
        .child(status)
        // The word being said: a caption for the eye, the voice already says it.
        .child(div().data("class", "truncate").min_w_0().flex_1().truncate().text_color(foreground).child(said))
        .children(controls)
        .child(close);
    Some(bar.into_any_element())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;

    #[derive(Default)]
    struct Log {
        lines: Vec<String>,
        tells: Vec<(String, Tell)>,
    }

    /// A voice that writes down what it is asked.
    struct Fake(Rc<RefCell<Log>>);

    impl Voice for Fake {
        fn speak(&mut self, text: &str, from: usize, rate: f64, tell: Tell, _: &mut App) {
            let mut log = self.0.borrow_mut();
            log.lines.push(format!("speak {rate} {}", &text[from..]));
            log.tells.push((text[from..].into(), tell));
        }

        fn cancel(&mut self, _: &mut App) {
            self.0.borrow_mut().lines.push("cancel".into());
        }

        fn pause(&mut self, _: &mut App) {
            self.0.borrow_mut().lines.push("pause".into());
        }

        fn resume(&mut self, _: &mut App) {
            self.0.borrow_mut().lines.push("resume".into());
        }
    }

    struct Stage {
        reader: Entity<Reader>,
        log: Rc<RefCell<Log>>,
    }

    impl Stage {
        fn new(cx: &mut TestAppContext) -> Stage {
            crate::host::tests::host(cx, |_| {});
            let log = Rc::new(RefCell::new(Log::default()));
            let reader = cx.new(|_| Reader { voice: Some(Box::new(Fake(log.clone()))), engine: "test".into(), ..Reader::new(WindowId::from(1), 1., None) });
            Stage { reader, log }
        }

        fn read(&self, owner: &str, text: &str, limit: usize, cx: &mut TestAppContext) {
            let text: SharedString = text.to_string().into();
            self.reader.update(cx, |reader, cx| reader.begin(owner, text.clone(), reading::speech_chunks(&text, limit), 0, cx));
        }

        /// The voice of the piece asked for as the `nth` tells `event`.
        fn tell(&self, nth: usize, event: Event, cx: &mut TestAppContext) {
            let tell = self.log.borrow().tells[nth].1.clone();
            cx.update(|cx| tell(event, cx));
        }

        fn state(&self, cx: &mut TestAppContext) -> (Status, Option<String>, String) {
            self.reader.read_with(cx, |reader, _| (reader.status, reader.owner.as_ref().map(ToString::to_string), reader.said().to_string()))
        }

        fn lines(&self) -> Vec<String> {
            self.log.borrow().lines.clone()
        }
    }

    #[gpui_kit::test]
    fn it_reads_piece_after_piece_and_tells_the_word(cx: &mut TestAppContext) {
        let stage = Stage::new(cx);
        stage.read("row-1", "One two three. Four five six!", 20, cx);
        assert_eq!(stage.state(cx), (Status::Loading, Some("row-1".into()), String::new()));
        stage.tell(0, Event::Started, cx);
        stage.tell(0, Event::Word(4..7), cx);
        assert_eq!(stage.state(cx), (Status::Playing, Some("row-1".into()), "two".into()));
        stage.tell(0, Event::Ended, cx);
        stage.tell(1, Event::Started, cx);
        // A voice may give a word without its length.
        stage.tell(1, Event::Word(5..5), cx);
        assert_eq!(stage.state(cx), (Status::Playing, Some("row-1".into()), "five".into()));
        stage.tell(1, Event::Ended, cx);
        assert_eq!(stage.state(cx), (Status::Idle, None, String::new()));
        assert_eq!(stage.lines(), ["speak 1 One two three.", "speak 1 Four five six!"]);
    }

    #[gpui_kit::test]
    fn another_speed_begins_again_at_the_last_word(cx: &mut TestAppContext) {
        let stage = Stage::new(cx);
        stage.read("a", "Hello there my friend.", 2048, cx);
        stage.tell(0, Event::Started, cx);
        stage.tell(0, Event::Word(6..11), cx);
        stage.reader.update(cx, |reader, cx| {
            reader.set_rate(3., cx);
            reader.set_rate(1.5, cx);
        });
        assert_eq!(stage.lines()[1..], ["cancel", "speak 1.5 there my friend."]);
        // The voice cut off has nothing more to say.
        stage.tell(0, Event::Ended, cx);
        assert_eq!(stage.state(cx).0, Status::Loading);
        assert_eq!(cx.update(|cx| prefs::get(cx).read_aloud_rate), 1.5);
        // While paused, it waits for the resume.
        stage.tell(1, Event::Started, cx);
        stage.reader.update(cx, |reader, cx| {
            reader.toggle(cx);
            reader.set_rate(1., cx);
        });
        assert_eq!(stage.state(cx).0, Status::Paused);
        stage.reader.update(cx, |reader, cx| reader.toggle(cx));
        assert_eq!(stage.lines()[3..], ["pause", "cancel", "speak 1 there my friend."]);
    }

    #[gpui_kit::test]
    fn another_reply_takes_its_place_and_only_its_owner_stops_it(cx: &mut TestAppContext) {
        let stage = Stage::new(cx);
        stage.read("a", "First reply.", 2048, cx);
        stage.reader.update(cx, |reader, cx| assert!(reader.read_text("b", "Second reply.".into(), 0, cx)));
        assert_eq!(stage.lines(), ["speak 1 First reply.", "cancel", "speak 1 Second reply."]);
        stage.tell(0, Event::Ended, cx);
        stage.reader.update(cx, |reader, cx| reader.stop(Some("a"), cx));
        assert_eq!(stage.state(cx).1.as_deref(), Some("b"));
        stage.reader.update(cx, |reader, cx| reader.stop(Some("b"), cx));
        assert_eq!(stage.state(cx), (Status::Idle, None, String::new()));
    }

    #[gpui_kit::test]
    fn a_failure_is_told_once_and_nothing_to_read_starts_nothing(cx: &mut TestAppContext) {
        let stage = Stage::new(cx);
        stage.read("a", "Hello.", 2048, cx);
        stage.tell(0, Event::Failed(None), cx);
        stage.reader.read_with(cx, |reader, _| assert_eq!((reader.status, &*reader.error), (Status::Error, "Could not read aloud.")));
        stage.reader.update(cx, |reader, cx| {
            reader.stop(None, cx);
            assert_eq!(reader.status, Status::Idle);
            assert!(!reader.read("a", "```\ncode only\n```", cx));
            assert_eq!(reader.nothing.as_deref(), Some("a"));
        });
        assert_eq!(stage.lines().len(), 1);
    }

    #[gpui_kit::test]
    fn another_sound_pauses_the_reading(cx: &mut TestAppContext) {
        let stage = Stage::new(cx);
        stage.read("a", "Hello there.", 2048, cx);
        stage.tell(0, Event::Started, cx);
        cx.update(|cx| sound::claim(WindowId::from(1), |_| {}, cx));
        assert_eq!(stage.state(cx).0, Status::Paused);
        assert_eq!(stage.lines().last().map(String::as_str), Some("pause"));
    }

    #[test]
    fn a_place_in_utf16_is_one_in_bytes() {
        assert_eq!([0, 2, 3, 9].map(|units| place_of("🍂 é", units)), [0, 4, 5, 7]);
    }
}
