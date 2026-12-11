//! The usage page: tokens, cache reads and cost per model and per day over a span, a fold over the session logs.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::component::chart::BarChart;
use gpui_kit::component::{ActiveTheme as _, Colorize as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Event, Record};
use crate::store::{SessionMeta, Store, now_ms, read_records};
use crate::ui::{self, TEXT, Variant};

/// The spans the page offers, in days.
const SPANS: [(u64, &str); 4] = [(1, "24 h"), (7, "7 d"), (30, "30 d"), (90, "90 d")];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    /// New input tokens, without the cache reads.
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    /// Dollars, from the agents that price their requests.
    pub cost: f64,
    pub turns: u64,
}

impl Totals {
    fn add(&mut self, other: &Totals) {
        self.input += other.input;
        self.output += other.output;
        self.cached += other.cached;
        self.cost += other.cost;
        self.turns += other.turns;
    }

    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cached
    }

    /// The share of read tokens served from the cache.
    fn hit_rate(&self) -> f64 {
        let read = self.input + self.cached;
        if read == 0 { 0. } else { self.cached as f64 / read as f64 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub total: Totals,
    /// Per model, the most tokens first.
    pub models: Vec<(String, Totals)>,
    /// Tokens per local day, oldest first, each day as its date and its local day number.
    pub days: Vec<(String, u64)>,
    /// Per session with use in the span, the most tokens first: its id, title and totals.
    pub sessions: Vec<(String, String, Totals)>,
}

/// Folds the logs into the usage of records at or after `since` (ms). A turn's tokens go to the model its session's
/// model picker showed then; cost comes from the agent's running total, so each rise goes to the model then.
pub fn fold<'a>(logs: impl IntoIterator<Item = (&'a SessionMeta, &'a [Record])>, since: u64) -> Usage {
    let mut models: BTreeMap<String, Totals> = BTreeMap::new();
    let mut days: BTreeMap<i64, (String, u64)> = BTreeMap::new();
    let mut usage = Usage::default();
    for (meta, records) in logs {
        let (mut model, mut paid, mut session) = (String::from("unknown model"), 0., Totals::default());
        for record in records {
            let mut turn = Totals::default();
            match &record.event {
                Event::Config { options } => {
                    if let Some(option) = options.iter().find(|option| option.category == "model") {
                        model = option.choices.iter().find(|choice| choice.value == option.current).map_or(option.current.clone(), |choice| choice.name.clone());
                    }
                    continue;
                }
                Event::Usage { cost: Some(cost), .. } => {
                    // A new agent session, after a switch, counts from zero again.
                    turn.cost = if *cost >= paid { cost - paid } else { *cost };
                    paid = *cost;
                }
                Event::TurnEnd { tokens: Some(tokens), .. } => {
                    turn = Totals { input: tokens.input, output: tokens.output, cached: tokens.cached, cost: 0., turns: 1 };
                }
                _ => continue,
            }
            if record.at < since {
                continue;
            }
            models.entry(model.clone()).or_default().add(&turn);
            session.add(&turn);
            let seconds = record.at / 1000;
            let local = crate::wake::local(seconds);
            let day = (seconds as i64 + local.offset).div_euclid(86_400);
            days.entry(day).or_insert_with(|| (crate::wake::date(seconds), 0)).1 += turn.tokens();
        }
        if session != Totals::default() {
            usage.total.add(&session);
            usage.sessions.push((meta.id.clone(), crate::ui::sidebar::title(meta), session));
        }
    }
    usage.models = models.into_iter().collect();
    usage.models.sort_by_key(|(_, totals)| std::cmp::Reverse(totals.tokens()));
    usage.sessions.sort_by_key(|(_, _, totals)| std::cmp::Reverse(totals.tokens()));
    usage.days = days.into_values().collect();
    usage
}

pub enum UsageEvent {
    Open(String),
    Close,
}

impl EventEmitter<UsageEvent> for UsagePage {}

pub struct UsagePage {
    store: Rc<RefCell<Store>>,
    days: u64,
    usage: Option<Usage>,
    _load: Task<()>,
}

