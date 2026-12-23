//! The engine of the local voices: audio.cpp, a library the user downloads with the first voice (speech/voices.rs).
//! As with the speech models (transcriber.rs), the app runs itself once more (`--speaker`) to load it, so a model that
//! crashes takes that process down and not the app, and unloading a model is ending the process. Nothing listens
//! anywhere: the two talk over the process's pipes, and a process whose app is gone ends.
//!
//! The app writes a line of JSON, `Ask`. The process writes lines of JSON, `Reply`, each followed by its 16-bit mono
//! samples: that the model is loaded, then one reply for each ask. A new ask ends the work on the one before it. The
//! word timing model is asked the other way round: the samples follow the ask, and the reply has the words. How a
//! model is asked follows T3 Code's packages/audio-cpp/src/bindings.ts and apps/server/src/speech/localSynthesisWorker.ts
//! at 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT).

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use libloading::Library;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::pcm;

/// Runs the app as the engine: `--speaker <library> <its SHA-256> <backend> <model>`.
pub const FLAG: &str = "--speaker";

/// The largest model is almost 3 GB: a slow disk gets two minutes.
const LOAD_LIMIT: Duration = Duration::from_secs(120);
const ANSWER_LIMIT: Duration = Duration::from_secs(5 * 60);
/// Half an hour of speech: more than any text the app sends.
const MOST_BYTES: u64 = 256 << 20;

/// One text to say. The options are those of the model's own specification.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(super) struct Ask {
    /// `Speaker::speak` sets it.
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) options: Vec<(String, String)>,
    /// A recording of the speaker, for a model that imitates one.
    pub(super) clip: Option<PathBuf>,
    /// For the word timing model, the sound `text` is said in: its rate, and the length of its samples, which follow the
    /// line and which `Speaker` sets.
    pub(super) rate: u32,
    pub(super) bytes: u64,
    #[serde(skip)]
    pub(super) sound: Vec<u8>,
}

/// Where a word starts and ends in a sound, in seconds.
pub(super) type Span = (f32, f32);

/// `id` is None for what the process says of itself: ready, or why it cannot be.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Reply {
    id: Option<u64>,
    error: Option<String>,
    rate: u32,
    /// The length of the samples that follow the line.
    bytes: u64,
    /// Where the words of the ask are in its sound.
    words: Vec<Span>,
}

/// The library, and what it needs beside a model.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Engine {
    pub(super) library: PathBuf,
    pub(super) sha256: &'static str,
    pub(super) backend: &'static str,
    /// eSpeak's data, and where it is unpacked.
    pub(super) espeak: Option<(PathBuf, PathBuf)>,
}

/// The process with one model. Dropping it ends the process.
pub(super) struct Speaker {
    child: Child,
    input: ChildStdin,
    replies: Receiver<(Reply, Vec<u8>)>,
    asked: u64,
    loaded: bool,
}

impl Speaker {
    pub(super) fn start(app: &Path, engine: &Engine, model: &Path) -> Result<Speaker, String> {
        let mut command = super::quiet(Command::new(app));
        command.arg(FLAG).arg(&engine.library).arg(engine.sha256).arg(engine.backend).arg(model);
        if let Some((data, cache)) = &engine.espeak {
            command.env("AUDIOCPP_ESPEAK_DATA", data).env("AUDIOCPP_ESPEAK_CACHE", cache);
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|error| format!("Cannot start the voice: {error}"))?;
        let (input, output) = (child.stdin.take().expect("stdin is piped"), child.stdout.take().expect("stdout is piped"));
        let (send, replies) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Some(reply) = framed(&mut output, |reply: &Reply| reply.bytes) {
                if send.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Speaker { child, input, replies, asked: 0, loaded: false })
    }

