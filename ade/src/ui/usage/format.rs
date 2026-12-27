//! Numbers and dates as `Intl` wrote them in the web page, in the tag `i18n` formats with. The engine has no such
//! library, so this holds the forms the interface uses for the languages it speaks; any other tag reads as American
//! English.

use gpui_kit::App;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// One language's forms. In the dates `d` is the day, `D` with two digits, `m` and `P` the same of the month's number,
/// `M` the month's short name, `E` the weekday's, `y` the year and `h` the hour in its own form.
struct Forms {
    tag: &'static str,
    group: &'static str,
    decimal: &'static str,
    /// A number is grouped from this many digits before the first separator.
    grouped_from: usize,
    dollars: (&'static str, &'static str),
    percent: &'static str,
    /// The powers of ten a short number counts in, the smallest first.
    units: &'static [(f64, &'static str)],
    months: [&'static str; 12],
    /// From Monday.
    days: [&'static str; 7],
    day: &'static str,
    weekday: &'static str,
    hour_of_day: &'static str,
    numeric: &'static str,
    /// Of the hour alone.
    hour: &'static str,
    date: &'static str,
    /// Between the date and the time.
    then: &'static str,
}

const EN: Forms = Forms {
    tag: "en",
    group: ",",
    decimal: ".",
    grouped_from: 1,
    dollars: ("$", ""),
    percent: "%",
    units: &[(1e3, "K"), (1e6, "M"), (1e9, "B"), (1e12, "T")],
    months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    days: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    day: "M d",
    weekday: "E, M d",
    hour_of_day: "M d, h",
    numeric: "m/d",
    hour: "",
    date: "m/d/y",
    then: ", ",
};

const FORMS: [Forms; 11] = [
    EN,
    Forms {
        tag: "de",
        group: ".",
        decimal: ",",
        dollars: ("", "\u{a0}$"),
        percent: "\u{a0}%",
        units: &[(1e6, "\u{a0}Mio."), (1e9, "\u{a0}Mrd."), (1e12, "\u{a0}Bio.")],
        months: ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
        days: ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."],
        day: "d. M",
        weekday: "E, d. M",
        hour_of_day: "d. M, h",
        numeric: "d.m.",
        hour: " Uhr",
        date: "d.m.y",
        ..EN
    },
    Forms {
        tag: "es",
        group: ".",
        decimal: ",",
        grouped_from: 2,
        dollars: ("", "\u{a0}US$"),
        percent: "\u{a0}%",
        units: &[(1e3, "\u{a0}mil"), (1e6, "\u{a0}M"), (1e12, "\u{a0}B")],
        months: ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
        days: ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
        day: "d M",
        weekday: "E, d M",
        hour_of_day: "d M, h",
        numeric: "d/m",
        date: "d/m/y",
        ..EN
    },
    Forms {
        tag: "fr",
        group: "\u{202f}",
        decimal: ",",
        dollars: ("", "\u{a0}$US"),
        percent: "\u{202f}%",
        units: &[(1e3, "\u{a0}k"), (1e6, "\u{a0}M"), (1e9, "\u{a0}Md"), (1e12, "\u{a0}Bn")],
        months: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
        days: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
        day: "d M",
        weekday: "E d M",
        hour_of_day: "d M, h",
        numeric: "D/P",
        hour: " h",
        date: "D/P/y",
        then: " ",
        ..EN
    },
    Forms {
        tag: "ja",
        units: &[(1e4, "万"), (1e8, "億"), (1e12, "兆")],
        months: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        days: ["月", "火", "水", "木", "金", "土", "日"],
        day: "Md日",
        weekday: "Md日(E)",
        hour_of_day: "Md日 h",
        hour: "時",
        date: "y/m/d",
        then: " ",
        ..EN
    },
    Forms {
        tag: "ko",
        dollars: ("US$", ""),
        units: &[(1e3, "천"), (1e4, "만"), (1e8, "억"), (1e12, "조")],
        months: ["1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월"],
        days: ["월", "화", "수", "목", "금", "토", "일"],
        day: "M d일",
        weekday: "M d일 (E)",
        hour_of_day: "M d일 h",
        numeric: "m. d.",
        hour: "시",
        date: "y. m. d.",
        then: " ",
        ..EN
    },
    Forms {
        tag: "pl",
        group: "\u{a0}",
        decimal: ",",
        grouped_from: 2,
        dollars: ("", "\u{a0}USD"),
        units: &[(1e3, "\u{a0}tys."), (1e6, "\u{a0}mln"), (1e9, "\u{a0}mld"), (1e12, "\u{a0}bln")],
        months: ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"],
        days: ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."],
        day: "d M",
        weekday: "E, d M",
        hour_of_day: "d M, h",
        numeric: "d.P",
        date: "d.P.y",
        ..EN
    },
    Forms {
        tag: "pt",
        group: ".",
        decimal: ",",
        dollars: ("US$\u{a0}", ""),
        units: &[(1e3, "\u{a0}mil"), (1e6, "\u{a0}mi"), (1e9, "\u{a0}bi"), (1e12, "\u{a0}tri")],
        months: ["jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.", "dez."],
        days: ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
        day: "d de M",
        weekday: "E, d de M",
        hour_of_day: "d de M, h",
        numeric: "D/P",
        hour: "h",
        date: "D/P/y",
        ..EN
    },
    Forms {
        tag: "ru",
        group: "\u{a0}",
        decimal: ",",
        dollars: ("", "\u{a0}$"),
        percent: "\u{a0}%",
        units: &[(1e3, "\u{a0}тыс."), (1e6, "\u{a0}млн"), (1e9, "\u{a0}млрд"), (1e12, "\u{a0}трлн")],
        months: ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."],
        days: ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
        day: "d M",
        weekday: "E, d M",
        hour_of_day: "d M, h",
        numeric: "D.P",
        date: "D.P.y",
        ..EN
    },
    Forms {
        tag: "sv",
        group: "\u{a0}",
        decimal: ",",
        dollars: ("", "\u{a0}US$"),
        percent: "\u{a0}%",
        units: &[(1e3, "\u{a0}tn"), (1e6, "\u{a0}mn"), (1e9, "\u{a0}md"), (1e12, "\u{a0}bn")],
        months: ["jan.", "feb.", "mars", "apr.", "maj", "juni", "juli", "aug.", "sep.", "okt.", "nov.", "dec."],
        days: ["mån", "tis", "ons", "tors", "fre", "lör", "sön"],
        day: "d M",
        weekday: "E d M",
        hour_of_day: "d M h",
        numeric: "d/m",
        date: "y-P-D",
        then: " ",
        ..EN
    },
    Forms {
        tag: "zh",
        dollars: ("US$", ""),
        units: &[(1e4, "万"), (1e8, "亿"), (1e12, "万亿")],
        months: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        days: ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
        day: "Md日",
        weekday: "Md日E",
        hour_of_day: "Md日 h",
        hour: "时",
        date: "y/m/d",
        then: " ",
        ..EN
    },
];

/// The tag numbers and dates are written for.
pub fn tag(cx: &App) -> String {
    cx.try_global::<crate::i18n::Language>().map_or_else(|| "en".into(), |language| language.formats.clone())
}

fn forms(tag: &str) -> &'static Forms {
    let language = tag.split('-').next().unwrap_or_default();
    FORMS.iter().find(|forms| forms.tag == language).unwrap_or(&FORMS[0])
}

