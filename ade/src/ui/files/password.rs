//! The form that asks for a file's password (`file-password.tsx`). What is typed goes to the one opening that asked for it
//! and is kept nowhere.

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Focusable as _, Hsla, Rgba, Role, Subscription, Window, div, px, transparent_black, white};

use crate::i18n::tr;
use crate::look::{fade, look, radius, shadow, text};
use crate::ui::kit::button::Button;
use crate::ui::kit::input::{Input, InputContentType, InputState};

/// The longest password a document may have, as its reader counts it.
const MAX: usize = 1024;

pub struct Password(pub String);

pub struct Unlock {
    field: Entity<InputState>,
    incorrect: bool,
    _entered: Subscription,
}

impl EventEmitter<Password> for Unlock {}

impl Unlock {
    /// `incorrect` after a password that did not open the file; the field takes the keyboard then.
    pub fn new(incorrect: bool, window: &mut Window, cx: &mut Context<Unlock>) -> Unlock {
        let field = cx.new(|cx| InputState::new(window, cx).masked(true).validate(|text, _| text.encode_utf16().count() <= MAX));
        let entered = cx.subscribe_in(&field, window, |this: &mut Unlock, _, event: &kit::InputEvent, window, cx| {
            if matches!(event, kit::InputEvent::PressEnter { .. }) {
                this.send(window, cx);
            }
        });
        let focus = field.focus_handle(cx);
        window.on_next_frame(move |window, cx| {
            if incorrect || !window.has_focus() {
                focus.focus(window, cx);
            }
        });
        Unlock { field, incorrect, _entered: entered }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Unlock>) {
        let password = self.field.read(cx).value().to_string();
        self.field.update(cx, |field, cx| field.set_value("", window, cx));
        if !password.is_empty() {
            cx.emit(Password(password));
        }
    }
}

impl Render for Unlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Unlock>) -> impl IntoElement {
        let line = tr(if self.incorrect { "Incorrect password. Try again." } else { "This file requires a password." }, cx);
        let look = look(cx);
        let primary = look.window_primary;
        // `--window-shadow`, and `brightness(1.1)` under the pointer.
        let light = if look.dark { 0.12 } else { 0.16 };
        let under = shadow(0.24, 1., 2., 0.);
        let drop = if look.dark { under } else { gpui_kit::BoxShadow { color: fade(primary, 0.24), ..under } };
        let bright = Rgba::from(primary);
        let bright: Hsla = Rgba { r: (bright.r * 1.1).min(1.), g: (bright.g * 1.1).min(1.), b: (bright.b * 1.1).min(1.), a: bright.a }.into();
        let edge = if self.field.focus_handle(cx).contains_focused(window, cx) { look.ring } else { look.border_strong };
        let field = Input::new(&self.field, tr("File password", cx)).content(InputContentType::Password).min_h(px(30.)).rounded(radius::LG).border_0().bg(transparent_black()).px(px(11.));
        let field = div()
            .flex_1()
            .min_w_0()
            .rounded(radius::LG)
            .border_1()
            .border_color(edge)
            .bg(if look.dark { white().opacity(0.04) } else { look.background })
            .shadow(vec![shadow(0.05, 1., 2., 0.)])
            .child(field);
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .p(px(16.))
            .child(text(div(), 400, 14., 20.).id("status").role(if self.incorrect { Role::Alert } else { Role::Status }).aria_label(line.clone()).child(line))
            .child(
                div().flex().w_full().max_w(px(320.)).items_center().gap(px(8.)).child(field).child(
                    Button::new("unlock")
                        .h(px(32.))
                        .rounded(radius::LG)
                        .px(px(11.))
                        .border_color(primary)
                        .bg(primary)
                        .text_color(white())
                        .shadow(vec![gpui_kit::BoxShadow { color: white().opacity(light), inset: true, ..shadow(0., 1., 0., 0.) }, drop])
                        .hovered(move |style| style.bg(bright).border_color(bright))
                        .label(tr("Unlock", cx))
                        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                ),
            )
    }
}
