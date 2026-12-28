use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::skeleton::Skeleton;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .p(px(24.))
        .child(Skeleton::new("two").lines(2).label("Loading usage access"))
        .child(Skeleton::new("eight").lines(8).label("Loading usage"))
        .child(Skeleton::new("line").h(px(20.)).w(px(160.)))
        .child(Skeleton::new("block").h(px(112.)))
        .into_any_element()
}
