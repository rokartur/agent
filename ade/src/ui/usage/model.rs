//! The Usage page's logic without a view: the window and its bucket edges in the user's zone, the merge of the host's
//! summary, prices the user set, limit states, texts and the stored preferences. The host is the only source of
//! numbers; nothing here fills a gap with a guess.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ade_host::usage::{
    UsageAccessAgent, UsageAccessChoice, UsageAccessState, UsageAgent, UsageBucket, UsageLimitGroup, UsageLimitWindow, UsagePricingStatus, UsageSessionRow, UsageSource, UsageStatus, UsageSummary,
    UsageTokens,
};
use gpui_kit::App;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};
use serde::{Deserialize, Serialize};

use super::format;
use crate::storage;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Metric {
    Cost,
    Tokens,
    Limits,
}

pub const METRICS: [(Metric, &str); 3] = [(Metric::Cost, "Cost"), (Metric::Tokens, "Tokens"), (Metric::Limits, "Limits")];
/// The periods in days.
pub const WINDOWS: [(u16, &str); 4] = [(1, "Past 24h"), (7, "7 days"), (30, "30 days"), (90, "90 days")];

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub days: u16,
    pub hourly: bool,
    pub zone: TimeZone,
    /// Bucket edges in epoch milliseconds, ascending: bucket `i` is `[edges[i], edges[i + 1])`.
    pub edges: Vec<i64>,
}

impl Span {
    /// The past 24 hours as 24 hourly buckets ending at the next hour; else local days ending with today.
    pub fn new(days: u16, now: i64, zone: TimeZone) -> Span {
        let at = Timestamp::from_millisecond(now).unwrap_or_default();
        if days == 1 {
            let offset = i64::from(zone.to_offset(at).seconds()) * 1000;
            // Whole hours of the zone's wall clock; a zone on a half hour keeps its half hour.
            let end = (now + offset).div_euclid(HOUR) * HOUR + HOUR - offset;
            return Span { days, hourly: true, zone, edges: (0..=24).map(|hour| end - (24 - hour) * HOUR).collect() };
        }
        let today: Date = at.to_zoned(zone.clone()).date();
        let mut edges: Vec<i64> = Vec::new();
        for back in (-1..i64::from(days)).rev() {
            let Ok(start) = today.saturating_sub(back.days()).to_zoned(zone.clone()) else { continue };
            let edge = start.timestamp().as_millisecond();
            // A zone that skipped a whole day would repeat an edge: edges rise strictly.
            if edges.last().is_none_or(|last| edge > *last) {
                edges.push(edge);
            }
        }
        Span { days, hourly: false, zone, edges }
    }

    pub fn periods(&self) -> usize {
        self.edges.len() - 1
    }

    /// "hour" or "day".
    pub fn unit(&self) -> &'static str {
        if self.hourly { "hour" } else { "day" }
    }

    pub fn label(&self, tag: &str) -> String {
        let write = if self.hourly { format::hour_of_day } else { format::day };
        let last = self.edges[self.periods()] - i64::from(!self.hourly);
        format!("{} to {}", write(self.edges[0], &self.zone, tag), write(last, &self.zone, tag))
    }

    /// The weekday and date of a day, the hour of an hour.
    pub fn bucket(&self, index: usize, tag: &str) -> String {
        if self.hourly { format::hour_of_day(self.edges[index], &self.zone, tag) } else { format::weekday(self.edges[index], &self.zone, tag) }
    }

    /// The short label under a bar.
    pub fn tick(&self, index: usize, tag: &str) -> String {
        if self.hourly { format::hour_alone(self.edges[index], &self.zone, tag) } else { format::numeric(self.edges[index], &self.zone, tag) }
    }
}

// Totals and the merge of a summary.

/// Dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

impl Rates {
    fn valid(&self) -> bool {
        [self.input, self.output, self.cache_read, self.cache_write].iter().all(|rate| (0.0..=100_000.).contains(rate))
    }
}

pub type Prices = BTreeMap<String, Rates>;
pub type Aliases = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub tokens: UsageTokens,
    pub total_tokens: u64,
    /// The known cost: billed by the provider, priced from the catalog, or from a price set here.
    pub cost_usd: f64,
    pub savings_usd: Option<f64>,
    pub records: u32,
    /// Requests with no cost from any source: their tokens count, their cost is unknown.
    pub unpriced_records: u32,
    pub unpriced_tokens: u64,
    pub custom_records: u32,
}

