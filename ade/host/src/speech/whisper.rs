//! The CLI's `/voice` in the app: ffmpeg records the default microphone into a WAV file, and whisper-server, started
//! with the recording so its model loads while the user speaks, turns the file into text. A model whisper-server cannot
//! run takes the app's own engine in its place (transcriber.rs). Raw audio is the same
//! recording without the server. Nothing leaves this device: the server listens on a socket in a private folder. A
//! recording for a place the user chose away from this device (`away.rs`) is the same one too, handed over at its end.

use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(super) mod runtime;
use self::server::Server;
use super::away::Away;
use super::{Clip, Control, DictationEvent, Events, Failure, Setup, asked, pcm, private_dir, private_file, recording_name};

/// How often a recording looks at its level and at what it is asked to do.
const TICK: Duration = Duration::from_millis(60);
/// A recording ends by itself a little after the window's own five minutes, should the window never ask.
const LIMIT: Duration = Duration::from_secs(5 * 60 + 15);
/// The level is read from at most this much of the newest sound: half a second of 16 kHz 16-bit samples.
const NEWEST: u64 = pcm::RATE as u64;

/// What a recording is for.
pub(super) enum Take {
    /// Its words, in `language` (`auto` lets the model tell).
    Text { language: String, translate: bool, profile: runtime::Profile },
    /// The WAV itself.
    Audio,
    /// Its words, from a place away from this device.
    Sent(Arc<dyn Away>),
}

/// Who turns the running recording into words; None leaves it the WAV it is.
enum Listener {
    Here(Box<runtime::Job>, String),
    Away(Arc<dyn Away>),
}

fn install(package: &str) -> String {
    if cfg!(target_os = "macos") { format!("Install it: brew install {package}") } else { format!("Install {package} with your package manager.") }
}

/// Why this device cannot record the microphone into a file; None when it can.
pub(super) fn recorder_unavailable(setup: &Setup) -> Option<String> {
    if setup.ffmpeg.is_none() {
        return Some(format!("Recording needs ffmpeg. {}", install("ffmpeg")));
    }
    setup.home.is_none().then(|| "Recording needs a home folder, and this account has none.".to_string())
}

/// Why the whisper engine cannot run; None when it can.
pub(super) fn unavailable(setup: &Setup) -> Option<String> {
    recorder_unavailable(setup).or_else(|| model_unavailable(setup))
}

/// Why the model cannot turn a recording into words here, wherever it was recorded; None when it can.
pub(super) fn model_unavailable(setup: &Setup) -> Option<String> {
    if let Err(reason) = program(setup) {
        return Some(reason);
    }
    let or = if super::models::gguf(&setup.model).is_none() { ", or with /voice settings in the Agent CLI" } else { "" };
    model_file(setup).filter(|model| !model.is_file()).map(|model| format!("No model at {}. Download one in Settings, Voice{or}.", model.display()))
}

/// What runs the model in use: whisper-server a Whisper model, as in the CLI, and this app any other. The server is
/// asked over a Unix socket, so on Windows this app runs Whisper too.
fn program(setup: &Setup) -> Result<runtime::Program, String> {
    if cfg!(windows) || super::models::gguf(&setup.model).is_some() {
        if let Some(reason) = super::transcriber::unavailable() {
            return Err(reason);
        }
        return setup.app.clone().map(runtime::Program::Own).ok_or_else(|| "Agent cannot find its own program.".into());
    }
    setup.whisper_server.clone().map(runtime::Program::WhisperServer).ok_or_else(|| format!("Transcription needs whisper-server. {}", install("whisper-cpp")))
}

/// Where the model in use is kept.
fn model_file(setup: &Setup) -> Option<PathBuf> {
    setup.home.as_ref().map(|home| super::models::file(home, &setup.model))
}

/// A name no other recording of this or an earlier run has: the time, the process and a count.
fn unique() -> String {
    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{:x}-{:x}-{made:x}", ade_core::store::now_ms(), std::process::id())
}

/// Starts recording, and for text the server that will transcribe. The events, from `Started` to `Stopped`, come from
/// the recording's own thread.
#[cfg(all(test, unix))]
fn start(setup: &Setup, take: Take, events: Events, control: Receiver<Control>, clip: Clip) -> Result<(), Failure> {
    start_with_inputs(setup, &[], take, events, control, clip)
}

pub(super) fn start_with_inputs(setup: &Setup, order: &[String], take: Take, events: Events, control: Receiver<Control>, clip: Clip) -> Result<(), Failure> {
    let missing = match take {
        Take::Text { .. } => unavailable(setup),
        Take::Audio | Take::Sent(_) => recorder_unavailable(setup),
    };
    if let Some(reason) = missing {
        return Err(Failure::new("unavailable", reason));
    }
    let (Some(home), Some(ffmpeg)) = (&setup.home, &setup.ffmpeg) else { return Err(Failure::new("unavailable", "Recording needs ffmpeg.")) };
    // In a private folder: in a shared one another user could bind the socket first and hear the recording.
    let dir = home.join(".agents/voice");
    private_dir(&dir).map_err(|error| Failure::new("start-failed", error))?;
    let stem = unique();
    let listener = match take {
        Take::Text { translate, language, profile } => {
            let program = program(setup).map_err(|reason| Failure::new("unavailable", reason))?;
            let model = super::models::file(home, &setup.model);
            Some(Listener::Here(Box::new(runtime::Job::acquire(program, model, dir.join(format!("{stem}.sock")), translate, profile)?), language))
        }
        Take::Sent(away) => Some(Listener::Away(away)),
        Take::Audio => None,
    };
    let wav = dir.join(format!("{stem}.wav"));
    // DirectShow has no default microphone: on Windows one is always looked up.
    if !order.is_empty() || cfg!(windows) {
        let setup = setup.clone();
        let order = order.iter().take(128).cloned().collect::<Vec<_>>();
        std::thread::spawn(move || {
            let devices = super::inputs::available(&setup).unwrap_or_default();
            if asked(&control, Duration::ZERO).is_some() {
                events.send(DictationEvent::Stopped);
                return;
            }
            let mut device = super::inputs::select(&order, &devices);
            if cfg!(windows) && device.is_none() {
                device = devices.into_iter().next().map(|(_, id)| id);
                if device.is_none() {
                    events.fail(Failure::new("microphone-missing", "No microphone input device is available."));
                    events.send(DictationEvent::Stopped);
                    return;
                }
            }
            match Recorder::start(setup.ffmpeg.as_deref().unwrap(), wav, device.as_deref()) {
                Ok(recorder) => run(recorder, listener, events, control, clip),
                Err(error) => {
                    events.fail(error);
                    events.send(DictationEvent::Stopped);
                }
            }
        });
        return Ok(());
    }
    let recorder = Recorder::start(ffmpeg, wav, None)?;
    std::thread::spawn(move || run(recorder, listener, events, control, clip));
    Ok(())
}

/// The words of a finished recording that did not come from this device's microphone: a linked computer's. It stays in
/// memory. `profile` keeps the model as a recording's does.
pub(super) fn transcribe(setup: &Setup, wav: &[u8], language: &str, translate: bool, profile: runtime::Profile) -> Result<String, Failure> {
    if let Some(reason) = model_unavailable(setup) {
        return Err(Failure::new("unavailable", reason));
    }
    let program = program(setup).map_err(|reason| Failure::new("unavailable", reason))?;
    let Some(home) = &setup.home else { return Err(Failure::new("unavailable", "Transcription needs a home folder.")) };
    let dir = home.join(".agents/voice");
    private_dir(&dir).map_err(|error| Failure::new("start-failed", error))?;
    let mut job = runtime::Job::acquire(program, super::models::file(home, &setup.model), dir.join(format!("{}.sock", unique())), translate, profile)?;
    let text = job.transcribe(wav, language, &mut || false).map_err(|message| Failure::new("transcription-failed", message))?;
    job.save();
    spoken_text(&text.unwrap_or_default())
}

