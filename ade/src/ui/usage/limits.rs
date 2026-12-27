//! The Limits view: what an agent last reported about its windows, and what the Agent CLI's accounts spent lately. The
//! percent of a subscription window is shown only where an agent reported it, with when; the CLI keeps none on disk.

use ade_host::usage::{UsageLimitGroup, UsageLimits};
use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, Role, Window, div, px, relative};

use super::format;
use super::model::{Pace, Runs, STALE, ago, display, limit_notes, pooled, provider_label, resets_in, window_state, window_title};
use super::parts::{Cell, Table, column, ghost, heading, heat, meter, notes, quiet, small};
use super::plan::shared_usage;
use crate::look::{fade, look, radius, text};
use crate::prefs;
use crate::ui::icons::icon;
use crate::ui::kit::badge::{self, Badge};
use crate::ui::kit::empty_state::EmptyState;
use crate::ui::kit::tabular;
use crate::ui::nav::{Go, go};

/// `room` is the width it has.
pub fn view(limits: &UsageLimits, now: i64, room: Pixels, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let lines = limit_notes(&limits.sources);
    if limits.groups.is_empty() && limits.accounts.is_empty() && limits.local.is_empty() {
        let empty = EmptyState::new("no-limits", "No local limits reported yet").icon(icon("chart-pie", 16.)).description(
            "Codex and Claude Code report their limits while a session runs here, and Codex also writes them to its own history when that is allowed. The Agent CLI reads its own from the provider when you \
             run /usage and does not store them.",
        );
        return div().flex().flex_col().gap(px(16.)).children(limits.chatgpt.then(|| shared_usage(cx))).child(empty).children(notes("About these limits", &lines, cx));
    }
    let show_used = prefs::get(cx).usage_limits_show_used;
    let pools: Vec<_> = pooled(&limits.groups, now)
        .into_iter()
        .map(|pool| {
            let label = format!("{} · {} · {} accounts", provider_label(&pool.provider), window_title(&pool.window), pool.accounts);
            let display = display(pool.used, show_used);
            let bar = meter(label.clone(), display.width / 100., 8., heat(pool.used, cx), window, cx);
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(text(div(), 500, 14., 20.).flex().justify_between().gap(px(12.)).child(label.clone()).child(div().flex_none().font_features(tabular()).child(display.label.clone())))
                .child(progress(bar, label, display.width, display.label))
        })
        .collect();
    let groups = if limits.groups.is_empty() {
        quiet("No agent has reported a limit in the last 7 days. Codex and Claude Code do while a session runs.", cx)
    } else {
        let columns = if f32::from(window.viewport_size().width) >= 768. { 2 } else { 1 };
        let cards: Vec<_> = limits.groups.iter().enumerate().map(|(at, of)| group(at, of, now, show_used, window, cx)).collect();
        div().grid().grid_cols(columns).gap(px(16.)).children(cards)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(32.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(heading("usage-reported", "Reported by agents"))
                .children(limits.chatgpt.then(|| shared_usage(cx)))
                .children(pools)
                .child(groups),
        )
        .when(!limits.local.is_empty(), |view| view.child(local(limits, now, room, cx)))
        .child(accounts(limits, now, room, cx))
        .children(notes("About these limits", &lines, cx))
}

/// `bar` as a screen reader hears it.
fn progress(bar: gpui_kit::Div, name: String, percent: f64, spoken: String) -> impl IntoElement {
    bar.id(gpui_kit::SharedString::from(name.clone()))
        .role(Role::ProgressIndicator)
        .aria_label(name)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .aria_numeric_value((percent + 0.5).floor())
        .aria_value(spoken)
}

fn group(at: usize, group: &UsageLimitGroup, now: i64, show_used: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let provider = provider_label(&group.provider);
    let stale = now - group.observed_at as i64 > STALE;
    let windows: Vec<_> = group
        .windows
        .iter()
        .map(|of| {
            let state = window_state(of, now);
            let outdated = state.runs == Runs::Reset;
            let shown = display(state.used, show_used);
            let title = window_title(&of.window);
            let color = if outdated { look(cx).text_secondary } else { heat((state.used + 0.5).floor(), cx) };
            let bar = meter(("limit", at * 100 + group.windows.iter().position(|other| other.window == of.window).unwrap_or(0)), shown.width / 100., 8., color, window, cx);
            let mark = fade(look(cx).foreground, 0.7);
            let bar = bar.children(state.elapsed.map(|elapsed| {
                let place = if show_used { elapsed } else { 1. - elapsed };
                div().absolute().top_0().bottom_0().left(relative(place as f32)).w(px(2.)).bg(mark)
            }));
            let resets = match (state.runs, state.resets_at) {
                (Runs::Reset, _) => "This window reset after the report, so its percent is out of date.".to_string(),
                (Runs::Live, Some(at)) => format!("Resets {}", resets_in(at, now)),
                _ => "The agent gave no reset time.".into(),
            };
            let pace = state.pace.map(|pace| match pace {
                Pace::Ahead => "Ahead of pace: using the window faster than it passes",
                Pace::On => "On pace with the window",
                Pace::Under => "Under pace: room left for the rest of the window",
            });
            let spoken = format!("{}{}", shown.label, if outdated { ", reset since this report" } else { "" });
            let (muted, foreground) = (look(cx).text_secondary, look(cx).foreground);
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    text(div(), 400, 14., 20.).flex().items_baseline().justify_between().gap(px(12.)).child(div().min_w_0().truncate().text_color(muted).child(title.clone())).child(
                        text(div(), 500, 14., 20.)
                            .flex_none()
                            .font_features(tabular())
                            .text_color(if outdated { muted } else { foreground })
                            .when(outdated, |label| label.line_through())
                            .child(shown.label),
                    ),
                )
                .child(progress(bar, format!("{provider} {title}"), shown.width, spoken))
                .child(small("", cx).flex().flex_wrap().justify_between().gap_x(px(12.)).child(resets).children(pace))
        })
        .collect();
    let look = look(cx);
    let name = if group.account.is_empty() { format!("{provider} limits") } else { format!("{provider} limits {}", group.account) };
    let session = group.session.clone();
    let open = if group.title.is_empty() { "Open session".to_string() } else { format!("Open {}", group.title) };
    div()
        .id(("group", at))
        .role(Role::Article)
        .aria_label(name)
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(12.))
        .p(px(16.))
        .rounded(radius::LG)
        .border_1()
        .border_color(look.border)
        .bg(look.surface)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(8.))
                .gap_y(px(4.))
                .child(text(div(), 500, 14., 20.).min_w_0().truncate().child(provider))
                .when(!group.account.is_empty(), |header| header.child(quiet(group.account.clone(), cx)))
                .when(group.reached, |header| header.child(Badge::new("reached", "Limit reached").tone(badge::Tone::Danger)))
                .child(Badge::new("reported", format!("Reported {}", ago(group.observed_at, now))).tone(if stale { badge::Tone::Warning } else { badge::Tone::Neutral })),
        )
        .map(|card| if windows.is_empty() { card.child(quiet("The agent named no window, only its state.", cx)) } else { card.child(div().flex().flex_col().gap(px(12.)).children(windows)) })
        .when(!group.credits.is_empty(), |card| card.child(small(format!("Credits: {}", group.credits), cx)))
        .when(session.is_empty() && !group.title.is_empty(), |card| card.child(small(group.title.clone(), cx).truncate()))
        .when(!session.is_empty(), |card| card.child(div().flex().child(ghost("open", open).on_click(move |_, window, cx| go(Go::Session(session.clone()), window, cx)))))
}

