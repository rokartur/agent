//! A `ui` fence of a reply, drawn as what it describes (`transcript-ui.tsx`): columns and rows of Markdown, numbers,
//! progress, sparklines, timelines and charts. The whole tree is read before any of it is drawn, so that one bad node
//! leaves the fence as it is, to copy.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Hsla, PathBuilder, Pixels, Role, SharedString, Window, canvas, div, point, px, relative, rgb};
use serde_json::{Map, Value};

use super::prose::plain;
use crate::look::{Look, fade, look, mono_family, text};
use crate::ui::kit::markdown::Markdown;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::tip;

/// The longest source that is read, in the web's units of text.
const LONGEST: usize = 128_000;
const DEEPEST: usize = 32;
/// The size of its text: what measures it while it is built is not inside it yet.
const SIZE: f32 = 14.;
const MOST_VALUES: usize = 4096;

/// Why a fence stays code.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// It is no JSON, or too long to read: nothing is said of it.
    Unread,
    Invalid(String),
}

fn check(holds: bool, message: impl Into<String>) -> Result<(), Refusal> {
    if holds { Ok(()) } else { Err(Refusal::Invalid(message.into())) }
}

#[derive(Debug, PartialEq)]
pub struct Node {
    title: SharedString,
    label: SharedString,
    part: Part,
}

#[derive(Debug, PartialEq)]
enum Part {
    Column(Vec<Node>),
    Row(Vec<Node>),
    Text(SharedString),
    Stat {
        value: SharedString,
        delta: SharedString,
    },
    Progress(f64),
    Spark {
        bars: SharedString,
        last: SharedString,
        all: SharedString,
    },
    /// Each phase with where it starts and how long it is, as shares of the whole, and its two numbers.
    Timeline(Vec<Phase>),
    Chart(Chart),
}

#[derive(Debug, PartialEq)]
struct Phase {
    name: SharedString,
    start: f64,
    share: f64,
    numbers: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Columns,
    Bars,
    Line,
    Heatmap,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Columns => "columns",
            Form::Bars => "bars",
            Form::Line => "line",
            Form::Heatmap => "heatmap",
        }
    }
}

#[derive(Debug, PartialEq)]
struct Chart {
    form: Form,
    header: Vec<SharedString>,
    rows: Vec<(SharedString, Vec<f64>)>,
    low: f64,
    high: f64,
}

/// A number as a script writes it.
fn digits(value: f64) -> String {
    if value == 0. { "0".into() } else { value.to_string() }
}

fn cell(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().map_or_else(|| number.to_string(), digits),
        Value::Array(items) => format!("[{}]", items.iter().map(quoted).collect::<Vec<_>>().join(",")),
        Value::Object(fields) => format!("{{{}}}", fields.iter().map(|(key, value)| format!("{}:{}", Value::from(key.as_str()), quoted(value))).collect::<Vec<_>>().join(",")),
        value => value.to_string(),
    }
}

fn quoted(value: &Value) -> String {
    if value.is_string() { value.to_string() } else { cell(value) }
}

/// The tree a `ui` fence describes.
pub fn read(source: &str) -> Result<Node, Refusal> {
    if source.encode_utf16().count() > LONGEST {
        return Err(Refusal::Unread);
    }
    node(&serde_json::from_str(source).map_err(|_| Refusal::Unread)?, 0)
}