/// ffmpeg recording the default microphone into `wav`. Dropping it ends ffmpeg and removes the file.
struct Recorder {
    child: Child,
    // Only the app's own Pulse capture process can be restarted, once, before any audio arrives.
    retry: Option<(PathBuf, Option<String>)>,
    wav: PathBuf,
    /// What ffmpeg said on its error stream: the only word on why a recording broke.
    log: PathBuf,
}

impl Recorder {
    fn start(ffmpeg: &Path, wav: PathBuf, device: Option<&str>) -> Result<Recorder, Failure> {
        let log = wav.with_extension("log");
        // Both made here, so ffmpeg -y overwrites our own file, never a planted link.
        private_file(&wav).map_err(|error| Failure::new("start-failed", error))?;
        let said = private_file(&log).map_err(|error| {
            let _ = std::fs::remove_file(&wav);
            Failure::new("start-failed", error)
        })?;
        let source = if cfg!(target_os = "macos") {
            ["-f", "avfoundation", "-i", device.unwrap_or(":default")]
        } else if cfg!(windows) {
            ["-f", "dshow", "-i", device.unwrap_or_default()]
        } else {
            ["-f", "pulse", "-i", device.unwrap_or("default")]
        };
        let spawned = super::quiet(Command::new(ffmpeg))
            .args(["-loglevel", "error", "-y"])
            .args(source)
            // Each packet goes to the file as it is recorded, so the meter reads what was just said.
            .args(["-ar", "16000", "-ac", "1", "-flush_packets", "1"])
            .arg(&wav)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(said)
            .spawn();
        match spawned {
            Ok(child) => Ok(Recorder { child, wav, log, retry: cfg!(target_os = "linux").then(|| (ffmpeg.to_owned(), device.map(str::to_owned))) }),
            Err(error) => {
                let _ = std::fs::remove_file(&wav);
                let _ = std::fs::remove_file(&log);
                Err(Failure::new("start-failed", format!("Cannot run ffmpeg: {error}")))
            }
        }
    }

    fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    fn failure(&self) -> Failure {
        recording_failure(&std::fs::read_to_string(&self.log).unwrap_or_default())
    }

    /// Whether a sound reached the file. ffmpeg that loses the sound server first leaves it empty, or with a header alone.
    fn heard(&self) -> bool {
        std::fs::read(&self.wav).map_or(true, |wav| !wav.is_empty() && pcm::layout(&wav).is_none_or(|layout| wav.len() > layout.data))
    }

    /// A new capture on the same device for one that ended by itself before any sound; None when cancelled meanwhile.
    /// The cause is not asked for: ffmpeg reports PulseAudio's error numbers as the system's, so a server that is gone
    /// reads "No such process" or "Generic error in an external library".
    fn recover(self, control: &Receiver<Control>) -> Result<Option<Self>, Failure> {
        let failure = self.failure();
        let Some((ffmpeg, device)) = &self.retry else { return Err(failure) };
        if failure.code == "microphone-blocked" || self.heard() {
            return Err(failure);
        }
        let (ffmpeg, device, wav) = (ffmpeg.clone(), device.clone(), self.wav.clone());
        drop(self);
        if asked(control, Duration::from_millis(250)).is_some() {
            return Ok(None);
        }
        let mut next = Self::start(&ffmpeg, wav, device.as_deref())?;
        next.retry = None;
        Ok(Some(next))
    }

    /// Ends the recording and returns the file. ffmpeg writes the WAV header's sizes only when it quits on "q", not
    /// on a kill.
    fn finish(&mut self) -> Result<Vec<u8>, Failure> {
        let quit = self.child.stdin.take().is_some_and(|mut stdin| stdin.write_all(b"q").and_then(|()| stdin.flush()).is_ok());
        let status = wait(&mut self.child, Duration::from_secs(5));
        if !quit || !status.is_some_and(|status| status.success()) {
            return Err(self.failure());
        }
        std::fs::read(&self.wav).map_err(|error| Failure::new("microphone-failed", format!("Cannot read the recording: {error}")))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.wav);
        let _ = std::fs::remove_file(&self.log);
    }
}

/// The status `child` exits with within `limit`; a child that stays is killed, and None.
fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Why a recording broke, from what ffmpeg said: the system refused the microphone, there is none, or anything else.
fn recording_failure(said: &str) -> Failure {
    let lower = said.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    // PulseAudio's "Access denied" is error 1, which ffmpeg words as EPERM.
    if any(&["permission", "not permitted", "not authorized", "denied", "privacy"]) {
        return Failure::new(
            "microphone-blocked",
            if cfg!(target_os = "macos") {
                "Allow Microphone for Agent in System Settings, Privacy & Security."
            } else {
                "Allow Agent to use the microphone in your system sound settings, then try again."
            },
        );
    }
    if any(&["no such", "not found", "cannot find", "input/output error", "unknown input"]) {
        return Failure::new("microphone-missing", "No microphone input device is available.");
    }
    match said.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => Failure::new("microphone-failed", format!("Recording failed: {line}")),
        None => Failure::new("microphone-failed", "Recording failed. Check that Agent may use the microphone."),
    }
}

/// Reads what the recorder has written since the last look and says how loud it was.
struct Meter {
    wav: PathBuf,
    /// Where the samples start, once the header is there.
    data: Option<u64>,
    /// How far the file has been read.
    read: u64,
}

impl Meter {
    fn new(wav: PathBuf) -> Meter {
        Meter { wav, data: None, read: 0 }
    }

