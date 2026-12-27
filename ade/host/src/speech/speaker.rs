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

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;

    #[cfg(unix)]
    mod with_a_fake_engine {
        use std::os::unix::fs::PermissionsExt as _;

        use super::*;

        fn engine(dir: &Path, body: &str) -> Speaker {
            let path = dir.join("engine");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            let engine = Engine { library: "/lib/one".into(), backend: "metal", espeak: Some(("/data.bin".into(), "/cache".into())) };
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
            assert_eq!(kept("args"), "--speaker /lib/one metal /models/one.gguf /data.bin /cache\n");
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
