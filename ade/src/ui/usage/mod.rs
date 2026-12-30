//! What the agents used and what it cost: the Usage page (`usage-*.ts*`), and the limits the thread details card and the
//! composer show (`thread-usage-*.ts*`, `chatgpt-plan.tsx`).
//!
//! The page shows what the Agent CLI and the agents run here spent over a window, read from their own journals and logs.
//! Cost and Tokens show the period; Limits shows what agents last reported about their windows. Nothing here is estimated
//! from anything but a record: a request with no price counts its tokens and is shown as unpriced, never as $0.

pub mod access;
mod chart;
mod dialogs;
pub mod format;
mod limits;
pub mod model;
#[cfg(test)]
mod page_tests;
pub mod parts;
pub mod plan;
pub mod quota;
pub mod rows;
mod tables;

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_host::shell::AppHandle;
use ade_host::usage::{CustomPrice, UsageLimits, UsageSessionRow, UsageSummary, UsageSummaryInput};
use gpui_kit::base::{ElementExt as _, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable, KeystrokeEvent, Pixels, Role, SharedString, Subscription, Task, Window, WindowId, div, px};
use jiff::tz::TimeZone;

use self::access::Access;
use self::chart::Chart;
use self::dialogs::{ModelView, segment, share_bar, stat, token_bar};
use self::model::{Aliases, METRICS, Merged, Metric, ModelTotals, Period, Preferences, Prices, ProviderTotals, Shortcut, Span, WINDOWS};
use self::parts::{action, ghost, heading, mark_beside, meter, notes, small};
use self::quota::{Quotas, UsageCredits};
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, any_open};
use crate::ui::kit::empty_state::EmptyState;
use crate::ui::kit::label::Label;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::skeleton::Skeleton;
use crate::ui::kit::tabular;
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::nav::{Go, go};

/// The clock's step; what is shown is read again every second one.
const TICK: Duration = Duration::from_secs(30);
const SUMMARY: &str = "usage/";
const LIMITS: &str = "usage-limits/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Breakdown {
    Model,
    Time,
    Session,
}

const BREAKDOWNS: [Breakdown; 3] = [Breakdown::Model, Breakdown::Time, Breakdown::Session];

/// An answer on the page, and when it was asked for last.
struct Read<T: 'static> {
    key: String,
    held: Held<T>,
    at: Instant,
    _answer: Subscription,
}

impl<T: Send + 'static> Read<T> {
    /// Asks again when the last time is `age` ago.
    fn again(&mut self, age: Duration, cx: &mut App) {
        let now = cx.background_executor().now();
        if now.saturating_duration_since(self.at) >= age && !self.held.read(cx).loading {
            self.at = now;
            self.held.update(cx, |query, cx| query.refetch(cx));
        }
    }
}

/// The figures of the last summary under the providers shown and the prices set.
struct Shown {
    /// Of every provider, shown or not.
    everything: Merged,
    merged: Merged,
    providers: Rc<Vec<String>>,
    periods: Rc<Vec<Period>>,
    /// The largest first, by what the page shows.
    models: Rc<Vec<ModelTotals>>,
    sessions: Rc<Vec<UsageSessionRow>>,
    span: Rc<Span>,
}

/// Page::Usage.
pub struct UsagePage {
    focus: FocusHandle,
    preferences: Preferences,
    prices: Prices,
    aliases: Aliases,
    clock: i64,
    view: Breakdown,
    filtering: bool,
    access: Entity<Access>,
    /// The answers of the last reads.
    signature: String,
    summary: Option<Read<UsageSummary>>,
    limits: Option<Read<UsageLimits>>,
    span: Rc<Span>,
    shown: Option<Shown>,
    quotas: Entity<Quotas>,
    credits: Entity<UsageCredits>,
    /// The page's own, which its layout goes by.
    width: Option<Pixels>,
    window: WindowId,
    _tick: Task<()>,
    _watched: [Subscription; 5],
}