    /// The level of the newest sound; None when nothing new was written.
    fn level(&mut self) -> Option<f32> {
        let mut file = std::fs::File::open(&self.wav).ok()?;
        let data = match self.data {
            Some(data) => data,
            None => {
                let mut head = Vec::new();
                // Through a shared handle: a file both reads and writes, and `by_ref` would not know which is meant.
                (&file).take(4096).read_to_end(&mut head).ok()?;
                let data = pcm::layout(&head)?.data as u64;
                self.data = Some(data);
                self.read = data;
                data
            }
        };
        let len = file.metadata().ok()?.len();
        // Only the newest sound, so a slow look never falls behind, and only whole samples.
        let from = self.read.max(len.saturating_sub(NEWEST)).max(data);
        let from = from + (from - data) % 2;
        let count = len.saturating_sub(from) & !1;
        if count == 0 {
            return None;
        }
        let mut bytes = vec![0; count as usize];
        file.seek(SeekFrom::Start(from)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        self.read = from + count;
        Some(pcm::level_of(&bytes))
    }
}

/// The recording's thread: levels while it records, then what `take` asks for, then `Stopped`.
fn run(mut recorder: Recorder, listener: Option<Listener>, events: Events, control: Receiver<Control>, clip: Clip) {
    let (engine, server, away) = match listener {
        Some(Listener::Here(job, language)) => ("whisper".to_string(), Some((*job, language)), None),
        Some(Listener::Away(away)) => (away.engine(), None, Some(away)),
        None => ("recorder".to_string(), None, None),
    };
    let preview = server.map(|(job, language)| (job.preview(recorder.wav.clone(), language.clone(), events.clone()), language));
    // Asked while the user speaks: a place that cannot take the recording ends it now, not after five minutes of it.
    let ready = away.clone().map(|away| {
        let (answer, ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || answer.send(away.ready()));
        ready
    });
    events.send(DictationEvent::Started { engine });
    let (started, mut meter) = (Instant::now(), Meter::new(recorder.wav.clone()));
    let mut ended = None;
    while ended.is_none() && started.elapsed() < LIMIT {
        match asked(&control, TICK) {
            Some(Control::Stop) => break,
            Some(Control::Cancel) => ended = Some(Ok(None)),
            None if recorder.exited() => match recorder.recover(&control) {
                Ok(Some(next)) => recorder = next,
                result => {
                    if let Some((worker, _)) = preview {
                        let _ = worker.finish();
                    }
                    if let Err(failure) = result {
                        events.fail(failure);
                    }
                    events.send(DictationEvent::Stopped);
                    return;
                }
            },
            None => {
                if let Some(level) = meter.level() {
                    events.send(DictationEvent::Level { level });
                }
                if let Some(Ok(Err(failure))) = ready.as_ref().map(Receiver::try_recv) {
                    ended = Some(Err(failure));
                }
            }
        }
    }
    let mut server = match preview {
        Some((worker, language)) => match worker.finish() {
            Some(job) => Some((job, language)),
            None => {
                ended = Some(Err(Failure::new("transcription-failed", "The speech model stopped unexpectedly.")));
                None
            }
        },
        None => None,
    };
    let ended = ended.unwrap_or_else(|| {
        events.send(DictationEvent::Transcribing);
        match &away {
            Some(away) => send(&mut recorder, &**away, &control),
            None => finish(&mut recorder, server.as_mut(), &control, &clip),
        }
    });
    // Gone before `Stopped`: only a reusable model may remain, never the WAV or its recorder.
    drop(recorder);
    if let Some((job, _)) = server
        && matches!(ended, Ok(Some(_)))
    {
        job.save();
    }
    match ended {
        Ok(Some(event)) => events.send(event),
        Ok(None) => {}
        Err(failure) => events.fail(failure),
    }
    events.send(DictationEvent::Stopped);
}

/// The words of an ended recording from the place it is for, or None when it was cancelled on the way.
fn send(recorder: &mut Recorder, away: &dyn Away, control: &Receiver<Control>) -> Result<Option<DictationEvent>, Failure> {
    if pcm::seconds(&recorder.finish()?) <= 0.0 {
        return Err(Failure::new("microphone-failed", "Nothing was recorded."));
    }
    let mut cancelled = || matches!(control.try_recv(), Ok(Control::Cancel) | Err(TryRecvError::Disconnected));
    let Some(text) = away.transcribe(&recorder.wav, &mut cancelled)? else { return Ok(None) };
    spoken_text(&text).map(|text| Some(DictationEvent::Final { text }))
}

/// The result of an ended recording: its event, or None when it was cancelled on the way.
fn finish(recorder: &mut Recorder, server: Option<&mut (runtime::Job, String)>, control: &Receiver<Control>, clip: &Clip) -> Result<Option<DictationEvent>, Failure> {
    let wav = recorder.finish()?;
    let Some((server, language)) = server else {
        let seconds = pcm::seconds(&wav);
        if seconds <= 0.0 {
            return Err(Failure::new("microphone-failed", "Nothing was recorded."));
        }
        *clip.lock().unwrap() = Some(wav);
        return Ok(Some(DictationEvent::Audio { name: recording_name(), seconds }));
    };

    // A second stop changes nothing; a cancel, or a page that went away, ends the wait.
    let mut cancelled = || matches!(control.try_recv(), Ok(Control::Cancel) | Err(TryRecvError::Disconnected));
    match server.transcribe(&wav, language, &mut cancelled) {
        Ok(Some(text)) => spoken_text(&text).map(|text| Some(DictationEvent::Final { text })),
        Ok(None) => Ok(None),
        Err(message) => Err(Failure::new("transcription-failed", message)),
    }
}

/// The server's answer as one line of text. Silence comes back empty or as whisper's mark for it.
fn spoken_text(answer: &str) -> Result<String, Failure> {
    let text = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text == "[BLANK_AUDIO]" {
        return Err(Failure::new("no-speech", "Heard nothing."));
    }
    Ok(text)
}

#[cfg(unix)]
mod server {
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use crate::speech::Failure;

    /// The model loads in under a second; a slow disk gets a minute, as in the CLI.
    const LOAD_LIMIT: Duration = Duration::from_secs(60);
    /// Five minutes of speech transcribe in well under this on any machine that runs the model at all.
    const ANSWER_LIMIT: Duration = Duration::from_secs(10 * 60);

    /// A whisper-server of one recording. Dropping it ends the server and removes its socket.
    pub(super) struct Server {
        child: Child,
        socket: PathBuf,
    }

    impl Server {
        pub(super) fn start(binary: &Path, model: &Path, socket: PathBuf, translate: bool, cpu: bool, vad: Option<&Path>) -> Result<Server, Failure> {
            let _ = std::fs::remove_file(&socket);
            let child = Command::new(binary)
                .arg("-m")
                .arg(model)
                .arg("--host")
                .arg(&socket)
                .arg("-nt")
                .args(translate.then_some("--translate"))
                .args(cpu.then_some("--no-gpu"))
                .args(vad.map(|_| "--vad"))
                .args(vad.map(|_| "-vm"))
                .args(vad)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| Failure::new("start-failed", format!("Cannot run whisper-server: {error}. Install it: brew install whisper-cpp")))?;
            Ok(Server { child, socket })
        }

