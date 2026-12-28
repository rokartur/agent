//! What the segmented control and the tabs share: options in a row, the pill that slides under the chosen one, and a row
//! too wide for its place that scrolls inside itself to keep the chosen one in sight.

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, Font, Hsla, Pixels, ScrollHandle, SharedString, Stateful, Window, div, linear_color_stop, linear_gradient, point, px, transparent_black};

use super::motion::Glide;
use super::{label, part};
use crate::look::page::length;
use crate::look::{look, radius, resting};

/// The room around the options.
pub fn padding() -> Pixels {
    px(length(3.))
}
const HEIGHT: f32 = 28.;

pub struct Strip {
    pub scroll: ScrollHandle,
    /// Something is out of sight before what is seen, and after it.
    pub before: bool,
    pub after: bool,
    /// Where each option begins, and its width.
    pub places: Vec<(Pixels, Pixels)>,
    /// The width of the row with all of them.
    whole: Pixels,
}

#[derive(Default)]
struct State {
    scroll: ScrollHandle,
    /// The width the row had when the chosen option was last brought into sight, and which one that was.
    revealed: Option<(Pixels, Option<usize>)>,
    glide: Option<Glide>,
}

impl Strip {
    /// Of the options named `labels`, the one at `chosen` stays `room` px clear of the edges.
    pub fn new(id: &ElementId, labels: &[SharedString], font: Font, chosen: Option<usize>, room: f32, window: &mut Window, cx: &mut App) -> Strip {
        let style = label::styled(window, font, 500, 14., transparent_black());
        let mut x = padding();
        let places: Vec<_> = labels
            .iter()
            .map(|label| {
                // Laid out as the text beside it is, in 1/64 px.
                let text = (f32::from(label::width(label.clone(), 0., &style, window)) * 64.).ceil() / 64.;
                let place = (x, px(text + 20.));
                x += place.1;
                place
            })
            .collect();
        let whole = x + padding();

        let state = window.use_keyed_state(part(id, "strip"), cx, |_, _| State::default());
        let now = cx.background_executor().now();
        let still = look(cx).reduced_motion;
        let (scroll, revealed, glide) = {
            let state = state.read(cx);
            (state.scroll.clone(), state.revealed, state.glide)
        };
        let view = scroll.bounds().size.width;
        let most = (whole - view).max(px(0.));
        let mut left = -scroll.offset().x;
        if let Some((at, there)) = glide.map(|glide| glide.at(now)) {
            left = px(at);
            scroll.set_offset(point(-left, px(0.)));
            if there {
                state.update(cx, |state, _| state.glide = None);
            } else {
                window.request_animation_frame();
            }
        }
        if view > px(0.) && revealed != Some((view, chosen)) {
            let mut to = left.min(most);
            if let Some(&(x, width)) = chosen.and_then(|chosen| places.get(chosen)) {
                let (start, end) = (x - px(room), x + width + px(room) - view);
                to = if left > start { start } else { left.max(end) }.clamp(px(0.), most);
            }
            state.update(cx, |state, _| {
                state.revealed = Some((view, chosen));
                state.glide = (to != left && revealed.is_some() && !still).then(|| Glide::new(left.into(), to.into(), now));
            });
            if to != left {
                if revealed.is_none() || still {
                    scroll.set_offset(point(-to, px(0.)));
                    left = to;
                } else {
                    window.request_animation_frame();
                }
            }
        }
        Strip { scroll, before: left > px(1.), after: view > px(0.) && left < most - px(1.), places, whole }
    }

    /// Moves what is seen by three quarters of its width, for the buttons at the ends.
    pub fn page(id: &ElementId, forward: bool, window: &mut Window, cx: &mut App) {
        let state = window.use_keyed_state(part(id, "strip"), cx, |_, _| State::default());
        let now = cx.background_executor().now();
        state.update(cx, |state, cx| {
            let from = -state.scroll.offset().x;
            let step = state.scroll.bounds().size.width * 0.75;
            let to = (if forward { from + step } else { from - step }).clamp(px(0.), state.scroll.max_offset().x);
            state.glide = Some(Glide::new(from.into(), to.into(), now));
            cx.notify();
        });
    }

    /// The part that scrolls, for the options and the pill in it; `list` is the row itself.
    pub fn view(&self, id: &ElementId, list: Div) -> Stateful<Div> {
        let (scroll, seen) = (self.scroll.clone(), self.scroll.bounds().size.width);
        super::sideways::keeps(div().id(part(id, "view")), &self.scroll)
            .relative()
            .min_w_0()
            .rounded(radius::PANEL)
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            // The engine scrolls to the end of this child, and not of what goes past it in turn.
            .child(list.flex_none().w(self.whole))
            // What is in sight follows from the width, which the first drawing has yet to find.
            .on_prepaint(move |_, window, _| {
                if scroll.bounds().size.width != seen {
                    window.request_animation_frame();
                }
            })
    }

    /// `width` px at an edge where the options fade into `ground`.
    pub fn fade(ground: Hsla, width: f32, end: bool) -> Div {
        let clear = Hsla { a: 0., ..ground };
        let fade = div().absolute().top_0().bottom_0().w(px(width));
        let fade = if end { fade.right_0() } else { fade.left_0() };
        fade.bg(linear_gradient(if end { 270. } else { 90. }, linear_color_stop(ground, 0.), linear_color_stop(clear, 1.)))
    }
}

/// The pill under the chosen option.
pub fn pill(x: Pixels, width: Pixels, cx: &App) -> Div {
    let look = look(cx);
    div()
        .absolute()
        .top(padding())
        .left_0()
        .translate(x, px(0.))
        .w(width)
        .h(px(HEIGHT))
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(if look.dark { look.control_track } else { transparent_black() })
        .bg(look.surface_thumb)
        .shadow(resting())
}

/// Which option a key goes to from `at`, past those that are `off`, around the ends.
pub fn key_target(key: &str, both_ways: bool, at: usize, off: &[bool]) -> Option<usize> {
    let count = off.len();
    let mut order: Vec<usize> = match key {
        "right" => (1..=count).map(|step| (at + step) % count).collect(),
        "left" => (1..=count).map(|step| (at + count - step) % count).collect(),
        "down" if both_ways => return key_target("right", false, at, off),
        "up" if both_ways => return key_target("left", false, at, off),
        "home" => (0..count).collect(),
        "end" => (0..count).rev().collect(),
        _ => return None,
    };
    order.retain(|&index| !off[index]);
    order.first().copied()
}

#[cfg(test)]
mod tests {
    use super::key_target;

    #[test]
    fn keys_go_around_and_past_what_is_off() {
        let off = [false, true, false];
        assert_eq!(key_target("right", false, 0, &off), Some(2));
        assert_eq!(key_target("right", false, 2, &off), Some(0));
        assert_eq!(key_target("left", false, 0, &off), Some(2));
        assert_eq!(key_target("home", false, 2, &off), Some(0));
        assert_eq!(key_target("end", false, 0, &off), Some(2));
        assert_eq!(key_target("down", true, 0, &off), Some(2));
        assert_eq!(key_target("down", false, 0, &off), None);
        assert_eq!(key_target("a", true, 0, &off), None);
    }
}