fn node(value: &Value, depth: usize) -> Result<Node, Refusal> {
    check(depth < DEEPEST, "too many nested nodes")?;
    let empty = Map::new();
    let fields = value.as_object().unwrap_or(&empty);
    let named = |key: &str| SharedString::from(fields.get(key).and_then(Value::as_str).unwrap_or_default().to_string());
    let children = |children: &Value, key: &str| -> Result<Vec<Node>, Refusal> {
        let Some(children) = children.as_array() else { return Err(Refusal::Invalid(format!("`{key}` takes an array of nodes"))) };
        children.iter().map(|child| node(child, depth + 1)).collect()
    };
    let part = if value.is_array() {
        Part::Column(children(value, "col")?)
    } else if let Some(column) = fields.get("col") {
        Part::Column(children(column, "col")?)
    } else if let Some(row) = fields.get("row") {
        Part::Row(children(row, "row")?)
    } else if let Some(words) = fields.get("text") {
        check(words.is_string(), "`text` takes a Markdown string")?;
        Part::Text(cell(words).into())
    } else if let Some(stat) = fields.get("stat") {
        check(stat.is_number() || stat.is_string(), "`stat` takes a number or a string")?;
        Part::Stat { value: cell(stat).into(), delta: named("delta") }
    } else if let Some(progress) = fields.get("progress") {
        let Some(progress) = progress.as_f64() else { return Err(Refusal::Invalid("`progress` takes a fraction from 0 to 1".into())) };
        Part::Progress(progress.clamp(0., 1.))
    } else if let Some(spark) = fields.get("spark") {
        let values: Option<Vec<f64>> = spark.as_array().and_then(|values| values.iter().map(Value::as_f64).collect());
        let Some(values) = values else { return Err(Refusal::Invalid("`spark` takes an array of numbers".into())) };
        let Some(last) = values.last() else { return Err(Refusal::Invalid("`spark` takes at least one number".into())) };
        let (low, span) = range(values.iter().copied());
        let bars: String = values.iter().map(|value| ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][(7. * (value - low) / span + 0.5).floor() as usize]).collect();
        Part::Spark { bars: bars.into(), last: digits(*last).into(), all: values.iter().map(|value| digits(*value)).collect::<Vec<_>>().join(", ").into() }
    } else if let Some(timeline) = fields.get("timeline") {
        Part::Timeline(phases(timeline)?)
    } else if let Some(values) = fields.get("chart") {
        Part::Chart(chart(values, fields.get("form").filter(|form| !form.is_null()))?)
    } else {
        return Err(Refusal::Invalid(format!("unknown node {}", cell(value).chars().take(60).collect::<String>())));
    };
    Ok(Node { title: named("title"), label: named("label"), part })
}

/// The least of the values and how far the greatest is from it, 1 where they are all one.
fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)));
    (low, if high > low { high - low } else { 1. })
}

fn phases(timeline: &Value) -> Result<Vec<Phase>, Refusal> {
    let Some(rows) = timeline.as_array().filter(|rows| !rows.is_empty()) else { return Err(Refusal::Invalid("`timeline` takes at least one row".into())) };
    let rows = rows.iter().map(|row| {
        let parts = match row.as_array().map(Vec::as_slice) {
            Some([name, start, end]) => start.as_f64().zip(end.as_f64()).map(|(start, end)| (cell(name), start, end)),
            _ => None,
        };
        let Some((name, start, end)) = parts else { return Err(Refusal::Invalid("a timeline row is [label, start, end]".into())) };
        check(end >= start, format!("a timeline row ends before it starts: {}", cell(row)))?;
        Ok((name, start, end))
    });
    let rows = rows.collect::<Result<Vec<_>, _>>()?;
    let (low, span) = range(rows.iter().flat_map(|(_, start, end)| [*start, *end]));
    let phase =
        |(name, start, end): (String, f64, f64)| Phase {
            name: name.into(), start: (start - low) / span, share: (end - start) / span, numbers: format!("{} – {}", digits(start), digits(end)).into()
        };
    Ok(rows.into_iter().map(phase).collect())
}

