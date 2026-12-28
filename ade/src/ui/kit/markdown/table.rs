//! A table, its columns as wide as Blink makes them: the widest text each needs, the rest of the width shared by that,
//! and when all do not fit, no less than the longest word of each and a scroll for what is over.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, AvailableSpace, Bounds, ClipboardItem, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Style, Window, div, fill, point, px, size};

use super::flow::{Content, Side, Type, lay, tabular};
use super::parse::Align;
use super::{Draw, Part, Table};
use crate::look::page::length;
use crate::look::{duration, fade, look, page, radius};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::menu::{self, Menu};
use crate::ui::kit::sideways::Sideways;

/// In the page's own px.
const PAD: (f32, f32) = (14., 9.);
/// Room for the copy button over the last head.
const LAST: f32 = 40.;

pub fn table(draw: &mut Draw, table: &Rc<Table>, face: &Type, window: &mut Window, cx: &mut App) -> AnyElement {
    let (secondary, border) = (look(cx).text_secondary, look(cx).border);
    let face = Type { font: tabular(&face.font), size: px(14.), line: px(22.4), ..face.clone() };
    let id = draw.id();
    let mut rows = Vec::with_capacity(table.rows.len());
    for (line, row) in table.rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(row.len());
        for (column, parts) in row.iter().enumerate() {
            let own = match (line, column) {
                (0, _) => Type { weight: 500., color: secondary, ..face.clone() },
                (_, 0) => Type { color: secondary, ..face.clone() },
                _ => face.clone(),
            };
            let side = match table.align.get(column).copied().flatten() {
                Some(Align::Center) => Side::Center,
                Some(Align::Right) => Side::End,
                _ => Side::Start,
            };
            let last = line == 0 && column + 1 == row.len();
            let before = if column == 0 { if line == 0 { "\n\n" } else { "\n" } } else { "\t" };
            let drawn = draw.prose(parts, &own, before, side, window, cx).w_full().px(page::px(PAD.0)).py(page::px(PAD.1)).when(last, |cell| cell.pr(page::px(LAST))).into_any_element();
            let texts = parts.iter().map(|part| if let Part::Text(content) = part { Some(content.clone()) } else { None }).collect();
            cells.push(Cell { drawn, texts, face: own, pad: page::px(if last { PAD.0 + LAST } else { PAD.0 * 2. }), free: px(0.) });
        }
        rows.push(cells);
    }
    let group = "markdown-table";
    div()
        .id(id)
        .group(group)
        .relative()
        .min_w_0()
        .child(
            // Only what hides its overflow clips it to round corners.
            div().overflow_hidden().rounded(radius::PANEL).border_1().border_color(border).child(Sideways::reached(
                div()
                    .id("scroll")
                    .overflow_x_scroll()
                    .role(gpui_kit::Role::Region)
                    .aria_label("Table")
                    .flex()
                    .child(div().id("table").role(gpui_kit::Role::Table).flex_grow(1.).flex_shrink(0.).child(Grid { cells: Rc::new(RefCell::new(rows)) })),
            )),
        )
        .child(copy(table.clone(), group, window, cx))
        .into_any_element()
}

