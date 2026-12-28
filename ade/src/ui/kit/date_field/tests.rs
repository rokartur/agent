use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, Point, TestAppContext, VisualTestContext, size};

use super::*;
use crate::look;
use crate::ui::kit;

struct Stage(Entity<DateState>);

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(px(20.)).child(DateField::new(&self.0, "When").labelled().w(px(300.)))
    }
}

fn open<'a>(kind: Kind, value: &'static str, cx: &'a mut TestAppContext) -> (Entity<DateState>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kit::install(cx);
    });
    let mut state = None;
    let window = cx.open_window(size(px(500.), px(500.)), |window, cx| {
        look::install(look::Choice { reduced_motion: true, ..look::Choice::default() }, window, cx);
        let field = cx.new(|cx| DateState::new(kind, value, cx));
        state = Some(field.clone());
        let stage = cx.new(|_| Stage(field));
        Root::new(stage, window, cx)
    });
    let state = state.expect("the window drew its view");
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    cx.update(|window, cx| state.read(cx).parts[state.read(cx).order()[0] as usize].clone().focus(window, cx));
    cx.run_until_parked();
    (state, cx)
}

fn value(state: &Entity<DateState>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    state.read_with(cx, |state, _| state.value())
}

fn center(id: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    })
}

#[test]
fn a_language_orders_the_segments() {
    let shown = |kind, tag| -> String {
        let piece = |piece: Piece| match piece {
            Piece::Part(part) => part.name()[..1].to_string(),
            Piece::Between(text) => text,
        };
        pieces(kind, tag).into_iter().map(piece).collect()
    };
    assert_eq!(shown(Kind::Date, "en-US"), "M/D/Y");
    assert_eq!(shown(Kind::DateTime, "en-PL"), "D/M/Y, H:M A");
    assert_eq!(shown(Kind::DateTime, "pl"), "D.M.Y, H:M");
    assert_eq!(shown(Kind::DateTime, "sv"), "Y-M-D H:M");
    assert_eq!(shown(Kind::Time, "ko"), "A H:M");
}

#[gpui_kit::test]
fn typed_digits_fill_the_segments_and_move_on(cx: &mut TestAppContext) {
    let (state, cx) = open(Kind::Date, "", cx);
    cx.simulate_keystrokes("4 0 2");
    // 4 can only be April, 02 the second.
    assert_eq!(value(&state, cx), "");
    cx.simulate_keystrokes("2 0 2 7");
    assert_eq!(value(&state, cx), "2027-04-02");
    cx.simulate_keystrokes("backspace");
    assert_eq!(value(&state, cx), "");
}

#[gpui_kit::test]
fn arrows_step_a_segment_around_its_range_and_tab_goes_through_them(cx: &mut TestAppContext) {
    let (state, cx) = open(Kind::DateTime, "2027-12-31T23:59", cx);
    cx.simulate_keystrokes("up right down");
    assert_eq!(value(&state, cx), "2027-01-30T23:59");
    // Year, hour, minute.
    cx.simulate_keystrokes("tab tab tab up tab");
    assert_eq!(value(&state, cx), "2027-01-30T23:00");
    cx.simulate_keystrokes("a");
    assert_eq!(value(&state, cx), "2027-01-30T11:00");
}

#[gpui_kit::test]
fn a_day_that_does_not_exist_is_no_value(cx: &mut TestAppContext) {
    let (state, cx) = open(Kind::Date, "2027-01-30", cx);
    cx.simulate_keystrokes("up");
    assert_eq!(value(&state, cx), "");
    cx.simulate_keystrokes("up");
    assert_eq!(value(&state, cx), "2027-03-30");
}

#[gpui_kit::test]
fn the_calendar_moves_with_the_arrows_and_escape_takes_it_back(cx: &mut TestAppContext) {
    let (state, cx) = open(Kind::Date, "2027-01-31", cx);
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    cx.simulate_keystrokes("down left");
    assert_eq!(value(&state, cx), "2027-02-06");
    cx.simulate_keystrokes("pagedown end");
    assert_eq!(value(&state, cx), "2027-03-31");
    cx.simulate_keystrokes("escape");
    assert_eq!(value(&state, cx), "2027-01-31");
    assert!(state.read_with(cx, |state, _| state.picker.is_some()));
    cx.simulate_keystrokes("pagedown enter");
    assert_eq!(value(&state, cx), "2027-02-28");
    assert!(state.read_with(cx, |state, _| state.picker.is_none()));
}

#[gpui_kit::test]
fn a_press_on_the_icon_opens_the_times_and_a_row_of_them_is_taken(cx: &mut TestAppContext) {
    let (state, cx) = open(Kind::Time, "09:05", cx);
    let icon = center("indicator", cx);
    cx.simulate_click(icon, Modifiers::none());
    cx.run_until_parked();
    let row = center("0-11", cx);
    cx.simulate_click(row, Modifiers::none());
    assert_eq!(value(&state, cx), "11:05");
    cx.simulate_keystrokes("right down right down enter");
    assert_eq!(value(&state, cx), "23:06");
}

#[test]
fn a_column_turns_the_shorter_way() {
    // Of twelve rows the last stands right over the first.
    assert_eq!(picker::seen(0., 11, 12), -36.);
    assert_eq!(picker::seen(0., 3, 12), 0.);
}
