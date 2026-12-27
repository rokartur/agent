//! The controls of these pages that the web interface left to the browser: a bare checkbox and select, a `<details>`,
//! and a text in the monospaced font. They look as Chromium draws them on macOS.

use std::rc::Rc;

use gpui_kit::base::{self, CheckboxState};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, FocusHandle, Hsla, SharedString, Stateful, Window, canvas, div, point, px, rgb};

use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::menu::{Item, Menu};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::{focus_ring, focus_visible, part};

/// `<label><input type="checkbox"> …</label>`: a press on the label toggles it too.
pub fn check(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool, disabled: bool, label: impl IntoElement, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> impl IntoElement {
    Check { id: id.into(), name: name.into(), on, disabled, label: label.into_any_element(), change: Rc::new(change) }
}

#[derive(IntoElement)]
struct Check {
    id: ElementId,
    name: SharedString,
    on: bool,
    disabled: bool,
    label: AnyElement,
    change: Rc<dyn Fn(bool, &mut Window, &mut App)>,
}

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(3.), 0., 1., cx));
        let dark = look(cx).dark;
        let (border, ground): (Hsla, Hsla) = match (self.on, dark) {
            (true, false) => (rgb(0x0075ff).into(), rgb(0x0075ff).into()),
            (true, true) => (rgb(0x99c8ff).into(), rgb(0x99c8ff).into()),
            (false, false) => (rgb(0x767676).into(), rgb(0xffffff).into()),
            (false, true) => (rgb(0x858585).into(), rgb(0x3b3b3b).into()),
        };
        let glyph: Hsla = if dark { rgb(0x3b3b3b).into() } else { rgb(0xffffff).into() };
        let (on, pressed, changed) = (self.on, self.change.clone(), self.change);
        let square = base::Checkbox::new(self.id.clone())
            .state(if on { CheckboxState::Checked } else { CheckboxState::Unchecked })
            .disabled(self.disabled)
            .track_focus(&focus)
            .accessibility_label(self.name)
            .relative()
            .flex_none()
            .size(px(13.))
            .rounded(px(2.5))
            .border_1()
            .border_color(border)
            .bg(ground)
            .when(self.disabled, |square| square.opacity(0.5))
            .on_change(move |_, _, window, cx| changed(!on, window, cx))
            .when(on, |square| square.child(tick(glyph)))
            .children(ring);
        let label = div().id(part(&self.id, "label")).min_w_0().child(self.label).when(!self.disabled, |label| label.on_click(move |_, window, cx| pressed(!on, window, cx)));
        div().flex().items_center().gap(px(8.)).child(square).child(label)
    }
}

fn tick(color: Hsla) -> impl IntoElement {
    let draw = move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, (), window: &mut Window, _: &mut App| {
        let mut path = gpui_kit::PathBuilder::stroke(px(1.8));
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        path.move_to(at(2.2, 5.7));
        path.line_to(at(4.6, 8.2));
        path.line_to(at(8.8, 2.8));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), draw).absolute().inset_0()
}

fn focus_of(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// `<select>`, its value and an arrow; the options are `(value, label)`.
pub fn select(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    value: &str,
    options: Vec<(SharedString, SharedString)>,
    disabled: bool,
    change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (id, name, value, change) = (id.into(), name.into(), SharedString::from(value.to_string()), Rc::new(change));
    let shown = options.iter().find(|(option, _)| *option == value).map(|(_, label)| label.clone()).unwrap_or_default();
    let button = part(&id, "button");
    Menu::new(id)
        .disabled(disabled)
        .trigger(move |trigger| {
            // The focus must be tracked by the button itself: the menu opens from it with the keyboard.
            base::Button::new(button)
                .track_focus(&trigger.focus)
                .disabled(disabled)
                .accessibility_label(format!("{name}: {shown}"))
                .flex()
                .items_center()
                .gap(px(2.))
                .when(disabled, |button| button.opacity(0.7))
                .child(shown)
                .child(icon("chevron-down", 13.))
        })
        .content(move |items, _, _| {
            items.items(options.iter().map(|(option, label)| {
                let (option, change) = (option.clone(), change.clone());
                Item::new(label.clone()).checked(option == value).on_select(move |window, cx| change(&option, window, cx))
            }))
        })
}

/// `<details>`: a line that shows and hides what is under it; it keeps its state while it is on screen.
#[derive(IntoElement)]
pub struct Details {
    id: ElementId,
    summary: SharedString,
    content: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

impl Details {
    pub fn new<E: IntoElement>(id: impl Into<ElementId>, summary: impl Into<SharedString>, content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Details {
        Details { id: id.into(), summary: summary.into(), content: Rc::new(move |window, cx| content(window, cx).into_any_element()) }
    }
}

impl RenderOnce for Details {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = window.use_keyed_state(part(&self.id, "open"), cx, |_, _| false);
        let shown = *open.read(cx);
        let focus = focus_of(&self.id, window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
        let summary = base::Button::new(self.id.clone())
            .track_focus(&focus)
            .accessibility_label(self.summary.clone())
            .aria_expanded(shown)
            .relative()
            .flex()
            .w_full()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .on_click(move |_, _, cx| open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            }))
            .child(marker(shown, look(cx).foreground))
            .child(self.summary)
            .children(ring);
        div().flex().flex_col().child(text(summary, 400, 14., 20.)).children(shown.then(|| (self.content)(window, cx)))
    }
}

/// The disclosure triangle of a list marker.
fn marker(open: bool, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = gpui_kit::PathBuilder::fill();
            let [a, b, c] = if open { [at(0., 2.5), at(9., 2.5), at(4.5, 8.)] } else { [at(1.5, 0.5), at(8., 5.), at(1.5, 9.5)] };
            path.move_to(a);
            path.line_to(b);
            path.line_to(c);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(px(10.))
}

/// An element whose text is in the interface's monospaced font.
pub fn mono<E: Styled>(element: E, cx: &App) -> E {
    element.font(look(cx).mono.clone())
}

/// `<pre>` that wraps: a script or an output, in a box that scrolls past `height`.
pub fn pre(id: impl Into<ElementId>, name: impl Into<SharedString>, content: impl Into<SharedString>, height: f32, cx: &App) -> ScrollArea {
    let content = text(div(), 400, 12., 16.).whitespace_normal().child(content.into());
    ScrollArea::plain(id, ScrollbarAxis::Vertical).name(name).max_h(px(height)).child(mono(content, cx))
}

/// `text-sm`.
pub fn small(element: Div) -> Div {
    text(element, 400, 14., 20.)
}

/// `text-xs text-secondary`.
pub fn note(content: impl IntoElement, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(content)
}

/// A line a screen reader hears when it appears: `role="alert"`, in the danger color.
pub fn alert(id: impl Into<ElementId>, message: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    small(div()).id(id).role(gpui_kit::Role::Alert).text_color(look(cx).danger).child(message.into())
}

/// `role="status"`.
pub fn status(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Stateful<Div> {
    small(div()).id(id).role(gpui_kit::Role::Status).child(message.into())
}