    /// `ask` as a WAV; None when `cancelled` said so, and then the process stops working on it.
    pub(super) fn speak(&mut self, ask: &Ask, cancelled: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
        Ok(self.answer(ask, cancelled)?.map(|(reply, sound)| {
            let samples: Vec<i16> = sound.as_chunks::<2>().0.iter().map(|two| i16::from_le_bytes(*two)).collect();
            pcm::wav(&samples, reply.rate)
        }))
    }

    /// Where the words of `ask` are in its sound; None as in `speak`.
    pub(super) fn align(&mut self, ask: &Ask, cancelled: &dyn Fn() -> bool) -> Result<Option<Vec<Span>>, String> {
        Ok(self.answer(ask, cancelled)?.map(|(reply, _)| reply.words))
    }

    fn answer(&mut self, ask: &Ask, cancelled: &dyn Fn() -> bool) -> Result<Option<(Reply, Vec<u8>)>, String> {
        if self.ask(ask).is_err() {
            return Err(self.ended());
        }
        let started = Instant::now();
        loop {
            match self.replies.recv_timeout(Duration::from_millis(50)) {
                Ok((Reply { id: None, error: None, .. }, _)) => self.loaded = true,
                Ok((Reply { id: None, error: Some(error), .. }, _)) => return Err(error),
                Ok((mut reply, sound)) if reply.id == Some(self.asked) => return reply.error.take().map_or(Ok(Some((reply, sound))), Err),
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.ended()),
                Err(RecvTimeoutError::Timeout) => {
                    if cancelled() {
                        // Nothing to say, so the work on this one ends.
                        let _ = self.ask(&Ask::default());
                        return Ok(None);
                    }
                    if !self.loaded && started.elapsed() > LOAD_LIMIT {
                        return Err("The voice did not load within two minutes.".into());
                    }
                    if started.elapsed() > ANSWER_LIMIT {
                        return Err("The voice did not answer within five minutes.".into());
                    }
                }
            }
        }
    }

    fn ask(&mut self, ask: &Ask) -> std::io::Result<()> {
        self.asked += 1;
        // Its sound is not copied, only sent.
        let head = Ask { id: self.asked, text: ask.text.clone(), options: ask.options.clone(), clip: ask.clip.clone(), rate: ask.rate, bytes: ask.sound.len() as u64, sound: Vec::new() };
        let mut line = serde_json::to_vec(&head)?;
        line.push(b'\n');
        self.input.write_all(&line)?;
        self.input.write_all(&ask.sound)?;
        self.input.flush()
    }

    fn ended(&mut self) -> String {
        if let Some(error) = self.replies.try_iter().find_map(|(reply, _)| reply.error.filter(|_| reply.id.is_none())) {
            return error;
        }
        let _ = self.child.kill();
        self.child.wait().map_or_else(|error| format!("The voice stopped: {error}"), |status| format!("The voice stopped with {status}."))
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The next line of `input`, and the samples after it, whose length `bytes` reads from the line.
fn framed<T: DeserializeOwned>(input: &mut impl BufRead, bytes: impl Fn(&T) -> u64) -> Option<(T, Vec<u8>)> {
    let mut line = String::new();
    input.read_line(&mut line).ok()?;
    let head: T = serde_json::from_str(&line).ok()?;
    let bytes = Some(bytes(&head)).filter(|bytes| *bytes <= MOST_BYTES)?;
    let mut sound = Vec::new();
    input.take(bytes).read_to_end(&mut sound).ok()?;
    (sound.len() as u64 == bytes).then_some((head, sound))
}

fn say(reply: &Reply, samples: &[i16]) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(reply).unwrap_or_default();
    let sound: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    if writeln!(out, "{line}").and_then(|()| out.write_all(&sound)).and_then(|()| out.flush()).is_err() {
        super::transcriber::end();
    }
}

