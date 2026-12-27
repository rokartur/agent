//! The large text and table previews (`file-preview-text.tsx`): a text too large for the editor line by line, and a CSV
//! or TSV file as a table whose first row is its head.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ade_host::file_preview::PreviewStat;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontWeight, ScrollHandle, SharedString, Subscription, Task, TextRun, Window, div, point, px};

use super::binary::{count, preview_size};
use super::csv::{PAGE, Table};
use super::documents::column_name;
use super::lines::{Found as Match, Lines, Source as Rows};
use super::rows::{self, Unseen, View, rows, words};
use super::view::{Find, Found, Load, Preview, Source, frame, marks, read, strip};
use crate::i18n::tr_with;
use crate::look::{fade, look, mono_family, text};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::tabular;

const ROW: f32 = 29.;
/// Of a longer line only what is in view is shaped.
const LONG: usize = 2000;

/// The rows between which a column's width is looked for.
const SAMPLE: usize = 19;
const NARROW: f32 = 128.;
const WIDE: f32 = 320.;

fn gutter(count: usize) -> f32 {
    (16. + 8. * count.to_string().len() as f32).max(56.)
}

fn counted(n: usize, kind: &str) -> String {
    format!("{} {kind}{}", count(n as u64), if n == 1 { "" } else { "s" })
}

