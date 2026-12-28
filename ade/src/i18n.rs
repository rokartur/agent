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
    /// What `Settings.language` says.
    settings: ade_core::store::Language,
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
        let now = cx.global_mut::<Language>();
        (now.chosen, now.settings) = (chosen, settings);
        return;
    }
    rust_i18n::set_locale(locale);
    cx.set_global(Language { chosen, locale: locale.into(), formats, settings, catalog: Rc::new(catalog(locale)) });
    cx.refresh_windows();
}

/// The window is in front again: the system's language may be another by now.
pub fn returned(cx: &mut App) {
    let Some(now) = cx.try_global::<Language>() else { return };
    let (settings, before) = (now.settings, now.locale.clone());
    install(settings, cx);
    if cx.global::<Language>().locale != before {
        tell_host(cx);
    }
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

#[cfg(windows)]
pub fn system_languages() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut length) = (0, 0);
    // SAFETY: without room the call says how much it needs, and gets just that then.
    let names = unsafe {
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length);
        let mut names = vec![0; length as usize];
        let room = windows::core::PWSTR(names.as_mut_ptr());
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(room), &mut length).map(|()| names).unwrap_or_default()
    };
    // Each ends with a zero, and the list with one more.
    names.split(|unit| *unit == 0).filter(|name| !name.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn system_languages() -> Vec<String> {
    let set = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    preferred(set("LANGUAGE"), locale)
}

/// `LANGUAGE` lists languages in order and counts for nothing without a locale, as in gettext.
#[cfg(any(not(any(target_os = "macos", windows)), test))]
fn preferred(list: Option<String>, locale: Option<String>) -> Vec<String> {
    let plain = |tag: &str| tag.split(['.', '@']).next().unwrap_or_default().to_string();
    let Some(locale) = locale.map(|locale| plain(&locale)).filter(|locale| locale != "C" && locale != "POSIX") else { return Vec::new() };
    list.iter().flat_map(|list| list.split(':')).map(plain).chain([locale]).filter(|tag| !tag.is_empty()).collect()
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
        if at > 0 && !together && (digits.len() - at).is_multiple_of(3) {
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

/// The tag dates and times are written by.
pub fn formats(cx: &App) -> String {
    cx.try_global::<Language>().map_or(DEFAULT.into(), |language| language.formats.clone())
}

/// The system's own region and forms when it speaks the language of `tag`, as Chromium's date fields take them: a tag, and
/// how it writes 22 November 3333 and 13:44.
#[cfg(target_os = "macos")]
pub fn system_forms(tag: &str) -> Option<(String, [String; 2])> {
    use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle, NSLocale, NSTimeZone};
    let locale = NSLocale::currentLocale();
    let own = regional(&locale.localeIdentifier().to_string());
    if own.split('-').next() != tag.split('-').next() {
        return None;
    }
    let formatter = NSDateFormatter::new();
    formatter.setLocale(Some(&locale));
    formatter.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    let at = jiff::civil::date(3333, 11, 22).at(13, 44, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).ok()?;
    let at = NSDate::dateWithTimeIntervalSince1970(at.timestamp().as_second() as f64);
    let forms = [(NSDateFormatterStyle::ShortStyle, NSDateFormatterStyle::NoStyle), (NSDateFormatterStyle::NoStyle, NSDateFormatterStyle::ShortStyle)].map(|(date, time)| {
        formatter.setDateStyle(date);
        formatter.setTimeStyle(time);
        formatter.stringFromDate(&at).to_string().replace('\u{202f}', " ")
    });
    Some((own, forms))
}

#[cfg(not(target_os = "macos"))]
pub fn system_forms(_: &str) -> Option<(String, [String; 2])> {
    None
}

/// The language and the region of an identifier of macOS, whose region may be another one's: `en_US@rg=plzzzz` is `en-PL`.
#[cfg(any(target_os = "macos", test))]
fn regional(identifier: &str) -> String {
    let (plain, keywords) = identifier.split_once('@').unwrap_or((identifier, ""));
    let language = plain.split(['_', '-']).next().unwrap_or_default();
    let chosen = keywords.split(';').find_map(|keyword| keyword.strip_prefix("rg=")).and_then(|region| region.get(..2)).map(str::to_uppercase);
    match chosen.or_else(|| plain.split(['_', '-']).skip(1).find(|part| part.len() == 2).map(String::from)) {
        Some(region) => format!("{language}-{region}"),
        None => language.into(),
    }
}

/// `time` as the language writes it, whatever clock is chosen for the app.
pub fn locale_clock(time: jiff::civil::Time, tag: &str) -> String {
    clock(time, false, TimestampFormat::Locale, tag)
}

/// The name of a half of the day.
pub fn half(afternoon: bool, tag: &str) -> &'static str {
    match (tag.split('-').next().unwrap_or_default(), afternoon) {
        ("ko", false) => "오전",
        ("ko", true) => "오후",
        ("ja", false) => "午前",
        ("ja", true) => "午後",
        ("zh", false) => "上午",
        ("zh", true) => "下午",
        (_, false) => "AM",
        (_, true) => "PM",
    }
}

/// Whether a week starts on Sunday where the language is spoken, as CLDR says; else on Monday, or Saturday.
pub fn first_weekday(tag: &str) -> jiff::civil::Weekday {
    use jiff::civil::Weekday;
    let region = tag.split('-').skip(1).find(|part| part.len() == 2).unwrap_or(match tag.split('-').next().unwrap_or_default() {
        "en" => "US",
        "ja" => "JP",
        "ko" => "KR",
        "pt" => "BR",
        _ => "",
    });
    const SUNDAY: &str = "AG AS BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE KH KR LA MH MM MO MT MX MZ NI NP PA PE PH PK PR PT PY SA SV TH TT TW UM US VE VI WS YE ZA ZW";
    const SATURDAY: &str = "AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY";
    let among = |list: &str| list.split(' ').any(|each| each == region);
    match () {
        () if among(SUNDAY) => Weekday::Sunday,
        () if among(SATURDAY) => Weekday::Saturday,
        () => Weekday::Monday,
    }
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

#[cfg(not(target_os = "macos"))]
pub fn date(at: &jiff::Zoned, template: &str, cx: &App) -> String {
    written(at.date(), template, cx.try_global::<Language>().map_or(DEFAULT, |language| &language.formats))
}

/// `date` in the forms the languages of `LANGUAGES` have in CLDR, where no system call writes them.
#[cfg(any(not(target_os = "macos"), test))]
fn written(date: jiff::civil::Date, template: &str, tag: &str) -> String {
    let (language, region) = tag.split_once('-').unwrap_or((tag, ""));
    let (weekdays, months) = match language {
        "de" => ("So. Mo. Di. Mi. Do. Fr. Sa.", "Jan. Feb. März Apr. Mai Juni Juli Aug. Sept. Okt. Nov. Dez."),
        "es" => ("dom lun mar mié jue vie sáb", "ene feb mar abr may jun jul ago sept oct nov dic"),
        "fr" => ("dim. lun. mar. mer. jeu. ven. sam.", "janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc."),
        "ja" => ("日 月 火 水 木 金 土", ""),
        "ko" => ("일 월 화 수 목 금 토", ""),
        "pl" => ("niedz. pon. wt. śr. czw. pt. sob.", "sty lut mar kwi maj cze lip sie wrz paź lis gru"),
        "pt" => ("dom. seg. ter. qua. qui. sex. sáb.", "jan. fev. mar. abr. mai. jun. jul. ago. set. out. nov. dez."),
        "ru" => ("вс пн вт ср чт пт сб", "янв. февр. мар. апр. мая июн. июл. авг. сент. окт. нояб. дек."),
        "sv" => ("sön mån tis ons tors fre lör", "jan. feb. mars apr. maj juni juli aug. sep. okt. nov. dec."),
        "zh" => ("周日 周一 周二 周三 周四 周五 周六", ""),
        _ => ("Sun Mon Tue Wed Thu Fri Sat", if region == "GB" { "Jan Feb Mar Apr May Jun Jul Aug Sept Oct Nov Dec" } else { "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec" }),
    };
    let nth = |list: &'static str, at: i8| list.split(' ').nth(at as usize).unwrap_or_default();
    let (year, month, day) = (date.year(), nth(months, date.month() - 1), date.day());
    let weekday = nth(weekdays, date.weekday().to_sunday_zero_offset());
    if template == "EEEEE" {
        return if ["zh", "ja", "ko"].contains(&language) { weekday.chars().last() } else { weekday.chars().next().map(|first| first.to_uppercase().next().unwrap_or(first)) }
            .map(String::from)
            .unwrap_or_default();
    }
    if template == "MMM" || template == "yMMMM" {
        let month = if month.is_empty() { format!("{}{}", date.month(), if language == "ko" { "월" } else { "月" }) } else { month.into() };
        return match language {
            _ if template == "MMM" => month,
            "ja" | "zh" => format!("{year}年{month}"),
            "ko" => format!("{year}년 {month}"),
            _ => format!("{month} {year}"),
        };
    }
    if template == "EEE" {
        // Alone it has no point in German.
        return if language == "de" { weekday.trim_end_matches('.') } else { weekday }.into();
    }
    let american = language == "en" && !["GB", "IE", "AU", "NZ", "IN", "ZA"].contains(&region);
    let near = match language {
        "ja" | "zh" => format!("{}月{day}日", date.month()),
        "ko" => format!("{}월 {day}일", date.month()),
        "de" => format!("{day}. {month}"),
        "pt" => format!("{day} de {month}"),
        _ if american => format!("{month} {day}"),
        _ => format!("{day} {month}"),
    };
    match (template, language) {
        ("yMMMd", "ja" | "zh") => format!("{year}年{near}"),
        ("yMMMd", "ko") => format!("{year}년 {near}"),
        ("yMMMd", "pt") => format!("{near} de {year}"),
        ("yMMMd", "ru") => format!("{near} {year} г."),
        ("yMMMd", _) if american => format!("{near}, {year}"),
        ("yMMMd", _) => format!("{near} {year}"),
        ("EEEMMMd", "ja") => format!("{near}({weekday})"),
        ("EEEMMMd", "ko") => format!("{near} ({weekday})"),
        ("EEEMMMd", "zh") => format!("{near}{weekday}"),
        ("EEEMMMd", "fr" | "sv") => format!("{weekday} {near}"),
        ("EEEMMMd", "en") if region == "GB" => format!("{weekday} {near}"),
        ("EEEMMMd", _) => format!("{weekday}, {near}"),
        _ => near,
    }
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
    let half = half(afternoon, tag);
    match language {
        "ko" => format!("{half} {digits}"),
        "ja" | "zh" => format!("{half}{digits}"),
        _ => format!("{digits} {half}"),
    }
}

/// A day in figures, as the chosen language writes it.
pub fn day(date: jiff::civil::Date, cx: &App) -> String {
    let tag = cx.try_global::<Language>().map_or(DEFAULT.to_string(), |language| language.formats.clone());
    figures(date, &tag)
}

pub fn figures(date: jiff::civil::Date, tag: &str) -> String {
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

    /// What `Intl.DateTimeFormat` said in the web interface, by CLDR 49. macOS has forms of its own for some.
    #[test]
    fn days_read_as_each_language_writes_them() {
        for (tag, month, said) in [
            ("en-US", 9, ["Sat", "Sep 19", "Sep 19, 2026", "Sat, Sep 19"]),
            ("en-GB", 3, ["Sat", "7 Mar", "7 Mar 2026", "Sat 7 Mar"]),
            ("en-GB", 9, ["Sat", "19 Sept", "19 Sept 2026", "Sat 19 Sept"]),
            ("de", 3, ["Sa", "7. März", "7. März 2026", "Sa., 7. März"]),
            ("de", 9, ["Sa", "19. Sept.", "19. Sept. 2026", "Sa., 19. Sept."]),
            ("es", 9, ["sáb", "19 sept", "19 sept 2026", "sáb, 19 sept"]),
            ("fr", 9, ["sam.", "19 sept.", "19 sept. 2026", "sam. 19 sept."]),
            ("ja", 9, ["土", "9月19日", "2026年9月19日", "9月19日(土)"]),
            ("ko", 9, ["토", "9월 19일", "2026년 9월 19일", "9월 19일 (토)"]),
            ("pl", 9, ["sob.", "19 wrz", "19 wrz 2026", "sob., 19 wrz"]),
            ("pt-BR", 9, ["sáb.", "19 de set.", "19 de set. de 2026", "sáb., 19 de set."]),
            ("ru", 3, ["сб", "7 мар.", "7 мар. 2026 г.", "сб, 7 мар."]),
            ("ru", 9, ["сб", "19 сент.", "19 сент. 2026 г.", "сб, 19 сент."]),
            ("sv", 9, ["lör", "19 sep.", "19 sep. 2026", "lör 19 sep."]),
            ("zh", 9, ["周六", "9月19日", "2026年9月19日", "9月19日周六"]),
        ] {
            let day = jiff::civil::date(2026, month, 1 + 2 * month);
            assert_eq!(["EEE", "MMMd", "yMMMd", "EEEMMMd"].map(|template| written(day, template, tag)), said, "{tag}");
        }
    }

    #[test]
    fn a_region_of_its_own_goes_before_the_languages() {
        let of = ["en_US@rg=plzzzz", "en_PL", "zh-Hans_CN", "pl", "de_DE@calendar=gregorian"].map(regional);
        assert_eq!(of, ["en-PL", "en-PL", "zh-CN", "pl", "de-DE"]);
    }

    #[test]
    fn the_environment_lists_languages_in_order() {
        let of = |list: Option<&str>, locale: Option<&str>| preferred(list.map(Into::into), locale.map(Into::into));
        assert_eq!(of(Some("pl:de_DE.UTF-8"), Some("en_US.UTF-8")), ["pl", "de_DE", "en_US"]);
        assert_eq!(of(None, Some("ca_ES@valencia")), ["ca_ES"]);
        assert!(of(Some("pl"), Some("C.UTF-8")).is_empty() && of(Some("pl"), None).is_empty());
    }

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
