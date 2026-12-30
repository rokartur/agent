//! The engine of the local voices: audio.cpp, a library the user downloads with the first voice (speech/voices.rs).
//! As with the speech models (transcriber.rs) a process of its own loads it (engine.rs), so a model that crashes takes
//! that process down and not the app, and unloading a model is ending the process. Nothing listens anywhere: the two
//! talk over the process's pipes, and a process whose app is gone ends.
//!
//! The app writes a line of JSON, `Ask`. The process writes lines of JSON, `Reply`, each followed by its 16-bit mono
//! samples: that the model is loaded, then one reply for each ask. A new ask ends the work on the one before it. The
//! word timing model is asked the other way round: the samples follow the ask, and the reply has the words. How a
//! model is asked follows T3 Code's packages/audio-cpp/src/bindings.ts and apps/server/src/speech/localSynthesisWorker.ts
//! at 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT).

use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::engine::{Ask, FLAG, Reply, Span, framed};
use super::pcm;

/// The largest model is almost 3 GB: a slow disk gets two minutes.
const LOAD_LIMIT: Duration = Duration::from_secs(120);
const ANSWER_LIMIT: Duration = Duration::from_secs(5 * 60);

/// The library, and what it needs beside a model.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Engine {
    pub(super) library: PathBuf,
    pub(super) backend: &'static str,
    /// eSpeak's data, and where it is unpacked.
    pub(super) espeak: Option<(PathBuf, PathBuf)>,
}

/// The program that runs the engine, beside `app` on macOS (engine.rs says why).
pub(super) fn program(app: &Path) -> PathBuf {
    if cfg!(target_os = "macos") { app.with_file_name("ade-voice") } else { app.to_path_buf() }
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
    pub(super) fn start(program: &Path, engine: &Engine, model: &Path) -> Result<Speaker, String> {
        let mut command = super::quiet(Command::new(program));
        command.arg(FLAG).arg(&engine.library).arg(engine.backend).arg(model);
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