impl UsagePage {
    pub fn new(store: Rc<RefCell<Store>>, cx: &mut Context<UsagePage>) -> UsagePage {
        let mut page = UsagePage { store, days: 7, usage: None, _load: Task::ready(()) };
        page.load(cx);
        page
    }

    /// Reads every session log off the UI thread and folds the span.
    fn load(&mut self, cx: &mut Context<UsagePage>) {
        let store = self.store.borrow();
        let logs: Vec<(SessionMeta, std::path::PathBuf)> = store.sessions().into_iter().map(|meta| (meta.clone(), store.session_log(&meta.id))).collect();
        drop(store);
        let since = now_ms().saturating_sub(self.days * 86_400_000);
        let fold = cx.background_spawn(async move {
            let read: Vec<(SessionMeta, Vec<Record>)> = logs.into_iter().map(|(meta, path)| (meta, read_records(&path))).collect();
            fold(read.iter().map(|(meta, records)| (meta, records.as_slice())), since)
        });
        self._load = cx.spawn(async move |this, cx| {
            let usage = fold.await;
            let _ = this.update(cx, |this, cx| {
                this.usage = Some(usage);
                cx.notify();
            });
        });
    }

    fn set_span(&mut self, days: u64, cx: &mut Context<UsagePage>) {
        self.days = days;
        self.load(cx);
        cx.notify();
    }
}

fn thousands(count: u64) -> String {
    match count {
        count if count >= 1_000_000 => format!("{:.1}M", count as f64 / 1_000_000.),
        count if count >= 1_000 => format!("{:.1}k", count as f64 / 1_000.),
        count => count.to_string(),
    }
}

