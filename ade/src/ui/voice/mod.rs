//! Speech in and out: dictation, voice settings, reading aloud (`voice*.ts*`, `dictation.tsx`, `speech-dictionary.ts`,
//! `microphone-tests.tsx`, `audio*.ts*`).

pub mod controller;
#[cfg(not(target_os = "macos"))]
mod decode;
pub mod dictation;
pub mod dictionary;
pub mod filler;
mod mound;
pub mod prefs;
pub mod read_aloud;
pub mod reading;
pub mod recorder;
pub mod settings;
pub mod settings_model;
pub mod sound;

pub use settings::settings_page;

fn regex(source: &str) -> onig::Regex {
    onig::Regex::new(source).unwrap_or_else(|error| panic!("{source}: {error}"))
}

/// The first `most` UTF-16 units of `text`, as the web's limits count, never half a character.
pub(super) fn first_units(text: &str, most: usize) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, char)| {
        units += char.len_utf16();
        units > most
    });
    &text[..end.map_or(text.len(), |(at, _)| at)]
}
