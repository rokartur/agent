//! Who manages this computer: the organization a managed policy names, with its support page. Every place the policy
//! locks says so with `managed_by`. Its refusals already name both, so `linked` makes their address a link.
//! Adapted from T3 Code, apps/web/src/components/ManagedPolicy.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::ops::Range;

use ade_host::settings::{ManagedPolicy, managed_policy};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, HighlightStyle, Hsla, InspectorElementId, LayoutId, Pixels, Role, SharedString, StyledText, UnderlineStyle, Window,
    div, point, px,
};

use crate::i18n::{tr, tr_with};
use crate::look::look;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::{host, query};

/// The managed policy of this computer, or none without one. The host reads it at its start only.
pub fn policy(cx: &mut App) -> Option<ManagedPolicy> {
    let held = query::blocking("managed-policy", |app| Ok(managed_policy(app.state())), cx);
    held.data(cx).and_then(|policy| policy.as_ref().clone())
}

/// "Managed by <organization>." with a link to its support page.
pub fn managed_by(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    // Drawn again once the policy is read.
    window.use_keyed_state("policy", cx, |_, cx| {
        let held = query::blocking("managed-policy", |app| Ok(managed_policy(app.state())), cx);
        query::watch(&held, cx)
    });
    let policy = policy(cx)?;
    let words = tr_with("Managed by {organization}.", &[("organization", &policy.owner)], cx);
    let help = policy.support_url.map(|url| {
        let label = tr("Get help", cx);
        super::layout::link("policy-help", label, window, cx).role(Role::Link).data("href", &url).font_weight(gpui_kit::FontWeight::NORMAL).on_click(move |_, window, cx| open(url.clone(), window, cx))
    });
    Some(div().flex().flex_wrap().gap(px(4.)).text_color(look(cx).text_secondary).child(words).children(help).into_any_element())
}

/// Opens a web page in the browser of the system, and says so when it cannot.
pub fn open(url: String, window: &mut Window, cx: &mut App) {
    let opened = host::call(|app| async move { ade_host::thread::open_link(app.state(), String::new(), url).await }, cx);
    window
        .spawn(cx, async move |cx| {
            if opened.await.is_err() {
                let _ = cx.update(|window, cx| {
                    toast_stack::show(Toast::warning(tr("Could not open this link.", cx)), window, cx);
                });
            }
        })
        .detach();
}

/// The web addresses in `text`, without the punctuation of the sentence around them.
fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("http").map(|at| at + from) {
        from = start + 4;
        let rest = &text[start..];
        let Some(scheme) = ["https://", "http://"].iter().find(|scheme| rest.starts_with(**scheme)) else { continue };
        let raw = &rest[..rest.find(|char: char| char.is_whitespace() || "<>\"'`".contains(char)).unwrap_or(rest.len())];
        let mut closing = raw.matches(')').count() as i64 - raw.matches('(').count() as i64;
        let mut end = raw.len();
        while let Some(last) = raw[..end].chars().next_back() {
            if last == ')' && closing > 0 {
                closing -= 1;
            } else if !".,;:!?".contains(last) {
                break;
            }
            end -= last.len_utf8();
        }
        if end > scheme.len() {
            found.push(start..start + end);
            from = start + end;
        }
    }
    found
}

/// Plain text with its web addresses as links.
pub fn linked(id: &'static str, text: impl Into<SharedString>, cx: &App) -> AnyElement {
    let text = text.into();
    let ranges = links(&text);
    if ranges.is_empty() {
        return text.into_any_element();
    }
    let color = look(cx).accent;
    let style = HighlightStyle { color: Some(color), underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }), ..Default::default() };
    let links = ranges.iter().map(|range| (range.clone(), text[range.clone()].to_string().into())).collect();
    let words = StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (range, style)));
    Linked { id: id.into(), words, links, name: None }.into_any_element()
}

/// A sentence with an underlined button at its end, which opens `url`: `{text} <button>{name}</button>` in a `<p>`.
pub fn ending(id: impl Into<ElementId>, text: impl std::fmt::Display, name: impl Into<SharedString>, url: impl Into<SharedString>, color: Hsla) -> AnyElement {
    let name = name.into();
    // A button's words stay on one line.
    let text = format!("{text} {}", name.replace(' ', "\u{a0}"));
    let range = text.len() - name.replace(' ', "\u{a0}").len()..text.len();
    let style = HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }), ..Default::default() };
    let words = StyledText::new(text).with_highlights([(range.clone(), style)]);
    Linked { id: id.into(), words, links: vec![(range, url.into())], name: Some(name) }.into_any_element()
}

/// Text with an element over each of its addresses, which takes its clicks and its focus: the engine's own
/// `InteractiveText` hears the mouse only.
struct Linked {
    id: ElementId,
    words: StyledText,
    links: Vec<(Range<usize>, SharedString)>,
    /// What a button says, whose address is not shown.
    name: Option<SharedString>,
}

impl Linked {
    fn link(&self, index: usize, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let (range, url) = self.links[index].clone();
        let layout = self.words.layout().clone();
        let (from, to) = (layout.position_for_index(range.start)?, layout.position_for_index(range.end)?);
        // An address broken over lines takes their whole width.
        let (left, right) = if from.y == to.y { (from.x, to.x) } else { (bounds.left(), bounds.right()) };
        let place = Bounds::from_corners(point(left, from.y), point(right, to.y + layout.line_height()));
        let focus = window.use_keyed_state(("link", index), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(2.), 0., 1., cx));
        let mut link = div()
            .id(("link", index))
            .relative()
            .w(place.size.width)
            .h(place.size.height)
            .track_focus(&focus)
            .role(if self.name.is_some() { Role::Button } else { Role::Link })
            .aria_label(self.name.clone().unwrap_or_else(|| url.clone()))
            .data("href", &url)
            .cursor_pointer()
            .on_click(move |event, window, cx| {
                let on_words = layout.index_for_position(event.position()).is_ok_and(|at| range.contains(&at));
                if on_words || event.is_keyboard() {
                    open(url.to_string(), window, cx);
                }
            })
            .children(ring)
            .into_any_element();
        link.prepaint_as_root(place.origin, place.size.map(AvailableSpace::Definite), window, cx);
        Some(link)
    }
}

impl Element for Linked {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.words.request_layout(None, None, window, cx)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        self.words.prepaint(None, None, bounds, &mut (), window, cx);
        (0..self.links.len()).filter_map(|index| self.link(index, bounds, window, cx)).collect()
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), links: &mut Vec<AnyElement>, window: &mut Window, cx: &mut App) {
        self.words.paint(None, None, bounds, &mut (), &mut (), window, cx);
        for link in links {
            link.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_ends_before_the_sentences_punctuation() {
        let found = |text: &str| links(text).into_iter().map(|range| text[range].to_string()).collect::<Vec<_>>();
        assert_eq!(found("Locked by Orchard. See https://help.example/a(b)."), ["https://help.example/a(b)"]);
        assert_eq!(found("(http://a.test/x), https://b.test?"), ["http://a.test/x", "https://b.test"]);
        assert!(found("httpd and https:// alone").is_empty());
    }
}
