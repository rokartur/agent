use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::api::models::{self, Model, Price};
use crate::api::{Reply, Usage};

/// /usage tabs that sum session records, in this order.
pub const SCOPES: [&str; 4] = ["Session", "24 hours", "7 days", "All"];

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The session record for one model request; `totals` sums them.
pub fn entry(model: &str, usage: Usage, timestamp: u64) -> Value {
    json!({"type": "usage", "model": model, "timestamp": timestamp, "input": usage.input, "output": usage.output, "cache_read": usage.cache_read, "cache_write": usage.cache_write})
}

/// `entry` for a reply, naming who served it: usagefleet books Claude subscription requests on `account` and dedups on `id`.
pub fn reply_entry(reply: &Reply, timestamp: u64) -> Value {
    let mut entry = entry(&reply.model, reply.usage, timestamp);
    entry["id"] = json!(reply.id);
    entry["provider"] = json!(reply.provider);
    entry["account"] = json!(reply.account_id);
    if let Some(tokens) = reply.cache_write_1h {
        entry["cache_write_1h"] = json!(tokens);
    }
    if let Some(billed) = reply.billed {
        entry["billed"] = json!(billed);
    }
    if let Some(first) = reply.first_iteration {
        entry["first_iteration"] = json!({"input": first.input, "cache_read": first.cache_read, "cache_write": first.cache_write});
    }
    if let Some(kind) = reply.thread {
        entry["thread"] = json!(kind);
    }
    entry
}

pub fn from_entry(entry: &Value) -> Usage {
    let number = |key: &str| entry[key].as_u64().unwrap_or(0);
    Usage { input: number("input"), output: number("output"), cache_read: number("cache_read"), cache_write: number("cache_write") }
}

/// The token line /tasks shows: "↑1k ↓300 cache 40k".
pub fn brief(usage: Usage) -> String {
    format!("↑{} ↓{} cache {}", tokens(usage.input), tokens(usage.output), tokens(usage.cache_read))
}

/// Dollars at today's catalog prices, for requests the provider reported no `billed` cost for.
/// Priced per request, since a long prompt moves the whole request to the `long_prompt` rates.
pub fn cost(request: &Request, price: &Price) -> f64 {
    let usage = request.usage;
    let prompt = usage.input + usage.cache_read + usage.cache_write;
    let long = price.long_prompt.iter().filter(|(min, _)| prompt >= *min).max_by_key(|(min, _)| *min);
    let rates = long.map_or(&price.base, |(_, rates)| rates);
    let write_1h = request.cache_write_1h.min(usage.cache_write);
    let writes = (usage.cache_write - write_1h) as f64 * rates.cache_write + write_1h as f64 * 2.0 * rates.input;
    usage.input as f64 * rates.input + usage.output as f64 * rates.output + usage.cache_read as f64 * rates.cache_read + writes
}

/// None when a request has no billed cost and the catalog has no price for the model.
pub fn model_cost(total: &ModelTotal, catalog: &[Model]) -> Option<f64> {
    let price = models::price(catalog, &total.model);
    let mut sum = 0.0;
    for request in &total.requests {
        sum += match (request.billed, price) {
            (Some(billed), _) => billed,
            (None, Some(price)) => cost(request, price),
            (None, None) => return None,
        };
    }
    Some(sum)
}

/// The cost of the priced models in `totals`; None when no model has a price, so unknown never reads as $0.
pub fn total_cost(totals: &[ModelTotal], catalog: &[Model]) -> Option<f64> {
    let costs: Vec<f64> = totals.iter().filter_map(|total| model_cost(total, catalog)).collect();
    (!costs.is_empty()).then(|| costs.iter().sum())
}

/// "$0.420"
pub fn dollars(cost: f64) -> String {
    format!("${cost:.3}")
}

/// pi's token counts: 950, 14k, 1.2M, 3.1B.
pub fn tokens(count: u64) -> String {
    match count {
        n if n < 1000 => n.to_string(),
        n if n < 999_500 => format!("{}k", (n + 500) / 1000),
        n if n < 999_950_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n => format!("{:.1}B", n as f64 / 1_000_000_000.0),
    }
}

