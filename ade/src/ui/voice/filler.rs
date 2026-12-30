//! The hesitation sounds a transcript goes without, and what is done to the words of each engine (`voice-filler.ts`).

use std::sync::LazyLock;

use onig::Regex;

/// `text` without whole hesitation sounds, never parts of words or the user's correction cue.
pub fn without_fillers(text: &str, language: &str, cue: &str) -> String {
    static WORD: LazyLock<Regex> = LazyLock::new(|| super::regex(r"([\p{L}\p{M}\p{N}_]+)[,.]?"));
    static BEFORE_SIGN: LazyLock<Regex> = LazyLock::new(|| super::regex(r"[ \t]+([.,!?;:])"));
    static SPACES: LazyLock<Regex> = LazyLock::new(|| super::regex(r"[ \t]{2,}"));
    let mut sounds = vec!["uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "хм", "ммм"];
    let language = language.to_lowercase();
    sounds.extend(match language.split('-').next().unwrap_or_default() {
        "en" => &["um", "eh", "ah"][..],
        "de" => &["äh", "ähm"],
        "fr" => &["euh"],
        _ => &[],
    });
    let cue = cue.to_lowercase();
    sounds.retain(|sound| !cue.split_whitespace().any(|word| word == *sound));
    let kept = WORD
        .replace_all(text, |word: &onig::Captures| if sounds.contains(&word.at(1).unwrap_or_default().to_lowercase().as_str()) { String::new() } else { word.at(0).unwrap_or_default().to_string() });
    let kept = BEFORE_SIGN.replace_all(&kept, |sign: &onig::Captures| sign.at(1).unwrap_or_default().to_string());
    SPACES.replace_all(&kept, |_: &onig::Captures| " ".to_string()).trim().to_string()
}

pub fn cloud_engine(engine: &str) -> bool {
    matches!(engine, "openai" | "xai" | "openrouter" | "elevenlabs")
}

/// Whether `engine` is a place away from this device: a linked environment or a cloud provider.
pub fn away_engine(engine: &str) -> bool {
    engine.starts_with("environment:") || cloud_engine(engine)
}

/// What is done to a transcript before it is written.
pub struct Wishes<'a> {
    pub language: &'a str,
    pub remove_fillers: bool,
    pub cue: &'a str,
    /// A model goes over the words afterwards.
    pub cleanup: bool,
}

/// The words of a transcript by the engine that heard them. Apple Speech chooses its words itself, so the dictionary
/// goes into them only when a cleanup was asked for.
pub fn transcript_words(raw: &str, engine: &str, wishes: &Wishes, spell: impl Fn(&str) -> String) -> String {
    if engine == "apple" {
        return if wishes.cleanup { spell(raw) } else { raw.into() };
    }
    if engine != "whisper" && engine != "fake" && !away_engine(engine) {
        return raw.into();
    }
    if wishes.remove_fillers { spell(&without_fillers(raw, wishes.language, wishes.cue)) } else { spell(raw) }
}