/// `value` with at most `most` and at least `least` digits after the point, in groups of three.
pub fn number(value: f64, least: usize, most: usize, tag: &str) -> String {
    digits(value, least, most, forms(tag).grouped_from, tag)
}

/// `value` with exactly `places` decimals, its thousands not grouped.
pub fn fixed(value: f64, places: usize, tag: &str) -> String {
    digits(value, places, places, 100, tag)
}

fn digits(value: f64, least: usize, most: usize, grouped_from: usize, tag: &str) -> String {
    let forms = forms(tag);
    let scale = 10f64.powi(most as i32);
    let written = format!("{:.most$}", (value.abs() * scale).round() / scale);
    let (whole, rest) = written.split_once('.').unwrap_or((&written, ""));
    let rest = &rest[..rest.trim_end_matches('0').len().max(least)];
    let mut text = String::new();
    if value < 0. && written.bytes().any(|digit| (b'1'..=b'9').contains(&digit)) {
        text.push('-');
    }
    let groups = whole.len() >= 3 + grouped_from;
    for (index, digit) in whole.char_indices() {
        if groups && index > 0 && (whole.len() - index).is_multiple_of(3) {
            text.push_str(forms.group);
        }
        text.push(digit);
    }
    if !rest.is_empty() {
        text.push_str(forms.decimal);
        text.push_str(rest);
    }
    text
}

