//! What voice input and reading aloud remember on this device (`media-prefs.ts`), under the key the web interface used.

use std::collections::BTreeMap;

use gpui_kit::App;
use serde_json::{Map, Value, json};

use crate::storage;

pub const KEY: &str = "agent.media.prefs.v1";
pub const UNLOAD_TIMES: [&str; 7] = ["immediately", "min_2", "min_5", "min_10", "min_15", "hour_1", "never"];
/// What reads aloud: nothing, the system's voices, a local voice, or a cloud provider.
pub const READING_ENGINES: [&str; 6] = ["off", "system", "local", "xai", "openrouter", "elevenlabs"];
/// T3 Code's first choice of an OpenRouter model.
pub const DEFAULT_OPENROUTER_MODEL: &str = "openai/whisper-large-v3-turbo";
pub const DEFAULT_CLEANUP: &str = "Correct punctuation and spelling without changing meaning.";
const RATES: [f64; 4] = [0.75, 1., 1.25, 1.5];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutMode {
    /// A short press starts and stops, a long one records for as long as it lasts.
    Auto,
    Hold,
    Toggle,
}

/// What the voice is drawn with while the composer records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceLook {
    Characters,
    Dots,
}

/// The model and voice chosen for an engine that reads aloud; without one it is the first the app lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub model: Option<String>,
    pub voice: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaPrefs {
    pub acceleration: String,
    pub unload_timeout: String,
    pub streaming: bool,
    pub silence_filtering: Option<bool>,
    pub remove_fillers: Option<bool>,
    pub cleanup_model: Option<String>,
    pub cleanup_prompt: Option<String>,
    pub correction_word: Option<String>,
    pub microphones: Vec<String>,
    /// An engine of the host's voice status, `auto` for the app's choice, or `off`.
    pub engine: String,
    pub openrouter_model: Option<String>,
    pub raw_audio: bool,
    pub translate: bool,
    pub shortcut_mode: ShortcutMode,
    pub look: VoiceLook,
    pub read_aloud_rate: f64,
    pub read_aloud_voice: Option<String>,
    pub read_aloud_engine: Option<String>,
    pub read_aloud_choices: Option<BTreeMap<String, Reading>>,
    pub skip_code_blocks: bool,
}

impl MediaPrefs {
    /// The choices in `saved`; what is missing, damaged or of the wrong type is its default.
    fn read(saved: Option<&Value>) -> MediaPrefs {
        let none = Map::new();
        let own = saved.and_then(Value::as_object).unwrap_or(&none);
        let text = |key: &str| own.get(key).and_then(Value::as_str).map(str::to_string);
        let short = |key: &str, most: usize| text(key).filter(|text| !text.is_empty() && text.encode_utf16().count() <= most);
        let cut = |key: &str, most: usize| text(key).map(|text| super::first_units(&text, most).to_string());
        let on = |key: &str| own.get(key).and_then(Value::as_bool);
        let one_of = |key: &str, among: &[&str]| text(key).filter(|text| among.contains(&text.as_str()));
        let mut microphones = Vec::new();
        for name in own.get("voiceMicrophones").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !name.is_empty() && name.encode_utf16().count() <= 512 && microphones.len() < 128 && !microphones.iter().any(|kept| kept == name) {
                microphones.push(name.to_string());
            }
        }
        MediaPrefs {
            acceleration: one_of("speechAcceleration", &["cpu", "gpu:default"]).unwrap_or_else(|| "auto".into()),
            unload_timeout: one_of("speechModelUnloadTimeout", &UNLOAD_TIMES).unwrap_or_else(|| "min_15".into()),
            streaming: on("speechStreaming") != Some(false),
            silence_filtering: on("speechSilenceFiltering"),
            remove_fillers: on("speechRemoveFillerWords"),
            cleanup_model: cut("speechPostProcessingModelSelection", 180),
            cleanup_prompt: cut("speechPostProcessingPrompt", 2048),
            correction_word: cut("speechCorrectionWord", 64),
            microphones,
            engine: text("voiceEngine").filter(|engine| !engine.is_empty()).unwrap_or_else(|| "auto".into()),
            openrouter_model: short("voiceOpenRouterModel", 160),
            raw_audio: on("rawAudio") == Some(true),
            translate: on("speechTranslateToEnglish") == Some(true),
            shortcut_mode: match text("voiceShortcutMode").as_deref() {
                Some("hold") => ShortcutMode::Hold,
                Some("toggle") => ShortcutMode::Toggle,
                _ => ShortcutMode::Auto,
            },
            look: if text("voiceLook").as_deref() == Some("dots") { VoiceLook::Dots } else { VoiceLook::Characters },
            read_aloud_rate: own.get("readAloudRate").and_then(Value::as_f64).filter(|rate| RATES.contains(rate)).unwrap_or(1.),
            read_aloud_voice: short("readAloudVoice", 2048),
            read_aloud_engine: one_of("readAloudEngine", &READING_ENGINES),
            read_aloud_choices: own.get("readAloudChoices").filter(|choices| !choices.is_null()).map(readings),
            skip_code_blocks: on("skipCodeBlocks").unwrap_or(true),
        }
    }

    fn write(&self) -> Value {
        let mut own = json!({
            "speechAcceleration": self.acceleration,
            "speechModelUnloadTimeout": self.unload_timeout,
            "speechStreaming": self.streaming,
            "voiceMicrophones": self.microphones,
            "speechTranslateToEnglish": self.translate,
            "voiceShortcutMode": match self.shortcut_mode {
                ShortcutMode::Auto => "auto",
                ShortcutMode::Hold => "hold",
                ShortcutMode::Toggle => "toggle",
            },
            "voiceLook": match self.look {
                VoiceLook::Characters => "characters",
                VoiceLook::Dots => "dots",
            },
            "voiceEngine": self.engine,
            "rawAudio": self.raw_audio,
            "readAloudRate": self.read_aloud_rate,
            "skipCodeBlocks": self.skip_code_blocks,
        });
        let chosen = [
            ("speechSilenceFiltering", self.silence_filtering.map(Value::from)),
            ("speechRemoveFillerWords", self.remove_fillers.map(Value::from)),
            ("speechPostProcessingModelSelection", self.cleanup_model.clone().map(Value::from)),
            ("speechPostProcessingPrompt", self.cleanup_prompt.clone().map(Value::from)),
            ("speechCorrectionWord", self.correction_word.clone().map(Value::from)),
            ("voiceOpenRouterModel", self.openrouter_model.clone().map(Value::from)),
            ("readAloudVoice", self.read_aloud_voice.clone().map(Value::from)),
            ("readAloudEngine", self.read_aloud_engine.clone().map(Value::from)),
            ("readAloudChoices", self.read_aloud_choices.as_ref().map(written)),
        ];
        for (key, value) in chosen {
            if let Some(value) = value {
                own[key] = value;
            }
        }
        own
    }
}

