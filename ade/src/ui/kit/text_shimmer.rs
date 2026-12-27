//! `@rokartur/ui/text-shimmer`: a band of light goes over a text while what it names runs.

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, SharedString, Style, TextAlign, TextStyle,
    Window, point, px, size,
};

use super::{label, motion, part};
use crate::look::{duration, look, mix};

const SWEEP: Duration = Duration::from_millis(1800);
/// The dark after a sweep, a part of its time.
const PAUSE: f32 = 0.32;
/// Half of the band, in em.
const BAND: f32 = 2.2;
/// How strong the light is at a place in the band, whose middle is 0.
const FALLOFF: [(f32, f32); 7] = [(-1., 0.), (-0.5, 0.5), (-0.2, 0.9), (0., 1.), (0.2, 0.9), (0.5, 0.5), (1., 0.)];
/// The light has one strength across this many px.
const STEP: f32 = 1.5;

/// A text in one line, cut where its place ends.
#[derive(IntoElement)]
pub struct TextShimmer {
    id: ElementId,
    text: SharedString,
}

impl TextShimmer {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> TextShimmer {
        TextShimmer { id: id.into(), text: text.into() }
    }
}

impl RenderOnce for TextShimmer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = cx.background_executor().now();
        let since = *window.use_keyed_state(part(&self.id, "since"), cx, |_, _| now).read(cx);
        let size = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
        motion::crossfade(part(&self.id, "text"), &self.text, size, |text| Shimmer { text, since }, window, cx).min_w_0()
    }
}

struct Shimmer {
    text: SharedString,
    since: Instant,
}

/// Where the band's middle is `elapsed` after the text came, 0 before it and 1 past it.
fn sweep(elapsed: Duration) -> f32 {
    let elapsed = elapsed.saturating_sub(duration::INSTANT).as_secs_f32() / SWEEP.as_secs_f32();
    (elapsed % (1. + PAUSE)).min(1.)
}

/// How strong the light is `x` px into a text `width` px wide, in a font of `size`.
fn light(x: f32, width: f32, size: f32, sweep: f32) -> f32 {
    let at = (x - sweep * width) / (BAND * size) - (2. * sweep - 1.);
    let Some(after) = FALLOFF.iter().position(|(offset, _)| *offset > at).filter(|after| *after > 0) else { return 0. };
    let ((from, low), (to, high)) = (FALLOFF[after - 1], FALLOFF[after]);
    low + (high - low) * (at - from) / (to - from)
}

impl Element for Shimmer {
    type RequestLayoutState = TextStyle;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, TextStyle) {
        let style = window.text_style();
        let width = label::width(self.text.clone(), 0., &style, window);
        let height = style.line_height_in_pixels(window.rem_size());
        let layout = window.request_measured_layout(Style::default(), move |known, available, _, _| {
            let room = match available.width {
                AvailableSpace::Definite(room) => room.min(width),
                AvailableSpace::MinContent => px(0.),
                AvailableSpace::MaxContent => width,
            };
            size(known.width.unwrap_or(room), known.height.unwrap_or(height))
        });
        (layout, style)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut TextStyle, _: &mut Window, _: &mut App) {}

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        style: &mut TextStyle,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Out of sight it rests.
        if window.content_mask().bounds.intersect(&bounds).is_empty() {
            return;
        }
        let look = look(cx);
        let still = look.reduced_motion;
        let bright = window.text_style().color;
        let base = mix(bright, 0.12, look.text_muted);
        let sweep = if still { 0. } else { sweep(cx.background_executor().now().saturating_duration_since(self.since)) };
        if !still {
            window.request_animation_frame();
        }
        let size = f32::from(style.font_size.to_pixels(window.rem_size()));
        let line = style.line_height_in_pixels(window.rem_size());
        let width = f32::from(bounds.size.width);
        // The engine paints a text in plain colors: the band is painted in narrow slices of it.
        let middle = sweep * width + (2. * sweep - 1.) * BAND * size;
        let (from, to) = ((middle - BAND * size).clamp(0., width), (middle + BAND * size).clamp(0., width));
        let mut slices = vec![(0., from, base), (to, width, base)];
        let mut x = from;
        while x < to {
            let end = (x + STEP).min(to);
            slices.push((x, end, mix(bright, light((x + end) / 2., width, size, sweep), base)));
            x = end;
        }
        for (from, to, color) in slices.into_iter().filter(|(from, to, _)| to > from) {
            style.color = color;
            let slice = Bounds::new(bounds.origin + point(px(from), px(0.)), gpui_kit::size(px(to - from), bounds.size.height));
            window.with_content_mask(Some(ContentMask { bounds: slice }), |window| {
                let text = label::shape(self.text.clone(), 0., style, window);
                let _ = text.paint(bounds.origin, line, TextAlign::Left, None, window, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_crosses_the_text() {
        assert_eq!(sweep(Duration::ZERO), 0.);
        assert!((sweep(duration::INSTANT + SWEEP / 2) - 0.5).abs() < 0.001);
        assert_eq!(sweep(duration::INSTANT + SWEEP.mul_f32(1.2)), 1.);
        assert!(sweep(duration::INSTANT + SWEEP.mul_f32(1.42)) < 0.2);
        // Half way its middle is the text's.
        assert_eq!(light(50., 100., 10., 0.5), 1.);
        assert!((light(61., 100., 10., 0.5) - 0.5).abs() < 0.001);
        assert_eq!(light(80., 100., 10., 0.5), 0.);
        // At rest no text is lit.
        assert_eq!(light(0.1, 100., 10., 0.), 0.);
        assert_eq!(light(99.9, 100., 10., 1.), 0.);
    }
}
