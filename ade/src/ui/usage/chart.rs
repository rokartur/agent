//! The daily or hourly bars: one column per bucket, stacked by provider. A column is a button in one roving tab stop, so
//! the keyboard reads each bucket as the pointer does, and rows that take no room carry the same figures, each provider's
//! too, for screen readers.

use std::rc::Rc;

use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FocusHandle, KeyDownEvent, Role, SharedString, Window, div, px, relative};

use super::format;
use super::model::{Period, Span, nice_max, provider_label};
use super::parts::color;
use crate::look::{fade, look, text};
use crate::ui::kit::{focus_ring, focus_visible, part, tabular};

const HEIGHT: f32 = 160.;
/// Half the room of a label under the bars, which stands in the middle of its bar.
const TICK: f32 = 40.;

#[derive(IntoElement)]
pub struct Chart {
    pub id: ElementId,
    pub title: SharedString,
    pub periods: Rc<Vec<Period>>,
    /// Every provider shown anywhere on the page, so a color means one provider in each chart.
    pub providers: Rc<Vec<String>>,
    pub tokens: bool,
    pub span: Rc<Span>,
}

#[derive(Default)]
struct State {
    active: Option<usize>,
    /// The column the Tab key stops at; the last one at first.
    stop: Option<usize>,
    columns: Vec<FocusHandle>,
}