#[derive(Default, Clone, PartialEq, Debug)]
pub struct ModelTotal {
    pub model: String,
    /// One per request, kept apart for `cost`.
    pub requests: Vec<Request>,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Request {
    pub usage: Usage,
    /// The part of `usage.cache_write` cached for 1h.
    pub cache_write_1h: u64,
    pub billed: Option<f64>,
}

impl ModelTotal {
    pub fn usage(&self) -> Usage {
        let mut sum = Usage::default();
        for request in &self.requests {
            sum.add(request.usage);
        }
        sum
    }
}

/// Tokens per local day, cache reads and writes included, keyed by `local_day`.
pub type Days = HashMap<u32, u64>;

/// Tool calls can overlap and run inside a turn. Their sum is not additional time on tasks.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Timing {
    pub task_ms: u64,
    pub tool_ms: u64,
}

impl Timing {
    fn add(&mut self, tool: bool, ms: u64) {
        let field = if tool { &mut self.tool_ms } else { &mut self.task_ms };
        *field = field.saturating_add(ms);
    }

    pub fn summary(self) -> Option<String> {
        if self == Self::default() {
            return None;
        }
        let mut parts = Vec::new();
        for (label, ms) in [("Task time", self.task_ms), ("Tool time", self.tool_ms)] {
            if ms != 0 {
                parts.push(if ms < 1000 { format!("{label}: {ms}ms") } else { format!("{label}: {}.{:03}s", ms / 1000, ms % 1000) });
            }
        }
        Some(parts.join(" · "))
    }
}

#[derive(Default)]
pub struct Totals {
    pub timing: [Timing; SCOPES.len()],
    pub scopes: [Vec<ModelTotal>; SCOPES.len()],
    pub days: Days,
    pub periods: Box<[Period; 3]>,
}

/// Local calendar ranges for Settings → Stats, accumulated during the same log scan as /usage.
#[derive(Default)]
pub struct Period {
    pub timing: Timing,
    pub models: BTreeMap<String, Usage>,
    pub daily: BTreeMap<u32, BTreeMap<String, u64>>,
    pub sessions: usize,
    pub longest_ms: u64,
}

/// Sums the `usage` records of every session in `dir` for each of `SCOPES`, sorted by model, and their tokens per local day.
/// One pass, since the sessions directory can hold a gigabyte.
pub fn totals(dir: &Path, session_id: &str, now_ms: u64) -> Totals {
    let mut by_model: [BTreeMap<String, ModelTotal>; SCOPES.len()] = Default::default();
    let mut timing = [Timing::default(); SCOPES.len()];
    let mut days = Days::new();
    let mut periods = Box::<[Period; 3]>::default();
    let starts = [0, local_day(now_ms.saturating_sub(6 * DAY_MS) / 1000), local_day(now_ms.saturating_sub(29 * DAY_MS) / 1000)];
    let Ok(files) = std::fs::read_dir(dir) else { return Default::default() };
    for path in files.flatten().map(|file| file.path()) {
        let current = path.file_stem().is_some_and(|stem| stem == session_id);
        let mut spans = [(u64::MAX, 0); 3];
        let scopes = |timestamp: u64| {
            let age = now_ms.saturating_sub(timestamp);
            [current, timestamp != 0 && age < DAY_MS, timestamp != 0 && age < 7 * DAY_MS, true]
        };
        // Old timing records have no timestamp. Include them only in Session and All.
        let (requests, _) = records(
            &path,
            0,
            Some(&mut |tool, ms, timestamp| {
                for (sum, inside) in timing.iter_mut().zip(scopes(timestamp)) {
                    if inside {
                        sum.add(tool, ms);
                    }
                }
                let day = if timestamp == 0 { 0 } else { local_day(timestamp / 1000) };
                for (i, period) in periods.iter_mut().enumerate() {
                    if i == 0 || (day != 0 && day >= starts[i]) {
                        period.timing.add(tool, ms);
                    }
                }
            }),
        );
        for (model, request, timestamp) in requests {
            let day = local_day(timestamp / 1000);
            let tokens = request.usage.context_tokens();
            *days.entry(day).or_default() += tokens;
            for (i, period) in periods.iter_mut().enumerate() {
                if day < starts[i] {
                    continue;
                }
                let (first, last) = &mut spans[i];
                *first = (*first).min(timestamp);
                *last = (*last).max(timestamp);
                period.models.entry(model.clone()).or_default().add(request.usage);
                *period.daily.entry(day).or_default().entry(model.clone()).or_default() += tokens;
            }
            for (scope, inside) in by_model.iter_mut().zip(scopes(timestamp)) {
                if inside {
                    add(scope, &model, request);
                }
            }
        }
        for (period, (first, last)) in periods.iter_mut().zip(spans) {
            if first <= last {
                period.sessions += 1;
                period.longest_ms = period.longest_ms.max(last - first);
            }
        }
    }
    Totals { timing, scopes: by_model.map(|scope| scope.into_values().collect()), days, periods }
}

