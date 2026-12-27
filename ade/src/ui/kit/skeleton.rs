//! `@rokartur/ui/skeleton`, its `SkeletonPlaceholder`.

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, StyleRefinement, Window, div, px, relative};

use super::motion;
use crate::look::{look, mix, radius};

const PULSE: Duration = Duration::from_millis(1260);
/// Each block beats this long after the one above.
const STAGGER: Duration = Duration::from_millis(63);
const BEATS: u32 = 11;

/// Where text will be: lines that beat, for about 14 seconds.
#[derive(IntoElement)]
pub struct Skeleton {
    id: ElementId,
    lines: usize,
    label: SharedString,
    style: StyleRefinement,
}

impl Skeleton {
    pub fn new(id: impl Into<ElementId>) -> Skeleton {
        Skeleton { id: id.into(), lines: 3, label: "Loading content".into(), style: StyleRefinement::default() }
    }

    /// Up to six.
    pub fn lines(mut self, lines: usize) -> Skeleton {
        self.lines = lines.clamp(1, 6);
        self
    }

    /// What a screen reader says is on its way.
    pub fn label(mut self, label: impl Into<SharedString>) -> Skeleton {
        self.label = label.into();
        self
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How visible a block is `elapsed` after its first beat began: down to 52 % and back, each half eased.
fn beat(elapsed: Duration) -> f32 {
    if elapsed >= PULSE * BEATS {
        return 1.;
    }
    let at = (elapsed.as_secs_f32() / PULSE.as_secs_f32()).fract();
    let half = motion::easing(motion::IN_OUT).sample(if at < 0.5 { at * 2. } else { at * 2. - 1. });
    if at < 0.5 { 1. - 0.48 * half } else { 0.52 + 0.48 * half }
}

impl RenderOnce for Skeleton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = cx.background_executor().now();
        let since = *window.use_keyed_state(self.id.clone(), cx, |_, _| now).read(cx);
        let elapsed = now.saturating_duration_since(since);
        let look = look(cx);
        let still = look.reduced_motion;
        if !still && elapsed < PULSE * BEATS + STAGGER * self.lines as u32 {
            window.request_animation_frame();
        }
        let back = mix(look.border_strong, 0.38, look.surface);
        let count = self.lines;
        let mut skeleton = div().id(self.id).role(Role::Status).aria_label(self.label).flex().w_full().items_start().gap(px(16.));
        skeleton.style().refine(&self.style);
        skeleton.child(div().flex().flex_col().flex_1().gap(px(12.)).pt(px(4.)).children((0..count).map(|line| {
            let block = div().flex_none().h(px(12.)).w_full().rounded(radius::CONTROL).bg(back);
            // One line alone is the first and the last: `last:` is written after `first:`.
            let block = if line == 0 { block.h(px(16.)).w(relative(0.48)) } else { block };
            let block = if line + 1 == count { block.w(relative(0.72)) } else { block };
            let begun = elapsed.checked_sub(STAGGER * line as u32);
            block.opacity(begun.filter(|_| !still).map_or(1., beat))
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_and_rests() {
        assert_eq!(beat(Duration::ZERO), 1.);
        assert!((beat(PULSE / 2) - 0.52).abs() < 0.001);
        assert!(beat(PULSE / 4) < 0.99);
        assert_eq!(beat(PULSE * BEATS), 1.);
    }
}
