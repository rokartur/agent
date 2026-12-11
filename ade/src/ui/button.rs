use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;

use super::{CONTROL, CONTROL_SMALL, resting_shadow};

/// How long a changed label takes to fade in, as @rokartur/ui's buttons do.
const LABEL_FADE: Duration = Duration::from_millis(150);

/// @rokartur/ui's button variants but Danger, which is `danger_button`. Secondary is the kit's default button: the one with a border.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
}

/// A button with a label, 44 px high; an `.icon(...)` added to it draws at 16 px. A new label fades in.
/// GPUI cannot scale the button on press: its scene carries no transformation for quads, only for SVGs and glyphs.
pub fn button(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>) -> Button {
    let (id, label) = (id.into(), label.into());
    let fading = FadingLabel { id: ElementId::NamedChild(Arc::new(id.clone()), "label".into()), label: label.clone() };
    styled(Button::new(id), variant).h(CONTROL).accessibility_label(label).child(fading)
}

/// Records `label` as the one drawn and answers whether the label ever changed.
fn note_label((shown, changed): &mut (SharedString, bool), label: &SharedString) -> bool {
    if shown != label {
        (*shown, *changed) = (label.clone(), true);
    }
    *changed
}

/// A button's label, styled as the kit's own, that fades in when it changes; the first one shows at once.
#[derive(IntoElement)]
struct FadingLabel {
    id: ElementId,
    label: SharedString,
}

impl RenderOnce for FadingLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The label last drawn, and whether it ever changed: a button that never changed its label does not fade.
        let last = window.use_keyed_state(self.id.clone(), cx, |_, _| (self.label.clone(), false));
        let changed = last.update(cx, |last, _| note_label(last, &self.label));
        let text = div().min_w_0().whitespace_nowrap().text_ellipsis().child(self.label.clone());
        if !changed || cx.reduce_motion() {
            return text.into_any_element();
        }
        let key = ElementId::NamedChild(Arc::new(self.id), self.label);
        text.with_animation(key, Animation::new(LABEL_FADE).with_easing(ease_out_quint()), |text, delta| text.opacity(delta)).into_any_element()
    }
}

/// @rokartur/ui's danger button: danger text on the surface with the border color, the border turning danger on hover.
/// The kit's danger variant draws no border, and its hover border is the button's own background.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let theme = cx.theme();
    let colors = ButtonCustomVariant::new(cx).color(theme.danger).foreground(theme.button_danger_foreground).hover(theme.button_danger_hover).active(theme.button_danger_active);
    // The kit paints the rest state first and this style over it; hover and press paint over both.
    Button::new(id).font_medium().custom(colors).h(CONTROL).label(label).border_1().border_color(theme.border).bg(theme.button_danger)
}

/// An icon-only button, 36 x 36 with a 16 px icon. `name` is what a screen reader says and the tooltip shows.
pub fn icon_button(id: impl Into<ElementId>, variant: Variant, icon: IconName, name: impl Into<SharedString>) -> Button {
    let name = name.into();
    styled(Button::new(id), variant).size(CONTROL_SMALL).icon(icon).accessibility_label(name.clone()).tooltip(name)
}

/// @rokartur/ui tabs: a muted shell holding `tab`s 3 px in.
pub fn tabs(cx: &App) -> Div {
    let theme = cx.theme();
    h_flex().p(px(3.)).gap(px(3.)).rounded(theme.radius).border_1().border_color(theme.border).bg(theme.muted)
}

/// One of `tabs`: 36 px, at least 88 wide; the chosen one is the raised surface.
pub fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool, cx: &App) -> Button {
    let theme = cx.theme();
    button(id, Variant::Ghost, label)
        .h(CONTROL_SMALL)
        .min_w(px(88.))
        .px_2p5()
        .rounded(theme.radius - px(3.))
        .text_color(if chosen { theme.foreground } else { theme.muted_foreground })
        .when(chosen, |tab| tab.bg(theme.background).border_1().border_color(theme.border).shadow(resting_shadow(cx)))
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

#[cfg(test)]
mod tests {
    use gpui_kit::SharedString;

    use super::note_label;

    #[test]
    fn a_label_fades_only_once_it_changed() {
        let mut last = (SharedString::from("Copy"), false);
        assert!(!note_label(&mut last, &"Copy".into()), "the first label shows at once");
        assert!(note_label(&mut last, &"Copied".into()));
        assert!(note_label(&mut last, &"Copied".into()), "a changed label keeps its finished fade");
    }
}
