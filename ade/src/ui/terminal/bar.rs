//! The scrollbar of a terminal: over the cells' right edge, there while the terminal scrolls or has the pointer.

use std::time::{Duration, Instant};

use gpui_kit::{Bounds, Hsla, Pixels, Point, Window, fill, point, px, size};
use libghostty_vt::Terminal as Vt;
use libghostty_vt::terminal::ScrollViewport;

use super::grid::SCROLLBAR;

/// It stays this long after a scroll.
const STAYS: Duration = Duration::from_millis(500);
const COMES: Duration = Duration::from_millis(100);
const GOES: Duration = Duration::from_millis(800);
const SHORTEST: f32 = 20.;

#[derive(Default)]
pub struct Bar {
    /// Since when it shows, or since when it goes.
    shown: Option<(bool, Instant)>,
    until: Option<Instant>,
    pub hovered: bool,
    /// Where on the slider the pointer took it.
    pub held: Option<Pixels>,
    bounds: Bounds<Pixels>,
}

/// The slider of a terminal of `total` rows with `len` of them shown from `offset` on: its top and its length.
fn slider(height: f32, total: f32, offset: f32, len: f32) -> Option<(f32, f32)> {
    if total <= len || height <= 0. {
        return None;
    }
    let long = (len * height / total).floor().max(SHORTEST).min(height);
    Some((((height - long) * offset / (total - len)).round(), long))
}

impl Bar {
    pub fn scrolled(&mut self) {
        self.until = Some(Instant::now() + STAYS);
    }

    fn part(&self, vt: &Vt<'static>) -> Option<Bounds<Pixels>> {
        let bar = vt.scrollbar().ok()?;
        let (top, long) = slider(f32::from(self.bounds.size.height), bar.total as f32, bar.offset as f32, bar.len as f32)?;
        Some(Bounds::new(point(self.bounds.origin.x, self.bounds.origin.y + px(top)), size(self.bounds.size.width, px(long))))
    }

    /// Takes a press on it: the slider, or the track, where the slider jumps to. False when it is not there.
    pub fn press(&mut self, at: Point<Pixels>, vt: &mut Vt<'static>) -> bool {
        let Some(part) = self.part(vt).filter(|_| self.bounds.contains(&at)) else { return false };
        self.held = Some(if part.contains(&at) { at.y - part.origin.y } else { part.size.height / 2. });
        if !part.contains(&at) {
            self.drag(at, vt);
        }
        true
    }

    pub fn drag(&mut self, at: Point<Pixels>, vt: &mut Vt<'static>) {
        let (Some(held), Some(part), Ok(bar)) = (self.held, self.part(vt), vt.scrollbar()) else { return };
        let (total, len) = (bar.total, bar.len);
        let room = f32::from(self.bounds.size.height - part.size.height).max(1.);
        let share = (f32::from(at.y - held - self.bounds.origin.y) / room).clamp(0., 1.);
        let _ = vt.scroll_viewport(ScrollViewport::Row((share * (total - len) as f32).round() as usize));
        self.scrolled();
    }

    pub fn contains(&self, at: Point<Pixels>) -> bool {
        self.bounds.contains(&at)
    }

    /// Draws it at the right edge of `area`. The next frames follow while it comes or goes.
    pub fn paint(&mut self, area: Bounds<Pixels>, color: Hsla, vt: &Vt<'static>, window: &mut Window) {
        self.bounds = Bounds::new(point(area.right() - px(SCROLLBAR), area.top()), size(px(SCROLLBAR), area.size.height));
        let now = Instant::now();
        let shows = self.held.is_some() || self.hovered || self.until.is_some_and(|until| until > now);
        if self.shown.map(|(shown, _)| shown).unwrap_or(false) != shows {
            self.shown = Some((shows, now));
        }
        let Some((shown, since)) = self.shown else { return };
        let gone = now - since;
        let opacity = if shown { (gone.as_secs_f32() / COMES.as_secs_f32()).min(1.) } else { 1. - (gone.as_secs_f32() / GOES.as_secs_f32()).min(1.) };
        let waits = shown && self.held.is_none() && !self.hovered;
        if waits || (opacity > 0. && opacity < 1.) {
            window.request_animation_frame();
        }
        let Some(part) = self.part(vt).filter(|_| opacity > 0.) else { return };
        let strength = if self.held.is_some() {
            0.5
        } else if part.contains(&window.mouse_position()) {
            0.4
        } else {
            0.2
        };
        window.paint_quad(fill(part, Hsla { a: strength * opacity, ..color }));
    }
}

#[cfg(test)]
mod tests {
    use super::slider;

    #[test]
    fn the_slider_is_as_long_as_the_part_on_screen_and_never_too_short_to_take() {
        assert_eq!(slider(200., 24., 0., 24.), None);
        assert_eq!(slider(200., 48., 24., 24.), Some((100., 100.)));
        assert_eq!(slider(200., 5000., 0., 24.), Some((0., 20.)));
        assert_eq!(slider(200., 5000., 4976., 24.), Some((180., 20.)));
    }
}