/// The button over the table's corner, with its menu.
fn copy(table: Rc<Table>, group: &'static str, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let copied = window.use_keyed_state("copied", cx, |_, _| None::<gpui_kit::Task<()>>);
    let done = copied.read(cx).is_some();
    let glyph = icon(if done { "check" } else { "copy" }, length(16.)).when(done, |icon| icon.text_color(look(cx).success));
    let write = move |text: fn(&[Vec<String>]) -> String| {
        let (table, copied) = (table.clone(), copied.clone());
        move |_: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(text(&read(&table))));
            copied.update(cx, |copied, cx| {
                *copied = Some(cx.spawn(async move |copied, cx| {
                    cx.background_executor().timer(Duration::from_millis(1600)).await;
                    let _ = copied.update(cx, |copied, cx| {
                        *copied = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            });
        }
    };
    let focus = window.use_keyed_state("copy-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let focused = focus.contains_focused(window, cx);
    let menu = Menu::new("copy-menu")
        .align(menu::Align::End)
        .trigger(move |trigger| {
            let button =
                Button::new("copy").variant(Variant::Ghost).size_of(Size::Sm).size(px(28.)).p_0().name(if done { "Table copied" } else { "Copy table" }).track_focus(&trigger.focus).child(glyph);
            let shown = if focused || trigger.open { 1. } else { 0. };
            div().id("copy-place").opacity(shown).group_hover(group, |place| place.opacity(1.)).transition_colors(duration::STANDARD).child(button)
        })
        .content(move |items, _, _| items.item(menu::Item::new("Copy as Markdown").on_select(write(to_markdown))).item(menu::Item::new("Copy as CSV").on_select(write(to_csv))));
    div().track_focus(&focus).absolute().top(px(6.)).right(px(6.)).child(menu)
}

fn read(table: &Table) -> Vec<Vec<String>> {
    let text = |part: &Part| match part {
        Part::Text(content) => content.read(),
        Part::Formula(formula) => formula.tex.to_string(),
        Part::Image { .. } => String::new(),
    };
    table.rows.iter().map(|row| row.iter().map(|parts| parts.iter().map(text).collect::<String>().trim().to_owned()).collect()).collect()
}

fn to_markdown(rows: &[Vec<String>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let mut lines: Vec<String> = rows.iter().map(|row| line(row.iter().map(|cell| cell.replace('|', "\\|")).collect())).collect();
    if let Some(head) = rows.first() {
        lines.insert(1, line(vec!["---".into(); head.len()]));
    }
    lines.join("\n")
}

fn to_csv(rows: &[Vec<String>]) -> String {
    let field = |value: &String| if value.contains(['"', ',', '\n']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.clone() };
    rows.iter().map(|row| row.iter().map(field).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n")
}

/// The cells, which the layout measures and the element then draws.
type Cells = Rc<RefCell<Vec<Vec<Cell>>>>;

struct Cell {
    drawn: AnyElement,
    /// None if something else than text is in it, whose height does not follow the width.
    texts: Option<Vec<Rc<Content>>>,
    face: Type,
    /// The empty room at both sides.
    pad: Pixels,
    /// Its height in a column as wide as it likes.
    free: Pixels,
}

impl Cell {
    /// The width it takes with all the room it likes, or with none.
    fn width(&mut self, room: AvailableSpace, window: &mut Window, cx: &mut App) -> Pixels {
        match &self.texts {
            Some(texts) => texts.iter().map(|content| lay(content, &self.face, room, window).size.width).fold(px(0.), Pixels::max) + self.pad,
            None => {
                let whole = self.drawn.layout_as_root(size(room, AvailableSpace::MaxContent), window, cx);
                self.free = whole.height;
                whole.width
            }
        }
    }

    fn height(&self, width: Pixels, window: &mut Window) -> Pixels {
        let Some(texts) = &self.texts else { return self.free };
        texts.iter().map(|content| lay(content, &self.face, AvailableSpace::Definite(width - self.pad), window).size.height).fold(page::px(PAD.1 * 2.), |sum, height| sum + height)
    }
}

struct Grid {
    cells: Cells,
}

/// The columns' widths in `room`, from the least and the most each can use.
fn share(columns: &[(Pixels, Pixels)], room: Pixels) -> Vec<Pixels> {
    let sum = |pick: fn(&(Pixels, Pixels)) -> Pixels| columns.iter().map(pick).fold(px(0.), |sum, width| sum + width);
    let (least, most) = (sum(|column| column.0), sum(|column| column.1));
    if room <= least {
        return columns.iter().map(|column| column.0).collect();
    }
    if room >= most {
        return columns.iter().map(|column| if most > px(0.) { column.1 * (room / most) } else { room / columns.len() as f32 }).collect();
    }
    columns.iter().map(|column| column.0 + (column.1 - column.0) * ((room - least) / (most - least))).collect()
}

impl Element for Grid {
    /// The least and the most each column can use.
    type RequestLayoutState = Vec<(Pixels, Pixels)>;
    /// Each row's top and height.
    type PrepaintState = Vec<(Pixels, Pixels)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        let mut columns: Vec<(Pixels, Pixels)> = Vec::new();
        for (line, row) in self.cells.borrow_mut().iter_mut().enumerate() {
            for (index, cell) in row.iter_mut().enumerate() {
                // A head's text does not wrap.
                let least = if line == 0 { px(0.) } else { cell.width(AvailableSpace::MinContent, window, cx) };
                let most = cell.width(AvailableSpace::MaxContent, window, cx);
                let least = if line == 0 { most } else { least };
                match columns.get_mut(index) {
                    Some(column) => *column = (column.0.max(least), column.1.max(most)),
                    None => columns.push((least, most)),
                }
            }
        }
        let least = columns.iter().fold(px(0.), |sum, column| sum + column.0);
        let mut style = Style::default();
        style.size.width = gpui_kit::relative(1.).into();
        style.min_size.width = least.into();
        style.flex_shrink = 0.;
        let (cells, widths) = (self.cells.clone(), columns.clone());
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let room = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width.max(least),
                _ => least,
            });
            let heights = heights(&cells.borrow(), &share(&widths, room), window);
            size(room, heights.iter().fold(px(0.), |sum, height| sum + *height) + px(heights.len().saturating_sub(1) as f32))
        });
        (id, columns)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        columns: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let bounds = window.exact_bounds(bounds);
        let widths = share(columns, bounds.size.width);
        let mut rows = self.cells.borrow_mut();
        let heights = heights(&rows, &widths, window);
        let mut top = bounds.top();
        let mut lines = Vec::with_capacity(heights.len());
        for (row, height) in rows.iter_mut().zip(heights) {
            let mut left = bounds.left();
            for (cell, width) in row.iter_mut().zip(&widths) {
                cell.drawn.prepaint_as_root(point(left, top), size(AvailableSpace::Definite(*width), AvailableSpace::MinContent), window, cx);
                left += *width;
            }
            lines.push((top, height));
            top += height + px(1.);
        }
        lines
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        lines: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (head, border) = (fade(look(cx).surface_muted, 0.7), look(cx).border_subtle);
        let across = |top, height| Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
        if let Some((top, height)) = lines.first() {
            window.paint_quad(fill(across(*top, *height), head));
        }
        for (top, height) in &lines[..lines.len().saturating_sub(1)] {
            window.paint_quad(fill(across(*top + *height, px(1.)), border));
        }
        for cell in self.cells.borrow_mut().iter_mut().flatten() {
            cell.drawn.paint(window, cx);
        }
    }
}

/// The rows' heights with columns of these widths. The layout asks for them while it measures, when no element can be laid out.
fn heights(rows: &[Vec<Cell>], widths: &[Pixels], window: &mut Window) -> Vec<Pixels> {
    rows.iter().map(|row| row.iter().zip(widths).map(|(cell, width)| cell.height(*width, window)).fold(px(0.), Pixels::max)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_copied_as_markdown_and_csv() {
        let rows = [["a|b", "c"], ["say \"x\", y", "2"]].map(|row| row.map(str::to_owned).to_vec());
        assert_eq!(to_markdown(&rows), "| a\\|b | c |\n| --- | --- |\n| say \"x\", y | 2 |");
        assert_eq!(to_csv(&rows), "a|b,c\n\"say \"\"x\"\", y\",2");
    }

    #[test]
    fn columns_share_the_room_by_what_they_need() {
        let columns = [(px(50.), px(100.)), (px(50.), px(300.))];
        assert_eq!(share(&columns, px(80.)), [px(50.), px(50.)]);
        assert_eq!(share(&columns, px(250.)), [px(75.), px(175.)]);
        assert_eq!(share(&columns, px(800.)), [px(200.), px(600.)]);
    }
}