fn chart(values: &Value, form: Option<&Value>) -> Result<Chart, Refusal> {
    let Some([header, rows @ ..]) = values.as_array().map(Vec::as_slice).filter(|rows| rows.len() >= 2) else {
        return Err(Refusal::Invalid("`chart` takes a header row and at least one row of values".into()));
    };
    let Some(header) = header.as_array().filter(|header| header.len() >= 2) else { return Err(Refusal::Invalid("a chart's header is an array of names".into())) };
    check(rows.len() * (header.len() - 1) <= MOST_VALUES, "too many chart values")?;
    let form = match form.map_or(Some("columns"), Value::as_str) {
        Some("columns") => Form::Columns,
        Some("bars") => Form::Bars,
        Some("line") => Form::Line,
        Some("heatmap") => Form::Heatmap,
        _ => return Err(Refusal::Invalid(format!("unknown chart form `{}`, use `columns`, `bars`, `line` or `heatmap`", form.map(cell).unwrap_or_default()))),
    };
    let rows = rows.iter().map(|row| {
        let Some(row) = row.as_array() else { return Err(Refusal::Invalid("each chart row is an array".into())) };
        let label = row.first().filter(|label| !label.is_null()).map(cell).unwrap_or_default();
        let values = (1..header.len()).map(|at| match row.get(at).filter(|value| !value.is_null()) {
            None => Ok(0.),
            Some(value) => value.as_f64().ok_or_else(|| Refusal::Invalid(format!("chart values are numbers, not {}", cell(value)))),
        });
        Ok((label.into(), values.collect::<Result<Vec<_>, _>>()?))
    });
    let rows: Vec<(SharedString, Vec<f64>)> = rows.collect::<Result<_, _>>()?;
    let all = || rows.iter().flat_map(|(_, values)| values.iter().copied());
    let (low, high) = (all().fold(0., f64::min), all().fold(0., f64::max));
    Ok(Chart { form, header: header.iter().map(|name| cell(name).into()).collect(), rows, low, high })
}

impl Chart {
    fn span(&self) -> f64 {
        if self.high > self.low { self.high - self.low } else { 1. }
    }

    fn ratio(&self, value: f64) -> f32 {
        ((value - self.low) / self.span()) as f32
    }

    /// The room each row of values has, and the width and height of the drawing without its labels.
    fn room(&self) -> (f32, f32, f32) {
        let step = (12. * (self.header.len() - 1) as f32).max(56.);
        let long = step * self.rows.len() as f32;
        if self.form == Form::Bars { (step, 360., long) } else { (step, long, 144.) }
    }

    /// The box of one value's bar: left, top, width and height.
    fn bar(&self, row: usize, series: usize, value: f64) -> [f32; 4] {
        let (step, width, height) = self.room();
        let thick = step * 0.75 / (self.header.len() - 1) as f32;
        let offset = row as f32 * step + step / 8. + series as f32 * thick;
        let long = (value.abs() / self.span()) as f32;
        match self.form {
            Form::Bars => [width * self.ratio(value.min(0.)), offset, width * long, thick],
            _ => [offset, height * (1. - self.ratio(value.max(0.))), thick, height * long],
        }
    }
}

/// The web's series colors, in its order.
fn tone(look: &Look, series: usize) -> Hsla {
    [look.tone_sky, look.tone_amber, look.tone_green, look.tone_orchid, look.tone_rose, look.tone_teal][series % 6]
}

/// How wide `words` are on one line in the style around them, at `size` and `weight`.
fn width_of(words: &SharedString, size: f32, weight: f32, window: &Window) -> Pixels {
    let mut run = window.text_style().to_run(words.len());
    run.font.weight = FontWeight(weight);
    run.font.features = tabular();
    window.text_system().shape_line(words.clone(), px(size), &[run], None).width
}

fn strong(words: SharedString) -> Div {
    div().data("tag", "strong").font_weight(FontWeight::BOLD).child(plain(words))
}

pub fn draw(node: &Node, window: &mut Window, cx: &mut App) -> AnyElement {
    let color = fade(look(cx).foreground, 0.9);
    text(div(), 400, SIZE, 22.75).text_color(color).data("ui-block", "").min_w_0().font_features(tabular()).child(draw_node(node, window, cx)).into_any_element()
}

