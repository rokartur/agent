//! The cloud speech providers and the one client that talks to them. A request is made by `curl`, with the key in the
//! configuration it reads from standard input: never in an argument, a file or a log. An answer that is not text
//! becomes one of a few sentences of this file, so nothing a provider writes about an account reaches the page.
//!
//! The requests follow T3 Code's apps/server/src/speech/CloudSpeech.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc
//! (Copyright 2026 T3 Tools Inc., MIT). Speech recognition is here; reading aloud (speech/reading.rs) sends through
//! `Client::send` too.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Failure;

/// The code of every failure of a provider; its message names it.
pub(super) const FAILED: &str = "cloud-failed";
/// The OpenRouter model a device starts with.
pub(super) const DEFAULT_MODEL: &str = "openai/whisper-large-v3-turbo";
const TRANSCRIBING: Duration = Duration::from_secs(120);
const LISTING: Duration = Duration::from_secs(10);
/// How long the list of OpenRouter's models is trusted.
const LISTED: Duration = Duration::from_secs(10 * 60);
/// More than the sound of any text the app sends at once: a minute of it is under 6 MB.
const MAX_ANSWER: usize = 32 * 1024 * 1024;
const MAX_TERMS: usize = 100;
/// A body up to this long goes in curl's configuration; a longer one, a recording, through a private file.
const INLINE: usize = 8 * 1024;
/// The languages T3 Code names to a provider; any other is left for the provider to hear.
const LANGUAGES: &str = "ar bg ca cs da de el en es fa fi fr hi hr hu id it ja ko mk ms nl pl pt ro ru sk sv th tr uk ur vi zh";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Openai,
    Xai,
    Openrouter,
    Elevenlabs,
}

impl Provider {
    pub(super) const ALL: [Provider; 4] = [Provider::Openai, Provider::Xai, Provider::Openrouter, Provider::Elevenlabs];

