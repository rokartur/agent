//! The pieces the diagnostics sections are drawn with: a number under its label, a table that scrolls both ways under
//! its head, the time since a read, the refresh and signal buttons. The measures are T3 Code's: 11 px and 10 px labels
//! and a column of at most 1152 px. Adapted from T3 Code, apps/web/src/components/settings/DiagnosticsSettings.tsx,
//! ProcessSignalActions.tsx and ExpandableText.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026
//! T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_host::diagnostics::ProcessSignal;
use gpui_kit::base::{self, Placement, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, Div, ElementId, Hsla, Role, ScrollHandle, SharedString, Stateful, Task, Transformation, Window, div, percentage, px,
    relative,
};

use super::model::{self, RelativeTime, Tone, around_value, next_relative_change, relative_time};
use crate::clipboard;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, mix_srgb, page_width, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::label::Label;
use crate::ui::kit::part;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::{self, parted};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::press;

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// The measures that depend on how wide the window is.
#[derive(Clone, Copy)]
pub struct Room {
    /// 640, 768 and 1024 px of window or more.
    pub sm: bool,
    pub md: bool,
    pub lg: bool,
    /// The padding of a block's sides.
    pub inset: f32,
    pub gutter: f32,
}

/// The widest the column of the page is.
pub const COLUMN: f32 = 1152.;

impl Room {
    pub fn of(window: &Window, cx: &App) -> Room {
        let whole = page_width(window, cx);
        let (inset, gutter) = if whole >= 640. { (20., 24.) } else { (16., 20.) };
        Room { sm: whole >= 640., md: whole >= 768., lg: whole >= 1024., inset, gutter }
    }
}

/// Text of 11 px.
pub fn small(weight: u16) -> Div {
    text(div(), weight, 11., 16.)
}

/// Text of 10 px.
pub fn tiny(weight: u16) -> Div {
    text(div(), weight, 10., 14.)
}

/// `uppercase tracking-widest`.
pub fn caps(words: impl Into<SharedString>) -> Label {
    Label::new(words.into().to_uppercase()).tracking(0.1)
}

/// `font-mono tabular-nums` over what `element` has.
pub fn mono<E: Styled>(element: E, cx: &App) -> E {
    element.font_family(look(cx).mono.family.clone())
}

pub fn tone_color(tone: Tone, cx: &App) -> Hsla {
    match tone {
        Tone::Default => look(cx).foreground,
        Tone::Warning => look(cx).warning,
        Tone::Danger => look(cx).danger,
    }
}

/// The time since `at` as its label reads now, drawn again when the label changes.
pub fn since(id: impl Into<ElementId>, at: u64, window: &mut Window, cx: &mut App) -> RelativeTime {
    let now = now();
    let due = next_relative_change(at, now);
    let clock = window.use_keyed_state(part(&id.into(), "clock"), cx, |_, _| (0, Task::ready(())));
    if clock.read(cx).0 != due {
        clock.update(cx, |clock, cx| {
            let turn = cx.spawn(async move |clock: gpui_kit::WeakEntity<(u64, Task<()>)>, cx| {
                cx.background_executor().timer(Duration::from_millis(due - now)).await;
                let _ = clock.update(cx, |_, cx: &mut Context<(u64, Task<()>)>| cx.notify());
            });
            *clock = (due, turn);
        });
    }
    relative_time(now.saturating_sub(at), cx)
}

/// A name in full under what is cut short, for a path or a command in the code font.
pub fn code_tip(label: impl Into<SharedString>, window: &Window, cx: &App) -> Tooltip {
    let widest = (f32::from(window.viewport_size().width) * 0.9).min(640.);
    mono(Tooltip::text(label).side(Placement::Bottom).break_all(), cx).max_w(px(widest)).text_size(px(12.)).line_height(px(16.))
}

/// One line cut at its end, with the whole in a tooltip.
pub fn cut(id: impl Into<ElementId>, words: impl Into<SharedString>, whole: impl Into<SharedString>, window: &Window, cx: &App) -> Stateful<Div> {
    code_tip(whole, window, cx).on(div().id(id).min_w_0().truncate().child(selectable::words(words, "")))
}

/// A button that is only an icon, 20 px or 24 px high, named for assistive tech and in its tooltip.
pub struct MicroButton {
    pub id: ElementId,
    pub glyph: &'static str,
    pub label: SharedString,
    pub tip: SharedString,
    pub large: bool,
    pub spinning: bool,
    pub disabled: bool,
}

