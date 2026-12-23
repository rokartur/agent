//! The engine for the models whisper-server cannot run: Parakeet, Canary and Moonshine, and Whisper on Windows, where
//! that server has no socket to listen on. transcribe.cpp is linked into the app, and the app runs itself once more
//! (`--transcriber`) to use it, so a model that fails takes that process down and not the app, and unloading a model is
//! ending the process. The two talk over the process's pipes: nothing listens anywhere, and a process whose app is gone
//! reads the end of its input and ends.
//!
//! The app writes a line of JSON, `Ask`, and the WAV after it. The process writes lines of JSON, `Reply`: that the model
//! is loaded, then one for each recording. The way a recording is cut and filtered follows T3 Code's
//! apps/server/src/speech/audio.ts and native.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use transcribe_cpp::{Backend, CancelToken, Error, Feature, Model, ModelOptions, RunOptions, Session, SessionOptions, Task, TimestampKind, VadOptions, VadSession};

use super::{Failure, pcm};

/// Runs the app as the engine: `--transcriber <model> auto|cpu [<Silero VAD model>]`.
pub const FLAG: &str = "--transcriber";

/// The largest model loads in a few seconds; a slow disk gets a minute, as with whisper-server.
const LOAD_LIMIT: Duration = Duration::from_secs(60);
const ANSWER_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The longest piece of a recording a model hears at once, unless it takes any length.
const LONGEST: usize = 40 * pcm::RATE as usize;
/// A piece that is not cut any further when the model cannot finish it.
const SHORTEST: usize = 4000;
/// More than any recording: five minutes are under 10 MB.
const MOST_BYTES: u64 = 1 << 30;

#[derive(Debug, Deserialize, Serialize)]
struct Ask {
    id: u64,
    /// A code, or `auto`.
    language: String,
    translate: bool,
    /// The length of the WAV that follows the line.
    bytes: u64,
}

/// `id` is None for what the process says of itself: ready, or why it cannot be.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
struct Reply {
    id: Option<u64>,
    text: Option<String>,
    error: Option<String>,
}

/// Why this processor cannot run the engine; None when it can. On Intel and AMD it is built for AVX2.
pub(super) fn unavailable() -> Option<String> {
    #[cfg(all(target_arch = "x86_64", not(target_os = "macos")))]
    if !(std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") && std::arch::is_x86_feature_detected!("f16c") && std::arch::is_x86_feature_detected!("bmi2")) {
        return Some("This model needs a processor with AVX2.".into());
    }
    None
}

/// The process with one model, for a recording or several. Dropping it ends the process.
pub(super) struct Transcriber {
    child: Child,
    input: ChildStdin,
    replies: Receiver<Reply>,
    asked: u64,
    loaded: bool,
}

impl Transcriber {
    pub(super) fn start(app: &Path, model: &Path, cpu: bool, vad: Option<&Path>) -> Result<Transcriber, Failure> {
        let mut child = super::quiet(Command::new(app))
            .arg(FLAG)
            .arg(model)
            .arg(if cpu { "cpu" } else { "auto" })
            .args(vad)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| Failure::new("start-failed", format!("Cannot start the speech model: {error}")))?;
        let (input, output) = (child.stdin.take().expect("stdin is piped"), child.stdout.take().expect("stdout is piped"));
        let (send, replies) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for reply in BufReader::new(output).lines().map_while(Result::ok).filter_map(|line| serde_json::from_str(&line).ok()) {
                if send.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Transcriber { child, input, replies, asked: 0, loaded: false })
    }

    /// The text of `wav`; None when `cancelled` said so. A recording asked for before and left is dropped there.
    pub(super) fn transcribe(&mut self, wav: &[u8], language: &str, translate: bool, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, String> {
        self.asked += 1;
        let ask = Ask { id: self.asked, language: language.into(), translate, bytes: wav.len() as u64 };
        if write_ask(&mut self.input, &ask, wav).is_err() {
            // It ended: what it said on the way is why.
            return Err(self.ended());
        }
        let started = Instant::now();
        loop {
            match self.replies.recv_timeout(Duration::from_millis(100)) {
                Ok(Reply { id: None, error: None, .. }) => self.loaded = true,
                Ok(Reply { id: None, error: Some(error), .. }) => return Err(error),
                Ok(reply) if reply.id == Some(self.asked) => return reply.error.map_or(Ok(reply.text), Err),
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.ended()),
                Err(RecvTimeoutError::Timeout) => {
                    if cancelled() {
                        return Ok(None);
                    }
                    if !self.loaded && started.elapsed() > LOAD_LIMIT {
                        return Err("The speech model did not load within 60 s.".into());
                    }
                    if started.elapsed() > ANSWER_LIMIT {
                        return Err("The speech model did not answer within 10 minutes.".into());
                    }
                }
            }
        }
    }

    fn ended(&mut self) -> String {
        if let Some(error) = self.replies.try_iter().find_map(|reply| reply.error.filter(|_| reply.id.is_none())) {
            return error;
        }
        let _ = self.child.kill();
        self.child.wait().map_or_else(|error| format!("The speech model stopped: {error}"), |status| format!("The speech model stopped with {status}."))
    }
}

