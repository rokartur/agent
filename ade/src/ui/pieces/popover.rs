use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::button::{Button, Size};
use crate::ui::kit::popover::{Align, Popover};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let button = |name: &'static str| Popover::new(name).name(name).trigger(move |trigger| Button::new(name).label(name).track_focus(&trigger.focus));
    let details = button("Details").content(|_, _, _| {
        div()
            .flex()
            .flex_col()
            .items_start()
            .child("Its branch is two commits ahead of the one it started from.")
            .child(div().mt(px(12.)).child(Button::new("update").size_of(Size::Sm).label("Update")))
    });
    let usage = button("Usage").align(Align::End).w(px(288.)).p_0().content(|_, _, _| div().p(px(8.)).child("This week"));
    div().flex().justify_between().items_end().p(px(24.)).h(px(432.)).child(details).child(usage).into_any_element()
}
