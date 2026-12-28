//! The controls of these pages that the web interface left to the browser: a bare checkbox and select, a `<details>`,
//! and a text in the monospaced font. They look as Chromium draws them on macOS.

use std::rc::Rc;

use gpui_kit::base::{self, CheckboxState};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, HighlightStyle, Hsla, SharedString, Stateful, StyledText, Subscription, Window, canvas, div, point, px, rgb};

use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::InputState;
use crate::ui::kit::label::Label;
use crate::ui::kit::markdown::prose;
use crate::ui::kit::menu::{Item, Menu};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::TextareaState;
use crate::ui::kit::{focus_ring, focus_visible, part};

/// `<label><input type="checkbox"> …</label>`: a press on the label toggles it too.
pub fn check(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool, disabled: bool, label: impl IntoElement, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> impl IntoElement {
    Check { id: id.into(), name: name.into(), on, disabled, label: label.into_any_element(), change: Rc::new(change), gap: 8. }
}

/// `check` with its name for a label, 4 px beside the box.
pub fn close_check(id: impl Into<ElementId>, name: SharedString, on: bool, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> impl IntoElement {
    Check { id: id.into(), name: name.clone(), on, disabled: false, label: name.into_any_element(), change: Rc::new(change), gap: 4. }
}

#[derive(IntoElement)]
struct Check {
    id: ElementId,
    name: SharedString,
    on: bool,
    disabled: bool,
    label: AnyElement,
    change: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    gap: f32,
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
        div().flex().items_center().gap(px(self.gap)).child(square).child(label)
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
    let (button, now) = (part(&id, "button"), value.clone());
    Menu::new(id)
        .disabled(disabled)
        .trigger(move |trigger| {
            // The focus must be tracked by the button itself: the menu opens from it with the keyboard.
            base::Button::new(button)
                .role(gpui_kit::Role::ComboBox)
                .track_focus(&trigger.focus)
                .disabled(disabled)
                .accessibility_label(name)
                .aria_value(shown.clone())
                .data("tag", "select")
                .data("value", now)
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
                Item::new(label.clone()).value(option.clone()).checked(option == value).on_select(move |window, cx| change(&option, window, cx))
            }))
        })
}

/// `<details>`: a line that shows and hides what is under it; it keeps its state while it is on screen.
#[derive(IntoElement)]
pub struct Details {
    id: ElementId,
    summary: SharedString,
    leading: Option<AnyElement>,
    strong: bool,
    fine: bool,
    content: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

impl Details {
    /// A picture before the summary.
    pub fn leading(mut self, leading: impl IntoElement) -> Details {
        self.leading = Some(leading.into_any_element());
        self
    }

    /// `font-medium` on the summary.
    pub fn strong(mut self) -> Details {
        self.strong = true;
        self
    }

    /// `text-xs` on the summary.
    pub fn fine(mut self) -> Details {
        self.fine = true;
        self
    }

    pub fn new<E: IntoElement>(id: impl Into<ElementId>, summary: impl Into<SharedString>, content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Details {
        Details { id: id.into(), summary: summary.into(), leading: None, strong: false, fine: false, content: Rc::new(move |window, cx| content(window, cx).into_any_element()) }
    }
}

impl RenderOnce for Details {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = window.use_keyed_state(part(&self.id, "open"), cx, |_, _| false);
        let shown = *open.read(cx);
        let focus = focus_of(&self.id, window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
        let (size, line) = if self.fine { (12., 16.) } else { (14., 20.) };
        // The triangle stands on the line of the words; beside a picture the browser lifts it.
        let foot = if self.leading.is_some() { 9.35 } else { 10. - (14. - size) * 0.2 };
        let summary = base::Button::new(self.id.clone())
            .track_focus(&focus)
            .accessibility_label(self.summary.clone())
            .aria_expanded(shown)
            .data("tag", "summary")
            .relative()
            .flex()
            .w_full()
            .items_center()
            .justify_start()
            .gap(px(size * 0.854 - 10.))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                open.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                })
            })
            .child(marker(shown, size, foot))
            // In the browser the middle of a picture and its words sits a little under the middle of the line.
            .child(div().flex().items_center().gap(px(8.)).when(self.leading.is_some(), |words| words.h(px(21.5)).pt(px(1.5))).children(self.leading).child(self.summary))
            .children(ring);
        let weight = if self.strong { 500 } else { 400 };
        div().flex().flex_col().child(text(summary, weight, size, line)).children(shown.then(|| (self.content)(window, cx)))
    }
}