impl Drop for Transcriber {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_ask(output: &mut impl Write, ask: &Ask, wav: &[u8]) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(ask)?;
    line.push(b'\n');
    output.write_all(&line)?;
    output.write_all(wav)?;
    output.flush()
}

/// The next recording; None at the end of the input and for anything else than a recording.
fn read_ask(input: &mut impl BufRead) -> Option<(Ask, Vec<u8>)> {
    let mut line = String::new();
    input.read_line(&mut line).ok()?;
    let ask: Ask = serde_json::from_str(&line).ok().filter(|ask: &Ask| ask.bytes <= MOST_BYTES)?;
    let mut wav = Vec::new();
    input.take(ask.bytes).read_to_end(&mut wav).ok()?;
    (wav.len() as u64 == ask.bytes).then_some((ask, wav))
}

fn say(reply: &Reply) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(reply).unwrap_or_default();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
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

/// The app as the engine: loads the model, then answers what it is asked until its input ends.
pub fn run() {
    transcribe_cpp::disable_logging();
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    // Read from the start, so a recording asked for while the model loads waits here and not in the pipe. A new one is
    // the final one after a preview, or one after a cancel: nobody waits for the one before it.
    let (send, asks) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut before: Option<CancelToken> = None;
        while let Some((ask, wav)) = read_ask(&mut input) {
            if let Some(before) = before.take() {
                before.cancel();
            }
            let token = CancelToken::new();
            before = Some(token.clone());
            if send.send((ask, wav, token)).is_err() {
                break;
            }
        }
        end();
    });
    let cpu = args.get(1).is_some_and(|backend| backend == "cpu");
    let mut ears = match args.first().ok_or_else(|| "No model was named.".to_string()).and_then(|model| Ears::open(Path::new(model), cpu, args.get(2).map(Path::new))) {
        Ok(ears) => ears,
        Err(error) => {
            say(&Reply { error: Some(error), ..Reply::default() });
            end();
        }
    };
    say(&Reply::default());
    for (ask, wav, token) in asks {
        let heard = ears.hear(&wav, &ask.language, ask.translate, &token);
        let (text, error) = heard.map_or_else(|error| (None, Some(error)), |text| (Some(text), None));
        say(&Reply { id: Some(ask.id), text, error });
    }
    end();
}

/// A loaded model.
struct Ears {
    session: Session,
    vad: Option<VadSession>,
    languages: Vec<String>,
    /// The longest piece it is given, in samples.
    longest: usize,
}

impl Ears {
    fn open(path: &Path, cpu: bool, vad: Option<&Path>) -> Result<Ears, String> {
        let failed = |error: Error| format!("Cannot load the speech model: {error}");
        let backend = if cpu { Backend::Cpu } else { Backend::Auto };
        let model = Model::load_with(path, &ModelOptions { backend, ..ModelOptions::default() }).map_err(failed)?;
        let able = model.capabilities().map_err(failed)?;
        // The engine's own choice is a thread for each core, which spin while they wait for each other: on a computer
        // busy with agents that is several times slower.
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        let threads = (cores / 2).max(2).min(cores);
        let session = model.session_with(&SessionOptions { n_threads: threads as i32, ..SessionOptions::default() }).map_err(failed)?;
        // A filter that cannot be loaded leaves the recording whole.
        let vad = vad.and_then(|path| Model::load_with(path, &ModelOptions { backend: Backend::Cpu, ..ModelOptions::default() }).ok()).and_then(|model| model.vad_session().ok());
        let longest = match able.max_audio_ms {
            _ if model.supports(Feature::LongForm) => usize::MAX,
            // Half of what it takes: what it writes has a limit too.
            most if most > 0 => LONGEST.min(most as usize * pcm::RATE as usize / 2000),
            _ => LONGEST,
        };
        Ok(Ears { session, vad, languages: able.languages, longest })
    }