impl Render for UsagePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<UsagePage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut spans = ui::tabs(cx);
        for (days, label) in SPANS {
            let tab = ui::tab(("usage-span", days as usize), label, self.days == days, cx);
            spans = spans.child(tab.on_click(cx.listener(move |this, _, _, cx| this.set_span(days, cx))));
        }
        let header = h_flex()
            .gap_2()
            .child(div().flex_1().text_lg().font_semibold().child("Usage"))
            .child(spans)
            .child(ui::button("close-usage", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(UsageEvent::Close))));
        let Some(usage) = self.usage.clone() else {
            return v_flex().id("usage-page").size_full().p_4().gap_3().child(header).child(div().text_size(TEXT).text_color(theme.muted_foreground).child("Reading the session logs"));
        };
        let stat = |label: &str, value: String| {
            // @rokartur/ui metric: a text-sm label over a 30 px Geist figure.
            v_flex()
                .flex_1()
                .gap_0p5()
                .child(div().text_sm().text_color(theme.secondary_foreground).child(label.to_string()))
                .child(div().font_family(ui::DISPLAY_FONT).text_3xl().font_medium().child(value))
        };
        let stats = h_flex()
            .id("usage-totals")
            .gap_4()
            .child(stat("Tokens", thousands(usage.total.tokens())))
            .child(stat("Cache hits", format!("{:.0}%", usage.total.hit_rate() * 100.)))
            .child(stat("Cost", format!("${:.2}", usage.total.cost)))
            .child(stat("Turns", usage.total.turns.to_string()));
        // @rokartur/ui bar chart: the accent at 62% over the surface, 76% in dark.
        let accent = theme.progress_bar.mix_oklab(theme.background, if theme.is_dark() { 0.76 } else { 0.62 });
        let chart = BarChart::new(usage.days.clone())
            .id("usage-days")
            .band(|(day, _): &(String, u64)| SharedString::from(day.clone()))
            .value(|(_, tokens): &(String, u64)| *tokens as f64)
            .name("Tokens")
            .fill(move |_, _, _, _| accent)
            .value_axis(true)
            .value_tick_count(3)
            .value_tick_format(|value| thousands(value as u64))
            .accessibility_label("Tokens per day");
        let row = |cells: [String; 5], muted: bool| {
            let mut row = h_flex().gap_2().text_size(TEXT).when(muted, |row| row.text_color(theme.muted_foreground));
            for (at, cell) in cells.into_iter().enumerate() {
                row = row.child(if at == 0 { div().flex_1().min_w_0().truncate().child(cell) } else { div().w_20().text_right().child(cell) });
            }
            row
        };
        let mut models = v_flex().gap_1().child(row(["Model".into(), "Input".into(), "Cache read".into(), "Output".into(), "Cost".into()], true));
        for (model, totals) in &usage.models {
            models = models.child(row([model.clone(), thousands(totals.input), thousands(totals.cached), thousands(totals.output), format!("${:.2}", totals.cost)], false));
        }
        let mut sessions = v_flex().gap_1().child(div().font_semibold().text_size(TEXT).child("Sessions"));
        for (id, title, totals) in usage.sessions.iter().take(20) {
            let id = id.clone();
            sessions = sessions.child(
                h_flex()
                    .id(SharedString::from(format!("usage-session-{id}")))
                    .gap_2()
                    .text_size(TEXT)
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                    .child(div().text_color(theme.muted_foreground).child(format!("{} tokens, ${:.2}", thousands(totals.tokens()), totals.cost)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(UsageEvent::Open(id.clone())))),
            );
        }
        v_flex().id("usage-page").size_full().p_4().gap_4().overflow_y_scroll().child(header).child(stats).child(div().h(px(180.)).child(chart)).child(models).child(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Choice, ConfigOption, Tokens};

    fn config(model: &str) -> Event {
        let choices = ["claude-opus", "gpt-6"].map(|value| Choice { value: value.into(), name: value.to_uppercase(), description: String::new() }).to_vec();
        Event::Config { options: vec![ConfigOption { id: "model".into(), name: "Model".into(), category: "model".into(), current: model.into(), choices, via_mode: false }] }
    }

    fn turn(input: u64, cached: u64, output: u64) -> Event {
        Event::TurnEnd { stop_reason: "end_turn".into(), tokens: Some(Tokens { input, output, cached, total: input + cached + output }) }
    }

    fn cost(cost: f64) -> Event {
        Event::Usage { used: 0, size: 0, cost: Some(cost) }
    }

    /// Three sessions: one on two models, one with a turn before the span, one with no use.
    #[::core::prelude::v1::test]
    fn the_totals_equal_a_hand_count_over_three_session_logs() {
        let day = 86_400_000;
        let now = 100 * day;
        let at = |events: Vec<(u64, Event)>| events.into_iter().enumerate().map(|(seq, (at, event))| Record { seq: seq as u64, at, event }).collect::<Vec<_>>();
        let logs = [
            at(vec![(now - day, config("claude-opus")), (now - day, turn(100, 900, 50)), (now - day, cost(0.5)), (now, config("gpt-6")), (now, turn(10, 0, 5)), (now, cost(0.75))]),
            at(vec![(now - 10 * day, config("gpt-6")), (now - 10 * day, turn(1000, 0, 1000)), (now - 10 * day, cost(2.)), (now, turn(20, 30, 40)), (now, cost(2.25))]),
            at(vec![(now, config("gpt-6")), (now, Event::User { text: "hi".into(), attachments: Vec::new() })]),
        ];
        let metas: Vec<SessionMeta> = (0..3).map(|n| SessionMeta { id: format!("s{n}"), title: format!("Session {n}"), ..SessionMeta::default() }).collect();
        let usage = fold(metas.iter().zip(&logs).map(|(meta, records)| (meta, records.as_slice())), now - 7 * day);
        // By hand: opus 100 + 900 + 50 tokens and $0.50; gpt-6 10 + 5 and $0.25, then 20 + 30 + 40 and $0.25.
        let opus = Totals { input: 100, output: 50, cached: 900, cost: 0.5, turns: 1 };
        let gpt = Totals { input: 30, output: 45, cached: 30, cost: 0.5, turns: 2 };
        assert_eq!(usage.models, [("CLAUDE-OPUS".to_string(), opus), ("GPT-6".to_string(), gpt)]);
        assert_eq!(usage.total, Totals { input: 130, output: 95, cached: 930, cost: 1., turns: 3 });
        assert_eq!(usage.sessions.iter().map(|(id, _, totals)| (id.as_str(), totals.tokens())).collect::<Vec<_>>(), [("s0", 1065), ("s1", 90)]);
        assert_eq!(usage.days.iter().map(|(_, tokens)| *tokens).sum::<u64>(), 1155);
    }
}
