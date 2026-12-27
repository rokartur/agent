//! What the Voice page of Settings shows, worked out from the host's answer (`voice-settings-model.ts`): the CLI's
//! `/voice settings` as choices and rows.

use ade_host::speech::{EngineKind, ModelState, VoiceEngine, VoiceModel, VoiceStatus};

use crate::i18n::{tr, tr_with};
use gpui_kit::App;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}

impl Choice {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Choice {
        Choice { value: value.into(), label: label.into(), disabled: false }
    }
}

/// The CLI's `VOICE_LANGUAGES`, in its order.
const LANGUAGES: [(&str, &str); 12] = [
    ("auto", "Detect automatically"),
    ("en", "English"),
    ("pl", "Polish"),
    ("de", "German"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("uk", "Ukrainian"),
    ("ru", "Russian"),
    ("ja", "Japanese"),
    ("zh", "Chinese"),
];

/// The names of the other languages the models of the host's list hear.
const OTHERS: [(&str, &str); 21] = [
    ("ar", "Arabic"),
    ("bg", "Bulgarian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("el", "Greek"),
    ("et", "Estonian"),
    ("fi", "Finnish"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("ko", "Korean"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("mt", "Maltese"),
    ("nl", "Dutch"),
    ("no", "Norwegian"),
    ("ro", "Romanian"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sv", "Swedish"),
    ("tr", "Turkish"),
];

fn name_of(code: &str) -> &str {
    LANGUAGES.iter().skip(1).chain(&OTHERS).find(|(known, _)| *known == code).map_or(code, |(_, name)| name)
}

/// Whether a model that names `languages` hears `code`; `auto` is one every model takes.
fn hears(languages: &[String], code: &str) -> bool {
    let first = code.split('-').next().unwrap_or_default();
    code == "auto" || languages.is_empty() || languages.iter().any(|language| language == first)
}

/// The CLI's languages, then the others `models` hear, by name.
fn languages_of<'a>(models: impl Iterator<Item = &'a [String]>) -> Vec<Choice> {
    let mut others: Vec<&str> = models.flatten().map(String::as_str).filter(|code| !LANGUAGES.iter().any(|(known, _)| known == code)).collect();
    others.sort_by_key(|code| name_of(code));
    others.dedup();
    LANGUAGES.iter().map(|(code, name)| Choice::new(*code, *name)).chain(others.into_iter().map(|code| Choice::new(code, name_of(code)))).collect()
}

/// The languages to choose from: the CLI's, the others the model in use hears, and the one in settings.json when it is
/// neither. One the model does not hear cannot be chosen.
pub fn language_choices(current: &str, model: &[String]) -> Vec<Choice> {
    let mut listed = languages_of([model].into_iter());
    if !current.is_empty() && !listed.iter().any(|choice| choice.value == current) {
        listed.push(Choice::new(current, current));
    }
    for choice in &mut listed {
        choice.disabled = !hears(model, &choice.value);
    }
    listed
}

/// The languages the list of models can be cut down to: each that a model names.
pub fn filter_choices(models: &[VoiceModel]) -> Vec<Choice> {
    languages_of(models.iter().map(|model| model.languages.as_slice())).split_off(1)
}

/// The engines to choose from: the app's own choice first, named by what it would pick now. An engine that cannot run
/// stays in the list, marked, so choosing it says why.
pub fn engine_choices(engines: &[VoiceEngine], picked: Option<&str>, chosen: &str) -> Vec<Choice> {
    let pick = engines.iter().find(|engine| Some(engine.id.as_str()) == picked);
    let mut choices = vec![Choice::new("auto", pick.map_or("Automatic".into(), |pick| format!("Automatic ({})", pick.label)))];
    choices.extend(engines.iter().map(|engine| {
        let label = match (engine.available, engine.kind) {
            (true, _) => engine.label.clone(),
            (false, EngineKind::Cloud) => format!("{} (not set up)", engine.label),
            (false, _) => format!("{} (not available)", engine.label),
        };
        Choice::new(engine.id.clone(), label)
    }));
    // One chosen in another build of the app stays visible: it is why voice input does not start here.
    if !choices.iter().any(|choice| choice.value == chosen) {
        choices.push(Choice::new(chosen, if chosen.starts_with("environment:") { "Environment no longer linked".into() } else { format!("{chosen} (not on this device)") }));
    }
    choices
}

/// Whether an engine is ready and how it hears, or why it cannot run.
pub fn engine_line(available: bool, live: bool, reason: Option<&str>) -> &str {
    match (available, live) {
        (true, true) => "Ready. Shows the words while you speak.",
        (true, false) => "Ready. Writes the words when the recording ends.",
        (false, _) => reason.map(str::trim).filter(|reason| !reason.is_empty()).unwrap_or("Not available on this device."),
    }
}

/// `574 MB`, `3.1 GB`: the CLI's own rounding. Nothing for a size that is not known.
pub fn model_size(bytes: u64) -> String {
    match bytes {
        0 => String::new(),
        1..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// The CLI's five dots for a mark of 1 to 5.
pub fn meter(mark: u8) -> String {
    let filled = usize::from(mark.min(5));
    "●".repeat(filled) + &"○".repeat(5 - filled)
}

/// The languages of a model in a few words, and all of them; nothing for one that hears every language of whisper.
pub fn model_languages(languages: &[String], cx: &App) -> Option<(String, String)> {
    let all = languages.iter().map(|code| name_of(code)).collect::<Vec<_>>().join(", ");
    let short = match languages {
        [] => return None,
        [only] if only == "en" => tr("English only", cx).to_string(),
        [_] => all.clone(),
        _ => tr_with("{count} languages", &[("count", &languages.len())], cx).to_string(),
    };
    Some((short, all))
}

/// How much of a model is on disk, in percent; never 100 before the host says it is whole.
pub fn percent(bytes: u32, received: u32) -> u64 {
    if bytes == 0 { 0 } else { (u64::from(received) * 100 / u64::from(bytes)).min(99) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelAction {
    Use,
    Download,
    Resume,
    Cancel,
    Delete,
}

impl ModelAction {
    pub fn label(self, confirming: bool) -> &'static str {
        match self {
            ModelAction::Use => "Use",
            ModelAction::Download => "Download",
            ModelAction::Resume => "Resume",
            ModelAction::Cancel => "Cancel",
            ModelAction::Delete if confirming => "Delete for good?",
            ModelAction::Delete => "Delete",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRow {
    pub model: VoiceModel,
    pub in_use: bool,
    /// What the row says of its state; empty for a model that is simply not here.
    pub status: String,
    pub actions: Vec<ModelAction>,
}

/// What can be done with a model. The one in use is never deleted, as in the CLI, and neither is the one of `/voice`
/// there.
pub fn model_row(model: &VoiceModel, chosen: &str, cli: &str) -> ModelRow {
    use ModelAction::*;
    let in_use = model.name == chosen;
    let progress = format!("{}% · {} of {}", percent(model.bytes, model.received), model.received / 1_000_000, model_size(model.bytes.into()));
    let (status, actions) = match model.state {
        ModelState::Installed if in_use => ("In use".into(), vec![]),
        ModelState::Installed if model.name == cli => ("Installed, used by /voice in Agent CLI".into(), vec![Use]),
        ModelState::Installed => ("Installed".into(), vec![Use, Delete]),
        ModelState::Downloading => (format!("Downloading {progress}"), vec![Cancel]),
        ModelState::Partial => (format!("Paused at {progress}"), if in_use { vec![Resume] } else { vec![Resume, Delete] }),
        ModelState::Missing => (if in_use { "In use, but not on this device" } else { "" }.into(), if model.known { vec![Download] } else { vec![] }),
    };
    ModelRow { model: model.clone(), in_use, status, actions }
}

/// The rows the page lists, in the host's order: the models that hear the language `filter` and whose name has every
/// word of `query`.
pub fn model_rows(status: &VoiceStatus, query: &str, filter: &str) -> Vec<ModelRow> {
    let query = query.to_lowercase();
    let named = |model: &&VoiceModel| query.split_whitespace().all(|word| model.name.to_lowercase().contains(word));
    status.models.iter().filter(|model| hears(&model.languages, filter)).filter(named).map(|model| model_row(model, &status.model, &status.cli_model)).collect()
}

/// What a model does when it does not hear the language chosen: a sentence with places for `model` and `language`.
pub fn language_note(model: &VoiceModel, language: &str) -> Option<&'static str> {
    let heard = language == "auto" || hears(&model.languages, language);
    match (model.languages.len(), language, model.detects) {
        (1, ..) => (!heard).then_some("{model} hears English only, so Voice language {language} does not apply."),
        (_, "auto", false) => Some("{model} cannot detect the language, so it listens for English."),
        _ if heard => None,
        (.., true) => Some("{model} does not hear Voice language {language}, so it detects the language."),
        (.., false) => Some("{model} does not hear Voice language {language}, so it listens for English."),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn model(name: &str, state: ModelState, bytes: u32, received: u32) -> VoiceModel {
        let english = name.contains(".en");
        VoiceModel {
            name: name.into(),
            bytes,
            speed: 3,
            accuracy: 4,
            known: true,
            state,
            received,
            problem: None,
            languages: if english { vec!["en".into()] } else { vec![] },
            detects: !english,
            translates: !english && !name.contains("turbo"),
            license: "MIT".into(),
        }
    }

    fn hearing(name: &str, languages: &str, detects: bool) -> VoiceModel {
        VoiceModel { languages: languages.split(' ').map(Into::into).collect(), detects, ..model(name, ModelState::Missing, 1, 0) }
    }

    fn engine(id: &str, kind: EngineKind, label: &str, available: bool) -> VoiceEngine {
        VoiceEngine { id: id.into(), kind, label: label.into(), available, live: true, reason: None }
    }

    pub fn status() -> VoiceStatus {
        VoiceStatus {
            engines: vec![engine("apple", EngineKind::Local, "On-device (Apple)", true), engine("whisper", EngineKind::Local, "Whisper (local model)", false)],
            engine: Some("apple".into()),
            recorder: None,
            model: "large-v3-turbo-q5_0".into(),
            cli_model: "large-v3-turbo-q5_0".into(),
            language: "pl".into(),
            models: vec![
                model("large-v3-turbo-q5_0", ModelState::Installed, 574_041_195, 0),
                model("large-v3", ModelState::Missing, 3_095_033_483, 0),
                model("small.en", ModelState::Installed, 487_614_201, 0),
                model("base", ModelState::Partial, 147_951_465, 73_000_000),
                model("tiny", ModelState::Downloading, 77_691_713, 31_000_000),
                VoiceModel { known: false, speed: 0, accuracy: 0, license: String::new(), ..model("my-own", ModelState::Installed, 1_234_567, 0) },
            ],
        }
    }

    fn labels(choices: &[Choice]) -> Vec<&str> {
        choices.iter().map(|choice| choice.label.as_str()).collect()
    }

    #[test]
    fn a_language_the_model_does_not_hear_cannot_be_chosen() {
        let parakeet = hearing("parakeet", "en de sv pl", true);
        let choices = language_choices("pt-BR", &parakeet.languages);
        let open: Vec<_> = choices.iter().filter(|choice| !choice.disabled).cloned().collect();
        assert_eq!(labels(&open), ["Detect automatically", "English", "Polish", "German", "Swedish"]);
        assert_eq!(choices.last(), Some(&Choice { value: "pt-BR".into(), label: "pt-BR".into(), disabled: true }));
        assert_eq!((language_choices("pl", &[]).len(), language_choices("", &[]).len()), (12, 12));
        assert!(hears(&parakeet.languages, "de-AT") && !hears(&parakeet.languages, "ja") && hears(&[], "sw"));
        let filters = filter_choices(&[model("tiny", ModelState::Missing, 1, 0), parakeet]);
        assert_eq!((filters[0].label.as_str(), filters.last().unwrap().label.as_str()), ("English", "Swedish"));
    }

    #[test]
    fn engines_that_cannot_run_stay_marked() {
        let status = status();
        assert_eq!(labels(&engine_choices(&status.engines, Some("apple"), "auto")), ["Automatic (On-device (Apple))", "On-device (Apple)", "Whisper (local model) (not available)"]);
        assert_eq!(engine_choices(&status.engines, None, "cloud").last().unwrap().label, "cloud (not on this device)");
        let away = [engine("environment:up", EngineKind::Environment, "Studio", true), engine("xai", EngineKind::Cloud, "Grok", false)];
        assert_eq!(labels(&engine_choices(&away, None, "environment:gone")), ["Automatic", "Studio", "Grok (not set up)", "Environment no longer linked"]);
        assert_eq!(engine_line(false, true, Some(" Recording needs ffmpeg. ")), "Recording needs ffmpeg.");
        assert_eq!(engine_line(false, true, None), "Not available on this device.");
    }

    #[test]
    fn a_row_says_its_state_and_offers_what_can_be_done() {
        use ModelAction::*;
        let rows = model_rows(&status(), "", "auto");
        let row = |name: &str| rows.iter().find(|row| row.model.name == name).map(|row| (row.status.as_str(), row.actions.clone())).unwrap();
        assert_eq!(row("large-v3-turbo-q5_0"), ("In use", vec![]));
        assert_eq!(row("large-v3"), ("", vec![Download]));
        assert_eq!(row("small.en"), ("Installed", vec![Use, Delete]));
        assert_eq!(row("base"), ("Paused at 49% · 73 of 147 MB", vec![Resume, Delete]));
        assert_eq!(row("tiny"), ("Downloading 39% · 31 of 77 MB", vec![Cancel]));
        assert_eq!(model_row(&model("base", ModelState::Partial, 10, 5), "base", "base").actions, [Resume]);
        assert_eq!(model_row(&model("base", ModelState::Missing, 10, 0), "base", "base").status, "In use, but not on this device");
        let cli = model_row(&model("base", ModelState::Installed, 10, 0), "other", "base");
        assert_eq!((cli.status.as_str(), cli.actions), ("Installed, used by /voice in Agent CLI", vec![Use]));
        let named = |query: &str, filter: &str| model_rows(&status(), query, filter).into_iter().map(|row| row.model.name).collect::<Vec<_>>();
        assert_eq!(named("  LARGE   q5 ", "auto"), ["large-v3-turbo-q5_0"]);
        assert_eq!((named(".en", "pl").len(), named(".en", "en").len()), (0, 1));
    }

    #[test]
    fn sizes_and_marks_read_as_in_the_cli() {
        assert_eq!([574_041_195, 999_999_999, 1_000_000_000, 3_095_033_483, 0].map(model_size), ["574 MB", "999 MB", "1.0 GB", "3.1 GB", ""]);
        assert_eq!([3, 0, 9].map(meter), ["●●●○○", "○○○○○", "●●●●●"]);
        assert_eq!([percent(200, 50), percent(200, 200), percent(0, 5)], [25, 99, 0]);
    }

    #[test]
    fn a_model_says_what_it_does_with_a_language_it_does_not_hear() {
        let (english, any) = (model("small.en", ModelState::Installed, 1, 0), model("small", ModelState::Installed, 1, 0));
        assert!(language_note(&english, "pl").unwrap().contains("hears English only"));
        assert_eq!([language_note(&english, "en"), language_note(&english, "auto"), language_note(&any, "pl")], [None; 3]);
        let (detects, fixed) = (hearing("parakeet", "en pl", true), hearing("canary", "en de", false));
        assert_eq!([language_note(&detects, "pl"), language_note(&detects, "auto"), language_note(&fixed, "de")], [None; 3]);
        assert!(language_note(&detects, "ja").unwrap().ends_with("so it detects the language."));
        assert!(language_note(&fixed, "pl").unwrap().ends_with("so it listens for English."));
        assert!(language_note(&fixed, "auto").unwrap().contains("cannot detect"));
    }
}