/// The app as the engine: loads the model, then answers what it is asked until its input ends.
pub fn run() {
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    // The last ask read: work on any other one is of no use.
    let last = Arc::new(AtomicU64::new(0));
    let (send, asks) = std::sync::mpsc::channel::<Ask>();
    let latest = last.clone();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        while let Some((ask, sound)) = framed(&mut input, |ask: &Ask| ask.bytes) {
            latest.store(ask.id, Ordering::Relaxed);
            if send.send(Ask { sound, ..ask }).is_err() {
                break;
            }
        }
        super::transcriber::end();
    });
    let opened = match args.as_slice() {
        [library, sha256, backend, model] => Voice::open(Path::new(library), &sha256.to_string_lossy(), &backend.to_string_lossy(), Path::new(model)),
        _ => Err("No voice was named.".into()),
    };
    let voice = match opened {
        Ok(voice) => voice,
        Err(error) => {
            say(&Reply { error: Some(error), ..Reply::default() }, &[]);
            super::transcriber::end();
        }
    };
    say(&Reply::default(), &[]);
    for ask in asks {
        let current = || last.load(Ordering::Relaxed) == ask.id;
        if ask.text.is_empty() || !current() {
            continue;
        }
        let answer = if ask.sound.is_empty() {
            voice.speak(&ask, &current).map(|sound| {
                let samples = sixteen(&sound.samples);
                (Reply { rate: sound.rate, bytes: samples.len() as u64 * 2, ..Reply::default() }, samples)
            })
        } else {
            voice.align(&ask).map(|words| (Reply { words, ..Reply::default() }, Vec::new()))
        };
        match answer {
            Ok((reply, samples)) => say(&Reply { id: Some(ask.id), ..reply }, &samples),
            Err(error) => say(&Reply { id: Some(ask.id), error: Some(error), ..Reply::default() }, &[]),
        }
    }
    super::transcriber::end();
}

/// Mono samples, -1 to 1.
#[derive(Debug, Default, PartialEq)]
struct Sound {
    samples: Vec<f32>,
    rate: u32,
}

/// The samples in 16 bits. A sound louder than that holds is made quieter as a whole: cut, its peaks would crackle.
fn sixteen(samples: &[f32]) -> Vec<i16> {
    let peak = samples.iter().fold(1.0_f32, |peak, sample| peak.max(sample.abs()));
    samples.iter().map(|sample| (sample / peak * f32::from(i16::MAX)) as i16).collect()
}

/// 16-bit samples as they lie in a WAV, -1 to 1.
fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<2>().0.iter().map(|two| f32::from(i16::from_le_bytes(*two)) / 32768.0).collect()
}

/// `text` in two, after a sentence, a clause or a word near its middle; None when there is nothing to part.
fn halves(text: &str) -> Option<(&str, &str)> {
    let marks: [&[char]; 4] = [&['.', '!', '?', '…', '。', '！', '？'], &[';', ':', '；', '：'], &[',', '—', '，', '、'], &[' ']];
    for marks in marks {
        let breaks = || text.match_indices(marks).map(|(at, mark)| at + mark.len()).filter(|at| !text[..*at].trim().is_empty() && !text[*at..].trim().is_empty());
        if let Some(at) = breaks().take_while(|at| *at <= text.len() / 2).last().or_else(|| breaks().next()) {
            return Some(text.split_at(at));
        }
    }
    let middle = text.char_indices().nth(text.chars().count() / 2).map(|(at, _)| at).filter(|at| *at > 0)?;
    Some(text.split_at(middle))
}

/// Says `text` through `piece`, in halves when the model cannot take it whole: Kokoro reads so many sounds at once.
fn whole(text: &str, current: &dyn Fn() -> bool, piece: &mut dyn FnMut(&str) -> Result<Sound, String>) -> Result<Sound, String> {
    let (mut said, mut rest) = (Sound::default(), VecDeque::from([text]));
    while let Some(text) = rest.pop_front() {
        if !current() {
            break;
        }
        match piece(text) {
            Ok(sound) => {
                said.rate = sound.rate;
                said.samples.extend(sound.samples);
            }
            Err(error) => match halves(text).filter(|_| error.contains("exceeds") && error.contains("symbols")) {
                Some((first, second)) => {
                    rest.push_front(second);
                    rest.push_front(first);
                }
                None => return Err(error),
            },
        }
    }
    Ok(said)
}

