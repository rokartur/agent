//! The interface's text in the chosen language. English is the source: a message is its English text, with `{name}`
//! where a value goes, and a catalog in `locales/` maps it to one language. A message without a translation reads in
//! English. The resolution is adapted from T3 Code, packages/client-runtime/src/locales.ts and
//! apps/web/src/timestampFormat.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::shell::task;
use gpui_kit::{App, Global, SharedString};

use crate::prefs::{self, TimestampFormat};

pub const SYSTEM: &str = "system";
const DEFAULT: &str = "en";
/// The languages with a catalog, each under its own name; English is the source.
pub const LANGUAGES: [(&str, &str); 11] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский"),
    ("sv", "Svenska"),
    ("zh", "中文（简体）"),
];

type Catalog = HashMap<String, String>;

fn catalog(locale: &str) -> Catalog {
    let json = match locale {
        "de" => include_str!("../locales/de.json"),
        "es" => include_str!("../locales/es.json"),
        "fr" => include_str!("../locales/fr.json"),
        "ja" => include_str!("../locales/ja.json"),
        "ko" => include_str!("../locales/ko.json"),
        "pl" => include_str!("../locales/pl.json"),
        "pt-BR" => include_str!("../locales/pt-BR.json"),
        "ru" => include_str!("../locales/ru.json"),
        "sv" => include_str!("../locales/sv.json"),
        "zh" => include_str!("../locales/zh.json"),
        _ => return Catalog::new(),
    };
    let entries: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json).expect("the catalogs parse");
    // `_source` names where the translations come from.
    entries.into_iter().filter_map(|(source, text)| Some((source, text.as_str()?.to_string()))).collect()
}

pub struct Language {
    /// What the language row shows as chosen: "system" or a locale code.
    pub chosen: String,
    /// The locale of the catalog in use.
    pub locale: String,
    /// The tag dates and numbers format with: the system's own regional tag in system mode.
    pub formats: String,
    catalog: Rc<Catalog>,
}

impl Global for Language {}

/// What `Settings.language` says, for a device that has not chosen a language of its own.
fn from_settings(language: ade_core::store::Language) -> &'static str {
    match language {
        ade_core::store::Language::Polish => "pl",
        ade_core::store::Language::English => DEFAULT,
    }
}

/// The supported locale a system tag names. Our `zh` is Simplified, so a Traditional tag matches none.
fn matching(tag: &str) -> Option<&'static str> {
    let tag = tag.trim().to_lowercase().replace('_', "-");
    // BCP 47 extensions (`-u-nu-latn`, `-x-…`) start at a single-character subtag.
    let mut base: Vec<&str> = Vec::new();
    for part in tag.split('-') {
        if !base.is_empty() && part.len() == 1 {
            break;
        }
        base.push(part);
    }
    let codes = || LANGUAGES.iter().map(|(code, _)| *code);
    let joined = base.join("-");
    if let Some(exact) = codes().find(|code| code.to_lowercase() == joined) {
        return Some(exact);
    }
    let traditional = base[0] == "zh" && base.get(1).is_some_and(|part| ["hant", "tw", "hk", "mo"].contains(part));
    if traditional { None } else { codes().find(|code| code.to_lowercase() == base[0]) }
}

/// The language row's value, the catalog's locale and the tag formats use.
fn resolve(device: Option<&str>, settings: ade_core::store::Language, system: &[String]) -> (String, &'static str, String) {
    let chosen = device.unwrap_or_else(|| from_settings(settings));
    if let Some((code, _)) = LANGUAGES.iter().find(|(code, _)| *code == chosen) {
        return (chosen.into(), code, chosen.into());
    }
    let found = system.iter().find_map(|tag| Some((matching(tag)?, tag.trim().replace('_', "-"))));
    let (locale, formats) = found.unwrap_or((DEFAULT, DEFAULT.into()));
    (chosen.into(), locale, formats)
}