pub fn count(value: f64, tag: &str) -> String {
    number(value, 0, 3, tag)
}

pub fn usd(value: f64, tag: &str) -> String {
    let (before, after) = forms(tag).dollars;
    if value > 0. && value < 0.01 {
        return "<$0.01".into();
    }
    let sign = if value < 0. { "-" } else { "" };
    format!("{sign}{before}{}{after}", number(value.abs(), 2, 2, tag))
}

/// A short number, 14.3K, with at most `most` digits after the point.
pub fn compact(value: f64, most: usize, tag: &str) -> String {
    let units = forms(tag).units;
    let scale = 10f64.powi(most as i32);
    let round = |value: f64| (value * scale).round() / scale;
    let mut at = units.iter().rposition(|(unit, _)| value.abs() >= *unit);
    // 999,960 is a million once it is rounded.
    if let Some(next) = units.get(at.map_or(0, |at| at + 1)) {
        let now = at.map_or(1., |at| units[at].0);
        if round(value.abs() / now) * now >= next.0 {
            at = Some(at.map_or(0, |at| at + 1));
        }
    }
    let (unit, name) = at.map_or((1., ""), |at| units[at]);
    // A short number has a separator only from five digits.
    format!("{}{name}", digits(value / unit, 0, most, 2, tag))
}

pub fn tokens(value: u64, tag: &str) -> String {
    compact(value as f64, if value < 1000 { 0 } else { 1 }, tag)
}

/// `share` of 1 with at most `most` digits after the point.
pub fn percent(share: f64, most: usize, tag: &str) -> String {
    format!("{}{}", number(share * 100., 0, most, tag), forms(tag).percent)
}

/// A share of 1 in whole percent, never 0 for something.
pub fn share(share: f64, tag: &str) -> String {
    if share > 0. && share < 0.01 { "<1%".into() } else { percent(share, 0, tag) }
}

fn zoned(at: i64, zone: &TimeZone) -> Zoned {
    Timestamp::from_millisecond(at).unwrap_or_default().to_zoned(zone.clone())
}

/// The hour with `tail`, the minutes and seconds or the language's word for an hour.
fn hour(at: &Zoned, tail: &str, tag: &str) -> String {
    let (hour, twelve) = (at.hour(), if at.hour() % 12 == 0 { 12 } else { at.hour() % 12 });
    match forms(tag).tag {
        "en" if !tag.ends_with("-GB") => format!("{twelve}{tail}\u{202f}{}", if hour < 12 { "AM" } else { "PM" }),
        "ko" => format!("{} {twelve}{tail}", if hour < 12 { "오전" } else { "오후" }),
        "ja" | "es" => format!("{hour}{tail}"),
        _ => format!("{hour:02}{tail}"),
    }
}

fn write(at: &Zoned, pattern: &str, tag: &str) -> String {
    let forms = forms(tag);
    let mut text = String::new();
    // "de" between a day and a month is a word.
    for (index, word) in pattern.split(" de ").enumerate() {
        if index > 0 {
            text.push_str(" de ");
        }
        for letter in word.chars() {
            match letter {
                'd' => text.push_str(&at.day().to_string()),
                'D' => text.push_str(&format!("{:02}", at.day())),
                'm' => text.push_str(&at.month().to_string()),
                'P' => text.push_str(&format!("{:02}", at.month())),
                'M' => text.push_str(forms.months[at.month() as usize - 1]),
                'E' => text.push_str(forms.days[at.weekday().to_monday_zero_offset() as usize]),
                'y' => text.push_str(&at.year().to_string()),
                'h' => text.push_str(&hour(at, forms.hour, tag)),
                other => text.push(other),
            }
        }
    }
    text
}