impl RenderOnce for Chart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Chart { id, title, periods, providers, tokens, span } = self;
        let tag = format::tag(cx);
        let state = window.use_keyed_state(part(&id, "state"), cx, |_, _| State::default());
        let count = periods.len();
        let columns = state.update(cx, |state, cx| {
            state.columns.resize_with(count, || cx.focus_handle());
            state.columns.clone()
        });
        let focused = columns.iter().position(|column| column.is_focused(window));
        let active = state.read(cx).active.or(focused).filter(|at| *at < count);
        let stop = state.read(cx).stop.filter(|at| *at < count).unwrap_or(count.saturating_sub(1));

        let value = |period: &Period| period.all.of(tokens);
        let figure = |amount: f64| if tokens { format::tokens(amount as u64, &tag) } else { format::usd(amount, &tag) };
        let show = |amount: f64| if tokens { format!("{} tokens", figure(amount)) } else { figure(amount) };
        let top = nice_max(periods.iter().map(value).fold(0., f64::max));
        let total: f64 = periods.iter().map(value).sum();
        let stride = count.div_ceil(7).max(1);
        let look = look(cx);
        let line = fade(look.border, 0.7);

        let caption = text(div(), 400, 12., 16.)
            .flex()
            .min_h(px(20.))
            .items_baseline()
            .justify_between()
            .gap(px(12.))
            .text_color(look.text_secondary)
            .child(div().min_w_0().truncate().child(active.map_or("Whole period".to_string(), |at| span.bucket(at, &tag))))
            .child(div().flex_none().font_weight(gpui_kit::FontWeight::MEDIUM).font_features(tabular()).text_color(look.foreground).child(show(active.map_or(total, |at| value(&periods[at])))));

        let scale = crate::look::page::text(div(), 400, 11., 16.5)
            .flex()
            .flex_col()
            .flex_none()
            .justify_between()
            .w(px(48.))
            .pb(px(20.))
            .text_right()
            .font_features(tabular())
            .text_color(look.text_secondary)
            .children([figure(top), figure(top / 2.), "0".into()]);

        let bars = periods.iter().enumerate().map(|(at, period)| {
            let amount = value(period);
            let (pointed, gone, pressed) = (state.clone(), columns.clone(), state.clone());
            let parts: Vec<_> = providers.iter().filter_map(|provider| Some((provider, period.by_provider.get(provider)?.of(tokens)))).filter(|(_, share)| *share > 0.).collect();
            // Shares that make less than one leave the rest of the bar empty, as `flex-grow` does; only a full bar meets its corners.
            let highest = (parts.iter().map(|(_, share)| share).sum::<f64>() >= 1.).then(|| parts.len() - 1);
            let stack = parts.into_iter().enumerate().map(|(place, (provider, share))| {
                div()
                    .flex_grow(share as f32)
                    .min_h(px(1.))
                    .relative()
                    .when(highest == Some(place), |part| part.rounded_t(px(3.)).overflow_hidden())
                    .bg(color(provider, &providers, cx))
                    .when(active.is_some_and(|active| active != at), |part| part.opacity(0.55))
                    // Each keeps an edge of its own, so two neighbours in one column read as two.
                    .child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(fade(look.background, 0.45)))
            });
            let ring = focus_visible(&columns[at], window).then(|| focus_ring(px(3.), 0., 1., cx));
            base::Button::new((id.clone(), SharedString::from(at.to_string())))
                .track_focus(&columns[at].clone().tab_stop(at == stop))
                .accessibility_label(format!("{}: {}", span.bucket(at, &tag), show(amount)))
                .relative()
                .flex()
                .flex_col()
                .items_stretch()
                .justify_end()
                .flex_1()
                .min_w_0()
                .h_full()
                .on_hover(move |over, _, cx| {
                    pointed.update(cx, |state, cx| {
                        if *over {
                            state.active = Some(at);
                        } else if state.active == Some(at) {
                            state.active = None;
                        }
                        cx.notify();
                    })
                })
                .on_click(move |_, _, cx| pressed.update(cx, |state, _| state.stop = Some(at)))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let to = match event.keystroke.key.as_str() {
                        "left" => at.saturating_sub(1),
                        "right" => (at + 1).min(count - 1),
                        "home" => 0,
                        "end" => count - 1,
                        _ => return,
                    };
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    cx.stop_propagation();
                    gone[to].focus(window, cx);
                })
                .child(
                    div()
                        .id("back")
                        .absolute()
                        .inset_0()
                        .rounded_t(px(3.))
                        .bg(if active == Some(at) { fade(look.foreground, 0.07) } else { gpui_kit::transparent_black() })
                        .transition_eased(std::time::Duration::from_millis(120)),
                )
                .child(div().relative().flex().flex_col_reverse().w_full().h(relative((amount / top) as f32)).children(stack))
                .children(ring)
        });
        let plot = div()
            .id(part(&id, "plot"))
            .role(Role::Group)
            .aria_label(format!("{title}, {count} {}s", span.unit()))
            .relative()
            .flex()
            .h(px(HEIGHT))
            .gap(px(1.))
            .border_b_1()
            .border_color(look.border)
            // Two guide lines at half and full height, behind the columns.
            .child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(line))
            .child(div().absolute().top(px((HEIGHT - 1.) / 2. - 1.)).left_0().right_0().h(px(1.)).bg(line))
            .children(bars);
        let ticks = (0..count).step_by(stride).map(|at| {
            let middle = (at as f32 + 0.5) / count as f32;
            div().absolute().top_0().left(relative(middle)).ml(px(-TICK)).w(px(TICK * 2.)).text_center().whitespace_nowrap().child(span.tick(at, &tag))
        });
        let below = crate::look::page::text(div(), 400, 11., 16.5).relative().h(px(16.)).font_features(tabular()).text_color(look.text_secondary).children(ticks);
        let legend = providers.iter().map(|provider| {
            div()
                .id(SharedString::from(provider.clone()))
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(8.)).rounded_full().bg(color(provider, &providers, cx)))
                .child(provider_label(provider))
        });
        let figures = periods.iter().enumerate().map(|(at, period)| {
            let each = providers.iter().map(|provider| format!("{} {}", provider_label(provider), show(period.by_provider.get(provider).map_or(0., |amount| amount.of(tokens)))));
            let line = each.chain([format!("Total {}", show(value(period)))]).collect::<Vec<_>>().join(", ");
            div().id(at).role(Role::Row).aria_label(format!("{}: {line}", span.bucket(at, &tag))).absolute().size_full()
        });
        let figures = div().id(part(&id, "figures")).role(Role::Table).aria_label(title.clone()).absolute().size(px(1.)).overflow_hidden().children(figures);
        div()
            .id(id.clone())
            .role(Role::Figure)
            .aria_label(title)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(8.))
            .child(caption)
            .child(div().flex().gap(px(8.)).child(scale).child(div().flex().flex_col().flex_1().min_w_0().gap(px(4.)).child(plot).child(below)))
            .child(
                text(div(), 400, 12., 16.)
                    .id(part(&id, "legend"))
                    .role(Role::List)
                    .aria_label("Providers in this chart")
                    .flex()
                    .flex_wrap()
                    .gap_x(px(16.))
                    .gap_y(px(4.))
                    .text_color(look.text_secondary)
                    .children(legend),
            )
            .child(figures)
    }
}
