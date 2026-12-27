//! What scrolls sideways keeps the fingers that began over it: at its edge too they do not go back through the threads.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ScrollDelta, ScrollEvent, ScrollHandle, Stateful, Window, px};

/// `area`, which scrolls by `handle`, takes the level wheel it has no more room for.
pub fn keeps(area: Stateful<Div>, handle: &ScrollHandle) -> Stateful<Div> {
    let scroll = handle.clone();
    area.track_scroll(handle).on_scroll(move |event, _, cx| {
        if level(event) && scroll.max_offset().x > px(0.) {
            cx.stop_propagation();
        }
    })
}

/// The same for a place that keeps them whatever is in it.
pub fn owns(place: Div) -> Div {
    place.on_scroll(|event, _, cx| {
        if level(event) {
            cx.stop_propagation();
        }
    })
}

fn level(event: &ScrollEvent) -> bool {
    matches!(event.delta, ScrollDelta::Pixels(delta) if delta.y == px(0.) && delta.x != px(0.))
}

/// The same for an area whose place nobody else asks for.
#[derive(IntoElement)]
pub struct Sideways(pub Stateful<Div>);

impl RenderOnce for Sideways {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let place = self.0.interactivity().element_id.clone().expect("an area with an id");
        let handle = window.use_keyed_state((place, "sideways"), cx, |_, _| ScrollHandle::new()).read(cx).clone();
        keeps(self.0, &handle)
    }
}
