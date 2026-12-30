//! What every section of the card of thread details is made of: its heading, its rows, the round actions and "Show more"
//! (`thread-details-section.tsx`). Sizes and behavior are ported from T3 Code (ThreadDetailsSection.tsx,
//! ThreadDetailsControl.tsx and threadDetailsPanelStyles.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license
//! in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{Button, Placement};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Hsla, Role, SharedString, Stateful, Window, black, canvas, div, px, white};

use crate::look::{duration, fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::thread::controls::plain_button;

/// What lies under the pointer.
pub fn hover(cx: &App) -> Hsla {
    if look(cx).dark { fade(white(), 0.08) } else { fade(black(), 0.035) }
}

/// `.thread-action`: a button of the card, 32 px high. Its colors change at once, only a press moves.
pub fn action(id: impl Into<ElementId>, name: impl Into<SharedString>, hover: Hsla) -> Button {
    text(plain_button(id, name), 500, 13., 18.)
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(32.))
        .px(px(10.))
        .rounded(radius::LG)
        .hover(move |button| button.bg(hover))
        .transition_eased(Duration::ZERO)
        .press_pace(gpui_kit::PressPace::Even(Duration::from_millis(150)))
        .active(|button| button.scale(0.97))
}

/// An [`action`] over the whole width.
pub fn wide_action(id: impl Into<ElementId>, name: impl Into<SharedString>, cx: &App) -> Button {
    action(id, name, hover(cx)).w_full().min_w_0().text_color(fade(look(cx).foreground, 0.8))
}

/// `ROW`: a line that is a button, over the whole width.
pub fn row(id: impl Into<ElementId>, name: impl Into<SharedString>, cx: &App) -> Button {
    wide_action(id, name, cx).transition_colors(Duration::ZERO).press_pace(gpui_kit::PressPace::Even(duration::FAST))
}

/// `SMALL_TEXT`, 11 px.
pub fn small<E: Styled>(element: E, cx: &App) -> E {
    crate::look::page::text(element, 500, 11., 18.).text_color(look(cx).text_muted)
}

/// `PILL`: a small filled button.
pub fn pill(id: impl Into<ElementId>, label: impl Into<SharedString>, danger: bool, cx: &App) -> Button {
    let label = label.into();
    let look = look(cx);
    let button = text(plain_button(id, label.clone()), 500, 12., 16.).flex().flex_none().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(radius::MD).child(label);
    if danger {
        let red = look.danger;
        return button.bg(fade(red, 0.1)).text_color(red).hover(move |button| button.bg(fade(red, 0.15)));
    }
    let strong = look.foreground;
    button.bg(hover(cx)).text_color(fade(strong, 0.8)).hover(move |button| button.text_color(strong))
}

/// `Tip`: shows beside a control, at its left.
pub fn tip(content: impl Into<SharedString>, cx: &App) -> Tooltip {
    dressed(Tooltip::text(content), cx)
}

/// The same for a title over quiet lines.
pub fn tip_lines(title: impl Into<SharedString>, lines: Vec<String>, cx: &App) -> Tooltip {
    let title = title.into();
    let tooltip = Tooltip::rich(move |_, cx| {
        let look = look(cx);
        text(div(), 400, 12., 16.)
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_w(px(288.))
            .text_color(look.text_muted)
            .child(div().font_weight(FontWeight::MEDIUM).text_color(look.foreground).child(title.clone()))
            .children(lines.clone())
    });
    dressed(tooltip, cx)
}

fn dressed(tooltip: Tooltip, cx: &App) -> Tooltip {
    let look = look(cx);
    tooltip.side(Placement::Left).max_w(px(320.)).border_color(look.border).bg(look.surface_raised).px(px(8.)).py(px(4.)).text_color(look.foreground)
}

/// `IconAction`: 24 px, with its name in a tooltip.
pub fn icon_action(id: impl Into<ElementId>, label: impl Into<SharedString>, danger: bool, child: impl IntoElement, cx: &App) -> Button {
    let label = label.into();
    let color = if danger { look(cx).danger } else { fade(look(cx).foreground, 0.8) };
    let over = hover(cx);
    let button =
        plain_button(id, label.clone()).flex().flex_none().items_center().justify_center().size(px(24.)).rounded(radius::MD).text_color(color).hover(move |button| button.bg(over)).child(child);
    tip(label, cx).on(button)
}

/// `StopAction`: the filled square that stops something. It shows while its row, the group `row`, is under the pointer
/// or holds the focus.
pub fn stop_action(label: impl Into<SharedString>, disabled: bool, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let red = look(cx).danger;
    let square = div().size(px(10.)).rounded(px(2.)).bg(red);
    let button = icon_action("stop", label, true, square, cx).disabled(disabled).when(disabled, |button| button.opacity(0.5)).on_click(click);
    div().absolute().top(px(0.)).bottom(px(0.)).right(px(4.)).flex().items_center().opacity(0.).group_hover("row", |stop| stop.opacity(1.)).child(button)
}

/// `TitledSection`: a block of the card with a heading and what can be done with it. `name` says it when the title
/// has a count.
pub fn section(name: impl Into<SharedString>, title: Option<SharedString>, actions: Vec<AnyElement>, cx: &App) -> Stateful<Div> {
    let name = name.into();
    let heading = title.map(|title| {
        let words = small(div(), cx).id("heading").role(Role::Heading).aria_level(3).aria_label(title.clone()).min_w_0().truncate().child(title);
        let actions = (!actions.is_empty()).then(|| div().flex().flex_none().items_center().gap(px(2.)).children(actions));
        div().mb(px(4.)).flex().min_h(px(32.)).min_w_0().items_center().justify_between().gap(px(8.)).px(px(10.)).child(words).children(actions)
    });
    div().id(ElementId::Name(name.clone())).role(Role::Region).aria_label(name).flex().flex_col().children(heading)
}

/// `MoreRow`: "Show 4 more" and "Show less".
pub fn more_row(hidden: usize, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Button {
    let words: SharedString = if hidden > 0 { format!("Show {hidden} more").into() } else { "Show less".into() };
    row("more", words.clone(), cx)
        .active(|button| button.scale(1.))
        .aria_expanded(hidden == 0)
        .text_color(look(cx).text_muted)
        .child(icon(if hidden > 0 { "chevron-down" } else { "chevron-up" }, 16.))
        .child(words)
        .on_click(click)
}

/// How high the lists of the card are together, in one drawing of it. They grow with the work and scroll: opening one
/// must not fold the rest of the card away.
#[derive(Clone, Default)]
pub struct Lists(Rc<Cell<f32>>);

impl Lists {
    pub fn clear(&self) {
        self.0.set(0.);
    }

    pub fn height(&self) -> f32 {
        self.0.get()
    }

    /// Counts `list` among them.
    pub fn count(&self, list: impl IntoElement) -> Div {
        let sum = self.0.clone();
        let measure = canvas(move |bounds, _, _| sum.set(sum.get() + f32::from(bounds.size.height)), |_, _, _, _| {});
        div().relative().flex().flex_col().child(measure.absolute().inset_0()).child(list)
    }
}
