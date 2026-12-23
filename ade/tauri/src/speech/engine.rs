//! audio.cpp, the library that runs the local voices, in a process of its own: loads it with one model and answers what
//! the app asks over the pipes (speech/speaker.rs, which also says how the two talk).
//!
//! On macOS that process is another program, `ade-voice` (src/bin/ade-voice.rs). Loading a library that its own team did
//! not sign takes an entitlement, and a program that has it can be made to load anyone's: the app, which may use the
//! microphone, must not have it. On Windows and Linux the app runs itself.

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::{BufRead, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use libloading::Library;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::pcm;

/// Runs the engine: `--speaker <library> <backend> <model>`.
pub const FLAG: &str = "--speaker";

/// Half an hour of speech: more than any text the app sends.
const MOST_BYTES: u64 = 256 << 20;

/// What the process says when the library is not the published one; the app then removes it.
pub(super) const DAMAGED: &str = "The voice engine is not the published one.";

/// A build of audio.cpp, as T3 Code's packages/audio-cpp/src/runtime.ts lists it at the revision speaker.rs names: its
/// archive, and the library in it.
#[derive(Clone, Copy)]
pub(super) struct Runtime {
    pub(super) archive: &'static str,
    pub(super) bytes: u64,
    pub(super) sha256: &'static str,
    pub(super) library: &'static str,
    /// What `digest` finds for the folder of the library.
    pub(super) libraries_sha256: &'static str,
    /// What it runs a model on when the computer has it; each can also run on the processor.
    pub(super) backend: &'static str,
}

/// The build for this system and processor; None for one there is no build for.
pub(super) fn runtime() -> Option<Runtime> {
    RUNTIMES.iter().find(|(system, processor, _)| (*system, *processor) == (std::env::consts::OS, std::env::consts::ARCH)).map(|(.., runtime)| *runtime)
}

#[rustfmt::skip]
static RUNTIMES: [(&str, &str, Runtime); 6] = [
    ("macos", "aarch64", Runtime { archive: "macos-arm64-metal.tar.gz", bytes: 16899419, sha256: "0951913d94916b74bae1d192bfd1a5abf88cff6bf28eec00fd20116c1e26ae08", library: "libs/libaudiocpp.0.1.0.dylib", libraries_sha256: "df198378c7465a5ae0657a1f479a557daa2b7fa5adef562247a742100286a43e", backend: "metal" }),
    ("macos", "x86_64", Runtime { archive: "macos-x64-cpu.tar.gz", bytes: 18015764, sha256: "90a2ce0cbd12fc5beeaf418a020b6a7aa97165f780c4052484b10a139c0f43f3", library: "libs/libaudiocpp.0.1.0.dylib", libraries_sha256: "f44445ca22b2f68b970d406dfe20d1455655987137385ed650a6150b204022c6", backend: "cpu" }),
    ("linux", "x86_64", Runtime { archive: "linux-x64-vulkan.tar.gz", bytes: 49079881, sha256: "9d692b5b190dc7da6cb7fbc01bbe9dea1c874e288751a91d392aebb11e3d109a", library: "libs/libaudiocpp.so.0.1.0", libraries_sha256: "30ae364e2d1f6d785bda6244963ec3bf3f2df3cf533ffba65d6cad0b2bbb1b27", backend: "vulkan" }),
    ("linux", "aarch64", Runtime { archive: "linux-arm64-vulkan.tar.gz", bytes: 42474999, sha256: "0abd626817ef0bfed1496f27d0544053427e9168dc531d1d6a6813112fafa12c", library: "libs/libaudiocpp.so.0.1.0", libraries_sha256: "ea6926ef32f52468a7dd9337ce806986eb76c3b8446d2491351b7deff5f6391f", backend: "vulkan" }),
    ("windows", "x86_64", Runtime { archive: "windows-x64-vulkan.zip", bytes: 36031915, sha256: "c6f7e023d869d4d353bb7f42b7086ceda778ed5259adb1caccb723aa03a293ff", library: "libs/audiocpp.dll", libraries_sha256: "9eb39f7b88cc7df16736a2c7a699ace0c736d2f60d1d190ec9e2d52a6da37d3a", backend: "vulkan" }),
    ("windows", "aarch64", Runtime { archive: "windows-arm64-vulkan.zip", bytes: 36353028, sha256: "45786c59126358fa3d7539f27857585dde5d6ba1f94339e77e6742abe9a83c1e", library: "libs/audiocpp.dll", libraries_sha256: "2ea68572dd71134570d44b210f1b5737592015523b06efc0c092c4ad0b9d82e2", backend: "vulkan" }),
];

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
pub(super) struct Reply {
    pub(super) id: Option<u64>,
    pub(super) error: Option<String>,
    pub(super) rate: u32,
    /// The length of the samples that follow the line.
    pub(super) bytes: u64,
    /// Where the words of the ask are in its sound.
    pub(super) words: Vec<Span>,
}

/// The next line of `input`, and the samples after it, whose length `bytes` reads from the line.
pub(super) fn framed<T: DeserializeOwned>(input: &mut impl BufRead, bytes: impl Fn(&T) -> u64) -> Option<(T, Vec<u8>)> {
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
        end();
    }
}