/// Sets the language from the device's preference, `settings` (`Settings.language`) and the system. Every window draws
/// again when it changes.
pub fn install(settings: ade_core::store::Language, cx: &mut App) {
    let device = prefs::get(cx).language.clone();
    let (chosen, locale, formats) = resolve(device.as_deref(), settings, &system_languages());
    if let Some(now) = cx.try_global::<Language>()
        && now.locale == locale
        && now.formats == formats
    {
        cx.global_mut::<Language>().chosen = chosen;
        return;
    }
    rust_i18n::set_locale(locale);
    cx.set_global(Language { chosen, locale: locale.into(), formats, catalog: Rc::new(catalog(locale)) });
    cx.refresh_windows();
}

/// What the language row shows as chosen: "system" or a locale code.
pub fn chosen(cx: &App) -> String {
    cx.try_global::<Language>().map_or_else(|| DEFAULT.into(), |language| language.chosen.clone())
}

/// The system's languages, most preferred first.
#[cfg(target_os = "macos")]
pub fn system_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().iter().map(|tag| tag.to_string()).collect()
}

/// shortcut: off macOS the first language alone, from the environment; ask Windows for its list once it matters.
#[cfg(not(target_os = "macos"))]
pub fn system_languages() -> Vec<String> {
    let named = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    named.map(|tag| tag.split('.').next().unwrap_or_default().to_string()).into_iter().collect()
}

/// `source`, an English message, in the active language.
pub fn tr(source: &str, cx: &App) -> SharedString {
    translated(source, cx).to_string().into()
}

/// `tr` with a value for each `{name}` in the message.
pub fn tr_with(source: &str, values: &[(&str, &dyn std::fmt::Display)], cx: &App) -> SharedString {
    interpolate(translated(source, cx), values).into()
}

fn translated<'a>(source: &'a str, cx: &'a App) -> &'a str {
    let text = cx.try_global::<Language>().and_then(|language| language.catalog.get(source));
    text.filter(|text| !text.is_empty()).map_or(source, String::as_str)
}

fn interpolate(message: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut text = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(open) = rest.find('{') {
        text.push_str(&rest[..open]);
        rest = &rest[open..];
        let place = rest.find('}').and_then(|close| Some((close, values.iter().find(|(name, _)| *name == &rest[1..close])?)));
        match place {
            Some((close, (_, value))) => {
                text.push_str(&value.to_string());
                rest = &rest[close + 1..];
            }
            None => {
                text.push('{');
                rest = &rest[1..];
            }
        }
    }
    text + rest
}

/// A whole number with its digits in groups, as the language writes one.
pub fn count(number: u64, cx: &App) -> String {
    grouped(number, cx.try_global::<Language>().map_or(DEFAULT, |language| &language.formats))
}

fn grouped(number: u64, tag: &str) -> String {
    let (language, region) = tag.split_once('-').unwrap_or((tag, ""));
    let mark = match language {
        "de" if region == "CH" || region == "LI" => "’",
        "es" if ["MX", "US", "PR", "GT", "HN", "NI", "PA", "PE", "SV", "DO"].contains(&region) => ",",
        "de" | "es" => ".",
        "pt" if region != "PT" => ".",
        "fr" => "\u{202f}",
        "pl" | "ru" | "sv" | "pt" => "\u{a0}",
        _ => ",",
    };
    // Four digits stay together where the language only parts longer numbers.
    let together = (language == "pl" || (language == "es" && mark == ".") || (language == "pt" && region == "PT")) && number < 10_000;
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && !together && (digits.len() - at) % 3 == 0 {
            text.push_str(mark);
        }
        text.push(digit);
    }
    text
}

/// A time of day, `at` in milliseconds since 1970, in the chosen clock and language.
pub fn time_of_day(at: u64, seconds: bool, cx: &App) -> String {
    let format = prefs::get(cx).timestamp_format;
    let tag = cx.try_global::<Language>().map_or(DEFAULT.to_string(), |language| language.formats.clone());
    let Ok(at) = jiff::Timestamp::from_millisecond(at as i64) else { return String::new() };
    clock(at.to_zoned(jiff::tz::TimeZone::system()).time(), seconds, format, &tag)
}