fn draw_node(node: &Node, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let (secondary, danger, success, sky) = (look.text_secondary, look.danger, look.success, look.tone_sky);
    let part = match &node.part {
        Part::Column(children) => {
            let children: Vec<_> = children.iter().enumerate().map(|(at, child)| div().id(("node", at)).min_w_0().child(draw_node(child, window, cx))).collect();
            div().data("ui-layout", "col").flex().flex_col().gap(px(8.)).children(children).into_any_element()
        }
        Part::Row(children) => draw_row(children, window, cx),
        Part::Text(words) => Markdown::new("text", words.clone()).into_any_element(),
        Part::Stat { value, delta } => {
            let down = delta.starts_with(['-', '−']);
            let delta = (!delta.is_empty()).then(|| div().data("class", if down { "text-danger" } else { "text-success" }).text_color(if down { danger } else { success }).child(plain(delta.clone())));
            let under = div().flex().flex_wrap().gap(px(4.)).child(div().text_color(secondary).child(plain(node.label.clone()))).children(delta);
            div().child(strong(value.clone()).text_size(px(18.)).line_height(px(28.))).child(under).into_any_element()
        }
        Part::Progress(fraction) => {
            let bar = div()
                .id("progress")
                .role(Role::ProgressIndicator)
                .aria_label(node.label.clone())
                .aria_numeric_value(*fraction)
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(1.)
                .min_w_0()
                .flex_1()
                // The browser's own bar of a `<progress>`, in both themes.
                .h(px(14.))
                .bg(rgb(0x808080))
                .child(div().h_full().bg(rgb(0x008000)).w(relative(*fraction as f32)));
            let share = format!("{}%", (fraction * 100. + 0.5).floor());
            div().flex().items_center().gap(px(8.)).child(plain(node.label.clone())).child(bar).child(plain(share)).into_any_element()
        }
        Part::Spark { bars, last, all } => {
            // Chromium takes the bars from a font of its own, with other sizes than the code font has: here they are drawn,
            // and the letters only make them text to copy.
            const WIDE: f32 = 0.607 * SIZE;
            let bar = |bar: char| div().w(px(WIDE)).h(px((bar as u32 - '▁' as u32 + 1) as f32 * SIZE / 8.)).bg(sky);
            let drawn = div().absolute().bottom(px(3.)).left_0().flex().items_end().children(bars.chars().map(bar));
            let count = bars.chars().count() as f32;
            // What does not fit is cut at its start, as the newest values matter most.
            let bars = div()
                .id("spark")
                .role(Role::Image)
                .aria_label(all.clone())
                .min_w_0()
                .flex()
                .justify_end()
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(mono_family(cx))
                .text_color(gpui_kit::transparent_black())
                .child(div().relative().flex_none().w(px(count * WIDE)).child(plain(bars.clone())).child(drawn));
            div().flex().items_center().gap(px(8.)).child(plain(node.label.clone())).child(bars).child(plain(last.clone())).into_any_element()
        }
        Part::Timeline(phases) => draw_timeline(phases, window, cx),
        Part::Chart(chart) => draw_chart(chart, window, cx),
    };
    if node.title.is_empty() {
        return part;
    }
    div().child(strong(node.title.clone())).child(div().mt(px(4.)).pl(px(12.)).child(part)).into_any_element()
}

/// Equal columns, which all go under each other as soon as one would be narrower than 20 digits.
fn draw_row(children: &[Node], window: &mut Window, cx: &mut App) -> AnyElement {
    let known = window.use_keyed_state("width", cx, |_, _| Cell::new(None::<Pixels>));
    let room = known.read(cx).get();
    let font = window.text_system().resolve_font(&window.text_style().font());
    let least = window.text_system().ch_advance(font, px(SIZE)).unwrap_or(px(SIZE * 0.6)) * 20.;
    let folds = room.is_some_and(|room| (room + px(16.)) / children.len().max(1) as f32 - px(16.) < least);
    let measure = canvas(
        move |bounds, window, cx| {
            if known.read(cx).replace(Some(bounds.size.width)) != Some(bounds.size.width) {
                window.defer(cx, move |_, cx| known.update(cx, |_, cx| cx.notify()));
            }
        },
        |_, _, _, _| {},
    );
    let children: Vec<_> = children
        .iter()
        .enumerate()
        .map(|(at, child)| {
            let child = draw_node(child, window, cx);
            div().id(("node", at)).min_w_0().flex_grow(1.).flex_basis(if folds { relative(1.) } else { relative(0.) }).child(child)
        })
        .collect();
    let row = div().data("ui-layout", "row").flex().when(folds, |row| row.flex_wrap()).gap(px(16.)).children(children);
    div().relative().w_full().child(measure.absolute().inset_0()).child(row).into_any_element()
}

