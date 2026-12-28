//! T3 Code's TimelineMinimap (`TurnRail` in `thread-view.tsx`): a strip per prompt on a rail in the margin left of the
//! chat column, 8 px apart up to the height left free, each lit while its turn is on screen. A click on a strip shows
//! that turn, a drag along the rail goes through the rows, and a button at each end steps from the row at the top. From
//! two turns; in a margin under 48 px only under the pointer. It is centered on the window's height, as T3 Code's.
//! Adapted from T3 Code, apps/web/src/components/chat/TimelineMinimap.tsx and MessagesTimeline.logic.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license.

use std::time::Duration;

use gpui_kit::base::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Role, SharedString, Window, div, px, relative};

use super::controls::plain_button;
use super::shown::{step_turn, turn_starts};
use super::transcript::{LANE, Transcript};
use crate::look::{fade, look, radius};
use crate::ui::icons::icon;
use crate::ui::kit::motion::{STANDARD, easing};
use crate::ui::kit::tooltip::tip;

const FADE: Duration = Duration::from_millis(150);

/// The margin beside the chat column in a view this wide; a window of 640 px or more leaves the column 48 px of it.
fn gutter(view: Pixels, window: Pixels) -> Pixels {
    let pad = px(if window < px(640.) { 12. } else { 48. });
    ((view - LANE.min(view - pad * 2.)) / 2.).max(px(0.))
}

/// The strip that takes the pointer: 32 px in from the edge and up to 40 wide, in a narrow margin 8 at the edge.
fn strip(gutter: Pixels) -> (Pixels, Pixels) {
    if gutter < px(46.) { (px(0.), gutter.min(px(8.))) } else { (px(32.), (gutter - px(32.)).min(px(40.))) }
}

/// The height of a rail of `turns` in a window `window` high.
fn height(turns: usize, window: Pixels) -> Pixels {
    px(((turns - 1) * 8).max(1) as f32).min((window - px(236.)).max(px(64.)))
}

pub fn rail(this: &Transcript, window: &mut Window, cx: &mut Context<Transcript>) -> Option<AnyElement> {
    let rows = &this.shown.rows;
    let starts = turn_starts(rows);
    let view = this.list.viewport_bounds();
    if starts.len() < 2 || view.size.width <= px(0.) {
        return None;
    }
    let (count, last) = (rows.len(), starts.len() - 1);
    let gutter = gutter(view.size.width, window.viewport_size().width);
    let (left, width) = strip(gutter);
    let reach = width >= px(14.);
    let frame = window.viewport_size().height;
    let tall = height(starts.len(), frame);
    let top = this.list.logical_scroll_top().item_ix;
    let bottom = (top..count).take_while(|ix| this.list.bounds_for_item(*ix).is_some_and(|bounds| bounds.top() < view.bottom())).last().unwrap_or(top);
    let look = look(cx);
    let (foreground, muted, pressed) = (look.foreground, look.text_muted, look.surface_muted);
    let rail_top = frame / 2. - tall / 2. - view.top();
    let row_under = move |y: Pixels| (((y - view.top() - rail_top) / tall).clamp(0., 1.) * count as f32) as usize;
    // The one under the pointer, which gets longer.
    let over = window.use_keyed_state("tick over", cx, |_, _| None::<usize>);
    let pointed = *over.read(cx);
    let longs: Vec<f32> =
        (0..starts.len()).map(|nth| transition(ElementId::from(("tick long", nth)), if pointed == Some(nth) { 24. } else { 8. }, Transition::new(FADE).easing(easing(STANDARD)), window, cx)).collect();
    let ticks = starts.iter().enumerate().map(|(nth, ix)| {
        let words: SharedString = rows[*ix].prompt().and_then(|text| text.split('\n').next()).unwrap_or_default().chars().take(80).collect::<String>().into();
        let end = starts.get(nth + 1).copied().unwrap_or(count);
        let lit = *ix <= bottom && end > top;
        // Each reaches halfway to its neighbours, so a crowded rail keeps every one in reach.
        let own = (tall / last as f32).max(px(2.));
        let ix = *ix;
        let mark = div().h(px(2.)).w(px(longs[nth])).rounded_full().bg(if lit { fade(foreground, 0.55) } else { fade(muted, if pointed == Some(nth) { 0.6 } else { 0.25 }) });
        let over = over.clone();
        let button = plain_button(("tick", nth), words.clone())
            .absolute()
            .left_0()
            .top(relative(nth as f32 / last as f32))
            .mt(-own / 2.)
            .h(own)
            .w(px(24.))
            .flex()
            .items_center()
            .child(mark)
            .on_hover(move |is, _, cx| {
                over.update(cx, |over, cx| {
                    if *is {
                        *over = Some(nth);
                    } else if *over == Some(nth) {
                        *over = None;
                    }
                    cx.notify();
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| this.show_row(ix, cx)));
        tip(button, words)
    });
    let ticks: Vec<_> = ticks.collect();
    let step = |label: &'static str, glyph: &str, forward: bool, cx: &mut Context<Transcript>| {
        let target = step_turn(&starts, top, forward);
        let button = plain_button(label, label)
            .absolute()
            .left(px(-6.))
            .map(|button| if forward { button.top(tall + px(6.)) } else { button.top(px(-26.)) })
            .flex()
            .size(px(20.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(if target.is_some() { fade(foreground, 0.9) } else { muted })
            .opacity(0.)
            .transition_colors(FADE)
            .transition_opacity_alone()
            .hover(move |button| button.opacity(1.).bg(pressed))
            .disabled(target.is_none())
            .child(icon(glyph, 16.))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(target) = target {
                    this.show_row(target, cx);
                }
            }));
        tip(button, label.into())
    };
    let steps = reach.then(|| [step("Previous turn", "chevron-up", false, cx), step("Next turn", "chevron-down", true, cx)]);
    let turns = div()
        .id("turns")
        .role(Role::Navigation)
        .aria_label("Turns")
        .absolute()
        .inset_0()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.show_row(row_under(event.position.y).min(count - 1), cx);
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            if event.dragging() {
                this.show_row(row_under(event.position.y).min(count - 1), cx);
            }
        }))
        .children(ticks);
    let narrow = gutter < px(48.);
    Some(
        div()
            .id("rail")
            .absolute()
            .left(left)
            .top(rail_top)
            .h(tall)
            .w(width)
            .when(narrow, |rail| rail.opacity(0.).transition_colors(FADE).hover(|rail| rail.opacity(1.)))
            .child(turns)
            .children(steps.into_iter().flatten())
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rail_stands_in_the_margin_and_never_in_the_text() {
        assert_eq!(strip(gutter(px(1200.), px(1600.))), (px(32.), px(40.)));
        assert_eq!(strip(gutter(px(360.), px(1100.))), (px(32.), px(16.)));
        assert_eq!(strip(gutter(px(500.), px(500.))), (px(0.), px(8.)));
    }

    #[test]
    fn strips_are_8_px_apart_until_the_window_is_full() {
        assert_eq!(height(2, px(800.)), px(8.));
        assert_eq!(height(200, px(800.)), px(564.));
        assert_eq!(height(200, px(200.)), px(64.));
    }
}
