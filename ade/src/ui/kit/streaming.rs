//! `@rokartur/ui/streaming`: text that comes in bursts, shown at an even pace.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, ElementId, Hsla, SharedString, StyledText, Window, canvas, fill, point, px, size};

use crate::look::{fade, look};
use crate::ui::kit::typeset::{above_and_below, baseline};

const PER_SECOND: f64 = 90.;
/// The text that waits is shown within this, and once no more comes, within the second.
const CATCH_UP: f64 = 0.3;
const FLUSH: f64 = 0.12;

struct Pace {
    shown: SharedString,
    /// In characters, with the part of one that is due.
    at: f64,
    last: Option<Instant>,
}

impl Pace {
    /// How much of `text` shows at `now`. What was shown of another text goes back to what both share.
    fn step(&mut self, text: &str, live: bool, now: Instant) {
        if !text.starts_with(&*self.shown) {
            let shared = text.char_indices().zip(self.shown.chars()).find(|((_, new), old)| new != old).map_or(text.len().min(self.shown.len()), |((at, _), _)| at);
            self.shown = text[..shared].to_owned().into();
            self.at = self.shown.chars().count() as f64;
        }
        let waits = text[self.shown.len()..].chars().count() as f64;
        if waits == 0. {
            self.last = None;
            return;
        }
        let elapsed = self.last.replace(now).map_or(Duration::ZERO, |last| now - last).min(Duration::from_millis(100));
        let count = self.shown.chars().count() as f64;
        let rate = PER_SECOND + (count + waits - self.at) / if live { CATCH_UP } else { FLUSH };
        self.at = (self.at + rate * elapsed.as_secs_f64()).min(count + waits);
        let more = self.at.floor() - count;
        if more >= 1. {
            let end = text[self.shown.len()..].char_indices().nth(more as usize).map_or(text.len(), |(at, _)| self.shown.len() + at);
            self.shown = text[..end].to_owned().into();
        }
    }
}

/// `useSmoothText`: the part of `text` to show now, and whether more of it follows. It starts empty when `live`.
pub fn smooth(id: impl Into<ElementId>, text: &SharedString, live: bool, window: &mut Window, cx: &mut App) -> (SharedString, bool) {
    let pace = window.use_keyed_state(id.into(), cx, |_, _| {
        let shown = if live { SharedString::default() } else { text.clone() };
        Pace { at: shown.chars().count() as f64, shown, last: None }
    });
    let shown = pace.update(cx, |pace, _| {
        pace.step(text, live, Instant::now());
        pace.shown.clone()
    });
    let more = shown.len() < text.len();
    if more {
        window.request_animation_frame();
    }
    (shown, more)
}

/// The caret's strength at a time of its two-second pulse.
pub fn pulse(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> f32 {
    if look(cx).reduced_motion {
        return 1.;
    }
    let start = *window.use_keyed_state(id.into(), cx, |_, _| Instant::now()).read(cx);
    window.request_animation_frame();
    let turn = start.elapsed().as_secs_f32() / 2. % 1.;
    let eased = gpui_kit::ease_in_out(if turn < 0.5 { turn * 2. } else { 2. - turn * 2. });
    1. - eased / 2.
}

/// So many of the last words and blanks fade in, each for this long.
const FRESH: usize = 16;
const FADE: Duration = Duration::from_millis(280);

/// Plain text that streams: paced, its last words fading in, a caret after them.
#[derive(IntoElement)]
pub struct StreamingText {
    id: ElementId,
    text: SharedString,
    live: bool,
}

impl StreamingText {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, live: bool) -> StreamingText {
        StreamingText { id: id.into(), text: text.into(), live }
    }
}

impl RenderOnce for StreamingText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (text, more) = smooth((self.id.clone(), "pace"), &self.text, self.live, window, cx);
        let active = self.live || more;
        // Where each fresh word ends and when it came.
        let words = window.use_keyed_state((self.id.clone(), "words"), cx, |_, _| VecDeque::<(usize, Instant)>::new());
        let now = Instant::now();
        let color = window.text_style().color;
        let mut runs = Vec::new();
        words.update(cx, |words, _| {
            words.retain(|(end, _)| *end <= text.len());
            let from = words.back().map_or(0, |(end, _)| *end);
            words.extend(ends(&text[from..]).map(|end| (from + end, now)));
            while words.len() > FRESH {
                words.pop_front();
            }
            let first = words.front().map_or(text.len(), |(end, _)| text[..*end].trim_end().rfind(char::is_whitespace).map_or(0, |at| at + 1));
            let mut run = |len: usize, color: Hsla| {
                if len > 0 {
                    runs.push(gpui_kit::TextRun { color, ..window.text_style().to_run(len) });
                }
            };
            run(first, color);
            let mut start = first;
            for (end, born) in words.iter() {
                let age = (now - *born).as_secs_f32() / FADE.as_secs_f32();
                run(end - start, if active && age < 1. { fade(color, age) } else { color });
                start = *end;
            }
        });
        if words.read(cx).iter().any(|(_, born)| now - *born < FADE) {
            window.request_animation_frame();
        }
        let strength = if active { pulse((self.id.clone(), "pulse"), window, cx) } else { 0. };
        let shown = StyledText::new(text.clone()).with_runs(runs);
        let layout = shown.layout().clone();
        let caret = fade(look(cx).foreground, 0.6 * strength);
        gpui_kit::div().id(self.id).relative().child(shown).when(active, |element| {
            element.child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        let em = window.text_style().font_size.to_pixels(window.rem_size());
                        if let Some(at) = layout.position_for_index(text.len()) {
                            let baseline = baseline(above_and_below(&window.text_style().font(), em, window), layout.line_height(), window);
                            let place = point(at.x + px(2.), at.y + baseline - em * 0.86);
                            window.paint_quad(fill(Bounds::new(place, size(em * 0.43, em)), caret).corner_radii(px(2.)));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
    }
}

/// Where each word and each run of blanks ends.
fn ends(text: &str) -> impl Iterator<Item = usize> {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (_, first) = chars.next()?;
        while chars.next_if(|(_, char)| char.is_whitespace() == first.is_whitespace()).is_some() {}
        Some(chars.peek().map_or(text.len(), |(at, _)| *at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_comes_at_an_even_pace_and_ends_whole() {
        let start = Instant::now();
        let text = "zażółć ".repeat(20);
        let mut pace = Pace { shown: SharedString::default(), at: 0., last: None };
        pace.step(&text, true, start);
        assert_eq!(&*pace.shown, "");
        pace.step(&text, true, start + Duration::from_millis(50));
        // 90 a second and the 140 that wait over 0.3 s: 27.8 characters in 50 ms.
        assert_eq!(pace.shown.chars().count(), 27);
        let mut at = start + Duration::from_millis(50);
        while pace.shown.len() < text.len() {
            at += Duration::from_millis(16);
            pace.step(&text, false, at);
        }
        assert!(at - start < Duration::from_secs(1));
    }

    #[test]
    fn another_text_starts_from_what_both_share() {
        let mut pace = Pace { shown: "The cat".into(), at: 7., last: None };
        pace.step("The dog", true, Instant::now());
        assert_eq!((&*pace.shown, pace.at), ("The ", 4.));
    }

    #[test]
    fn words_and_blanks_end_apart() {
        assert_eq!(ends("a  bé c").collect::<Vec<_>>(), [1, 3, 6, 7, 8]);
    }
}