/// audio.cpp's C interface (include/audiocpp.h, ABI 0.4): the calls used here. Its handles are all opaque.
macro_rules! library {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        struct Native {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
            _library: Library,
        }

        impl Native {
            /// # Safety
            /// `library` is audio.cpp of ABI 0, whose calls have these types.
            unsafe fn of(library: Library) -> Result<Native, libloading::Error> {
                // SAFETY: the caller's.
                unsafe { Ok(Native { $($name: *library.get(concat!("audiocpp_", stringify!($name), "\0").as_bytes())?,)* _library: library }) }
            }
        }
    };
}

type Handle = *mut c_void;

library! {
    abi_version() -> u32;
    last_error() -> *const c_char;
    status_string(c_int) -> *const c_char;
    registry_create(*const c_char, *mut Handle) -> c_int;
    model_load(Handle, *const c_char, *const c_void, *const c_void, *mut Handle) -> c_int;
    model_supports(Handle, *const c_char, *const c_char) -> c_int;
    session_create(Handle, *const c_char, *const c_char, *const Backend, *const c_void, *mut Handle) -> c_int;
    session_run(Handle, Handle, *mut Handle) -> c_int;
    result_free(Handle);
    stream_start(Handle, Handle) -> c_int;
    stream_next_event(Handle, *mut Handle) -> c_int;
    stream_reset(Handle) -> c_int;
    event_free(Handle);
    event_as_result(Handle) -> Handle;
    result_named_audio_count(Handle) -> usize;
    result_named_audio(Handle, usize, *mut *const c_char, *mut *const f32, *mut usize, *mut c_int, *mut c_int) -> c_int;
    result_word_count(Handle) -> usize;
    result_word(Handle, usize, *mut *const c_char, *mut i64, *mut i64, *mut f32) -> c_int;
    result_audio(Handle, *mut *const f32, *mut usize, *mut c_int, *mut c_int) -> c_int;
    request_create() -> Handle;
    request_free(Handle);
    request_set_text(Handle, *const c_char, *const c_char) -> c_int;
    request_set_option(Handle, *const c_char, *const c_char) -> c_int;
    request_set_audio(Handle, *const f32, usize, c_int, c_int) -> c_int;
    request_set_voice_audio(Handle, *const f32, usize, c_int, c_int) -> c_int;
}

#[repr(C)]
struct Backend {
    backend: *const c_char,
    device: c_int,
    threads: c_int,
}

