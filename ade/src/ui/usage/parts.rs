//! What several views of the usage page draw: a provider's mark and color, a bar that fills, a list of notes, and tables
//! whose columns share the width as an HTML table's do.

use gpui_kit::base::ScrollbarAxis::{Both, Horizontal};
use gpui_kit::base::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Hsla, Pixels, Role, SharedString, Window, div, px, relative};

use super::model;
use crate::look::{duration, fade, look, mix, radius, text};
use crate::ui::icons::{brand, has_brand, icon};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::{label, motion, part, tabular};

/// The mark Agent ships for this provider, by its name under `assets/brands`.
pub fn brand_of(provider: &str) -> Option<&str> {
    let name = match provider {
        "anthropic" => "claude",
        "openai-codex" | "codex" => "openai",
        "xai" => "grok",
        "google" => "gemini",
        _ if provider.starts_with("claude") => "claude",
        other => other,
    };
    has_brand(name).then_some(name)
}

/// A provider's mark, else the first letter of its name: never another brand's logo.
pub fn mark(provider: &str, size: f32, cx: &App) -> AnyElement {
    mark_of(provider, size, |letter| letter.size(px(size)), cx)
}

/// The mark beside a text, where a letter takes only its own room.
pub fn mark_beside(provider: &str, size: f32, cx: &App) -> AnyElement {
    mark_of(provider, size, |letter| letter, cx)
}

fn mark_of(provider: &str, size: f32, sized: impl FnOnce(Div) -> Div, cx: &App) -> AnyElement {
    if let Some(name) = brand_of(provider) {
        return brand(name, size).into_any_element();
    }
    let look = look(cx);
    let letter: String = model::provider_label(provider).chars().take(1).flat_map(char::to_uppercase).collect();
    sized(crate::look::page::text(div(), 500, 9., 12.857))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .bg(look.surface_muted)
        .text_color(look.text_secondary)
        .child(letter)
        .into_any_element()
}

/// `--usage-c1` to `--usage-c8`: one color per provider, from the design's tones.
pub fn color(provider: &str, all: &[String], cx: &App) -> Hsla {
    let look = look(cx);
    let own = mix(look.foreground, 0.55, look.background);
    [look.tone_sky, look.tone_amber, look.tone_green, look.tone_orchid, look.tone_rose, look.tone_teal, look.tone_violet, own][model::slot(provider, all)]
}

/// How warm a limit's bar is: by what is used, whichever way it fills.
pub fn heat(used: f64, cx: &App) -> Hsla {
    let look = look(cx);
    if used >= 90. {
        look.danger
    } else if used >= 70. {
        look.warning
    } else {
        look.accent
    }
}

/// `.usage-meter`: a round track of `height` px, `share` of it full in `color`, which grows and shrinks in 240 ms.
pub fn meter(id: impl Into<ElementId>, share: f64, height: f32, color: Hsla, window: &mut Window, cx: &mut App) -> Div {
    let share = transition(part(&id.into(), "share"), share as f32, Transition::new(duration::CONSIDERED).easing(motion::easing(motion::STANDARD)), window, cx);
    let track = div().relative().h(px(height)).overflow_hidden().rounded_full().bg(look(cx).surface_muted);
    track.child(div().id("fill").h_full().rounded_full().w(relative(share)).bg(color))
}

/// Lines with a sign before each, `name` for a screen reader. None without a line.
pub fn notes(name: &'static str, lines: &[String], cx: &App) -> Option<impl IntoElement + use<>> {
    let row = |(at, line): (usize, &String)| div().id(at).role(Role::ListItem).flex().gap(px(6.)).child(div().mt(px(2.)).child(icon("info", 16.))).child(div().min_w_0().child(line.clone()));
    let list = text(div(), 400, 12., 16.).id(name).role(Role::List).aria_label(name).flex().flex_col().gap(px(4.)).text_color(look(cx).text_secondary);
    (!lines.is_empty()).then(|| list.children(lines.iter().enumerate().map(row)))
}

/// An empty line takes no room.
pub fn small(line: impl Into<SharedString>, cx: &App) -> Div {
    let line = line.into();
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).children((!line.is_empty()).then_some(line))
}

pub fn quiet(line: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 14., 20.).text_color(look(cx).text_secondary).child(line.into())
}

/// A heading of the page, `text-sm font-medium`.
pub fn heading(id: &'static str, title: &'static str) -> impl IntoElement {
    text(div(), 500, 14., 20.).id(id).role(Role::Heading).aria_level(2).aria_label(title).child(title)
}

/// A small button of the second rank with only a text.
pub fn action(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).variant(Variant::Secondary).size_of(Size::Sm).label(label)
}

pub fn ghost(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(label)
}

pub struct Column {
    pub title: SharedString,
    pub right: bool,
    /// Its figures are all of one width, `tabular-nums`.
    pub even: bool,
}

pub fn column(title: impl Into<SharedString>) -> Column {
    Column { title: title.into(), right: true, even: true }
}

impl Column {
    pub fn left(mut self) -> Column {
        self.right = false;
        self.uneven()
    }

    pub fn uneven(mut self) -> Column {
        self.even = false;
        self
    }
}

pub struct Cell {
    pub text: SharedString,
    pub strong: bool,
    pub mono: bool,
    /// A provider whose mark stands before the text.
    pub mark: Option<String>,
}

impl Cell {
    pub fn strong(text: impl Into<SharedString>) -> Cell {
        Cell { text: text.into(), strong: true, mono: false, mark: None }
    }