impl Default for Totals {
    fn default() -> Totals {
        Totals { tokens: UsageTokens::default(), total_tokens: 0, cost_usd: 0., savings_usd: Some(0.), records: 0, unpriced_records: 0, unpriced_tokens: 0, custom_records: 0 }
    }
}

impl Totals {
    fn add(&mut self, bucket: &UsageBucket, price: Option<&Rates>) {
        let of = &bucket.tokens;
        self.tokens.uncached_input += of.uncached_input;
        self.tokens.cached_input += of.cached_input;
        self.tokens.cache_creation += of.cache_creation;
        self.tokens.output += of.output;
        self.total_tokens += sum(of);
        self.cost_usd += cost(bucket, price);
        let savings = bucket.cache_savings_usd.or_else(|| price.map(|price| of.cached_input as f64 * (price.input - price.cache_read).max(0.) / 1e6));
        self.savings_usd = self.savings_usd.zip(savings).map(|(all, more)| all + more);
        self.records += bucket.records;
        self.custom_records += bucket.custom_records;
        // A price the user set covers only what no source priced.
        if bucket.unpriced_records > 0 && price.is_some() {
            self.custom_records += bucket.unpriced_records;
        } else {
            self.unpriced_records += bucket.unpriced_records;
            self.unpriced_tokens += sum(&bucket.unpriced_tokens);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderTotals {
    pub totals: Totals,
    pub provider: String,
    pub cost_share: f64,
    pub token_share: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelTotals {
    pub totals: Totals,
    pub key: String,
    pub provider: String,
    pub model: String,
    /// No request of this model has a cost.
    pub cost_unknown: bool,
    /// Some requests have no cost: the figure is a floor.
    pub cost_partial: bool,
    pub cost_share: Option<f64>,
    pub token_share: f64,
    pub cache_hit_rate: Option<f64>,
    pub cost_per_million: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amount {
    pub cost_usd: f64,
    pub total_tokens: u64,
}

impl Amount {
    fn add(&mut self, cost: f64, tokens: u64) {
        self.cost_usd += cost;
        self.total_tokens += tokens;
    }

    pub fn of(&self, tokens: bool) -> f64 {
        if tokens { self.total_tokens as f64 } else { self.cost_usd }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Period {
    pub all: Amount,
    pub by_provider: BTreeMap<String, Amount>,
}

#[derive(Clone, Debug)]
pub struct Merged {
    pub totals: Totals,
    pub providers: Vec<ProviderTotals>,
    pub models: Vec<ModelTotals>,
    pub periods: Vec<Period>,
    pub sessions: Vec<UsageSessionRow>,
    pub sessions_total: usize,
    /// Rows are capped, so a count under a provider filter may be a floor.
    pub sessions_exact: bool,
    pub unpriced_share: f64,
}

pub fn sum(tokens: &UsageTokens) -> u64 {
    tokens.uncached_input + tokens.cached_input + tokens.cache_creation + tokens.output
}

/// The cost of `tokens` at a user's price.
fn at_price(tokens: &UsageTokens, rates: &Rates) -> f64 {
    (tokens.uncached_input as f64 * rates.input + tokens.cached_input as f64 * rates.cache_read + tokens.cache_creation as f64 * rates.cache_write + tokens.output as f64 * rates.output) / 1e6
}

fn cost(bucket: &UsageBucket, price: Option<&Rates>) -> f64 {
    bucket.cost_usd + price.filter(|_| bucket.unpriced_records > 0).map_or(0., |price| at_price(&bucket.unpriced_tokens, price))
}

fn ratio(part: f64, whole: f64) -> f64 {
    if whole > 0. { part / whole } else { 0. }
}

pub fn merge(summary: &UsageSummary, periods: usize, hidden: &BTreeSet<String>, prices: &Prices) -> Merged {
    let mut totals = Totals::default();
    let mut by_provider: BTreeMap<&str, Totals> = BTreeMap::new();
    let mut by_model: BTreeMap<(&str, &str), Totals> = BTreeMap::new();
    let mut models_order: Vec<(&str, &str)> = Vec::new();
    let mut rows = vec![Period::default(); periods];
    for bucket in summary.buckets.iter().filter(|bucket| !hidden.contains(&bucket.provider) && (bucket.index as usize) < periods) {
        let price = prices.get(&bucket.model);
        totals.add(bucket, price);
        by_provider.entry(&bucket.provider).or_default().add(bucket, price);
        let key = (bucket.provider.as_str(), bucket.model.as_str());
        by_model
            .entry(key)
            .or_insert_with(|| {
                models_order.push(key);
                Totals::default()
            })
            .add(bucket, price);
        let (cost, tokens) = (cost(bucket, price), sum(&bucket.tokens));
        let period = &mut rows[bucket.index as usize];
        period.all.add(cost, tokens);
        period.by_provider.entry(bucket.provider.clone()).or_default().add(cost, tokens);
    }
    let sessions: Vec<UsageSessionRow> = summary.sessions.iter().filter(|row| hidden.is_empty() || row.providers.iter().any(|name| !hidden.contains(name))).cloned().collect();
    let mut providers: Vec<ProviderTotals> = by_provider
        .into_iter()
        .filter(|(_, of)| of.total_tokens > 0 || of.cost_usd > 0.)
        .map(|(provider, of)| ProviderTotals {
            provider: provider.into(),
            cost_share: ratio(of.cost_usd, totals.cost_usd),
            token_share: ratio(of.total_tokens as f64, totals.total_tokens as f64),
            totals: of,
        })
        .collect();
    providers.sort_by_key(|of| rank(&of.provider));
    let models = models_order
        .into_iter()
        .map(|(provider, model)| {
            let of = by_model.remove(&(provider, model)).unwrap_or_default();
            let input = of.tokens.uncached_input + of.tokens.cached_input + of.tokens.cache_creation;
            let priced = of.total_tokens.saturating_sub(of.unpriced_tokens);
            let unknown = of.records > 0 && of.unpriced_records == of.records;
            ModelTotals {
                key: format!("{provider}:{model}"),
                provider: provider.into(),
                model: model.into(),
                cost_unknown: unknown,
                cost_partial: !unknown && of.unpriced_records > 0,
                cost_share: (!unknown && totals.cost_usd > 0.).then(|| of.cost_usd / totals.cost_usd),
                token_share: ratio(of.total_tokens as f64, totals.total_tokens as f64),
                cache_hit_rate: (input > 0).then(|| of.tokens.cached_input as f64 / input as f64),
                cost_per_million: (priced > 0 && !unknown).then(|| of.cost_usd / priced as f64 * 1e6),
                totals: of,
            }
        })
        .collect();
    Merged {
        sessions_total: if hidden.is_empty() { summary.sessions_total as usize } else { sessions.len() },
        sessions_exact: hidden.is_empty() || summary.sessions_total as usize <= summary.sessions.len(),
        unpriced_share: ratio(totals.unpriced_tokens as f64, totals.total_tokens as f64),
        totals,
        providers,
        models,
        periods: rows,
        sessions,
    }
}

/// One model's cost and tokens per period, for its dialog.
pub fn model_series(summary: &UsageSummary, key: &str, periods: usize, prices: &Prices) -> Vec<Period> {
    let mut series = vec![Period::default(); periods];
    for bucket in summary.buckets.iter().filter(|bucket| (bucket.index as usize) < periods && format!("{}:{}", bucket.provider, bucket.model) == key) {
        let (cost, tokens) = (cost(bucket, prices.get(&bucket.model)), sum(&bucket.tokens));
        let period = &mut series[bucket.index as usize];
        period.all.add(cost, tokens);
        period.by_provider.entry(bucket.provider.clone()).or_default().add(cost, tokens);
    }
    series
}

/// The top of a chart's scale: 1, 2, 2.5 or 5 times a power of ten that holds `value`.
pub fn nice_max(value: f64) -> f64 {
    if value.is_nan() || value <= 0. || value.is_infinite() {
        return 1.;
    }
    let power = 10f64.powf(value.log10().floor());
    [1., 2., 2.5, 5., 10.].into_iter().find(|step| step * power >= value).unwrap_or(10.) * power
}

// Providers.

const KNOWN: [(&str, &str); 9] = [
    ("anthropic", "Claude"),
    ("openai-codex", "ChatGPT"),
    ("codex", "Codex"),
    ("openrouter", "OpenRouter"),
    ("xai", "xAI"),
    ("usagefleet", "Usage fleet"),
    ("google", "Google"),
    ("copilot", "GitHub Copilot"),
    ("agent", "Agent"),
];

/// The provider's id as a person reads it. An id this build has never seen is shown as it is, never renamed.
pub fn provider_label(id: &str) -> String {
    if let Some((_, label)) = KNOWN.iter().find(|(known, _)| *known == id) {
        return label.to_string();
    }
    let mut letters = id.chars();
    match letters.next() {
        None => "Unrecorded provider".into(),
        _ if id == "unknown" => "Unrecorded provider".into(),
        _ if id.starts_with("claude") => "Claude Code".into(),
        Some(first) => first.to_uppercase().chain(letters).collect(),
    }
}

fn rank(id: &str) -> (usize, String) {
    (KNOWN.iter().position(|(known, _)| *known == id).unwrap_or(KNOWN.len()), id.into())
}

/// A provider's color, 0 to 7, by its place among all shown, so that colors stay when the window moves.
pub fn slot(id: &str, all: &[String]) -> usize {
    let mut ordered: Vec<&String> = all.iter().collect();
    ordered.sort_by_key(|id| rank(id));
    ordered.iter().position(|other| *other == id).unwrap_or(0) % 8
}

// Texts.

/// "in 2h 13m", "in 3d 4h", "now".
pub fn resets_in(at: i64, now: i64) -> String {
    match (at - now).div_euclid(60_000) {
        ..=0 => "now".into(),
        minutes @ 1440.. => format!("in {}d {}h", minutes / 1440, minutes % 1440 / 60),
        minutes @ 60.. => format!("in {}h {}m", minutes / 60, minutes % 60),
        minutes => format!("in {minutes}m"),
    }
}

pub fn ago(at: u64, now: i64) -> String {
    match (now - at as i64).div_euclid(60_000) {
        ..=0 => "just now".into(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes @ 60..1440 => format!("{} h ago", minutes / 60),
        minutes => format!("{} d ago", minutes / 1440),
    }
}

/// One line for each source that is not fully read, and for a missing price catalog.
pub fn source_notes(summary: &UsageSummary) -> Vec<String> {
    let mut notes = Vec::new();
    for source in &summary.sources {
        // An agent that is off gets one line for all of them, below. A missing source is news only when it is the CLI's:
        // no sessions yet in Agent just means nothing to count.
        let quiet = matches!(source.status, UsageStatus::Ok | UsageStatus::Off) || (source.status == UsageStatus::Missing && source.kind != "agent_cli");
        notes.extend(source.message.clone().filter(|message| !quiet && !message.is_empty()));
    }
    notes.extend(off_note(&summary.sources));
    if summary.pricing.status == UsagePricingStatus::Unavailable {
        notes.push("No model price catalog was found, so costs show only what providers billed. Run the Agent CLI once to download prices.".into());
    }
    notes
}

/// One line that names every agent whose own history was not opened, and where to change it.
fn off_note(sources: &[UsageSource]) -> Option<String> {
    let names: Vec<&str> = sources
        .iter()
        .filter(|source| source.status == UsageStatus::Off)
        .map(|source| match source.kind.as_str() {
            "claude_code" => "Claude Code",
            "codex_cli" => "Codex",
            other => other,
        })
        .collect();
    let (last, others) = names.split_last()?;
    if others.is_empty() {
        return Some(format!("{last} is off, so its own history was not opened. Allow it in Usage access to include it."));
    }
    Some(format!("{} and {last} are off, so their own history was not opened. Allow them in Usage access to include them.", others.join(", ")))
}

/// What the limits say under them: which agents are off, which source came up short, and why Claude Code shows spending
/// and no percent. The last is a fact about its files, not a gap to fill.
pub fn limit_notes(sources: &[UsageSource]) -> Vec<String> {
    let short = sources.iter().filter(|source| matches!(source.status, UsageStatus::Partial | UsageStatus::Failed));
    let mut notes: Vec<String> = short.filter_map(|source| source.message.clone()).filter(|message| !message.is_empty()).collect();
    notes.extend(off_note(sources));
    if sources.iter().any(|source| source.kind == "claude_code" && source.status != UsageStatus::Off) {
        notes.push("Claude Code does not write its limit percentages to its history, and Agent never reads its sign-in, so only what it spent here is shown.".into());
    }
    notes
}

// Usage access.

/// The agents nobody has answered for. The page asks about these before it shows anything.
pub fn unanswered(agents: &[UsageAccessAgent]) -> Vec<UsageAccessAgent> {
    agents.iter().filter(|agent| agent.state == UsageAccessState::Unanswered).cloned().collect()
}

/// The answers behind "Allow" and "Don't allow": a switch left off is a no, whichever button is pressed.
pub fn choices(agents: &[UsageAccessAgent], declined: &HashSet<UsageAgent>, allow: bool) -> Vec<UsageAccessChoice> {
    agents.iter().map(|agent| UsageAccessChoice { agent: agent.agent, allowed: allow && !declined.contains(&agent.agent) }).collect()
}

/// What went wrong with saving or reading the answers, and what was kept. The host's own messages say both.
pub fn access_failure(error: &str) -> String {
    let reason = error.trim();
    if reason.is_empty() { "Nothing was changed and no other agent's history is read. Try again.".into() } else { reason.into() }
}

// Limits.

/// `5h`, `7d`, `45m`, `2w` as milliseconds; None for a label this build cannot read.
fn window_length(label: &str) -> Option<f64> {
    let label = label.trim();
    let unit = label.chars().next_back()?;
    let number = label[..label.len() - unit.len_utf8()].trim_end();
    let unit = match unit {
        'm' => 60_000,
        'h' => HOUR,
        'd' => DAY,
        'w' => 7 * DAY,
        _ => return None,
    };
    Some(plain_decimal(number)? * unit as f64)
}

/// Digits with at most one point between them.
fn plain_decimal(text: &str) -> Option<f64> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let good = text.split_once('.').map_or_else(|| digits(text), |(whole, rest)| digits(whole) && digits(rest));
    text.parse().ok().filter(|_| good)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Ahead,
    On,
    Under,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    Live,
    /// It reset after the report, so its percent is out of date.
    Reset,
    /// No reset time.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    pub runs: Runs,
    pub used: f64,
    pub resets_at: Option<i64>,
    pub elapsed: Option<f64>,
    pub pace: Option<Pace>,
}

pub fn window_state(window: &UsageLimitWindow, now: i64) -> WindowState {
    let used = window.used.clamp(0., 100.);
    let resets_at = (window.resets_at > 0).then_some(window.resets_at as i64 * 1000);
    let still = |runs| WindowState { runs, used, resets_at, elapsed: None, pace: None };
    let Some(at) = resets_at else { return still(Runs::Unknown) };
    if at <= now {
        return still(Runs::Reset);
    }
    let elapsed = window_length(&window.window).map(|length| (1. - (at - now) as f64 / length).clamp(0., 1.));
    let pace = elapsed.map(|elapsed| match used - elapsed * 100. {
        gap if gap > 5. => Pace::Ahead,
        gap if gap < -5. => Pace::Under,
        _ => Pace::On,
    });
    WindowState { runs: Runs::Live, used, resets_at, elapsed, pace }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pool {
    pub provider: String,
    pub window: String,
    pub accounts: usize,
    pub used: f64,
}

/// One snapshot comes per login. With no plan's capacity reported, each login has equal weight.
pub fn pooled(groups: &[UsageLimitGroup], now: i64) -> Vec<Pool> {
    let mut pools: Vec<Pool> = Vec::new();
    for group in groups {
        let mut seen: HashSet<&str> = HashSet::new();
        for limit in &group.windows {
            let state = window_state(limit, now);
            if state.runs == Runs::Reset || !seen.insert(&limit.window) {
                continue;
            }
            match pools.iter_mut().find(|pool| pool.provider == group.provider && pool.window == limit.window) {
                Some(pool) => (pool.accounts, pool.used) = (pool.accounts + 1, pool.used + state.used),
                None => pools.push(Pool { provider: group.provider.clone(), window: limit.window.clone(), accounts: 1, used: state.used }),
            }
        }
    }
    pools.retain(|pool| pool.accounts > 1);
    for pool in &mut pools {
        pool.used /= pool.accounts as f64;
    }
    pools
}

/// How far a limit's bar goes and what it says. The warning colors stay tied to what is used, whichever way it fills.
pub struct Display {
    pub width: f64,
    pub label: String,
}

pub fn display(used: f64, show_used: bool) -> Display {
    let width = if show_used { used } else { 100. - used };
    // As `Math.round`: a half goes up.
    Display { width, label: format!("{}% {}", (width + 0.5).floor(), if show_used { "used" } else { "remaining" }) }
}

/// A report older than this is shown as a past observation, not as the current state.
pub const STALE: i64 = 30 * 60_000;

pub fn window_title(label: &str) -> String {
    match window_length(label) {
        Some(length) if length == (5 * HOUR) as f64 => "5-hour window".into(),
        Some(length) if length == (7 * DAY) as f64 => "Weekly window".into(),
        _ if label.is_empty() => "Window".into(),
        _ => format!("{label} window"),
    }
}

// What this device keeps.

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub metric: Metric,
    pub window_days: u16,
    pub hidden_providers: BTreeSet<String>,
}

impl Default for Preferences {
    fn default() -> Preferences {
        Preferences { metric: Metric::Limits, window_days: 30, hidden_providers: BTreeSet::new() }
    }
}

const PREFERENCES: &str = "ade:usage:v1";
const PRICES: &str = "ade:usage-prices:v1";
const ALIASES: &str = "ade:usage-aliases:v1";

impl Preferences {
    pub fn read(cx: &App) -> Preferences {
        let value: serde_json::Value = storage::load(PREFERENCES, cx).unwrap_or_default();
        let default = Preferences::default();
        Preferences {
            metric: serde_json::from_value(value["metric"].clone()).unwrap_or(default.metric),
            window_days: value["windowDays"].as_u64().and_then(|days| WINDOWS.iter().map(|(known, _)| *known).find(|known| u64::from(*known) == days)).unwrap_or(default.window_days),
            hidden_providers: value["hiddenProviders"].as_array().into_iter().flatten().filter_map(|id| id.as_str()).filter(|id| !id.is_empty() && id.len() < 80).map(str::to_string).collect(),
        }
    }

    pub fn save(&self, cx: &mut App) {
        storage::save(PREFERENCES, self, cx);
    }
}

/// Dollars per million tokens as typed: a number from 0 to 100,000, nothing else.
pub fn parse_rate(text: &str) -> Option<f64> {
    plain_decimal(text.trim()).filter(|rate| *rate <= 100_000.)
}

pub fn read_prices(cx: &App) -> Prices {
    let stored: BTreeMap<String, serde_json::Value> = storage::load(PRICES, cx).unwrap_or_default();
    let read = |(model, rates): (String, serde_json::Value)| Some((model, serde_json::from_value::<Rates>(rates).ok()?));
    stored.into_iter().filter_map(read).filter(|(model, rates)| !model.is_empty() && rates.valid()).collect()
}

pub fn save_prices(prices: &Prices, cx: &mut App) {
    storage::save(PRICES, prices, cx);
}

/// Each id with the one its chain ends at. A cycle and every path into it have no target.
pub fn resolve_aliases(aliases: &Aliases) -> HashMap<String, String> {
    let end = |id: &str| {
        let (mut path, mut target) = (HashSet::new(), id);
        while let Some(next) = aliases.get(target) {
            if !path.insert(target) {
                return None;
            }
            target = next;
        }
        Some((id.to_string(), target.to_string()))
    };
    aliases.keys().filter_map(|id| end(id)).collect()
}

pub fn read_aliases(cx: &App) -> Aliases {
    let stored: BTreeMap<String, serde_json::Value> = storage::load(ALIASES, cx).unwrap_or_default();
    let read = |(id, to): (String, serde_json::Value)| Some((id, to.as_str()?.trim().to_string()));
    let mut aliases: Aliases = stored.into_iter().filter_map(read).filter(|(id, to)| !id.trim().is_empty() && !to.is_empty()).collect();
    let resolved = resolve_aliases(&aliases);
    aliases.retain(|id, _| resolved.contains_key(id));
    aliases
}

pub fn save_aliases(aliases: &Aliases, cx: &mut App) {
    storage::save(ALIASES, aliases, cx);
}

// Keys.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Metric(Metric),
    Window(u16),
    Refresh,
    Close,
}

/// `1` `2` `3` or `c` `t` `l` pick the metric, `[` and `]` the shorter and longer period, `r` refreshes and Escape closes.
/// With the platform's modifier the digits pick a period; on macOS the last two take Option instead of Shift.
pub fn shortcut(stroke: &gpui_kit::Keystroke, days: u16, metric: Metric) -> Option<Shortcut> {
    let (held, key) = (stroke.modifiers, stroke.key.as_str());
    let digit = || key.parse::<usize>().ok().and_then(|digit| digit.checked_sub(1));
    if held.platform || held.control || held.alt {
        let mac = cfg!(target_os = "macos");
        let ours = if mac { held.platform && !held.control } else { held.control && !held.platform };
        let index = digit().filter(|_| ours && metric != Metric::Limits)?;
        let option = mac && index >= 2;
        let period = WINDOWS.get(index)?.0;
        return (held.alt == option && held.shift != option).then_some(Shortcut::Window(period));
    }
    if key == "escape" {
        return Some(Shortcut::Close);
    }
    if held.shift {
        return None;
    }
    match key {
        "1" | "2" | "3" => Some(Shortcut::Metric(METRICS[digit()?].0)),
        "c" => Some(Shortcut::Metric(Metric::Cost)),
        "t" => Some(Shortcut::Metric(Metric::Tokens)),
        "l" => Some(Shortcut::Metric(Metric::Limits)),
        "r" => Some(Shortcut::Refresh),
        "[" | "]" if metric != Metric::Limits => {
            let at = WINDOWS.iter().position(|(known, _)| *known == days)?;
            let next = if key == "[" { at.checked_sub(1)? } else { at + 1 };
            WINDOWS.get(next).map(|(days, _)| Shortcut::Window(*days))
        }
        _ => None,
    }
}

/// The message under a failed read: what happened, what is kept, how to go on. The host's own errors say all three.
pub fn failure(error: &str, what: &str) -> String {
    let reason = error.trim();
    if reason.is_empty() { format!("Agent could not read {what}. Nothing was changed. Use Refresh to try again.") } else { format!("Agent could not read {what}. {reason}") }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[test]
    fn a_switch_left_off_is_a_no_whichever_button_is_pressed() {
        let agent = |agent, state| UsageAccessAgent { agent, label: String::new(), reads: String::new(), state, answered_at: None };
        let agents = [agent(UsageAgent::Claude, UsageAccessState::Allowed), agent(UsageAgent::Codex, UsageAccessState::Unanswered)];
        assert_eq!(unanswered(&agents).iter().map(|agent| agent.agent).collect::<Vec<_>>(), [UsageAgent::Codex]);
        let answers = |declined: &[UsageAgent], allow| choices(&agents, &declined.iter().copied().collect(), allow).iter().map(|choice| choice.allowed).collect::<Vec<_>>();
        assert_eq!((answers(&[], true), answers(&[UsageAgent::Codex], true), answers(&[], false)), (vec![true, true], vec![true, false], vec![false, false]));
        assert!(access_failure(" ").contains("no other agent's history is read"));
        assert_eq!(failure("Cannot read the folder.", "usage"), "Agent could not read usage. Cannot read the folder.");
        assert!(failure("", "limits").contains("Nothing was changed"));
    }

    #[gpui_kit::test]
    fn garbage_in_the_store_costs_only_itself(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            assert_eq!(Preferences::read(cx), Preferences::default());
            for text in ["{not json", "7"] {
                storage::set(PREFERENCES, text, cx);
                assert_eq!(Preferences::read(cx), Preferences::default());
            }
            storage::set(PREFERENCES, r#"{"metric":"chart","windowDays":31,"hiddenProviders":["a",3,"a","",null,"b"]}"#, cx);
            assert_eq!(Preferences::read(cx).hidden_providers.iter().collect::<Vec<_>>(), ["a", "b"]);
            let chosen = Preferences { metric: Metric::Tokens, window_days: 7, hidden_providers: ["x".to_string()].into() };
            chosen.save(cx);
            assert_eq!(storage::get(PREFERENCES, cx).unwrap(), r#"{"metric":"tokens","windowDays":7,"hiddenProviders":["x"]}"#);
            assert_eq!(Preferences::read(cx), chosen);
            let good = r#"{"input":1,"output":2,"cacheRead":0.1,"cacheWrite":1.25}"#;
            storage::set(PRICES, format!(r#"{{"ok":{good},"":{good},"neg":{},"missing":{{"input":1}},"str":{}}}"#, good.replace(":1,", ":-1,"), good.replace(":1,", r#":"1","#)), cx);
            assert_eq!(read_prices(cx).into_keys().collect::<Vec<_>>(), ["ok"]);
            storage::set(ALIASES, r#"{"short":"mid","mid":" long ","bad":"cycle","cycle":"bad","broken":"bad","blank":" ","notText":2}"#, cx);
            let aliases = read_aliases(cx);
            assert_eq!(aliases, Aliases::from([("mid".into(), "long".into()), ("short".into(), "mid".into())]));
            assert_eq!(resolve_aliases(&aliases)["short"], "long");
        });
    }
}