impl MicroButton {
    pub fn new(id: impl Into<ElementId>, glyph: &'static str, label: impl Into<SharedString>) -> MicroButton {
        let label = label.into();
        MicroButton { id: id.into(), glyph, tip: label.clone(), label, large: true, spinning: false, disabled: false }
    }

    pub fn build(self, window: &mut Window, cx: &mut App) -> base::Button {
        let (size, corners, glyph) = if self.large { (24., radius::MD, 14.) } else { (20., radius::SM, 12.) };
        let button = press(self.id.clone(), self.label, corners, 1., window, cx);
        let look = look(cx);
        let (over, strong) = (look.surface_muted, look.foreground);
        let mark = icon(self.glyph, glyph);
        let mark = if self.spinning && !look.reduced_motion {
            let turn = Animation::new(Duration::from_secs(1)).repeat();
            mark.with_animation(part(&self.id, "spin"), turn, |mark, turned| mark.transform(Transformation::rotate(percentage(turned)))).into_any_element()
        } else {
            mark.into_any_element()
        };
        let button = button.size(px(size)).flex_none().text_color(look.text_muted).disabled(self.disabled).child(mark);
        let button = if self.disabled { button.opacity(0.5) } else { button.hover(move |style| style.bg(over).text_color(strong)) };
        Tooltip::text(self.tip).side(Placement::Bottom).on(button)
    }
}

