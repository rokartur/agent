//! The words of the transcript: Markdown with this app's own fences, and plain text as it was written
//! (`transcript-markdown.tsx`, `panel-text.tsx`). A row is one document to select in; what finding or a voice marks in
//! it is drawn over its texts (`transcript-selection.tsx`, `read-aloud-tracking.ts`).

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ClickEvent, Element, ElementId, GlobalElementId, HighlightStyle, InspectedPart, InspectorElementId, LayoutId, Pixels, Role, SharedString, StyledText, TextLayout, UnderlineStyle, Window, div, fill,
    px,
};

use super::links::panel_links;
use crate::look::{fade, look};
use crate::prefs;
use crate::ui::kit::markdown::{Markdown, image_source};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::kit::selectable::{self, Instead, Place, Selectable, Texts, selectable};

/// What a click on a link does with its address.
pub type OnLink = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;
/// What another button than the first does on a link or, as told, on a picture's.
pub type OnAux = Rc<dyn Fn(&str, bool, &ClickEvent, &mut Window, &mut App)>;

/// What finding marks in a row: the query in lower case, and which of its matches there is the one shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Marks {
    pub query: SharedString,
    pub current: Option<usize>,
}

/// The texts of the row a voice reads, as they stood in the last frame, for a click on a word.
pub type Seen = Rc<RefCell<Option<Texts>>>;

/// The word a voice says now, as its place from the end of what it reads.
#[derive(Clone)]
pub struct Spoken {
    pub text: SharedString,
    pub range: Range<usize>,
    pub seen: Seen,
    /// Takes the word's box once it is drawn, to keep it in view.
    pub shown: Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>,
}

/// A reply's Markdown, or a finished part of it.
pub fn markdown(id: impl Into<ElementId>, text: SharedString, streaming: bool, on_link: &OnLink, cx: &App) -> Markdown {
    let preferences = prefs::get(cx);
    let on_link = on_link.clone();
    Markdown::new(id, text)
        .transcript(preferences.word_wrap, preferences.math)
        .streaming(streaming)
        .on_link(move |target, event, window, cx| on_link(&target.href, event.modifiers().secondary(cx), window, cx))
        // The web's page has no pictures from the net either: an address in a reply must not tell its server who reads it.
        .images(Rc::new(|src| src.starts_with("data:").then(|| image_source(src)).flatten()))
        .fences(Rc::new(move |fence, window, cx| super::fences::draw(fence, streaming, window, cx)))
}

/// Plain text to select in, outside of a row.
pub fn readable(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Selectable {
    selectable(id, plain(text))
}

/// One row to select in, with what is marked over its texts.
pub fn document(id: impl Into<ElementId>, child: impl IntoElement, marks: Option<Marks>, spoken: Option<Spoken>, cx: &App) -> Selectable {
    let look = look(cx);
    let (found, current, word) = (fade(look.warning, 0.25), fade(look.warning, 0.6), fade(look.warning, 0.45));
    let document = selectable(id, child);
    if marks.is_none() && spoken.is_none() {
        return document;
    }
    document.over(move |texts, window, cx| {
        let whole = texts.whole();
        for (nth, range) in marks.iter().flat_map(|marks| places(&whole, &marks.query).into_iter().map(|range| (marks.current, range))).enumerate().map(|(nth, (current, range))| (current == Some(nth), range)) {
            let boxes = texts.boxes(range.clone());
            told(if nth { "find-current" } else { "find" }, &whole[range], &boxes, window);
            for bounds in boxes {
                window.paint_quad(fill(bounds, if nth { current } else { found }));
            }
        }
        if let Some(spoken) = spoken {
            *spoken.seen.borrow_mut() = Some(texts.clone());
            let place = drawn_word(&whole, &spoken.text, spoken.range.clone());
            if let Some(first) = place.and_then(|range| {
                let boxes = texts.boxes(range.clone());
                told("read-aloud", &whole[range], &boxes, window);
                for bounds in &boxes {
                    window.paint_quad(fill(*bounds, word));
                }
                boxes.first().copied()
            }) {
                (spoken.shown)(first, window, cx);
            }
        }
    })
}

/// Tells the end to end tests what is marked here, as a page's highlights did.
fn told(name: &'static str, said: &str, boxes: &[Bounds<Pixels>], window: &mut Window) {
    if let Some(bounds) = boxes.first().filter(|_| window.is_inspected()) {
        window.inspects_part(InspectedPart { data: vec![("highlight", name.into()), ("said", said.into())], bounds: *bounds, ..Default::default() }, |_| {});
    }
}

/// Each place of `query`, which is in lower case, in `text`, whatever the case there.
pub fn places(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    // A letter may take more bytes in lower case, so each byte there remembers the letter it came from.
    let (mut lower, mut from) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1));
    for (at, char) in text.char_indices() {
        lower.extend(char.to_lowercase());
        from.resize(lower.len(), at);
    }
    let end = |at: usize| from[at] + text[from[at]..].chars().next().map_or(0, char::len_utf8);
    lower.match_indices(query).map(|(at, found)| from[at]..end(at + found.len() - 1)).collect()
}

