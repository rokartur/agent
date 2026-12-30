//! What the surfaces of the right panel share, after T3 Code (MIT, `web/public/licenses/t3-code-MIT.txt`).

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, SharedString, div, px};

use super::button::{Button, Size, Variant};
use crate::look::{Look, fade, look, text};
use crate::ui::icons::icon;

/// T3 Code's `accent`, the ground of what is chosen.
pub fn accent(look: &Look) -> Hsla {
    if look.dark { fade(gpui_kit::white(), 0.04) } else { look.surface_muted }
}

/// `text-2xs`: what a row says beside its title.
pub fn tiny<E: Styled>(element: E, cx: &App) -> E {
    text(element, 400, 11., 16.).text_color(look(cx).text_muted)
}

/// What stands in the middle of a surface with nothing to list. A button goes in as its child.
pub fn nothing(glyph: &str, title: SharedString, note: Option<SharedString>, cx: &App) -> Div {
    let look = look(cx);
    let note = note.map(|note| text(div(), 400, 12., 16.).max_w(px(240.)).text_color(look.text_muted).child(note));
    div()
        .flex()
        .size_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(24.))
        .text_center()
        .child(icon(glyph, 24.).text_color(fade(look.text_muted, 0.6)))
        .child(text(div(), 500, 14., 20.).text_color(look.foreground).child(title))
        .children(note)
}

/// The line under a list that sums it up.
pub fn footer(cx: &App) -> Div {
    tiny(div(), cx).flex().flex_none().items_center().justify_between().gap(px(8.)).border_t_1().border_color(fade(look(cx).border, 0.6)).px(px(10.)).py(px(6.))
}

/// `xs`: a button of a surface, 24 px high.
pub fn small_button(id: &'static str, glyph: &str, label: SharedString, variant: Variant) -> Button {
    text(Button::new(id), 500, 12., 16.).variant(variant).size_of(Size::Sm).min_h(px(24.)).px(px(8.)).gap(px(4.)).icon(glyph, 14.).label(label)
}

/// `icon-xs`: 24 px with its name in a tooltip.
pub fn icon_button(id: &'static str, glyph: &str, size: f32, name: SharedString) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).size(px(24.)).min_h_0().p_0().icon(glyph, size).name(name.clone()).tooltip(name)
}
