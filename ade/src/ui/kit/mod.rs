//! The controls, ported from @rokartur/ui 6.2.0, which the web interface was built with: each module is the component of
//! the same name there, with its variants, sizes and states. How they behave (focus, keys, what a screen reader hears)
//! comes from the kit's unstyled primitives, `gpui_kit::base`; how they look is here, in the web's own numbers.
//!
//! `cargo run --features driver` with `ADE_PIECE=<name>` shows one alone; `ui::pieces` has their variants.

pub mod alert;
pub mod badge;
pub mod button;
pub mod checkbox;
mod code_lines;
pub mod code_viewer;
pub mod combobox;
pub mod command_palette;
pub mod context_menu;
pub mod datalist;
pub mod date_field;
pub mod dialog;
pub mod diff_review;
pub mod dropdown_menu;
pub mod empty_state;
pub mod file_glyph;
pub mod hover_card;
pub mod input;
pub mod kbd;
pub mod label;
pub mod line_icon;
pub mod markdown;
pub mod menu;
pub mod modal;
pub mod motion;
pub mod native_check;
pub mod neutral;
pub mod overlay;
pub mod placeholder;
pub mod popover;
pub mod press;
pub mod radio_cards;
pub mod scroll_area;
pub mod search_field;
pub mod segmented_control;
pub mod select;
pub mod selectable;
pub mod side_column;
pub mod sideways;
pub mod skeleton;
pub mod spinner;
pub mod split_bar;
pub mod streaming;
pub mod strip;
pub mod surface;
pub mod switch;
pub mod tabs;
pub mod text_shimmer;
pub mod textarea;
pub mod toast_stack;
pub mod tooltip;
pub mod tree_view;
pub mod typeset;

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, ElementOutline, FocusHandle, FontFeatureTag, FontFeatures, Hsla, InspectedPart, Pixels, Role, SharedString, Window, canvas, div, px};

use crate::look::{Look, duration, look, mix, mix_srgb, radius};
use crate::ui::icons::icon;

/// What the controls that open over a window need before the first window opens.
pub fn install(cx: &mut App) {
    // The stylesheet has it for every control that names no transition of its own.
    gpui_kit::set_default_transition(duration::FAST);
    gpui_kit::set_focus_ring(ring_of);
    overlay::install(cx);
    dialog::install(cx);
    context_menu::install(cx);
    scroll_area::install(cx);
    diff_review::install(cx);
    toast_stack::install(cx);
}

/// The ring of a control that draws none itself. What sits in rows and scrollers that end at its edge has it inside.
fn ring_of(role: Option<Role>, cx: &App) -> Option<(ElementOutline, Pixels)> {
    let offset = match role? {
        Role::Button | Role::DefaultButton | Role::DisclosureTriangle | Role::Link | Role::CheckBox | Role::RadioButton => 1.,
        Role::Tab | Role::ListBoxOption | Role::TreeItem | Role::Row | Role::GridCell => -2.,
        _ => return None,
    };
    let width = if look(cx).choice.high_contrast { 3. } else { 2. };
    Some((ElementOutline { width: px(width), offset: px(offset), color: neutral::outline(cx), ..ElementOutline::default() }, radius::MD.into()))
}

/// The ring of the control with the keyboard's focus, a CSS `outline` of 2 px `offset` px off its edge: a child of the
/// control, which has corners of `radius` and a border of `border`. The control must be `relative` and not clip.
pub fn focus_ring(radius: impl Into<Pixels>, border: f32, offset: f32, cx: &App) -> Div {
    gpui_kit::draws_own_focus_ring();
    // High contrast widens the ring of a control, not that of the frame of a field (0) and of a switch's track (2).
    let width = if look(cx).choice.high_contrast && offset != 0. && offset != 2. { 3. } else { 2. };
    let out = offset + width;
    div().absolute().inset(px(-out - border)).rounded(radius.into() + px(out)).border(px(width)).border_color(neutral::outline(cx))
}

/// The arrow before a line that folds what is under it.
pub fn fold_mark(open: bool) -> impl IntoElement {
    icon(if open { "chevron-down" } else { "chevron-right" }, 14.)
}

/// The ring of a control the web gives `transition-colors`, which brings the outline's color along from that of the
/// control's text, `from`, in `lasts`.
#[allow(clippy::too_many_arguments)]
pub fn focus_ring_from(id: impl Into<ElementId>, from: Hsla, lasts: Duration, seen: bool, radius: impl Into<Pixels>, border: f32, offset: f32, window: &mut Window, cx: &mut App) -> Option<Div> {
    let id = id.into();
    // Counts the times it came, so that each is a coming of its own.
    let turn = window.use_keyed_state(id.clone(), cx, |_, _| (false, 0_usize));
    let (was, turns) = *turn.read(cx);
    if was != seen {
        turn.update(cx, |turn, _| *turn = (seen, turns + usize::from(seen)));
    }
    if !seen {
        return None;
    }
    let id = ElementId::NamedInteger(format!("{id:?} ring").into(), turn.read(cx).1 as u64);
    let come = motion::along(motion::entering(id, false, lasts, window, cx), lasts, motion::STANDARD);
    let to = neutral::outline(cx);
    Some(focus_ring(radius, border, offset, cx).border_color(mix(to, come, from)))
}

/// `:focus-visible`: it has the focus, and a key was pressed after the pointer was.
pub fn focus_visible(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.focus_is_visible()
}

/// The opacity of a disabled control.
const OFF: f32 = 0.45;

/// `color` in an upper layer of a disabled control. The web fades the control as one picture and the engine each layer
/// by itself, which lets the lower ones through: so it is the color the fade gives over the window's background.
fn off(color: Hsla, look: &Look) -> Hsla {
    mix_srgb(color, OFF, look.background)
}

/// What the end to end tests know a kit's button by, for the button to hold: it stands in an element of its own that hides
/// the data given to it, so a child without a size has them for it (`read` in `web/e2e/gpui/tree.ts`).
pub fn known_by(data: impl IntoIterator<Item = (&'static str, String)>) -> Div {
    data.into_iter().fold(div().absolute().size_0().data("of-parent", ""), |says, (name, value)| says.data(name, value))
}

/// Digits of one width, `tabular-nums`.
pub fn tabular() -> FontFeatures {
    FontFeatures::new(FontFeatureTag::new(*b"tnum").map(|tag| (tag, 1)))
}

/// Words only a screen reader hears. The name of what they stand in says them; here the end to end tests read them.
pub fn unseen(words: impl Into<SharedString>) -> impl IntoElement {
    let words = words.into();
    let tell = move |bounds, window: &mut Window, _: &mut App| {
        if window.is_inspected() {
            window.inspects_part(InspectedPart { text: Some(words.to_string()), bounds, ..Default::default() }, |_| {});
        }
    };
    canvas(tell, |_, (), _, _| {}).absolute().size_0()
}

/// The id of what a control named `id` keeps for one of its parts.
pub fn part(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.clone()), name.into())
}
