//! What turns while something is on its way: the web's `animate-spin` over an icon, over a ring with a gap, and over the
//! ticks of a file that is still written.

use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Hsla, PathBuilder, Pixels, Transformation, Window, canvas, div, percentage, point, px, svg};

use crate::ui::icons::icon;

/// `loader-circle`, a turn in a second.
#[derive(IntoElement)]
pub struct Spinner {
    size: Pixels,
    color: Hsla,
    ticks: bool,
    lasts: Duration,
}

impl Spinner {
    /// How long a turn takes.
    pub fn lasts(mut self, lasts: Duration) -> Spinner {
        self.lasts = lasts;
        self
    }
}

pub fn spinner(size: Pixels, color: Hsla) -> Spinner {
    Spinner { size, color, ticks: false, lasts: TURN }
}

/// Eight ticks that fade around, of @rokartur/ui's diff review.
pub fn ticks(size: Pixels, color: Hsla) -> Spinner {
    Spinner { size, color, ticks: true, lasts: TURN }
}

const TURN: Duration = Duration::from_secs(1);

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let still = cx.reduce_motion();
        let turned = |turn: f32| Transformation::rotate(percentage(turn.clamp(0., 1.)));
        if !self.ticks {
            let icon = icon("loader-circle", self.size.into()).text_color(self.color);
            return if still { icon.into_any_element() } else { icon.with_animation("spin", Animation::new(self.lasts).repeat(), move |icon, turn| icon.transform(turned(turn))).into_any_element() };
        }
        let line = |step: usize| format!(r#"<line x1="12" y1="2.75" x2="12" y2="6.75" opacity="{:.2}" transform="rotate({} 12 12)"/>"#, 1. - step as f32 * 0.11, step as i32 * -45);
        let lines: String = (0..8).map(line).collect();
        let data = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2.25" stroke-linecap="round">{lines}</svg>"##);
        let ticks = svg().data(data.as_bytes()).flex_none().size(self.size).text_color(self.color);
        if still { ticks.into_any_element() } else { ticks.with_animation("spin", Animation::new(self.lasts).repeat(), move |ticks, turn| ticks.with_transformation(turned(turn))).into_any_element() }
    }
}

/// `animate-spin rounded-full border-current border-r-transparent`: a ring without its right side, `lasts` a turn.
pub fn ring(size: f32, line: f32, lasts: Duration, color: Hsla, cx: &App) -> AnyElement {
    let arc = move |turn: f32| {
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let (center, radius) = (bounds.center(), (size - line) / 2.);
                let at = |angle: f32| center + point(px(radius * angle.cos()), px(radius * angle.sin()));
                // The sides of a border meet at its corners.
                let (from, to) = (TAU * (turn + 0.125), TAU * (turn + 0.875));
                let mut path = PathBuilder::stroke(px(line));
                path.move_to(at(from));
                path.arc_to(point(px(radius), px(radius)), px(0.), true, true, at(to));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .size_full()
    };
    let ring = div().flex_none().size(px(size));
    if cx.reduce_motion() {
        return ring.child(arc(0.)).into_any_element();
    }
    ring.with_animation("ring", Animation::new(lasts).repeat(), move |ring, turn| ring.child(arc(turn))).into_any_element()
}
