//! Text as Blink sets it, where the engine does it otherwise: the places a line breaks at, even lines for `text-wrap`,
//! baselines and letter spacing.

use std::ops::Range;

use gpui_kit::{Font, Hsla, Pixels, Point, ShapedLine, TextRun, Window, point, px};
use icu_segmenter::LineSegmenter;

/// `text-wrap-style`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Even {
    #[default]
    Auto,
    /// No short word alone on the last line.
    Pretty,
    Balance,
}

/// Blink's pairs of ASCII, unlike Unicode's: a path does not break after its slash, an address does before a bracket.
fn ascii(before: Option<char>, last: char, next: char) -> bool {
    match (last, next) {
        // A minus and its number stay together, `ABCD-1234` does not.
        ('-', '0'..='9') => before.is_some_and(|before| before.is_ascii_alphanumeric()),
        ('$' | '\'' | '(' | '/' | '0'..='9' | '<' | '@' | 'A'..='Z' | '[' | '^'..='`' | 'a'..='z' | '{', _) => false,
        (_, '!' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}') | ('-', '$') | ('?', '"' | '\'') => false,
        (_, '(' | '<' | '[' | '{') | ('-' | '?', _) => true,
        _ => false,
    }
}

/// The places after which a line may end, the text's own end last.
pub fn breaks(text: &str) -> Vec<usize> {
    let mut places = Vec::new();
    let mut unicode = None;
    let (mut before, mut last) = (None, None);
    for (at, next) in text.char_indices() {
        let blank = |char: char| matches!(char, ' ' | '\t' | '\n');
        let breaks = match last {
            None => false,
            Some(_) if blank(next) => false,
            Some(last) if blank(last) => true,
            Some(last) if last.is_ascii() && next.is_ascii() => ascii(before, last, next),
            Some(last) if last == '’' && next.is_ascii() || last.is_ascii() && next == '’' => false,
            Some(_) => {
                let known = unicode.get_or_insert_with(|| LineSegmenter::new_for_non_complex_scripts(Default::default()).segment_str(text).collect::<Vec<_>>());
                known.binary_search(&at).is_ok()
            }
        };
        if breaks {
            places.push(at);
        }
        (before, last) = (last, Some(next));
    }
    places.push(text.len());
    places
}

/// Blink's limits: a longer paragraph is not balanced, and of any other only its end is made even.
const BALANCED: usize = 6;
const PRETTY: usize = 4;

/// Moves the ends of `lines`, filled one after another, so that they are as even as `style` wants them. `width` measures
/// a stretch of the text with its last blanks or without, `size` is the text's.
pub fn even(lines: &mut [Range<usize>], places: &[usize], room: f32, size: f32, style: Even, width: impl Fn(Range<usize>, bool) -> f32) {
    let first = match style {
        Even::Auto => return,
        Even::Pretty => lines.len().saturating_sub(PRETTY),
        Even::Balance if lines.len() > BALANCED => return,
        Even::Balance => 0,
    };
    let lines = &mut lines[first..];
    let [_, .., last] = &*lines else { return };
    let start = lines[0].start;
    let end = last.end;
    if style == Even::Pretty && (width(last.clone(), false) >= room / 3. || places.iter().any(|at| last.contains(at) && *at > last.start)) {
        return;
    }
    let places: Vec<usize> = std::iter::once(start).chain(places.iter().copied().filter(|at| *at > start && *at < end)).chain([end]).collect();
    match scored(&places, room, size, style, &width) {
        Some(ends) if ends.len() == lines.len() => set(lines, &ends),
        _ if style == Even::Balance => {
            // The narrowest room that needs no more lines.
            let sum: f32 = lines.iter().map(|line| width(line.clone(), false)).sum();
            let (mut least, mut most) = (sum / lines.len() as f32 * 0.8, room);
            while least + 1. < most {
                let middle = (least + most) / 2.;
                match filled(&places, middle, &width) {
                    ends if ends.len() <= lines.len() => most = middle,
                    _ => least = middle,
                }
            }
            let ends = filled(&places, most, &width);
            if ends.len() == lines.len() {
                set(lines, &ends);
            }
        }
        _ => {}
    }
}

fn set(lines: &mut [Range<usize>], ends: &[usize]) {
    let mut start = lines[0].start;
    for (line, end) in lines.iter_mut().zip(ends) {
        *line = start..*end;
        start = *end;
    }
}

fn filled(places: &[usize], room: f32, width: &impl Fn(Range<usize>, bool) -> f32) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut start = places[0];
    for pair in places.windows(2) {
        if pair[0] > start && width(start..pair[1], false) > room {
            ends.push(pair[0]);
            start = pair[0];
        }
    }
    ends.extend(places.last());
    ends
}