    fn hear(&mut self, wav: &[u8], language: &str, translate: bool, token: &CancelToken) -> Result<String, String> {
        let samples = pcm::samples(wav).ok_or("The recording is not 16 kHz mono.")?;
        let voiced = match &mut self.vad {
            // T3 Code keeps 450 ms on both sides of what it takes for a voice.
            Some(vad) => match vad.run(&samples, &VadOptions { threshold: 0.3, min_speech_ms: 60, speech_pad_ms: 450, ..VadOptions::default() }) {
                Ok(found) => found.segments.iter().flat_map(|segment| samples.get(segment.start_sample as usize..segment.end_sample as usize).unwrap_or_default()).copied().collect(),
                Err(_) => samples,
            },
            None => samples,
        };
        let options = RunOptions {
            timestamps: TimestampKind::None,
            language: spelled(&self.languages, language),
            task: if translate { Task::Translate } else { Task::Transcribe },
            target_language: translate.then(|| "en".into()),
            ..RunOptions::default()
        };
        self.session.set_cancel_token(token);
        let mut texts = Vec::new();
        for piece in pieces(&voiced, self.longest) {
            write(&mut |piece| self.session.run(piece, &options).map(|heard| heard.text), piece, &mut texts).map_err(|error| error.to_string())?;
        }
        Ok(texts.join(" "))
    }
}

/// `language` as the model spells it, which its file must match to the letter; None lets the model tell.
fn spelled(languages: &[String], language: &str) -> Option<String> {
    if language == "auto" {
        return None;
    }
    let plain = |code: &str| code.to_lowercase().replace('_', "-");
    let first = |code: &str| plain(code).split('-').next().unwrap_or_default().to_string();
    let found = languages.iter().find(|listed| plain(listed) == plain(language)).or_else(|| languages.iter().find(|listed| first(listed) == first(language)));
    Some(found.cloned().unwrap_or_else(|| language.into()))
}

