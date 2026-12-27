use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::radio_cards::{Card, RadioCards};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let chosen = window.use_keyed_state("chosen", cx, |_, _| 0);
    let now = *chosen.read(cx);
    let cards = vec![
        Card::new("Personal").description("The profile of this window"),
        Card::new("Work"),
        Card::new("Guest").description("Signed out").disabled(Some("Close the browser that uses it first".into())),
        Card::new("A new profile with a name that is much too long to fit in one line of a card this wide").description("It starts empty"),
    ];
    div()
        .p(px(24.))
        .w(px(440.))
        .child(RadioCards::new("into", "Into", cards, Some(now)).on_choose(move |index, _, cx| {
            chosen.update(cx, |chosen, cx| {
                *chosen = index;
                cx.notify();
            })
        }))
        .into_any_element()
}