/// A loaded model. It is never freed: the process ends with it.
struct Voice {
    native: Native,
    session: Handle,
    streams: bool,
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

/// Opens the library at `path`, whose own folder holds the ones it needs. Its bytes must be the published ones: it
/// runs as this app, and its folder is one other programs of the user can write to.
fn open(path: &Path, sha256: &str) -> Result<Native, String> {
    if super::models::digest(path, &AtomicBool::new(false))?.is_none_or(|(_, found)| found != sha256) {
        return Err("The voice engine is not the published one. Delete the voice and download it again.".into());
    }
    let failed = |error: libloading::Error| format!("Cannot load the voice engine: {error}");
    #[cfg(windows)]
    let library = {
        use libloading::os::windows;
        // SAFETY: the published library, just checked; its folder is searched for what it needs.
        Library::from(unsafe { windows::Library::load_with_flags(path, windows::LOAD_WITH_ALTERED_SEARCH_PATH) }.map_err(failed)?)
    };
    #[cfg(not(windows))]
    // SAFETY: the published library, just checked.
    let library = unsafe { Library::new(path) }.map_err(failed)?;
    // SAFETY: the library is the one these signatures were written for, and says so below.
    let native = unsafe { Native::of(library) }.map_err(failed)?;
    // SAFETY: takes nothing.
    if unsafe { (native.abi_version)() } >> 16 != 0 {
        return Err("This voice engine has another interface than the app knows.".into());
    }
    Ok(native)
}

impl Voice {
    fn open(library: &Path, sha256: &str, backend: &str, model: &Path) -> Result<Voice, String> {
        let native = open(library, sha256)?;
        let path = c(model.to_str().ok_or("The model's path is not text.")?);
        let (tts, align, streaming, offline) = (c("tts"), c("align"), c("streaming"), c("offline"));
        let (mut registry, mut loaded, mut session) = (null_mut(), null_mut(), null_mut());
        // SAFETY: every pointer is alive for its call, and null where the header allows it.
        unsafe {
            native.check((native.registry_create)(null(), &mut registry), "start")?;
            native.check((native.model_load)(registry, path.as_ptr(), null(), null(), &mut loaded), "load the voice")?;
            let task = if (native.model_supports)(loaded, align.as_ptr(), offline.as_ptr()) == 1 { &align } else { &tts };
            let streams = (native.model_supports)(loaded, tts.as_ptr(), streaming.as_ptr()) == 1;
            let threads = std::thread::available_parallelism().map_or(2, usize::from).saturating_sub(1).clamp(1, 8) as c_int;
            let mode = if streams { &streaming } else { &offline };
            let mut open = |backend: &str| {
                let backend = c(backend);
                let config = Backend { backend: backend.as_ptr(), device: 0, threads };
                native.check((native.session_create)(loaded, task.as_ptr(), mode.as_ptr(), &config, null(), &mut session), "start the voice")
            };
            // A computer without a graphics processor it can use reads on its processor.
            if let Err(error) = open(backend) {
                if backend == "cpu" {
                    return Err(error);
                }
                open("cpu")?;
            }
            Ok(Voice { native, session, streams })
        }
    }

    fn speak(&self, ask: &Ask, current: &dyn Fn() -> bool) -> Result<Sound, String> {
        let clip = match &ask.clip {
            Some(path) => {
                let wav = std::fs::read(path).map_err(|error| format!("Cannot read the voice's recording: {error}"))?;
                let layout = pcm::layout(&wav).ok_or("The voice's recording is not a WAV file.")?;
                Some(Sound { samples: floats(&wav[layout.data..]), rate: layout.byte_rate / 2 })
            }
            None => None,
        };
        whole(&ask.text, current, &mut |text| self.piece(text, &ask.options, clip.as_ref(), current))
    }

    /// Where each word of `ask` is in its sound, in their order.
    fn align(&self, ask: &Ask) -> Result<Vec<Span>, String> {
        let native = &self.native;
        let samples = floats(&ask.sound);
        // SAFETY: as in `piece`.
        unsafe {
            let request = (native.request_create)();
            if request.is_null() {
                return Err("The word timing has no memory left.".into());
            }
            // The words come spelled in ASCII, so the language is of no use to it.
            let mut asked = native
                .check((native.request_set_text)(request, c(&ask.text).as_ptr(), c("und").as_ptr()), "read the text")
                .and_then(|()| native.check((native.request_set_audio)(request, samples.as_ptr(), samples.len(), ask.rate as c_int, 1), "read the sound"));
            for (key, value) in &ask.options {
                asked = asked.and_then(|()| native.check((native.request_set_option)(request, c(key).as_ptr(), c(value).as_ptr()), key));
            }
            let mut result = null_mut();
            let words = asked.and_then(|()| native.check((native.session_run)(self.session, request, &mut result), "find the words")).and_then(|()| native.words(result, ask.rate));
            (native.result_free)(result);
            (native.request_free)(request);
            words
        }
    }

