//! `@rokartur/ui/streaming`: text that comes in bursts, shown at an even pace.

use std::time::{Duration, Instant};

use gpui_kit::{App, ElementId, SharedString, Window};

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
}