fn readings(saved: &Value) -> BTreeMap<String, Reading> {
    let text = |own: &Value, key: &str| own.get(key).and_then(Value::as_str).filter(|text| !text.is_empty() && text.encode_utf16().count() <= 160).map(str::to_string);
    READING_ENGINES
        .iter()
        .filter_map(|engine| {
            let own = saved.get(engine).filter(|own| own.is_object())?;
            Some((engine.to_string(), Reading { model: text(own, "model"), voice: text(own, "voice") }))
        })
        .collect()
}

fn written(choices: &BTreeMap<String, Reading>) -> Value {
    let one = |Reading { model, voice }: &Reading| {
        let mut own = Map::new();
        own.extend(model.clone().map(|model| ("model".into(), Value::from(model))));
        own.extend(voice.clone().map(|voice| ("voice".into(), Value::from(voice))));
        Value::Object(own)
    };
    Value::Object(choices.iter().map(|(engine, reading)| (engine.clone(), one(reading))).collect())
}

pub fn get(cx: &App) -> MediaPrefs {
    MediaPrefs::read(storage::load(KEY, cx).as_ref())
}

pub fn change(change: impl FnOnce(&mut MediaPrefs), cx: &mut App) {
    let mut prefs = get(cx);
    change(&mut prefs);
    storage::save(KEY, &prefs.write(), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_choice_is_its_default_and_the_rest_stays() {
        let fresh = MediaPrefs::read(None);
        assert_eq!((fresh.engine.as_str(), fresh.unload_timeout.as_str(), fresh.streaming, fresh.skip_code_blocks), ("auto", "min_15", true, true));
        assert_eq!(MediaPrefs::read(Some(&json!([1]))), fresh);
        let saved = json!({
            "voiceEngine": "whisper", "speechStreaming": "no", "readAloudRate": 3, "voiceMicrophones": ["A", "", 4, "A", "B"],
            "voiceShortcutMode": "hold", "voiceLook": "dots", "rawAudio": 1, "readAloudEngine": "other",
            "readAloudChoices": { "xai": { "voice": "eve", "model": "" }, "other": { "voice": "x" } }, "speechRemoveFillerWords": false,
        });
        let prefs = MediaPrefs::read(Some(&saved));
        assert_eq!((prefs.engine.as_str(), prefs.streaming, prefs.read_aloud_rate, prefs.raw_audio), ("whisper", true, 1., false));
        assert_eq!((prefs.microphones.clone(), prefs.shortcut_mode, prefs.look, prefs.remove_fillers), (vec!["A".to_string(), "B".into()], ShortcutMode::Hold, VoiceLook::Dots, Some(false)));
        assert_eq!(prefs.read_aloud_engine, None);
        assert_eq!(prefs.read_aloud_choices, Some(BTreeMap::from([("xai".to_string(), Reading { model: None, voice: Some("eve".into()) })])));
        assert_eq!(MediaPrefs::read(Some(&prefs.write())), prefs);
    }
}
