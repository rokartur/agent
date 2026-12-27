//! The parts of "Use Agent in another app (MCP)" that the wizard, an approval and the settings share
//! (`external-mcp-views.tsx`).

use std::rc::Rc;

use ade_host::external_mcp::PendingView;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Div, FontWeight, HighlightStyle, SharedString, StyledText, Window, base, div, px};

use super::model::{goes_note, pending_line};
use crate::look::{look, mono_family, radius, text};
use crate::ui::environments::parts::{kept_focus, note, rows, sm, small, truncated, words, xs};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::Variant;
use crate::ui::kit::{focus_ring, focus_visible};

pub fn heading(words: impl Into<SharedString>) -> Div {
    text(div(), 500, 14., 20.).child(words.into())
}

/// `grid gap-…`.
pub fn stack(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

/// One of several to pick, a bordered card as wide as the dialog. What it says is the caller's to add.
pub struct Card {
    pub at: usize,
    pub of: usize,
    pub chosen: bool,
    pub off: bool,
    pub name: SharedString,
    /// Above and under its words.
    pub pad: f32,
}

pub fn card(card: Card, choose: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> base::Radio {
    let focus = kept_focus(("card", card.at), window, cx);
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 1., 0., cx));
    let look = look(cx);
    let (muted, border) = (look.surface_muted, if card.chosen { look.accent } else { look.border });
    base::Radio::new(("option", card.at))
        .checked(card.chosen)
        .disabled(card.off)
        .set_position(card.at + 1, card.of)
        .accessibility_label(card.name)
        .track_focus(&focus)
        .on_change(move |_, _, window, cx| choose(window, cx))
        .relative()
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(radius::LG)
        .border_1()
        .border_color(border)
        .when(card.chosen, |row| row.bg(muted))
        .when(!card.off, |row| row.hover(move |style| style.bg(muted)))
        .px(px(12.))
        .py(px(card.pad))
        .children(ring)
}

/// The levels an app may be given, `about` a second line of small words for each.
pub struct Levels {
    pub name: SharedString,
    /// Title, description, and what else is said of it.
    pub levels: Vec<(String, String, Option<String>)>,
    pub chosen: Option<usize>,
    pub off: bool,
}

pub fn levels(levels: Levels, choose: impl Fn(usize, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let (choose, of) = (Rc::new(choose), levels.levels.len());
    let cards = levels.levels.into_iter().enumerate().map(|(at, (title, about, more))| {
        let choose = choose.clone();
        let option = Card { at, of, chosen: levels.chosen == Some(at), off: levels.off, name: title.clone().into(), pad: 10. };
        card(option, move |window, cx| choose(at, window, cx), window, cx).child(heading(title)).child(note(about, cx)).children(more.map(|more| note(more, cx)))
    });
    let cards: Vec<_> = cards.collect();
    base::RadioGroup::new("levels").aria_label(levels.name).flex().flex_col().gap(px(8.)).children(cards)
}

/// A value to copy, with the button that copies it.
pub fn copy_row(id: &'static str, label: &'static str, value: &str, copied: bool, copy: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> Div {
    copy_line(cx)
        .child(note(label, cx).flex_none())
        .child(sm().flex_1().min_w_0().font_family(mono_family(cx)).child(words(id, value.to_string(), cx)))
        .child(small(SharedString::from(format!("copy-{id}")), Variant::Ghost, if copied { "Copied" } else { "Copy" }).name(format!("Copy {label}")).on_click(copy))
}

/// The frame of a value with its button.
pub fn copy_line(cx: &App) -> Div {
    div().flex().min_w_0().items_center().gap(px(8.)).rounded(radius::LG).border_1().border_color(look(cx).border).px(px(12.)).py(px(8.))
}

/// The sign-ins that wait, each with the button that opens it for the owner's answer.
pub fn pending_list(pending: &[PendingView], now: u64, review: impl Fn(&str, &mut Window, &mut App) + 'static, cx: &App) -> impl IntoElement + use<> {
    let review = Rc::new(review);
    let listed = pending.iter().map(|waiting| {
        let (id, review) = (waiting.id.clone(), review.clone());
        let line = format!("Access goes to {} {} · {}", waiting.redirect, goes_note(waiting), pending_line(waiting, now));
        div()
            .id(SharedString::from(waiting.id.clone()))
            .aria_label(waiting.app.clone())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .child(stack(2.).flex_1().min_w_0().child(text(truncated(waiting.app.clone()), 500, 14., 20.)).child(sm().text_color(look(cx).text_secondary).child(line)))
            .child(Badge::new("waiting", "Waiting").tone(Tone::Info))
            .child(small("review", Variant::Primary, "Review").name(format!("Review {}", waiting.app)).on_click(move |_, window, cx| review(&id, window, cx)))
    });
    rows("sign-ins", "Sign-ins waiting for your approval", listed.collect(), cx)
}

/// `before` and `after` around words that stand out: medium, or in the color of what explains.
pub fn emphasized(before: &str, strong: &str, after: &str, cx: &App) -> StyledText {
    let medium = HighlightStyle { font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
    let quiet = HighlightStyle { color: Some(look(cx).text_secondary), ..Default::default() };
    let middle = before.len()..before.len() + strong.len();
    let end = middle.end..middle.end + after.len();
    StyledText::new(format!("{before}{strong}{after}")).with_highlights([(middle, medium), (end, quiet)].into_iter().filter(|(range, _)| !range.is_empty()))
}

/// `list-decimal space-y-1 ps-5 text-sm`.
pub fn numbered(steps: &[&'static str]) -> Div {
    let steps = steps.iter().enumerate().map(|(at, step)| {
        let mark = sm().w(px(20.)).pr(px(6.)).flex_none().text_right().child(format!("{}.", at + 1));
        div().flex().child(mark).child(sm().flex_1().min_w_0().child(*step))
    });
    stack(4.).children(steps)
}

pub fn problem_line(said: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let said = said.into();
    xs().id("code-problem").role(gpui_kit::Role::Alert).aria_label(said.clone()).text_color(look(cx).danger).child(said)
}
