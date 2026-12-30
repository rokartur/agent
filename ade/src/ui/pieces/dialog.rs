use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    div().p(px(24.)).flex().items_start().child(Button::new("rename").label("Rename").on_click(|_, window, cx| rename(window, cx))).into_any_element()
}

fn rename(window: &mut Window, cx: &mut App) {
    let dialog = Dialog::new(|dialog, _, _| {
        let close = dialog.clone();
        div().child(Header::new(dialog).title("Rename session").description("The name shows in the sidebar and in the window's title.")).child(
            body().child("The agent keeps working while you rename it.").child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .mt(px(16.))
                    .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| close.close(window, cx)))
                    .child(Button::new("delete").label("Delete…").on_click(|_, window, cx| delete(window, cx))),
            ),
        )
    });
    dialog.fades().name("Rename session").open(window, cx);
}

fn delete(window: &mut Window, cx: &mut App) {
    let dialog = Dialog::new(|dialog, _, _| div().child(Header::new(dialog).title("Delete session?")).child(body().child("This cannot be undone.")));
    dialog.alert().fades().name("Delete session?").w(px(384.)).open(window, cx);
}
