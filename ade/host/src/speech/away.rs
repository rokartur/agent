//! Transcription somewhere else than on this device: at a cloud provider or on a linked environment, chosen by the
//! user in "Transcribe with". This device records; the finished recording goes to the one place chosen. When that
//! place cannot take it, the recording ends with an error that names it: nothing is sent to another place and no
//! engine of this device steps in, since where a voice goes is the user's choice, not a detail.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use super::cloud::{Client, Hearing, Models, Provider, Why};
use super::{Failure, keys};

/// The code of every failure of a linked environment; its message names it.
pub(super) const FAILED: &str = "environment-failed";
/// The engine id of a linked environment is this and its link's id.
pub(super) const ENVIRONMENT: &str = "environment:";
/// How often a wait for another computer looks whether the user dropped the recording.
const LOOK: Duration = Duration::from_millis(50);
/// How often a computer at work on a recording is asked whether it is still there: one that went to sleep never answers,
/// and one with a large model may take many minutes.
pub(super) const STILL_THERE: Duration = Duration::from_secs(20);

/// A place that turns a recording into words.
pub(super) trait Away: Send + Sync {
    fn engine(&self) -> String;
    /// Whether it can take a recording now; asked while the user speaks, so a wasted recording ends early.
    fn ready(&self) -> Result<(), Failure>;
    /// The words of `wav`; None when `cancelled` said so.
    fn transcribe(&self, wav: &Path, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, Failure>;
}

/// A cloud provider, with the user's key for it.
pub(super) struct Cloud {
    pub(super) provider: Provider,
    pub(super) client: Client,
    pub(super) hearing: Hearing,
    pub(super) models: Arc<Models>,
    /// Where the key is now.
    pub(super) place: Box<dyn Fn() -> Option<keys::Place> + Send + Sync>,
    /// The key and where it was, read once per recording: a locked keychain asks the user once.
    pub(super) key: Mutex<Option<(String, keys::Place)>>,
}

impl Cloud {
    fn key(&self) -> Result<(String, keys::Place), Failure> {
        let mut key = self.key.lock().unwrap();
        if let Some(read) = &*key {
            return Ok(read.clone());
        }
        let at = (self.place)().ok_or_else(|| self.provider.failure(Why::MissingKey))?;
        let read = keys::read(self.provider, Some(&at.reference)).map_err(|why| self.provider.failure(why))?;
        Ok(key.insert((read, at)).clone())
    }
}

impl Away for Cloud {
    fn engine(&self) -> String {
        self.provider.id().into()
    }

    fn ready(&self) -> Result<(), Failure> {
        self.key()?;
        // Only a model that keeps nothing hears the user: one off the list is not asked, whatever it would do.
        if self.provider == Provider::Openrouter && !self.models.read(&self.client)?.iter().any(|model| model.id == self.hearing.model) {
            return Err(self.provider.failure(Why::ModelUnavailable));
        }
        Ok(())
    }

    fn transcribe(&self, wav: &Path, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, Failure> {
        self.ready()?;
        let (key, at) = self.key()?;
        // Removed or replaced while the user spoke: the recording is not sent with a key they took back.
        if (self.place)().as_ref() != Some(&at) {
            return Err(self.provider.failure(Why::KeyChanged));
        }
        if cancelled() {
            return Ok(None);
        }
        self.client.transcribe(self.provider, &key, wav, &self.hearing, cancelled)
    }
}

/// Asks a linked environment: the route's name and its parameters, for its result or a sentence that names it.
pub(super) type Ask = Arc<dyn Fn(&str, Value) -> Result<Value, String> + Send + Sync>;

/// A linked environment, which transcribes with the local model it has.
pub(super) struct Environment {
    /// The link's id.
    pub(super) id: String,
    pub(super) label: String,
    pub(super) hearing: Hearing,
    pub(super) translate: bool,
    pub(super) ask: Ask,
    /// `STILL_THERE`, or less in a test.
    pub(super) pace: Duration,
}

impl Environment {
    /// What it answered: its result, or why it could not, told with its name.
    fn answered(&self, answer: Result<Value, String>) -> Result<Value, Failure> {
        let answer = answer.map_err(|problem| {
            // An Agent from before this route knows no such address.
            if problem.contains("There is nothing at this address.") {
                return Failure::new(FAILED, format!("{} runs a version of Agent that cannot transcribe for other computers. Update Agent there.", self.label));
            }
            Failure::new(FAILED, if problem.contains(&self.label) { problem } else { format!("{}: {problem}", self.label) })
        })?;
        match (answer["code"].as_str(), answer["message"].as_str()) {
            (Some("no-speech"), _) => Err(Failure::new("no-speech", "Heard nothing.")),
            (Some(_), said) => Err(Failure::new(FAILED, format!("{} could not transcribe: {}", self.label, crate::linked_hosts::said(said.unwrap_or("It did not say why."))))),
            _ => Ok(answer),
        }
    }
}

impl Away for Environment {
    fn engine(&self) -> String {
        format!("{ENVIRONMENT}{}", self.id)
    }

    fn ready(&self) -> Result<(), Failure> {
        self.answered((self.ask)("voice", json!({}))).map(drop)
    }

