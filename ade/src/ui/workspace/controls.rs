//! The buttons of the title bar and what drags the window (`window-controls.tsx`, `window.css`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Div, MouseButton, Pixels, SharedString, Stateful, Window, WindowControlArea, div};

use crate::look::page::px;
use crate::look::{fade, look, radius};
use crate::ui::icons::icon;
use crate::ui::kit::overlay::Trigger;
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::kit::{focus_ring, focus_visible};

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.window-tool`: a glyph of 16 px in a square of 28. Without a click it is disabled.
#[derive(IntoElement)]
pub struct Tool {
    id: &'static str,
    label: &'static str,
    title: Option<&'static str>,
    icon: &'static str,
    glyph: f32,
    corners: Pixels,
    pressed: Option<bool>,
    command: Option<&'static str>,
    click: Option<Click>,
}

impl Tool {
    pub fn new(label: &'static str, icon: &'static str) -> Tool {
        Tool { id: label, label, title: None, icon, glyph: 16., corners: radius::MD.into(), pressed: None, command: None, click: None }
    }

    /// It stays the same button under another label.
    pub fn id(mut self, id: &'static str) -> Tool {
        self.id = id;
        self
    }

    /// What the pointer reads, when it is not the label.
    pub fn title(mut self, title: &'static str) -> Tool {
        self.title = Some(title);
        self
    }

    /// The command that does the same, whose key the tooltip shows.
    pub fn command(mut self, command: &'static str) -> Tool {
        self.command = Some(command);
        self
    }

    /// The glyph at 14 px.
    pub fn small(mut self) -> Tool {
        self.glyph = 14.;
        self
    }

    /// With the rounder corners of the sidebar's tools.
    pub fn round(mut self) -> Tool {
        self.corners = radius::LG.into();
        self
    }

    pub fn pressed(mut self, pressed: bool) -> Tool {
        self.pressed = Some(pressed);
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Tool {
        self.click = Some(Rc::new(click));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let (label, title) = (crate::i18n::tr(self.label, cx), crate::i18n::tr(self.title.unwrap_or(self.label), cx));
        let ring = focus_visible(&focus, window).then(|| focus_ring(self.corners, 0., 1., cx));
        let look = look(cx);
        let (over, held, color) = (fade(look.foreground, 0.07), fade(look.foreground, 0.12), look.foreground);
        let button = base::Button::new(self.id)
            .track_focus(&focus)
            .accessibility_label(label)
            .disabled(self.click.is_none())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(self.corners)
            .transition_eased(Duration::from_millis(120))
            .when_some(self.pressed, |tool, pressed| tool.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .when(self.pressed == Some(true), |tool| tool.bg(over).text_color(color))
            .when(self.click.is_none(), |tool| tool.opacity(0.5))
            .when_some(self.click, |tool, click| {
                tool.cursor_pointer().hover(move |style| style.bg(over).text_color(color)).active(move |style| style.bg(held)).on_click(move |event, window, cx| click(event, window, cx))
            })
            .child(icon(self.icon, self.glyph))
            .children(ring);
        Tooltip::text(title).keys(self.command.map(|command| Keys::Command(command.into()))).on(button)
    }
}

/// A round [`Tool`] that opens a menu or a popover, lit while that is open.
#[derive(IntoElement)]
pub struct Opener {
    pub id: &'static str,
    pub label: SharedString,
    pub trigger: Trigger,
    pub sign: AnyElement,
    /// A dot in its corner, that what it opens is not as it came.
    pub dot: bool,
}

impl RenderOnce for Opener {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Trigger { open, focus } = self.trigger;
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 0., 1., cx));
        let look = look(cx);
        let (over, held, color, info) = (fade(look.foreground, 0.07), fade(look.foreground, 0.12), look.foreground, look.info);
        let button = base::Button::new(self.id)
            .track_focus(&focus)
            .accessibility_label(self.label.clone())
            .aria_expanded(open)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(radius::LG)
            .transition_eased(Duration::from_millis(120))
            .when(open, |tool| tool.bg(over).text_color(color))
            .hover(move |style| style.bg(over).text_color(color))
            .active(move |style| style.bg(held))
            .child(self.sign)
            .when(self.dot, |tool| tool.child(div().absolute().top(px(4.)).right(px(4.)).size(px(6.)).rounded_full().bg(info)))
            .children(ring);
        Tooltip::text(self.label).on(button)
    }
}

#[cfg(target_os = "linux")]
thread_local! {
    /// The button went down on a title bar and the pointer has not moved since.
    static PRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a title bar does: a press on the element itself moves the window, a double click zooms it.
pub fn drags_window(bar: Stateful<Div>) -> Stateful<Div> {
    // The window manager of Linux takes the pointer over. After a click it would do so with the button already up, and
    // the window would follow the pointer: it is asked only once the pointer moves.
    #[cfg(target_os = "linux")]
    let bar = bar.on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.set(false)).on_mouse_move(|event, window, _| {
        if PRESSED.take() && event.dragging() {
            window.start_window_move();
        }
    });
    bar.window_control_area(WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |event, window, _| {
        // A control in it took the press, or a bar inside this one.
        if window.default_prevented() {
            return;
        }
        window.prevent_default();
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            #[cfg(target_os = "linux")]
            PRESSED.set(true);
            #[cfg(not(target_os = "linux"))]
            window.start_window_move();
        }
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::base::Root;
    use gpui_kit::{Context, Modifiers, TestAppContext, div, point};

    use super::*;

    struct Bar(Rc<Cell<usize>>);

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Bar>) -> impl IntoElement {
            let clicks = self.0.clone();
            drags_window(div().id("bar")).size_full().child(drags_window(div().id("inner")).size_full().child(Tool::new("One", "x").on_click(move |_, _, _| clicks.set(clicks.get() + 1))))
        }
    }

    /// The window of a test cannot be moved: it panics when it is asked to.
    #[gpui_kit::test]
    fn a_press_on_a_control_of_the_title_bar_does_not_move_the_window(cx: &mut TestAppContext) {
        let clicks = Rc::new(Cell::new(0));
        let counted = clicks.clone();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::kit::install(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            crate::look::install(crate::look::Choice::default(), window, cx);
            let bar = cx.new(|_| Bar(counted));
            Root::new(bar, window, cx)
        });
        cx.run_until_parked();
        cx.simulate_click(point(px(14.), px(14.)), Modifiers::default());
        assert_eq!(clicks.get(), 1);
    }
}