impl UsagePage {
    pub fn new(window: &mut Window, cx: &mut Context<UsagePage>) -> UsagePage {
        let access = cx.new(Access::new);
        let quotas = cx.new(Quotas::new);
        let credits = cx.new(|cx| UsageCredits::new(window, cx));
        let _watched = [
            cx.observe(&access, |page: &mut UsagePage, _, cx| page.ask(cx)),
            cx.observe(&quotas, |_, _, cx| cx.notify()),
            cx.observe(&credits, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |page, window, cx| {
                if window.is_window_active() {
                    // Another window may have answered.
                    query::invalidate(access::KEY, cx);
                    page.read_again(false, cx);
                }
            }),
            cx.observe_keystrokes(UsagePage::key),
        ];
        let _tick = cx.spawn(async move |page, cx| {
            let mut ticks = 0;
            loop {
                cx.background_executor().timer(TICK).await;
                ticks += 1;
                let ticked = page.update(cx, |page, cx| {
                    page.clock = rows::now();
                    page.ask(cx);
                    if ticks % 2 == 0 {
                        page.read_again(true, cx);
                    }
                });
                if ticked.is_err() {
                    return;
                }
            }
        });
        let preferences = Preferences::read(cx);
        let clock = rows::now();
        let mut page = UsagePage {
            focus: cx.focus_handle(),
            span: Rc::new(Span::new(preferences.window_days, clock, TimeZone::system())),
            preferences,
            prices: model::read_prices(cx),
            aliases: model::read_aliases(cx),
            clock,
            view: Breakdown::Model,
            filtering: false,
            access,
            signature: String::new(),
            summary: None,
            limits: None,
            shown: None,
            quotas,
            credits,
            width: None,
            window: window.window_handle().window_id(),
            _tick,
            _watched,
        };
        page.ask(cx);
        page
    }

    fn is_limits(&self) -> bool {
        self.preferences.metric == Metric::Limits
    }

    /// Asks for what the page shows. Nothing is read before the question is answered. An answer that cannot be read
    /// leaves the agents off in the host too, so the page goes on with what needs no consent.
    fn ask(&mut self, cx: &mut Context<UsagePage>) {
        let answers = self.access.read(cx).held.clone();
        let answer = answers.data(cx).cloned();
        let asking = answer.as_ref().is_some_and(|access| !access.locked && !model::unanswered(&access.agents).is_empty());
        let ready = !asking && (answer.is_some() || answers.error(cx).is_some());
        let signature = access::signature(answer.as_deref());
        if signature != self.signature {
            // An agent that was just turned off leaves the screen and memory with its answer.
            (self.signature, self.summary, self.limits, self.shown) = (signature, None, None, None);
            query::invalidate(SUMMARY, cx);
            query::invalidate(LIMITS, cx);
        }
        cx.notify();
        if !ready {
            return;
        }
        if self.is_limits() {
            let key = format!("{LIMITS}{}", self.signature);
            if self.limits.as_ref().is_none_or(|read| read.key != key) {
                let held = query::query(key.clone(), |app: AppHandle| async move { ade_host::usage::usage_limits(app.state()).await }, cx).fresh_for(Duration::from_secs(15), cx);
                query::reopened(&held, cx);
                self.limits = Some(Read { key, _answer: query::watch(&held, cx), held, at: cx.background_executor().now() });
            }
            return;
        }
        // The edges move only when an hour or a local day ends, so a tick leaves the query alone until they do.
        let span = Span::new(self.preferences.window_days, self.clock, TimeZone::system());
        let targets = model::resolve_aliases(&self.aliases);
        let sorted: std::collections::BTreeMap<_, _> = targets.iter().collect();
        let key = format!("{SUMMARY}{} {:?} {} {sorted:?} {:?}", self.signature, (span.edges.first(), span.edges.last()), span.days, self.prices);
        if self.summary.as_ref().is_some_and(|read| read.key == key) {
            return;
        }
        let edges: Vec<u64> = span.edges.iter().map(|edge| *edge as u64).collect();
        let prices: HashMap<String, CustomPrice> =
            self.prices.iter().map(|(model, of)| (model.clone(), CustomPrice { input: of.input, output: of.output, cache_read: of.cache_read, cache_write: of.cache_write })).collect();
        let read = move |app: AppHandle| {
            let input = UsageSummaryInput { edges: edges.clone(), aliases: Some(targets.clone()), prices: Some(prices.clone()) };
            async move { ade_host::usage::usage_summary(app.state(), input).await }
        };
        let held = query::query(key.clone(), read, cx).fresh_for(Duration::from_secs(30), cx);
        query::reopened(&held, cx);
        let _answer = cx.observe(&held, |page: &mut UsagePage, _, cx| page.count(cx));
        self.span = Rc::new(span);
        self.summary = Some(Read { key, held, at: cx.background_executor().now(), _answer });
        self.count(cx);
    }