pub fn refresh_button(id: impl Into<ElementId>, label: &str, pending: bool, large: bool, click: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> base::Button {
    let button = MicroButton { large, spinning: pending, disabled: pending, ..MicroButton::new(id, "refresh-cw", tr(label, cx)) };
    button.build(window, cx).on_click(move |_, window, cx| click(window, cx))
}

/// A button that reads as a word in a line of text.
pub fn inline_button(id: impl Into<ElementId>, label: impl Into<SharedString>, danger: bool, disabled: bool, window: &mut Window, cx: &mut App) -> base::Button {
    let button = press(id, label, radius::SM, 1., window, cx);
    let look = look(cx);
    let (color, over) = if danger { (fade(look.danger, 0.8), look.danger) } else { (look.text_muted, look.foreground) };
    let button = text(button, 500, 11., 16.).px(px(4.)).text_color(color).disabled(disabled);
    if disabled { button.opacity(0.5) } else { button.hover(move |style| style.text_color(over).underline()) }
}

/// "Checked 5m ago": when the numbers under it were read.
pub fn last_checked(id: &'static str, at: Option<u64>, window: &mut Window, cx: &mut App) -> Div {
    elapsed(id, at, ("Checking", 0.5), ["Checked {time} ago", "Checked {time}"], window, cx)
}

/// "Updated 5m ago": when the monitor last sampled.
pub fn last_sample(id: &'static str, at: Option<u64>, window: &mut Window, cx: &mut App) -> Div {
    elapsed(id, at, ("Waiting for sample", 0.55), ["Updated {time} ago", "Updated {time}"], window, cx)
}

fn elapsed(id: &'static str, at: Option<u64>, (waiting, dim): (&str, f32), [ago, bare]: [&str; 2], window: &mut Window, cx: &mut App) -> Div {
    let muted = look(cx).text_muted;
    let Some(at) = at else { return small(400).text_color(fade(muted, dim)).child(tr(waiting, cx)) };
    let time = since(id, at, window, cx);
    let (before, after) = around_value(if time.ago { ago } else { bare }, "time", cx);
    small(400).flex().whitespace_nowrap().text_color(fade(muted, 0.6)).child(before).child(mono(div(), cx).child(time.value)).child(after)
}

/// The time since a moment, kept on one line of a table.
pub fn ago(id: impl Into<ElementId>, at: u64, window: &mut Window, cx: &mut App) -> SharedString {
    since(id, at, window, cx).label
}

pub struct Stat {
    pub label: SharedString,
    pub value: SharedString,
    pub tip: Option<SharedString>,
    pub tone: Tone,
}

pub fn stat(label: &str, value: impl Into<SharedString>, cx: &App) -> Stat {
    Stat { label: tr(label, cx), value: value.into(), tip: None, tone: Tone::Default }
}

impl Stat {
    pub fn tip(self, tip: impl Into<SharedString>) -> Stat {
        Stat { tip: Some(tip.into()), ..self }
    }

    pub fn tone(self, tone: Tone) -> Stat {
        Stat { tone, ..self }
    }
}

/// Four numbers, two in a row in a narrow window, with hairlines between them.
pub fn stats(numbers: [Stat; 4], room: Room, window: &mut Window, cx: &mut App) -> Div {
    let line = fade(look(cx).border, 0.6);
    let upright = |at: f32| div().absolute().top_0().bottom_0().left(relative(at)).w(px(1.)).bg(line);
    let lines = if room.sm { vec![upright(0.25), upright(0.5), upright(0.75)] } else { vec![upright(0.5), div().absolute().left_0().right_0().top(relative(0.5)).h(px(1.)).bg(line)] };
    let blocks: Vec<AnyElement> = numbers
        .into_iter()
        .map(|stat| {
            let muted = look(cx).text_muted;
            let info = stat.tip.map(|tip| {
                let button = press(SharedString::from(format!("{} details", stat.label)), tr_with("{label} details", &[("label", &stat.label)], cx), radius::SM, 1., window, cx);
                let strong = look(cx).foreground;
                let button = button.size(px(14.)).flex_none().text_color(fade(muted, 0.6)).hover(move |style| style.text_color(strong)).child(icon("info", 12.));
                Tooltip::text(tip).side(Placement::Bottom).on(button)
            });
            let head =
                small(500).flex().min_w_0().items_center().gap(px(6.)).text_color(fade(muted, 0.7)).child(div().min_w_0().overflow_hidden().child(caps(stat.label.clone()).truncate())).children(info);
            let value = mono(text(div(), 400, 18., 28.), cx).mt(px(4.)).truncate().text_color(tone_color(stat.tone, cx)).child(stat.value.clone());
            div().id(stat.label.clone()).role(Role::Group).aria_label(format!("{}: {}", stat.label, stat.value)).min_w_0().px(px(room.inset)).py(px(12.)).child(head).child(value).into_any_element()
        })
        .collect();
    div().relative().grid().grid_cols(if room.sm { 4 } else { 2 }).children(lines).children(blocks)
}

/// A line in place of rows.
pub fn empty_rows(label: impl Into<SharedString>, room: Room, cx: &App) -> Div {
    text(div(), 400, 12., 16.).px(px(room.inset)).py(px(16.)).text_color(look(cx).text_muted).child(label.into())
}

/// What went wrong with a read, under the numbers it would have filled. None without a line.
pub fn problems(lines: Vec<AnyElement>, room: Room, cx: &App) -> Option<Div> {
    let look = look(cx);
    let block = text(div(), 400, 12., 16.).flex().flex_col().gap(px(8.)).border_t_1().border_color(fade(look.border, 0.6)).px(px(room.inset)).py(px(12.)).text_color(look.text_muted);
    (!lines.is_empty()).then(|| block.children(lines))
}

pub fn problem(id: &'static str, words: impl Into<SharedString>, tone: Tone, cx: &App) -> AnyElement {
    let words = words.into();
    let row = div().id(id).role(Role::Alert).aria_label(words.clone()).flex().items_start().gap(px(8.)).text_color(tone_color(tone, cx));
    row.child(div().mt(px(1.)).child(icon("triangle-alert", 14.))).child(div().min_w_0().child(selectable::words(words, "\n"))).into_any_element()
}

/// A problem on a red ground, over or under what a read fills.
pub fn banner(id: &'static str, words: impl Into<SharedString>, room: Room, cx: &App) -> Div {
    let danger = look(cx).danger;
    text(div(), 400, 12., 16.).border_color(fade(danger, 0.2)).bg(fade(danger, 0.05)).px(px(room.inset)).py(px(12.)).child(problem(id, words, Tone::Danger, cx))
}

/// How dense a table is.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Its head in 10 px.
    Fine,
    /// Its head in 11 px.
    Dense,
    /// 16 px between the columns, and its cells from the top.
    Open,
}

pub struct Column {
    pub title: &'static str,
    /// Of the table, in percent.
    pub width: f32,
    right: bool,
    padding: Option<f32>,
}

pub fn column(title: &'static str, width: f32) -> Column {
    Column { title, width, right: false, padding: None }
}

