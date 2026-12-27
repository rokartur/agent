//! Text with its lines where the web's stand: a word fits a line without the blank after it, and a `<p>` leaves no
//! short word alone on its last line (`text-wrap: pretty`). The engine's own text does neither.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectedPart, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Style, TextStyle, WhiteSpace, Window, point, px,
    size,
};

use crate::ui::kit::label::shape;
use crate::ui::kit::typeset::{Even, breaks, even};

pub struct Paragraph {
    text: SharedString,
    even: Even,
    lines: Rc<RefCell<Vec<Range<usize>>>>,
}

/// The words of a `<p>`. Font, size and color are its parent's.
pub fn paragraph(text: impl Into<SharedString>) -> Paragraph {
    Paragraph { text: text.into(), even: Even::Pretty, lines: Rc::default() }
}

/// The words of any other element, such as a `<span>`.
pub fn span(text: impl Into<SharedString>) -> Paragraph {
    Paragraph { text: text.into(), even: Even::Auto, lines: Rc::default() }
}

/// The lines of `text` in `room`, each with its last blank. `width` measures a stretch with its last blanks or without.
fn lines(text: &str, room: f32, size: f32, style: Even, width: impl Fn(Range<usize>, bool) -> f32) -> Vec<Range<usize>> {
    let places = breaks(text);
    let (mut lines, mut start, mut last) = (Vec::new(), 0, 0);
    for &place in &places {
        // Widths add up in floats: the text's own width must fit it.
        if last > start && width(start..place, false) > room + 0.02 {
            lines.push(start..last);
            start = last;
        }
        last = place;
    }
    lines.push(start..text.len());
    even(&mut lines, &places, room, size, style, width);
    lines
}

impl IntoElement for Paragraph {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Paragraph {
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
        let (text, even, kept, of) = (self.text.clone(), self.even, self.lines.clone(), style.clone());
        let layout = window.request_measured_layout(Style::default(), move |known, available, window, _| {
            let whole = shape(text.clone(), 0., &of, window);
            let font_size = f32::from(of.font_size.to_pixels(window.rem_size()));
            let room = match (of.white_space, known.width, available.width) {
                (WhiteSpace::Nowrap, ..) | (_, None, AvailableSpace::MaxContent) => f32::MAX,
                (_, Some(width), _) | (_, None, AvailableSpace::Definite(width)) => width.into(),
                (_, None, AvailableSpace::MinContent) => 0.,
            };
            let width = |range: Range<usize>, blanks: bool| {
                let end = if blanks { range.end } else { range.start + text[range.clone()].trim_end().len() };
                f32::from(whole.x_for_index(end) - whole.x_for_index(range.start))
            };
            let lines = lines(&text, room, font_size, even, width);
            let wide = lines.iter().map(|line| width(line.clone(), false)).fold(0., f32::max);
            let height = height(&of, window) * lines.len() as f32;
            *kept.borrow_mut() = lines;
            // Blink lays out in 1/64 px.
            size(known.width.unwrap_or(px((wide * 64.).ceil() / 64.)), known.height.unwrap_or(height))
        });
        (layout, style)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut TextStyle, window: &mut Window, _: &mut App) {
        if window.is_inspected() {
            window.inspects_part(InspectedPart { text: Some(self.text.to_string()), bounds, ..Default::default() }, |_| {});
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, style: &mut TextStyle, _: &mut (), window: &mut Window, cx: &mut App) {
        // The color may have moved since the layout, with a hover or on its way to a new one.
        style.color = window.text_style().color;
        let height = height(style, window);
        for (index, range) in self.lines.borrow().iter().enumerate() {
            let line = shape(SharedString::from(self.text[range.clone()].trim_end().to_owned()), 0., style, window);
            let origin = bounds.origin + point(px(0.), height * index as f32);
            let _ = line.paint(origin, height, style.text_align, Some(bounds.size.width), window, cx);
        }
    }
}

fn height(style: &TextStyle, window: &Window) -> Pixels {
    style.line_height.to_pixels(style.font_size, window.rem_size())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each letter one wide.
    fn set(text: &str, room: f32, style: Even) -> Vec<&str> {
        let width = |range: Range<usize>, blanks: bool| if blanks { range.len() as f32 } else { text[range].trim_end().len() as f32 };
        lines(text, room, 1., style, width).into_iter().map(|line| &text[line]).collect()
    }

    #[test]
    fn a_word_fits_without_the_blank_after_it() {
        assert_eq!(set("one two six", 7., Even::Auto), ["one two ", "six"]);
        assert_eq!(set("one two six", 6., Even::Auto), ["one ", "two ", "six"]);
        assert_eq!(set("everything", 4., Even::Auto), ["everything"]);
        assert_eq!(set("", 4., Even::Pretty), [""]);
    }

    #[test]
    fn a_paragraph_leaves_no_short_word_alone() {
        let text = "a one-time code another computer links to this one with it";
        assert_eq!(set(text, 55., Even::Auto).last(), Some(&"it"));
        assert_ne!(set(text, 55., Even::Pretty).last(), Some(&"it"));
    }
}
