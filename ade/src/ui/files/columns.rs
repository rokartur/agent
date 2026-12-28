//! The columns of a table as HTML lays them out, and a small table of texts that wrap.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Font, FontWeight, Pixels, Role, SharedString, TextRun, Window, div, px};

use crate::ui::kit::selectable::words;

/// The columns of a table `room` wide, as an HTML table lays them out: each between its longest word and its longest
/// text, and what is left over in the proportion of the texts.
pub fn layout(columns: &[(f32, f32)], room: f32) -> Vec<f32> {
    let (least, most) = columns.iter().fold((0., 0.), |(least, most), (min, max)| (least + min, most + max));
    columns
        .iter()
        .map(|(min, max)| {
            if most <= room {
                max * room / most
            } else if least >= room {
                *min
            } else {
                min + (max - min) * (room - least) / (most - least)
            }
        })
        .collect()
}

/// How wide a text is.
pub fn shaped(text: &str, size: Pixels, font: Font, window: &Window) -> Pixels {
    let run = TextRun { len: text.len(), font, color: Default::default(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_string().into(), size, &[run], None).width
}

/// How a table's cells look.
#[derive(Clone)]
pub struct Cells {
    pub size: f32,
    pub line: f32,
    /// The least and the most a column may take, its padding included.
    pub least: f32,
    pub most: f32,
    /// Beside and over a text.
    pub pad: (f32, f32),
    /// Over a text of the head.
    pub head_pad: f32,
    /// A border around each cell, or only on its right and under it.
    pub boxed: bool,
    pub border: gpui_kit::Hsla,
    /// The ground of the head, and of every second row.
    pub head: Option<gpui_kit::Hsla>,
    pub stripe: Option<gpui_kit::Hsla>,
}

/// The widths of the columns of `rows` in `room`, the first row being the head when there is one.
fn widths(rows: &[Vec<String>], look: &Cells, room: f32, window: &Window) -> Vec<f32> {
    let font = window.text_style().font();
    let edge = look.pad.0 * 2. + if look.boxed { 1. } else { 0. };
    let mut sizes = vec![(look.least, look.least); rows.iter().map(Vec::len).max().unwrap_or_default()];
    for (index, row) in rows.iter().enumerate() {
        let head = index == 0 && look.head.is_some();
        let font = if head { Font { weight: FontWeight::MEDIUM, ..font.clone() } } else { font.clone() };
        for (size, value) in sizes.iter_mut().zip(row) {
            let wide = |text: &str| (f32::from(shaped(&text.chars().take(512).collect::<String>(), px(look.size), font.clone(), window)) + edge + 0.5).min(look.most);
            let whole = value.lines().map(wide).fold(0f32, f32::max);
            size.1 = size.1.max(whole);
            // The head does not wrap.
            size.0 = size.0.max(if head {
                whole
            } else if look.most.is_finite() {
                look.least
            } else {
                value.split_whitespace().map(wide).fold(0f32, f32::max)
            });
            size.1 = size.1.max(size.0);
        }
    }
    layout(&sizes, room)
}

/// A table of texts to select, called `name`. It is measured in the width it gets, which the element around it says.
pub fn table(rows: Rc<Vec<Vec<String>>>, name: Option<SharedString>, look: Cells, room: f32, window: &Window) -> AnyElement {
    let widths = Rc::new(widths(&rows, &look, room, window));
    let total: f32 = widths.iter().sum();
    let body = rows.iter().enumerate().map(|(index, row)| {
        let head = index == 0 && look.head.is_some();
        let stripe = look.stripe.filter(|_| !head && index % 2 == 0);
        let cells = widths.iter().enumerate().map(|(column, width)| {
            let value = SharedString::from(row.get(column).cloned().unwrap_or_default());
            div()
                .id(("cell", column))
                .role(if head { Role::ColumnHeader } else { Role::Cell })
                .aria_label(value.clone())
                .flex_none()
                .w(px(*width))
                .px(px(look.pad.0))
                .py(px(if head { look.head_pad } else { look.pad.1 }))
                .border_color(look.border)
                .map(|cell| {
                    if look.boxed {
                        cell.border_l_1().when(index == 0, |cell| cell.border_t_1()).when(column + 1 == widths.len(), |cell| cell.border_r_1()).border_b_1()
                    } else {
                        cell.border_r_1().border_b_1()
                    }
                })
                .when(head, |cell| cell.font_weight(FontWeight::MEDIUM).whitespace_nowrap())
                .child(words(value, if column == 0 { "\n" } else { "\t" }))
        });
        div().id(("row", index)).role(Role::Row).flex().w(px(total)).when_some(look.head.filter(|_| head), |row, ground| row.bg(ground)).when_some(stripe, |row, ground| row.bg(ground)).children(cells)
    });
    div()
        .id("table")
        .role(Role::Table)
        .when_some(name, |table, name| table.aria_label(name))
        .font_features(crate::ui::kit::tabular())
        .text_size(px(look.size))
        .line_height(px(look.line))
        .children(body)
        .into_any_element()
}

/// Finds out how wide it stands and asks for another frame when that changed: `table` needs the number before it draws.
pub fn measured(room: &gpui_kit::Entity<f32>, cx: &App) -> impl IntoElement + use<> {
    let (room, known) = (room.clone(), *room.read(cx));
    gpui_kit::canvas(
        move |bounds, window, _| {
            let width = f32::from(bounds.size.width);
            if width != known {
                window.on_next_frame(move |_, cx| {
                    room.update(cx, |room, cx| {
                        *room = width;
                        cx.notify();
                    })
                });
            }
        },
        |_, (), _, _| {},
    )
    .h(px(0.))
    .w_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_share_the_room_as_in_a_page() {
        // Room for all: what is left over goes by the length of the texts.
        assert_eq!(layout(&[(50., 100.), (50., 300.)], 800.), [200., 600.]);
        // Too little for the texts: from the longest word on, by what is missing.
        assert_eq!(layout(&[(50., 100.), (50., 300.)], 250.), [75., 175.]);
        assert_eq!(layout(&[(50., 100.), (50., 300.)], 80.), [50., 50.]);
        assert_eq!(layout(&[(128., 320.), (128., 128.)], 300.), [172., 128.]);
    }
}