    fn transcribe(&self, wav: &Path, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, Failure> {
        let audio = std::fs::read(wav).map_err(|_| Failure::new("microphone-failed", "Cannot read the recording."))?;
        let asked = json!({
            "audio": base64::engine::general_purpose::STANDARD.encode(audio),
            "language": self.hearing.language,
            "translate": self.translate,
            "silence_filtering": self.hearing.silence_filtering,
        });
        // Its answer may take minutes: a dropped recording does not wait for it.
        let (answer, waited) = mpsc::channel();
        let ask = self.ask.clone();
        std::thread::spawn(move || answer.send(ask("transcribe", asked)));
        let (ask, pace) = (self.ask.clone(), self.pace);
        let (_waiting, left) = mpsc::channel::<()>();
        let (lost, gone) = mpsc::channel();
        std::thread::spawn(move || {
            let mut silent = false;
            while left.recv_timeout(pace) == Err(mpsc::RecvTimeoutError::Timeout) {
                match ask("voice", json!({})) {
                    Ok(_) => silent = false,
                    // Once may be a computer busy with the recording.
                    Err(_) if !silent => silent = true,
                    Err(problem) => return drop(lost.send(problem)),
                }
            }
        });
        loop {
            match waited.recv_timeout(LOOK) {
                Ok(answer) => {
                    let answer = self.answered(answer)?;
                    return answer["text"].as_str().map(|text| Some(text.to_string())).ok_or_else(|| Failure::new(FAILED, format!("{} answered without any text.", self.label)));
                }
                Err(mpsc::RecvTimeoutError::Timeout) if cancelled() => return Ok(None),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(problem) = gone.try_recv() {
                        return self.answered(Err(problem)).map(|_| None);
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Failure::new(FAILED, format!("{} did not answer.", self.label))),
            }
        }
    }
}

/// A linked environment this device may choose, and why it cannot be used now.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Linked {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) reason: Option<String>,
}

/// The places away from this device, as the settings know them; looking at them reaches nobody.
#[derive(Clone, Debug, Default)]
pub(super) struct Places {
    pub(super) linked: Vec<Linked>,
    /// The providers with a key.
    pub(super) keyed: Vec<Provider>,
    pub(super) curl: Option<PathBuf>,
}

impl Places {
    /// Why `provider` cannot be used; None when it can.
    pub(super) fn missing(&self, provider: Provider) -> Option<String> {
        if self.curl.is_none() {
            return Some(format!("Sending a recording to {} needs curl, and this device has none.", provider.company()));
        }
        (!self.keyed.contains(&provider)).then(|| provider.failure(Why::MissingKey).message)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    fn hearing() -> Hearing {
        Hearing { language: "auto".into(), words: Vec::new(), silence_filtering: true, model: String::new() }
    }

    #[test]
    fn a_key_replaced_or_taken_back_while_the_user_speaks_is_not_used() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-away-").tempdir().unwrap();
        let now = Arc::new(Mutex::new(keys::Place::test("keychain:agent-voice-openai", 1)));
        let place = now.clone();
        let cloud = Cloud {
            provider: Provider::Openai,
            // It would leave a trace.
            client: Client::to(Path::new("/no/curl"), dir.path(), "http://127.0.0.1:1"),
            hearing: hearing(),
            models: Arc::default(),
            place: Box::new(move || place.lock().unwrap().clone()),
            // As `ready` leaves it.
            key: Mutex::new(Some(("sk-old".into(), keys::Place::test("keychain:agent-voice-openai", 1).unwrap()))),
        };
        let sent = || cloud.transcribe(Path::new("/no/recording.wav"), &mut || true);
        assert_eq!(sent(), Ok(None), "the same key: the user dropped it only now");
        for place in [keys::Place::test("keychain:agent-voice-openai", 2), keys::Place::test("op://Work/OpenAI/key", 1), None] {
            *now.lock().unwrap() = place;
            assert_eq!(sent(), Err(Provider::Openai.failure(Why::KeyChanged)));
        }
    }

    #[test]
    fn a_computer_that_goes_away_at_work_is_named_and_a_slow_one_is_waited_for() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-away-").tempdir().unwrap();
        let wav = dir.path().join("one.wav");
        std::fs::write(&wav, "sound").unwrap();
        // Silent from the look `from` on, for `looks` of them.
        let dictate = |from: u32, looks: u32, works: Duration| {
            let looked = AtomicU32::new(0);
            let ask: Ask = Arc::new(move |name, _| {
                if name == "transcribe" {
                    std::thread::sleep(works);
                    return Ok(json!({"text": "fix the parser"}));
                }
                let look = looked.fetch_add(1, Ordering::Relaxed);
                if (from..from + looks).contains(&look) { Err("Studio did not answer at http://127.0.0.1:1.".into()) } else { Ok(json!({})) }
            });
            let studio = Environment { id: "a".into(), label: "Studio".into(), hearing: hearing(), translate: false, ask, pace: Duration::from_millis(20) };
            studio.transcribe(&wav, &mut || false)
        };
        let text = Ok(Some("fix the parser".to_string()));
        assert_eq!(dictate(0, 0, Duration::from_millis(400)), text);
        assert_eq!(dictate(1, 1, Duration::from_millis(400)), text, "one look without an answer is not the end");
        assert_eq!(dictate(1, 99, Duration::from_secs(5)), Err(Failure::new(FAILED, "Studio did not answer at http://127.0.0.1:1.")));
    }
}