        /// The text of `wav`; None when `cancelled` said so while waiting for the model or the answer.
        pub(super) fn transcribe(&mut self, wav: &[u8], language: &str, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, String> {
            let Some(mut stream) = self.connect(cancelled)? else { return Ok(None) };
            let failed = |error: std::io::Error| format!("whisper-server: {error}");
            let boundary = format!("agent-voice-{}", ade_core::store::now_ms());
            // Configure the socket before sending. A fast local server may have
            // answered and closed by the time write_all returns on macOS.
            stream.set_read_timeout(Some(Duration::from_millis(200))).map_err(failed)?;
            stream.write_all(&request(wav, language, &boundary)).map_err(failed)?;
            let started = Instant::now();
            let (mut response, mut chunk) = (Vec::new(), [0u8; 8192]);
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => response.extend_from_slice(&chunk[..count]),
                    Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                        if cancelled() {
                            return Ok(None);
                        }
                        if started.elapsed() > ANSWER_LIMIT {
                            return Err("whisper-server did not answer within 10 minutes.".into());
                        }
                    }
                    Err(error) => return Err(failed(error)),
                }
            }
            answer(&response).map(Some)
        }

        /// The socket appears once the model has loaded, so a short recording may wait for it.
        fn connect(&mut self, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<UnixStream>, String> {
            let deadline = Instant::now() + LOAD_LIMIT;
            loop {
                if let Ok(stream) = UnixStream::connect(&self.socket) {
                    return Ok(Some(stream));
                }
                if let Ok(Some(status)) = self.child.try_wait() {
                    return Err(format!("whisper-server exited with {status} before it loaded the model."));
                }
                if cancelled() {
                    return Ok(None);
                }
                if Instant::now() > deadline {
                    return Err("whisper-server did not load the model within 60 s.".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.socket);
        }
    }

    /// The whole `POST /inference`: the language, plain text as the answer's format, the context size and the file.
    pub(super) fn request(wav: &[u8], language: &str, boundary: &str) -> Vec<u8> {
        let mut body = Vec::with_capacity(wav.len() + 1024);
        for (name, value) in [("language", language), ("response_format", "text"), ("audio_ctx", &audio_ctx(wav.len()).to_string())] {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
        }
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
        body.extend(wav);
        body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        let head = format!("POST /inference HTTP/1.1\r\nHost: localhost\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        let mut request = head.into_bytes();
        request.append(&mut body);
        request
    }

    /// The text of the server's response. It answers a failed transcription with 200 and a JSON error.
    pub(super) fn answer(response: &[u8]) -> Result<String, String> {
        let response = String::from_utf8_lossy(response);
        let (status, text) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
        if !status.starts_with("HTTP/1.1 200") || text.starts_with("{\"error\"") {
            let said = if text.trim().is_empty() { status.lines().next().unwrap_or("no answer") } else { text.trim() };
            return Err(format!("whisper-server failed: {said}"));
        }
        Ok(text.to_string())
    }

    /// The encoder's context in 20 ms frames: the clip plus 5 s, at least 10 s, at most the full 30 s window. It
    /// encodes a 5 s clip 3x faster; a margin under ~3 s made large-v3-turbo repeat itself (the CLI's finding).
    pub(super) fn audio_ctx(wav_bytes: usize) -> usize {
        (wav_bytes / 640 + 250).clamp(512, 1500)
    }
}

#[cfg(not(unix))]
mod server {
    use std::path::{Path, PathBuf};

    use crate::speech::Failure;

    /// No server here: `program` never chooses one on Windows.
    pub(super) struct Server;

    impl Server {
        pub(super) fn start(_binary: &Path, _model: &Path, _socket: PathBuf, _translate: bool, _cpu: bool, _vad: Option<&Path>) -> Result<Server, Failure> {
            Ok(Server)
        }

        pub(super) fn transcribe(&mut self, _wav: &[u8], _language: &str, _cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, String> {
            Err("whisper-server does not run on Windows.".into())
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::mpsc;

    use super::server::{answer, audio_ctx, request};
    use super::*;
    use crate::speech::tests::{recorded, until_stopped};

    /// A folder with a short path: a socket's path may be about a hundred bytes, and the system's temp folder is long.
    fn short_dir() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("ade-t3-6517-media-voice-").tempdir_in("/tmp").unwrap()
    }

    /// An executable shell script named `name` in `dir`.
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        // Copied by a process of its own: a file this one holds open for writing may leak into a child another test
        // starts at that moment, and Linux then refuses to run it ("Text file busy").
        let text = dir.join(format!("{name}.script"));
        std::fs::write(&text, format!("#!/bin/sh\n{body}")).unwrap();
        assert!(Command::new("cp").args([&text, &path]).status().unwrap().success());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// An ffmpeg that "records" the tone beside it into its last argument and, like ffmpeg, ends on a key.
    fn fake_ffmpeg(dir: &Path) -> (PathBuf, Vec<u8>) {
        let tone = pcm::wav(&pcm::tone(0.5), pcm::RATE);
        std::fs::write(dir.join("tone.wav"), &tone).unwrap();
        let ffmpeg = script(dir, "ffmpeg", "for last; do :; done\ncat \"$(dirname \"$0\")/tone.wav\" > \"$last\"\ndd bs=1 count=1 >/dev/null 2>&1\nexit 0\n");
        (ffmpeg, tone)
    }

    fn setup(home: &Path, ffmpeg: PathBuf, whisper_server: Option<PathBuf>) -> Setup {
        std::fs::create_dir_all(home.join(".agents/models")).unwrap();
        std::fs::write(home.join(".agents/models/ggml-tiny.bin"), "").unwrap();
        Setup { home: Some(home.to_path_buf()), ffmpeg: Some(ffmpeg), whisper_server, model: "tiny".into(), language: "auto".into(), ..Setup::default() }
    }

    fn wait_for(events: &mpsc::Receiver<DictationEvent>, wanted: impl Fn(&DictationEvent) -> bool) {
        loop {
            if wanted(&events.recv_timeout(Duration::from_secs(20)).expect("the event arrives")) {
                return;
            }
        }
    }

    /// What a fake server reads: the whole request, by its `Content-Length`.
    fn read_request(stream: &mut UnixStream) -> Vec<u8> {
        let (mut request, mut chunk) = (Vec::new(), [0u8; 4096]);
        loop {
            let count = stream.read(&mut chunk).unwrap();
            request.extend_from_slice(&chunk[..count]);
            if let Some(head) = request.windows(4).position(|four| four == b"\r\n\r\n") {
                let length: usize = String::from_utf8_lossy(&request[..head]).lines().find_map(|line| line.strip_prefix("Content-Length: ").map(str::to_string)).unwrap().parse().unwrap();
                if request.len() - head - 4 >= length {
                    return request;
                }
            }
            assert!(count > 0, "the request ends before its body");
        }
    }

    /// Answers one request on `listener` with `text` and returns the request.
    fn serve(listener: UnixListener, text: &'static str) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes()).unwrap();
            request
        })
    }

    #[test]
    fn the_request_is_the_clis_inference_form() {
        let sent = String::from_utf8(request(b"RIFFdata", "pl", "edge")).unwrap();
        let (head, body) = sent.split_once("\r\n\r\n").unwrap();
        assert_eq!(head, format!("POST /inference HTTP/1.1\r\nHost: localhost\r\nContent-Type: multipart/form-data; boundary=edge\r\nContent-Length: {}\r\nConnection: close", body.len()));
        assert_eq!(
            body,
            "--edge\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\npl\r\n--edge\r\nContent-Disposition: form-data; name=\"response_format\"\r\n\r\ntext\r\n--edge\r\nContent-Disposition: form-data; name=\"audio_ctx\"\r\n\r\n512\r\n--edge\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n--edge--\r\n"
        );
    }

    #[test]
    fn audio_ctx_covers_the_clip_with_a_margin() {
        assert_eq!(audio_ctx(32_000), 512);
        assert_eq!(audio_ctx(14 * 32_000), 950);
        assert_eq!(audio_ctx(60 * 32_000), 1500);
    }

    #[test]
    fn an_answer_is_text_only_with_200_and_no_json_error() {
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n hello\n"), Ok(" hello\n".to_string()));
        assert_eq!(answer(b"HTTP/1.1 200 OK\r\n\r\n{\"error\":\"failed to read audio\"}"), Err("whisper-server failed: {\"error\":\"failed to read audio\"}".to_string()));
        assert_eq!(answer(b"HTTP/1.1 500 Internal Server Error\r\n\r\nboom\n"), Err("whisper-server failed: boom".to_string()));
        assert_eq!(answer(b"HTTP/1.1 503 Service Unavailable\r\n\r\n"), Err("whisper-server failed: HTTP/1.1 503 Service Unavailable".to_string()));
        assert_eq!(answer(b""), Err("whisper-server failed: no answer".to_string()));
    }

    #[test]
    fn segments_join_into_a_line_and_silence_is_no_speech() {
        assert_eq!(spoken_text(" fix the\n parser\n"), Ok("fix the parser".to_string()));
        for silence in ["", " \n", "\n [BLANK_AUDIO]\n"] {
            assert_eq!(spoken_text(silence), Err(Failure::new("no-speech", "Heard nothing.")));
        }
    }

    #[test]
    fn what_ffmpeg_said_names_the_failure() {
        assert_eq!(recording_failure("[avfoundation] Failed to create AV capture input device: Permission denied\n").code, "microphone-blocked");
        assert_eq!(recording_failure("This app is not authorized to capture audio\n").code, "microphone-blocked");
        assert_eq!(recording_failure("[in#0 @ 0xaaaad0f36870] Error opening input: Operation not permitted\n").code, "microphone-blocked");
        assert_eq!(recording_failure(":default: Input/output error\n").code, "microphone-missing");
        assert_eq!(recording_failure("default: No such file or directory\n").code, "microphone-missing");
        assert_eq!(recording_failure("\n  pulse: Connection refused\n"), Failure::new("microphone-failed", "Recording failed: pulse: Connection refused"));
        assert_eq!(recording_failure(""), Failure::new("microphone-failed", "Recording failed. Check that Agent may use the microphone."));
    }

    #[test]
    fn the_meter_reads_only_what_was_written_since_the_last_look() {
        let dir = short_dir();
        let wav = dir.path().join("meter.wav");
        let mut meter = Meter::new(wav.clone());
        assert_eq!(meter.level(), None, "no file yet");
        std::fs::write(&wav, &pcm::wav(&[], pcm::RATE)[..40]).unwrap();
        assert_eq!(meter.level(), None, "a header still being written");
        std::fs::write(&wav, pcm::wav(&pcm::tone(0.25), pcm::RATE)).unwrap();
        let level = meter.level().expect("the tone is new");
        assert!(level > 0.5 && level < 0.62, "{level}");
        assert_eq!(meter.level(), None, "nothing new");
        let mut file = std::fs::OpenOptions::new().append(true).open(&wav).unwrap();
        // Silence, and half a sample that is not one yet.
        file.write_all(&[0; 801]).unwrap();
        assert_eq!(meter.level(), Some(0.0));
        assert_eq!(meter.level(), None, "half a sample waits for its other half");
    }

    #[test]
    fn a_device_says_what_is_missing_in_the_order_it_is_needed() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let ready = setup(dir.path(), ffmpeg, Some(dir.path().join("whisper-server")));
        assert_eq!((recorder_unavailable(&ready), unavailable(&ready)), (None, None));
        let no_model = Setup { model: "large-v3".into(), ..ready.clone() };
        assert!(unavailable(&no_model).unwrap().contains(&format!("No model at {}", dir.path().join(".agents/models/ggml-large-v3.bin").display())));
        assert_eq!(recorder_unavailable(&no_model), None);
        assert!(unavailable(&Setup { whisper_server: None, ..ready.clone() }).unwrap().starts_with("Transcription needs whisper-server."));
        // A model of the app's own engine needs its file alone, and only the app can fetch it.
        let own = Setup { whisper_server: None, app: Some(dir.path().join("Agent")), model: "moonshine-tiny".into(), ..ready.clone() };
        let file = dir.path().join(".agents/models/moonshine-tiny-Q8_0.gguf");
        assert_eq!(unavailable(&own), Some(format!("No model at {}. Download one in Settings, Voice.", file.display())));
        std::fs::write(&file, "").unwrap();
        assert_eq!(unavailable(&own), None);
        let no_ffmpeg = Setup { ffmpeg: None, ..ready.clone() };
        assert!(recorder_unavailable(&no_ffmpeg).unwrap().starts_with("Recording needs ffmpeg."));
        assert_eq!(unavailable(&no_ffmpeg), recorder_unavailable(&no_ffmpeg));
        assert!(recorder_unavailable(&Setup { home: None, ..ready }).unwrap().contains("home folder"));
    }

    #[test]
    fn a_server_transcribes_over_its_socket() {
        let dir = short_dir();
        let socket = dir.path().join("w.sock");
        let mut server = Server::start(&script(dir.path(), "whisper-server", "exec sleep 30\n"), Path::new("/nonexistent/model.bin"), socket.clone(), false, false, None).unwrap();
        let served = serve(UnixListener::bind(&socket).unwrap(), " fix the\n parser\n");
        assert_eq!(server.transcribe(b"RIFFdata", "pl", &mut || false), Ok(Some(" fix the\n parser\n".to_string())));
        let request = String::from_utf8(served.join().unwrap()).unwrap();
        assert!(request.starts_with("POST /inference HTTP/1.1\r\n"), "{request}");
        assert!(request.contains("name=\"language\"\r\n\r\npl\r\n") && request.contains("\r\n\r\nRIFFdata\r\n--agent-voice-"), "{request}");
        drop(server);
        assert!(!socket.exists(), "the socket goes with the server");
    }

    #[test]
    fn a_server_that_dies_or_a_cancel_ends_the_wait_for_the_model() {
        let dir = short_dir();
        let mut dead = Server::start(&script(dir.path(), "dies", "exit 3\n"), Path::new("/nonexistent/model.bin"), dir.path().join("dead.sock"), false, false, None).unwrap();
        let failed = dead.transcribe(b"RIFF", "auto", &mut || false).unwrap_err();
        assert!(failed.contains("before it loaded the model"), "{failed}");
        let mut slow = Server::start(&script(dir.path(), "whisper-server", "exec sleep 30\n"), Path::new("/nonexistent/model.bin"), dir.path().join("slow.sock"), false, false, None).unwrap();
        let mut asked = 0;
        let mut cancelled = || {
            asked += 1;
            asked > 3
        };
        assert_eq!(slow.transcribe(b"RIFF", "auto", &mut cancelled), Ok(None));
    }

    #[test]
    fn a_missing_binary_is_a_start_failure_and_leaves_nothing() {
        let dir = short_dir();
        let setup = setup(dir.path(), dir.path().join("no-ffmpeg"), None);
        let (events, _seen) = recorded();
        let (_ask, control) = mpsc::channel();
        let failure = start(&setup, Take::Audio, events, control, Clip::default()).unwrap_err();
        assert_eq!(failure.code, "start-failed");
        assert!(failure.message.starts_with("Cannot run ffmpeg: "), "{failure}");
        assert_eq!(std::fs::read_dir(dir.path().join(".agents/voice")).unwrap().count(), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn priority_test_records_the_connected_microphone_without_starting_a_model() {
        let dir = short_dir();
        let (_, tone) = fake_ffmpeg(dir.path());
        let ffmpeg = script(
            dir.path(),
            "mic-probe",
            r#"case " $* " in
 *" -list_devices true "*) printf '%s\n' '[AVF @ addr] AVFoundation audio devices:' '[AVF @ addr] [0] Built-in' '[AVF @ addr] [7] USB' >&2; exit 1;;
esac
printf '%s\n' "$@" > "$(dirname "$0")/options"
exec "$(dirname "$0")/ffmpeg" "$@"
"#,
        );
        let model = script(dir.path(), "whisper-server", r#"touch "$(dirname "$0")/started-model""#);
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let clip = Clip::default();
        let order = ["Absent".into(), "USB".into(), "Built-in".into()];
        start_with_inputs(&setup(dir.path(), ffmpeg, Some(model)), &order, Take::Audio, events, control, clip.clone()).unwrap();
        wait_for(&seen, |event| matches!(event, DictationEvent::Level { .. }));
        ask.send(Control::Stop).unwrap();
        assert!(until_stopped(&seen).iter().any(|e| matches!(e, DictationEvent::Audio { .. })));
        assert_eq!(clip.lock().unwrap().take(), Some(tone));
        assert!(std::fs::read_to_string(dir.path().join("options")).unwrap().contains("-i\n:7\n"));
        assert!(!dir.path().join("started-model").exists());
    }

    #[test]
    fn an_audio_recording_is_the_recorders_file() {
        let dir = short_dir();
        let (ffmpeg, tone) = fake_ffmpeg(dir.path());
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let clip = Clip::default();
        start(&setup(dir.path(), ffmpeg, None), Take::Audio, events, control, clip.clone()).unwrap();
        assert_eq!(seen.recv_timeout(Duration::from_secs(20)).unwrap(), DictationEvent::Started { engine: "recorder".into() });
        wait_for(&seen, |event| matches!(event, DictationEvent::Level { level } if *level > 0.5));
        ask.send(Control::Stop).unwrap();
        let ended = until_stopped(&seen);
        let [DictationEvent::Transcribing, DictationEvent::Audio { name, seconds }, DictationEvent::Stopped] = ended.as_slice() else { panic!("{ended:?}") };
        assert!(name.starts_with("voice-") && name.ends_with(".wav"), "{name}");
        assert!((seconds - 0.5).abs() < 0.01, "{seconds}");
        assert_eq!(clip.lock().unwrap().take(), Some(tone));
        assert_eq!(std::fs::read_dir(dir.path().join(".agents/voice")).unwrap().count(), 0, "nothing of the recording stays on disk");
    }

    #[test]
    fn a_recording_becomes_text_through_the_server() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let whisper_server = script(
            dir.path(),
            "whisper-server",
            r#"printf '%s\n' "$@" > "$(dirname "$0")/args"
exec sleep 30
"#,
        );
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let mut profile = runtime::Profile::new(runtime::Cache::default(), "auto", "min_2", false).unwrap();
        profile.vad = Some(dir.path().join("silero.bin"));
        start(&setup(dir.path(), ffmpeg, Some(whisper_server)), Take::Text { language: "pl".into(), translate: true, profile }, events, control, Clip::default()).unwrap();
        // The recording's files are named alike: the socket the engine will call is beside its WAV.
        let voice = dir.path().join(".agents/voice");
        let wav = std::fs::read_dir(&voice).unwrap().map(|entry| entry.unwrap().path()).find(|path| path.extension().is_some_and(|ext| ext == "wav")).expect("the recording's file");
        let served = serve(UnixListener::bind(wav.with_extension("sock")).unwrap(), " fix the\n parser\n");
        assert_eq!(seen.recv_timeout(Duration::from_secs(20)).unwrap(), DictationEvent::Started { engine: "whisper".into() });
        let args = dir.path().join("args");
        for _ in 0..200 {
            if std::fs::read_to_string(&args).unwrap_or_default().lines().any(|arg| arg == "--translate") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let options = std::fs::read_to_string(args).unwrap();
        assert!(options.lines().any(|arg| arg == "--translate"));
        assert!(options.contains(&format!("--vad\n-vm\n{}\n", dir.path().join("silero.bin").display())));
        ask.send(Control::Stop).unwrap();
        assert_eq!(until_stopped(&seen), vec![DictationEvent::Transcribing, DictationEvent::Final { text: "fix the parser".into() }, DictationEvent::Stopped]);
        let request = served.join().unwrap();
        let request = String::from_utf8_lossy(&request);
        assert!(request.contains("name=\"language\"\r\n\r\npl\r\n") && request.contains("\r\n\r\nRIFF"), "the language and the recording are sent");
        assert_eq!(std::fs::read_dir(&voice).unwrap().count(), 0, "nothing of the recording stays on disk");
    }

    #[test]
    fn a_recording_becomes_text_through_the_apps_own_engine() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        // It keeps what it was asked and answers each recording: the previews and the final one.
        let app = script(
            dir.path(),
            "Agent",
            r#"echo "$@" >> "$(dirname "$0")/args"
echo '{}'
id=0
while read -r ask; do
    id=$((id + 1))
    echo "$ask" >> "$(dirname "$0")/asked"
    dd bs=1 count="$(echo "$ask" | sed 's/.*"bytes":\([0-9]*\).*/\1/')" 2>/dev/null | cat >/dev/null
    echo "{\"id\":$id,\"text\":\" fix the  parser \"}"
done
"#,
        );
        let mut setup = Setup { app: Some(app), model: "moonshine-tiny".into(), ..setup(dir.path(), ffmpeg, None) };
        std::fs::write(dir.path().join(".agents/models/moonshine-tiny-Q8_0.gguf"), "").unwrap();
        let cache = runtime::Cache::default();
        let dictate = |setup: &Setup| {
            let (events, seen) = recorded();
            let (ask, control) = mpsc::channel();
            let profile = runtime::Profile::new(cache.clone(), "cpu", "min_2", false).unwrap();
            start(setup, Take::Text { language: "en".into(), translate: false, profile }, events, control, Clip::default()).unwrap();
            wait_for(&seen, |event| matches!(event, DictationEvent::Level { .. }));
            ask.send(Control::Stop).unwrap();
            assert_eq!(until_stopped(&seen), vec![DictationEvent::Transcribing, DictationEvent::Final { text: "fix the parser".into() }, DictationEvent::Stopped]);
        };
        // The model stays loaded for the next recording.
        dictate(&setup);
        dictate(&setup);
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("args"), format!("--transcriber {} cpu\n", dir.path().join(".agents/models/moonshine-tiny-Q8_0.gguf").display()));
        assert_eq!(read("asked").lines().count(), 2);
        // Another model is another process.
        setup.model = "canary-180m-flash".into();
        std::fs::write(dir.path().join(".agents/models/canary-180m-flash-Q8_0.gguf"), "").unwrap();
        dictate(&setup);
        assert_eq!(read("args").lines().count(), 2);
        assert_eq!(std::fs::read_dir(dir.path().join(".agents/voice")).unwrap().count(), 0, "nothing of the recording stays on disk");
        cache.unload();
    }

    /// A place away from this device that answers what a test tells it to, and keeps the recordings it got.
    struct Place {
        ready: Result<(), Failure>,
        text: Result<Option<String>, Failure>,
        got: std::sync::Mutex<Vec<Vec<u8>>>,
    }

    impl Away for Place {
        fn engine(&self) -> String {
            "environment:studio".into()
        }

        fn ready(&self) -> Result<(), Failure> {
            self.ready.clone()
        }

        fn transcribe(&self, wav: &Path, _: &mut dyn FnMut() -> bool) -> Result<Option<String>, Failure> {
            self.got.lock().unwrap().push(std::fs::read(wav).unwrap());
            self.text.clone()
        }
    }

    #[test]
    fn a_recording_for_another_place_is_sent_once_and_leaves_nothing_here() {
        let dir = short_dir();
        let (ffmpeg, tone) = fake_ffmpeg(dir.path());
        let model = script(dir.path(), "whisper-server", r#"touch "$(dirname "$0")/started-model""#);
        let unreached = Failure::new("environment-failed", "Studio did not answer at http://127.0.0.1:1.");
        for (text, wanted) in [
            (Ok(Some(" fix the\n parser ".to_string())), Some(DictationEvent::Final { text: "fix the parser".into() })),
            (Ok(None), None),
            (Err(unreached.clone()), Some(DictationEvent::Error { code: "environment-failed".into(), message: unreached.message.clone() })),
        ] {
            let place = Arc::new(Place { ready: Ok(()), text, got: Default::default() });
            let (events, seen) = recorded();
            let (ask, control) = mpsc::channel();
            start(&setup(dir.path(), ffmpeg.clone(), Some(model.clone())), Take::Sent(place.clone()), events, control, Clip::default()).unwrap();
            assert_eq!(seen.recv_timeout(Duration::from_secs(20)).unwrap(), DictationEvent::Started { engine: "environment:studio".into() });
            wait_for(&seen, |event| matches!(event, DictationEvent::Level { .. }));
            ask.send(Control::Stop).unwrap();
            let expected: Vec<_> = [Some(DictationEvent::Transcribing), wanted, Some(DictationEvent::Stopped)].into_iter().flatten().collect();
            assert_eq!(until_stopped(&seen), expected);
            assert_eq!(*place.got.lock().unwrap(), std::slice::from_ref(&tone));
            assert_eq!(std::fs::read_dir(dir.path().join(".agents/voice")).unwrap().count(), 0);
        }
        assert!(!dir.path().join("started-model").exists(), "this device's own model never steps in");
    }

    #[test]
    fn a_place_that_cannot_take_the_recording_ends_it_while_the_user_speaks() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let missing = Failure::new("cloud-failed", "Add your OpenAI API key in Settings → Voice.");
        let place = Arc::new(Place { ready: Err(missing.clone()), text: Ok(None), got: Default::default() });
        let (events, seen) = recorded();
        let (_ask, control) = mpsc::channel();
        start(&setup(dir.path(), ffmpeg, None), Take::Sent(place.clone()), events, control, Clip::default()).unwrap();
        let ended = until_stopped(&seen);
        assert_eq!(ended[1..], [DictationEvent::Error { code: "cloud-failed".into(), message: missing.message }, DictationEvent::Stopped]);
        assert!(place.got.lock().unwrap().is_empty(), "nothing was sent");
    }

    #[test]
    fn streaming_reports_a_preview_then_replaces_it_with_the_final_transcript() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let binary = script(dir.path(), "whisper-server", "exec sleep 30\n");
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let profile = runtime::Profile::new(runtime::Cache::default(), "cpu", "min_2", true).unwrap();
        start(&setup(dir.path(), ffmpeg, Some(binary)), Take::Text { language: "pl".into(), translate: false, profile }, events, control, Clip::default()).unwrap();
        let voice = dir.path().join(".agents/voice");
        let wav = std::fs::read_dir(&voice).unwrap().map(|e| e.unwrap().path()).find(|path| path.extension().is_some_and(|ext| ext == "wav")).unwrap();
        let listener = UnixListener::bind(wav.with_extension("sock")).unwrap();
        let preview = serve(listener.try_clone().unwrap(), "a preview");
        wait_for(&seen, |event| matches!(event,DictationEvent::Partial{text} if text=="a preview"));
        assert!(preview.join().unwrap().windows(4).any(|s| s == b"RIFF"));
        let final_answer = serve(listener, "the final transcript");
        ask.send(Control::Stop).unwrap();
        assert_eq!(until_stopped(&seen), vec![DictationEvent::Transcribing, DictationEvent::Final { text: "the final transcript".into() }, DictationEvent::Stopped]);
        final_answer.join().unwrap();
        assert_eq!(std::fs::read_dir(voice).unwrap().count(), 0);
    }

    #[test]
    fn pulse_restarts_its_own_empty_capture_once_and_keeps_the_device() {
        let dir = short_dir();
        let (_, tone) = fake_ffmpeg(dir.path());
        let wrapper = script(
            dir.path(),
            "capture",
            r#"
base=$(dirname "$0")
echo "$@" >> "$base/calls"
if [ ! -f "$base/first" ]; then
    touch "$base/first"
    echo "pulse: Connection refused" >&2
    exit 1
fi
exec "$base/ffmpeg" "$@"
"#,
        );
        let mut recorder = Recorder::start(&wrapper, dir.path().join("clip.wav"), Some("studio-input")).unwrap();
        recorder.retry = Some((wrapper, Some("studio-input".into())));
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let clip = Clip::default();
        let output = clip.clone();
        let worker = std::thread::spawn(move || run(recorder, None, events, control, output));
        wait_for(&seen, |event| matches!(event, DictationEvent::Level { .. }));
        ask.send(Control::Stop).unwrap();
        let result = until_stopped(&seen);
        worker.join().unwrap();
        assert!(matches!(result.as_slice(), [DictationEvent::Transcribing, DictationEvent::Audio { .. }, DictationEvent::Stopped]));
        assert_eq!(clip.lock().unwrap().take(), Some(tone));
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 2);
        assert!(calls.lines().all(|args| args.contains("-i studio-input ")));
    }

    #[test]
    fn pulse_respects_cancel_denial_recorded_bytes_and_one_retry_limit() {
        for case in ["cancel", "denied", "partial", "offline", "header"] {
            let dir = short_dir();
            std::fs::write(dir.path().join("header"), pcm::wav(&[], pcm::RATE)).unwrap();
            let binary = script(
                dir.path(),
                "capture",
                &format!(
                    r#"
echo attempt >> "$(dirname "$0")/calls"
for last; do :; done
if [ "{case}" = partial ]; then echo data > "$last"; fi
if [ "{case}" = header ]; then cat "$(dirname "$0")/header" > "$last"; echo "Generic error in an external library" >&2; exit 0; fi
echo "pulse: Connection refused {case}" >&2
exit 1
"#
                ),
            );
            let wav = dir.path().join("clip.wav");
            let mut recorder = Recorder::start(&binary, wav.clone(), None).unwrap();
            recorder.retry = Some((binary, None));
            let (ask, control) = mpsc::channel();
            recorder.child.wait().unwrap();
            if case == "cancel" {
                ask.send(Control::Cancel).unwrap();
            }
            match recorder.recover(&control) {
                Ok(None) => assert_eq!(case, "cancel"),
                Err(error) if case == "denied" => assert_eq!(error.code, "microphone-blocked"),
                Err(_) => assert_eq!(case, "partial"),
                Ok(Some(mut next)) => {
                    assert!(matches!(case, "offline" | "header"), "{case}");
                    next.child.wait().unwrap();
                    assert!(next.recover(&control).is_err());
                }
            }
            assert!(!wav.exists() && !wav.with_extension("log").exists());
            assert_eq!(std::fs::read_to_string(dir.path().join("calls")).unwrap().lines().count(), if matches!(case, "offline" | "header") { 2 } else { 1 });
        }
    }

    /// A private PulseAudio with one source that hears what is written to `mic`, and a wrapper that sends the real
    /// ffmpeg to it and notes each start.
    #[cfg(target_os = "linux")]
    struct Pulse {
        dir: tempfile::TempDir,
        server: Child,
        ffmpeg: PathBuf,
        address: String,
        protocol: String,
    }

    #[cfg(target_os = "linux")]
    impl Pulse {
        fn start(refuse: bool) -> Pulse {
            let dir = short_dir();
            let path = dir.path().display();
            // A client of the server's own user is always let in over its socket, so a refusal needs TCP and a wrong cookie.
            let (address, protocol) = if refuse {
                let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                std::fs::write(dir.path().join("cookie"), [7; 256]).unwrap();
                (format!("tcp:127.0.0.1:{port}"), format!("module-native-protocol-tcp port={port} listen=127.0.0.1 auth-cookie={path}/cookie"))
            } else {
                (format!("unix:{path}/pulse.sock"), format!("module-native-protocol-unix socket={path}/pulse.sock"))
            };
            std::fs::write(dir.path().join("other-cookie"), [8; 256]).unwrap();
            let ffmpeg = script(
                dir.path(),
                "ffmpeg",
                &format!("echo \"$@\" >> {path}/calls\nHOME={path} PULSE_COOKIE={path}/other-cookie PULSE_SERVER={address} PATH=/usr/local/bin:/usr/bin:/bin exec ffmpeg \"$@\"\n"),
            );
            let server = Self::serve(dir.path(), &protocol);
            let pulse = Pulse { dir, server, ffmpeg, address, protocol };
            pulse.until(|pulse| pulse.pactl(&["info"]).is_some() || refuse && pulse.listens());
            pulse
        }

        fn serve(dir: &Path, protocol: &str) -> Child {
            // PulseAudio makes its pipe anew and does not start over one a crash left behind.
            let _ = std::fs::remove_file(dir.join("mic"));
            Command::new("pulseaudio")
                .args(["-n", "--daemonize=no", "--use-pid-file=no", "--exit-idle-time=-1", "-L", protocol, "-L"])
                .arg(format!("module-pipe-source source_name=studio-input file={}/mic format=s16le rate=16000 channels=1", dir.display()))
                .env("HOME", dir)
                .env("XDG_RUNTIME_DIR", dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("the test needs pulseaudio")
        }

        fn until(&self, ready: impl Fn(&Pulse) -> bool) {
            let started = Instant::now();
            while !ready(self) {
                assert!(started.elapsed() < Duration::from_secs(20), "the sound server is not ready");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn listens(&self) -> bool {
            self.address.strip_prefix("tcp:").is_some_and(|address| std::net::TcpStream::connect(address).is_ok())
        }

        fn pactl(&self, args: &[&str]) -> Option<String> {
            let out = Command::new("pactl").args(args).env("PULSE_SERVER", &self.address).env("HOME", self.dir.path()).output().expect("the test needs pactl");
            out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
        }

        fn record(&self) -> (mpsc::Sender<Control>, mpsc::Receiver<DictationEvent>, Clip) {
            let recorder = Recorder::start(&self.ffmpeg, self.dir.path().join("clip.wav"), Some("studio-input")).unwrap();
            let (events, seen) = recorded();
            let (ask, control) = mpsc::channel();
            let clip = Clip::default();
            let output = clip.clone();
            std::thread::spawn(move || run(recorder, None, events, control, output));
            (ask, seen, clip)
        }

        /// ffmpeg is recording from the source.
        fn until_captured(&self) {
            self.until(|pulse| pulse.pactl(&["list", "short", "source-outputs"]).is_some_and(|list| !list.trim().is_empty()));
        }

        fn crash(&mut self) {
            self.server.kill().unwrap();
            self.server.wait().unwrap();
        }

        /// A tone into the source until the returned end is dropped: ffmpeg only answers "q" between packets.
        fn speak(&self) -> mpsc::Sender<()> {
            let (stop, stopped) = mpsc::channel();
            let mut mic = std::fs::OpenOptions::new().write(true).open(self.dir.path().join("mic")).unwrap();
            std::thread::spawn(move || {
                let tone = pcm::wav(&pcm::tone(0.1), pcm::RATE)[44..].to_vec();
                while stopped.try_recv() != Err(TryRecvError::Disconnected) && mic.write_all(&tone).is_ok() {}
            });
            stop
        }

        fn calls(&self) -> usize {
            let calls = std::fs::read_to_string(self.dir.path().join("calls")).unwrap();
            assert!(calls.lines().all(|args| args.contains("-f pulse -i studio-input ")), "{calls}");
            calls.lines().count()
        }

        /// The error a recording ended with, after `Started` and any levels.
        fn failure(seen: &mpsc::Receiver<DictationEvent>) -> Option<String> {
            let mut events = until_stopped(seen);
            events.retain(|event| !matches!(event, DictationEvent::Started { .. } | DictationEvent::Level { .. }));
            match events.as_slice() {
                [DictationEvent::Error { code, .. }, DictationEvent::Stopped] => Some(code.clone()),
                [DictationEvent::Stopped] => None,
                other => panic!("{other:?}"),
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Pulse {
        fn drop(&mut self) {
            let _ = self.server.kill();
            let _ = self.server.wait();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pulseaudio_that_comes_back_before_any_sound_goes_on_recording_the_same_source() {
        let mut pulse = Pulse::start(false);
        let (ask, seen, clip) = pulse.record();
        pulse.until_captured();
        pulse.crash();
        // systemd starts a crashed server again 100 ms later.
        std::thread::sleep(Duration::from_millis(100));
        pulse.server = Pulse::serve(pulse.dir.path(), &pulse.protocol);
        pulse.until_captured();
        let _voice = pulse.speak();
        wait_for(&seen, |event| matches!(event, DictationEvent::Level { level } if *level > 0.3));
        ask.send(Control::Stop).unwrap();
        let mut ended = until_stopped(&seen);
        ended.retain(|event| !matches!(event, DictationEvent::Level { .. }));
        assert!(matches!(ended.as_slice(), [DictationEvent::Transcribing, DictationEvent::Audio { .. }, DictationEvent::Stopped]), "{ended:?}");
        let wav = clip.lock().unwrap().take().unwrap();
        assert!(pcm::seconds(&wav) > 0.0 && wav[pcm::layout(&wav).unwrap().data..].iter().any(|byte| *byte != 0));
        assert_eq!(pulse.calls(), 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pulseaudio_that_stays_away_is_asked_once_more_and_not_after_a_cancel_or_a_sound() {
        let mut away = Pulse::start(false);
        let (_ask, seen, _) = away.record();
        away.until_captured();
        away.crash();
        assert_eq!((Pulse::failure(&seen).as_deref(), away.calls()), (Some("microphone-missing"), 2));

        let mut cancelled = Pulse::start(false);
        let (ask, seen, _) = cancelled.record();
        cancelled.until_captured();
        cancelled.crash();
        std::thread::sleep(Duration::from_millis(100));
        ask.send(Control::Cancel).unwrap();
        assert_eq!((Pulse::failure(&seen), cancelled.calls()), (None, 1));

        let mut heard = Pulse::start(false);
        let (_ask, seen, _) = heard.record();
        heard.until_captured();
        let _voice = heard.speak();
        wait_for(&seen, |event| matches!(event, DictationEvent::Level { .. }));
        heard.crash();
        assert_eq!((Pulse::failure(&seen).as_deref(), heard.calls()), (Some("microphone-failed"), 1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pulseaudio_that_refuses_the_app_says_how_to_allow_the_microphone() {
        let pulse = Pulse::start(true);
        let (_ask, seen, _) = pulse.record();
        assert_eq!((Pulse::failure(&seen).as_deref(), pulse.calls()), (Some("microphone-blocked"), 1));
    }

    #[test]
    fn a_refused_microphone_is_reported_and_ends_the_recording() {
        let dir = short_dir();
        let ffmpeg = script(dir.path(), "ffmpeg", "echo 'Failed to create AV capture input device: Permission denied' >&2\nexit 1\n");
        let (events, seen) = recorded();
        let (_ask, control) = mpsc::channel();
        start(&setup(dir.path(), ffmpeg, None), Take::Audio, events, control, Clip::default()).unwrap();
        let ended = until_stopped(&seen);
        assert_eq!(
            ended,
            vec![
                DictationEvent::Started { engine: "recorder".into() },
                DictationEvent::Error { code: "microphone-blocked".into(), message: recording_failure("Permission denied").message },
                DictationEvent::Stopped,
            ]
        );
    }

    #[test]
    fn a_cancelled_recording_leaves_no_result_and_no_file() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel();
        let clip = Clip::default();
        start(&setup(dir.path(), ffmpeg, None), Take::Audio, events, control, clip.clone()).unwrap();
        wait_for(&seen, |event| matches!(event, DictationEvent::Started { .. }));
        ask.send(Control::Cancel).unwrap();
        assert_eq!(until_stopped(&seen), vec![DictationEvent::Stopped]);
        assert_eq!(clip.lock().unwrap().take(), None);
        assert_eq!(std::fs::read_dir(dir.path().join(".agents/voice")).unwrap().count(), 0);
    }

    #[test]
    fn a_page_that_goes_away_cancels() {
        let dir = short_dir();
        let (ffmpeg, _) = fake_ffmpeg(dir.path());
        let (events, seen) = recorded();
        let (ask, control) = mpsc::channel::<Control>();
        start(&setup(dir.path(), ffmpeg, None), Take::Audio, events, control, Clip::default()).unwrap();
        wait_for(&seen, |event| matches!(event, DictationEvent::Started { .. }));
        drop(ask);
        assert_eq!(until_stopped(&seen), vec![DictationEvent::Stopped]);
    }
}