/// The words of `text` with their places.
fn words(text: &str) -> impl DoubleEndedIterator<Item = (usize, &str)> {
    text.split_whitespace().map(move |word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// Pairs the words drawn with those spoken, from the end: a reading "from here" speaks the last part alone, and earlier
/// copies of its words may stand before it. Each pair has the word's place in `drawn` and in `spoken`.
fn pairs<'a>(drawn: &'a str, spoken: &'a str) -> impl Iterator<Item = (Range<usize>, usize)> + 'a {
    let mut end = spoken.len();
    words(drawn).rev().filter_map(move |(at, word)| {
        let found = spoken.get(..end)?.rfind(word)?;
        end = found;
        Some((at..at + word.len(), found))
    })
}

/// The drawn word that is spoken at `range`.
fn drawn_word(drawn: &str, spoken: &str, range: Range<usize>) -> Option<Range<usize>> {
    let mut last = None;
    for (word, at) in pairs(drawn, spoken) {
        if at + word.len() <= range.start {
            break;
        }
        last = Some(word);
    }
    last
}

/// The place in `spoken` of the word drawn at `index`.
pub fn spoken_at(drawn: &str, spoken: &str, index: usize) -> Option<usize> {
    pairs(drawn, spoken).find(|(word, _)| word.contains(&index)).map(|(_, at)| at)
}

/// Text as it was written, its line ends and blanks kept, wrapped where its place ends.
pub fn plain(text: impl Into<SharedString>) -> Words {
    Words { text: text.into(), before: "\n", links: None, aux: None, runs: Vec::new(), found: Vec::new(), taps: Vec::new(), drawn: None }
}

/// Such a text with its web addresses as links, which `on_link` opens.
pub fn linked(id: impl Into<ElementId>, text: impl Into<SharedString>, on_link: &OnLink) -> Words {
    Words { links: Some((id.into(), on_link.clone())), ..plain(text) }
}

pub struct Words {
    text: SharedString,
    before: &'static str,
    links: Option<(ElementId, OnLink)>,
    aux: Option<OnAux>,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    /// Its web addresses, and what takes their clicks and the focus over the text.
    found: Vec<(Range<usize>, SharedString)>,
    taps: Vec<AnyElement>,
    drawn: Option<(AnyElement, TextLayout)>,
}

impl Words {
    /// What parts it from the text before it in a copy.
    pub fn after(mut self, before: &'static str) -> Words {
        self.before = before;
        self
    }

    /// What the other buttons do on a link of it.
    pub fn on_aux(mut self, on_aux: OnAux) -> Words {
        self.aux = Some(on_aux);
        self
    }

    /// Parts of it in another style.
    pub fn styled(mut self, runs: Vec<(Range<usize>, HighlightStyle)>) -> Words {
        self.runs = runs;
        self
    }

    /// What takes the clicks and the focus of link `ix` over `bounds`; one that takes several lines is one link.
    fn tap(&self, ix: usize, line: usize, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let (_, on_link) = self.links.as_ref()?;
        let (on_link, url) = (on_link.clone(), self.found[ix].1.clone());
        let mut tap = div().id(SharedString::from(format!("link {ix} {line}"))).relative().size_full().cursor_pointer();
        if line == 0 {
            let focus = window.use_keyed_state(("link", ix), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(px(2.), 0., 2., cx));
            tap = tap.track_focus(&focus).role(Role::Link).data("href", url.clone()).aria_label(url.clone()).children(ring);
        }
        if let Some(on_aux) = self.aux.clone() {
            let url = url.clone();
            tap = tap.on_aux_click(move |event, window, cx| on_aux(&url, false, event, window, cx));
        }
        let mut tap = tap.on_click(move |event, window, cx| on_link(&url, event.modifiers().secondary(cx), window, cx)).into_any_element();
        tap.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        Some(tap)
    }
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = Option<Place>;

    fn id(&self) -> Option<ElementId> {
        self.links.as_ref().map(|(id, _)| id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut runs = std::mem::take(&mut self.runs);
        self.found = match &self.links {
            Some(_) => panel_links(&self.text).into_iter().map(|(start, url)| (start..start + url.len(), url.to_string().into())).collect(),
            None => Vec::new(),
        };
        let underline = HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }), ..Default::default() };
        runs.extend(self.found.iter().map(|(range, _)| (range.clone(), underline)));
        runs.sort_by_key(|(range, _)| range.start);
        let text = StyledText::new(self.text.clone()).with_highlights(runs);
        let layout = text.layout().clone();
        let mut element = text.into_any_element();
        let id = element.request_layout(window, cx);
        self.drawn = Some((element, layout));
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<Place> {
        let (element, layout) = self.drawn.as_mut()?;
        element.prepaint(window, cx);
        let layout = layout.clone();
        let boxes: Vec<_> = self.found.iter().map(|(range, _)| selectable::lines(&layout, bounds, range.clone())).collect();
        self.taps = boxes.into_iter().enumerate().flat_map(|(ix, boxes)| boxes.into_iter().enumerate().map(move |(line, bounds)| (ix, line, bounds))).filter_map(|(ix, line, bounds)| self.tap(ix, line, bounds, window, cx)).collect();
        selectable::separate(self.before);
        selectable::add(self.text.clone(), layout, bounds, Instead::Same)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), place: &mut Option<Place>, window: &mut Window, cx: &mut App) {
        let Some((element, layout)) = &mut self.drawn else { return };
        if let Some(range) = place.as_ref().and_then(Place::selected) {
            let color = look(cx).selection;
            for line in selectable::lines(layout, bounds, range) {
                window.paint_quad(fill(line, color));
            }
        }
        element.paint(window, cx);
        for tap in &mut self.taps {
            tap.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_is_found_in_any_case_and_where_lower_case_is_longer() {
        assert_eq!(places("One one ONE", "one"), [0..3, 4..7, 8..11]);
        // "İ" takes two bytes and three in lower case.
        assert_eq!(places("İx X", "x"), [2..3, 4..5]);
        assert!(places("text", "").is_empty());
    }

    #[test]
    fn the_word_a_voice_says_is_found_from_the_end() {
        let drawn = "the cat saw the dog and the bird";
        let spoken = "the dog and the bird";
        assert_eq!(drawn_word(drawn, spoken, 0..3), Some(12..15));
        assert_eq!(drawn_word(drawn, spoken, 12..15), Some(24..27));
        assert_eq!(spoken_at(drawn, spoken, 17), Some(4));
        assert_eq!(spoken_at(drawn, spoken, 25), Some(12));
    }

    #[test]
    fn words_the_voice_leaves_out_are_passed_over() {
        let drawn = "Run this: ls -la then read it";
        assert_eq!(drawn_word(drawn, "Run this: then read it", 10..14), Some(17..21));
    }
}
