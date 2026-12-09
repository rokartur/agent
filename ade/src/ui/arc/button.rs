use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _};
use gpui_kit::*;

use super::{CONTROL, CONTROL_SMALL};

/// @rokartur/ui's button variants but Danger, which is `danger_button`. Secondary is the kit's default button: the one with a border.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
}

/// A button with a label, 28 px high; an `.icon(...)` added to it draws at 16 px.
pub fn button(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>) -> Button {
    styled(Button::new(id), variant).h(CONTROL).label(label)
}

/// @rokartur/ui's danger button: danger text on the surface with the border color, the border turning danger on hover.
/// The kit's danger variant draws no border, and its hover border is the button's own background.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let theme = cx.theme();
    let colors = ButtonCustomVariant::new(cx).color(theme.danger).foreground(theme.button_danger_foreground).hover(theme.button_danger_hover).active(theme.button_danger_active);
    // The kit paints the rest state first and this style over it; hover and press paint over both.
    Button::new(id).font_medium().custom(colors).h(CONTROL).label(label).border_1().border_color(theme.border).bg(theme.button_danger)
}

/// An icon-only button, 24 x 24 with a 16 px icon. `name` is what a screen reader says and the tooltip shows.
pub fn icon_button(id: impl Into<ElementId>, variant: Variant, icon: IconName, name: impl Into<SharedString>) -> Button {
    let name = name.into();
    styled(Button::new(id), variant).size(CONTROL_SMALL).icon(icon).accessibility_label(name.clone()).tooltip(name)
}

// The kit's medium size is the one that draws its icon at 16 px; the height comes from the caller above.
fn styled(button: Button, variant: Variant) -> Button {
    let button = button.font_medium();
    match variant {
        Variant::Primary => button.primary(),
        Variant::Secondary => button,
        Variant::Ghost => button.ghost(),
    }
}