/// The line ends with the least penalty, as Blink's `ScoreLineBreaker` counts it in CSS pixels.
fn scored(places: &[usize], room: f32, size: f32, style: Even, width: &impl Fn(Range<usize>, bool) -> f32) -> Option<Vec<usize>> {
    const OVERFULL: f32 = 1e12;
    if places.len() < 5 {
        return None;
    }
    let last = places.len() - 1;
    let whole: Vec<f32> = places.iter().map(|at| width(places[0]..*at, true)).collect();
    let shown: Vec<f32> = places.iter().map(|at| width(places[0]..*at, false)).collect();
    // A last word alone costs more.
    let penalty = |at: usize| if at + 1 == last { 10_000. } else { 0. };
    let line = room * size * 4.;
    let mut scores: Vec<(f32, usize)> = vec![(0., 0)];
    let mut active = 0;
    for (end, shown) in shown.iter().enumerate().skip(1) {
        let edge = shown - room;
        let (mut best, mut from, mut hope) = (f32::MAX, 0, 0.);
        // The first start that still fits moves on for the ends that follow.
        let starts = active..end;
        for start in starts {
            if scores[start].0 + hope >= best {
                continue;
            }
            let left = whole[start] - edge;
            let (over, more) = match () {
                () if left < 0. => (OVERFULL, 0.),
                () if end == last && style != Even::Balance => (0., 4. * penalty(start)),
                () => (left * left, 0.),
            };
            if left < 0. {
                active = start + 1;
            } else {
                hope = over;
            }
            let score = scores[start].0 + over + more;
            if score <= best {
                (best, from) = (score, start);
            }
        }
        scores.push((best + penalty(end) + line, from));
    }
    let mut ends = Vec::new();
    let mut at = last;
    while at > 0 {
        ends.push(places[at]);
        at = scores[at].1;
    }
    ends.reverse();
    Some(ends)
}

/// A face's box around its baseline, on whole device pixels as Blink and the engine round it.
pub fn above_and_below(font: &Font, size: Pixels, window: &Window) -> (Pixels, Pixels) {
    let run = TextRun { len: 1, font: font.clone(), color: Default::default(), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line("x".into(), size, &[run], None);
    let scale = window.scale_factor();
    let whole = |length: Pixels| px((f32::from(length) * scale).round() / scale);
    (whole(line.ascent), whole(line.descent.abs()))
}

/// Where the baseline stands in a line of `height`.
pub fn baseline((above, below): (Pixels, Pixels), height: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px((f32::from(height - above - below) * scale / 2.).floor() / scale) + above
}

/// A length as Blink keeps it, cut to 1/64 of a device pixel, so that many lines are as high together as there.
pub fn cut(length: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor() * 64.;
    px((f32::from(length) * scale + 0.02).floor() / scale)
}

/// Where Blink puts a baseline: on a whole device pixel.
pub fn snapped(y: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px((f32::from(y) * scale).round() / scale)
}

/// Paints a line from its baseline with more or less room after each letter, which the engine's text has not.
pub fn spaced(line: &ShapedLine, origin: Point<Pixels>, tracking: Pixels, color: Hsla, window: &mut Window) {
    for run in &line.runs {
        for glyph in run.glyphs.iter() {
            let before = line.text[..glyph.index].chars().count() as f32;
            let _ = window.paint_glyph(origin + point(glyph.position.x + tracking * before, glyph.position.y), run.font_id, glyph.id, line.font_size, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<&str> {
        let mut start = 0;
        breaks(text).into_iter().map(|end| &text[std::mem::replace(&mut start, end)..end]).collect()
    }

    #[test]
    fn text_breaks_where_blink_breaks_it() {
        assert_eq!(words("src/ui/kit.rs:120 is  a-b"), ["src/ui/kit.rs:120 ", "is  ", "a-", "b"]);
        assert_eq!(words("a -1 AB-12 x?y=1 f(x)[0]"), ["a ", "-1 ", "AB-", "12 ", "x?", "y=1 ", "f(x)", "[0]"]);
        assert_eq!(words("it’s 漢字"), ["it’s ", "漢", "字"]);
        assert_eq!(words(""), [""]);
    }

    /// Each character is one wide.
    fn lines(text: &str, room: usize, style: Even) -> Vec<&str> {
        let width = |range: Range<usize>, blanks: bool| if blanks { range.len() as f32 } else { text[range].trim_end().len() as f32 };
        let places = breaks(text);
        let mut start = 0;
        let all: Vec<usize> = std::iter::once(0).chain(places.iter().copied()).collect();
        let mut lines: Vec<_> = filled(&all, room as f32, &width).into_iter().map(|end| std::mem::replace(&mut start, end)..end).collect();
        even(&mut lines, &places, room as f32, 1., style, width);
        lines.into_iter().map(|line| text[line].trim_end()).collect()
    }

    #[test]
    fn a_last_word_is_not_left_alone_and_a_heading_is_balanced() {
        let text = "one two three four five six seven ab";
        assert_eq!(lines(text, 33, Even::Auto), ["one two three four five six seven", "ab"]);
        let pretty = lines(text, 33, Even::Pretty);
        assert_eq!(pretty.len(), 2);
        assert_ne!(pretty[1], "ab");
        let balanced = lines(text, 33, Even::Balance);
        assert!(balanced[0].len().abs_diff(balanced[1].len()) <= 6, "{balanced:?}");
    }
}