pub fn number(title: &'static str, width: f32) -> Column {
    Column { right: true, ..column(title, width) }
}

impl Column {
    /// The padding at the end of the last column instead of the kind's own, with 8 px at its start.
    pub fn narrow(self) -> Column {
        Column { padding: Some(8.), ..self }
    }
}

pub struct Row {
    pub name: SharedString,
    pub cells: Vec<AnyElement>,
}

/// A table of fixed columns in an area that scrolls sideways under `least` px and, under `highest`, down below its head.
#[derive(IntoElement)]
pub struct Table {
    pub id: &'static str,
    pub name: SharedString,
    pub kind: Kind,
    pub least: f32,
    pub highest: Option<f32>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub empty: Option<SharedString>,
    /// A row lights up under the pointer.
    pub hover: Option<f32>,
}

impl RenderOnce for Table {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let room = Room::of(window, cx);
        let look = look(cx).tokens.clone();
        let last = self.columns.len() - 1;
        let open = self.kind == Kind::Open;
        // The last cell of a fine or a dense table has the wider padding of a wide window alone.
        let padding = |at: usize| {
            let between = if open { 16. } else { 12. };
            let column = &self.columns[at];
            let start = if at == 0 { room.inset } else { column.padding.unwrap_or(between) };
            let end = match column.padding {
                _ if at != last => {
                    if at == 0 {
                        16.
                    } else {
                        between
                    }
                }
                Some(narrow) => {
                    if room.sm {
                        16.
                    } else {
                        narrow
                    }
                }
                None if open => room.inset,
                None => {
                    if room.sm {
                        20.
                    } else {
                        12.
                    }
                }
            };
            (start, end)
        };
        let cell = |at: usize, top: f32| {
            let (start, end) = padding(at);
            div()
                .id(at)
                .role(Role::Cell)
                .flex_none()
                .w(relative(self.columns[at].width / 100.))
                .min_w_0()
                .pl(px(start))
                .pr(px(end))
                .py(px(top))
                .when(self.columns[at].right, |cell| cell.flex().justify_end())
        };
        let line = fade(look.border, if open { 0.6 } else { 0.5 });
        let (head, dim, high) = match self.kind {
            Kind::Fine => (tiny(700), 0.65, 14. + 16. + 1.),
            Kind::Dense => (small(700), 0.7, 16. + 16. + 1.),
            Kind::Open => (small(700), 0.7, 16. + 20. + 1.),
        };
        let titles = self.columns.iter().enumerate().map(|(at, column)| {
            cell(at, if open { 10. } else { 8. }).role(Role::ColumnHeader).aria_label(tr(column.title, cx)).when(column.right, |cell| cell.text_right()).child(caps(tr(column.title, cx)))
        });
        let head =
            head.id("head").role(Role::Row).flex().w_full().min_h(px(high)).items_center().border_b_1().border_color(fade(look.border, 0.6)).text_color(fade(look.text_muted, dim)).children(titles);
        let count = self.rows.len();
        let (over, hovers) = (self.hover.map(|share| fade(look.surface_muted, share)), self.hover.is_some());
        let mut rows = Vec::with_capacity(count);
        for (at, row) in self.rows.into_iter().enumerate() {
            let cells = row.cells.into_iter().enumerate().map(|(at, of)| cell(at, if open { 12. } else { 8. }).child(parted(if at == 0 { "\n" } else { "\t" })).child(of));
            let row = text(div(), 400, 12., 16.).id(("row", at)).role(Role::Row).aria_label(row.name).flex().w_full().children(cells);
            let row = if open { row.items_start() } else { row.items_center() };
            let row = row.when(at + 1 < count, |row| row.border_b_1().border_color(line)).when(hovers, |row| row.hover(move |style| style.bg(over.unwrap_or_default())));
            rows.push(row);
        }
        let empty = self.empty.filter(|_| count == 0).map(|words| empty_rows(words, room, cx).when(self.kind == Kind::Fine, |line| line.py(px(20.))));
        let body = div().flex().flex_col().children(rows).children(empty);
        let id = ElementId::from(self.id);
        let table = div().relative().w_full().min_w(px(self.least));
        // The group's own tint, made opaque: the rows pass under the head, and the edges fade into it.
        let back = mix_srgb(look.surface_raised, 0.4, look.background);
        match self.highest {
            // The head stays in place over the rows, which pass under it.
            Some(highest) => {
                let handle = window.use_keyed_state(part(&id, "scroll"), cx, |_, _| ScrollHandle::new()).read(cx).clone();
                let head = head.relative().top(-handle.offset().y).bg(back);
                ScrollArea::new(id, ScrollbarAxis::Both, back)
                    .name(self.name)
                    .focusable()
                    .track_scroll(&handle)
                    .w_full()
                    .max_h(px(highest))
                    .child(table.flex().flex_col_reverse().child(body).child(head))
            }
            None => ScrollArea::new(id, ScrollbarAxis::Horizontal, back).name(self.name).focusable().w_full().child(table.child(head).child(body)),
        }
    }
}

