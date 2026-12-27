//! The buttons of the title bar and what drags the window (`window-controls.tsx`, `window.css`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Div, MouseButton, Pixels, SharedString, Stateful, Window, WindowControlArea, px};

use crate::look::{fade, look, radius};
use crate::ui::icons::icon;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.window-tool`: a glyph of 16 px in a square of 28. Without a click it is disabled.
#[derive(IntoElement)]
pub struct Tool {
    label: &'static str,
    title: Option<&'static str>,
    icon: &'static str,
    glyph: f32,
    side: f32,
    corners: Pixels,
    pressed: Option<bool>,
    click: Option<Click>,
}

impl Tool {
    pub fn new(label: &'static str, icon: &'static str) -> Tool {
        Tool { label, title: None, icon, glyph: 16., side: 28., corners: radius::MD.into(), pressed: None, click: None }
    }

    /// What the pointer reads, when it is not the label.
    pub fn title(mut self, title: &'static str) -> Tool {
        self.title = Some(title);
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

    /// A square of 32, for the sidebar's footer.
    pub fn large(mut self) -> Tool {
        self.side = 32.;
        self.round()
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
        let focus = window.use_keyed_state(self.label, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let (label, title) = (crate::i18n::tr(self.label, cx), crate::i18n::tr(self.title.unwrap_or(self.label), cx));
        let ring = focus_visible(&focus, window).then(|| focus_ring(self.corners, 0., 1., cx));
        let look = look(cx);
        let (over, held, color) = (fade(look.foreground, 0.07), fade(look.foreground, 0.12), look.foreground);
        let button = base::Button::new(self.label)
            .track_focus(&focus)
            .accessibility_label(label)
            .disabled(self.click.is_none())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.side))
            .rounded(self.corners)
            .transition_colors(Duration::from_millis(120))
            .when_some(self.pressed, |tool, pressed| tool.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .when(self.pressed == Some(true), |tool| tool.bg(over).text_color(color))
            .when(self.click.is_none(), |tool| tool.opacity(0.5))
            .when_some(self.click, |tool, click| {
                tool.cursor_pointer().hover(move |style| style.bg(over).text_color(color)).active(move |style| style.bg(held)).on_click(move |event, window, cx| click(event, window, cx))
            })
            .child(icon(self.icon, self.glyph))
            .children(ring);
        tooltip::tip(button, title)
    }
}

/// What a title bar does: a press on the element itself moves the window, a double click zooms it.
pub fn drags_window(bar: Stateful<Div>) -> Stateful<Div> {
    bar.window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

/// The keys of `Tool`s and titles, for a menu item: its text and its icon.
#[derive(Clone)]
pub struct Entry {
    pub label: &'static str,
    pub icon: &'static str,
    pub choose: Rc<dyn Fn(&mut Window, &mut App)>,
}

pub fn words(text: &'static str, cx: &App) -> SharedString {
    crate::i18n::tr(text, cx)
}