    fn piece(&self, text: &str, options: &[(String, String)], clip: Option<&Sound>, current: &dyn Fn() -> bool) -> Result<Sound, String> {
        let native = &self.native;
        // SAFETY: the request, result and events are used between their creation and their end here; every text and
        // slice outlives its call, and the library copies them.
        unsafe {
            let request = (native.request_create)();
            if request.is_null() {
                return Err("The voice has no memory left.".into());
            }
            let text = c(text);
            let mut asked = native.check((native.request_set_text)(request, text.as_ptr(), null()), "read the text");
            for (key, value) in options {
                asked = asked.and_then(|()| native.check((native.request_set_option)(request, c(key).as_ptr(), c(value).as_ptr()), key));
            }
            if let Some(clip) = clip {
                asked = asked.and_then(|()| native.check((native.request_set_voice_audio)(request, clip.samples.as_ptr(), clip.samples.len(), clip.rate as c_int, 1), "read the recording"));
            }
            if !self.streams {
                let mut result = null_mut();
                let said = asked.and_then(|()| native.check((native.session_run)(self.session, request, &mut result), "speak")).and_then(|()| native.sound(result));
                (native.result_free)(result);
                (native.request_free)(request);
                return said;
            }
            let started = asked.and_then(|()| native.check((native.stream_start)(self.session, request), "speak"));
            (native.request_free)(request);
            started?;
            let mut said = Sound::default();
            let ended = loop {
                if !current() {
                    break Ok(());
                }
                let mut event = null_mut();
                if let Err(error) = native.check((native.stream_next_event)(self.session, &mut event), "speak") {
                    break Err(error);
                }
                if event.is_null() {
                    break Ok(());
                }
                let part = native.sound((native.event_as_result)(event));
                (native.event_free)(event);
                match part {
                    Ok(part) => {
                        said.rate = part.rate;
                        said.samples.extend(part.samples);
                    }
                    Err(error) => break Err(error),
                }
            };
            (native.stream_reset)(self.session);
            ended.map(|()| said)
        }
    }
}

impl Native {
    fn check(&self, status: c_int, doing: &str) -> Result<(), String> {
        if status == 0 {
            return Ok(());
        }
        // SAFETY: both give a text that is alive until the next call.
        let (name, detail) = unsafe { (CStr::from_ptr((self.status_string)(status)).to_string_lossy(), CStr::from_ptr((self.last_error)()).to_string_lossy()) };
        Err(format!("The voice engine could not {doing}: {}", if detail.is_empty() { name } else { detail }))
    }

    /// Where the words of `result` are in a sound of `rate`.
    ///
    /// # Safety
    /// `result` is a result of this library.
    unsafe fn words(&self, result: Handle, rate: u32) -> Result<Vec<Span>, String> {
        let seconds = |sample: i64| (sample as f64 / f64::from(rate.max(1))) as f32;
        // SAFETY: the caller's; every out pointer is alive.
        unsafe {
            (0..(self.result_word_count)(result))
                .map(|at| {
                    let (mut word, mut start, mut end, mut sure) = (null(), 0, 0, 0.0);
                    self.check((self.result_word)(result, at, &mut word, &mut start, &mut end, &mut sure), "give a word")?;
                    Ok((seconds(start), seconds(end)))
                })
                .collect()
        }
    }

