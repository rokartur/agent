//! Agent's addition: the control Tab moves the keyboard to is scrolled into view, as a page does with what it focuses
//! (`CenterIfNeeded` of Blink): one out of sight comes to the middle, one cut off to the nearer edge.

use crate::{Bounds, FocusId, Pixels, Point, Window, point, px, size};
use std::cell::{Cell, RefCell};

/// Past this much of a control in view, its sides need not be.
const ENOUGH_ACROSS: Pixels = px(32.);

thread_local! {
    /// What a key has just moved the focus to, until it is drawn.
    static SOUGHT: Cell<Option<FocusId>> = const { Cell::new(None) };
    /// Where it was drawn, until all that scrolls around it has made room.
    static ASKED: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

pub(crate) fn seek(focus: FocusId) {
    SOUGHT.set(Some(focus));
}

/// A frame starts: what the last one asked is answered.
pub(crate) fn begin() {
    ASKED.set(None);
}

pub(crate) fn drawn(focus: FocusId, bounds: Bounds<Pixels>) {
    if SOUGHT.get() == Some(focus) {
        SOUGHT.set(None);
        ASKED.set(Some(bounds));
    }
}

/// Whether a control outside what is drawn next asks.
pub(crate) fn is_asked() -> bool {
    ASKED.get().is_some()
}

/// How far a view has to move the control in it, along each axis by itself.
fn way(control: Bounds<Pixels>, view: Bounds<Pixels>) -> Point<Pixels> {
    let across = along(control.left(), control.right(), view.left(), view.right(), ENOUGH_ACROSS);
    point(across, along(control.top(), control.bottom(), view.top(), view.bottom(), Pixels::MAX))
}

fn along(start: Pixels, end: Pixels, from: Pixels, to: Pixels, enough: Pixels) -> Pixels {
    let (long, room) = (end - start, to - from);
    let seen = end.min(to) - start.max(from);
    if seen >= long - px(0.02) || seen >= enough {
        px(0.)
    } else if seen <= px(0.) {
        from + (room - long) / 2. - start
    } else if (end > to) == (long < room) {
        to - end
    } else {
        from - start
    }
}

/// A list asks its rows: the box to bring into view for the control, which is as high as the list to have it in the middle.
pub(crate) fn asks_list(view: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let control = ASKED.take()?;
    let down = way(control, view).y;
    if down == px(0.) {
        // What is around the list scrolls for it still.
        ASKED.set(Some(control));
        return None;
    }
    let hidden = control.bottom() <= view.top() || control.top() >= view.bottom();
    let extra = if hidden { (view.size.height - control.size.height).max(px(0.)) } else { px(0.) };
    Some(Bounds::new(point(control.origin.x, control.origin.y - extra / 2.), size(control.size.width, control.size.height + extra)))
}

/// Scrolls the content at `offset` for a control in it that asked while the content was drawn.
pub(crate) fn scroll(view: Bounds<Pixels>, offset: &RefCell<Point<Pixels>>, most: Point<Pixels>, window: &mut Window) {
    let Some(control) = ASKED.get() else { return };
    let way = way(control, view);
    let mut at = offset.borrow_mut();
    let to = point((at.x + way.x).clamp(-most.x, px(0.)), (at.y + way.y).clamp(-most.y, px(0.)));
    let moved = to - *at;
    if moved != Point::default() {
        *at = to;
        ASKED.set(Some(control + moved));
        window.draw_again();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(10.), px(y)), size(px(100.), px(height)))
    }

    #[test]
    fn a_control_out_of_view_comes_to_the_middle_and_a_cut_one_to_the_edge() {
        let view = Bounds::new(point(px(0.), px(100.)), size(px(200.), px(300.)));
        let down = |y, height| way(at(y, height), view).y;
        assert_eq!(down(150., 30.), px(0.));
        // Out of sight: its middle at 250.
        assert_eq!((down(900., 30.), down(0., 30.)), (px(235. - 900.), px(235.)));
        // Cut off at the bottom and at the top.
        assert_eq!((down(390., 30.), down(80., 30.)), (px(-20.), px(20.)));
        // Longer than the view, its start comes to the top, or its end to the bottom from below.
        assert_eq!((down(90., 400.), down(-90., 400.)), (px(10.), px(90.)));
    }
    struct Rows {
        focus: Vec<crate::FocusHandle>,
        page: crate::ScrollHandle,
        list: Option<crate::ListState>,
    }

    impl crate::Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut crate::Context<Self>) -> impl crate::IntoElement {
            use crate::{InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, list};
            let row = |at: usize, focus: &crate::FocusHandle| div().id(at).h(px(40.)).flex_none().track_focus(focus);
            // A list draws only what is in view: its next row has to show to be reached.
            let frame = div().w(px(200.)).h(px(if self.list.is_some() { 210. } else { 200. }));
            match &self.list {
                Some(state) => {
                    let focus = self.focus.clone();
                    frame.child(list(state.clone(), move |at, _, _| row(at, &focus[at]).into_any_element()).size_full())
                }
                None => {
                    let rows = self.focus.iter().enumerate().map(|(at, focus)| row(at, focus));
                    frame.child(div().id("page").size_full().flex().flex_col().overflow_y_scroll().track_scroll(&self.page).children(rows))
                }
            }
        }
    }

    fn rows(listed: bool, cx: &mut crate::TestAppContext) -> (crate::Entity<Rows>, &mut crate::VisualTestContext) {
        cx.add_window_view(|_, cx| Rows {
            focus: (0..20).map(|_| cx.focus_handle().tab_stop(true)).collect(),
            page: crate::ScrollHandle::new(),
            list: listed.then(|| crate::ListState::new(20, crate::ListAlignment::Top, px(400.))),
        })
    }

    #[crate::test]
    fn tab_scrolls_what_it_moves_to_into_view(cx: &mut crate::TestAppContext) {
        let (view, cx) = rows(false, cx);
        let at = |cx: &mut crate::VisualTestContext| view.read_with(cx, |rows, _| rows.page.offset().y);
        let next = |cx: &mut crate::VisualTestContext| cx.update(|window, cx| window.focus_next(cx));
        (0..5).for_each(|_| next(cx));
        cx.run_until_parked();
        assert_eq!(at(cx), px(0.));
        // The sixth row starts at the bottom edge: it comes to the middle.
        next(cx);
        cx.run_until_parked();
        assert_eq!(at(cx), px(-120.));
        // The pointer moves the keyboard without moving the page.
        view.update_in(cx, |rows, window, cx| rows.focus[15].focus(window, cx));
        cx.run_until_parked();
        assert_eq!(at(cx), px(-120.));
        // Back to the first one from there.
        view.update_in(cx, |rows, window, cx| rows.focus[1].focus(window, cx));
        cx.update(|window, cx| window.focus_prev(cx));
        cx.run_until_parked();
        assert_eq!(at(cx), px(0.));
    }

    #[crate::test]
    fn tab_scrolls_a_list_too(cx: &mut crate::TestAppContext) {
        let (view, cx) = rows(true, cx);
        for _ in 0..6 {
            cx.update(|window, cx| window.focus_next(cx));
            cx.run_until_parked();
        }
        let top = view.read_with(cx, |rows, _| rows.list.as_ref().unwrap().logical_scroll_top());
        assert_eq!((top.item_ix, top.offset_in_item), (0, px(30.)));
    }
}