    /// Makes the figures anew from the summary.
    fn count(&mut self, cx: &mut Context<UsagePage>) {
        cx.notify();
        let Some(summary) = self.summary.as_ref().and_then(|read| read.held.data(cx).cloned()) else {
            self.shown = None;
            return;
        };
        let periods = self.span.periods();
        let everything = model::merge(&summary, periods, &BTreeSet::new(), &self.prices);
        let merged = model::merge(&summary, periods, &self.preferences.hidden_providers, &self.prices);
        let tokens = self.preferences.metric == Metric::Tokens;
        let mut models = merged.models.clone();
        models.sort_by(|a, b| {
            let by_tokens = b.totals.total_tokens.cmp(&a.totals.total_tokens);
            if tokens { by_tokens } else { b.totals.cost_usd.total_cmp(&a.totals.cost_usd).then(by_tokens) }
        });
        self.shown = Some(Shown {
            providers: Rc::new(everything.providers.iter().map(|of| of.provider.clone()).collect()),
            periods: Rc::new(merged.periods.clone()),
            models: Rc::new(models),
            sessions: Rc::new(merged.sessions.clone()),
            span: self.span.clone(),
            everything,
            merged,
        });
    }

    /// Asks again for what is shown, when it is old enough or `now`.
    fn read_again(&mut self, now: bool, cx: &mut App) {
        let after = |seconds| if now { Duration::ZERO } else { Duration::from_secs(seconds) };
        if self.is_limits() {
            if let Some(read) = &mut self.limits {
                read.again(after(15), cx);
            }
        } else if let Some(read) = &mut self.summary {
            read.again(after(30), cx);
        }
    }

    fn busy(&self, cx: &App) -> bool {
        if self.is_limits() { self.limits.as_ref().is_some_and(|read| read.held.read(cx).loading) } else { self.summary.as_ref().is_some_and(|read| read.held.read(cx).loading) }
    }

    fn refresh(&mut self, cx: &mut Context<UsagePage>) {
        if self.busy(cx) {
            return;
        }
        self.clock = rows::now();
        if self.is_limits() {
            query::invalidate(quota::READ, cx);
        }
        // The answers too: another window may have changed them.
        query::invalidate(access::KEY, cx);
        self.ask(cx);
        self.read_again(true, cx);
    }

    fn update(&mut self, cx: &mut Context<UsagePage>, change: impl FnOnce(&mut Preferences)) {
        change(&mut self.preferences);
        self.preferences.save(cx);
        self.ask(cx);
        self.read_again(false, cx);
        self.count(cx);
    }

