//! The breakdown tables. A session table holds up to 500 rows and a model table every model of 90 days, so only the rows
//! in view are drawn.

use std::rc::Rc;

use ade_host::usage::UsageSessionRow;
use gpui_kit::base::{self, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Role, ScrollHandle, SharedString, Stateful, Window, div, px, relative};

use super::format;
use super::model::{ModelTotals, Period, Span, ago, provider_label, sum};
use super::parts::{Cell, HEAD, Table, color, column, mark};
use crate::look::{duration, fade, look, page_width, radius, text};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, part, tabular};

const ROW: f32 = 52.;
/// `max-h-[28rem]`.
pub const HIGHEST: f32 = 448.;
/// Rows drawn past each edge, so that a fast wheel shows no gap.
const OVER: usize = 6;

type Choose = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type Draw = Rc<dyn Fn(usize, &mut Window, &mut App) -> Vec<AnyElement>>;

/// A column: its title, its width with None for the rest, and whether its text ends at the right.
struct Head(&'static str, Option<f32>, bool);

/// `id` is the column's, one of a row.
fn cell(id: &'static str, width: Option<f32>, right: bool) -> Stateful<Div> {
    let cell = div().id(id).role(Role::Cell).min_w_0().px(px(8.)).when(right, |cell| cell.text_right());
    match width {
        Some(width) => cell.flex_none().w(px(width)),
        None => cell.flex_1(),
    }
}

/// A table of `count` rows, `names` for a screen reader.
fn rows(id: &'static str, name: &'static str, heads: Vec<Head>, names: Vec<SharedString>, draw: Draw, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let id = ElementId::from(id);
    let count = names.len();
    let scroll = window.use_keyed_state(part(&id, "handle"), cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let from = (-f32::from(scroll.offset().y) / ROW).max(0.) as usize;
    let shown = from.saturating_sub(OVER).min(count)..(from + (HIGHEST / ROW) as usize + 1 + OVER).min(count);
    let look = look(cx);
    let (line, hover) = (fade(look.border, 0.5), look.surface_muted);
    let head = text(div(), 400, 12., 16.)
        .id("head")
        .role(Role::Row)
        .aria_row_index(1)
        .flex()
        .flex_none()
        .border_b_1()
        .border_color(look.border)
        .bg(look.background)
        .text_color(look.text_secondary)
        .children(heads.iter().map(|Head(title, width, right)| cell(title, *width, *right).role(Role::ColumnHeader).py(px(8.)).child(*title)));
    let drawn: Vec<_> = shown
        .map(|at| {
            text(div(), 400, 14., 20.)
                .id(("row", at))
                .role(Role::Row)
                .aria_label(names[at].clone())
                .aria_row_index(at + 2)
                .absolute()
                .top(px(HEAD + at as f32 * ROW))
                .left_0()
                .right_0()
                .h(px(ROW))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(line)
                .font_features(tabular())
                .hover(move |style| style.bg(hover))
                .transition_colors(duration::FAST)
                .children(draw(at, window, cx))
        })
        .collect();
    div().id(part(&id, "table")).role(Role::Table).aria_label(name).aria_row_count(count + 1).flex().flex_col().rounded(radius::MD).child(
        ScrollArea::plain(id, ScrollbarAxis::Vertical)
            .focusable()
            .track_scroll(&scroll)
            .max_h(px(HIGHEST))
            .head(head)
            .child(div().relative().w_full().h(px(HEAD + count as f32 * ROW)).children(drawn)),
    )
}

/// The button of a row, which is as large as its text.
fn row_button(id: impl Into<ElementId>, name: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> base::Button {
    let id = id.into();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    base::Button::new(id).track_focus(&focus).accessibility_label(name).relative().max_w_full().min_w_0().justify_start().text_left().children(ring)
}

/// What requests cost: a floor when some have no price, with a dot when a price set here is in it.
fn cost(id: impl Into<ElementId>, unknown: bool, partial: bool, usd: f64, custom: bool, cx: &App) -> AnyElement {
    let look = look(cx);
    if unknown {
        return div().text_color(look.text_secondary).child("Unpriced").into_any_element();
    }
    let tip = if partial { Some("At least this much: some requests have no price") } else { custom.then_some("Includes a price you set") };
    let figure = format!("{}{}", if partial { "≥ " } else { "" }, format::usd(usd, &format::tag(cx)));
    let line = div().id(id.into()).flex().justify_end().text_color(look.foreground).child(figure);
    let line = line.when(custom, |line| line.child(div().ml(px(4.)).text_color(look.text_secondary).child("·")));
    match tip {
        Some(tip) => Tooltip::text(tip).on(line).into_any_element(),
        None => line.into_any_element(),
    }
}

pub fn models(models: Rc<Vec<ModelTotals>>, tokens: bool, providers: Rc<Vec<String>>, select: Choose, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let amount = move |model: &ModelTotals| if tokens { model.totals.total_tokens as f64 } else { model.totals.cost_usd };
    let peak = models.iter().map(amount).fold(0., f64::max);
    let wide = page_width(window, cx) >= 640.;
    let mut heads = vec![Head("#", Some(32.), false), Head("Model", None, false), Head("Cost", Some(104.), true)];
    if wide {
        heads.push(Head("Share", Some(72.), true));
    }
    heads.push(Head("Tokens", Some(88.), true));
    let names = models.iter().map(|model| format!("{}, {}", model.model, provider_label(&model.provider)).into()).collect();
    let draw = move |at: usize, window: &mut Window, cx: &mut App| {
        let model = &models[at];
        let tag = format::tag(cx);
        let (amount, share) = (amount(model), if tokens { Some(model.token_share) } else { model.cost_share });
        let (key, choose) = (model.key.clone(), select.clone());
        let look = look(cx);
        let (foreground, quiet, bar) = (look.foreground, look.text_secondary, color(&model.provider, &providers, cx));
        let button = row_button(("open", at), model.model.clone(), window, cx)
            .h(px(20.))
            .line_height(px(20.))
            .cursor_pointer()
            .text_color(foreground)
            .on_click(move |_, window, cx| choose(&key, window, cx))
            .child(div().min_w_0().flex().items_center().gap(px(8.)).child(mark(&model.provider, 14., cx)).child(div().min_w_0().truncate().child(model.model.clone())));
        let share_bar = (amount > 0. && peak > 0.).then(|| {
            let filled = div().h_full().rounded_full().min_w(px(8.)).w(relative((amount / peak) as f32)).bg(bar);
            div().mt(px(6.)).h(px(2.)).w_full().max_w(px(192.)).child(filled)
        });
        let mut cells = vec![
            text(cell("rank", Some(32.), false), 400, 12., 16.).text_color(quiet).child((at + 1).to_string()).into_any_element(),
            cell("model", None, false).child(div().flex().flex_col().items_start().min_w_0().child(button).children(share_bar)).into_any_element(),
            cell("cost", Some(104.), true).child(cost("cost", model.cost_unknown, model.cost_partial, model.totals.cost_usd, model.totals.custom_records > 0, cx)).into_any_element(),
        ];
        if wide {
            cells.push(cell("share", Some(72.), true).text_color(quiet).child(share.map(|share| format::share(share, &tag)).unwrap_or_default()).into_any_element());
        }
        cells.push(cell("tokens", Some(88.), true).text_color(quiet).child(format::tokens(model.totals.total_tokens, &tag)).into_any_element());
        cells
    };
    rows("usage-models", "Usage by model", heads, names, Rc::new(draw), window, cx)
}

pub fn sessions(list: Rc<Vec<UsageSessionRow>>, now: i64, open: Choose, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let wide = page_width(window, cx) >= 768.;
    let mut heads = vec![Head("Session", None, false)];
    if wide {
        heads.push(Head("Project", Some(144.), false));
    }
    heads.extend([Head("Cost", Some(104.), true), Head("Tokens", Some(88.), true)]);
    if wide {
        heads.push(Head("Last used", Some(96.), true));
    }
    let names = list.iter().map(|row| row.title.clone().into()).collect();
    let draw = move |at: usize, window: &mut Window, cx: &mut App| {
        let row = &list[at];
        let unknown = row.unpriced_records > 0 && row.unpriced_records == row.records;
        let mut under = row.providers.iter().map(|provider| provider_label(provider)).collect::<Vec<_>>().join(", ");
        if row.subagents > 0 {
            under += &format!(" · {} subagent{}", row.subagents, if row.subagents == 1 { "" } else { "s" });
        }
        let (foreground, quiet) = (look(cx).foreground, look(cx).text_secondary);
        let words = div().child(div().truncate().text_color(foreground).child(row.title.clone())).child(text(div(), 400, 12., 16.).truncate().text_color(quiet).child(under));
        let title = if row.id.is_empty() {
            // The session ran in the CLI alone: there is no thread to open.
            Tooltip::text("This session ran in the CLI and was never opened in Agent. Open it from the Agent CLI list.")
                .on(div().id("closed").role(Role::Button).aria_label(row.title.clone()).aria_disabled(true).min_w_0().child(words))
                .into_any_element()
        } else {
            let (id, open) = (row.id.clone(), open.clone());
            div().flex().child(row_button(("open", at), row.title.clone(), window, cx).cursor_pointer().on_click(move |_, window, cx| open(&id, window, cx)).child(words.min_w_0())).into_any_element()
        };
        let mut cells = vec![cell("session", None, false).child(title).into_any_element()];
        if wide {
            let project = div().id("project").truncate().child(row.project.clone());
            cells.push(cell("project", Some(144.), false).text_color(quiet).child(Tooltip::text(row.project.clone()).break_all().on(project)).into_any_element());
        }
        cells.push(cell("cost", Some(104.), true).child(cost("cost", unknown, !unknown && row.unpriced_records > 0, row.cost_usd, false, cx)).into_any_element());
        cells.push(cell("tokens", Some(88.), true).text_color(quiet).child(format::tokens(sum(&row.tokens), &format::tag(cx))).into_any_element());
        if wide {
            cells.push(cell("last", Some(96.), true).text_color(quiet).child(ago(row.last_at, now)).into_any_element());
        }
        cells
    };
    rows("usage-sessions", "Usage by session", heads, names, Rc::new(draw), window, cx)
}

/// Each bucket of the window, the latest first.
pub fn time(periods: &[Period], providers: &[String], span: &Span, room: gpui_kit::Pixels, cx: &App) -> Table {
    let tag = format::tag(cx);
    let (unit, title) = if span.hourly { ("hour", "Hour") } else { ("day", "Day") };
    let mut columns = vec![column(title).left()];
    columns.extend(providers.iter().map(|provider| column(provider_label(provider))));
    columns.extend([column("Total"), column("Tokens")]);
    let rows = periods.iter().enumerate().rev().map(|(at, period)| {
        let mut cells = vec![Cell::strong(span.bucket(at, &tag))];
        cells.extend(providers.iter().map(|provider| Cell::quiet(format::usd(period.by_provider.get(provider).map_or(0., |amount| amount.cost_usd), &tag))));
        cells.extend([Cell::strong(format::usd(period.all.cost_usd, &tag)), Cell::quiet(format::tokens(period.all.total_tokens, &tag))]);
        cells
    });
    Table { id: "usage-time", name: format!("Usage by {unit}").into(), columns, rows: rows.collect(), room, highest: Some(HIGHEST) }
}
