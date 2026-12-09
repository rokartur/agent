use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{IconName, StyledExt as _};
use gpui_kit::*;

use super::{CONTROL, CONTROL_SMALL};

/// @rokartur/ui's four button variants. Secondary is the kit's default button: the one with a border.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// A button with a label, 28 px high; an `.icon(...)` added to it draws at 16 px.
pub fn button(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>) -> Button {
    styled(Button::new(id), variant).h(CONTROL).label(label)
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
        Variant::Danger => button.danger(),
    }
}