    /// The sound of `result` as mono. A model that speaks in pieces names each; one that does not has a single sound.
    ///
    /// # Safety
    /// `result` is a result or an event of this library.
    unsafe fn sound(&self, result: Handle) -> Result<Sound, String> {
        let (mut samples, mut frames, mut rate, mut channels, mut id) = (null(), 0usize, 0, 0, null());
        // SAFETY: the caller's; every out pointer is alive, and the samples are copied before the result is freed.
        unsafe {
            let status = if (self.result_named_audio_count)(result) > 0 {
                (self.result_named_audio)(result, 0, &mut id, &mut samples, &mut frames, &mut rate, &mut channels)
            } else {
                (self.result_audio)(result, &mut samples, &mut frames, &mut rate, &mut channels)
            };
            self.check(status, "give the sound")?;
            let channels = usize::try_from(channels).unwrap_or(0).max(1);
            let interleaved = if samples.is_null() || frames == 0 { &[][..] } else { std::slice::from_raw_parts(samples, frames * channels) };
            let mono = interleaved.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect();
            Ok(Sound { samples: mono, rate: u32::try_from(rate).unwrap_or(0) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_comes_over_the_pipe_with_its_samples_and_anything_else_ends_it() {
        let read_reply = |output: &mut &[u8]| framed(output, |reply: &Reply| reply.bytes);
        let sent = [&b"{\"id\":null,\"error\":null,\"rate\":0,\"bytes\":0}\n{\"id\":1,\"error\":null,\"rate\":24000,\"bytes\":4}\n\n{}\n"[..], b"{\"id\":2"].concat();
        let mut output = &sent[..];
        assert_eq!(read_reply(&mut output), Some((Reply::default(), Vec::new())));
        assert_eq!(read_reply(&mut output), Some((Reply { id: Some(1), rate: 24_000, bytes: 4, ..Reply::default() }, b"\n{}\n".to_vec())));
        assert_eq!(read_reply(&mut output), None);
        assert_eq!(read_reply(&mut &b"{\"id\":1,\"error\":null,\"rate\":1,\"bytes\":99999999999}\n"[..]), None);
    }

    #[test]
    fn a_text_is_parted_after_a_sentence_then_a_clause_then_a_word() {
        assert_eq!(halves("One two. Three four. Five six."), Some(("One two.", " Three four. Five six.")));
        assert_eq!(halves("One, two and three"), Some(("One,", " two and three")));
        assert_eq!(halves("one two three"), Some(("one ", "two three")));
        assert_eq!(halves("Żółć"), Some(("Żó", "łć")));
        assert_eq!((halves("a"), halves("")), (None, None));
        // A single sentence has no end to part it at.
        assert_eq!(halves("One two three."), Some(("One ", "two three.")));
    }

    #[test]
    fn a_text_too_long_for_the_model_is_said_in_halves_and_nothing_is_lost() {
        let mut heard = Vec::new();
        let mut piece = |text: &str| {
            if text.len() > 12 {
                return Err("The voice engine could not speak: phoneme input exceeds 510 symbols".to_string());
            }
            heard.push(text.to_string());
            Ok(Sound { samples: vec![0.5; text.len()], rate: 24_000 })
        };
        let said = whole("One two. Three four. Five six.", &|| true, &mut piece).unwrap();
        assert_eq!((said.samples.len(), said.rate), (30, 24_000));
        assert_eq!(heard.concat(), "One two. Three four. Five six.");
        // Any other failure is one, and a text nobody waits for is not begun.
        assert_eq!(whole("One two.", &|| true, &mut |_| Err("no".into())), Err("no".into()));
        assert_eq!(whole("One two.", &|| false, &mut |_| Err("no".into())), Ok(Sound::default()));
    }

    #[test]
    fn a_sound_too_loud_is_made_quieter_as_a_whole() {
        assert_eq!(sixteen(&[0.0, 0.5, -1.0]), [0, 16_383, -32_767]);
        assert_eq!(sixteen(&[1.0, -2.0]), [16_383, -32_767]);
    }

    #[test]
    fn a_library_with_other_bytes_is_not_loaded() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-speaker-").tempdir().unwrap();
        let path = dir.path().join("libaudiocpp");
        std::fs::write(&path, "not the published one").unwrap();
        let failed = |sha256: &str| open(&path, sha256).err().unwrap();
        assert!(failed("0951913d94916b74bae1d192bfd1a5abf88cff6bf28eec00fd20116c1e26ae08").contains("is not the published one"));
        // With the right bytes it is the system that says what is wrong with it.
        let (_, own) = crate::speech::models::digest(&path, &AtomicBool::new(false)).unwrap().unwrap();
        assert!(failed(&own).starts_with("Cannot load the voice engine: "));
    }

    #[cfg(unix)]
    mod with_a_fake_engine {
        use std::os::unix::fs::PermissionsExt as _;

        use super::*;

        fn engine(dir: &Path, body: &str) -> Speaker {
            let path = dir.join("engine");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            let engine = Engine { library: "/lib/one".into(), sha256: "aa", backend: "metal", espeak: Some(("/data.bin".into(), "/cache".into())) };
            Speaker::start(&path, &engine, Path::new("/models/one.gguf")).unwrap()
        }

        const READY: &str = r#"echo '{"id":null,"error":null,"rate":0,"bytes":0}'"#;

        fn ask(text: &str) -> Ask {
            Ask { text: text.into(), options: vec![("voice_id".into(), "af_heart".into())], ..Ask::default() }
        }

        #[test]
        fn a_text_dropped_is_not_the_answer_to_the_next_one() {
            let dir = tempfile::tempdir().unwrap();
            let mut own = engine(
                dir.path(),
                &format!(
                    r#"cd "$(dirname "$0")"; echo "$@ $AUDIOCPP_ESPEAK_DATA $AUDIOCPP_ESPEAK_CACHE" > args
{READY}
read one; read two; read three; echo "$one" > one; echo "$two" > two
printf '%s\nab' '{{"id":1,"error":null,"rate":8000,"bytes":2}}'; printf '%s\nabcd' '{{"id":3,"error":null,"rate":24000,"bytes":4}}'; exec sleep 30"#
                ),
            );
            assert_eq!(own.speak(&ask("left"), &|| true), Ok(None));
            let wav = own.speak(&ask("taken"), &|| false).unwrap().unwrap();
            assert_eq!((pcm::layout(&wav).unwrap().byte_rate, &wav[44..]), (48_000, &b"abcd"[..]));
            let kept = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
            assert_eq!(kept("args"), "--speaker /lib/one aa metal /models/one.gguf /data.bin /cache\n");
            assert_eq!(kept("one"), "{\"id\":1,\"text\":\"left\",\"options\":[[\"voice_id\",\"af_heart\"]],\"clip\":null,\"rate\":0,\"bytes\":0}\n");
            assert!(kept("two").starts_with("{\"id\":2,\"text\":\"\""), "an empty text ends the work on the one before it");
        }

        #[test]
        fn a_sound_goes_after_the_words_to_find_in_it_and_their_places_come_back() {
            let dir = tempfile::tempdir().unwrap();
            let mut own = engine(
                dir.path(),
                &format!(
                    r#"{READY}
read ask; echo "$ask" > "$(dirname "$0")/ask"; dd bs=1 count=6 of="$(dirname "$0")/sound" 2>/dev/null
echo '{{"id":1,"words":[[0.1,0.5],[0.75,1.25]]}}'; exec sleep 30"#
                ),
            );
            let ask = Ask { text: "one two".into(), rate: 24_000, sound: b"a\nb{\"c".to_vec(), ..Ask::default() };
            assert_eq!(own.align(&ask, &|| false), Ok(Some(vec![(0.1, 0.5), (0.75, 1.25)])));
            assert_eq!(std::fs::read(dir.path().join("sound")).unwrap(), ask.sound);
            let sent: Ask = serde_json::from_slice(&std::fs::read(dir.path().join("ask")).unwrap()).unwrap();
            assert_eq!((sent.text.as_str(), sent.rate, sent.bytes), ("one two", 24_000, 6));
        }

        #[test]
        fn a_voice_that_does_not_load_or_ends_says_so() {
            let dir = tempfile::tempdir().unwrap();
            let mut own = engine(dir.path(), r#"echo '{"id":null,"error":"Cannot load the voice engine: no","rate":0,"bytes":0}'; exec sleep 30"#);
            assert_eq!(own.speak(&ask("a"), &|| false), Err("Cannot load the voice engine: no".into()));
            let mut own = engine(dir.path(), &format!("{READY}; exit 3"));
            assert!(own.speak(&ask("a"), &|| false).unwrap_err().starts_with("The voice stopped with "));
        }
    }
}