/// The disclosure triangle of a list marker, in the color of the text of `size` it stands before; `foot` is its lowest line.
fn marker(open: bool, size: f32, foot: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = gpui_kit::PathBuilder::fill();
            let (long, short) = (size * 0.657, size * 0.564);
            let [a, b, c] = if open {
                let top = foot - (long + short) / 2.;
                [at(0., top), at(long, top), at(long / 2., top + short)]
            } else {
                [at(0., foot - long), at(short, foot - long / 2.), at(0., foot)]
            };
            path.move_to(a);
            path.line_to(b);
            path.line_to(c);
            path.close();
            let color = window.text_style().color;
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

/// A [`note`] of more than one line, which the web's paragraphs end without a word alone.
pub fn paragraph(words: &'static str, cx: &App) -> impl IntoElement + use<> {
    prose(words, 12., 16., look(cx).text_secondary).pretty()
}

/// `<ul>` with a name: `element` lays out its rows.
pub fn list(name: &'static str, element: Div, rows: impl IntoIterator<Item = impl IntoElement>) -> Stateful<Div> {
    let rows = rows.into_iter().enumerate().map(|(at, row)| div().id(("item", at)).role(gpui_kit::Role::ListItem).child(row));
    element.id(name).role(gpui_kit::Role::List).aria_label(name).children(rows)
}

/// A line a screen reader hears when it appears: `role="alert"`, in the danger color.
pub fn alert(id: impl Into<ElementId>, message: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    small(div()).id(id).role(gpui_kit::Role::Alert).text_color(look(cx).danger).child(message.into())
}

/// `role="status"`.
pub fn status(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Stateful<Div> {
    small(div()).id(id).role(gpui_kit::Role::Status).child(message.into())
}

/// `<h1>` to `<h6>`: a title a screen reader can go to.
pub fn heading(level: usize, title: impl Into<SharedString>, element: Div) -> Stateful<Div> {
    let title: SharedString = title.into();
    element.id(title.clone()).role(gpui_kit::Role::Heading).aria_level(level).aria_label(title.clone()).child(title)
}

/// A small button, `size="sm"`.
pub fn small_button(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> Button {
    Button::new(id).size_of(Size::Sm).variant(variant).label(label)
}

/// The buttons at the end of a dialog.
pub fn footer() -> Div {
    div().flex().justify_end().gap(px(8.))
}

/// A line of a list one can choose, as the web's lists of refs, worktrees and actions draw it. A caller whose lines are
/// choices also says so to a screen reader, with [`option`] or `aria_toggled`.
pub fn row(id: impl Into<ElementId>, name: impl Into<SharedString>, chosen: bool, disabled: bool, window: &mut Window, cx: &mut App) -> base::Button {
    let id = id.into();
    let focus = focus_of(&id, window, cx);
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 0., cx));
    let muted = look(cx).surface_muted;
    text(base::Button::new(id), 400, 14., 20.)
        .track_focus(&focus)
        .disabled(disabled)
        .accessibility_label(name)
        .relative()
        .flex()
        .w_full()
        .rounded(radius::MD)
        .px(px(8.))
        .py(px(4.))
        .when(chosen, |row| row.bg(muted))
        .when(disabled, |row| row.opacity(0.5))
        .when(!disabled, |row| row.cursor_pointer().hover(move |style| style.bg(muted)))
        .children(ring)
}

/// A [`row`] of a [`listbox`].
pub fn option(line: base::Button, chosen: bool) -> base::Button {
    line.role(gpui_kit::Role::ListBoxOption).aria_selected(chosen)
}

/// `<ul role="listbox">` of [`option`]s, that scrolls past 288 px.
pub fn listbox(id: &'static str, name: &'static str, rows: impl IntoIterator<Item = impl IntoElement>) -> ScrollArea {
    let list = div().id("options").role(gpui_kit::Role::ListBox).aria_label(name).flex().flex_col().gap(px(2.)).children(rows);
    ScrollArea::plain(id, ScrollbarAxis::Vertical).max_h(px(288.)).child(list)
}

/// One line of text being written, whose view hears of each edit.
pub struct Text {
    pub state: Entity<InputState>,
    _events: Subscription,
}

impl Text {
    pub fn new<V: 'static>(
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<V>,
        mut heard: impl FnMut(&mut V, &InputEvent, SharedString, &mut Window, &mut Context<V>) + 'static,
    ) -> Text {
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
        let events = cx.subscribe_in(&state, window, move |view, state, event: &InputEvent, window, cx| {
            let value = state.read(cx).value();
            heard(view, event, value, window, cx);
        });
        Text { state, _events: events }
    }

    pub fn value(&self, cx: &App) -> SharedString {
        self.state.read(cx).value()
    }

    pub fn set(&self, value: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let value: SharedString = value.into();
        self.state.update(cx, |state, cx| state.set_value(value, window, cx));
    }
}

/// Many lines of text being written.
pub struct Area {
    pub state: Entity<TextareaState>,
    _events: Subscription,
}

impl Area {
    pub fn new<V: 'static>(
        value: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<V>,
        mut changed: impl FnMut(&mut V, SharedString, &mut Window, &mut Context<V>) + 'static,
    ) -> Area {
        let state = cx.new(|cx| TextareaState::new(window, cx).rows(rows).placeholder(placeholder).default_value(value));
        let events = cx.subscribe_in(&state, window, move |view, state, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value();
                changed(view, value, window, cx);
            }
        });
        Area { state, _events: events }
    }

    pub fn value(&self, cx: &App) -> SharedString {
        self.state.read(cx).value()
    }
}

/// A sentence with a name in the monospaced font in it, that wraps as one text.
pub fn sentence(before: &str, name: &str, after: &str, cx: &App) -> StyledText {
    let at = before.len()..before.len() + name.len();
    // A font of its own reaches only a whole run, so the name is made one first.
    let run = (at.clone(), HighlightStyle::default());
    StyledText::new(format!("{before}{name}{after}")).with_highlights([run]).with_font_family_overrides([(at, look(cx).mono.family.clone())])
}

/// The same with a path, which a line may end anywhere in.
pub fn with_path(before: &str, path: &str, after: &str, cx: &App) -> Label {
    let at = before.len()..before.len() + path.len();
    Label::new(format!("{before}{path}{after}")).code(at, look(cx).mono.family.clone())
}
