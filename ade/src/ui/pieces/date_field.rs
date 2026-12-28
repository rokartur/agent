use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::date_field::{DateField, DateState, Kind};
use crate::ui::sidebar::dialogs;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut state = |label: &'static str, kind: Kind, value: &'static str| window.use_keyed_state(label, cx, |_, cx| DateState::new(kind, value, cx));
    let [day, both, empty, wrong, off] =
        [("Day", Kind::Date, "2027-01-02"), ("Day and time", Kind::DateTime, "2027-01-02T09:05"), ("Empty", Kind::DateTime, ""), ("Wrong", Kind::Date, ""), ("Off", Kind::Date, "2027-01-02")]
            .map(|(label, kind, value)| DateField::new(&state(label, kind, value), label).labelled());
    let (date, time) = (state("Date", Kind::Date, "2027-01-02"), state("Time", Kind::Time, "09:00"));
    div()
        .grid()
        .grid_cols(2)
        .w(px(624.))
        .gap(px(16.))
        .p(px(24.))
        .items_start()
        .children([day, both, empty, wrong.error(Some("Pick the day.")), off.disabled(true)])
        .child(dialogs::day_and_time(&date, &time, window, cx))
        .into_any_element()
}