/// "Jan 5"
pub fn day(at: i64, zone: &TimeZone, tag: &str) -> String {
    write(&zoned(at, zone), forms(tag).day, tag)
}

/// "Mon, Jan 5"
pub fn weekday(at: i64, zone: &TimeZone, tag: &str) -> String {
    write(&zoned(at, zone), forms(tag).weekday, tag)
}

/// "Jan 5, 3 PM"
pub fn hour_of_day(at: i64, zone: &TimeZone, tag: &str) -> String {
    write(&zoned(at, zone), forms(tag).hour_of_day, tag)
}

/// "3 PM"
pub fn hour_alone(at: i64, zone: &TimeZone, tag: &str) -> String {
    hour(&zoned(at, zone), forms(tag).hour, tag)
}

/// "1/5"
pub fn numeric(at: i64, zone: &TimeZone, tag: &str) -> String {
    write(&zoned(at, zone), forms(tag).numeric, tag)
}

/// "1/5/2027"
pub fn date(at: i64, zone: &TimeZone, tag: &str) -> String {
    write(&zoned(at, zone), forms(tag).date, tag)
}

/// `toLocaleString()`: "1/5/2027, 3:04:05 PM".
pub fn date_time(at: i64, cx: &App) -> String {
    let (tag, zone) = (tag(cx), TimeZone::system());
    let now = zoned(at, &zone);
    let time = hour(&now, &format!(":{:02}:{:02}", now.minute(), now.second()), &tag);
    format!("{}{}{time}", date(at, &zone, &tag), forms(&tag).then)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_and_shorten_as_each_language_does() {
        assert_eq!([usd(0., "en-US"), usd(0.004, "en"), usd(1234.5, "en"), usd(1234.5, "pl")], ["$0.00", "<$0.01", "$1,234.50", "1234,50\u{a0}USD"]);
        assert_eq!([usd(12345.5, "de"), usd(-2., "en"), usd(3., "pt-BR")], ["12.345,50\u{a0}$", "-$2.00", "US$\u{a0}3,00"]);
        assert_eq!([tokens(950, "en-US"), tokens(14_300, "en"), tokens(1_200_000, "en"), tokens(999_960, "en"), tokens(4_000, "en")], ["950", "14.3K", "1.2M", "1M", "4K"]);
        assert_eq!([tokens(1_234, "de"), tokens(12_345, "de"), tokens(1_234, "pl"), tokens(12_300, "ja")], ["1234", "12.345", "1,2\u{a0}tys.", "1.2万"]);
        assert_eq!([share(0.004, "en"), share(0.5, "en"), percent(0.1644, 1, "en"), share(0.5, "de")], ["<1%", "50%", "16.4%", "50\u{a0}%"]);
        assert_eq!([count(1_234_567., "en"), count(1234., "es"), count(12_345., "es")], ["1,234,567", "1234", "12.345"]);
    }

    #[test]
    fn dates_are_in_the_languages_own_order() {
        let at = "2027-01-05T15:04:05Z".parse::<Timestamp>().unwrap().as_millisecond();
        let all = |tag| [day(at, &TimeZone::UTC, tag), weekday(at, &TimeZone::UTC, tag), hour_of_day(at, &TimeZone::UTC, tag), numeric(at, &TimeZone::UTC, tag), date(at, &TimeZone::UTC, tag)];
        assert_eq!(all("en-US"), ["Jan 5", "Tue, Jan 5", "Jan 5, 3\u{202f}PM", "1/5", "1/5/2027"]);
        assert_eq!(all("pl-PL"), ["5 sty", "wt., 5 sty", "5 sty, 15", "5.01", "5.01.2027"]);
        assert_eq!(all("pt-BR"), ["5 de jan.", "ter., 5 de jan.", "5 de jan., 15h", "05/01", "05/01/2027"]);
        assert_eq!(all("ko"), ["1월 5일", "1월 5일 (화)", "1월 5일 오후 3시", "1. 5.", "2027. 1. 5."]);
    }
}