    /// The page's keys, for a key nobody took in any part of its window but a field or something open.
    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<UsagePage>) {
        let field = event.context_stack.iter().any(|context| ["Input", "Overlay", "Select", "Menu"].iter().any(|name| context.contains(name)));
        if event.action.is_some() || field || self.filtering || window.window_handle().window_id() != self.window || any_open(window, cx) {
            return;
        }
        match model::shortcut(&event.keystroke, self.preferences.window_days, self.preferences.metric) {
            Some(Shortcut::Metric(metric)) => self.update(cx, |preferences| preferences.metric = metric),
            Some(Shortcut::Window(days)) => self.update(cx, |preferences| preferences.window_days = days),
            Some(Shortcut::Refresh) => self.refresh(cx),
            Some(Shortcut::Close) => go(Go::Panes, window, cx),
            None => {}
        }
    }

    fn open_prices(&mut self, initial: Option<String>, window: &mut Window, cx: &mut Context<UsagePage>) {
        let Some(shown) = &self.shown else { return };
        let page = cx.weak_entity();
        let save = move |prices: Prices, aliases: Aliases, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                model::save_aliases(&aliases, cx);
                model::save_prices(&prices, cx);
                (page.aliases, page.prices) = (aliases, prices);
                page.ask(cx);
                page.count(cx);
            });
        };
        dialogs::prices(&shown.everything.models, self.prices.clone(), self.aliases.clone(), initial, save, window, cx);
    }

    fn open_model(&mut self, key: &str, window: &mut Window, cx: &mut Context<UsagePage>) {
        let (page, of) = (cx.entity(), key.to_string());
        let name = self.shown.as_ref().and_then(|shown| shown.models.iter().find(|model| model.key == key)).map(|model| model.model.clone()).unwrap_or_default();
        let dialog = Dialog::new(move |dialog, window, cx| {
            let _ = page.read(cx);
            let view = page.update(cx, |page, cx| page.model(&of, cx));
            match view {
                Some(view) => dialogs::model(view, dialog, window, cx).into_any_element(),
                None => {
                    // It left the page with a change of the period or of the providers shown.
                    let dialog = dialog.clone();
                    window.defer(cx, move |window, cx| dialog.close(window, cx));
                    div().into_any_element()
                }
            }
        });
        dialog.name(name).w(px(704.)).open(window, cx);
    }

    fn model(&self, key: &str, cx: &mut Context<UsagePage>) -> Option<ModelView> {
        let shown = self.shown.as_ref()?;
        let model = shown.models.iter().find(|model| model.key == key)?.clone();
        let summary = self.summary.as_ref()?.held.data(cx)?.clone();
        let chart = Chart {
            id: "model-chart".into(),
            title: format!("{} by {}", model.model, shown.span.unit()).into(),
            periods: Rc::new(model::model_series(&summary, key, shown.span.periods(), &self.prices)),
            providers: shown.providers.clone(),
            tokens: self.preferences.metric == Metric::Tokens,
            span: shown.span.clone(),
        };
        let (page, name) = (cx.weak_entity(), model.model.clone());
        let set_price = move |window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.open_prices(Some(name.clone()), window, cx));
        };
        Some(ModelView { model, chart, set_price: Rc::new(set_price) })
    }

    fn header(&self, width: f32, cx: &mut Context<UsagePage>) -> impl IntoElement + use<> {
        let limits = self.is_limits();
        let (wide, widest) = (width >= 512., width >= 672.);
        let under = if limits { "Limits agents reported".to_string() } else { self.span.label(&format::tag(cx)) };
        let metric = METRICS.iter().position(|(metric, _)| *metric == self.preferences.metric).unwrap_or(0);
        let days = WINDOWS.iter().position(|(days, _)| *days == self.preferences.window_days).unwrap_or(0);
        let period = (!limits).then(|| {
            let choose = cx.listener(|page, at: &usize, _, cx| page.update(cx, |preferences| preferences.window_days = WINDOWS[*at].0));
            pick("Period", "Press [ or ] to change the period", WINDOWS.map(|(_, label)| label), days, wide, choose, cx)
        });
        let choose = cx.listener(|page, at: &usize, _, cx| page.update(cx, |preferences| preferences.metric = METRICS[*at].0));
        let show = pick("Show", "Press 1, 2 or 3 to change the view", METRICS.map(|(_, label)| label), metric, wide, choose, cx);
        let filter = self.shown.as_ref().filter(|shown| !limits && !shown.everything.providers.is_empty()).map(|shown| self.filter(shown, widest, cx));
        let prices = (!limits && self.shown.is_some()).then(|| ghost("prices", "Model prices").on_click(cx.listener(|page, _, window, cx| page.open_prices(None, window, cx))));
        let access = self.access.read(cx).held.data(cx).is_some().then(|| access::button(widest));
        let refresh = Button::new("refresh")
            .variant(Variant::Secondary)
            .size_of(Size::Sm)
            .name("Refresh")
            .tooltip("Refresh")
            .tip_keys(Keys::Pressed("r".into()))
            .loading(self.busy(cx))
            .icon("refresh-cw", 16.)
            .when(widest, |button| button.child("Refresh"))
            .on_click(cx.listener(|page, _, _, cx| page.refresh(cx)));
        let done = Button::new("done")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .name("Done")
            .tooltip("Done")
            .tip_keys(Keys::Pressed("escape".into()))
            .icon("x", 16.)
            .on_click(|_, window, cx| go(Go::Panes, window, cx));
        let title = div()
            .flex_1()
            .min_w(px(120.))
            .child(text(div(), 500, 14., 20.).id("title").role(Role::Heading).aria_level(1).aria_label("Usage").truncate().child("Usage"))
            .child(small(under, cx).truncate());
        let controls = div().flex().flex_wrap().items_center().gap(px(8.)).children(filter).children(period).child(show).children(prices).children(access).child(refresh);
        div()
            .flex()
            .flex_none()
            .min_h(px(48.))
            .gap(px(8.))
            .border_b_1()
            .border_color(look(cx).border)
            .py(px(5.))
            .pl(px(20.))
            .pr(px(8.))
            .child(div().flex().flex_1().min_w_0().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).child(title).child(controls))
            .child(div().flex().flex_none().h(px(37.)).items_center().child(done))
    }

    fn filter(&self, shown: &Shown, wide: bool, cx: &mut Context<UsagePage>) -> impl IntoElement + use<> {
        let hidden = self.preferences.hidden_providers.clone();
        let (all, tokens) = (shown.everything.providers.clone(), self.preferences.metric == Metric::Tokens);
        let count = all.iter().filter(|of| !hidden.contains(&of.provider)).count();
        let name = format!("Providers, {count} of {} shown", all.len());
        let label = if count == all.len() { "Providers".to_string() } else { format!("{count} of {}", all.len()) };
        let page = cx.entity();
        let turned = cx.listener(|page, open: &bool, _, cx| {
            page.filtering = *open;
            cx.notify();
        });
        Popover::new("providers")
            .name("Providers")
            .open(self.filtering)
            .on_change(move |open, window, cx| turned(&open, window, cx))
            .trigger(move |trigger| {
                Button::new("filter")
                    .variant(Variant::Secondary)
                    .size_of(Size::Sm)
                    .name(name)
                    .tooltip("Choose the providers shown")
                    .icon("funnel", 16.)
                    .when(wide, |button| button.child(label))
                    .track_focus(&trigger.focus)
            })
            .content(move |_, _, cx| {
                let tag = format::tag(cx);
                let rows: Vec<_> = all
                    .iter()
                    .map(|of| {
                        let (page, provider) = (page.clone(), of.provider.clone());
                        let figure = if tokens { format!("{} tokens", format::tokens(of.totals.total_tokens, &tag)) } else { format::usd(of.totals.cost_usd, &tag) };
                        Checkbox::new(SharedString::from(of.provider.clone()), !hidden.contains(&of.provider)).label(model::provider_label(&of.provider)).description(figure).on_change(
                            move |on, _, cx| {
                                page.update(cx, |page, cx| {
                                    page.update(cx, |preferences| {
                                        if on {
                                            preferences.hidden_providers.remove(&provider)
                                        } else {
                                            preferences.hidden_providers.insert(provider.clone())
                                        };
                                    })
                                })
                            },
                        )
                    })
                    .collect();
                let reset = (!hidden.is_empty()).then(|| ghost("all", "Show all").on_click(move |_, _, cx| page.update(cx, |page, cx| page.show_all(cx))));
                div().flex().flex_col().gap(px(10.)).child(small("Providers shown in totals, charts and tables", cx)).children(rows).children(reset)
            })
    }

    fn show_all(&mut self, cx: &mut Context<UsagePage>) {
        self.update(cx, |preferences| preferences.hidden_providers.clear());
    }

    fn retry(&self, cx: &mut Context<UsagePage>) -> Button {
        action("retry", "Retry").on_click(cx.listener(|page, _, _, cx| page.refresh(cx)))
    }

    /// Over what was read before, when `kept`.
    fn failure(&self, message: String, kept: bool, cx: &mut Context<UsagePage>) -> Alert {
        let (title, message) = if kept { ("Showing the last read", format!("{message} The figures below are from the last successful read.")) } else { ("Could not read", message) };
        Alert::new("failure", Tone::Warning).role(Role::Alert).title(title).description(message).child(self.retry(cx))
    }

    fn unreadable(&self, message: String, cx: &mut Context<UsagePage>) -> AnyElement {
        EmptyState::new("unreadable", "Usage could not be read").icon(icon("triangle-alert", 16.)).description(message).child(div().flex().justify_center().child(self.retry(cx))).into_any_element()
    }

    /// What is under the header, in parts the page puts apart.
    fn content(&mut self, width: f32, room: Pixels, window: &mut Window, cx: &mut Context<UsagePage>) -> Vec<AnyElement> {
        let mut parts: Vec<AnyElement> = Vec::new();
        let held = self.access.read(cx).held.clone();
        let (answer, unread) = (held.data(cx).cloned(), held.error(cx).cloned());
        if let Some(error) = &unread {
            parts.push(self.failure(format!("Usage access could not be read. {}", model::access_failure(error)), false, cx).into_any_element());
        }
        if answer.is_none() && unread.is_none() {
            parts.push(Skeleton::new("loading-access").lines(4).label("Loading usage access").into_any_element());
            return parts;
        }
        if let Some(answer) = &answer {
            let asking = if answer.locked { Vec::new() } else { model::unanswered(&answer.agents) };
            if !asking.is_empty() {
                let message = answer.notice.clone();
                parts.push(self.access.update(cx, |access, cx| access.question(asking, message, window, cx).into_any_element()));
                return parts;
            }
            parts.extend(answer.notice.clone().map(|message| access::notice(message).into_any_element()));
        }
        if self.is_limits() {
            if !self.quotas.read(cx).is_empty(cx) {
                parts.push(self.quotas.clone().into_any_element());
            }
            if !self.credits.read(cx).is_empty(cx) {
                parts.push(self.credits.clone().into_any_element());
            }
            let read = self.limits.as_ref().map(|read| (read.held.data(cx).cloned(), read.held.error(cx).cloned()));
            let (data, error) = read.unwrap_or_default();
            let error = error.map(|error| model::failure(&error, "limits"));
            match (data, error) {
                (Some(data), error) => {
                    parts.extend(error.map(|error| self.failure(error, true, cx).into_any_element()));
                    parts.push(limits::view(&data, self.clock, room, window, cx).into_any_element());
                }
                (None, Some(error)) => parts.push(self.unreadable(error, cx)),
                (None, None) => parts.push(Skeleton::new("loading-limits").lines(6).label("Loading limits").into_any_element()),
            }
            return parts;
        }
        let read = self.summary.as_ref().map(|read| (read.held.data(cx).cloned(), read.held.error(cx).cloned()));
        let (data, error) = read.unwrap_or_default();
        let error = error.map(|error| model::failure(&error, "usage"));
        match (data.filter(|_| self.shown.is_some()), error) {
            (Some(data), error) => {
                parts.extend(error.map(|error| self.failure(error, true, cx).into_any_element()));
                parts.push(self.overview(&data, width, room, window, cx));
            }
            (None, Some(error)) => parts.push(self.unreadable(error, cx)),
            (None, None) => parts.push(Skeleton::new("loading-usage").lines(6).label("Loading usage").into_any_element()),
        }
        parts
    }

    fn overview(&self, summary: &UsageSummary, width: f32, room: Pixels, window: &mut Window, cx: &mut Context<UsagePage>) -> AnyElement {
        let Some(shown) = &self.shown else { return div().into_any_element() };
        let lines = notes("About these figures", &model::source_notes(summary), cx);
        let empty = shown.everything.totals.records == 0;
        if empty || shown.merged.providers.is_empty() {
            let filtered = !empty && !self.preferences.hidden_providers.is_empty();
            let (title, about) = if filtered {
                ("Every provider is hidden", "Show a provider to see its usage again.")
            } else {
                ("No usage in this period", "Requests from Agent and from sessions run here appear once an agent replies.")
            };
            let all = filtered.then(|| div().flex().justify_center().child(action("all", "Show all providers").on_click(cx.listener(|page, _, _, cx| page.show_all(cx)))));
            return div().flex().flex_col().gap(px(16.)).child(EmptyState::new("nothing", title).icon(icon("chart-pie", 16.)).description(about).children(all)).children(lines).into_any_element();
        }
        let tag = format::tag(cx);
        let tokens = self.preferences.metric == Metric::Tokens;
        let (merged, totals) = (&shown.merged, &shown.merged.totals);
        let chart = Chart {
            id: "chart".into(),
            title: format!("{} per {}", if tokens { "Tokens" } else { "Cost" }, shown.span.unit()).into(),
            periods: shown.periods.clone(),
            providers: shown.providers.clone(),
            tokens,
            span: shown.span.clone(),
        };
        let summary = self.totals(shown, tokens, window, cx);
        let top = if width >= 768. {
            div().flex().gap(px(24.)).child(div().flex_none().w(px(288.)).child(summary)).child(div().flex_1().min_w_0().child(chart))
        } else {
            div().flex().flex_col().gap(px(24.)).child(summary).child(chart)
        };
        let of = &totals.tokens;
        let figures = [
            ("Input", format::tokens(of.uncached_input, &tag)),
            ("Cached input", format::tokens(of.cached_input, &tag)),
            ("Cache writes", format::tokens(of.cache_creation, &tag)),
            ("Output", format::tokens(of.output, &tag)),
            ("Cache savings", totals.savings_usd.map_or("Unavailable".into(), |savings| format::usd(savings, &tag))),
        ];
        let columns = if width >= 768. {
            5
        } else if width >= 576. {
            3
        } else {
            2
        };
        let shares = if tokens {
            token_bar("tokens", of, cx)
        } else {
            let priced = merged.providers.iter().filter(|of| of.totals.cost_usd > 0.);
            let segments = priced.map(|of| segment(&of.provider, model::provider_label(&of.provider), of.totals.cost_usd, parts::color(&of.provider, &shown.providers, cx))).collect();
            share_bar("shares", "Share of priced spending", segments, true, cx)
        };
        let border = look(cx).border;
        div()
            .flex()
            .flex_col()
            .gap(px(32.))
            .child(top)
            .child(
                div()
                    .id("totals")
                    .role(Role::List)
                    .aria_label("Totals")
                    .data("tag", "dl")
                    .grid()
                    .grid_cols(columns)
                    .gap_x(px(24.))
                    .gap_y(px(16.))
                    .border_y_1()
                    .border_color(border)
                    .py(px(16.))
                    .children(figures.map(|(label, value)| stat(label, value, cx))),
            )
            .child(shares)
            .child(self.breakdown(shown, tokens, room, window, cx))
            .children(lines)
            .into_any_element()
    }

    /// The figure of the page, what has no price, and each provider's part.
    fn totals(&self, shown: &Shown, tokens: bool, window: &mut Window, cx: &mut Context<UsagePage>) -> impl IntoElement + use<> {
        let tag = format::tag(cx);
        let (merged, totals) = (&shown.merged, &shown.merged.totals);
        let big = if tokens {
            format::tokens(totals.total_tokens, &tag)
        } else if totals.unpriced_records > 0 && totals.unpriced_records == totals.records {
            "Unpriced".into()
        } else {
            format!("{}{}", if totals.unpriced_records > 0 { "≥ " } else { "" }, format::usd(totals.cost_usd, &tag))
        };
        let (title, name) = if tokens { ("Tokens", "Tokens") } else { ("Cost, API estimate", "Cost") };
        let sessions =
            format!("{}{} {}", format::count(merged.sessions_total as f64, &tag), if merged.sessions_exact { "" } else { "+" }, if merged.sessions_total == 1 { "session" } else { "sessions" });
        let under = format!("{sessions} · {} requests", format::count(totals.records.into(), &tag));
        let missing = (totals.unpriced_records > 0).then(|| {
            let line = format!("{} tokens ({}) have no price, so their cost is unknown, not zero.", format::tokens(totals.unpriced_tokens, &tag), format::share(merged.unpriced_share, &tag));
            let (border, back) = (look(cx).border, fade(look(cx).surface_muted, 0.4));
            let set = ghost("set-price", "Set a price").on_click(cx.listener(|page, _, window, cx| page.open_prices(None, window, cx)));
            small("", cx).flex().flex_col().items_start().gap(px(6.)).p(px(10.)).rounded(radius::MD).border_1().border_color(border).bg(back).child(div().w_full().child(line)).child(set)
        });
        let rows: Vec<_> = merged.providers.iter().map(|of| provider_row(of, tokens, &shown.providers, &tag, window, cx)).collect();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(small(title, cx))
                    .child(text(div(), 400, 30., 36.).id("big").role(Role::Paragraph).aria_label(format!("{name} {big}")).font_features(tabular()).child(Label::new(big).tracking(-0.025)))
                    .child(small(under, cx)),
            )
            .children(missing)
            .child(div().id("by-provider").role(Role::List).aria_label(format!("{name} by provider")).flex().flex_col().gap(px(10.)).children(rows))
    }

    fn breakdown(&self, shown: &Shown, tokens: bool, room: Pixels, window: &mut Window, cx: &mut Context<UsagePage>) -> impl IntoElement + use<> {
        let at = BREAKDOWNS.iter().position(|view| *view == self.view).unwrap_or(0);
        let choose = cx.listener(|page, at: &usize, _, cx| {
            page.view = BREAKDOWNS[*at];
            cx.notify();
        });
        let idle = look(cx).text_secondary;
        let control = SegmentedControl::new("breakdown", "Break down by", ["Model", if shown.span.hourly { "Hour" } else { "Day" }, "Session"], at)
            .idle(idle)
            .on_choose(move |at, window, cx| choose(&at, window, cx));
        let table = match self.view {
            Breakdown::Model => {
                let open = cx.listener(|page, key: &str, window, cx| page.open_model(key, window, cx));
                tables::models(shown.models.clone(), tokens, shown.providers.clone(), Rc::new(open), window, cx).into_any_element()
            }
            Breakdown::Time => tables::time(&shown.periods, &shown.providers, &shown.span, room, cx).into_any_element(),
            Breakdown::Session => {
                let open = |id: &str, window: &mut Window, cx: &mut App| go(Go::Session(id.into()), window, cx);
                tables::sessions(shown.sessions.clone(), self.clock, Rc::new(open), window, cx).into_any_element()
            }
        };
        let merged = &shown.merged;
        let capped = self.view == Breakdown::Session && (merged.sessions_total > merged.sessions.len() || !merged.sessions_exact);
        let below = capped.then(|| {
            let tag = format::tag(cx);
            let count = |count: usize| format::count(count as f64, &tag);
            let of = if merged.sessions_exact { count(merged.sessions_total) } else { format!("at least {}", count(merged.sessions_total)) };
            small(format!("Showing {} of {of} sessions, the largest first.", count(merged.sessions.len())), cx)
        });
        let title = div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).child(heading("usage-breakdown", "Breakdown")).child(control);
        div().id("breakdown-section").role(Role::Region).aria_label("Breakdown").flex().flex_col().gap(px(12.)).child(title).child(table).children(below)
    }
}