/// A day as `template` asks for it, in the language's own order: `EEE` is `Thu`, `MMMd` is `Dec 28` or `28 gru`.
#[cfg(target_os = "macos")]
pub fn date(at: &jiff::Zoned, template: &str, cx: &App) -> String {
    use objc2_foundation::{NSDate, NSDateFormatter, NSLocale, NSString, NSTimeZone};
    let tag = cx.try_global::<Language>().map_or(DEFAULT, |language| &language.formats);
    let formatter = NSDateFormatter::new();
    formatter.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(&NSString::from_str(tag))));
    formatter.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(at.offset().seconds() as isize)));
    formatter.setLocalizedDateFormatFromTemplate(&NSString::from_str(template));
    formatter.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(at.timestamp().as_millisecond() as f64 / 1000.)).to_string()
}

/// shortcut: English off macOS; ask the system for its formats once one of those builds ships.
#[cfg(not(target_os = "macos"))]
pub fn date(at: &jiff::Zoned, template: &str, _: &App) -> String {
    let format = match template {
        "EEE" => "%a",
        "MMMd" => "%b %-d",
        _ => "%b %-d, %Y",
    };
    at.strftime(format).to_string()
}

fn clock(time: jiff::civil::Time, seconds: bool, format: TimestampFormat, tag: &str) -> String {
    let (language, region) = tag.split_once('-').unwrap_or((tag, ""));
    let twelve = match format {
        TimestampFormat::TwelveHour => true,
        TimestampFormat::TwentyFourHour => false,
        // Where the clock on the wall reads AM and PM: English but for Britain and Ireland, and Korean.
        TimestampFormat::Locale => language == "ko" || (language == "en" && !["GB", "IE"].contains(&region)),
    };
    let tail = if seconds { format!(":{:02}", time.second()) } else { String::new() };
    if !twelve {
        let hour = if ["ja", "es", "fr"].contains(&language) { format!("{}", time.hour()) } else { format!("{:02}", time.hour()) };
        return format!("{hour}:{:02}{tail}", time.minute());
    }
    let hour = match time.hour() % 12 {
        0 => 12,
        hour => hour,
    };
    let afternoon = time.hour() >= 12;
    let digits = format!("{hour}:{:02}{tail}", time.minute());
    match language {
        "ko" => format!("{} {digits}", if afternoon { "오후" } else { "오전" }),
        "ja" => format!("{}{digits}", if afternoon { "午後" } else { "午前" }),
        "zh" => format!("{}{digits}", if afternoon { "下午" } else { "上午" }),
        _ => format!("{digits} {}", if afternoon { "PM" } else { "AM" }),
    }
}

/// A day in figures, as the chosen language writes it.
pub fn day(date: jiff::civil::Date, cx: &App) -> String {
    let tag = cx.try_global::<Language>().map_or(DEFAULT.to_string(), |language| language.formats.clone());
    figures(date, &tag)
}

fn figures(date: jiff::civil::Date, tag: &str) -> String {
    let (year, month, day) = (date.year(), date.month(), date.day());
    match tag {
        "en-US" | "en" => format!("{month}/{day}/{year}"),
        "en-CA" => format!("{year}-{month:02}-{day:02}"),
        _ => match tag.split('-').next().unwrap_or_default() {
            "en" | "fr" | "pt" => format!("{day:02}/{month:02}/{year}"),
            "es" => format!("{day}/{month}/{year}"),
            "de" => format!("{day}.{month}.{year}"),
            "pl" => format!("{day}.{month:02}.{year}"),
            "ru" => format!("{day:02}.{month:02}.{year}"),
            "sv" => format!("{year}-{month:02}-{day:02}"),
            "ko" => format!("{year}. {month}. {day}."),
            "ja" | "zh" => format!("{year}/{month}/{day}"),
            _ => format!("{month}/{day}/{year}"),
        },
    }
}

