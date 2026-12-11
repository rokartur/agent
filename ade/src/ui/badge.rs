use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex};
use gpui_kit::*;

use super::{Tone, tint};

/// A pill that names a state: "Detached HEAD", "Draft". @rokartur/ui's small badge.
#[derive(IntoElement)]
pub struct Badge {
    tone: Tone,
    label: SharedString,
}

impl Badge {
    pub fn new(tone: Tone, label: impl Into<SharedString>) -> Self {
        Self { tone, label: label.into() }
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let color = self.tone.color(theme);
        let (border, background) = match self.tone {
            Tone::Neutral => (theme.border, theme.muted),
            Tone::Info => (tint(color, 0.24, theme.border), color.opacity(0.1)),
            Tone::Warning => (tint(color, 0.27, theme.border), tint(color, 0.11, theme.background)),
            Tone::Danger => (tint(color, 0.26, theme.border), tint(color, 0.1, theme.background)),
        };
        h_flex().flex_none().h(px(22.)).px_2().rounded_full().border_1().border_color(border).bg(background).text_color(color).text_size(px(11.)).font_medium().whitespace_nowrap().child(self.label)
    }
}
