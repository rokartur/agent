//! A find field over a view: Enter steps to the next match, shift+Enter back, Escape closes (`find-bar.tsx`). The
//! terminal, the browser, the files and the review show it.

use std::rc::Rc;

use gpui_kit::component::input::{self as kit, Escape, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, KeyDownEvent, Role, SharedString, Subscription, Window, div, px};

use crate::i18n::tr;
use crate::look::{look, radius, shadow, text};
use crate::ui::icons::icon;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};

/// What the user does in the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    /// The text changed.
    Query,
    Next,
    Previous,
    Close,
}

type Act = Rc<dyn Fn(Find, &mut Window, &mut App)>;

/// The open bar of a view.
pub struct FindBar {
    pub input: Entity<InputState>,
    pub count: SharedString,
    label: &'static str,
    act: Act,
    _typed: Subscription,
}

impl FindBar {
    /// Opens the bar called `label`, an English message, with the keyboard in it.
    pub fn new<V: 'static>(label: &'static str, window: &mut Window, cx: &mut Context<V>, act: impl Fn(&mut V, Find, &mut Window, &mut Context<V>) + 'static) -> FindBar {
        let view = cx.weak_entity();
        let act: Act = Rc::new(move |find, window, cx| {
            let _ = view.update(cx, |view, cx| act(view, find, window, cx));
        });
        let placeholder = tr(label, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let heard = act.clone();
        let typed = window.subscribe(&input, cx, move |_, event: &InputEvent, window, cx| match event {
            InputEvent::Change => heard(Find::Query, window, cx),
            InputEvent::PressEnter { shift, .. } => heard(if *shift { Find::Previous } else { Find::Next }, window, cx),
            _ => {}
        });
        let bar = FindBar { input, count: SharedString::default(), label, act, _typed: typed };
        bar.focus(window, cx);
        bar
    }

    /// Takes the keyboard with everything written so far selected.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn render(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let look = look(cx);
        let (border, surface, secondary) = (look.border, look.surface, look.text_secondary);
        let label = tr(self.label, cx);
        let escape = self.act.clone();
        let pressed = self.act.clone();
        let count = if self.input.read(cx).value().is_empty() { SharedString::default() } else { self.count.clone() };
        let field = kit::Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false).aria_label(label).p_0().px_2().h(px(20.)).text_size(px(13.)).line_height(px(19.5));
        div()
            .id("find-bar")
            .role(Role::Search)
            .absolute()
            .top_2()
            .right_4()
            .flex()
            .items_center()
            .gap_1()
            .rounded(radius::LG)
            .border_1()
            .border_color(border)
            .bg(surface)
            .p_1()
            .shadow(vec![shadow(0.1, 4., 6., -1.), shadow(0.1, 2., 4., -2.)])
            .occlude()
            .on_action(move |_: &Escape, window, cx| escape(Find::Close, window, cx))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    pressed(Find::Close, window, cx);
                }
            })
            .child(div().w(px(200.)).flex_none().child(field))
            .child(text(div(), 400, 12., 16.).id("count").role(Role::Status).flex_none().w(px(72.)).text_color(secondary).child(count))
            .child(self.step("Previous match", "chevron-up", Find::Previous, window, cx))
            .child(self.step("Next match", "chevron-down", Find::Next, window, cx))
            .child(self.step("Close find", "close", Find::Close, window, cx))
    }

    fn step(&self, label: &'static str, glyph: &str, find: Find, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let act = self.act.clone();
        tool(label, tr(label, cx), glyph, window, cx).on_click(move |_, window, cx| act(find, window, cx))
    }
}

/// `IconButton` of `icon.tsx`: a glyph of 16 px that lights up under the pointer.
pub fn tool(id: &'static str, label: SharedString, glyph: &str, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 0., cx));
    let look = look(cx);
    let (muted, foreground) = (look.surface_muted, look.foreground);
    let button = gpui_kit::base::Button::new(id)
        .track_focus(&focus)
        .accessibility_label(label.clone())
        .relative()
        .flex_none()
        .rounded(radius::MD)
        .p(px(6.))
        .cursor_pointer()
        .text_color(look.text_secondary)
        .hover(move |style| style.bg(muted).text_color(foreground))
        .child(icon(glyph, 16.))
        .children(ring);
    tooltip::Tooltip::text(label).focus(&focus).on(button)
}