/// Speaks the message catalog's language to the host's own texts, such as the application menu.
pub fn tell_host(cx: &App) {
    let app = crate::host::app(cx);
    let locale = cx.global::<Language>().locale.clone();
    task::spawn_blocking(move || {
        if let Err(error) = ade_host::desktop::desktop_menu_locale(app, locale) {
            eprintln!("ade: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use ade_core::store::Language::{English, Polish};
    use jiff::civil::time;

    use super::*;

    #[test]
    fn a_day_reads_as_the_language_writes_it() {
        let of = |tag| figures(jiff::civil::date(2026, 3, 7), tag);
        assert_eq!([of("en-US"), of("en-GB"), of("pl"), of("de-DE"), of("ja")], ["3/7/2026", "07/03/2026", "7.03.2026", "7.3.2026", "2026/3/7"]);
    }

    #[test]
    fn a_whole_number_is_grouped_as_the_language_groups_it() {
        for (tag, thousand, many) in
            [("en-US", "1,234", "1,234,567"), ("de", "1.234", "1.234.567"), ("pl-PL", "1234", "1\u{a0}234\u{a0}567"), ("fr", "1\u{202f}234", "1\u{202f}234\u{202f}567"), ("ja", "1,234", "1,234,567")]
        {
            assert_eq!((grouped(1234, tag).as_str(), grouped(1_234_567, tag).as_str(), grouped(12, tag).as_str()), (thousand, many, "12"), "{tag}");
        }
        assert_eq!(grouped(12_345, "pl"), "12\u{a0}345");
    }

    #[test]
    fn a_device_choice_wins_over_the_settings_and_the_system_is_asked_only_when_chosen() {
        let system = vec!["zh-TW".to_string(), "pl_PL".into()];
        assert_eq!(resolve(None, English, &system), ("en".into(), "en", "en".into()));
        assert_eq!(resolve(None, Polish, &system), ("pl".into(), "pl", "pl".into()));
        assert_eq!(resolve(Some("de"), Polish, &system), ("de".into(), "de", "de".into()));
        assert_eq!(resolve(Some(SYSTEM), English, &system), (SYSTEM.into(), "pl", "pl-PL".into()));
        assert_eq!(resolve(Some("tlh"), English, &[]), ("tlh".into(), "en", "en".into()));
        assert_eq!([matching("pt-BR"), matching("pt-PT"), matching("zh-Hans-CN"), matching("zh-HK"), matching("de-u-nu-latn")], [Some("pt-BR"), None, Some("zh"), None, Some("de")]);
    }

    #[test]
    fn a_value_takes_its_place_and_an_unknown_place_stays() {
        assert_eq!(interpolate("{count} of {total} in {folder}", &[("count", &2), ("folder", &"~/x")]), "2 of {total} in ~/x");
        assert_eq!(interpolate("{ {count}", &[("count", &1)]), "{ 1");
    }

    #[test]
    fn every_catalog_parses_and_keeps_the_places_of_its_messages() {
        let places = |text: &str| {
            let mut found: Vec<String> = text.split('{').skip(1).filter_map(|rest| rest.split_once('}')).map(|(name, _)| name.to_string()).collect();
            found.sort();
            found.dedup();
            found
        };
        for (code, _) in LANGUAGES.iter().skip(1) {
            let catalog = catalog(code);
            assert!(catalog.len() > 100, "{code}");
            for (source, text) in catalog.iter().filter(|(source, text)| !source.starts_with('_') && !text.is_empty()) {
                assert_eq!(places(source), places(text), "{code}: {source}");
            }
        }
    }

    #[test]
    fn a_time_reads_as_the_clock_and_language_have_it() {
        let at = time(15, 5, 9, 0);
        assert_eq!(clock(at, false, TimestampFormat::Locale, "en-US"), "3:05 PM");
        assert_eq!(clock(at, true, TimestampFormat::Locale, "pl"), "15:05:09");
        assert_eq!(clock(at, false, TimestampFormat::Locale, "en-GB"), "15:05");
        assert_eq!(clock(time(0, 5, 0, 0), false, TimestampFormat::TwelveHour, "pl"), "12:05 AM");
        assert_eq!(clock(at, false, TimestampFormat::TwentyFourHour, "en-US"), "15:05");
        assert_eq!(clock(at, false, TimestampFormat::Locale, "ko-KR"), "오후 3:05");
    }
}