/// The columns of a table that is `room` wide at least, as an HTML table lays them out: each between its longest word
/// and its longest text, and what is left over in the proportion of the texts.
fn layout(columns: &[(f32, f32)], room: f32) -> Vec<f32> {
    let room = room.max(NARROW * columns.len() as f32);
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

/// The columns of a table: where each begins, and the end of the last.
#[derive(Default)]
struct Columns {
    room: f32,
    starts: Vec<f32>,
}

pub struct TextView {
    file: Source,
    /// The table's delimiter, None for lines.
    delimiter: Option<u8>,
    rows: Load<Arc<Rows>>,
    find: Entity<Find>,
    matches: Rc<Vec<Match>>,
    stop: Arc<AtomicBool>,
    scroll: ScrollHandle,
    /// The line a link asked for, from 1, and the row to scroll to once the view has its height.
    line: Option<usize>,
    pending: Option<(usize, usize)>,
    /// The widest line seen so far.
    widest: f32,
    columns: Columns,
    /// Rows of a table by their page, the latest few.
    pages: HashMap<usize, Rc<Vec<Vec<String>>>>,
    _loading: Task<()>,
    _finding: Task<()>,
    _found: Subscription,
}

impl TextView {
    /// `supplied` is the text of a file of another computer, which must never be read from this one.
    pub fn new(file: Source, delimiter: Option<u8>, line: Option<u32>, supplied: Option<String>, window: &mut Window, cx: &mut Context<TextView>) -> TextView {
        let find = cx.new(|cx| Find::new(if delimiter.is_some() { "Find in table" } else { "Find in file" }, &file.focus, window, cx));
        let found = cx.subscribe(&find, |this, _, event: &Found, cx| match event {
            Found::Query => this.search(cx),
            Found::Step => this.show_match(cx),
        });
        let mut view = TextView {
            file,
            delimiter,
            rows: Load::new(cx),
            find,
            matches: Rc::default(),
            stop: Arc::default(),
            scroll: ScrollHandle::new(),
            line: line.map(|line| line.max(1) as usize),
            pending: None,
            widest: 0.,
            columns: Columns::default(),
            pages: HashMap::new(),
            _loading: Task::ready(()),
            _finding: Task::ready(()),
            _found: found,
        };
        view.start(supplied, cx);
        view
    }

    /// Shows another line of the same file.
    pub fn go_to(&mut self, line: Option<u32>, cx: &mut Context<TextView>) {
        self.line = line.map(|line| line.max(1) as usize);
        self.aim();
        cx.notify();
    }

    fn aim(&mut self) {
        if let (Some(line), Load::Ready(rows)) = (self.line, &self.rows) {
            self.pending = Some((line.min(rows.count()).max(1) - 1, 0));
        }
    }

    fn start(&mut self, supplied: Option<String>, cx: &mut Context<TextView>) {
        let (session, path, size, delimiter) = (self.file.session.clone(), self.file.stat.path.clone(), self.file.stat.size, self.delimiter);
        self._loading = cx.spawn(async move |this, cx| {
            let bytes = match supplied {
                Some(text) => Ok(text.into_bytes()),
                None => {
                    let shown = this.clone();
                    let progress = move |loaded: u64, cx: &mut gpui_kit::AsyncApp| {
                        let _ = shown.update(cx, |view, cx| {
                            if matches!(view.rows, Load::Wait(_)) {
                                let part = (loaded as f64 / size.max(1) as f64 * 100.).round() as u64;
                                view.rows = Load::Wait(tr_with("Loading {percent}%…", &[("percent", &part)], cx));
                                cx.notify();
                            }
                        });
                    };
                    read(&session, &path, size, progress, cx).await
                }
            };
            let rows = match bytes {
                Err(error) => Load::Failed(error.into()),
                Ok(bytes) => {
                    let made = cx.background_spawn(async move {
                        match delimiter {
                            None => Rows::Lines(Lines::new(bytes)),
                            Some(delimiter) => {
                                let text = String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
                                Rows::Table(Table::new(text, delimiter))
                            }
                        }
                    });
                    Load::Ready(Arc::new(made.await))
                }
            };
            let _ = this.update(cx, |view, cx| {
                let first = !matches!(view.rows, Load::Ready(_));
                (view.rows, view.columns, view.widest) = (rows, Columns::default(), 0.);
                view.pages.clear();
                if first {
                    view.aim();
                }
                view.search(cx);
                cx.notify();
            });
        });
    }

    fn search(&mut self, cx: &mut Context<TextView>) {
        self.stop.store(true, Ordering::Relaxed);
        let query = self.find.read(cx).query.clone();
        let Load::Ready(rows) = &self.rows else { return };
        if query.trim().is_empty() {
            self.matches = Rc::default();
            self._finding = Task::ready(());
            return cx.notify();
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let rows = rows.clone();
        let finding = cx.background_spawn(async move { rows.find(&query, || stop.load(Ordering::Relaxed)) });
        self._finding = cx.spawn(async move |this, cx| {
            let found = finding.await;
            let _ = this.update(cx, |view, cx| {
                view.matches = Rc::new(found);
                let count = view.matches.len();
                view.find.update(cx, |find, cx| find.found(count, cx));
                view.show_match(cx);
            });
        });
    }

    fn show_match(&mut self, cx: &mut Context<TextView>) {
        let active = self.find.read(cx).active.and_then(|at| self.matches.get(at));
        self.pending = active.map(|found| (found.row, found.column)).or(self.pending);
        cx.notify();
    }

    /// Scrolls to the row that waits for it. Before its first layout the view has no height to center in.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<TextView>) {
        let (Some((row, column)), Load::Ready(source)) = (self.pending, &self.rows) else { return };
        if self.scroll.bounds().size.height <= px(0.) {
            return cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.pending = None;
        if self.delimiter.is_none() {
            return rows::reveal(&self.scroll, source.count(), ROW, 0., row);
        }
        if row > 0 {
            rows::reveal(&self.scroll, source.count() - 1, ROW, ROW, row - 1);
        }
        if let (Some(from), Some(to)) = (self.columns.starts.get(column), self.columns.starts.get(column + 1)) {
            let room = f32::from(self.scroll.bounds().size.width) - gutter(source.count());
            let offset = self.scroll.offset();
            let x = ((from + to) / 2. - room / 2.).clamp(0., (self.columns.starts.last().unwrap_or(&0.) - room).max(0.));
            self.scroll.set_offset(point(px(-x), offset.y));
        }
    }

    fn status(&self, rows: &Rows, cx: &App) -> AnyElement {
        let size = preview_size(self.file.stat.size);
        let line = match rows {
            Rows::Lines(_) => format!("{} · {size}", counted(rows.count(), "line")),
            Rows::Table(table) => format!("{} · {} · {size}", counted(table.count.saturating_sub(1), "row"), counted(if table.count == 0 { 0 } else { table.columns }, "column")),
        };
        let look = look(cx);
        text(div().id("status"), 400, 12., 16.)
            .role(gpui_kit::Role::Status)
            .aria_label(SharedString::from(line.clone()))
            .flex()
            .flex_none()
            .min_h(px(40.))
            .items_center()
            .border_b_1()
            .border_color(look.border_subtle)
            .px(px(12.))
            .py(px(8.))
            .text_color(look.text_secondary)
            .font_features(tabular())
            .child(line)
            .into_any_element()
    }

    fn lines(&mut self, source: Arc<Rows>, window: &mut Window, cx: &mut Context<TextView>) -> AnyElement {
        let total = source.count();
        let gutter = gutter(total);
        let font = gpui_kit::font(mono_family(cx));
        let advance = f32::from(shaped("0", font, window));
        let (own, matches, active) = (source.clone(), self.matches.clone(), self.find.read(cx).active);
        let lit = self.line.map(|line| line.min(total).max(1) - 1);
        let look = look(cx);
        let (secondary, border, back, chosen, marks) = (look.text_secondary, look.border, look.background, fade(look.window_primary, 0.1), marks(cx));
        let this = cx.weak_entity();
        let widest = self.widest;
        let build = move |view: &View, window: &mut Window, _: &mut App| {
            let (left, width) = (view.left, view.width);
            let mut most = 0f32;
            let elements = view.rows.clone().map(|row| {
                let line = own.line_of(row);
                let mut marked = matches_in(&matches, row, None, active, marks);
                most = most.max(gutter + 24. + line.chars().count() as f32 * advance);
                // Of a line of a minified file, what is in view.
                let (mut shown, mut before) = (line, 0.);
                if shown.len() > LONG && shown.is_ascii() {
                    let from = (((left - 12.) / advance).floor().max(0.) as usize).min(shown.len());
                    let to = (from + (width / advance).ceil() as usize + 1).min(shown.len());
                    marked.retain_mut(|(range, _)| {
                        *range = range.start.clamp(from, to) - from..range.end.clamp(from, to) - from;
                        !range.is_empty()
                    });
                    (shown, before) = (shown[from..to].to_string(), from as f32 * advance);
                }
                let number = div()
                    .absolute()
                    .top_0()
                    .left(px(left))
                    .w(px(gutter))
                    .h(px(ROW))
                    .border_r_1()
                    .border_color(border)
                    .bg(back)
                    .px(px(8.))
                    .py(px(6.))
                    .text_right()
                    .text_color(secondary)
                    .font_features(tabular())
                    .child((row + 1).to_string());
                div()
                    .relative()
                    .size_full()
                    .whitespace_nowrap()
                    .when(lit == Some(row), |line| line.bg(chosen))
                    .child(div().absolute().top(px(4.)).left(px(gutter + 12. + before)).child(words(shown, "").marked(marked)))
                    .child(number)
                    .into_any_element()
            });
            let elements: Vec<_> = elements.collect();
            if most > widest {
                let this = this.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = this.update(cx, |view, cx| {
                        view.widest = view.widest.max(most);
                        cx.notify();
                    });
                });
            }
            elements
        };
        let copied = source.clone();
        let unseen = Unseen { text: Rc::new(move |row| copied.line_of(row)), columns: Some((gutter + 12., advance)) };
        let list = rows("rows", total, ROW, build).wide(self.widest).copied(unseen);
        let name = format!("{}, {} lines", self.file.path(), count(total as u64));
        text(ScrollArea::plain("lines", ScrollbarAxis::Both).name(name).focusable().track_focus(&self.file.focus).track_scroll(&self.scroll), 400, 12., 16.)
            .flex_1()
            .font_family(mono_family(cx))
            .child(selectable("words", list))
            .into_any_element()
    }

    fn row(&mut self, table: &Table, row: usize) -> Vec<String> {
        let index = row / PAGE;
        if !self.pages.contains_key(&index) {
            // The head and a short way back stay.
            if self.pages.len() > 12
                && let Some(old) = self.pages.keys().copied().filter(|page| *page != 0).max_by_key(|page| page.abs_diff(index))
            {
                self.pages.remove(&old);
            }
            self.pages.insert(index, Rc::new(table.page(index)));
        }
        self.pages[&index].get(row % PAGE).cloned().unwrap_or_default()
    }

    /// Lays the columns out for the room beside the row numbers.
    fn measure(&mut self, table: &Table, room: f32, window: &mut Window) {
        if self.columns.room == room && !self.columns.starts.is_empty() {
            return;
        }
        let columns = if table.count == 0 { 0 } else { table.columns };
        let widths = if columns > 30 {
            vec![(room / 6.).clamp(NARROW, WIDE); columns]
        } else {
            let font = gpui_kit::font(window.text_style().font_family.clone());
            let bold = gpui_kit::Font { weight: FontWeight::MEDIUM, ..font.clone() };
            let short = |text: &str| text.chars().take(128).collect::<String>();
            let mut sizes: Vec<(f32, f32)> = (0..columns)
                .map(|column| {
                    let head = self.row(table, 0).get(column).filter(|name| !name.is_empty()).map_or_else(|| column_name(column), |name| short(name));
                    let width = (f32::from(shaped(&head, bold.clone(), window)) + 24.).clamp(NARROW, WIDE);
                    (width, width)
                })
                .collect();
            for row in 1..table.count.min(SAMPLE + 1) {
                for (size, value) in sizes.iter_mut().zip(self.row(table, row)) {
                    let value = short(&value);
                    let widest = value.split('\n').map(|line| f32::from(shaped(line, font.clone(), window))).fold(0f32, f32::max);
                    size.1 = size.1.max((widest + 24.).min(WIDE));
                }
            }
            layout(&sizes, room)
        };
        let mut starts = vec![0.];
        starts.extend(widths.iter().scan(0., |end, width| {
            *end += width;
            Some(*end)
        }));
        self.columns = Columns { room, starts };
    }

    fn table(&mut self, source: Arc<Rows>, window: &mut Window, cx: &mut Context<TextView>) -> AnyElement {
        let Rows::Table(table) = &*source else { return div().into_any_element() };
        let gutter = gutter(table.count);
        let width = f32::from(self.scroll.bounds().size.width);
        if width > 0. {
            self.measure(table, width - gutter, window);
        } else {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let body = table.count.saturating_sub(1);
        let starts = Rc::new(self.columns.starts.clone());
        let total = gutter + starts.last().copied().unwrap_or(0.);
        let (matches, active) = (self.matches.clone(), self.find.read(cx).active);
        let look = look(cx);
        let (line, strong, secondary, back, head, stripe) = (look.border_subtle, look.border, look.text_secondary, look.background, look.surface_muted, fade(look.surface_muted, 0.3));
        let (found, current) = (fade(look.warning, 0.15), fade(look.warning, 0.4));
        // The cells of a row that are in view.
        let cells = {
            let starts = starts.clone();
            Rc::new(move |view: &View, row: usize, values: &[String], name: bool| -> Vec<AnyElement> {
                let (from, to) = (view.left, view.left + view.width);
                let columns = starts.len().saturating_sub(1);
                let first = starts.partition_point(|start| gutter + start <= from).saturating_sub(1);
                (first..columns)
                    .take_while(|column| gutter + starts[*column] < to)
                    .map(|column| {
                        let value = values.get(column).cloned().unwrap_or_default();
                        let value = if name && value.is_empty() { column_name(column) } else { value };
                        let at = matches.partition_point(|own| (own.row, own.column) < (row, column));
                        let lit = matches.get(at).filter(|own| (own.row, own.column) == (row, column)).map(|_| {
                            let active = active.and_then(|active| matches.get(active)).is_some_and(|own| (own.row, own.column) == (row, column));
                            if active { current } else { found }
                        });
                        let tip = SharedString::from(value.clone());
                        let cell = div()
                            .id(("cell", column))
                            .absolute()
                            .top_0()
                            .left(px(gutter + starts[column]))
                            .w(px(starts[column + 1] - starts[column]))
                            .h(px(ROW))
                            .border_r_1()
                            .border_b_1()
                            .border_color(line)
                            .px(px(12.))
                            .py(px(6.))
                            .truncate()
                            .font_features(tabular())
                            .when_some(lit, |cell, color| cell.bg(color))
                            .child(words(value.replace('\n', " "), if column == first { "" } else { "\t" }));
                        if tip.is_empty() { cell.into_any_element() } else { crate::ui::kit::tooltip::tip(cell, tip).into_any_element() }
                    })
                    .collect()
            })
        };
        let names = self.row(table, 0);
        let header = {
            let cells = cells.clone();
            move |view: &View, _: &mut Window, _: &mut App| {
                div()
                    .id("head")
                    .relative()
                    .size_full()
                    .bg(head)
                    .font_weight(FontWeight::MEDIUM)
                    .children(cells(view, 0, &names, true))
                    .child(div().absolute().top_0().left(px(view.left)).w(px(gutter)).h(px(ROW)).border_r_1().border_b_1().border_color(strong).bg(back))
                    .into_any_element()
            }
        };
        let this = cx.weak_entity();
        let own = source.clone();
        let build = move |view: &View, _: &mut Window, cx: &mut App| {
            let Rows::Table(table) = &*own else { return Vec::new() };
            view.rows
                .clone()
                .map(|index| {
                    let values = this.update(cx, |this, _| this.row(table, index + 1)).unwrap_or_default();
                    let number = div()
                        .absolute()
                        .top_0()
                        .left(px(view.left))
                        .w(px(gutter))
                        .h(px(ROW))
                        .border_r_1()
                        .border_b_1()
                        .border_color(line)
                        .bg(back)
                        .px(px(8.))
                        .py(px(6.))
                        .text_right()
                        .text_color(secondary)
                        .font_features(tabular())
                        .child((index + 1).to_string());
                    div().id(("row", index)).relative().size_full().when(index % 2 == 1, |row| row.bg(stripe)).children(cells(view, index + 1, &values, false)).child(number).into_any_element()
                })
                .collect()
        };
        let copied = source.clone();
        let unseen = Unseen {
            text: Rc::new(move |row| {
                let Rows::Table(table) = &*copied else { return String::new() };
                table.page((row + 1) / PAGE).get((row + 1) % PAGE).map(|cells| cells.join("\t")).unwrap_or_default()
            }),
            columns: None,
        };
        let list = rows("rows", body, ROW, build).wide(total).header(header).copied(unseen);
        text(ScrollArea::plain("table", ScrollbarAxis::Both).name(self.file.path().to_string()).focusable().track_focus(&self.file.focus).track_scroll(&self.scroll), 400, 12., 16.)
            .flex_1()
            .child(selectable("words", list))
            .into_any_element()
    }
}

/// How wide a text of 12 px is.
fn shaped(text: &str, font: gpui_kit::Font, window: &Window) -> gpui_kit::Pixels {
    let run = TextRun { len: text.len(), font, color: Default::default(), background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_string().into(), px(12.), &[run], None).width
}

/// The matches in a row, or in one cell of it, with their colors.
fn matches_in(matches: &[Match], row: usize, column: Option<usize>, active: Option<usize>, (found, current): (gpui_kit::Hsla, gpui_kit::Hsla)) -> Vec<(std::ops::Range<usize>, gpui_kit::Hsla)> {
    let first = matches.partition_point(|own| own.row < row);
    matches[first..]
        .iter()
        .enumerate()
        .take_while(|(_, own)| own.row == row)
        .filter(|(_, own)| column.is_none_or(|column| own.column == column))
        .map(|(at, own)| (own.range.clone(), if active == Some(first + at) { current } else { found }))
        .collect()
}

impl Preview for TextView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<TextView>) {
        self.file.stat = stat;
        self.start(None, cx);
    }
}