/// Copies a text and says for a moment that it did, or that it could not.
#[derive(Default)]
pub struct Copied {
    pub now: bool,
    /// The system refused the clipboard.
    pub failed: bool,
    settle: Option<Task<()>>,
}

impl Copied {
    pub fn copy(&mut self, text: String, lasts: Duration, cx: &mut Context<Copied>) {
        self.now = clipboard::copy(text, cx);
        self.failed = !self.now;
        self.settle = Some(cx.spawn(async move |copied, cx| {
            cx.background_executor().timer(lasts).await;
            let _ = copied.update(cx, |copied, cx| {
                (copied.now, copied.failed) = (false, false);
                cx.notify();
            });
        }));
        cx.notify();
    }
}

pub fn trace_id_cell(id: impl Into<ElementId>, trace: String, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let copied = window.use_keyed_state(part(&id, "copied"), cx, |_, _| Copied::default());
    let (now, failed) = (copied.read(cx).now, copied.read(cx).failed);
    let (label, tip) = match now {
        true => ("Copied trace ID", "Copied"),
        false => ("Copy trace ID", if failed { "Failed to copy trace ID to the clipboard." } else { "Copy full trace ID" }),
    };
    let button = MicroButton { tip: tr(tip, cx), large: false, ..MicroButton::new(part(&id, "copy"), if now { "check" } else { "copy" }, tr(label, cx)) };
    let words = mono(small(400), cx).flex_1().min_w_0().child(cut(part(&id, "whole"), model::shorten_trace_id(&trace), trace.clone(), window, cx));
    let button = button.build(window, cx).on_click(move |_, _, cx| copied.update(cx, |copied, cx| copied.copy(trace.clone(), Duration::from_millis(1200), cx)));
    div().flex().w_full().min_w_0().items_center().gap(px(8.)).child(words).child(button).into_any_element()
}

/// A long text shown by its first lines, with a button for the rest.
pub fn expandable(id: impl Into<ElementId>, words: SharedString, lines: usize, expand: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let folds = words.encode_utf16().count() > 180 || words.contains('\n');
    let open = window.use_keyed_state(part(&id, "open"), cx, |_, _| false);
    let shown = *open.read(cx);
    let button = folds.then(|| {
        let label = tr(if shown { "Show less" } else { expand }, cx);
        inline_button(part(&id, "more"), label.clone(), false, false, window, cx).ml(px(-4.)).mt(px(4.)).aria_expanded(shown).child(label).on_click(move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        })
    });
    let words = div().w_full().when(folds && !shown, |words| words.line_clamp(lines)).child(selectable::words(words, ""));
    div().flex().flex_col().items_start().min_w_0().w_full().text_color(look(cx).text_muted).child(words).children(button).into_any_element()
}

type Send = Rc<dyn Fn(ProcessSignal, &mut Window, &mut App)>;

/// The two signals a process the app started can be sent.
pub fn signal_actions(id: impl Into<ElementId>, disabled: bool, send: Send, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let buttons = [(ProcessSignal::Sigint, "INT", "interrupt"), (ProcessSignal::Sigkill, "KILL", "kill")].map(|(signal, short, name)| {
        let label = tr_with("Send {signal}", &[("signal", &signal.name())], cx);
        let send = send.clone();
        let button = inline_button(part(&id, name), label.clone(), signal == ProcessSignal::Sigkill, disabled, window, cx).child(short).on_click(move |_, window, cx| send(signal, window, cx));
        Tooltip::text(label).side(Placement::Bottom).on(button)
    });
    div().flex().flex_none().items_center().justify_end().gap(px(6.)).children(buttons).into_any_element()
}