    pub fn quiet(text: impl Into<SharedString>) -> Cell {
        Cell { strong: false, ..Cell::strong(text) }
    }
}

const EDGE: f32 = 8.;
const BETWEEN: f32 = 16.;
const MARK: f32 = 24.;
/// How high the head of a table is, with the line under it.
pub const HEAD: f32 = 33.;

/// The widths of an HTML table's columns in `room`: each has what its widest text takes, and shares in the rest by that.
fn widths(natural: &[f32], room: f32) -> Vec<f32> {
    let whole: f32 = natural.iter().sum();
    let grow = if whole > 0. { (room / whole).max(1.) } else { 1. };
    natural.iter().map(|width| width * grow).collect()
}

/// `<table class="w-full">` in an area that scrolls sideways when the texts need more than `room`, and down when it
/// is higher than `highest`; its head stays.
#[derive(IntoElement)]
pub struct Table {
    pub id: &'static str,
    pub name: SharedString,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    pub room: Pixels,
    pub highest: Option<f32>,
}

impl RenderOnce for Table {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let last = self.columns.len() - 1;
        let around = |at: usize| {
            if at == 0 {
                EDGE
            } else if at == last {
                BETWEEN + EDGE
            } else {
                BETWEEN
            }
        };
        let code = look(cx).mono.clone();
        let font = |mono: bool, even: bool, window: &Window| {
            let font = if mono { code.clone() } else { window.text_style().font() };
            if even { gpui_kit::Font { features: tabular(), ..font } } else { font }
        };
        let color = look(cx).foreground;
        // The browser lays out in 64ths of a pixel.
        let measure = |text: &SharedString, size: f32, font: gpui_kit::Font, window: &Window| {
            (f32::from(label::width(text.clone(), 0., &label::styled(window, font, 400, size, color), window)) * 64.).ceil() / 64.
        };
        let natural: Vec<f32> = self
            .columns
            .iter()
            .enumerate()
            .map(|(at, column)| {
                let head = measure(&column.title, 12., font(false, false, window), window);
                let widest = self.rows.iter().map(|row| measure(&row[at].text, 14., font(row[at].mono, column.even, window), window) + if row[at].mark.is_some() { MARK } else { 0. });
                widest.fold(head, f32::max) + around(at)
            })
            .collect();
        let widths = widths(&natural, self.room.into());
        let whole: f32 = widths.iter().sum();
        let look = look(cx);
        let cell = |at: usize, right: bool| {
            let cell = div().id(at).role(Role::Cell).flex().flex_none().items_center().gap(px(8.)).w(px(widths[at])).py(px(8.)).pl(px(if at == 0 { EDGE } else { BETWEEN }));
            cell.when(at == last, |cell| cell.pr(px(EDGE))).when(right, |cell| cell.justify_end()).whitespace_nowrap()
        };
        let head = text(div(), 400, 12., 16.)
            .id("head")
            .role(Role::Row)
            .flex()
            .w(px(whole))
            .border_b_1()
            .border_color(look.border)
            .text_color(look.text_secondary)
            .children(self.columns.iter().enumerate().map(|(at, column)| cell(at, column.right).role(Role::ColumnHeader).child(column.title.clone())));
        let rows = self.rows.into_iter().enumerate().map(|(row, cells)| {
            let name = cells.iter().map(|cell| cell.text.as_ref()).collect::<Vec<_>>().join(", ");
            let hover = look.surface_muted;
            text(div(), 400, 14., 20.)
                .id(("row", row))
                .role(Role::Row)
                .aria_label(name)
                .flex()
                .w(px(whole))
                .border_b_1()
                .border_color(fade(look.border, 0.5))
                .hover(move |style| style.bg(hover))
                .children(cells.into_iter().enumerate().map(|(at, of)| {
                    let mark = of.mark.map(|provider| mark(&provider, 16., cx));
                    cell(at, self.columns[at].right)
                        .when(self.columns[at].even, |cell| cell.font_features(tabular()))
                        .text_color(if of.strong { look.foreground } else { look.text_secondary })
                        .when(of.mono, |cell| cell.font_family(look.mono.family.clone()))
                        .children(mark)
                        .child(of.text)
                }))
        });
        let body = div().flex().flex_col().children(rows);
        let table = div().id("table").role(Role::Table).aria_label(self.name.clone()).flex().flex_col();
        match self.highest {
            // The head stays while the rows go down under it.
            Some(highest) => {
                let head = head.bg(look.background);
                table.child(ScrollArea::plain(self.id, Both).name(self.name).focusable().max_h(px(highest)).wide().head(head).child(body.w(px(whole)).pt(px(HEAD)))).into_any_element()
            }
            None => ScrollArea::plain(self.id, Horizontal).name(self.name).focusable().child(table.child(head).child(body)).into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_share_what_is_left_by_their_texts() {
        assert_eq!(widths(&[100., 50., 50.], 400.), [200., 100., 100.]);
        assert_eq!(widths(&[100., 50.], 90.), [100., 50.]);
    }

    #[test]
    fn a_provider_has_the_mark_of_its_brand_or_none() {
        assert_eq!([brand_of("anthropic"), brand_of("openai-codex"), brand_of("claude-code"), brand_of("agent")], [Some("claude"), Some("openai"), Some("claude"), Some("agent")]);
        assert_eq!(brand_of("somebody"), None);
    }
}