/// `samples` in pieces of at most `longest`, each cut where it is quietest between half of that and the whole.
fn pieces(samples: &[f32], longest: usize) -> Vec<&[f32]> {
    /// A tenth of a second: the pause between two words.
    const PAUSE: usize = pcm::RATE as usize / 10;
    let (mut rest, mut pieces) = (samples, Vec::new());
    while rest.len() > longest {
        let latest = longest.min(rest.len() - longest / 8);
        let loud = |from: usize| rest[from..(from + PAUSE).min(rest.len())].iter().map(|sample| sample * sample).sum::<f32>();
        let quiet = (longest / 2..latest.saturating_sub(PAUSE)).step_by((PAUSE / 2).max(1)).min_by(|one, other| loud(*one).total_cmp(&loud(*other)));
        let (piece, after) = rest.split_at(quiet.map_or(latest, |from| from + PAUSE / 2));
        pieces.push(piece);
        rest = after;
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

/// Puts what `run` hears in `piece` at the end of `texts`. A piece it cannot finish is heard as two halves; the
/// shortest gives what was written of it.
fn write(run: &mut dyn FnMut(&[f32]) -> Result<String, Error>, piece: &[f32], texts: &mut Vec<String>) -> Result<(), Error> {
    let text = match run(piece) {
        Err(Error::OutputTruncated { .. } | Error::OutputRepetition { .. } | Error::InputTooLong(_)) if piece.len() > SHORTEST => {
            let (first, second) = piece.split_at(piece.len() / 2);
            write(run, first, texts)?;
            return write(run, second, texts);
        }
        Err(Error::OutputTruncated { partial, .. } | Error::OutputRepetition { partial, .. }) => partial.map(|partial| partial.text).unwrap_or_default(),
        heard => heard?,
    };
    if !text.trim().is_empty() {
        texts.push(text.trim().to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_goes_over_the_pipe_whole_and_anything_else_ends_it() {
        let mut sent = Vec::new();
        for (id, wav) in [(1, &b"RIFF\n{}\n"[..]), (2, b"")] {
            write_ask(&mut sent, &Ask { id, language: "pl".into(), translate: id == 2, bytes: wav.len() as u64 }, wav).unwrap();
        }
        let mut input = &sent[..];
        let (first, wav) = read_ask(&mut input).unwrap();
        assert_eq!((first.id, first.language.as_str(), first.translate, wav.as_slice()), (1, "pl", false, &b"RIFF\n{}\n"[..]));
        let (second, wav) = read_ask(&mut input).unwrap();
        assert_eq!((second.id, second.translate, wav.len()), (2, true, 0));
        assert!(read_ask(&mut input).is_none(), "the end of the input");
        for broken in [&b"hello\n"[..], b"{\"id\":1,\"language\":\"en\",\"translate\":false,\"bytes\":9}\nRIFF", b"{\"id\":1,\"language\":\"en\",\"translate\":false,\"bytes\":99999999999}\n"] {
            assert!(read_ask(&mut &broken[..]).is_none());
        }
    }

    #[test]
    fn a_language_is_spelled_as_the_model_spells_it() {
        let listed = ["en", "de-DE", "pt_BR"].map(String::from);
        let spelled = |language: &str| spelled(&listed, language);
        assert_eq!((spelled("auto"), spelled("en")), (None, Some("en".into())));
        assert_eq!((spelled("de"), spelled("pt-br"), spelled("pt")), (Some("de-DE".into()), Some("pt_BR".into()), Some("pt_BR".into())));
        // One the model does not list is the engine's to refuse.
        assert_eq!(spelled("pl"), Some("pl".into()));
    }

    #[test]
    fn a_long_recording_is_cut_in_its_pauses_and_nothing_is_lost() {
        let second = pcm::RATE as usize;
        // Ten seconds of a tone with half a second of silence from the eighth.
        let mut sound: Vec<f32> = (0..10 * second).map(|at| (at as f32 * 0.3).sin()).collect();
        sound[8 * second..8 * second + second / 2].fill(0.0);
        let cut = pieces(&sound, 9 * second);
        assert_eq!(cut.len(), 2);
        assert!((8 * second..8 * second + second / 2).contains(&cut[0].len()), "cut at {}", cut[0].len());
        assert_eq!(cut.concat(), sound);
        for (length, longest) in [(0, 5), (5, 5), (6, 5), (100 * second, 7 * second), (10 * second + 1, 10 * second)] {
            let sound = vec![0.5; length];
            let cut = pieces(&sound, longest);
            assert_eq!(cut.concat().len(), length);
            assert!(cut.iter().all(|piece| !piece.is_empty() && piece.len() <= longest));
        }
        assert_eq!(pieces(&sound, usize::MAX).len(), 1);
    }

    #[test]
    fn a_piece_the_model_cannot_finish_is_heard_in_halves() {
        let truncated = |text: &str| Error::OutputTruncated { message: "cap".into(), partial: Some(Box::new(partial(text))) };
        let mut heard = Vec::new();
        let mut run = |piece: &[f32]| {
            heard.push(piece.len());
            if piece.len() > 10_000 { Err(truncated("lost")) } else { Ok(format!(" {} ", piece.len())) }
        };
        let mut texts = Vec::new();
        write(&mut run, &[0.0; 16_000], &mut texts).unwrap();
        assert_eq!((heard, texts), (vec![16_000, 8000, 8000], vec!["8000".to_string(), "8000".to_string()]));
        // The shortest piece gives what there is of it, and silence gives nothing.
        let mut texts = Vec::new();
        write(&mut |_| Err(truncated("half a")), &[0.0; SHORTEST], &mut texts).unwrap();
        write(&mut |_| Ok(" ".into()), &[0.0; SHORTEST], &mut texts).unwrap();
        assert_eq!(texts, ["half a"]);
        // Any other failure is one.
        assert!(write(&mut |_| Err(Error::Unsupported("language".into())), &[0.0; 16_000], &mut texts).is_err());
    }

    fn partial(text: &str) -> transcribe_cpp::Transcript {
        transcribe_cpp::Transcript { text: text.into(), ..Default::default() }
    }

    #[test]
    fn a_file_that_is_no_model_is_an_error_and_not_a_crash() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-transcriber-").tempdir().unwrap();
        let path = dir.path().join("moonshine-tiny-Q8_0.gguf");
        std::fs::write(&path, "GGUF, but no more of it").unwrap();
        let failed = Ears::open(&path, true, None).err().unwrap();
        assert!(failed.starts_with("Cannot load the speech model: "), "{failed}");
        assert!(Ears::open(&dir.path().join("missing.gguf"), true, None).is_err());
    }

    /// Opt-in: a built app, models of the list and whisper.cpp's samples/jfk.wav, all given by the environment. tauri.yml
    /// runs it on Windows, where no other test hears speech with a real model.
    #[test]
    #[ignore = "needs ADE_TEST_APP, ADE_TEST_SPEECH_MODELS and ADE_TEST_SPEECH_WAV; run with --ignored"]
    fn a_built_app_transcribes_speech_with_real_models() {
        let var = |name: &str| std::env::var_os(name).unwrap_or_else(|| panic!("{name} is set"));
        let wav = std::fs::read(var("ADE_TEST_SPEECH_WAV")).unwrap();
        for model in std::env::split_paths(&var("ADE_TEST_SPEECH_MODELS")) {
            let mut own = Transcriber::start(Path::new(&var("ADE_TEST_APP")), &model, true, None).unwrap();
            // The second one is asked of a model that is loaded already.
            for _ in 0..2 {
                let text = own.transcribe(&wav, "en", false, &mut || false).unwrap().unwrap().to_lowercase();
                assert!(text.contains("what your country can do for you"), "{}: {text}", model.display());
            }
        }
    }

    #[cfg(unix)]
    mod with_a_fake_engine {
        use std::os::unix::fs::PermissionsExt as _;

        use super::*;

        fn engine(dir: &Path, body: &str) -> Transcriber {
            let path = dir.join("engine");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            Transcriber::start(&path, Path::new("/models/one.gguf"), true, Some(Path::new("/models/vad.bin"))).unwrap()
        }

        #[test]
        fn the_answer_to_the_last_recording_is_the_one_taken() {
            let dir = tempfile::tempdir().unwrap();
            // It answers the first recording only once the second is here, as a preview left behind does.
            let mut own = engine(
                dir.path(),
                r#"echo "$@" > "$(dirname "$0")/args"
echo '{}'
read one; read two
echo '{"id":1,"text":"left behind"}'; echo '{"id":2,"text":"fix the parser"}'; exec sleep 30"#,
            );
            assert_eq!(own.transcribe(b"\n", "en", false, &mut || true), Ok(None));
            assert_eq!(own.transcribe(b"\n", "en", false, &mut || false), Ok(Some("fix the parser".into())));
            assert_eq!(std::fs::read_to_string(dir.path().join("args")).unwrap(), "--transcriber /models/one.gguf cpu /models/vad.bin\n");
        }

        #[test]
        fn a_model_that_does_not_load_or_ends_says_so() {
            let dir = tempfile::tempdir().unwrap();
            let mut own = engine(dir.path(), r#"echo '{"error":"Cannot load the speech model: no"}'; exec sleep 30"#);
            assert_eq!(own.transcribe(b"", "en", false, &mut || false), Err("Cannot load the speech model: no".into()));
            let mut own = engine(dir.path(), "echo '{}'; exit 3");
            assert!(own.transcribe(b"", "en", false, &mut || false).unwrap_err().starts_with("The speech model stopped with "));
            let mut own = engine(dir.path(), r#"echo '{}'; read ask; echo '{"id":1,"error":"unsupported language"}'; exec sleep 30"#);
            assert_eq!(own.transcribe(b"", "xx", false, &mut || false), Err("unsupported language".into()));
        }
    }
}
