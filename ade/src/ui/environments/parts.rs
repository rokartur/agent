//! The few shapes every page and dialog here is made of, in the web's own classes.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::{GlobalState, SelectableText, TextSelectionHandle, TextSelectionRegistration, Transition, transition};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Div, ElementId, FocusHandle, HighlightStyle, HitboxBehavior, Hsla, InteractiveText, MouseButton, PathBuilder, Pixels, Role, SharedString,
    Stateful, StyledText, TextRun, Transformation, UnderlineStyle, Window, canvas, div, fill, percentage, point, px,
};

pub use super::paragraph::{paragraph, span};
use crate::host;
use crate::look::{duration, look, mix, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::Dialog;
use crate::ui::kit::label::Label;
use crate::ui::kit::select::Select;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::{focus_ring, focus_visible, motion};

/// `text-sm`.
pub fn sm() -> Div {
    text(div(), 400, 14., 20.)
}

/// `text-xs`.
pub fn xs() -> Div {
    text(div(), 400, 12., 16.)
}

/// `text-xs text-secondary`: what explains the thing above it.
pub fn note(words: impl Into<SharedString>, cx: &App) -> Div {
    xs().text_color(look(cx).text_secondary).child(paragraph(words))
}

/// A [`note`] that ends in an ellipsis where its row does.
pub fn short_note(words: impl Into<SharedString>, cx: &App) -> Div {
    xs().text_color(look(cx).text_secondary).truncate().child(words.into())
}

/// A [`note`] after a name on its line, on the same baseline. The engine lines up the boxes, not the letters.
pub fn beside(note: Div) -> Div {
    note.mt(px(2.5)).flex_none()
}

/// Text to select and copy.
pub fn words(id: impl Into<ElementId>, words: impl Into<SharedString>, cx: &App) -> SelectableText {
    SelectableText::new(id, words).selection_color(look(cx).selection)
}

/// A code to type on another device, `text-lg tracking-widest select-all`: a press takes the whole of it.
pub fn one_time_code(code: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let code = code.into();
    let kept = window.use_keyed_state(code.clone(), cx, |window, cx| {
        let handle = TextSelectionHandle::new(code.to_string(), cx);
        let redrawn = handle.refresh_window_on_change(window, cx);
        (handle, redrawn)
    });
    let handle = kept.read(cx).0.clone();
    let (color, taken) = (look(cx).selection, handle.clone());
    let ground = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let place = TextSelectionRegistration::new(hitbox, bounds).with_rendered_element(&handle, window, cx).in_paint_order();
            handle.register(place, window, cx);
            if handle.has_local_selection(cx) || handle.snapshot(cx).is_some() {
                window.paint_quad(fill(bounds, color));
            }
        },
    );
    let letters = div().id("letters").relative().cursor_text().child(ground.absolute().inset_0()).child(Label::new(code).tracking(0.1)).on_mouse_down(MouseButton::Left, move |_, window, cx| {
        // Not the start of a drag from one letter to another.
        GlobalState::suppress_text_selection(cx);
        taken.set_local_selection(true, cx);
        window.refresh();
    });
    text(div(), 400, 18., 28.).id("code").data("class", "pairing-code").flex().font_family(mono_family(cx)).child(letters)
}

/// What went wrong, read out at once.
pub fn problem(id: impl Into<ElementId>, said: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let said = said.into();
    sm().id(id).role(Role::Alert).aria_label(said.clone()).min_w_0().text_color(look(cx).danger).child(words("words", said, cx))
}

/// `font-mono text-xs`.
pub fn code(id: impl Into<ElementId>, line: impl Into<SharedString>, cx: &App) -> Div {
    xs().min_w_0().font_family(mono_family(cx)).child(words(id, line, cx))
}

/// A line that says what goes on, read out when nothing else is.
pub fn status(id: impl Into<ElementId>, line: Div) -> Stateful<Div> {
    line.id(id).role(Role::Status)
}

/// `grid gap-3`: the fields of a dialog.
pub fn form() -> Div {
    div().flex().flex_col().gap(px(12.))
}

/// The buttons at the end of a dialog.
pub fn footer() -> Div {
    div().flex().flex_wrap().items_center().justify_end().gap(px(8.))
}

pub fn small(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>) -> Button {
    Button::new(id).variant(variant).size_of(Size::Sm).label(label)
}

/// A titled part of a page, with what turns it on or off beside its title.
#[derive(IntoElement)]
pub struct Section {
    id: ElementId,
    title: SharedString,
    description: SharedString,
    control: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl Section {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, description: impl Into<SharedString>) -> Section {
        Section { id: id.into(), title: title.into(), description: description.into(), control: None, children: Vec::new() }
    }

