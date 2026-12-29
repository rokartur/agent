//! The small controls the transcript is full of: the buttons of its selection bar, of a row and of a panel, the lines
//! that fold, the cards, and the bar that finds (`transcript-selection.tsx`, `icon.tsx`, `find-bar.tsx`).

use gpui_kit::base::Button;
use gpui_kit::component::input as field;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Div, ElementId, Entity, Focusable as _, Hsla, Role, SharedString, Stateful, Window, div, px};

use crate::look::{duration, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::focus_ring;
use crate::ui::kit::text_shimmer::TextShimmer;
use crate::ui::kit::tooltip::{Keys, Tooltip, tip};

/// A button without a look of its own; `name` is what a screen reader hears.
pub fn plain_button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Button {
    // The kit's own stands in the middle.
    Button::new(id).accessibility_label(name).justify_start()
}

/// A button of the bar over a selection.
pub fn bar_button(id: &'static str, glyph: &str, label: &'static str, name: &'static str, disabled: bool, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    let look = look(cx);
    let (muted, foreground) = (look.surface_muted, look.foreground);
    text(plain_button(id, name), 400, 12., 16.)
        .flex()
        .items_center()
        .h(px(28.))
        .gap(px(6.))
        .px(px(8.))
        .rounded(radius::MD)
        .text_color(look.text_secondary)
        .when(disabled, |button| button.opacity(0.5))
        .when(!disabled, |button| button.hover(move |button| button.bg(muted).text_color(foreground)).on_click(click))
        .disabled(disabled)
        .child(icon(glyph, 14.))
        .child(label)
}

/// `ActionButton`: 24 px, under a prompt or a reply.
pub fn action(id: impl Into<ElementId>, label: &'static str, glyph: &str, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    square(id, label, glyph, 24., 14., cx).on_click(click)
}

/// `IconButton`: 28 px, in a bar.
pub fn icon_button(id: impl Into<ElementId>, label: impl Into<SharedString>, glyph: &str, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    square(id, label, glyph, 28., 16., cx).on_click(click)
}

/// A square button with an icon alone, whose tooltip is its name.
pub fn square(id: impl Into<ElementId>, label: impl Into<SharedString>, glyph: &str, size: f32, glyph_size: f32, cx: &App) -> Button {
    let label = label.into();
    tip(bare_square(id, label.clone(), glyph, size, glyph_size, cx), label)
}

/// The same without the tooltip, for one that says more than its name.
pub fn bare_square(id: impl Into<ElementId>, label: impl Into<SharedString>, glyph: &str, size: f32, glyph_size: f32, cx: &App) -> Button {
    let look = look(cx);
    let (muted, foreground) = (look.surface_muted, look.foreground);
    plain_button(id, label)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(radius::MD)
        .text_color(look.text_secondary)
        .hover(move |button| button.bg(muted).text_color(foreground))
        .child(icon(glyph, glyph_size))
}

fn find_button(id: &'static str, label: &'static str, glyph: &str, keys: &'static str, cx: &App) -> Button {
    let button = bare_square(id, label, glyph, 28., 16., cx).h(px(36.)).pb(px(4.));
    Tooltip::text(label).keys(Keys::Pressed(keys.into())).on(button)
}

/// `FindBar`: a find field over a view. Its keys are the caller's.
pub fn find_bar(
    input: &Entity<field::InputState>,
    count: SharedString,
    previous: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    next: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let look = look(cx);
    let ring = input.focus_handle(cx).is_focused(window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let input = field::Input::new(input).appearance(false).bordered(false).focus_bordered(false).aria_label("Find in thread").h_auto().p_0();
    div()
        .id("find")
        .role(Role::Search)
        .occlude()
        .absolute()
        .top(px(8.))
        .right(px(16.))
        .flex()
        .items_center()
        .gap(px(4.))
        .p(px(4.))
        .rounded(radius::LG)
        .border_1()
        .border_color(look.border)
        .bg(look.surface)
        .text_color(look.foreground)
        .child(crate::look::page::text(div(), 400, 13., 19.5).relative().w(px(200.)).px(px(8.)).child(input).children(ring))
        .child(text(div(), 400, 12., 16.).id("find-count").role(Role::Status).aria_label(count.clone()).w(px(72.)).text_color(look.text_secondary).child(count))
        // Each glyph stands on the baseline of a line of 24 px, over the middle.
        .child(find_button("find-previous", "Previous match", "chevron-up", "shift+enter", cx).on_click(previous))
        .child(find_button("find-next", "Next match", "chevron-down", "enter", cx).on_click(next))
        .child(find_button("find-close", "Close find", "close", "escape", cx).on_click(close))
}

/// A line that opens what is under it (`Disclosure`).
pub fn disclosure(
    id: impl Into<ElementId>,
    open: bool,
    glyph: Option<&str>,
    label: impl Into<SharedString>,
    running: bool,
    color: Hsla,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let (id, label) = (id.into(), label.into());
    let shown = if running { div().min_w_0().overflow_hidden().child(TextShimmer::new("shimmer", label.clone())) } else { div().min_w_0().truncate().child(label.clone()) };
    text(plain_button(id, label), 400, 13., 19.5)
        .aria_expanded(open)
        .flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(6.))
        .text_color(color)
        .cursor_default()
        .child(drawn(chevron(open)))
        .children(glyph.map(|glyph| drawn(icon(glyph, 16.))))
        .child(shown)
        .on_click(click)
}

/// An icon the end to end tests can count, which the tree of names leaves out.
fn drawn(icon: impl IntoElement) -> Div {
    div().data("tag", "svg").flex_none().child(icon)
}

/// It turns over 150 ms, as Tailwind's `transition-transform`.
fn chevron(open: bool) -> impl IntoElement {
    Chevron { open }
}

#[derive(IntoElement)]
struct Chevron {
    open: bool,
}

impl RenderOnce for Chevron {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::ui::kit::motion;
        let to = if self.open { 1. } else { 0. };
        let turn =
            if look(cx).reduced_motion { to } else { gpui_kit::base::transition("chevron", to, gpui_kit::base::Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD)), window, cx) };
        icon("chevron-right", 16.).rotate(gpui_kit::radians(turn * std::f32::consts::FRAC_PI_2))
    }
}

/// `Card`: what an agent hands over, asks or plans.
pub fn card(cx: &App) -> Div {
    let look = look(cx);
    div().flex().flex_col().gap(px(8.)).p(px(12.)).rounded(radius::XL).border_1().border_color(look.border).bg(look.surface)
}

/// `CardHead`: an icon, and the title in one line.
pub fn card_head(glyph: &str, color: Hsla, title: impl IntoElement) -> Div {
    crate::look::page::text(div(), 400, 13., 19.5)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(glyph, 16.).text_color(color))
        .child(div().min_w_0().flex_1().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).child(title))
}

/// A row of icon and words that stands for a card while its question waits elsewhere.
pub fn line(glyph: &str, color: Hsla, words: impl IntoElement) -> Div {
    text(div(), 400, 14., 20.).flex().min_w_0().items_center().gap(px(10.)).px(px(6.)).py(px(2.)).child(icon(glyph, 16.).text_color(color)).child(div().min_w_0().child(words))
}

/// What waits 200 ms to show under the pointer (`transition-opacity duration-200`).
pub const FADE: std::time::Duration = duration::LAYOUT;