/// Ends the process without the engine's own teardown, which crashes under a running inference.
pub(super) fn end() -> ! {
    #[cfg(unix)]
    // SAFETY: ends the process and runs nothing of it.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}

/// The process: loads the model, then answers what it is asked until its input ends.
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
        end();
    });
    let opened = match args.as_slice() {
        [library, backend, model] => Voice::open(Path::new(library), &backend.to_string_lossy(), Path::new(model)),
        _ => Err("No voice was named.".into()),
    };
    let voice = match opened {
        Ok(voice) => voice,
        Err(error) => {
            say(&Reply { error: Some(error), ..Reply::default() }, &[]);
            end();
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
    end();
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

/// The SHA-256 of the libraries in `folder`: of a line with the name and the SHA-256 of each, in the order of the names.
/// Any of them is loaded with the engine, and so would be one that was put beside them.
fn digest(folder: &Path) -> Result<String, String> {
    let failed = |error: std::io::Error| format!("Cannot read the voice engine: {error}");
    let sha256 = |bytes: &[u8]| ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let mut lines = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // The Finder leaves its own there.
        if !name.starts_with('.') {
            lines.push(format!("{name} {}\n", sha256(&std::fs::read(entry.path()).map_err(failed)?)));
        }
    }
    lines.sort();
    Ok(sha256(lines.concat().as_bytes()))
}

/// Opens the library at `path`, whose own folder holds the ones it needs, when they are the ones `sha256` stands for.
/// Which that is this program knows by itself and takes from no caller.
fn open(path: &Path, sha256: &str) -> Result<Native, String> {
    if digest(path.parent().unwrap_or(path))? != sha256 {
        return Err(DAMAGED.into());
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
    fn open(library: &Path, backend: &str, model: &Path) -> Result<Voice, String> {
        let native = open(library, runtime().ok_or("There is no voice engine for this computer.")?.libraries_sha256)?;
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
        assert_eq!(failed(runtime().unwrap().libraries_sha256), DAMAGED);
        // With the right bytes it is the system that says what is wrong with it.
        let own = digest(dir.path()).unwrap();
        assert!(failed(&own).starts_with("Cannot load the voice engine: "));
        // Another library beside it, or other bytes in one it needs, and it is not the published one either.
        std::fs::write(dir.path().join("libggml-base"), "one").unwrap();
        assert_eq!(failed(&own), DAMAGED);
        let both = digest(dir.path()).unwrap();
        std::fs::write(dir.path().join("libggml-base"), "two").unwrap();
        assert_eq!(failed(&both), DAMAGED);
        std::fs::write(dir.path().join("libggml-base"), "one").unwrap();
        std::fs::write(dir.path().join(".DS_Store"), "the Finder's").unwrap();
        assert!(failed(&both).starts_with("Cannot load the voice engine: "));
    }
}