    /// Its engine id and its key in the settings.
    pub(super) fn id(self) -> &'static str {
        match self {
            Provider::Openai => "openai",
            Provider::Xai => "xai",
            Provider::Openrouter => "openrouter",
            Provider::Elevenlabs => "elevenlabs",
        }
    }

    pub(super) fn named(id: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// What the choice is called.
    pub(super) fn label(self) -> &'static str {
        if self == Provider::Xai { "Grok" } else { self.company() }
    }

    /// Who gets the recording and gives the key.
    pub(super) fn company(self) -> &'static str {
        match self {
            Provider::Openai => "OpenAI",
            Provider::Xai => "xAI",
            Provider::Openrouter => "OpenRouter",
            Provider::Elevenlabs => "ElevenLabs",
        }
    }

    fn origin(self) -> &'static str {
        match self {
            Provider::Openai => "https://api.openai.com",
            Provider::Xai => "https://api.x.ai",
            Provider::Openrouter => "https://openrouter.ai",
            Provider::Elevenlabs => "https://api.elevenlabs.io",
        }
    }

    pub(super) fn failure(self, why: Why) -> Failure {
        let name = self.company();
        Failure::new(
            FAILED,
            match why {
                Why::MissingKey => format!("Add your {name} API key in Settings → Voice."),
                Why::KeyChanged => format!("The {name} key changed before your recording was sent. Try again."),
                Why::UnreadableKey => {
                    format!("Couldn’t read the {name} API key. Unlock the keychain or 1Password, or update the key in Settings → Voice. No audio was sent to {name}.")
                }
                Why::RejectedKey => format!("{name} rejected this API key. Check its permissions and billing in Settings → Voice."),
                Why::RateLimit => format!("{name} reached a usage limit. Check the account's quota or try again later."),
                Why::ModelUnavailable => format!("The chosen model isn’t available on {name}. Choose another model in Settings → Voice."),
                Why::Unreachable => format!("Couldn’t reach {name}. Check your connection and try again."),
                Why::Unavailable => format!("{name} couldn’t transcribe this recording. Try again later."),
                Why::NoCurl => "Voice input could not run curl.".into(),
            },
        )
    }

    /// `failure`, for a text that was to be read aloud.
    pub(super) fn unread(self, why: Why) -> String {
        let name = self.company();
        match why {
            Why::UnreadableKey => format!("Couldn’t read the {name} API key. Unlock the keychain or 1Password, or update the key in Settings → Voice. No text was sent to {name}."),
            Why::ModelUnavailable => format!("The chosen model or voice isn’t available on {name}. Choose another in Settings → Voice."),
            Why::Unavailable => format!("{name} couldn’t read this text. Try again later."),
            Why::NoCurl => "Reading aloud could not run curl.".into(),
            why => self.failure(why).message,
        }
    }

    /// What a refused request means, by its status alone: the text of a refusal may carry details of the account.
    pub(super) fn refused(self, status: u16) -> Why {
        match status {
            429 => Why::RateLimit,
            401..=403 => Why::RejectedKey,
            404 if self == Provider::Openrouter => Why::ModelUnavailable,
            _ => Why::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    MissingKey,
    KeyChanged,
    UnreadableKey,
    RejectedKey,
    RateLimit,
    ModelUnavailable,
    Unreachable,
    Unavailable,
    NoCurl,
}

/// One line of printable ASCII that is no address and no reference: what each of these providers gives.
pub(super) fn is_key(text: &str) -> bool {
    let scheme = text.split_once("://").is_some_and(|(scheme, _)| scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    !text.is_empty() && text.len() <= 4096 && text.bytes().all(|byte| byte.is_ascii_graphic()) && !scheme && !text.starts_with("keychain:")
}

/// An exact `author/model`. A shortcut such as `:nitro` or `openrouter/auto` is no model: it does not say who hears.
pub(super) fn is_model(id: &str) -> bool {
    let part = |text: &str, more: &str| text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    (3..=160).contains(&id.len()) && id.split_once('/').is_some_and(|(author, model)| !author.eq_ignore_ascii_case("openrouter") && part(author, ".-") && part(model, "._-"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct CloudModel {
    pub id: String,
    pub name: String,
}

/// What a recording is transcribed with, whoever does it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Hearing {
    /// A language code, or `auto`.
    pub(super) language: String,
    /// The user's own words, spelled as they should come back.
    pub(super) words: Vec<String>,
    pub(super) silence_filtering: bool,
    /// An OpenRouter model.
    pub(super) model: String,
}

pub(super) enum Body<'a> {
    None,
    Json(Value),
    /// The fields in order, then the file: xAI reads no option that follows it.
    Form(Vec<(&'static str, String)>, &'a Path),
}

pub(super) struct Request<'a> {
    pub(super) provider: Provider,
    pub(super) path: &'a str,
    /// Sent as the provider wants it; None for what is public.
    pub(super) key: Option<&'a str>,
    pub(super) body: Body<'a>,
    pub(super) limit: Duration,
}

pub(super) struct Answer {
    pub(super) status: u16,
    /// Its `Content-Type`.
    pub(super) kind: String,
    pub(super) body: Vec<u8>,
}

/// `curl`, and where it may write a body: a folder only this user reads.
#[derive(Clone, Debug)]
pub(super) struct Client {
    curl: PathBuf,
    dir: PathBuf,
    /// Under the test harness, the server on this computer that stands in for every provider, each under its id.
    stand_in: Option<String>,
}

/// `text` inside the double quotes of curl's configuration.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

impl Client {
    pub(super) fn new(curl: &Path, home: &Path) -> Result<Client, String> {
        let dir = home.join(".agents/voice");
        super::private_dir(&dir)?;
        let stand_in = crate::onboarding::harness_var("ADE_VOICE_CLOUD").filter(|at| at.strip_prefix("http://127.0.0.1:").is_some_and(|port| port.parse::<u16>().is_ok()));
        Ok(Client { curl: curl.to_path_buf(), dir, stand_in })
    }

    #[cfg(test)]
    pub(super) fn to(curl: &Path, dir: &Path, stand_in: &str) -> Client {
        Client { curl: curl.to_path_buf(), dir: dir.to_path_buf(), stand_in: Some(stand_in.into()) }
    }

    fn origin(&self, provider: Provider) -> String {
        self.stand_in.as_ref().map_or_else(|| provider.origin().to_string(), |at| format!("{at}/{}", provider.id()))
    }

    /// One request, no redirect followed. None when `cancelled` said so; an error when no answer came.
    pub(super) fn send(&self, request: &Request, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<Answer>, Why> {
        let provider = request.provider;
        let mut config = format!("url = \"{}{}\"\nheader = \"Expect:\"\n", quoted(&self.origin(provider)), quoted(request.path));
        if let Some(key) = request.key {
            let header = if provider == Provider::Elevenlabs { "xi-api-key: " } else { "Authorization: Bearer " };
            config.push_str(&format!("header = \"{header}{}\"\n", quoted(key)));
        }
        // Gone with this call, sent or not.
        let mut kept = None;
        match &request.body {
            Body::None => {}
            Body::Json(json) => {
                let json = json.to_string();
                config.push_str("header = \"Content-Type: application/json\"\n");
                if json.len() <= INLINE {
                    config.push_str(&format!("data-raw = \"{}\"\n", quoted(&json)));
                } else {
                    let mut file = tempfile::Builder::new().prefix("cloud-").tempfile_in(&self.dir).map_err(|_| Why::Unavailable)?;
                    file.write_all(json.as_bytes()).and_then(|()| file.flush()).map_err(|_| Why::Unavailable)?;
                    let name = file.path().file_name().unwrap_or_default().to_string_lossy().into_owned();
                    config.push_str(&format!("data-binary = \"@{}\"\n", quoted(&name)));
                    kept = Some(file);
                }
            }
            Body::Form(fields, file) => {
                for (name, value) in fields {
                    config.push_str(&format!("form-string = \"{name}={}\"\n", quoted(value)));
                }
                // Named from inside its folder: a home with a comma or a semicolon in its path would read as options.
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                config.push_str(&format!("form = \"file=@{};type=audio/wav;filename=dictation.wav\"\n", quoted(&name)));
            }
        }
        let answer = self.run(&config, request, cancelled);
        drop(kept);
        answer
    }

    fn run(&self, config: &str, request: &Request, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<Answer>, Why> {
        let mut child = super::quiet(ade_core::agents::onepassword::child_command(&self.curl.to_string_lossy()))
            .args(["-q", "--silent", "--globoff", "--proto", if self.stand_in.is_some() { "=http" } else { "=https" }])
            .args(["--connect-timeout", "20", "--max-time", &request.limit.as_secs().to_string()])
            .args(["--write-out", "\\n%{http_code} %{content_type}", "--config", "-"])
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Why::NoCurl)?;
        let sent = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(config.as_bytes()).is_ok());
        let stdout = child.stdout.take();
        let reading = std::thread::spawn(move || {
            let mut said = Vec::new();
            stdout.map(|out| out.take(MAX_ANSWER as u64 + 16).read_to_end(&mut said));
            said
        });
        let status = loop {
            if !sent || cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reading.join();
                return if sent { Ok(None) } else { Err(Why::Unreachable) };
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return Err(Why::Unreachable),
            }
        };
        let said = reading.join().unwrap_or_default();
        let end = said.iter().rposition(|byte| *byte == b'\n').ok_or(Why::Unreachable)?;
        let (code, kind) = std::str::from_utf8(&said[end + 1..]).ok().and_then(|told| told.trim().split_once(' ').or(Some((told.trim(), "")))).unwrap_or_default();
        let code = code.parse::<u16>().unwrap_or(0);
        if !status.success() || code == 0 {
            return Err(Why::Unreachable);
        }
        Ok(Some(Answer { status: code, kind: kind.to_string(), body: said[..end].to_vec() }))
    }

    /// The words of the recording `wav`; None when `cancelled` said so.
    pub(super) fn transcribe(&self, provider: Provider, key: &str, wav: &Path, hearing: &Hearing, cancelled: &mut dyn FnMut() -> bool) -> Result<Option<String>, Failure> {
        let (path, body) = match provider {
            Provider::Openrouter => {
                let audio = std::fs::read(wav).map_err(|_| Failure::new("microphone-failed", "Cannot read the recording."))?;
                ("/api/v1/audio/transcriptions", Body::Json(openrouter_body(&audio, hearing)))
            }
            Provider::Openai => ("/v1/audio/transcriptions", Body::Form(openai_fields(hearing), wav)),
            Provider::Xai => ("/v1/stt", Body::Form(xai_fields(hearing), wav)),
            Provider::Elevenlabs => ("/v1/speech-to-text", Body::Form(elevenlabs_fields(hearing), wav)),
        };
        let Some(answer) = self.send(&Request { provider, path, key: Some(key), body, limit: TRANSCRIBING }, cancelled).map_err(|why| provider.failure(why))? else { return Ok(None) };
        if !(200..300).contains(&answer.status) {
            return Err(provider.failure(provider.refused(answer.status)));
        }
        let text = serde_json::from_slice::<Value>(&answer.body).ok().and_then(|body| body["text"].as_str().map(str::to_string));
        text.map(Some).ok_or_else(|| provider.failure(Why::Unavailable))
    }

    /// OpenRouter's transcription models that keep nothing. The list is public, so it is asked without a key.
    fn list(&self) -> Result<Vec<CloudModel>, Failure> {
        let provider = Provider::Openrouter;
        let request = Request { provider, path: "/api/v1/models?output_modalities=transcription&zdr=true", key: None, body: Body::None, limit: LISTING };
        let answer = self.send(&request, &mut || false).map_err(|why| provider.failure(why))?.filter(|answer| (200..300).contains(&answer.status));
        let body = answer.and_then(|answer| serde_json::from_slice::<Value>(&answer.body).ok());
        let listed = body.as_ref().and_then(|body| body["data"].as_array()).ok_or_else(|| provider.failure(Why::Unreachable))?;
        Ok(listed
            .iter()
            .filter_map(|model| {
                let id = model["id"].as_str().filter(|id| is_model(id))?;
                Some(CloudModel { id: id.into(), name: named(&model["name"], id) })
            })
            .collect())
    }
}

/// The name a provider gives what has `id`, when it is one to show.
pub(super) fn named(name: &Value, id: &str) -> String {
    name.as_str().map(str::trim).filter(|name| !name.is_empty() && name.len() <= 200 && !name.chars().any(char::is_control)).unwrap_or(id).to_string()
}

/// OpenRouter's list as last read.
#[derive(Default)]
pub(super) struct Models(Mutex<Option<(Instant, Vec<CloudModel>)>>);

impl Models {
    pub(super) fn read(&self, client: &Client) -> Result<Vec<CloudModel>, Failure> {
        let mut kept = self.0.lock().unwrap();
        if let Some((at, models)) = &*kept
            && at.elapsed() < LISTED
        {
            return Ok(models.clone());
        }
        let models = client.list()?;
        *kept = Some((Instant::now(), models.clone()));
        Ok(models)
    }
}

fn language(hearing: &Hearing) -> Option<String> {
    let code = hearing.language.split('-').next().unwrap_or_default().to_ascii_lowercase();
    LANGUAGES.split(' ').any(|known| known == code).then_some(code)
}

/// The user's words a provider takes, each once.
fn terms(hearing: &Hearing, taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for word in hearing.words.iter().map(|word| word.trim()) {
        if !word.is_empty() && word.len() <= 200 && !word.contains(char::is_control) && taken(word) && !terms.iter().any(|term| term == word) && terms.len() < MAX_TERMS {
            terms.push(word.to_string());
        }
    }
    terms
}

fn openai_fields(hearing: &Hearing) -> Vec<(&'static str, String)> {
    let mut fields = vec![("model", "gpt-transcribe".to_string())];
    fields.extend(language(hearing).map(|code| ("languages[]", code)));
    fields.extend(terms(hearing, |term| !term.contains(['<', '>'])).into_iter().map(|term| ("keywords[]", term)));
    fields
}

fn xai_fields(hearing: &Hearing) -> Vec<(&'static str, String)> {
    let mut fields = vec![("model", "grok-voice-transcribe-2.0".to_string())];
    let language = language(hearing);
    let formatted = language.is_some();
    fields.extend(language.map(|code| ("language", code)));
    fields.extend(terms(hearing, |_| true).into_iter().map(|term| ("keyterm", term)));
    if formatted {
        fields.push(("format", "true".into()));
    }
    // Kept in: the page takes them out itself, and leaves the user's correction word.
    fields.push(("filler_words", "true".into()));
    if !hearing.silence_filtering {
        fields.push(("vad_threshold", "0".into()));
    }
    fields
}

fn elevenlabs_fields(hearing: &Hearing) -> Vec<(&'static str, String)> {
    let mut fields = vec![("model_id", "scribe_v3".to_string())];
    fields.extend(language(hearing).map(|code| ("language_code", code)));
    // Scribe takes terms of up to 50 characters and five words.
    fields.extend(terms(hearing, |term| term.chars().count() <= 50 && term.split_whitespace().count() <= 5).into_iter().map(|term| ("keyterms", term)));
    fields.push(("tag_audio_events", "false".into()));
    fields
}

/// `zdr` keeps the request to those who run the model without keeping what they hear; none of them, no answer.
fn openrouter_body(audio: &[u8], hearing: &Hearing) -> Value {
    let mut body = json!({
        "model": hearing.model,
        "input_audio": {"data": base64::engine::general_purpose::STANDARD.encode(audio), "format": "wav"},
        "provider": {"zdr": true},
    });
    if let Some(code) = language(hearing) {
        body["language"] = json!(code);
    }
    body
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader};
    use std::net::TcpListener;
    use std::sync::Arc;

    const KEY: &str = "sk-test-\"quoted\\key";

    /// Each request's head and body.
    type Heard = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    /// A provider on this computer: it keeps each request, head and body, and answers by path.
    pub(in crate::speech) struct Stand {
        pub(in crate::speech) at: String,
        pub(in crate::speech) heard: Heard,
    }

    impl Stand {
        pub(in crate::speech) fn new(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> Stand {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", listener.local_addr().unwrap());
            let heard: Heard = Arc::default();
            let kept = heard.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) <= 2 {
                            break;
                        }
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("content-length")
                        {
                            length = value.trim().parse().unwrap();
                        }
                        head.push_str(&line);
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                    kept.lock().unwrap().push((head, body));
                    let (status, said) = answer(&path);
                    let _ = write!(stream, "HTTP/1.1 {status} X\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
                }
            });
            Stand { at, heard }
        }

        pub(in crate::speech) fn last(&self) -> (String, Vec<u8>) {
            self.heard.lock().unwrap().last().cloned().unwrap()
        }
    }

    pub(in crate::speech) fn curl() -> PathBuf {
        crate::speech::find_tool("curl", std::env::var_os("PATH").as_deref()).expect("curl, which every system the app runs on has")
    }

    fn hearing() -> Hearing {
        Hearing {
            language: "pl-PL".into(),
            words: ["Świerk", "a <b>", "six words are one too many", "Świerk", " ", "x\ny"].map(String::from).to_vec(),
            silence_filtering: false,
            model: DEFAULT_MODEL.into(),
        }
    }

    /// The parts of a form in order: each one's name and value, the file's bytes left as text.
    fn parts(head: &str, body: &[u8]) -> Vec<(String, String)> {
        let boundary = head.lines().find_map(|line| line.split_once("boundary=")).unwrap().1.trim().trim_matches('"').to_string();
        let body = String::from_utf8_lossy(body).into_owned();
        body.split(&format!("--{boundary}"))
            .filter_map(|part| part.split_once("\r\n\r\n"))
            .map(|(head, value)| (head.split("name=\"").nth(1).unwrap().split('"').next().unwrap().to_string(), value.trim_end_matches("\r\n").to_string()))
            .collect()
    }

    fn fields(parts: &[(&str, &str)]) -> Vec<(String, String)> {
        parts.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    #[test]
    fn each_provider_gets_the_request_it_documents() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice, a;b-").tempdir().unwrap();
        let wav = dir.path().join("clip.wav");
        std::fs::write(&wav, "RIFFdata").unwrap();
        let stand = Stand::new(|_| (200, r#"{"text":" fix the parser "}"#.into()));
        let client = Client::to(&curl(), dir.path(), &stand.at);
        let sent = |provider| {
            assert_eq!(client.transcribe(provider, KEY, &wav, &hearing(), &mut || false), Ok(Some(" fix the parser ".into())), "{provider:?}");
            stand.last()
        };

        let (head, body) = sent(Provider::Openai);
        assert!(head.starts_with("POST /openai/v1/audio/transcriptions HTTP/1.1\r\n") && head.contains(&format!("\r\nAuthorization: Bearer {KEY}\r\n")), "{head}");
        assert_eq!(parts(&head, &body), fields(&[("model", "gpt-transcribe"), ("languages[]", "pl"), ("keywords[]", "Świerk"), ("keywords[]", "six words are one too many"), ("file", "RIFFdata")]));
        assert!(String::from_utf8_lossy(&body).contains("filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n"));

        let (head, body) = sent(Provider::Xai);
        assert!(head.starts_with("POST /xai/v1/stt HTTP/1.1\r\n") && head.contains(&format!("Authorization: Bearer {KEY}\r\n")), "{head}");
        assert_eq!(
            parts(&head, &body),
            fields(&[
                ("model", "grok-voice-transcribe-2.0"),
                ("language", "pl"),
                ("keyterm", "Świerk"),
                ("keyterm", "a <b>"),
                ("keyterm", "six words are one too many"),
                ("format", "true"),
                ("filler_words", "true"),
                ("vad_threshold", "0"),
                ("file", "RIFFdata")
            ])
        );

        let (head, body) = sent(Provider::Elevenlabs);
        assert!(head.starts_with("POST /elevenlabs/v1/speech-to-text HTTP/1.1\r\n") && head.contains(&format!("xi-api-key: {KEY}\r\n")) && !head.contains("Authorization"), "{head}");
        assert_eq!(
            parts(&head, &body),
            fields(&[("model_id", "scribe_v3"), ("language_code", "pl"), ("keyterms", "Świerk"), ("keyterms", "a <b>"), ("tag_audio_events", "false"), ("file", "RIFFdata")])
        );

        // Long enough to go through a file, which is gone with the request.
        std::fs::write(&wav, vec![7; 32 * 1024]).unwrap();
        let (head, body) = sent(Provider::Openrouter);
        assert!(head.starts_with("POST /openrouter/api/v1/audio/transcriptions HTTP/1.1\r\n") && head.contains("Content-Type: application/json\r\n"), "{head}");
        let body: Value = serde_json::from_slice(&body).unwrap();
        let audio = base64::engine::general_purpose::STANDARD.encode(vec![7; 32 * 1024]);
        assert_eq!(body, json!({"model": DEFAULT_MODEL, "input_audio": {"data": audio, "format": "wav"}, "language": "pl", "provider": {"zdr": true}}));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "only the recording is left, its owner's to remove");
    }

    #[test]
    fn a_refusal_is_told_by_its_kind_and_never_in_the_providers_words() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("clip.wav");
        std::fs::write(&wav, "RIFFdata").unwrap();
        for (status, provider, why) in [
            (401, Provider::Openai, Why::RejectedKey),
            (402, Provider::Elevenlabs, Why::RejectedKey),
            (429, Provider::Xai, Why::RateLimit),
            (404, Provider::Openrouter, Why::ModelUnavailable),
            (404, Provider::Openai, Why::Unavailable),
            (500, Provider::Openrouter, Why::Unavailable),
            // Followed, it would carry the recording to an address the user did not choose.
            (302, Provider::Openai, Why::Unavailable),
        ] {
            let stand = Stand::new(move |_| (status, format!(r#"{{"error":"the key {KEY} of acme"}}"#)));
            let failure = Client::to(&curl(), dir.path(), &stand.at).transcribe(provider, KEY, &wav, &hearing(), &mut || false).unwrap_err();
            assert_eq!(failure, provider.failure(why), "{status}");
            assert!(failure.message.contains(provider.company()) && !failure.message.contains("acme") && !failure.message.contains("sk-test"));
            assert_eq!(stand.heard.lock().unwrap().len(), 1, "asked once");
        }
        let stand = Stand::new(|_| (200, "not json".into()));
        assert_eq!(Client::to(&curl(), dir.path(), &stand.at).transcribe(Provider::Xai, KEY, &wav, &hearing(), &mut || false), Err(Provider::Xai.failure(Why::Unavailable)));
        let nobody = Client::to(&curl(), dir.path(), "http://127.0.0.1:1");
        assert_eq!(nobody.transcribe(Provider::Openai, KEY, &wav, &hearing(), &mut || false), Err(Provider::Openai.failure(Why::Unreachable)));
        assert_eq!(nobody.transcribe(Provider::Openai, KEY, &wav, &hearing(), &mut || true), Ok(None), "a dropped recording waits for nobody");
    }

    /// Other processes of the user can list this one's: what they see of the request is no key and no words.
    #[cfg(unix)]
    #[test]
    fn the_key_is_in_no_argument() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("curl");
        std::fs::write(&fake, "#!/bin/sh\nprintf '%s\\n' \"$@\" > args\ncat > config\nprintf '{\"text\":\"ok\"}\\n200'\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.path().join("clip.wav"), "RIFFdata").unwrap();
        let client = Client { curl: fake, dir: dir.path().to_path_buf(), stand_in: None };
        assert_eq!(client.transcribe(Provider::Openai, "sk-secret", &dir.path().join("clip.wav"), &hearing(), &mut || false), Ok(Some("ok".into())));
        let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
        assert!(!args.contains("sk-secret") && !args.contains("Świerk") && args.contains("--proto\n=https\n") && !args.contains("--location"), "{args}");
        let config = std::fs::read_to_string(dir.path().join("config")).unwrap();
        assert!(config.contains("url = \"https://api.openai.com/v1/audio/transcriptions\"") && config.contains("Bearer sk-secret"), "{config}");
    }

    #[test]
    fn openrouters_list_is_read_once_without_a_key_and_holds_exact_models_only() {
        let dir = tempfile::tempdir().unwrap();
        let stand = Stand::new(|_| {
            (200, r#"{"data":[{"id":"openai/whisper-large-v3-turbo","name":"Whisper Turbo"},{"id":"openrouter/auto","name":"Auto"},{"id":"a/b:nitro"},{"id":"nvidia/parakeet"}]}"#.into())
        });
        let (client, models) = (Client::to(&curl(), dir.path(), &stand.at), Models::default());
        let wanted = [("openai/whisper-large-v3-turbo", "Whisper Turbo"), ("nvidia/parakeet", "nvidia/parakeet")].map(|(id, name)| CloudModel { id: id.into(), name: name.into() });
        assert_eq!(models.read(&client).unwrap(), wanted);
        assert_eq!(models.read(&client).unwrap(), wanted);
        assert_eq!(stand.heard.lock().unwrap().len(), 1);
        let (head, _) = stand.last();
        assert!(head.starts_with("GET /openrouter/api/v1/models?output_modalities=transcription&zdr=true HTTP/1.1\r\n") && !head.contains("Authorization"), "{head}");
    }

    #[test]
    fn a_key_is_one_printable_line_and_no_address() {
        assert!(is_key("sk-or-v1-abc") && is_key("a:b//c"));
        for text in ["", "two words", "https://openrouter.ai/keys", "op://Work/key/x", "keychain:", "line\nbreak", "klucz-ą"] {
            assert!(!is_key(text), "{text:?}");
        }
        assert!(is_model("openai/whisper-large-v3-turbo") && !is_model("OpenRouter/auto") && !is_model("a/b/c") && !is_model("whisper"));
    }
}