/// The local date of `unix` seconds as YYYYMMDD.
pub fn local_day(unix: u64) -> u32 {
    let tm = crate::process::local_time(unix);
    (tm.tm_year + 1900) as u32 * 10_000 + (tm.tm_mon + 1) as u32 * 100 + tm.tm_mday as u32
}

/// The Session scope of `totals` for one session file.
pub fn session_totals(path: &Path) -> Vec<ModelTotal> {
    session_totals_from(path, 0).0
}

/// `session_totals` of the records after byte `from`, with the offset to read from next time: a turn appends to the file.
pub fn session_totals_from(path: &Path, from: u64) -> (Vec<ModelTotal>, u64) {
    let mut by_model = BTreeMap::new();
    let (records, read) = records(path, from, None);
    for (model, request, _) in records {
        add(&mut by_model, &model, request);
    }
    (by_model.into_values().collect(), read)
}

fn add(by_model: &mut BTreeMap<String, ModelTotal>, model: &str, request: Request) {
    let total = by_model.entry(model.to_string()).or_insert_with(|| ModelTotal { model: model.to_string(), ..Default::default() });
    total.requests.push(request);
}

/// (model, request, timestamp) of each `usage` record after byte `from` of a session file, and the offset behind the last whole line; none when it cannot be read.
fn records(path: &Path, from: u64, mut timing: Option<&mut dyn FnMut(bool, u64, u64)>) -> (Vec<(String, Request, u64)>, u64) {
    use std::io::{Read, Seek, SeekFrom};
    let mut text = String::new();
    let read = std::fs::File::open(path).and_then(|mut file| {
        // A file shorter than `from` yields nothing, and a non-UTF-8 start fails the read.
        file.seek(SeekFrom::Start(from))?;
        file.read_to_string(&mut text)
    });
    if read.is_err() {
        return (Vec::new(), from);
    }
    // A last line without its newline is a write in progress; the next read takes it.
    let whole = text.rfind('\n').map_or(0, |end| end + 1);
    let mut records = Vec::new();
    // Skips the JSON parse of the far more common message lines; serde_json writes keys without spaces.
    for line in text[..whole].lines() {
        let usage = line.contains(r#""type":"usage""#);
        if !(usage || timing.is_some() && (line.contains(r#""type":"spent""#) || line.contains(r#""type":"tool_time""#))) {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry["type"] != "usage" {
            if let Some(record) = timing.as_mut()
                && let Some(kind @ ("spent" | "tool_time")) = entry["type"].as_str()
                && let Some(ms) = entry["ms"].as_u64()
            {
                record(kind == "tool_time", ms, entry["timestamp"].as_u64().unwrap_or_default());
            }
            continue;
        }
        let model = entry["model"].as_str().unwrap_or("unknown").to_string();
        let request = Request { usage: from_entry(&entry), cache_write_1h: entry["cache_write_1h"].as_u64().unwrap_or(0), billed: entry["billed"].as_f64() };
        records.push((model, request, entry["timestamp"].as_u64().unwrap_or(0)));
    }
    (records, from + whole as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::Rates;

    #[test]
    fn reading_from_an_offset_returns_only_the_records_after_it() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("agent-usage-offset-{}.jsonl", std::process::id()));
        let used = |input| Usage { input, output: 1, cache_read: 0, cache_write: 0 };
        let inputs = |totals: &[ModelTotal]| totals.iter().flat_map(|total| &total.requests).map(|request| request.usage.input).collect::<Vec<_>>();
        std::fs::write(&path, format!("{}\n{}\n", entry("opus", used(10), 1), entry("opus", used(20), 2))).unwrap();
        let (first, read) = session_totals_from(&path, 0);
        let mut file = std::fs::File::options().append(true).open(&path).unwrap();
        // The second entry has no newline yet: a write in progress.
        write!(file, "{}\n{}", entry("haiku", used(30), 3), entry("haiku", used(40), 4)).unwrap();
        let (second, read_again) = session_totals_from(&path, read);
        let length = path.metadata().unwrap().len();
        let past_the_end = session_totals_from(&path, length + 10);
        std::fs::remove_file(&path).unwrap();
        assert_eq!((inputs(&first), inputs(&second)), (vec![10, 20], vec![30]));
        assert!(read < read_again && read_again < length, "{read} {read_again} {length}");
        assert_eq!((inputs(&past_the_end.0), past_the_end.1), (vec![], length + 10));
    }

    #[test]
    fn timing_scopes_keep_undated_records_out_of_recent_periods_and_ignore_partial_lines() {
        let dir = std::env::temp_dir().join(format!("agent-657-timing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = 100 * DAY_MS;
        let old = json!({"type":"tool_time","ms":40});
        let recent = json!({"type":"tool_time","timestamp":now,"ms":55});
        let task = json!({"type":"spent","timestamp":now-2*DAY_MS,"ms":1750});
        std::fs::write(dir.join("cur.jsonl"), format!("{old}\n{task}\n{recent}")).unwrap();
        std::fs::write(dir.join("other.jsonl"), format!("{recent}\n")).unwrap();
        let report = totals(&dir, "cur", now);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(report.timing.map(|t| (t.task_ms, t.tool_ms)), [(1750, 40), (0, 55), (1750, 55), (1750, 95)]);
        assert_eq!(report.periods[0].timing, report.timing[3]);
        assert_eq!(report.periods[1].timing, report.timing[2]);
        assert_eq!(report.timing[0].summary().unwrap(), "Task time: 1.750s · Tool time: 40ms");
    }

    #[test]
    fn sums_usage_records_per_model_for_each_scope() {
        let dir = std::env::temp_dir().join(format!("agent-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = 100 * DAY_MS;
        let used = |input| Usage { input, output: 1, cache_read: 2, cache_write: 3 };
        let current = [json!({"type": "message", "message": {"role": "user", "content": "\"type\":\"usage\""}}), entry("opus", used(10), now - 1000), entry("opus", used(20), now - 2 * DAY_MS)];
        let other = [entry("haiku", used(5), now - 1000), entry("opus", used(40), now - 8 * DAY_MS)];
        for (name, lines) in [("cur", &current[..]), ("old", &other[..])] {
            std::fs::write(dir.join(format!("{name}.jsonl")), lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        }

        let Totals { scopes: [session, day, week, all], days, periods, .. } = totals(&dir, "cur", now);
        assert_eq!(periods[1].models["opus"].input, 30);
        assert_eq!(periods[2].models["opus"].input, 70);
        assert_eq!(periods[0].sessions, 2);
        std::fs::remove_dir_all(&dir).unwrap();

        // read_dir order differs between file systems, so requests compare as sorted inputs.
        let inputs = |totals: &[ModelTotal]| -> Vec<(String, Vec<u64>)> {
            let sorted = |t: &ModelTotal| {
                let mut inputs: Vec<u64> = t.requests.iter().map(|r| r.usage.input).collect();
                inputs.sort();
                inputs
            };
            totals.iter().map(|t| (t.model.clone(), sorted(t))).collect()
        };
        let expect = |rows: &[(&str, &[u64])]| -> Vec<(String, Vec<u64>)> { rows.iter().map(|(m, i)| (m.to_string(), i.to_vec())).collect() };
        assert_eq!(inputs(&session), expect(&[("opus", &[10, 20])]));
        assert_eq!(inputs(&day), expect(&[("haiku", &[5]), ("opus", &[10])]));
        assert_eq!(inputs(&week), expect(&[("haiku", &[5]), ("opus", &[10, 20])]));
        assert_eq!(inputs(&all), expect(&[("haiku", &[5]), ("opus", &[10, 20, 40])]));
        assert_eq!(all[1].usage(), Usage { input: 70, output: 3, cache_read: 6, cache_write: 9 });
        assert_eq!(days.values().sum::<u64>(), 99);
        assert_eq!(days[&local_day((now - 1000) / 1000)], 27);
    }

    #[test]
    fn a_reply_entry_names_its_thread_and_first_iteration_only_when_it_had_them() {
        let first = Usage { input: 4, output: 2, cache_read: 0, cache_write: 2769 };
        let looped = reply_entry(&Reply { first_iteration: Some(first), thread: Some("continue"), ..Reply::default() }, 1);
        let plain = reply_entry(&Reply::default(), 1);
        assert_eq!((&looped["first_iteration"], &looped["thread"]), (&json!({"input": 4, "cache_read": 0, "cache_write": 2769}), &json!("continue")));
        assert_eq!((plain.get("first_iteration"), plain.get("thread")), (None, None));
    }

    const OPUS: Rates = Rates { input: 4e-6, output: 20e-6, cache_read: 0.2e-6, cache_write: 5e-6 };

    fn priced(id: &str, price: Price) -> Model {
        Model { provider: "openrouter".into(), id: id.into(), price: Some(price), ..Model::default() }
    }

    #[test]
    fn costs_every_token_kind_and_leaves_unpriced_models_without_a_cost() {
        let used = Usage { input: 1_000_000, output: 100_000, cache_read: 10_000_000, cache_write: 200_000 };
        let catalog = [priced("anthropic/claude-opus-5.5", Price { base: OPUS, long_prompt: Vec::new() })];
        let total = |model: &str| ModelTotal { model: model.into(), requests: vec![Request { usage: used, ..Request::default() }] };
        assert_eq!(total_cost(&[total("unknown-model")], &catalog), None);
        assert!((total_cost(&[total("claude-opus-5-5"), total("unknown-model")], &catalog).unwrap() - 9.0).abs() < 1e-9);
    }

    #[test]
    fn prices_each_request_at_the_rates_of_its_prompt_length() {
        let double = Rates { input: 8e-6, output: 40e-6, cache_read: 0.4e-6, cache_write: 10e-6 };
        let catalog = [priced("openai/gpt-6-sol", Price { base: OPUS, long_prompt: vec![(272_000, double)] })];
        let request = |cache_read| Request { usage: Usage { input: 1_000, output: 1_000, cache_read, cache_write: 1_000 }, ..Request::default() };
        let total = ModelTotal { model: "gpt-6-sol".into(), requests: vec![request(100_000), request(300_000)] };
        let short = 1_000.0 * (4e-6 + 20e-6 + 5e-6) + 100_000.0 * 0.2e-6;
        let long = 1_000.0 * (8e-6 + 40e-6 + 10e-6) + 300_000.0 * 0.4e-6;
        assert!((model_cost(&total, &catalog).unwrap() - (short + long)).abs() < 1e-9);
    }

    #[test]
    fn bills_1h_cache_writes_at_twice_input_and_prefers_the_billed_cost() {
        let price = Price { base: OPUS, long_prompt: Vec::new() };
        let writes = Request { usage: Usage { cache_write: 1_000, ..Usage::default() }, cache_write_1h: 400, billed: None };
        assert!((cost(&writes, &price) - (600.0 * 5e-6 + 400.0 * 8e-6)).abs() < 1e-12);
        let billed = Request { billed: Some(0.5), ..writes };
        let total = ModelTotal { model: "unpriced".into(), requests: vec![billed, billed] };
        assert_eq!(model_cost(&total, &[]), Some(1.0));
        assert_eq!(model_cost(&ModelTotal { requests: vec![writes], ..total }, &[]), None);
    }
}
