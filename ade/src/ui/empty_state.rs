use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// What a pane shows when it has nothing yet: an icon in a tile, a title, a line on what to do, and the actions to do it.
/// The title and description carry `<id>-title` and `<id>-description` for tests.
#[derive(IntoElement)]
pub struct EmptyState {
    id: SharedString,
    icon: IconName,
    title: SharedString,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl EmptyState {
    pub fn new(id: impl Into<SharedString>, icon: IconName, title: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, title: title.into(), description: None, actions: Vec::new() }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl ParentElement for EmptyState {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let tile = div()
            .size_12()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .text_color(theme.secondary_foreground)
            .child(Icon::new(self.icon).size_6());
        let id = self.id;
        v_flex()
            .id(id.clone())
            .test_support()
            .w_full()
            .items_center()
            .px_4()
            .py_6()
            .text_center()
            .child(tile)
            .child(
                div()
                    .id(SharedString::from(format!("{id}-title")))
                    .test_support()
                    .mt_4()
                    .font_family(super::DISPLAY_FONT)
                    .text_base()
                    .line_height(relative(1.1))
                    .font_medium()
                    .text_color(theme.foreground)
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div().id(SharedString::from(format!("{id}-description"))).test_support().mt_1p5().max_w(rems(18.)).text_sm().text_color(theme.secondary_foreground).child(description)
            }))
            .when(!self.actions.is_empty(), |this| this.child(h_flex().mt_4().flex_wrap().justify_center().gap_2p5().children(self.actions)))
    }
}
