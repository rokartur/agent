//! Reading aloud with a voice that is not the system's: a local one (speech/voices.rs), or xAI, OpenRouter or
//! ElevenLabs with the key dictation uses (speech/keys.rs). The page asks for a reply piece by piece and gets a WAV for
//! each; it plays them, at the user's speed.
//!
//! The requests follow T3 Code's apps/server/src/speech/CloudSpeech.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc
//! (Copyright 2026 T3 Tools Inc., MIT), but ask for samples, not MP3: the page then knows how long each piece plays
//! and joins them without a gap.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ade_core::store::Store;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager as _, State};

use super::cloud::{Body, Client, CloudModel, Provider, Request, Why, named};
use super::engine::{Ask, DAMAGED, Span};
use super::speaker::{self, Engine, Speaker};
use super::voices::{self, ReadingModels};
use super::{NO_HOME, Setup, Speech, keys, pcm};

/// A piece the page asks for is a few sentences; this is more than any.
const MOST_TEXT: usize = 8 * 1024;
const SPEAKING: Duration = Duration::from_secs(120);
const LISTING: Duration = Duration::from_secs(15);
/// How long a provider's voices are trusted.
const LISTED: Duration = Duration::from_secs(10 * 60);
/// A local voice nobody listens to leaves the memory after this.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// What the providers' samples are asked for at.
const RATE: u32 = 24_000;

/// What each provider reads with until the user chooses; the voice of OpenRouter's model is the first one it lists.
const XAI_VOICE: &str = "eve";
const OPENROUTER_MODEL: &str = "qwen/qwen-audio-3.0-tts-flash";
const ELEVENLABS_MODEL: &str = "eleven_multilingual_v2";
const ELEVENLABS_VOICE: &str = "JBFqnCBsd6RMkjVDRZzb";

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SpeechModel {
    pub id: String,
    pub name: String,
    /// The voices of this model alone; empty when `SpeechChoices::voices` are for every model.
    pub voices: Vec<String>,
}

/// What a provider can read with; the first of each is what a device starts with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct SpeechChoices {
    pub models: Vec<SpeechModel>,
    pub voices: Vec<CloudModel>,
}

/// What the page asks to have said.
#[derive(Clone, Debug, Default)]
struct Piece {
    text: String,
    model: Option<String>,
    voice: Option<String>,
}

/// A process with a local model loaded, kept for the next piece.
#[derive(Clone, Default)]
struct Slot(Arc<Mutex<Option<Loaded>>>);

struct Loaded {
    engine: Engine,
    model: PathBuf,
    speaker: Speaker,
    used: Instant,
}

/// The key of the reading that runs, so a locked keychain asks the user once for a reply and not for each piece.
struct Key {
    reading: String,
    provider: Provider,
    key: String,
}

#[derive(Default)]
pub(super) struct Reading {
    downloads: voices::Downloads,
    voice: Slot,
    /// The word timing has a process of its own, so words are found while the next piece is made.
    word_timing: Slot,
    /// The last readings the page dropped.
    stopped: Mutex<VecDeque<String>>,
    key: Mutex<Option<Key>>,
    listed: Mutex<HashMap<&'static str, (Instant, SpeechChoices)>>,
}

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Option<Loaded>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `ask` of the process with `model`, which `app` starts, loaded first when another one or none is.
    fn asked<T>(&self, app: &Path, engine: &Engine, model: &Path, cancelled: &dyn Fn() -> bool, ask: &dyn Fn(&mut Speaker) -> Result<Option<T>, String>) -> Result<Option<T>, String> {
        let mut loaded = self.lock();
        if cancelled() {
            return Ok(None);
        }
        // The same model may run on the processor by now, after it failed on the graphics one.
        let same = |loaded: &Loaded| loaded.model == model && loaded.engine.library == engine.library;
        let engine = loaded.as_ref().filter(|loaded| same(loaded)).map_or_else(|| engine.clone(), |loaded| loaded.engine.clone());
        if !loaded.as_ref().is_some_and(same) {
            // The one before goes first: two models may not fit in the memory.
            loaded.take();
            *loaded = Some(Loaded { speaker: Speaker::start(app, &engine, model)?, engine: engine.clone(), model: model.into(), used: Instant::now() });
            self.watch();
        }
        let mut said = ask(&mut loaded.as_mut().expect("just loaded").speaker);
        if said.is_err() {
            loaded.take();
            if engine.backend != "cpu" && !cancelled() {
                let engine = Engine { backend: "cpu", ..engine };
                let mut speaker = Speaker::start(app, &engine, model)?;
                said = ask(&mut speaker);
                if said.is_ok() {
                    *loaded = Some(Loaded { speaker, engine, model: model.into(), used: Instant::now() });
                    self.watch();
                }
            }
        }
        if let Some(loaded) = &mut *loaded {
            loaded.used = Instant::now();
        }
        said
    }

    /// Ends the process just started once nobody has listened to it for a while.
    fn watch(&self) {
        let loaded = Arc::downgrade(&self.0);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(IDLE / 10);
                let Some(slot) = loaded.upgrade().map(Slot) else { return };
                let mut loaded = slot.lock();
                if loaded.as_ref().is_none_or(|loaded| loaded.used.elapsed() >= IDLE) {
                    loaded.take();
                    return;
                }
            }
        });
    }
}