fn draw_timeline(phases: &[Phase], window: &mut Window, cx: &App) -> AnyElement {
    let widest = |words: &dyn Fn(&Phase) -> SharedString| phases.iter().map(|phase| width_of(&words(phase), SIZE, 400., window)).fold(px(0.), Pixels::max).ceil();
    let (names, numbers) = (widest(&|phase| phase.name.clone()), widest(&|phase| phase.numbers.clone()));
    let (track, sky) = (look(cx).text_secondary, look(cx).tone_sky);
    let rows = phases.iter().map(|phase| {
        let bar = div().h(px(8.)).min_w(px(1.)).bg(sky).ml(relative(phase.start as f32)).w(relative(phase.share as f32));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_none().w(names).max_w(relative(0.33)).child(plain(phase.name.clone())))
            .child(div().flex_1().min_w_0().bg(track).child(bar))
            .child(div().flex_none().w(numbers).child(plain(phase.numbers.clone())))
    });
    div().flex().flex_col().gap(px(8.)).children(rows).into_any_element()
}

fn draw_chart(chart: &Chart, window: &mut Window, cx: &mut App) -> AnyElement {
    let figure = div().id("chart").data("ui-chart", chart.form.name()).role(Role::Figure).min_w_0();
    if chart.form == Form::Heatmap {
        return figure.child(draw_heatmap(chart, window, cx)).into_any_element();
    }
    let look = look(cx);
    let names = chart.header[1..].iter().enumerate().map(|(series, name)| {
        let dot = div().size(px(8.)).flex_none().rounded_full().bg(tone(look, series));
        div().flex().items_center().gap(px(4.)).child(dot).child(plain(name.clone()))
    });
    let names = text(div(), 400, 12., 16.).flex().flex_wrap().gap(px(12.)).children(names);
    let drawing = draw_plot(chart, window, cx);
    // As wide as its plot at least, so that a wide one is moved over and a small one stands in the middle.
    let plot = div().flex().min_w_full().child(div().mx_auto().flex_none().child(drawing));
    figure.child(names).child(ScrollArea::plain("plot", ScrollbarAxis::Horizontal).child(plot)).child(unseen_table(chart)).into_any_element()
}

/// Where each word of a drawing stands on its line.
#[derive(Clone, Copy)]
enum Anchor {
    Middle,
    End,
}

/// How far under a line's top its letters stand, at 12 px on 16.
const BASELINE: f32 = 12.3;

fn draw_plot(chart: &Chart, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let (step, width, height) = chart.room();
    let bars = chart.form == Form::Bars;
    let center = |row: usize| (row as f32 + 0.5) * step;
    let across = |value: f64| height * (1. - chart.ratio(value));
    let word = |words: SharedString, x: f32, y: f32, anchor: Anchor, window: &Window| {
        let wide = f32::from(width_of(&words, 12., 400., window));
        let left = match anchor {
            Anchor::Middle => x - wide / 2.,
            Anchor::End => x - wide,
        };
        text(div(), 400, 12., 16.).absolute().left(px(left + 80.)).top(px(y + 14. - BASELINE)).whitespace_nowrap().child(words)
    };
    let zero = chart.ratio(0.);
    let axis = div().absolute().bg(look.foreground).opacity(0.4);
    let axis = if bars { axis.left(px(80. + width * zero - 0.5)).top(px(14.)).w(px(1.)).h(px(height)) } else { axis.left(px(80.)).top(px(14. + height * (1. - zero) - 0.5)).w(px(width)).h(px(1.)) };
    let mut words: Vec<AnyElement> = [chart.low, chart.high]
        .into_iter()
        .map(|value| {
            let said = SharedString::from(digits(value));
            if bars { word(said, width * chart.ratio(value), height + 16., Anchor::Middle, window) } else { word(said, -8., across(value), Anchor::End, window) }.into_any_element()
        })
        .collect();
    for (row, (label, _)) in chart.rows.iter().enumerate() {
        let short = if label.encode_utf16().count() > 8 { SharedString::from(format!("{}…", label.chars().take(7).collect::<String>())) } else { label.clone() };
        let shown = if bars { word(short, -8., center(row), Anchor::End, window) } else { word(short, center(row), height + 16., Anchor::Middle, window) };
        words.push(tip(shown.id(("label", row)), label.clone()).into_any_element());
    }
    let mut marks: Vec<AnyElement> = Vec::new();
    for (series, name) in chart.header[1..].iter().enumerate() {
        let color = tone(look, series);
        if chart.form == Form::Line {
            let points: Vec<_> = chart.rows.iter().enumerate().map(|(row, (_, values))| (center(row) + 80., across(values[series]) + 14.)).collect();
            let line = canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let mut path = PathBuilder::stroke(px(2.));
                    for (at, (x, y)) in points.iter().enumerate() {
                        let place = bounds.origin + point(px(*x), px(*y));
                        if at == 0 { path.move_to(place) } else { path.line_to(place) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                },
            );
            marks.push(div().data("tag", "polyline").absolute().inset_0().child(line.size_full()).into_any_element());
        }
        for (row, (label, values)) in chart.rows.iter().enumerate() {
            let value = values[series];
            let mark = div().id(("mark", series * MOST_VALUES + row)).absolute().bg(color);
            let mark = if chart.form == Form::Line {
                mark.left(px(center(row) + 77.)).top(px(across(value) + 11.)).size(px(6.)).rounded_full()
            } else {
                let [left, top, width, height] = chart.bar(row, series, value);
                mark.data("tag", "rect").left(px(left + 80.)).top(px(top + 14.)).w(px(width)).h(px(height))
            };
            marks.push(tip(mark, format!("{label} · {name}: {}", digits(value)).into()).into_any_element());
        }
    }
    div().relative().w(px(width + 100.)).h(px(height + 42.)).child(axis).children(words).children(marks).into_any_element()
}

