//! At most one idle model: a whisper-server, or this app's own engine (transcriber.rs). A recording takes the process out of the
//! cache, so expiry or an Unload click never interrupts an active inference.
use super::super::transcriber::Transcriber;
use super::{DictationEvent, Duration, Events, Failure, PathBuf, Server, pcm, spoken_text};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Idle {
    generation: u64,
    timer: Option<std::sync::mpsc::Sender<()>>,
    server: Option<(Key, Engine, bool)>,
}

/// The program that runs a model.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::speech) enum Program {
    WhisperServer(PathBuf),
    /// This app, as a process of its own.
    Own(PathBuf),
}

/// That program with a model.
enum Engine {
    Server(Server),
    Own(Transcriber),
}
#[derive(Clone, Default)]
pub(in crate::speech) struct Cache(Arc<Mutex<Idle>>);

impl Cache {
    pub(in crate::speech) fn unload(&self) {
        let mut idle = self.0.lock().unwrap();
        idle.generation = idle.generation.wrapping_add(1);
        idle.timer.take();
        let old = idle.server.take();
        drop(idle);
        drop(old);
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    vad: Option<PathBuf>,
    program: Program,
    model: PathBuf,
    modified: Option<std::time::SystemTime>,
    translate: bool,
    acceleration: String,
}

pub(in crate::speech) struct Profile {
    pub(in crate::speech) vad: Option<PathBuf>,
    cache: Cache,
    keep: Option<Duration>,
    acceleration: String,
    streaming: bool,
}

impl Profile {
    pub(in crate::speech) fn new(cache: Cache, acceleration: &str, timeout: &str, streaming: bool) -> Result<Self, Failure> {
        if !matches!(acceleration, "auto" | "cpu" | "gpu:default") {
            return Err(Failure::new("unavailable", "Unknown speech accelerator."));
        }
        let keep = match timeout {
            "immediately" => Some(Duration::ZERO),
            "min_2" => Some(Duration::from_secs(120)),
            "min_5" => Some(Duration::from_secs(300)),
            "min_10" => Some(Duration::from_secs(600)),
            "min_15" => Some(Duration::from_secs(900)),
            "hour_1" => Some(Duration::from_secs(3600)),
            "never" => None,
            _ => return Err(Failure::new("unavailable", "Unknown model unload timeout.")),
        };
        Ok(Self { vad: None, cache, keep, acceleration: acceleration.to_owned(), streaming })
    }
}

pub(super) struct Job {
    key: Key,
    socket: PathBuf,
    server: Option<Engine>,
    cpu: bool,
    generation: u64,
    profile: Profile,
}

impl Job {
    pub(super) fn acquire(program: Program, model: PathBuf, socket: PathBuf, translate: bool, profile: Profile) -> Result<Job, Failure> {
        let key = Key { vad: profile.vad.clone(), program, modified: std::fs::metadata(&model).and_then(|m| m.modified()).ok(), model, translate, acceleration: profile.acceleration.clone() };
        let mut idle = profile.cache.0.lock().unwrap();
        idle.generation = idle.generation.wrapping_add(1);
        idle.timer.take();
        let generation = idle.generation;
        let cached = idle.server.take();
        drop(idle);
        let preload = profile.keep != Some(Duration::ZERO);
        let (server, cpu) = match cached {
            Some((old, server, cpu)) if old == key && preload => (Some(server), cpu),
            _ => (None, key.acceleration == "cpu"),
        };
        let mut job = Self { key, socket, server, cpu, generation, profile };
        if preload {
            job.load()?;
        }
        Ok(job)
    }

    fn load(&mut self) -> Result<&mut Engine, Failure> {
        if self.server.is_none() {
            let (model, vad) = (&self.key.model, self.key.vad.as_deref());
            self.server = Some(match &self.key.program {
                Program::WhisperServer(binary) => Engine::Server(Server::start(binary, model, self.socket.clone(), self.key.translate, self.cpu, vad)?),
                Program::Own(app) => Engine::Own(Transcriber::start(app, model, self.cpu, vad)?),
            });
        }
        Ok(self.server.as_mut().unwrap())
    }

    pub(super) fn transcribe(&mut self, wav: &[u8], language: &str, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, String> {
        loop {
            let translate = self.key.translate;
            let result = match self.load().map_err(|error| error.message)? {
                Engine::Server(server) => server.transcribe(wav, language, cancelled),
                Engine::Own(own) => own.transcribe(wav, language, translate, cancelled),
            };
            if result.is_ok() || self.cpu {
                return result;
            }
            if cancelled() {
                return Ok(None);
            }
            // Retry a failed accelerator once and remember the working backend for this model.
            self.server.take();
            self.cpu = true;
        }
    }

    pub(super) fn save(self) {
        let Some(server) = self.server else { return };
        if self.profile.keep == Some(Duration::ZERO) {
            return;
        }
        let cache = &self.profile.cache.0;
        let generation = self.generation;
        let mut idle = cache.lock().unwrap();
        if idle.generation != generation {
            return;
        }
        idle.server = Some((self.key, server, self.cpu));
        if let Some(duration) = self.profile.keep {
            let (tx, rx) = std::sync::mpsc::channel();
            idle.timer = Some(tx);
            let weak = Arc::downgrade(cache);
            std::thread::spawn(move || {
                if rx.recv_timeout(duration) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    expire(weak, generation)
                }
            });
        }
    }

    // Preview while the recorder keeps servicing levels, stop and cancel. The
    // final result always uses the complete, closed WAV, never the partial text.
    pub(super) fn preview(mut self, file: PathBuf, language: String, events: Events) -> Preview {
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        let handle = std::thread::spawn(move || {
            let mut size = 0;
            let mut stopped = || ended.load(Ordering::Acquire);
            while self.profile.streaming && !stopped() {
                std::thread::park_timeout(Duration::from_millis(1800));
                if stopped() {
                    break;
                }
                let Ok(mut wav) = std::fs::read(&file) else { continue };
                let Some(layout) = pcm::layout(&wav) else { continue };
                if wav.len() <= size || pcm::seconds(&wav) < 0.3 {
                    continue;
                }
                size = wav.len();
                wav[4..8].copy_from_slice(&((size - 8) as u32).to_le_bytes());
                wav[layout.data - 4..layout.data].copy_from_slice(&((size - layout.data) as u32).to_le_bytes());
                if let Ok(Some(words)) = self.transcribe(&wav, &language, &mut stopped)
                    && !stopped()
                    && let Ok(text) = spoken_text(&words)
                {
                    events.send(DictationEvent::Partial { text });
                }
            }
            self
        });
        Preview { stop, handle }
    }
}

fn expire(cache: Weak<Mutex<Idle>>, generation: u64) {
    if let Some(cache) = cache.upgrade() {
        let mut idle = cache.lock().unwrap();
        if idle.generation == generation {
            let old = idle.server.take();
            drop(idle);
            drop(old);
        }
    }
}

pub(super) struct Preview {
    stop: Arc<AtomicBool>,
    handle: std::thread::JoinHandle<Job>,
}
impl Preview {
    pub(super) fn finish(self) -> Option<Job> {
        self.stop.store(true, Ordering::Release);
        self.handle.thread().unpark();
        self.handle.join().ok()
    }
}