    pub fn control(mut self, control: impl IntoElement) -> Section {
        self.control = Some(control.into_any_element());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = div().flex_1().min_w_0().child(text(div(), 500, 14., 20.).child(self.title.clone())).child(note(self.description, cx));
        div()
            .id(self.id)
            .role(Role::Region)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().items_start().gap(px(12.)).child(words).children(self.control))
            .children(self.children)
    }
}

/// `rounded-md border border-border`: the frame of a row or a form in a page.
pub fn framed(cx: &App) -> Div {
    div().rounded(radius::MD).border_1().border_color(look(cx).border)
}

/// A name that ends in an ellipsis where the row does.
pub fn truncated(words: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(words.into())
}

/// The icons a computer can carry on this device, each with its glyph.
pub const ICONS: [(&str, &str); 7] =
    [("laptop", "laptop"), ("desktop", "monitor"), ("server", "hard-drive"), ("cloud", "cloud"), ("terminal", "square-terminal"), ("home", "house"), ("box", "package")];

/// The icon `name`, or the one its kind gets when none was picked.
pub fn environment_icon(name: &str, fallback: &str, size: f32) -> Icon {
    let glyph = |name: &str| ICONS.iter().find(|(icon, _)| *icon == name).map(|(_, glyph)| *glyph);
    icon(glyph(name).or_else(|| glyph(fallback)).unwrap_or("monitor"), size)
}

/// `w-[…rem] max-w-[94vw]`: the width of a dialog in rem of 16 px.
pub fn wide(dialog: Dialog, rem: f32, window: &Window) -> Dialog {
    dialog.w(px(rem * 16.)).max_w(window.viewport_size().width * 0.94)
}

/// `animate-spin`: a turn a second.
pub fn turning(name: &str, size: f32) -> impl IntoElement {
    let turn = Animation::new(Duration::from_secs(1)).repeat();
    icon(name, size).with_animation("turning", turn, |icon, done| icon.transform(Transformation::rotate(percentage(done.clamp(0., 1.)))))
}

/// The web's own style of a native select, `rounded-md border border-border bg-background px-2 py-1 text-sm`.
pub fn plain(select: Select, cx: &App) -> Select {
    let look = look(cx);
    // The browser sets its own height by the text.
    let high = px(28.5);
    select.native().h(high).min_h(high).rounded(radius::MD).border_color(look.border).bg(look.background)
}

/// The mark of a radio, `size-4 rounded-full border`, five pixels thick once it is chosen, which it gets in motion.
pub fn radio_dot(id: impl Into<ElementId>, chosen: bool, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> Div {
    let gets = Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD));
    let at = transition(id.into(), if chosen { 1. } else { 0. }, gets, window, cx);
    let look = look(cx);
    let line = 1. + 4. * at;
    let ring = focus_visible(focus, window).then(|| focus_ring(px(8.), line, 1., cx));
    let dot = div().relative().mt(px(2.)).size(px(16.)).flex_none().rounded_full().children(ring);
    dot.border(px(line)).border_color(mix(look.control_on, at, look.border_strong)).bg(if chosen { look.control_glyph } else { look.background })
}

/// A focus handle a stateless element keeps between frames.
pub fn kept_focus(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// `divide-y divide-border rounded-lg border border-border`: rows with a line between them.
pub fn rows(id: impl Into<ElementId>, name: impl Into<SharedString>, rows: Vec<Stateful<Div>>, cx: &App) -> Stateful<Div> {
    let border = look(cx).border;
    let rows = rows.into_iter().enumerate().map(|(index, row)| row.role(Role::ListItem).when(index > 0, |row| row.border_t_1().border_color(border)));
    div().id(id).role(Role::List).aria_label(name).flex().flex_col().rounded(px(8.)).border_1().border_color(border).children(rows.collect::<Vec<_>>())
}

/// `text-sm text-secondary`: a line of a page that explains it.
pub fn about(words: impl Into<SharedString>, cx: &App) -> Div {
    sm().text_color(look(cx).text_secondary).child(paragraph(words))
}

/// The room before the words of a summary, for its triangle.
pub const FOLD: f32 = 12.24;

/// The browser's own mark before a summary in 14 px: 0.66 em wide, and it stands on the baseline.
pub fn triangle(open: bool) -> impl IntoElement {
    let draw = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let at = |x: f32, y: f32| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
        let corners = if open { [at(0., 0.07), at(1., 0.07), at(0.5, 0.93)] } else { [at(0., 0.), at(0.86, 0.5), at(0., 1.)] };
        let mut path = PathBuilder::fill();
        path.move_to(corners[0]);
        path.line_to(corners[1]);
        path.line_to(corners[2]);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, window.text_style().color);
        }
    };
    canvas(|_, _, _| (), draw).absolute().left_0().top(px(5.5)).size(px(9.24))
}