/// The numbers of a drawing for a screen reader, as a table that takes no room.
fn unseen_table(chart: &Chart) -> impl IntoElement {
    let head = div()
        .id("head")
        .role(Role::Row)
        .children(chart.header.iter().enumerate().map(|(at, name)| div().id(("name", at)).role(Role::ColumnHeader).aria_label(name.clone()).child(plain(name.clone()))));
    let rows = chart.rows.iter().enumerate().map(|(at, (label, values))| {
        let values = values.iter().enumerate().map(|(at, value)| div().id(("value", at)).role(Role::Cell).aria_label(digits(*value)).child(plain(digits(*value))));
        div().id(("row", at)).role(Role::Row).child(div().id("label").role(Role::RowHeader).aria_label(label.clone()).child(plain(label.clone()))).children(values)
    });
    div().id("table").role(Role::Table).absolute().size_0().overflow_hidden().child(head).children(rows)
}

/// The numbers over their colors. A column has its widest word and its share of the room left, as a page's table.
fn draw_heatmap(chart: &Chart, window: &mut Window, cx: &App) -> AnyElement {
    let columns: Vec<Pixels> = (0..chart.header.len())
        .map(|at| {
            let cells = chart.rows.iter().map(|(label, values)| if at == 0 { width_of(label, SIZE, 700., window) } else { width_of(&digits(values[at - 1]).into(), SIZE, 400., window) });
            cells.fold(width_of(&chart.header[at], SIZE, 700., window), Pixels::max).ceil() + px(8.)
        })
        .collect();
    let of = |at: usize| div().flex_grow(f32::from(columns[at])).flex_basis(columns[at]).min_w_0().p(px(4.));
    let head = chart
        .header
        .iter()
        .enumerate()
        .map(|(at, name)| of(at).id(("name", at)).role(Role::ColumnHeader).aria_label(name.clone()).text_right().font_weight(FontWeight::BOLD).child(plain(name.clone())));
    let sky = tone(look(cx), 0);
    let rows = chart.rows.iter().enumerate().map(|(row, (label, values))| {
        let values = values.iter().enumerate().map(|(at, value)| {
            let ground = fade(sky, chart.ratio(*value) * 0.55);
            of(at + 1).id(("value", at)).role(Role::Cell).aria_label(digits(*value)).text_right().bg(ground).child(plain(digits(*value)))
        });
        let label = of(0).id("label").role(Role::RowHeader).aria_label(label.clone()).font_weight(FontWeight::BOLD).child(plain(label.clone()));
        div().id(("row", row)).role(Role::Row).flex().child(label).children(values)
    });
    div().id("table").role(Role::Table).w_full().child(div().id("head").role(Role::Row).flex().children(head)).children(rows).into_any_element()
}

