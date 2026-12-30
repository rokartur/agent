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
    use super::server::request;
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
}