/// `<details>` with the browser's own mark before its summary; `inside` is drawn while it is open.
pub fn details<E: IntoElement>(id: &'static str, summary: Div, inside: impl FnOnce(&mut Window, &mut App) -> E, window: &mut Window, cx: &mut App) -> Div {
    let state = window.use_keyed_state(id, cx, |_, cx| (false, cx.focus_handle()));
    let (open, focus) = state.read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
    let summary =
        summary.id(id).role(Role::Button).aria_expanded(open).track_focus(&focus.clone().tab_stop(true)).relative().pl(px(FOLD)).cursor_pointer().child(triangle(open)).children(ring).on_click(
            move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.0 = !state.0;
                    cx.notify();
                });
            },
        );
    let inside = open.then(|| inside(window, cx));
    div().child(summary).children(inside)
}

/// Words with some of them set as code: `(words, is code)`.
pub fn mixed(parts: &[(&str, bool)], color: Hsla, cx: &App) -> StyledText {
    let look = look(cx);
    let run = |(words, code): &(&str, bool)| {
        let font = if *code { look.mono.clone() } else { look.sans.clone() };
        TextRun { len: words.len(), font, color, background_color: None, underline: None, strikethrough: None }
    };
    let words: String = parts.iter().map(|(words, _)| *words).collect();
    StyledText::new(words).with_runs(parts.iter().map(run).collect())
}

/// The web addresses in plain text, without the punctuation of the sentence around them (`panelLinks`).
fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("http").map(|at| from + at) {
        from = start + 4;
        let Some(scheme) = ["https://", "http://"].into_iter().find(|scheme| text[start..].starts_with(scheme)) else { continue };
        let ends = |letter: char| letter.is_whitespace() || "<>\"'`".contains(letter);
        let raw = &text[start..][..text[start..].find(ends).unwrap_or(text.len() - start)];
        let mut closing = raw.matches(')').count() as isize - raw.matches('(').count() as isize;
        let mut end = raw.len();
        while let Some(last) = raw[..end].chars().next_back() {
            closing -= isize::from(last == ')');
            if !(".,;:!?".contains(last) || last == ')' && closing >= 0) {
                break;
            }
            end -= 1;
        }
        if end > scheme.len() {
            found.push(start..start + end);
        }
        from = start + raw.len().max(4);
    }
    found
}

/// Plain text with its web addresses as links (`panel-text.tsx`). Text without one can be selected.
pub fn panel_text(id: &'static str, said: impl Into<SharedString>, cx: &App) -> AnyElement {
    let said = said.into();
    let links = links(&said);
    if links.is_empty() {
        return words(id, said, cx).into_any_element();
    }
    let underline = HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }), ..Default::default() };
    let line = StyledText::new(said.clone()).with_highlights(links.iter().map(|link| (link.clone(), underline)));
    let urls: Vec<String> = links.iter().map(|link| said[link.clone()].to_string()).collect();
    InteractiveText::new(id, line).on_click(links, move |index, window, cx| open_link(urls[index].clone(), "Could not open this link.", window, cx)).into_any_element()
}

/// Opens a web address outside the app; a toast says when that failed.
pub fn open_link(url: String, failed: &'static str, window: &mut Window, cx: &mut App) {
    let opened = host::call(move |app| async move { ade_host::thread::open_link(app.state(), String::new(), url).await }, cx);
    window
        .spawn(cx, async move |cx| {
            if opened.await.is_err() {
                let _ = cx.update(|window, cx| toast_stack::show(Toast::warning(failed), window, cx));
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_ends_before_the_punctuation_of_its_sentence() {
        let found = |text: &str| links(text).into_iter().map(|link| text[link].to_string()).collect::<Vec<_>>();
        assert_eq!(found("See https://example.com/a, or (http://example.com/b)."), ["https://example.com/a", "http://example.com/b"]);
        assert_eq!(found("https://example.com/a_(b)"), ["https://example.com/a_(b)"]);
        assert_eq!(found("\"https://example.com\" said"), ["https://example.com"]);
        assert!(found("https:// and httpx://a and plain text").is_empty());
    }
}