/// The last tree read of a fence, so that a frame does not read it again.
#[derive(Default)]
pub struct Kept(Option<(SharedString, Rc<Result<Node, Refusal>>)>);

impl Kept {
    pub fn read(&mut self, source: &SharedString) -> Rc<Result<Node, Refusal>> {
        match &self.0 {
            Some((of, read)) if of == source => read.clone(),
            _ => self.0.insert((source.clone(), Rc::new(read(source)))).1.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(source: &str) -> String {
        match read(source) {
            Err(Refusal::Invalid(message)) => message,
            other => panic!("{source} gave {other:?}"),
        }
    }

    #[test]
    fn a_bad_node_says_what_it_takes() {
        assert_eq!(refused(r#"{"what": 1}"#), r#"unknown node {"what":1}"#);
        assert_eq!(refused(r#"{"stat": true}"#), "`stat` takes a number or a string");
        assert_eq!(refused(r#"{"progress": "x"}"#), "`progress` takes a fraction from 0 to 1");
        assert_eq!(refused(r#"{"col": 1}"#), "`col` takes an array of nodes");
        assert_eq!(refused(r#"[{"text": 1}]"#), "`text` takes a Markdown string");
        assert_eq!(refused(r#"{"spark": []}"#), "`spark` takes at least one number");
        assert_eq!(refused(r#"{"spark": ["a"]}"#), "`spark` takes an array of numbers");
        assert_eq!(refused(r#"{"timeline": [["a", 3, 1]]}"#), r#"a timeline row ends before it starts: ["a",3,1]"#);
        assert_eq!(refused(r#"{"timeline": [["a", 3]]}"#), "a timeline row is [label, start, end]");
        assert_eq!(refused(r#"{"chart": [["a", "b"], ["c", 1]], "form": "x"}"#), "unknown chart form `x`, use `columns`, `bars`, `line` or `heatmap`");
        assert_eq!(refused(r#"{"chart": [["a", "b"], ["c", "d"]]}"#), "chart values are numbers, not d");
        assert_eq!(refused(r#"{"chart": [["a", "b"]]}"#), "`chart` takes a header row and at least one row of values");
        let deep = format!("{}{}", "[".repeat(33), "]".repeat(33));
        assert_eq!(refused(&deep), "too many nested nodes");
    }

    #[test]
    fn what_is_no_json_or_too_long_is_left_without_a_word() {
        assert_eq!(read("{"), Err(Refusal::Unread));
        assert_eq!(read(&format!("[{}]", " ".repeat(LONGEST))), Err(Refusal::Unread));
    }

    #[test]
    fn a_spark_and_a_timeline_are_measured_by_their_own_range() {
        let Part::Spark { bars, last, all } = read(r#"{"spark": [1, 9, 5.5]}"#).unwrap().part else { panic!() };
        assert_eq!((bars.as_ref(), last.as_ref(), all.as_ref()), ("▁█▅", "5.5", "1, 9, 5.5"));
        let Part::Timeline(phases) = read(r#"{"timeline": [["a", 1, 3], ["b", 3, 5]]}"#).unwrap().part else { panic!() };
        assert_eq!((phases[1].start, phases[1].share, phases[1].numbers.as_ref()), (0.5, 0.5, "3 – 5"));
        let Part::Spark { bars, .. } = read(r#"{"spark": [4, 4]}"#).unwrap().part else { panic!() };
        assert_eq!(bars.as_ref(), "▁▁");
    }

    #[test]
    fn a_chart_fills_what_a_row_leaves_out_and_reaches_to_zero() {
        let chart = chart(&serde_json::json!([["day", "in", "out"], ["mon", 4], [null, -2, 1]]), None).unwrap();
        assert_eq!((chart.low, chart.high, chart.form), (-2., 4., Form::Columns));
        assert_eq!(chart.rows, vec![("mon".into(), vec![4., 0.]), ("".into(), vec![-2., 1.])]);
        // Under zero a column hangs from the axis.
        assert_eq!(chart.bar(0, 0, 4.), [7., 0., 21., 96.]);
        assert_eq!(chart.bar(1, 0, -2.).map(f32::round), [63., 96., 21., 48.]);
    }
}