impl Reading {
    /// Ends the local models' processes; one that is at work ends its piece first.
    pub(super) fn unload(&self) {
        for slot in [self.voice.clone(), self.word_timing.clone()] {
            std::thread::spawn(move || drop(slot.lock().take()));
        }
    }

    pub(super) fn forget_key(&self) {
        self.key.lock().unwrap().take();
        self.listed.lock().unwrap().clear();
    }

    fn stop(&self, reading: String) {
        self.key.lock().unwrap().take_if(|kept| kept.reading == reading);
        let mut stopped = self.stopped.lock().unwrap();
        stopped.push_back(reading);
        if stopped.len() > 64 {
            stopped.pop_front();
        }
    }

    fn stopped(&self, reading: &str) -> bool {
        self.stopped.lock().unwrap().iter().any(|stopped| stopped == reading)
    }

    fn key(&self, reading: &str, provider: Provider, reference: &dyn Fn() -> Option<String>) -> Result<String, Why> {
        if let Some(kept) = &*self.key.lock().unwrap()
            && (kept.reading.as_str(), kept.provider) == (reading, provider)
        {
            return Ok(kept.key.clone());
        }
        // Read without the lock: the keychain may wait for the user.
        let key = keys::read(provider, reference().as_deref())?;
        *self.key.lock().unwrap() = Some(Key { reading: reading.into(), provider, key: key.clone() });
        Ok(key)
    }

    /// What to tell of `error`. An engine that is not the published one goes: every row that needs it then offers its
    /// download again, which a model in use does not while its files look whole.
    fn mended(&self, home: &Path, error: String) -> String {
        if error != DAMAGED {
            return error;
        }
        // Windows keeps a file a process has open.
        drop((self.voice.lock().take(), self.word_timing.lock().take()));
        voices::remove_engine(home).err().unwrap_or_else(|| "The voice engine on this device was damaged, so Agent removed it. Download the voice again in Settings → Voice.".into())
    }

    /// `ask` in the voice of `model`.
    fn local(&self, app: &Path, engine: &Engine, model: &Path, ask: &Ask, cancelled: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
        self.voice.asked(app, engine, model, cancelled, &|speaker| speaker.speak(ask, cancelled))
    }

    /// Where each of `words`, spelled in lowercase ASCII letters and apart by a space, is in the WAV `sound`. None when
    /// `cancelled` said so, and when the model did not place every word: a place then may be another word's.
    fn words(&self, app: &Path, engine: &Engine, model: &Path, words: &str, sound: &[u8], cancelled: &dyn Fn() -> bool) -> Result<Option<Vec<Span>>, String> {
        let layout = pcm::layout(sound).ok_or("The sound is not a WAV.")?;
        // A star before every word lets it pass over what the words leave out, such as a number.
        let options = [("text_normalization", "pre_romanized"), ("star_frequency", "segment")].map(|(key, value)| (key.to_string(), value.to_string()));
        let ask = Ask { text: words.into(), options: options.into(), rate: layout.byte_rate / 2, sound: sound[layout.data..].to_vec(), ..Ask::default() };
        let found = self.word_timing.asked(app, engine, model, cancelled, &|speaker| speaker.align(&ask, cancelled))?;
        Ok(found.filter(|found| found.len() == words.split(' ').count()))
    }

    fn choices(&self, client: &Client, provider: Provider, key: &dyn Fn() -> Result<String, Why>) -> Result<SpeechChoices, Why> {
        if let Some((at, choices)) = self.listed.lock().unwrap().get(provider.id())
            && at.elapsed() < LISTED
        {
            return Ok(choices.clone());
        }
        let choices = choices(client, provider, key)?;
        self.listed.lock().unwrap().insert(provider.id(), (Instant::now(), choices.clone()));
        Ok(choices)
    }