fn section(id: &'static str, title: &'static str, about: &'static str, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    div().id((id, 0usize)).role(Role::Region).aria_label(title).flex().flex_col().gap(px(12.)).child(heading(id, title)).child(quiet(about, cx))
}

const WINDOWS: [&str; 5] = ["Requests 5 h", "Requests 7 d", "Tokens 5 h", "Tokens 7 d", "Last used"];

fn figures(requests: [u32; 2], tokens: [u64; 2], last: u64, now: i64, tag: &str) -> impl Iterator<Item = Cell> + use<> {
    let counts = requests.map(|count| Cell::strong(format::count(count.into(), tag)));
    let spent = tokens.map(|tokens| Cell::strong(format::tokens(tokens, tag)));
    counts.into_iter().chain(spent).chain([Cell::quiet(ago(last, now))])
}

fn local(limits: &UsageLimits, now: i64, room: Pixels, cx: &App) -> impl IntoElement + use<> {
    let tag = format::tag(cx);
    let rows = limits.local.iter().map(|row| {
        let agent = Cell { mark: Some(row.provider.clone()), ..Cell::strong(provider_label(&row.provider)) };
        std::iter::once(agent).chain(figures([row.requests_5h, row.requests_7d], [row.tokens_5h, row.tokens_7d], row.last_at, now, &tag)).collect()
    });
    let columns = std::iter::once(column("Agent").left()).chain(WINDOWS.map(column)).collect();
    let about = "What agents run on their own spent here in the last 5 hours and 7 days, from their own history. This is spending, not what is left of a plan.";
    section("usage-local", "Used on this computer", about, cx).child(Table { id: "local", name: "Spending by agent run on its own".into(), columns, rows: rows.collect(), room, highest: None })
}

fn accounts(limits: &UsageLimits, now: i64, room: Pixels, cx: &App) -> impl IntoElement + use<> {
    let tag = format::tag(cx);
    let about = "What each account spent in the 5-hour and 7-day windows the CLI reads limits in. The CLI asks the provider for the remaining allowance when it runs and keeps no percent on disk, so run /usage in \
                 the CLI for it.";
    let section = section("usage-accounts", "Agent CLI accounts", about, cx);
    if limits.accounts.is_empty() {
        return section.child(quiet("No request in the last 7 days was made with a subscription account.", cx));
    }
    let rows = limits.accounts.iter().map(|row| {
        let names = [Cell::strong(provider_label(&row.provider)), Cell { mono: true, ..Cell::quiet(row.account.clone()) }];
        names.into_iter().chain(figures([row.requests_5h, row.requests_7d], [row.tokens_5h, row.tokens_7d], row.last_at, now, &tag)).collect()
    });
    let columns = [column("Provider").left(), column("Account").left()].into_iter().chain(WINDOWS.map(column)).collect();
    section.child(Table { id: "accounts", name: "Account activity by time window".into(), columns, rows: rows.collect(), room, highest: None })
}