impl Render for TextView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TextView>) -> impl IntoElement {
        let rows = match self.rows.show(cx) {
            Ok(rows) => rows.clone(),
            Err(note) => return note,
        };
        let status = self.status(&rows, cx);
        let content = if self.delimiter.is_some() { self.table(rows.clone(), window, cx) } else { self.lines(rows.clone(), window, cx) };
        self.settle(window, cx);
        let cut = rows.truncated().then(|| {
            strip(
                match &*rows {
                    Rows::Lines(_) => format!("Showing the first {} lines. Open the file in an editor for the rest.", count(rows.count() as u64)),
                    Rows::Table(_) => "The table is larger than the preview shows. Switch to the source to see all of it.".into(),
                },
                true,
                cx,
            )
        });
        // The web has them in this order: what the file holds, what is left out, the field, the rows.
        let bar = Find::strip(&self.find, cx);
        let keys = self.find.clone();
        frame(if self.delimiter.is_some() { "table-preview" } else { "text-preview" }, &keys, false, cx).child(status).children(cut).children(bar).child(content).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_share_the_room_as_an_html_table_does() {
        assert_eq!(layout(&[(128., 128.), (128., 256.)], 768.), [256., 512.]);
        assert_eq!(layout(&[(128., 320.), (128., 128.)], 300.), [172., 128.]);
        assert_eq!(layout(&[(320., 320.), (200., 320.)], 300.), [320., 200.]);
    }

    #[test]
    fn a_row_finds_its_matches_among_all() {
        let at = |row, start| Match { row, column: 0, range: start..start + 1 };
        let matches = [at(0, 1), at(3, 0), at(3, 5), at(9, 2)];
        let colors = (gpui_kit::black(), gpui_kit::white());
        assert_eq!(matches_in(&matches, 3, None, Some(2), colors), [(0..1, colors.0), (5..6, colors.1)]);
        assert!(matches_in(&matches, 4, None, None, colors).is_empty());
        assert_eq!((gutter(9), gutter(1_000_000)), (56., 72.));
    }
}
