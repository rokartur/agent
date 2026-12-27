use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{TEXT, Tone, resting_shadow};

/// A message inline with the content it is about: a tone icon, an optional title, the text, what goes under it, and an
/// action on the right. Danger is announced as an alert, the other tones as a status.
#[derive(IntoElement)]
pub struct Alert {
    id: ElementId,
    tone: Tone,
    icon: Option<AnyElement>,
    title: Option<SharedString>,
    description: SharedString,
    children: Vec<AnyElement>,
    action: Option<AnyElement>,
}

impl Alert {
    pub fn new(id: impl Into<ElementId>, tone: Tone, description: impl Into<SharedString>) -> Self {
        Self { id: id.into(), tone, icon: None, title: None, description: description.into(), children: Vec::new(), action: None }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// In place of the tone's icon, such as a spinner while something starts.
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl ParentElement for Alert {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Alert {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let icon = self.icon.unwrap_or_else(|| {
            let name = match self.tone {
                Tone::Neutral | Tone::Info => IconName::Info,
                Tone::Warning => IconName::TriangleAlert,
                Tone::Danger => IconName::CircleX,
            };
            Icon::new(name).size_4().into_any_element()
        });
        let role = if self.tone == Tone::Danger { Role::Alert } else { Role::Status };
        let has_title = self.title.is_some();
        h_flex()
            .id(self.id)
            .test_support()
            .role(role)
            .w_full()
            .items_start()
            .gap_2p5()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(resting_shadow(cx))
            .text_size(TEXT)
            .child(div().flex_none().mt_px().text_color(self.tone.color(theme)).child(icon))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .children(self.title.map(|title| div().font_medium().text_color(theme.foreground).child(title)))
                    .child(div().when(has_title, |this| this.text_xs()).text_color(if has_title { theme.secondary_foreground } else { theme.foreground }).child(self.description))
                    .children(self.children),
            )
            .children(self.action.map(|action| div().flex_none().child(action)))
    }
}