    /// `piece` in a provider's voice, as a WAV; None when `cancelled` said so.
    fn cloud(&self, client: &Client, provider: Provider, key: &str, piece: &Piece, cancelled: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, Why> {
        let chosen = |choice: &Option<String>| choice.clone().filter(|id| is_choice(id));
        let (mut model, mut voice) = (chosen(&piece.model), chosen(&piece.voice));
        if provider == Provider::Openrouter && (model.is_none() || voice.is_none()) {
            let listed = self.choices(client, provider, &|| Ok(key.into()))?;
            let read = listed.models.iter().find(|listed| Some(&listed.id) == model.as_ref()).or(listed.models.first().filter(|_| model.is_none())).ok_or(Why::ModelUnavailable)?;
            model = Some(read.id.clone());
            voice = voice.or_else(|| read.voices.first().cloned());
        }
        let (path, body) = said_by(provider, &piece.text, model, voice);
        let Some(answer) = client.send(&Request { provider, path: &path, key: Some(key), body: Body::Json(body), limit: SPEAKING }, &mut || cancelled())? else { return Ok(None) };
        match answer.status {
            200..=299 => {}
            // The voice is in the address, or the model is one the provider took off.
            404 => return Err(Why::ModelUnavailable),
            status => return Err(provider.refused(status)),
        }
        sound(&answer.kind, answer.body).map(Some).ok_or(Why::Unavailable)
    }
}

/// What a provider names a voice or a model with, `openai/tts-1` and `JBFqnCBsd6RMkjVDRZzb` among them; a voice of a
/// provider's goes into an address.
fn is_choice(id: &str) -> bool {
    !id.is_empty() && id.len() <= 160 && !id.contains("..") && id.chars().all(|ch| ch.is_alphanumeric() || " ._-/:()".contains(ch))
}

/// The address and body of a request to say `text`.
fn said_by(provider: Provider, text: &str, model: Option<String>, voice: Option<String>) -> (String, Value) {
    match provider {
        Provider::Openrouter => {
            let mut body = json!({"model": model, "input": text, "response_format": "pcm"});
            if let Some(voice) = voice {
                body["voice"] = voice.into();
            }
            ("/api/v1/audio/speech".into(), body)
        }
        Provider::Elevenlabs => {
            let voice = voice.filter(|voice| voice.chars().all(|ch| ch.is_ascii_alphanumeric())).unwrap_or_else(|| ELEVENLABS_VOICE.into());
            (format!("/v1/text-to-speech/{voice}?output_format=pcm_{RATE}"), json!({"text": text, "model_id": model.unwrap_or_else(|| ELEVENLABS_MODEL.into())}))
        }
        Provider::Xai | Provider::Openai => {
            ("/v1/tts".into(), json!({"text": text, "voice_id": voice.unwrap_or_else(|| XAI_VOICE.into()), "language": "auto", "output_format": {"codec": "pcm", "sample_rate": RATE}}))
        }
    }
}

/// An answer's sound as a WAV: a WAV as it is, or samples, `audio/pcm;rate=24000;channels=1`. None for anything else.
fn sound(kind: &str, body: Vec<u8>) -> Option<Vec<u8>> {
    if pcm::layout(&body).is_some() {
        return Some(body);
    }
    let kind = kind.to_ascii_lowercase();
    let text = ["text/", "json", "mpeg", "ogg", "opus", "flac"].iter().any(|other| kind.contains(other));
    if text || body.len() < 2 {
        return None;
    }
    let told = |name: &str| kind.split(';').filter_map(|part| part.trim().split_once('=')).find(|(key, _)| *key == name).and_then(|(_, value)| value.trim().parse::<u32>().ok());
    let rate = told("rate").filter(|rate| (8000..=96_000).contains(rate)).unwrap_or(RATE);
    let channels = told("channels").filter(|channels| (1..=8).contains(channels)).unwrap_or(1) as usize;
    let samples: Vec<i16> = body.as_chunks::<2>().0.iter().map(|two| i16::from_le_bytes(*two)).collect();
    let mono: Vec<i16> = samples.chunks_exact(channels).map(|frame| (frame.iter().map(|sample| i32::from(*sample)).sum::<i32>() / channels as i32) as i16).collect();
    Some(pcm::wav(&mono, rate))
}

/// The voices and models of `provider`. OpenRouter's list is public; the others tell what the account may use.
fn choices(client: &Client, provider: Provider, key: &dyn Fn() -> Result<String, Why>) -> Result<SpeechChoices, Why> {
    let ask = |path: &str, key: Option<&str>| -> Result<Value, Why> {
        let answer = client.send(&Request { provider, path, key, body: Body::None, limit: LISTING }, &mut || false)?.ok_or(Why::Unreachable)?;
        if !(200..300).contains(&answer.status) {
            return Err(provider.refused(answer.status));
        }
        serde_json::from_slice(&answer.body).map_err(|_| Why::Unavailable)
    };
    let rows = |body: &Value| body.as_array().cloned().unwrap_or_default();
    let row = |row: &Value, id: &str| row[id].as_str().filter(|id| is_choice(id)).map(|found| CloudModel { id: found.into(), name: named(&row["name"], found) });
    let first = |id: &str, wanted: &str| id != wanted;
    let mut choices = SpeechChoices::default();
    match provider {
        Provider::Openrouter => {
            let listed = ask("/api/v1/models?output_modalities=speech", None)?;
            choices.models = rows(&listed["data"])
                .iter()
                .filter_map(|model| {
                    let voices = rows(&model["supported_voices"]).iter().filter_map(|voice| voice.as_str().filter(|voice| is_choice(voice)).map(str::to_string)).collect();
                    row(model, "id").map(|CloudModel { id, name }| SpeechModel { id, name, voices })
                })
                .collect();
            choices.models.sort_by_key(|model| first(&model.id, OPENROUTER_MODEL));
        }
        Provider::Elevenlabs => {
            let key = key()?;
            let models = ask("/v1/models", Some(&key))?;
            let spoken = |model: &&Value| model["can_do_text_to_speech"].as_bool() == Some(true);
            choices.models = rows(&models).iter().filter(spoken).filter_map(|model| row(model, "model_id")).map(|CloudModel { id, name }| SpeechModel { id, name, voices: Vec::new() }).collect();
            choices.models.sort_by_key(|model| first(&model.id, ELEVENLABS_MODEL));
            choices.voices = rows(&ask("/v2/voices?page_size=100", Some(&key))?["voices"]).iter().filter_map(|voice| row(voice, "voice_id")).collect();
            choices.voices.sort_by_key(|voice| first(&voice.id, ELEVENLABS_VOICE));
        }
        Provider::Xai | Provider::Openai => {
            choices.voices = rows(&ask("/v1/tts/voices", Some(&key()?))?["voices"]).iter().filter_map(|voice| row(voice, "voice_id")).collect();
            choices.voices.sort_by_key(|voice| first(&voice.id, XAI_VOICE));
        }
    }
    if choices.models.is_empty() && choices.voices.is_empty() { Err(Why::Unavailable) } else { Ok(choices) }
}

/// The provider `engine` stands for; OpenAI only transcribes here, as in T3 Code.
fn provider(engine: &str) -> Result<Provider, String> {
    Provider::named(engine).filter(|provider| *provider != Provider::Openai).ok_or_else(|| format!("There is no voice engine named {engine}."))
}

/// `text` as a WAV, in the voice of `engine`: `local`, `xai`, `openrouter` or `elevenlabs`. `reading` is the page's name
/// for the reply being read, which `read_aloud_stop` ends.
#[tauri::command]
pub async fn read_aloud_speak(app: AppHandle, reading: String, engine: String, model: Option<String>, voice: Option<String>, text: String) -> Result<tauri::ipc::Response, String> {
    if text.trim().is_empty() || text.len() > MOST_TEXT {
        return Err("There is nothing to read here, or too much at once.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let speech = app.state::<Speech>();
        let own = &speech.reading;
        let cancelled = || own.stopped(&reading);
        let setup = Setup::read();
        let said = if engine == "local" {
            let home = setup.home.as_deref().ok_or(NO_HOME)?;
            let (engine, path, ask) = voices::reading(home, model.as_deref().unwrap_or_default(), voice.as_deref(), &text)?;
            own.local(&speaker::program(setup.app.as_deref().ok_or("The app does not know where it is.")?), &engine, &path, &ask, &cancelled).map_err(|error| own.mended(home, error))?
        } else {
            let provider = provider(&engine)?;
            let reference = || keys::reference(&app.state::<Mutex<Store>>().lock().unwrap(), provider);
            let piece = Piece { text, model, voice };
            own.key(&reading, provider, &reference).and_then(|key| own.cloud(&setup.client().map_err(|_| Why::NoCurl)?, provider, &key, &piece, &cancelled)).map_err(|why| provider.unread(why))?
        };
        said.map(tauri::ipc::Response::new).ok_or_else(|| "The reading was stopped.".to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Where words are in the sound that comes as the body, each as the seconds it starts and ends at. The header `words` has
/// them as the page spells them for the model, and `reading` the reading they are of. None without the word timing on
/// this device or a place for each word: the page then estimates.
#[tauri::command]
pub async fn read_aloud_words(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<Vec<Span>>, String> {
    let tauri::ipc::InvokeBody::Raw(sound) = request.body() else { return Err("The sound comes as raw bytes.".into()) };
    let header = |name: &str| request.headers().get(name).and_then(|value| value.to_str().ok()).unwrap_or_default().to_string();
    let (reading, words) = (header("reading"), header("words"));
    if !is_spelled(&words) {
        return Err("These are not words the timing can find.".into());
    }
    let setup = Setup::read();
    let Some(home) = setup.home else { return Ok(None) };
    let Some((engine, model)) = voices::word_timing(&home) else { return Ok(None) };
    let sound = sound.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let own = &app.state::<Speech>().reading;
        own.words(&speaker::program(setup.app.as_deref().ok_or("The app does not know where it is.")?), &engine, &model, &words, &sound, &|| own.stopped(&reading))
            .map_err(|error| own.mended(&home, error))
            .inspect_err(|error| eprintln!("ade: word timing: {}", ade_core::log::redact(error)))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Whether `words` are what the word timing takes: lowercase ASCII letters and apostrophes, one space between two.
fn is_spelled(words: &str) -> bool {
    words.len() <= MOST_TEXT && words.split(' ').all(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'\''))
}

/// Ends the work on the reading `reading`.
#[tauri::command]
pub fn read_aloud_stop(speech: State<Speech>, reading: String) {
    speech.reading.stop(reading);
}

/// The voices and models of a cloud provider, for the settings page.
#[tauri::command]
pub async fn read_aloud_choices(app: AppHandle, engine: String) -> Result<SpeechChoices, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let provider = provider(&engine)?;
        let key = || keys::read(provider, keys::reference(&app.state::<Mutex<Store>>().lock().unwrap(), provider).as_deref());
        let client = Setup::read().client()?;
        app.state::<Speech>().reading.choices(&client, provider, &key).map_err(|why| match why {
            Why::Unavailable | Why::ModelUnavailable => format!("{} didn’t list its voices. Try again later.", provider.company()),
            why => provider.unread(why),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn models(speech: &Speech) -> ReadingModels {
    voices::list(Setup::read().home.as_deref(), &speech.reading.downloads)
}

#[tauri::command]
pub fn read_aloud_models(speech: State<Speech>) -> ReadingModels {
    models(&speech)
}

/// Starts fetching a local voice, or what a cut download still needs; `read_aloud_models` tells how far it is.
#[tauri::command]
pub fn read_aloud_model_download(speech: State<Speech>, id: String) -> Result<ReadingModels, String> {
    let setup = Setup::read();
    speech.reading.downloads.start(setup.home.as_deref().ok_or(NO_HOME)?, setup.curl.as_deref(), &id)?;
    Ok(models(&speech))
}

#[tauri::command]
pub fn read_aloud_model_cancel(speech: State<Speech>, id: String) -> ReadingModels {
    speech.reading.downloads.cancel(&id);
    models(&speech)
}

/// Takes a model file the user picks, and fetches what it needs beside it. Answers with the model it is; None when
/// nothing was picked. As with a speech model, the path comes from the native file chooser alone.
#[tauri::command]
pub async fn read_aloud_model_import(app: AppHandle, window: tauri::WebviewWindow) -> Result<Option<(String, ReadingModels)>, String> {
    let Some(source) = crate::folder_dialog::pick_model(&window).await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let speech = app.state::<Speech>();
        let setup = Setup::read();
        let home = setup.home.as_deref().ok_or(NO_HOME)?;
        let id = voices::import(home, Path::new(&source), &speech.reading.downloads)?;
        speech.reading.downloads.start(home, setup.curl.as_deref(), id)?;
        Ok(Some((id.to_string(), models(&speech))))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Removes a local voice, or what a cut download left of it.
#[tauri::command]
pub async fn read_aloud_model_delete(app: AppHandle, id: String) -> Result<ReadingModels, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let speech = app.state::<Speech>();
        // Its files are open while it is loaded, and Windows then keeps them.
        speech.reading.voice.lock().take();
        speech.reading.word_timing.lock().take();
        voices::delete(Setup::read().home.as_deref().ok_or(NO_HOME)?, &id, &speech.reading.downloads)?;
        Ok(models(&speech))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::super::cloud::tests::{Stand, curl};
    use super::*;

    const KEY: &str = "sk-test-key";

    fn piece(model: Option<&str>, voice: Option<&str>) -> Piece {
        Piece { text: "Zażółć \"it\".".into(), model: model.map(Into::into), voice: voice.map(Into::into) }
    }

    /// What `answer` says to a request, `KEY` in its header and the text in its body.
    fn stand(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> (tempfile::TempDir, Stand, Client) {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-reading-").tempdir().unwrap();
        let stand = Stand::new(answer);
        let client = Client::to(&curl(), dir.path(), &stand.at);
        (dir, stand, client)
    }

    #[test]
    fn each_provider_gets_the_text_as_it_documents_and_its_samples_become_a_wav() {
        let (_dir, stand, client) = stand(|path| match path {
            "/openrouter/api/v1/models?output_modalities=speech" => {
                (200, r#"{"data":[{"id":"openai/tts-1","name":"TTS 1","supported_voices":["alloy"]},{"id":"qwen/qwen-audio-3.0-tts-flash","supported_voices":["Cherry","Ethan"]}]}"#.into())
            }
            _ => (200, "abcd".into()),
        });
        let own = Reading::default();
        let sent = |provider, piece: Piece| {
            let wav = own.cloud(&client, provider, KEY, &piece, &|| false).unwrap().unwrap();
            assert_eq!((pcm::layout(&wav).unwrap().byte_rate, &wav[44..]), (48_000, &b"abcd"[..]));
            let (head, body) = stand.last();
            (head, serde_json::from_slice::<Value>(&body).unwrap())
        };
        let (head, body) = sent(Provider::Xai, piece(None, None));
        assert!(head.starts_with("POST /xai/v1/tts HTTP/1.1\r\n") && head.contains(&format!("Authorization: Bearer {KEY}\r\n")), "{head}");
        assert_eq!(body, json!({"text": "Zażółć \"it\".", "voice_id": "eve", "language": "auto", "output_format": {"codec": "pcm", "sample_rate": 24000}}));
        assert_eq!(sent(Provider::Xai, piece(None, Some("ara"))).1["voice_id"], "ara");

        let (head, body) = sent(Provider::Elevenlabs, piece(None, None));
        assert!(head.starts_with("POST /elevenlabs/v1/text-to-speech/JBFqnCBsd6RMkjVDRZzb?output_format=pcm_24000 HTTP/1.1\r\n") && head.contains(&format!("xi-api-key: {KEY}\r\n")), "{head}");
        assert_eq!(body, json!({"text": "Zażółć \"it\".", "model_id": "eleven_multilingual_v2"}));
        let (head, body) = sent(Provider::Elevenlabs, piece(Some("eleven_v3"), Some("abc123")));
        assert!(head.starts_with("POST /elevenlabs/v1/text-to-speech/abc123?") && body["model_id"] == "eleven_v3", "{head}");
        // A voice that would lead to another address is not one.
        assert!(sent(Provider::Elevenlabs, piece(None, Some("a/b"))).0.contains("/JBFqnCBsd6RMkjVDRZzb?"));

        // OpenRouter's voices are the model's, so its first one is read from the list.
        let (head, body) = sent(Provider::Openrouter, piece(None, None));
        assert!(head.starts_with("POST /openrouter/api/v1/audio/speech HTTP/1.1\r\n"), "{head}");
        assert_eq!(body, json!({"model": "qwen/qwen-audio-3.0-tts-flash", "voice": "Cherry", "input": "Zażółć \"it\".", "response_format": "pcm"}));
        assert_eq!(sent(Provider::Openrouter, piece(Some("openai/tts-1"), None)).1["voice"], "alloy");
        assert_eq!(own.cloud(&client, Provider::Openrouter, KEY, &piece(Some("gone/model"), None), &|| false), Err(Why::ModelUnavailable));
        let listings = stand.heard.lock().unwrap().iter().filter(|(head, _)| head.contains("output_modalities")).count();
        assert_eq!(listings, 1, "the list is kept for a while");
    }

    #[test]
    fn a_refusal_is_told_in_the_apps_words_and_a_dropped_reading_is_not_sent() {
        for (status, why) in [(401, Why::RejectedKey), (429, Why::RateLimit), (404, Why::ModelUnavailable), (500, Why::Unavailable)] {
            let (_dir, _stand, client) = stand(move |_| (status, format!("the key {KEY}")));
            assert_eq!(Reading::default().cloud(&client, Provider::Elevenlabs, KEY, &piece(None, None), &|| false), Err(why));
        }
        let (_dir, _stand, client) = stand(|_| (200, String::new()));
        assert_eq!(Reading::default().cloud(&client, Provider::Xai, KEY, &piece(None, None), &|| false), Err(Why::Unavailable));
        assert_eq!(Reading::default().cloud(&client, Provider::Xai, KEY, &piece(None, None), &|| true), Ok(None));
        for why in [Why::MissingKey, Why::KeyChanged, Why::UnreadableKey, Why::RejectedKey, Why::RateLimit, Why::ModelUnavailable, Why::Unreachable, Why::Unavailable, Why::NoCurl] {
            let said = Provider::Elevenlabs.unread(why);
            assert!(why == Why::KeyChanged || !said.contains("recording") && !said.contains("audio"), "{said}");
        }
        assert_eq!(Provider::Xai.unread(Why::MissingKey), "Add your xAI API key in Settings → Voice.");
        assert!(provider("openai").is_err() && provider("system").is_err());
    }

    #[test]
    fn a_sound_is_a_wav_or_samples_as_its_type_says() {
        let samples = |values: &[i16]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
        let stereo = sound("audio/pcm;rate=48000;channels=2", samples(&[100, 300, -5, -7])).unwrap();
        assert_eq!((pcm::layout(&stereo).unwrap().byte_rate, &stereo[44..]), (96_000, &samples(&[200, -6])[..]));
        let wav = pcm::wav(&[1, 2], 16_000);
        assert_eq!(sound("audio/wav", wav.clone()), Some(wav));
        for (kind, body) in [("audio/mpeg", "ID3 and more"), ("application/json", "{\"error\":1}"), ("text/html; charset=utf-8", "<html>"), ("audio/pcm", "")] {
            assert_eq!(sound(kind, body.into()), None, "{kind}");
        }
    }

    #[test]
    fn the_choices_are_the_providers_with_the_default_first() {
        let (_dir, stand, client) = stand(|path| {
            let said = match path {
                "/xai/v1/tts/voices" => r#"{"voices":[{"voice_id":"ara","name":"Ara"},{"voice_id":"eve","name":"Eve"},{"voice_id":"bad\nid"}]}"#,
                "/elevenlabs/v1/models" => {
                    r#"[{"model_id":"eleven_v3","name":"Eleven v3","can_do_text_to_speech":true},{"model_id":"scribe","can_do_text_to_speech":false},{"model_id":"eleven_multilingual_v2","name":"Multilingual v2","can_do_text_to_speech":true}]"#
                }
                "/elevenlabs/v2/voices?page_size=100" => r#"{"voices":[{"voice_id":"abc","name":"My own"},{"voice_id":"JBFqnCBsd6RMkjVDRZzb","name":"George"}]}"#,
                _ => r#"{"data":[]}"#,
            };
            (200, said.into())
        });
        let key = || Ok(KEY.to_string());
        let xai = choices(&client, Provider::Xai, &key).unwrap();
        assert_eq!((xai.models.len(), xai.voices), (0, [("eve", "Eve"), ("ara", "Ara")].map(|(id, name)| CloudModel { id: id.into(), name: name.into() }).to_vec()));
        assert!(stand.last().0.contains(&format!("Authorization: Bearer {KEY}\r\n")));
        let eleven = choices(&client, Provider::Elevenlabs, &key).unwrap();
        assert_eq!(eleven.models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["eleven_multilingual_v2", "eleven_v3"]);
        assert_eq!(eleven.voices.iter().map(|voice| voice.name.as_str()).collect::<Vec<_>>(), ["George", "My own"]);
        assert_eq!(choices(&client, Provider::Openrouter, &|| panic!("the list is public")), Err(Why::Unavailable));
        assert!(!stand.last().0.contains("Authorization"));
        assert_eq!(choices(&client, Provider::Xai, &|| Err(Why::MissingKey)), Err(Why::MissingKey));
    }

    #[test]
    fn a_reading_without_a_key_sends_nothing_and_a_stop_is_remembered() {
        let own = Reading::default();
        assert_eq!(own.key("one", Provider::Xai, &|| None), Err(Why::MissingKey));
        *own.key.lock().unwrap() = Some(Key { reading: "one".into(), provider: Provider::Xai, key: KEY.into() });
        assert_eq!(own.key("one", Provider::Xai, &|| None), Ok(KEY.into()));
        // Another reading or provider asks for its key again, and a key taken back is not used further.
        assert_eq!(own.key("two", Provider::Xai, &|| None), Err(Why::MissingKey));
        assert_eq!(own.key("one", Provider::Elevenlabs, &|| None), Err(Why::MissingKey));
        own.forget_key();
        assert_eq!(own.key("one", Provider::Xai, &|| None), Err(Why::MissingKey));
        *own.key.lock().unwrap() = Some(Key { reading: "one".into(), provider: Provider::Xai, key: KEY.into() });
        own.stop("two".into());
        assert!(own.key.lock().unwrap().is_some());
        own.stop("one".into());
        assert!(own.key.lock().unwrap().is_none(), "a reading that ended keeps no key");
        assert!(own.stopped("one") && !own.stopped("three"));
        (0..64).for_each(|ix| own.stop(ix.to_string()));
        assert!(!own.stopped("one"));
    }

    #[cfg(unix)]
    #[test]
    fn a_voice_the_graphics_processor_cannot_run_reads_on_the_processor_and_stays_loaded() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-reading-").tempdir().unwrap();
        let app = dir.path().join("engine");
        let body = r#"#!/bin/sh
echo "$3" >> "$(dirname "$0")/backends"
echo '{"id":null,"error":null,"rate":0,"bytes":0}'
[ "$3" = cpu ] || exit 1
id=0
while read -r ask; do id=$((id + 1)); printf '{"id":%s,"error":null,"rate":24000,"bytes":4}\nabcd' "$id"; done
"#;
        std::fs::write(&app, body).unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let engine = Engine { library: "/lib/one".into(), backend: "metal", espeak: None };
        let own = Reading::default();
        let ask = Ask { text: "Hi.".into(), ..Ask::default() };
        for _ in 0..2 {
            let wav = own.local(&app, &engine, Path::new("/models/one.gguf"), &ask, &|| false).unwrap().unwrap();
            assert_eq!(&wav[44..], b"abcd");
        }
        assert_eq!(own.local(&app, &engine, Path::new("/models/one.gguf"), &ask, &|| true), Ok(None));
        assert_eq!(std::fs::read_to_string(dir.path().join("backends")).unwrap(), "metal\ncpu\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_place_for_each_word_or_none_and_the_voice_stays_loaded_beside_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-reading-").tempdir().unwrap();
        let app = dir.path().join("engine");
        let body = r#"#!/bin/sh
echo '{"id":null}'
read -r ask; echo "$ask" >> "$(dirname "$0")/asked"; dd bs=1 count=4 >/dev/null 2>&1
echo '{"id":1,"words":[[0.0,0.5],[0.5,1.0]]}'
read -r ask; dd bs=1 count=4 >/dev/null 2>&1
echo '{"id":2,"words":[[0.0,0.5]]}'; exec sleep 30
"#;
        std::fs::write(&app, body).unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let engine = Engine { library: "/lib/one".into(), backend: "cpu", espeak: None };
        let own = Reading::default();
        let sound = pcm::wav(&[1, 2], 22_050);
        let words = |words: &str, cancelled: bool| own.words(&app, &engine, Path::new("/models/timing.gguf"), words, &sound, &|| cancelled);
        assert_eq!(words("it's here", false), Ok(Some(vec![(0.0, 0.5), (0.5, 1.0)])));
        assert_eq!(words("two words", false), Ok(None), "one place for two words is none for either");
        assert_eq!(words("too late", true), Ok(None));
        assert!(own.words(&app, &engine, Path::new("/models/timing.gguf"), "a", b"no sound", &|| false).is_err());
        assert!(own.voice.lock().is_none() && own.word_timing.lock().is_some());
        let asked: Value = serde_json::from_str(std::fs::read_to_string(dir.path().join("asked")).unwrap().trim()).unwrap();
        assert_eq!((&asked["rate"], &asked["bytes"], &asked["options"][1][1]), (&json!(22_050), &json!(4), &json!("segment")));
        for refused in ["", "Upper", "two  spaces", "zażółć", "a1", "a\nb"] {
            assert!(!is_spelled(refused), "{refused:?}");
        }
        assert!(is_spelled("it's a word"));
    }

    #[test]
    fn a_damaged_engine_goes_and_any_other_failure_leaves_it() {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-reading-").tempdir().unwrap();
        let engine = dir.path().join(".agents/models/voices/engine-one");
        std::fs::create_dir_all(engine.join("libs")).unwrap();
        let own = Reading::default();
        assert_eq!(own.mended(dir.path(), "The voice stopped.".into()), "The voice stopped.");
        assert!(engine.exists());
        assert!(own.mended(dir.path(), DAMAGED.into()).contains("Download the voice again in Settings → Voice."));
        assert!(!engine.exists());
    }

    /// Opt-in: a built app, a home with voices in it and their ids. tauri.yml runs it on Windows with the smallest one.
    #[test]
    #[ignore = "needs ADE_TEST_APP, ADE_TEST_VOICES_HOME and ADE_TEST_VOICES; run with --ignored"]
    fn a_built_app_reads_with_real_voices() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is set"));
        let (app, home) = (speaker::program(Path::new(&var("ADE_TEST_APP"))), PathBuf::from(var("ADE_TEST_VOICES_HOME")));
        let own = Reading::default();
        for id in var("ADE_TEST_VOICES").split(' ') {
            let known = voices::model(id).unwrap_or_else(|| panic!("{id} is listed"));
            if voices::reading(&home, id, None, "Hi.").is_err() {
                fetch(&own, &home, id);
            }
            for voice in [known.voices[0].id, known.voices[known.voices.len() - 1].id] {
                let (engine, path, ask) = voices::reading(&home, id, Some(voice), "The parser is fixed, and all the tests pass.").unwrap();
                let started = Instant::now();
                let wav = own.local(&app, &engine, &path, &ask, &|| false).unwrap_or_else(|error| panic!("{id} {voice}: {error}")).unwrap();
                let (seconds, level) = (pcm::seconds(&wav), pcm::level_of(&wav[44..]));
                println!("{id} {voice}: {seconds:.2} s of sound, level {level:.2}, in {:.2} s, on {}", started.elapsed().as_secs_f32(), own.voice.lock().as_ref().unwrap().engine.backend);
                if let Ok(kept) = std::env::var("ADE_TEST_VOICES_KEEP") {
                    std::fs::write(Path::new(&kept).join(format!("{id}-{voice}.wav")), &wav).unwrap();
                }
                assert!((1.2..12.0).contains(&seconds) && level > 0.05, "{id} {voice}: {seconds} s, level {level}");
            }
        }
    }

    /// Fetches `id` as Settings does.
    fn fetch(own: &Reading, home: &Path, id: &str) {
        own.downloads.start(home, crate::speech::find_tool("curl", std::env::var_os("PATH").as_deref()).as_deref(), id).unwrap();
        loop {
            let listed = voices::list(Some(home), &own.downloads);
            let row = listed.models.iter().chain([&listed.word_timing]).find(|model| model.id == id).unwrap();
            match row.state {
                crate::speech::models::ModelState::Downloading => std::thread::sleep(Duration::from_millis(200)),
                crate::speech::models::ModelState::Installed => return,
                _ => panic!("{id}: {:?}", row.problem),
            }
        }
    }

    /// Opt-in, as the one above and with its voices: the word timing finds words where they are and not where a guess by
    /// their length has them. Two sentences are said apart and joined with a silence, so the place of the second is known.
    #[test]
    #[ignore = "needs a built app and the network: ADE_TEST_APP, ADE_TEST_VOICES_HOME, ADE_TEST_VOICES"]
    fn a_built_app_finds_the_words_of_real_voices() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is set"));
        let (app, home) = (speaker::program(Path::new(&var("ADE_TEST_APP"))), PathBuf::from(var("ADE_TEST_VOICES_HOME")));
        let own = Reading::default();
        if voices::word_timing(&home).is_none() {
            fetch(&own, &home, "word-timing");
        }
        let (aligner, timing) = voices::word_timing(&home).unwrap();
        for id in var("ADE_TEST_VOICES").split(' ') {
            if voices::reading(&home, id, None, "Hi.").is_err() {
                fetch(&own, &home, id);
            }
            let say = |text: &str| {
                let (engine, path, ask) = voices::reading(&home, id, None, text).unwrap();
                own.local(&app, &engine, &path, &ask, &|| false).unwrap().unwrap()
            };
            let (first, second) = (say("The parser is fixed."), say("Nothing else has failed."));
            let layout = pcm::layout(&first).unwrap();
            let rate = layout.byte_rate / 2;
            let samples = |wav: &[u8]| wav[pcm::layout(wav).unwrap().data..].as_chunks::<2>().0.iter().map(|two| i16::from_le_bytes(*two)).collect::<Vec<i16>>();
            let joined: Vec<i16> = samples(&first).into_iter().chain(std::iter::repeat_n(0, 2 * rate as usize)).chain(samples(&second)).collect();
            let wav = pcm::wav(&joined, rate);
            let started = Instant::now();
            let words = "the parser is fixed nothing else has failed";
            let found = own.words(&app, &aligner, &timing, words, &wav, &|| false).unwrap().expect("a place for each word");
            let took = started.elapsed().as_secs_f32();
            let started = Instant::now();
            assert_eq!(own.words(&app, &aligner, &timing, words, &wav, &|| false).unwrap().as_ref(), Some(&found));
            let (spoken, resumed, whole) = (pcm::seconds(&first), pcm::seconds(&first) + 2.0, pcm::seconds(&wav));
            println!(
                "{id}: first {spoken:.2} s, second from {resumed:.2} s of {whole:.2} s; {found:.2?}; {took:.2} s to load and find, {:.2} s to find, on {}",
                started.elapsed().as_secs_f32(),
                own.word_timing.lock().as_ref().unwrap().engine.backend
            );
            assert!(found.iter().all(|(start, end)| start < end) && found.windows(2).all(|two| two[0].1 <= two[1].0 + 0.03), "{found:?}");
            assert!(found[3].1 <= spoken + 0.1, "the first sentence ends before the silence: {found:?}");
            assert!(found[4].0 >= resumed - 0.1 && found[4].0 <= resumed + 0.6 && found[7].1 <= whole + 0.05, "the second starts after it: {found:?}");
        }
    }
}
