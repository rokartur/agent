//! `@rokartur/ui/badge`.

use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, StyleRefinement, Window, div, px};

use super::label::{self, Label};
use super::{motion, part};
use crate::look::{duration, look, mix, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral,
    Success,
    Info,
    Warning,
    Danger,
}

const TRACKING: f32 = -0.01;

/// A word in a pill; a new one takes the old one's place in motion.
#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    text: SharedString,
    tone: Tone,
    small: bool,
    style: StyleRefinement,
}

impl Badge {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Badge {
        Badge { id: id.into(), text: text.into(), tone: Tone::default(), small: false, style: StyleRefinement::default() }
    }

    pub fn tone(mut self, tone: Tone) -> Badge {
        self.tone = tone;
        self
    }

    /// 22 px high, not 24.
    pub fn small(mut self) -> Badge {
        self.small = true;
        self
    }
}

impl Styled for Badge {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Badge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (sans, look) = (look(cx).sans.clone(), look(cx).tokens.clone());
        let tinted = |color, border, back| (color, mix(color, border, look.border), mix(color, back, look.surface), color);
        let (own, border, back, color) = match self.tone {
            Tone::Neutral => (look.text_secondary, look.border, look.surface_muted, look.text_secondary),
            Tone::Success => tinted(look.success, 0.25, 0.10),
            Tone::Info => (look.accent, mix(look.accent, 0.24, look.border), look.accent_subtle, look.accent_strong),
            Tone::Warning => tinted(look.warning, 0.27, 0.11),
            Tone::Danger => tinted(look.danger, 0.26, 0.10),
        };
        let style = label::styled(window, sans, 500, 12., color);
        let width = spring(part(&self.id, "width"), label::width(self.text.clone(), TRACKING, &style, window), motion::MORPH, window, cx);
        let words = motion::crossfade(part(&self.id, "text"), &self.text, 12., motion::LEAVES, |text| Label::new(text).tracking(TRACKING), window, cx);
        let mut badge = text(div(), 500, 12., 12.)
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .overflow_hidden()
            .min_h(px(if self.small { 22. } else { 24. }))
            .px(px(if self.small { 8. } else { 10. }))
            .rounded_full()
            .border_1()
            .border_color(border)
            .bg(back)
            .text_color(color)
            .whitespace_nowrap()
            .transition_colors(duration::STANDARD);
        badge.style().refine(&self.style);
        badge.hover(move |style| style.border_color(mix(own, 0.32, look.border)).bg(mix(own, 0.10, look.surface))).child(words.w(width))
    }
}