/// One of a few, all in sight where there is room and in a list where there is not. The keys that change it are its tip.
fn pick<const N: usize>(
    name: &'static str,
    keys: &'static str,
    options: [&'static str; N],
    chosen: usize,
    wide: bool,
    choose: impl Fn(&usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    if wide {
        let control = SegmentedControl::new(name, name, options, chosen).idle(look(cx).text_secondary).tint(fade(look(cx).foreground, 0.09)).on_choose(move |at, window, cx| choose(&at, window, cx));
        return Tooltip::text(keys).on(div().id((name, 0usize)).relative().child(control)).into_any_element();
    }
    let choices = options.iter().map(|label| Choice::new(*label, *label));
    let change = move |label: &SharedString, window: &mut Window, cx: &mut App| {
        if let Some(at) = options.iter().position(|option| *option == label.as_ref()) {
            choose(&at, window, cx);
        }
    };
    Select::new(name, name, options[chosen]).options(choices).on_change(change).w_auto().gap(px(4.)).px(px(8.)).into_any_element()
}

fn provider_row(of: &ProviderTotals, tokens: bool, providers: &[String], tag: &str, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let share = if tokens { of.token_share } else { of.cost_share };
    let unpriced = !tokens && of.totals.unpriced_records > 0 && of.totals.unpriced_records == of.totals.records;
    let figure = if tokens {
        format::tokens(of.totals.total_tokens, tag)
    } else if unpriced {
        "Unpriced".into()
    } else {
        format!("{}{}", if of.totals.unpriced_records > 0 { "≥ " } else { "" }, format::usd(of.totals.cost_usd, tag))
    };
    let width = if share > 0. { share.max(0.02) } else { 0. };
    let bar = meter(SharedString::from(of.provider.clone()), width, 6., parts::color(&of.provider, providers, cx), window, cx);
    let row = text(div(), 400, 14., 20.)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(mark_beside(&of.provider, 16., cx))
        .child(div().flex_1().min_w_0().truncate().child(model::provider_label(&of.provider)))
        .child(div().flex_none().font_features(tabular()).child(figure));
    let percent = if unpriced { String::new() } else { format::share(share, tag) };
    let below = div().flex().items_center().gap(px(8.)).child(bar.flex_1()).child(small(percent, cx).flex_none().w(px(40.)).text_right().font_features(tabular()));
    div().id(SharedString::from(of.provider.clone())).role(Role::ListItem).flex().flex_col().gap(px(4.)).child(row).child(below)
}

impl Focusable for UsagePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UsagePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<UsagePage>) -> impl IntoElement {
        let width = f32::from(self.width.unwrap_or(window.viewport_size().width));
        let padding = if width >= 672. { 32. } else { 16. };
        let room = px(width.min(1024.) - 2. * padding);
        let header = self.header(width, cx);
        let content = self.content(width, room, window, cx);
        let page = cx.entity();
        let column = div().flex().flex_col().gap(px(24.)).w_full().max_w(px(1024.)).mx_auto().px(px(padding)).py(px(20.)).children(content);
        div()
            .id("usage")
            .role(Role::Region)
            .aria_label("Usage")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_prepaint(move |bounds, window, cx| {
                page.update(cx, |page, cx| {
                    if page.width != Some(bounds.size.width) {
                        window.draw_again();
                        page.width = Some(bounds.size.width);
                        cx.notify();
                    }
                })
            })
            .child(header)
            .child(ScrollArea::plain("usage-scroll", ScrollbarAxis::Vertical).flex_1().child(column))
    }
}
