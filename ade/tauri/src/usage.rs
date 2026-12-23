//! The Usage page's data (T3 Code's `UsagePage`): what the Agent CLI journals and the window's session logs hold about
//! tokens, cost and limits. These local reports are read from files on this computer. The separate credits and quota modules handle opt-in network requests. Nothing is fetched, no account secret or
//! message text is read, and what no file states stays unknown instead of being filled in: a request without a billed
//! cost or a catalog price is counted as unpriced, never as free.
//!
//! The page sends the bucket edges, because the browser knows the user's time zone and its DST (`Intl`); the buckets
//! are `[edges[i], edges[i + 1])`.

mod access;
mod claude;
#[cfg(unix)]
pub(crate) mod cli;
mod codex;
mod files;
pub(crate) use files::rfc3339_ms;
pub mod credits;
pub mod quota;

use access::UsageAgent;
pub use access::{UsageAccess, UsageAccessInput};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use ade_core::event::{self, Event};
use ade_core::store::{self, SessionMeta, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_EDGES: usize = 1001;
const MAX_SPAN_MS: u64 = 400 * DAY_MS;
/// Rows of the session table; `sessions_total` still counts the rest.
const MAX_SESSIONS: usize = 500;
/// How far back a reported limit still says something: the longest window the providers have is a week.
const LIMIT_AGE_MS: u64 = 7 * DAY_MS;
/// The sessions whose logs are read for limits, newest first.
const LIMIT_SESSIONS: usize = 300;

#[derive(Debug, Clone, Deserialize, specta::Type)]
pub struct UsageSummaryInput {
    /// Epoch milliseconds, ascending: bucket `i` covers `[edges[i], edges[i + 1])`.
    pub edges: Vec<u64>,
    /// Original model ID to final model ID, resolved by the price editor.
    pub aliases: Option<HashMap<String, String>>,
    /// Dollars per million tokens. A provider bill or catalog rate takes precedence.
    pub prices: Option<HashMap<String, CustomPrice>>,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomPrice {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
}

impl CustomPrice {
    fn price(&self) -> Option<Price> {
        let rates = [self.input, self.output, self.cache_read, self.cache_write];
        if !rates.iter().all(|n| (0.0..=100_000.0).contains(n)) {
            return None;
        }
        let [input, output, cache_read, cache_write] = rates.map(|rate| rate / 1_000_000.0);
        Some(Price { base: Rates { input, output, cache_read, cache_write }, long: Vec::new() })
    }
}

/// A missing include keeps everything. An explicit empty list keeps nothing.
/// An array of malformed entries should not hide the entire report.
#[derive(Default)]
struct Selectors {
    any: HashSet<String>,
    providers: HashMap<String, HashSet<String>>,
}

impl Selectors {
    fn parse(value: &Value) -> Option<Self> {
        let entries = value.as_array()?;
        let mut selectors = Self::default();
        for entry in entries {
            let Some(model) = entry["model"].as_str().map(str::trim).filter(|id| !id.is_empty()) else { continue };
            let ids = match entry.get("provider") {
                None => &mut selectors.any,
                Some(Value::String(name)) if !name.trim().is_empty() => selectors.providers.entry(name.trim().to_owned()).or_default(),
                _ => continue,
            };
            ids.insert(model.to_owned());
        }
        (entries.is_empty() || !selectors.any.is_empty() || !selectors.providers.is_empty()).then_some(selectors)
    }

    fn matches(&self, rec: &Rec) -> bool {
        let id = rec.model.trim();
        self.any.contains(id) || self.providers.get(&rec.provider).is_some_and(|ids| ids.contains(id))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, specta::Type)]
pub struct UsageTokens {
    pub uncached_input: u64,
    pub cached_input: u64,
    pub cache_creation: u64,
    pub output: u64,
}

impl UsageTokens {
    fn total(&self) -> u64 {
        self.uncached_input + self.cached_input + self.cache_creation + self.output
    }

    fn add(&mut self, rec: &Rec) {
        self.uncached_input += rec.input;
        self.cached_input += rec.cache_read;
        self.cache_creation += rec.cache_write;
        self.output += rec.output;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageBucket {
    /// The bucket's position in the edges the page sent.
    pub index: u32,
    pub provider: String,
    pub model: String,
    pub tokens: UsageTokens,
    /// The known cost only, from the bill, catalog or a custom price.
    pub cost_usd: f64,
    pub cache_savings_usd: Option<f64>,
    // The CLI distinguishes partial savings from unavailable rates. The window uses the all-or-none figure above.
    #[serde(skip)]
    #[specta(skip)]
    details: BucketDetails,
    pub records: u32,
    /// Requests whose cost is the provider's billed figure.
    pub reported_records: u32,
    /// Requests priced from the model catalog.
    pub priced_records: u32,
    pub custom_records: u32,
    /// Requests with no billed cost and no catalog price: their tokens count, their cost is unknown.
    pub unpriced_records: u32,
    pub unpriced_tokens: UsageTokens,
    pub sessions: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UsageOrigin {
    AgentCli,
    Ade,
    /// Claude Code or Codex run on their own, read only for an agent the user allowed.
    Outside,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageSessionRow {
    /// The window's session, empty when the CLI session was never opened in Agent.
    pub id: String,
    pub cli_session: String,
    pub title: String,
    /// The folder's name, never its path.
    pub project: String,
    pub providers: Vec<String>,
    pub tokens: UsageTokens,
    pub cost_usd: f64,
    pub unpriced_records: u32,
    pub records: u32,
    pub first_at: u64,
    pub last_at: u64,
    pub origin: UsageOrigin,
    pub subagents: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UsageStatus {
    Ok,
    Missing,
    Partial,
    Failed,
    /// The source is another agent's history and it is not allowed: its folder was not opened.
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageSource {
    /// `agent_cli`, `ade_sessions`, `claude_code` or `codex_cli`.
    pub kind: String,
    pub status: UsageStatus,
    pub scanned_files: u32,
    pub skipped_files: u32,
    pub malformed_records: u32,
    pub duplicate_records: u32,
    pub distinct_sessions: u32,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UsagePricingStatus {
    Cached,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsagePricing {
    pub status: UsagePricingStatus,
    pub fetched_at: Option<u64>,
    pub known_models: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageSummary {
    pub read_at: u64,
    pub since: u64,
    pub until: u64,
    pub buckets: Vec<UsageBucket>,
    pub sessions: Vec<UsageSessionRow>,
    pub sessions_total: u32,
    pub sources: Vec<UsageSource>,
    pub pricing: UsagePricing,
    pub scan_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageLimitWindow {
    /// The window's length as the agent words it: `5h`, `7d`.
    pub window: String,
    /// Percent used.
    pub used: f64,
    /// Seconds since the epoch, 0 when the agent did not say.
    pub resets_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageLimitGroup {
    /// Masked account tag. Empty for the default login.
    pub account: String,
    pub provider: String,
    pub session: String,
    pub title: String,
    pub observed_at: u64,
    pub windows: Vec<UsageLimitWindow>,
    pub credits: String,
    pub reached: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageAccountRow {
    pub provider: String,
    /// The end of the account id: the id itself stays in the journal.
    pub account: String,
    pub requests_5h: u32,
    pub requests_7d: u32,
    pub tokens_5h: u64,
    pub tokens_7d: u64,
    pub first_at: u64,
    pub last_at: u64,
}

/// What an agent run on its own spent on this computer lately. It has no account: that sits in the agent's sign-in,
/// which is never read.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageLocalRow {
    pub provider: String,
    pub requests_5h: u32,
    pub requests_7d: u32,
    pub tokens_5h: u64,
    pub tokens_7d: u64,
    pub last_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageLimits {
    pub read_at: u64,
    pub groups: Vec<UsageLimitGroup>,
    pub accounts: Vec<UsageAccountRow>,
    /// Lately spent by Claude Code and Codex on this computer, for the agents the user allowed.
    pub local: Vec<UsageLocalRow>,
    /// How each source was read, so a limit that is missing can say why.
    pub sources: Vec<UsageSource>,
    /// A Codex account runs on its ChatGPT connection: only ChatGPT shows its limits.
    pub chatgpt: bool,
}

/// Where the data sits. The commands fill it from the home folder and the store; the tests from a temp folder.
pub struct Paths {
    pub cli_sessions: PathBuf,
    pub catalog: PathBuf,
    pub root: PathBuf,
    pub metas: Vec<SessionMeta>,
    /// Claude Code's `projects` folder and Codex's `sessions` folder. Opened only for an agent `access` allows.
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub access: UsageAccess,
    /// Codex accounts on their ChatGPT connection.
    pub chatgpt: BTreeSet<String>,
}

// --- Prices, ported from the CLI's `api::models` and `agent::usage` so a total here equals /usage ---

#[derive(Clone, Copy, Default)]
struct Rates {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
}

struct Price {
    base: Rates,
    /// (minimum prompt tokens, rates): a long prompt moves the whole request to these.
    long: Vec<(u64, Rates)>,
}

struct Entry {
    provider: String,
    id: String,
    price: Option<Price>,
}

struct Catalog {
    entries: Vec<Entry>,
    fetched_at: Option<u64>,
    available: bool,
}

fn rates(value: &Value) -> Option<Rates> {
    let rate = |i: usize| value[i].as_f64().filter(|rate| rate.is_finite() && *rate >= 0.0);
    Some(Rates { input: rate(0)?, output: rate(1)?, cache_read: rate(2)?, cache_write: rate(3)? })
}

fn load_catalog(path: &Path) -> Catalog {
    let none = Catalog { entries: Vec::new(), fetched_at: None, available: false };
    let Ok(text) = std::fs::read_to_string(path) else { return none };
    let Ok(Value::Array(models)) = serde_json::from_str::<Value>(&text) else { return none };
    let fetched_at = path.metadata().and_then(|meta| meta.modified()).ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|since| since.as_millis() as u64);
    let entries = models
        .iter()
        .filter_map(|model| {
            let price = match &model["price"] {
                Value::Null => None,
                price => {
                    let long = price["long_prompt"].as_array().into_iter().flatten().filter_map(|tier| Some((tier[0].as_u64()?, rates(&tier[1])?))).collect();
                    // A price this build cannot read is no price, never a guess.
                    rates(&price["base"]).map(|base| Price { base, long })
                }
            };
            Some(Entry { provider: model["provider"].as_str()?.to_string(), id: model["id"].as_str()?.to_string(), price })
        })
        .collect();
    Catalog { entries, fetched_at, available: true }
}

/// The model id behind `usagefleet/<provider>/<id>`.
fn pool_id(id: &str) -> Option<&str> {
    let tail = id.strip_prefix("usagefleet/")?;
    Some(match tail.split_once('/') {
        Some(("claude" | "codex" | "grok", model)) => model,
        _ => tail,
    })
}

/// The price of a model id from a usage record. Native Anthropic and Codex models take their OpenRouter twin's.
fn price<'a>(catalog: &'a [Entry], id: &str) -> Option<&'a Price> {
    if let Some(price) = catalog.iter().find(|entry| entry.id == id).and_then(|entry| entry.price.as_ref()) {
        return Some(price);
    }
    let dashed = pool_id(id).unwrap_or(id).replace('.', "-");
    let twin = |listed: &str| ["anthropic/", "openai/"].iter().any(|vendor| listed.strip_prefix(vendor).is_some_and(|name| name.replace('.', "-") == dashed));
    catalog.iter().find(|entry| entry.provider == "openrouter" && (entry.id == id || twin(&entry.id)))?.price.as_ref()
}

fn rates_for<'a>(rec: &Rec, price: &'a Price) -> &'a Rates {
    let prompt = rec.input + rec.cache_read + rec.cache_write;
    price.long.iter().filter(|(min, _)| prompt >= *min).max_by_key(|(min, _)| *min).map_or(&price.base, |(_, rates)| rates)
}

/// Dollars at catalog prices, for a request with no billed cost. A 1 h cache write costs twice the input rate.
fn cost(rec: &Rec, price: &Price) -> f64 {
    let rates = rates_for(rec, price);
    let write_1h = rec.write_1h.min(rec.cache_write);
    let writes = (rec.cache_write - write_1h) as f64 * rates.cache_write + write_1h as f64 * 2.0 * rates.input;
    rec.input as f64 * rates.input + rec.output as f64 * rates.output + rec.cache_read as f64 * rates.cache_read + writes
}

fn savings(rec: &Rec, price: &Price) -> f64 {
    let rates = rates_for(rec, price);
    rec.cache_read as f64 * (rates.input - rates.cache_read).max(0.0)
}

// --- Journals ---

/// One reply's tokens, from a CLI `usage` entry, an ADE turn or another agent's history.
#[derive(Clone, Debug, Default)]
struct Rec {
    at: u64,
    provider: String,
    model: String,
    account: String,
    id: String,
    input: u64,
    output: u64,
    reasoning: u64,
    cache_read: u64,
    cache_write: u64,
    write_1h: u64,
    billed: Option<f64>,
}

#[derive(Debug)]
struct Journal {
    id: String,
    started: u64,
    cwd: String,
    name: String,
    parent: String,
    recs: Vec<Rec>,
    origin: UsageOrigin,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Usage,
    Session,
    Info,
    Parent,
}

/// The journal entry type a line declares, found without parsing the line: replies and tool results are nearly all
/// the bytes of a journal, and a session folder can hold gigabytes. Compact and spaced JSON both match.
fn kind(line: &str) -> Option<Kind> {
    for (at, _) in line.match_indices("\"type\":") {
        let rest = line[at + 7..].trim_start_matches(' ');
        for (name, kind) in [("\"usage\"", Kind::Usage), ("\"session\"", Kind::Session), ("\"session_info\"", Kind::Info), ("\"parent\"", Kind::Parent)] {
            if rest.starts_with(name) {
                return Some(kind);
            }
        }
    }
    None
}

/// The `usage` records of one journal inside `[from, to)`. A last line without its newline is a write in progress and
/// waits for the next read. Lines that name a type this reads but do not parse are counted in `malformed`.
fn read_journal(path: &Path, from: u64, to: u64, malformed: &mut u32) -> std::io::Result<Journal> {
    let mut journal = Journal {
        id: path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string(),
        started: u64::MAX,
        cwd: String::new(),
        name: String::new(),
        parent: String::new(),
        recs: Vec::new(),
        origin: UsageOrigin::AgentCli,
    };
    let mut reader = BufReader::new(std::fs::File::open(path)?);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        if reader.read_until(b'\n', &mut bytes)? == 0 || bytes.last() != Some(&b'\n') {
            break;
        }
        // Foreign bytes cost their own characters, not the rest of the file.
        let line = String::from_utf8_lossy(&bytes);
        let Some(kind) = kind(&line) else { continue };
        let Ok(entry) = serde_json::from_str::<Value>(&line) else {
            *malformed += 1;
            continue;
        };
        let text = |key: &str| entry[key].as_str().unwrap_or_default().to_string();
        match (kind, entry["type"].as_str()) {
            (Kind::Session, Some("session")) => {
                journal.started = entry["timestamp"].as_u64().unwrap_or(u64::MAX);
                journal.cwd = text("cwd");
            }
            (Kind::Info, Some("session_info")) => journal.name = text("name"),
            (Kind::Parent, Some("parent")) => journal.parent = text("session"),
            (Kind::Usage, Some("usage")) => {
                let at = entry["timestamp"].as_u64().unwrap_or(0);
                if at == 0 {
                    *malformed += 1;
                } else if (from..to).contains(&at) {
                    let count = |key: &str| entry[key].as_u64().unwrap_or(0);
                    journal.recs.push(Rec {
                        at,
                        provider: entry["provider"].as_str().filter(|provider| !provider.is_empty()).unwrap_or("unknown").to_string(),
                        model: entry["model"].as_str().filter(|model| !model.is_empty()).unwrap_or("unknown").to_string(),
                        account: text("account"),
                        id: text("id"),
                        input: count("input"),
                        output: count("output"),
                        reasoning: count("reasoning_output_tokens").min(count("output")),
                        cache_read: count("cache_read"),
                        cache_write: count("cache_write"),
                        write_1h: count("cache_write_1h"),
                        billed: entry["billed"].as_f64().filter(|billed| billed.is_finite() && *billed >= 0.0),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(journal)
}

/// The journals of `dir` with their records inside `[from, to)`, oldest first, and how the read went.
fn scan_cli(dir: &Path, from: u64, to: u64) -> (Vec<Journal>, UsageSource) {
    let mut source =
        UsageSource { kind: "agent_cli".into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            source.status = UsageStatus::Missing;
            source.message = Some("The Agent CLI has no sessions folder on this computer yet, so no CLI usage was read.".into());
            return (Vec::new(), source);
        }
        Err(error) => {
            source.status = UsageStatus::Failed;
            source.message = Some(format!("Cannot read the Agent CLI sessions folder ({error}). Nothing was changed. Check its permissions, then refresh."));
            return (Vec::new(), source);
        }
    };
    let mut journals = Vec::new();
    let mut unreadable = 0;
    for path in entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == "jsonl")) {
        let Ok(metadata) = path.metadata() else {
            unreadable += 1;
            source.skipped_files += 1;
            continue;
        };
        // A journal is only appended to, so one untouched since the window opened holds nothing inside it.
        let touched = metadata.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(u64::MAX, |since| since.as_millis() as u64);
        if touched < from {
            source.skipped_files += 1;
            continue;
        }
        match read_journal(&path, from, to, &mut source.malformed_records) {
            Ok(journal) => {
                source.scanned_files += 1;
                journals.push(journal);
            }
            Err(_) => {
                unreadable += 1;
                source.skipped_files += 1;
            }
        }
    }
    // The original first: a copy of a session repeats its replies and must lose them to it.
    journals.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));
    let mut notes = Vec::new();
    if unreadable > 0 {
        notes.push(format!("{unreadable} session files could not be read and were left out."));
    }
    if source.malformed_records > 0 {
        notes.push(format!("{} usage records were unreadable and were skipped.", source.malformed_records));
    }
    if !notes.is_empty() {
        source.status = UsageStatus::Partial;
        source.message = Some(format!("{} Totals may be incomplete. Refresh to read again.", notes.join(" ")));
    }
    (journals, source)
}

/// A copied session repeats the replies of the original, and a reply has one provider id: it counts once. Returns how
/// many repeats were dropped.
fn dedup(journals: &mut [Journal]) -> u32 {
    let mut seen: HashSet<String> = HashSet::new();
    let mut dropped = 0;
    for journal in journals {
        journal.recs.retain(|rec| {
            let fresh = rec.id.is_empty() || seen.insert(rec.id.clone());
            dropped += u32::from(!fresh);
            fresh
        });
    }
    dropped
}

fn off(agent: UsageAgent, kind: &str) -> UsageSource {
    UsageSource {
        kind: kind.into(),
        status: UsageStatus::Off,
        scanned_files: 0,
        skipped_files: 0,
        malformed_records: 0,
        duplicate_records: 0,
        distinct_sessions: 0,
        message: Some(format!("{} usage is off, so its history was not opened. Allow it in Usage access to include it.", agent.label())),
    }
}

/// What reading the allowed agents' own history found. An agent that is not allowed has its folder left unopened:
/// the only thing it adds is a source that says so.
struct Outside {
    journals: Vec<Journal>,
    sources: Vec<UsageSource>,
    observed: Option<codex::Observed>,
}

fn scan_outside(paths: &Paths, from: u64, to: u64) -> Outside {
    let mut outside = Outside { journals: Vec::new(), sources: Vec::new(), observed: None };
    for agent in access::AGENTS {
        match agent {
            UsageAgent::Claude if paths.access.allows(agent) => {
                let (mut journals, mut source) = claude::scan(&paths.claude, from, to);
                source.duplicate_records += dedup(&mut journals);
                outside.journals.append(&mut journals);
                outside.sources.push(source);
            }
            UsageAgent::Codex if paths.access.allows(agent) => {
                let mut scan = codex::scan(&paths.codex, from, to);
                scan.source.duplicate_records += dedup(&mut scan.journals);
                outside.journals.append(&mut scan.journals);
                outside.sources.push(scan.source);
                outside.observed = scan.observed;
            }
            UsageAgent::Claude => outside.sources.push(off(agent, "claude_code")),
            UsageAgent::Codex => outside.sources.push(off(agent, "codex_cli")),
        }
    }
    outside
}

/// `codex`, or the program's name for any other agent, as the sidebar names it.
fn agent_id(command: &[String]) -> String {
    if ade_core::agents::speaks_codex(command) {
        return "codex".into();
    }
    let name = ade_core::agents::name(command).to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_string()
}

/// The replies of one window session log: tokens of each turn, and the cost the agent reported as the step of its
/// running total. A session whose agent is the Agent CLI is counted from the CLI's own journal instead.
fn ade_recs(meta: &SessionMeta, records: Vec<event::Record>, from: u64, to: u64) -> Vec<Rec> {
    let provider = agent_id(&meta.command);
    let mut model = String::from("unknown");
    let mut running: Option<f64> = None;
    let mut pending = 0.0;
    let mut recs = Vec::new();
    for record in event::retire(records) {
        match record.event {
            Event::Config { options } => {
                if let Some(option) = options.iter().find(|option| option.category == "model" || option.id == "model").filter(|option| !option.current.is_empty()) {
                    model = option.current.clone();
                }
            }
            Event::Usage { cost: Some(total), .. } if total.is_finite() => {
                // A smaller total is a new process counting from zero, not a refund.
                let step = match running {
                    Some(before) if total >= before => total - before,
                    _ => total,
                };
                running = Some(total);
                pending += step.max(0.0);
            }
            Event::TurnEnd { tokens, .. } => {
                let billed = (pending > 0.0).then_some(pending);
                pending = 0.0;
                if !(from..to).contains(&record.at) || (tokens.is_none() && billed.is_none()) {
                    continue;
                }
                let tokens = tokens.unwrap_or_default();
                recs.push(Rec {
                    at: record.at,
                    provider: provider.clone(),
                    model: model.clone(),
                    input: tokens.input,
                    output: tokens.output,
                    cache_read: tokens.cached,
                    cache_write: tokens.read().saturating_sub(tokens.input + tokens.cached),
                    billed,
                    ..Rec::default()
                });
            }
            _ => {}
        }
    }
    recs
}

#[derive(Debug, Clone, Default, PartialEq)]
struct BucketDetails {
    reasoning: u64,
    priced_cached: u64,
    savings: f64,
}

#[derive(Default)]
struct BucketAcc {
    details: BucketDetails,
    tokens: UsageTokens,
    cost: f64,
    missing_cache_rate: bool,
    records: u32,
    reported: u32,
    priced: u32,
    custom: u32,
    unpriced: u32,
    unpriced_tokens: UsageTokens,
    sessions: HashSet<String>,
}

struct RowAcc {
    id: String,
    cli_session: String,
    title: String,
    project: String,
    providers: BTreeSet<String>,
    tokens: UsageTokens,
    cost: f64,
    unpriced: u32,
    records: u32,
    first_at: u64,
    last_at: u64,
    origin: UsageOrigin,
    subagents: u32,
}

fn folder_name(cwd: &str) -> String {
    Path::new(cwd).file_name().and_then(|name| name.to_str()).unwrap_or_default().to_string()
}

fn title_of(meta: &SessionMeta) -> String {
    ade_core::sidebar::title(meta)
}

/// The session whose row a journal's replies go to: its parent's, when that has replies in the window, else its own.
/// A cycle or an absurd depth stops at the journal itself.
fn root_of<'a>(with_replies: &HashMap<&str, &'a Journal>, journal: &'a Journal) -> &'a str {
    let mut current = journal;
    for _ in 0..16 {
        match with_replies.get(current.parent.as_str()) {
            Some(parent) if parent.id != journal.id && parent.id != current.id => current = parent,
            _ => break,
        }
    }
    current.id.as_str()
}

/// What the window shows for `edges`: see the module docs.
#[cfg(test)]
fn summarize(paths: &Paths, edges: &[u64]) -> UsageSummary {
    report(paths, &UsageSummaryInput { edges: edges.to_vec(), aliases: None, prices: None }, edges[edges.len() - 1])
}

fn usage_settings(paths: &Paths) -> Value {
    std::fs::read(paths.root.join("settings.json")).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or_default()
}

/// Bound the read, never the source journals. Increasing retention makes older records visible again.
fn history_start(settings: &Value, now: u64) -> u64 {
    let retention = &settings["usageHistoryRetentionDays"];
    if retention == "unlimited" {
        return 0;
    }
    let days = retention.as_u64().filter(|days| *days > 0).unwrap_or(92);
    now.saturating_sub(days.saturating_mul(DAY_MS))
}

fn report(paths: &Paths, input: &UsageSummaryInput, now: u64) -> UsageSummary {
    let edges = &input.edges;
    let settings = usage_settings(paths);
    let filter = &settings["usageModelFilter"];
    let include = Selectors::parse(&filter["include"]);
    let exclude = Selectors::parse(&filter["exclude"]);
    let prices: HashMap<_, _> = input.prices.iter().flatten().filter_map(|(id, rates)| Some((id.as_str(), rates.price()?))).collect();
    let started = Instant::now();
    let to = edges[edges.len() - 1];
    let from = history_start(&settings, now).clamp(edges[0], to);
    let catalog = load_catalog(&paths.catalog);
    let (mut journals, mut cli) = scan_cli(&paths.cli_sessions, from, to);
    cli.duplicate_records = dedup(&mut journals);
    // Another agent's history only for an agent the user allowed. A session this window ran for that agent is covered
    // by the agent's own history like it is by the CLI's journal, so its replies count once.
    let outside = scan_outside(paths, from, to);
    journals.extend(outside.journals);
    journals.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));

    let by_cli: HashMap<&str, &SessionMeta> = paths.metas.iter().filter(|meta| !meta.agent_session.is_empty()).map(|meta| (meta.agent_session.as_str(), meta)).collect();
    // Every session this window and the CLI know under one identity: the CLI's journals first, then the logs of the
    // sessions that no journal covers.
    let mut sessions: Vec<(String, Vec<Rec>, RowAcc)> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    let journal_ids: HashSet<&str> = journals.iter().map(|journal| journal.id.as_str()).collect();
    let with_replies: HashMap<&str, &Journal> = journals.iter().filter(|journal| !journal.recs.is_empty()).map(|journal| (journal.id.as_str(), journal)).collect();
    // A subagent's replies belong to the session that started it, when that one has replies in the window too.
    for journal in journals.iter().filter(|journal| !journal.recs.is_empty() && root_of(&with_replies, journal) == journal.id) {
        let meta = by_cli.get(journal.id.as_str());
        let title = meta.map(|meta| meta.title.clone()).filter(|title| !title.is_empty()).or_else(|| (!journal.name.is_empty()).then(|| journal.name.clone())).unwrap_or_else(|| {
            let short: String = journal.id.chars().take(8).collect();
            if journal.parent.is_empty() { format!("Session {short}") } else { format!("Subagent {short}") }
        });
        let cwd = if journal.cwd.is_empty() { meta.map(|meta| meta.cwd.clone()).unwrap_or_default() } else { journal.cwd.clone() };
        let row = RowAcc {
            id: meta.map(|meta| meta.id.clone()).unwrap_or_default(),
            cli_session: journal.id.clone(),
            title,
            project: folder_name(&cwd),
            providers: BTreeSet::new(),
            tokens: UsageTokens::default(),
            cost: 0.0,
            unpriced: 0,
            records: 0,
            first_at: u64::MAX,
            last_at: 0,
            origin: journal.origin,
            subagents: 0,
        };
        at.insert(journal.id.as_str(), sessions.len());
        sessions.push((format!("cli:{}", journal.id), journal.recs.clone(), row));
    }
    for journal in journals.iter().filter(|journal| !journal.recs.is_empty() && root_of(&with_replies, journal) != journal.id) {
        let index = at[root_of(&with_replies, journal)];
        sessions[index].1.extend(journal.recs.iter().cloned());
        sessions[index].2.subagents += 1;
    }

    // Sessions of other agents, and of the CLI when its journal is gone: their own logs.
    let mut ade =
        UsageSource { kind: "ade_sessions".into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None };
    let covered =
        |meta: &SessionMeta| !meta.agent_session.is_empty() && (journal_ids.contains(meta.agent_session.as_str()) || paths.cli_sessions.join(format!("{}.jsonl", meta.agent_session)).exists());
    let candidates: Vec<&SessionMeta> = paths.metas.iter().filter(|meta| meta.updated >= from && !covered(meta)).collect();
    for meta in candidates {
        let path = paths.root.join("sessions").join(format!("{}.log", meta.id));
        match store::try_read_records(&path) {
            Ok(records) => {
                ade.scanned_files += 1;
                let recs = ade_recs(meta, records, from, to);
                if recs.is_empty() {
                    continue;
                }
                let key = format!("ade:{}", meta.id);
                let row = RowAcc {
                    id: meta.id.clone(),
                    cli_session: String::new(),
                    title: title_of(meta),
                    project: folder_name(meta.project()),
                    providers: BTreeSet::new(),
                    tokens: UsageTokens::default(),
                    cost: 0.0,
                    unpriced: 0,
                    records: 0,
                    first_at: u64::MAX,
                    last_at: 0,
                    origin: UsageOrigin::Ade,
                    subagents: 0,
                };
                sessions.push((key, recs, row));
            }
            Err(_) => ade.skipped_files += 1,
        }
    }
    if paths.metas.is_empty() {
        ade.status = UsageStatus::Missing;
        ade.message = Some("No sessions have been opened in Agent yet.".into());
    } else if ade.skipped_files > 0 {
        ade.status = UsageStatus::Partial;
        ade.message = Some(format!("{} Agent session logs could not be read and were left out. Totals may be incomplete. Refresh to read again.", ade.skipped_files));
    }

    let mut buckets: BTreeMap<(u32, String, String), BucketAcc> = BTreeMap::new();
    for (key, recs, row) in &mut sessions {
        for rec in recs.iter() {
            if include.as_ref().is_some_and(|set| !set.matches(rec)) || exclude.as_ref().is_some_and(|set| set.matches(rec)) {
                continue;
            }
            let model = input.aliases.as_ref().and_then(|aliases| aliases.get(&rec.model)).filter(|id| !id.trim().is_empty()).unwrap_or(&rec.model);
            let index = edges.partition_point(|edge| *edge <= rec.at).saturating_sub(1) as u32;
            let acc = buckets.entry((index, rec.provider.clone(), model.clone())).or_default();
            let (known, source) = match (rec.billed, price(&catalog.entries, model), prices.get(model.as_str())) {
                (Some(billed), found, custom) => {
                    acc.reported += 1;
                    (Some(billed), found.or(custom))
                }
                (None, Some(found), _) => {
                    acc.priced += 1;
                    (Some(cost(rec, found)), Some(found))
                }
                (None, None, Some(custom)) => {
                    acc.custom += 1;
                    let rates = custom.base;
                    let amount = rec.input as f64 * rates.input + rec.output as f64 * rates.output + rec.cache_read as f64 * rates.cache_read + rec.cache_write as f64 * rates.cache_write;
                    (Some(amount), Some(custom))
                }
                (None, None, None) => {
                    acc.unpriced += 1;
                    acc.unpriced_tokens.add(rec);
                    row.unpriced += 1;
                    (None, None)
                }
            };
            acc.tokens.add(rec);
            acc.details.reasoning += rec.reasoning;
            acc.cost += known.unwrap_or(0.0);
            if let Some(found) = source {
                acc.details.savings += savings(rec, found);
                acc.details.priced_cached += rec.cache_read;
            } else if rec.cache_read > 0 {
                acc.missing_cache_rate = true;
            }
            acc.records += 1;
            acc.sessions.insert(key.clone());
            row.tokens.add(rec);
            row.cost += known.unwrap_or(0.0);
            row.records += 1;
            row.first_at = row.first_at.min(rec.at);
            row.last_at = row.last_at.max(rec.at);
            row.providers.insert(rec.provider.clone());
        }
    }
    let buckets: Vec<UsageBucket> = buckets
        .into_iter()
        .map(|((index, provider, model), acc)| UsageBucket {
            index,
            provider,
            model,
            tokens: acc.tokens,
            cost_usd: acc.cost,
            cache_savings_usd: (!acc.missing_cache_rate).then_some(acc.details.savings),
            details: acc.details,
            records: acc.records,
            reported_records: acc.reported,
            priced_records: acc.priced,
            custom_records: acc.custom,
            unpriced_records: acc.unpriced,
            unpriced_tokens: acc.unpriced_tokens,
            sessions: acc.sessions.len() as u32,
        })
        .collect();

    // A subagent's key points at its parent's row: the row is listed once.
    let mut rows: Vec<RowAcc> = sessions.into_iter().map(|(_, _, row)| row).filter(|row| row.records > 0).collect();
    let mut sources = vec![cli, ade];
    sources.extend(outside.sources);
    let distinct = |origin: UsageOrigin, provider: Option<&str>| rows.iter().filter(|row| row.origin == origin && provider.is_none_or(|provider| row.providers.contains(provider))).count() as u32;
    for source in &mut sources {
        source.distinct_sessions = match source.kind.as_str() {
            "agent_cli" => distinct(UsageOrigin::AgentCli, None),
            "claude_code" => distinct(UsageOrigin::Outside, Some("claude")),
            "codex_cli" => distinct(UsageOrigin::Outside, Some("codex")),
            _ => distinct(UsageOrigin::Ade, None),
        };
    }
    rows.sort_by(|a, b| b.tokens.total().cmp(&a.tokens.total()).then(b.last_at.cmp(&a.last_at)).then(a.cli_session.cmp(&b.cli_session)).then(a.id.cmp(&b.id)));
    let sessions_total = rows.len() as u32;
    let sessions = rows
        .into_iter()
        .take(MAX_SESSIONS)
        .map(|row| UsageSessionRow {
            id: row.id,
            cli_session: row.cli_session,
            title: row.title,
            project: row.project,
            providers: row.providers.into_iter().collect(),
            tokens: row.tokens,
            cost_usd: row.cost,
            unpriced_records: row.unpriced,
            records: row.records,
            first_at: row.first_at,
            last_at: row.last_at,
            origin: row.origin,
            subagents: row.subagents,
        })
        .collect();

    UsageSummary {
        read_at: store::now_ms(),
        since: from,
        until: to,
        buckets,
        sessions,
        sessions_total,
        sources,
        pricing: UsagePricing {
            status: if catalog.available { UsagePricingStatus::Cached } else { UsagePricingStatus::Unavailable },
            fetched_at: catalog.fetched_at,
            known_models: catalog.entries.iter().filter(|entry| entry.price.is_some()).count() as u32,
        },
        scan_ms: started.elapsed().as_millis() as u64,
    }
}

/// The ids on the edges must be a window this reads, so a bad request fails before any file is opened.
pub fn check(edges: &[u64]) -> Result<(), String> {
    if edges.len() < 2 || edges.len() > MAX_EDGES {
        return Err(format!("A usage window needs between 2 and {MAX_EDGES} bucket edges, got {}. Nothing was read. Choose a period again.", edges.len()));
    }
    if edges.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("The usage window's bucket edges must rise strictly. Nothing was read. Choose a period again.".into());
    }
    if edges[edges.len() - 1] - edges[0] > MAX_SPAN_MS {
        return Err("A usage window spans at most 400 days. Nothing was read. Choose a shorter period.".into());
    }
    Ok(())
}

fn mask(account: &str) -> String {
    let chars: Vec<char> = account.chars().collect();
    if chars.len() >= 8 {
        format!("…{}", chars[chars.len() - 4..].iter().collect::<String>())
    } else {
        // Too short to show any of it: a stable tag tells two accounts apart.
        format!("#{:04x}", account.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)) & 0xffff)
    }
}

/// Named accounts can appear on multiple hosts. Default logins have no shared identity across hosts.
#[derive(PartialOrd, Ord, PartialEq, Eq)]
struct LimitKey {
    provider: String,
    account: String,
    host: String,
}

impl LimitKey {
    fn new(provider: &str, meta: Option<&SessionMeta>) -> Self {
        let account = meta.map_or("", |meta| meta.account.trim());
        let host = if account.is_empty() { meta.and_then(SessionMeta::remote_host).unwrap_or_default() } else { "" };
        Self { provider: provider.into(), account: account.into(), host: host.into() }
    }

    /// The login that reported these limits is not the one the account uses now.
    fn replaced(&self, chatgpt: &BTreeSet<String>) -> bool {
        self.provider == "codex" && self.host.is_empty() && chatgpt.contains(&self.account)
    }

    fn tag(&self) -> String {
        if self.account.is_empty() { String::new() } else { mask(&self.account) }
    }
}

/// The limits agents reported lately and what the CLI's accounts spent in its 5 h and 7 d windows.
pub fn limits(paths: &Paths, now: u64) -> Result<UsageLimits, String> {
    let mut groups: BTreeMap<LimitKey, UsageLimitGroup> = BTreeMap::new();
    let mut metas: Vec<&SessionMeta> = paths.metas.iter().filter(|meta| meta.updated + LIMIT_AGE_MS >= now).collect();
    metas.sort_by_key(|meta| std::cmp::Reverse(meta.updated));
    for meta in metas.into_iter().take(LIMIT_SESSIONS) {
        // Missing logs are empty. A failed read must not replace the last known limits with an incomplete snapshot.
        let records = store::try_read_records(&paths.root.join("sessions").join(format!("{}.log", meta.id))).map_err(|_| "Cannot read a session log. Nothing was changed. Refresh to try again.")?;
        let last = event::retire(records).into_iter().rev().find_map(|record| match record.event {
            Event::Limits { limits } if (!limits.windows.is_empty() || !limits.credits.is_empty() || limits.reached) && record.at + LIMIT_AGE_MS >= now => Some((record.at, limits)),
            _ => None,
        });
        let Some((observed_at, limits)) = last else { continue };
        let provider = agent_id(&meta.command);
        let key = LimitKey::new(&provider, Some(meta));
        if key.replaced(&paths.chatgpt) || groups.get(&key).is_some_and(|group| group.observed_at >= observed_at) {
            continue;
        }
        let account = key.tag();
        groups.insert(
            key,
            UsageLimitGroup {
                account,
                provider,
                session: meta.id.clone(),
                title: title_of(meta),
                observed_at,
                windows: limits
                    .windows
                    .into_iter()
                    .map(|window| UsageLimitWindow { window: window.window, used: if window.used.is_finite() { window.used.clamp(0.0, 1000.0) } else { 0.0 }, resets_at: window.resets_at })
                    .collect(),
                credits: limits.credits,
                reached: limits.reached,
            },
        );
    }

    let (from, to) = (now.saturating_sub(LIMIT_AGE_MS).max(history_start(&usage_settings(paths), now)), now.saturating_add(1));
    let (mut journals, cli) = scan_cli(&paths.cli_sessions, from, to);
    dedup(&mut journals);
    let mut accounts: BTreeMap<(String, String), UsageAccountRow> = BTreeMap::new();
    for rec in journals.iter().flat_map(|journal| &journal.recs).filter(|rec| !rec.account.is_empty()) {
        let row = accounts.entry((rec.provider.clone(), rec.account.clone())).or_insert_with(|| UsageAccountRow {
            provider: rec.provider.clone(),
            account: mask(&rec.account),
            requests_5h: 0,
            requests_7d: 0,
            tokens_5h: 0,
            tokens_7d: 0,
            first_at: u64::MAX,
            last_at: 0,
        });
        let mut tokens = UsageTokens::default();
        tokens.add(rec);
        row.requests_7d += 1;
        row.tokens_7d += tokens.total();
        if rec.at + 5 * 60 * 60 * 1000 >= now {
            row.requests_5h += 1;
            row.tokens_5h += tokens.total();
        }
        row.first_at = row.first_at.min(rec.at);
        row.last_at = row.last_at.max(rec.at);
    }
    let mut accounts: Vec<UsageAccountRow> = accounts.into_values().collect();
    accounts.sort_by(|a, b| b.last_at.cmp(&a.last_at).then(a.provider.cmp(&b.provider)).then(a.account.cmp(&b.account)));

    // Claude Code and Codex, for the agents the user allowed: what they spent here lately, and what Codex last wrote
    // about its limits. Claude Code writes no percent to its history, so it has only the spending.
    let outside = scan_outside(paths, from, to);
    let mut local: BTreeMap<String, UsageLocalRow> = BTreeMap::new();
    for rec in outside.journals.iter().flat_map(|journal| &journal.recs) {
        let row = local.entry(rec.provider.clone()).or_insert_with(|| UsageLocalRow { provider: rec.provider.clone(), requests_5h: 0, requests_7d: 0, tokens_5h: 0, tokens_7d: 0, last_at: 0 });
        let mut tokens = UsageTokens::default();
        tokens.add(rec);
        row.requests_7d += 1;
        row.tokens_7d += tokens.total();
        if rec.at + 5 * 60 * 60 * 1000 >= now {
            row.requests_5h += 1;
            row.tokens_5h += tokens.total();
        }
        row.last_at = row.last_at.max(rec.at);
    }
    if let Some(observed) = outside.observed.filter(|observed| observed.at + LIMIT_AGE_MS >= now) {
        let provider = "codex".to_string();
        let meta = paths.metas.iter().find(|meta| !observed.session.is_empty() && meta.agent_session == observed.session && ade_core::agents::speaks_codex(&meta.command));
        let key = LimitKey::new(&provider, meta);
        if !key.replaced(&paths.chatgpt) && !groups.get(&key).is_some_and(|group| group.observed_at >= observed.at) {
            let account = key.tag();
            groups.insert(
                key,
                UsageLimitGroup {
                    account,
                    provider,
                    // Not one of this window's sessions: nothing to open.
                    session: String::new(),
                    title: if observed.cwd.is_empty() { "Codex history".into() } else { format!("Codex history, {}", folder_name(&observed.cwd)) },
                    observed_at: observed.at,
                    windows: observed.windows.into_iter().map(|(window, used, resets_at)| UsageLimitWindow { window, used: used.clamp(0.0, 1000.0), resets_at }).collect(),
                    credits: String::new(),
                    reached: observed.reached,
                },
            );
        }
    }
    let mut sources = vec![cli];
    sources.extend(outside.sources);
    Ok(UsageLimits { read_at: now, groups: groups.into_values().collect(), accounts, local: local.into_values().collect(), sources, chatgpt: !paths.chatgpt.is_empty() })
}

fn paths(store: &Mutex<Store>) -> Result<Paths, String> {
    let home = std::env::home_dir().ok_or("Agent cannot find your home folder, so no usage was read. Check the HOME setting, then refresh.")?;
    let (root, metas, chatgpt) = {
        let store = store.lock().unwrap();
        (store.root.clone(), store.sessions(), crate::providers::chatgpt::connected(&store))
    };
    let (claude, codex) = outside_dirs(&home, |name| std::env::var(name).ok());
    let access = access::read(&root);
    Ok(Paths { cli_sessions: home.join(".agents/sessions"), catalog: home.join(".agents/cache/models.json"), root, metas, claude, codex, access, chatgpt })
}

/// Where the agents keep their history: their own variables when set to an absolute folder, else under the home folder.
fn outside_dirs(home: &Path, var: impl Fn(&str) -> Option<String>) -> (PathBuf, PathBuf) {
    let chosen = |name: &str, default: &str, sub: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(default)).join(sub);
    (chosen("CLAUDE_CONFIG_DIR", ".claude", "projects"), chosen("CODEX_HOME", ".codex", "sessions"))
}

/// Tokens, cost and sessions per bucket of `input.edges`.
#[tauri::command]
pub async fn usage_summary(store: State<'_, Mutex<Store>>, input: UsageSummaryInput) -> Result<UsageSummary, String> {
    check(&input.edges)?;
    let paths = paths(&store)?;
    tauri::async_runtime::spawn_blocking(move || report(&paths, &input, store::now_ms()))
        .await
        .map_err(|error| format!("Reading usage stopped early ({error}). Nothing was changed. Refresh to try again."))
}

/// The last limits an agent reported, and what the CLI's accounts spent lately.
#[tauri::command]
pub async fn usage_limits(store: State<'_, Mutex<Store>>) -> Result<UsageLimits, String> {
    let paths = paths(&store)?;
    tauri::async_runtime::spawn_blocking(move || limits(&paths, store::now_ms()))
        .await
        .map_err(|error| format!("Reading limits stopped early ({error}). Nothing was changed. Refresh to try again."))?
}

fn root(store: &Mutex<Store>) -> PathBuf {
    store.lock().unwrap().root.clone()
}

/// Which agents' own history the user allowed the page to read. Opens nothing but the answers' file.
#[tauri::command]
pub async fn usage_access(store: State<'_, Mutex<Store>>) -> Result<UsageAccess, String> {
    let root = root(&store);
    tauri::async_runtime::spawn_blocking(move || access::read(&root)).await.map_err(|error| format!("Reading usage access stopped early ({error}). Nothing was changed. Try again."))
}

/// Records the user's answers: allow or revoke, per agent. A revoked agent's history is not opened from then on.
#[tauri::command]
pub async fn usage_access_set(store: State<'_, Mutex<Store>>, input: UsageAccessInput) -> Result<UsageAccess, String> {
    let root = root(&store);
    tauri::async_runtime::spawn_blocking(move || {
        let result = access::write(&root, &input.choices, store::now_ms())?;
        if !result.allows(UsageAgent::Claude) {
            credits::clear_claude();
        }
        Ok(result)
    })
    .await
    .map_err(|error| format!("Saving usage access stopped early ({error}). Nothing was changed. Try again."))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{Limit, Limits, Record, Tokens};
    use serde_json::json;

    const H: u64 = 60 * 60 * 1000;

    struct Home {
        dir: tempfile::TempDir,
    }

    impl Home {
        fn new() -> Self {
            let home = Self { dir: tempfile::tempdir().unwrap() };
            std::fs::create_dir_all(home.dir.path().join("cli")).unwrap();
            home
        }

        fn paths(&self, metas: Vec<SessionMeta>) -> Paths {
            let root = self.dir.path().join("app");
            let access = access::read(&root);
            Paths {
                cli_sessions: self.dir.path().join("cli"),
                catalog: self.dir.path().join("models.json"),
                claude: self.dir.path().join("claude"),
                codex: self.dir.path().join("codex"),
                access,
                root,
                metas,
                chatgpt: BTreeSet::new(),
            }
        }

        fn journal(&self, id: &str, lines: &[Value]) {
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(self.dir.path().join("cli").join(format!("{id}.jsonl")), text).unwrap();
        }

        fn catalog(&self, models: Value) {
            std::fs::write(self.dir.path().join("models.json"), models.to_string()).unwrap();
        }
    }

    fn header(at: u64, cwd: &str) -> Value {
        json!({"type": "session", "id": "x", "cwd": cwd, "model": "opus", "timestamp": at})
    }

    fn usage(model: &str, at: u64, input: u64, output: u64, extra: Value) -> Value {
        let mut entry = json!({"type": "usage", "model": model, "timestamp": at, "input": input, "output": output, "cache_read": 0, "cache_write": 0});
        for (key, value) in extra.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    }

    fn catalog_with(id: &str, price: Value) -> Value {
        json!([{"provider": "openrouter", "id": id, "name": id, "context_window": 1, "max_tokens": 1, "accounts": [], "price": price, "async_tools": false, "default_effort": null, "efforts": []}])
    }

    fn total(summary: &UsageSummary) -> u64 {
        summary.buckets.iter().map(|bucket| bucket.tokens.total()).sum()
    }

    #[test]
    fn retention_is_inclusive_and_never_extends_the_requested_period() {
        let home = Home::new();
        let paths = home.paths(vec![]);
        std::fs::create_dir_all(&paths.root).unwrap();
        let now = 100 * DAY_MS;
        let cutoff = now - 92 * DAY_MS;
        home.journal("a", &[header(1, "/work"), usage("m", cutoff - 1, 10, 0, json!({})), usage("m", cutoff, 5, 0, json!({}))]);
        let input = UsageSummaryInput { edges: vec![0, now], aliases: None, prices: None };
        assert_eq!(total(&report(&paths, &input, now)), 5);
        for value in [json!(0), json!(-1), json!(1.5), json!("92"), Value::Null] {
            assert_eq!(history_start(&json!({"usageHistoryRetentionDays":value}), now), cutoff);
        }
        let set = |days: Value| std::fs::write(paths.root.join("settings.json"), json!({"usageHistoryRetentionDays": days}).to_string()).unwrap();
        set(json!(1));
        assert_eq!(total(&report(&paths, &input, now)), 0);
        let expired = report(&paths, &UsageSummaryInput { edges: vec![0, cutoff], aliases: None, prices: None }, now);
        assert_eq!((expired.since, expired.until, expired.sessions_total), (cutoff, cutoff, 0));
        set(json!("unlimited"));
        assert_eq!(total(&report(&paths, &input, now)), 15);
        assert_eq!(total(&summarize(&paths, &[cutoff, now])), 5);
    }

    #[test]
    fn filters_original_models_before_aliases_and_keeps_custom_prices_in_sessions() {
        let home = Home::new();
        let paths = home.paths(vec![]);
        std::fs::create_dir_all(&paths.root).unwrap();
        let settings = paths.root.join("settings.json");
        home.journal(
            "a",
            &[
                header(1, "/work"),
                usage("short", 100, 1_000_000, 10, json!({"provider":"one", "cache_read":500_000})),
                usage("short", 200, 1, 0, json!({"provider":"two"})),
                usage("canonical", 300, 2, 0, json!({"provider":"one"})),
                usage("short", 400, 3, 0, json!({"provider":"one", "billed":7.0})),
            ],
        );
        let mut input = UsageSummaryInput {
            edges: vec![0, 1000],
            aliases: Some(HashMap::from([("short".into(), "canonical".into())])),
            prices: Some(HashMap::from([("canonical".into(), CustomPrice { input: 4.0, output: 0.0, cache_read: 2.0, cache_write: 0.0 })])),
        };
        let filtered = |filter: Value| {
            std::fs::write(&settings, json!({"usageModelFilter": filter}).to_string()).unwrap();
        };
        filtered(json!({"include":[false, {"model":" short "}], "exclude":[{"model":"short","provider":"two"}, {"model":"short","provider":42}]}));
        let result = report(&paths, &input, input.edges[1]);
        assert_eq!(result.buckets.len(), 1);
        let bucket = &result.buckets[0];
        assert_eq!((&*bucket.model, &*bucket.provider, bucket.records), ("canonical", "one", 2));
        assert_eq!((bucket.custom_records, bucket.reported_records, bucket.unpriced_records), (1, 1, 0));
        assert_eq!((bucket.cost_usd, bucket.cache_savings_usd), (12.0, Some(1.0)));
        assert_eq!((result.sessions[0].cost_usd, result.sessions[0].unpriced_records), (12.0, 0));
        input.prices.as_mut().unwrap().insert("canonical".into(), CustomPrice { input: 0.0, output: 0.0, cache_read: 0.0, cache_write: 0.0 });
        let free = report(&paths, &input, input.edges[1]);
        assert_eq!((free.sessions[0].cost_usd, free.sessions[0].unpriced_records), (7.0, 0));
        filtered(json!({"include":[]}));
        assert_eq!(report(&paths, &input, input.edges[1]).sessions_total, 0);
        filtered(json!({"include":[null, {"model":" "}, "broken"], "exclude":"one"}));
        assert_eq!(report(&paths, &input, input.edges[1]).sessions[0].records, 4);
        filtered(json!({"include":[{"model":"short", "provider":"two"}]}));
        assert_eq!(report(&paths, &input, input.edges[1]).sessions[0].records, 1);
    }

    // USG-01
    #[test]
    fn a_bucket_includes_its_start_and_excludes_its_end() {
        let home = Home::new();
        home.journal(
            "a",
            &[
                header(1, "/work/api"),
                usage("m", 99, 1, 0, json!({})),
                usage("m", 100, 10, 0, json!({})),
                usage("m", 199, 20, 0, json!({})),
                usage("m", 200, 40, 0, json!({})),
                usage("m", 0, 80, 0, json!({})),
            ],
        );
        let summary = summarize(&home.paths(vec![]), &[100, 200]);
        assert_eq!(summary.buckets.iter().map(|bucket| (bucket.index, bucket.tokens.uncached_input)).collect::<Vec<_>>(), vec![(0, 30)]);
        // The record without a time cannot be placed: it is reported, not dropped silently.
        assert_eq!(summary.sources[0].malformed_records, 1);
        assert_eq!(summary.sources[0].status, UsageStatus::Partial);
        let two = summarize(&home.paths(vec![]), &[100, 150, 200, 250]);
        assert_eq!(two.buckets.iter().map(|bucket| (bucket.index, bucket.tokens.uncached_input)).collect::<Vec<_>>(), vec![(0, 10), (1, 20), (2, 40)]);
    }

    // USG-02
    #[test]
    fn a_billed_cost_wins_and_the_catalog_prices_long_prompts_and_one_hour_writes() {
        let home = Home::new();
        home.catalog(catalog_with("anthropic/claude-opus-5.5", json!({"base": [4e-6, 20e-6, 0.2e-6, 5e-6], "long_prompt": [[1000, [8e-6, 40e-6, 0.4e-6, 10e-6]]]})));
        home.journal(
            "a",
            &[
                header(1, "/w"),
                usage("claude-opus-5-5", 10, 100, 10, json!({"cache_read": 500, "cache_write": 100, "cache_write_1h": 40})),
                usage("claude-opus-5-5", 11, 100, 10, json!({"billed": 0.5})),
                usage("claude-opus-5-5", 12, 1000, 10, json!({})),
            ],
        );
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        let bucket = &summary.buckets[0];
        let short = 100.0 * 4e-6 + 10.0 * 20e-6 + 500.0 * 0.2e-6 + 60.0 * 5e-6 + 40.0 * 2.0 * 4e-6;
        let long = 1000.0 * 8e-6 + 10.0 * 40e-6;
        assert!((bucket.cost_usd - (short + 0.5 + long)).abs() < 1e-12, "{}", bucket.cost_usd);
        assert_eq!((bucket.reported_records, bucket.priced_records, bucket.unpriced_records), (1, 2, 0));
        // Savings are the cache reads at the input rate they avoided.
        assert!((bucket.cache_savings_usd.unwrap() - 500.0 * (4e-6 - 0.2e-6)).abs() < 1e-12);
        assert_eq!((summary.pricing.status, summary.pricing.known_models), (UsagePricingStatus::Cached, 1));
    }

    // USG-02
    #[test]
    fn a_request_with_no_price_keeps_its_tokens_and_never_reads_as_free() {
        let home = Home::new();
        home.journal("a", &[header(1, "/w"), usage("mystery", 10, 7, 3, json!({})), usage("mystery", 11, 1, 1, json!({"billed": 0.25}))]);
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        let bucket = &summary.buckets[0];
        assert_eq!((bucket.unpriced_records, bucket.reported_records), (1, 1));
        assert_eq!(bucket.tokens.total(), 12);
        assert_eq!(bucket.unpriced_tokens, UsageTokens { uncached_input: 7, output: 3, ..UsageTokens::default() });
        assert_eq!(bucket.cost_usd, 0.25);
        assert_eq!(summary.pricing.status, UsagePricingStatus::Unavailable);
        assert_eq!(summary.sessions[0].unpriced_records, 1);
    }

    // USG-03
    #[test]
    fn a_copied_session_counts_each_reply_once_and_the_original_keeps_it() {
        let home = Home::new();
        let reply = usage("m", 10, 5, 1, json!({"id": "msg_1"}));
        home.journal("original", &[header(1, "/w"), reply.clone(), usage("m", 11, 7, 1, json!({"id": "msg_2"}))]);
        home.journal("copy", &[header(5, "/w"), reply, usage("m", 20, 3, 0, json!({"id": "msg_3"}))]);
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!(total(&summary), (5 + 1) + (7 + 1) + 3);
        assert_eq!(summary.sources[0].duplicate_records, 1);
        let rows: HashMap<_, _> = summary.sessions.iter().map(|row| (row.cli_session.as_str(), row.tokens.total())).collect();
        assert_eq!((rows["original"], rows["copy"]), (14, 3));
        // A reply without an id cannot be told from another: both count.
        home.journal("plain", &[header(1, "/w"), usage("m", 30, 1, 0, json!({})), usage("m", 30, 1, 0, json!({}))]);
        assert_eq!(total(&summarize(&home.paths(vec![]), &[0, 1000])), 14 + 3 + 2);
    }

    // USG-04
    #[test]
    fn a_write_in_progress_bad_lines_and_foreign_bytes_do_not_stop_the_read() {
        let home = Home::new();
        let mut bytes = Vec::new();
        for line in [header(1, "/w"), usage("m", 10, 4, 0, json!({}))] {
            bytes.extend(format!("{line}\n").into_bytes());
        }
        bytes.extend(b"{\"type\":\"usage\",\"model\":\n");
        bytes.extend(b"\xff\xfe not json at all\n");
        bytes.extend(format!("{}\n", json!({"type": "future_entry", "x": 1})).into_bytes());
        bytes.extend(format!("{}\n", json!({"type": "message", "message": {"content": "\"type\":\"usage\" in prose"}})).into_bytes());
        bytes.extend(format!("{}\n", usage("m", 11, 6, 0, json!({}))).into_bytes());
        // The last line is still being written.
        bytes.extend(format!("{}", usage("m", 12, 1000, 0, json!({}))).into_bytes());
        std::fs::write(home.dir.path().join("cli/a.jsonl"), bytes).unwrap();
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!(total(&summary), 10);
        assert_eq!(summary.sources[0].malformed_records, 1);
        assert_eq!(summary.sources[0].status, UsageStatus::Partial);
        assert!(summary.sources[0].message.as_deref().unwrap().contains("Refresh to read again"));
    }

    // USG-04
    #[test]
    fn spaced_json_from_an_imported_journal_is_read_too() {
        let home = Home::new();
        std::fs::write(
            home.dir.path().join("cli/imported.jsonl"),
            "{\"type\": \"session\", \"cwd\": \"/w/site\", \"timestamp\": 1}\n{\"type\": \"usage\", \"model\": \"m\", \"timestamp\": 10, \"input\": 9, \"output\": 1}\n",
        )
        .unwrap();
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!((total(&summary), summary.sessions[0].project.as_str()), (10, "site"));
    }

    // USG-05
    #[test]
    fn a_missing_folder_is_missing_and_an_unreadable_file_leaves_the_rest() {
        let home = Home::new();
        let mut paths = home.paths(vec![]);
        paths.cli_sessions = home.dir.path().join("nothing-here");
        let summary = summarize(&paths, &[0, 1000]);
        assert_eq!((summary.sources[0].status, summary.buckets.len(), summary.sessions_total), (UsageStatus::Missing, 0, 0));
        assert!(summary.sources[0].message.is_some());

        home.journal("fine", &[header(1, "/w"), usage("m", 10, 4, 0, json!({}))]);
        // A directory named like a journal cannot be read as one.
        std::fs::create_dir(home.dir.path().join("cli/broken.jsonl")).unwrap();
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!(total(&summary), 4);
        assert_eq!((summary.sources[0].status, summary.sources[0].skipped_files), (UsageStatus::Partial, 1));
    }

    // USG-05
    #[test]
    fn a_journal_untouched_since_the_window_opened_is_not_read() {
        let home = Home::new();
        home.journal("old", &[header(1, "/w"), usage("m", 10, 4, 0, json!({}))]);
        let future = store::now_ms() + 10 * DAY_MS;
        let summary = summarize(&home.paths(vec![]), &[future, future + H]);
        assert_eq!((summary.sources[0].scanned_files, summary.sources[0].skipped_files), (0, 1));
    }

    // USG-06
    #[test]
    fn a_subagent_joins_its_parent_and_a_lone_one_keeps_its_row() {
        let home = Home::new();
        home.journal("parent", &[header(1, "/w/app"), json!({"type": "session_info", "name": "Fix login"}), usage("m", 10, 10, 0, json!({}))]);
        home.journal("child", &[header(2, "/w/app"), json!({"type": "parent", "session": "parent"}), usage("m", 11, 5, 0, json!({}))]);
        home.journal("orphan", &[header(3, "/w/app"), json!({"type": "parent", "session": "gone"}), usage("m", 12, 2, 0, json!({}))]);
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!(total(&summary), 17);
        let parent = summary.sessions.iter().find(|row| row.cli_session == "parent").unwrap();
        assert_eq!((parent.tokens.total(), parent.subagents, parent.title.as_str(), parent.project.as_str()), (15, 1, "Fix login", "app"));
        let orphan = summary.sessions.iter().find(|row| row.cli_session == "orphan").unwrap();
        assert_eq!((orphan.tokens.total(), orphan.subagents), (2, 0));
        assert_eq!((summary.sessions_total, summary.sources[0].distinct_sessions), (2, 2));
    }

    fn log(root: &Path, id: &str, command: &[&str], events: Vec<Event>, agent_session: &str) -> SessionMeta {
        let mut store = Store::open(root).unwrap();
        let meta = SessionMeta {
            id: id.into(),
            updated: 500,
            title: id.into(),
            cwd: "/w/web".into(),
            command: command.iter().map(|part| part.to_string()).collect(),
            agent_session: agent_session.into(),
            ..SessionMeta::default()
        };
        store.save_session(meta.clone()).unwrap();
        let (mut log, _) = store.open_session(id).unwrap();
        let records: Vec<Record> = events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 100 + seq as u64, event }).collect();
        log.append(&records).unwrap();
        drop((log, store));
        meta
    }

    // USG-07
    #[test]
    fn an_ade_session_counts_turn_tokens_and_cost_steps_but_not_a_journals_twin() {
        let home = Home::new();
        let root = home.dir.path().join("app");
        let end = |tokens| Event::TurnEnd { stop_reason: "end_turn".into(), tokens };
        let tokens = |input, output, cached, total| Some(Tokens { input, output, cached, total });
        let codex = log(
            &root,
            "codex-1",
            &["codex", "app-server"],
            vec![
                Event::Config { options: vec![ade_core::event::ConfigOption { id: "model".into(), category: "model".into(), current: "gpt-6".into(), ..Default::default() }] },
                Event::Usage { used: 1, size: 2, cost: Some(0.10) },
                end(tokens(100, 20, 300, 480)),
                // A new process counts from zero: 0.04 is a step, not a refund.
                Event::Usage { used: 1, size: 2, cost: Some(0.04) },
                end(tokens(10, 2, 0, 12)),
                end(tokens(5, 5, 0, 10)),
            ],
            "",
        );
        let twin = log(&root, "cli-twin", &["agent", "acp"], vec![end(tokens(9999, 9, 0, 9999))], "cli-1");
        home.journal("cli-1", &[header(1, "/w/web"), usage("claude-opus-5-5", 150, 7, 3, json!({"provider": "anthropic", "account": "acct-secret-0001"}))]);
        let summary = summarize(&home.paths(vec![codex, twin]), &[0, 1000]);
        let ade: Vec<_> = summary.buckets.iter().filter(|bucket| bucket.provider == "codex").collect();
        assert_eq!(ade.len(), 1);
        let bucket = ade[0];
        assert_eq!(bucket.model, "gpt-6");
        // total 480 = 100 new + 300 cached + 20 output + 60 written to the cache.
        assert_eq!(bucket.tokens, UsageTokens { uncached_input: 115, cached_input: 300, cache_creation: 60, output: 27 });
        assert!((bucket.cost_usd - 0.14).abs() < 1e-12, "{}", bucket.cost_usd);
        assert_eq!((bucket.reported_records, bucket.unpriced_records), (2, 1));
        // The CLI's twin is counted once, from its journal: 10 tokens, not 9999.
        assert_eq!(total(&summary), 115 + 300 + 60 + 27 + 10);
        let ids: Vec<_> = summary.sessions.iter().map(|row| (row.id.as_str(), row.origin)).collect();
        assert!(ids.contains(&("codex-1", UsageOrigin::Ade)) && ids.contains(&("cli-twin", UsageOrigin::AgentCli)), "{ids:?}");
        assert_eq!(summary.sources[1].distinct_sessions, 1);
    }

    // USG-07
    #[test]
    fn retired_turns_do_not_count() {
        let home = Home::new();
        let root = home.dir.path().join("app");
        let end = |input| Event::TurnEnd { stop_reason: "end_turn".into(), tokens: Some(Tokens { input, output: 0, cached: 0, total: input }) };
        // seq 0..=1 is turn one, 2..=3 turn two, then a rewind from seq 2.
        let meta = log(&root, "r", &["codex", "app-server"], vec![Event::TurnStart, end(5), Event::TurnStart, end(50), Event::Rewind { from: 2 }], "");
        assert_eq!(total(&summarize(&home.paths(vec![meta]), &[0, 1000])), 5);
    }

    #[test]
    fn named_logins_follow_the_account_across_hosts_but_unknown_defaults_stay_separate() {
        let home = Home::new();
        let root = home.dir.path().join("app");
        let report = |id, host, account: &str, used, offset| {
            let limits = Limits { windows: vec![Limit { window: "5h".into(), used, resets_at: 99 }], ..Limits::default() };
            let mut events = vec![Event::TurnStart; offset];
            events.push(Event::Limits { limits });
            let mut meta = log(&root, id, &["agent", "serve", "--on", host], events, "");
            meta.account = account.into();
            meta
        };
        let metas = vec![
            report("old", "a", "alpha-1234", 99., 0),
            report("new", "b", "alpha-1234", 20., 1),
            report("other", "a", "beta-1234", 40., 1),
            report("default-a", "a", "", 60., 1),
            report("default-b", "b", "", 80., 1),
        ];
        let result = limits(&home.paths(metas), 500).unwrap();
        let mut sessions: Vec<_> = result.groups.iter().map(|g| g.session.as_str()).collect();
        sessions.sort_unstable();
        assert_eq!(sessions, ["default-a", "default-b", "new", "other"]);
        assert_eq!(result.groups.iter().filter(|g| g.account == "…1234").count(), 2);
        assert!(!serde_json::to_string(&result).unwrap().contains("alpha-1234"));
    }

    // USG-08, USG-09
    #[test]
    fn limits_report_the_last_observation_per_agent_and_accounts_show_only_a_tag() {
        let home = Home::new();
        let root = home.dir.path().join("app");
        let now = 10 * DAY_MS;
        let reported = |used| Event::Limits { limits: Limits { windows: vec![Limit { window: "5h".into(), used, resets_at: 99 }], credits: "$5".into(), reached: used > 99.0 } };
        let mut store = Store::open(&root).unwrap();
        for (id, at, event) in [("old", now - 2 * H, reported(10.0)), ("new", now - H, reported(100.0)), ("stale", now - 8 * DAY_MS, reported(1.0)), ("none", now - H, Event::TurnStart)] {
            store.save_session(SessionMeta { id: id.into(), updated: at, command: vec!["codex".into(), "app-server".into()], ..SessionMeta::default() }).unwrap();
            let (mut log, _) = store.open_session(id).unwrap();
            log.append(&[Record { seq: 0, at, event }]).unwrap();
        }
        let metas = store.sessions();
        drop(store);
        let account = "acct-0123456789-secret-uuid";
        home.journal(
            "c",
            &[
                header(1, "/w"),
                usage("m", now - 6 * H, 1, 1, json!({"provider": "anthropic", "account": account})),
                usage("m", now - 2 * H, 2, 2, json!({"provider": "anthropic", "account": account})),
                usage("m", now - 8 * DAY_MS, 100, 100, json!({"provider": "anthropic", "account": account})),
                usage("m", now - H, 5, 0, json!({"provider": "openrouter"})),
            ],
        );
        let out = limits(&home.paths(metas.clone()), now).unwrap();
        assert_eq!(out.groups.len(), 1);
        let group = &out.groups[0];
        assert_eq!((group.provider.as_str(), group.session.as_str(), group.observed_at, group.reached, group.credits.as_str()), ("codex", "new", now - H, true, "$5"));
        assert_eq!((group.windows[0].window.as_str(), group.windows[0].used, group.windows[0].resets_at), ("5h", 100.0, 99));
        assert_eq!(out.accounts.len(), 1);
        let row = &out.accounts[0];
        assert_eq!((row.provider.as_str(), row.account.as_str(), row.requests_5h, row.requests_7d, row.tokens_5h, row.tokens_7d), ("anthropic", "…uuid", 1, 2, 4, 6));
        assert!(!serde_json::to_string(&out).unwrap().contains(account));
        assert!(!out.chatgpt);
        // The default login runs on its ChatGPT connection now: what the CLI's login reported is not its limit.
        let mut paths = home.paths(metas);
        paths.chatgpt.insert(String::new());
        let out = limits(&paths, now).unwrap();
        assert!(out.chatgpt && out.groups.is_empty() && out.accounts.len() == 1);
    }

    // USG-09
    #[test]
    fn nothing_but_aggregates_leaves_the_module() {
        let home = Home::new();
        home.journal(
            "a",
            &[
                header(1, "/Users/someone/private-folder/client"),
                json!({"type": "message", "message": {"role": "user", "content": "my password is hunter2"}}),
                usage("m", 10, 4, 0, json!({"account": "acct-0123456789-secret-uuid", "provider": "anthropic"})),
            ],
        );
        let text = serde_json::to_string(&summarize(&home.paths(vec![]), &[0, 1000])).unwrap();
        for secret in ["hunter2", "acct-0123456789", "private-folder", "/Users/someone"] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
        assert!(text.contains("\"project\":\"client\""));
    }

    // USG-11
    #[test]
    fn a_bad_window_is_refused_before_any_file_is_read() {
        assert!(check(&[1]).is_err());
        assert!(check(&[]).is_err());
        assert!(check(&[5, 5]).is_err());
        assert!(check(&[5, 4]).is_err());
        assert!(check(&(0..1002).collect::<Vec<u64>>()).is_err());
        assert!(check(&[0, 401 * DAY_MS]).is_err());
        assert!(check(&[0, 400 * DAY_MS]).is_ok());
        assert!(check(&(0..1001).collect::<Vec<u64>>()).is_ok());
        let refused = check(&[5, 5]).unwrap_err();
        assert!(refused.contains("Nothing was read"), "{refused}");
    }

    #[test]
    fn the_session_table_is_capped_and_ranked_by_tokens() {
        let home = Home::new();
        for n in 0..(MAX_SESSIONS + 5) {
            home.journal(&format!("s{n:04}"), &[header(1, "/w"), usage("m", 10, n as u64 + 1, 0, json!({}))]);
        }
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        assert_eq!((summary.sessions.len(), summary.sessions_total as usize), (MAX_SESSIONS, MAX_SESSIONS + 5));
        assert_eq!(summary.sessions[0].cli_session, format!("s{:04}", MAX_SESSIONS + 4));
        assert!(summary.sessions.windows(2).all(|pair| pair[0].tokens.total() >= pair[1].tokens.total()));
        // The buckets still hold every session's tokens.
        assert_eq!(total(&summary) as usize, (1..=MAX_SESSIONS + 5).sum::<usize>());
    }

    #[test]
    fn a_session_opened_in_agent_names_the_row_and_links_it() {
        let home = Home::new();
        home.journal("cli-9", &[header(1, "/w/api"), usage("m", 10, 4, 0, json!({}))]);
        let meta = SessionMeta { id: "ade-id".into(), title: "Refactor".into(), agent_session: "cli-9".into(), updated: 5, ..SessionMeta::default() };
        let summary = summarize(&home.paths(vec![meta]), &[0, 1000]);
        assert_eq!((summary.sessions[0].id.as_str(), summary.sessions[0].title.as_str(), summary.sessions[0].cli_session.as_str()), ("ade-id", "Refactor", "cli-9"));
    }

    // --- Another agent's history: consent, counting once, limits ---

    impl Home {
        fn answer(&self, choices: &[(UsageAgent, bool)]) {
            let choices: Vec<_> = choices.iter().map(|&(agent, allowed)| access::UsageAccessChoice { agent, allowed }).collect();
            access::write(&self.dir.path().join("app"), &choices, 1).unwrap();
        }

        fn claude_file(&self, name: &str, lines: &[Value]) {
            self.history("claude", name, lines);
        }

        fn codex_file(&self, name: &str, lines: &[Value]) {
            self.history("codex", name, lines);
        }

        fn history(&self, folder: &str, name: &str, lines: &[Value]) {
            let path = self.dir.path().join(folder).join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
            // Written when the window closed, whatever the clock of the machine says.
            files::touch(&path, NOW);
        }
    }

    const NOW: u64 = 1_797_760_800_000;

    fn stamp(at: u64) -> String {
        let seconds = at / 1000;
        let (days, rest) = (seconds / 86_400, seconds % 86_400);
        // 2026-12-20 is day 20_807 since the epoch.
        let day = 20 + days as i64 - 20_807;
        let (month, day) = if day >= 1 { (12, day) } else { (11, 30 + day) };
        format!("2026-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3600, rest % 3600 / 60, rest % 60, at % 1000)
    }

    fn claude_reply(session: &str, id: &str, at: u64, input: u64, output: u64) -> Value {
        json!({"type": "assistant", "sessionId": session, "cwd": "/home/me/secret-client/shop", "requestId": id, "timestamp": stamp(at),
               "message": {"id": id, "model": "claude-opus-5-5", "content": [{"type": "text", "text": "PRIVATE reply text"}],
                           "usage": {"input_tokens": input, "output_tokens": output, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}})
    }

    fn codex_meta(id: &str) -> Value {
        json!({"timestamp": stamp(NOW - 3 * H), "type": "session_meta", "payload": {"id": id, "cwd": "/home/me/secret-client/api", "instructions": "PRIVATE instructions"}})
    }

    fn codex_turn() -> Value {
        json!({"timestamp": stamp(NOW - 3 * H + 1000), "type": "turn_context", "payload": {"model": "gpt-5.5-codex"}})
    }

    fn codex_count(at: u64, input: u64, output: u64, total_input: u64, total_output: u64, limits: Value) -> Value {
        let usage = |input, output| json!({"input_tokens": input, "cached_input_tokens": 0, "output_tokens": output, "reasoning_output_tokens": 0, "total_tokens": input + output});
        let mut payload = json!({"type": "token_count", "info": {"last_token_usage": usage(input, output), "total_token_usage": usage(total_input, total_output)}});
        if !limits.is_null() {
            payload["rate_limits"] = limits;
        }
        json!({"timestamp": stamp(at), "type": "event_msg", "payload": payload})
    }

    fn seed_outside(home: &Home) {
        home.claude_file("-home-me-shop/c1.jsonl", &[claude_reply("c1", "m1", NOW - 2 * H, 1000, 200), claude_reply("c1", "m2", NOW - H, 500, 100)]);
        home.codex_file(
            "2026/12/20/rollout-x1.jsonl",
            &[
                codex_meta("x1"),
                codex_turn(),
                codex_count(NOW - 2 * H, 2000, 300, 2000, 300, json!({"primary": {"used_percent": 25.0, "window_minutes": 300, "resets_at": (NOW + 2 * H) / 1000}, "secondary": {"used_percent": 8.0, "window_minutes": 10_080, "resets_at": (NOW + 3 * DAY_MS) / 1000}})),
            ],
        );
    }

    fn source<'a>(summary: &'a UsageSummary, kind: &str) -> &'a UsageSource {
        summary.sources.iter().find(|source| source.kind == kind).unwrap_or_else(|| panic!("no source {kind} in {:?}", summary.sources))
    }

    // USG-16
    #[test]
    fn another_agents_history_is_not_read_before_it_is_allowed() {
        let home = Home::new();
        seed_outside(&home);
        let window = [NOW - DAY_MS, NOW];
        // Nobody was asked: the CLI and the window's logs show, the others say they are off.
        let summary = summarize(&home.paths(vec![]), &window);
        assert_eq!(total(&summary), 0);
        for kind in ["claude_code", "codex_cli"] {
            let source = source(&summary, kind);
            assert_eq!((source.status, source.scanned_files), (UsageStatus::Off, 0));
            assert!(source.message.as_deref().unwrap().contains("usage is off"), "{source:?}");
        }
        // A "no" is the same as not asked, and one agent's yes does not open the other's folder.
        home.answer(&[(UsageAgent::Claude, false), (UsageAgent::Codex, true)]);
        let summary = summarize(&home.paths(vec![]), &window);
        assert_eq!(source(&summary, "claude_code").status, UsageStatus::Off);
        assert_eq!(source(&summary, "codex_cli").status, UsageStatus::Ok);
        assert!(summary.buckets.iter().all(|bucket| bucket.provider == "codex"), "{:?}", summary.buckets);
        let limits = limits(&home.paths(vec![]), NOW).unwrap();
        assert_eq!(limits.local.iter().map(|row| row.provider.as_str()).collect::<Vec<_>>(), vec!["codex"]);
        assert_eq!(limits.sources.iter().find(|source| source.kind == "claude_code").unwrap().status, UsageStatus::Off);
    }

    // USG-16
    #[cfg(unix)]
    #[test]
    fn an_agent_that_is_not_allowed_has_its_folder_left_unopened() {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new();
        seed_outside(&home);
        let locked = home.dir.path().join("claude");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let can_read = std::fs::read_dir(&locked).is_ok();
        let window = [NOW - DAY_MS, NOW];
        let before = summarize(&home.paths(vec![]), &window);
        home.answer(&[(UsageAgent::Claude, true)]);
        let after = summarize(&home.paths(vec![]), &window);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Off says nothing was opened, where a folder that is opened and cannot be read says Failed.
        assert_eq!(source(&before, "claude_code").status, UsageStatus::Off);
        if !can_read {
            assert_eq!(source(&after, "claude_code").status, UsageStatus::Failed);
            assert!(source(&after, "claude_code").message.as_deref().unwrap().contains("Nothing was changed"));
        }
    }

    // USG-17
    #[test]
    fn an_allowed_agents_history_adds_tokens_cost_and_sessions_and_a_revoked_one_leaves_at_once() {
        let home = Home::new();
        seed_outside(&home);
        home.catalog(catalog_with("anthropic/claude-opus-5.5", json!({"base": [4e-6, 20e-6, 0.2e-6, 5e-6], "long_prompt": []})));
        home.answer(&[(UsageAgent::Claude, true), (UsageAgent::Codex, true)]);
        let window = [NOW - DAY_MS, NOW];
        let summary = summarize(&home.paths(vec![]), &window);
        assert_eq!(total(&summary), 1000 + 200 + 500 + 100 + 2000 + 300);
        let claude: Vec<_> = summary.buckets.iter().filter(|bucket| bucket.provider == "claude").collect();
        assert_eq!(claude.len(), 1);
        assert!((claude[0].cost_usd - (1500.0 * 4e-6 + 300.0 * 20e-6)).abs() < 1e-12, "{}", claude[0].cost_usd);
        // The model the catalog has no price for stays unpriced, never free.
        let codex = summary.buckets.iter().find(|bucket| bucket.provider == "codex").unwrap();
        assert_eq!((codex.model.as_str(), codex.cost_usd, codex.unpriced_records), ("gpt-5.5-codex", 0.0, 1));
        assert_eq!((source(&summary, "claude_code").distinct_sessions, source(&summary, "codex_cli").distinct_sessions), (1, 1));
        let rows: Vec<_> = summary.sessions.iter().map(|row| (row.origin, row.project.as_str(), row.id.as_str())).collect();
        assert!(rows.contains(&(UsageOrigin::Outside, "shop", "")) && rows.contains(&(UsageOrigin::Outside, "api", "")), "{rows:?}");
        // Taking the answer back removes the agent from the very next read.
        home.answer(&[(UsageAgent::Claude, false)]);
        let revoked = summarize(&home.paths(vec![]), &window);
        assert_eq!(total(&revoked), 2300);
        assert!(revoked.buckets.iter().all(|bucket| bucket.provider != "claude"));
        assert_eq!(source(&revoked, "claude_code").status, UsageStatus::Off);
    }

    // USG-18
    #[test]
    fn only_aggregates_leave_when_another_agents_history_is_read() {
        let home = Home::new();
        seed_outside(&home);
        home.answer(&[(UsageAgent::Claude, true), (UsageAgent::Codex, true)]);
        let summary = summarize(&home.paths(vec![]), &[NOW - DAY_MS, NOW]);
        let out = limits(&home.paths(vec![]), NOW).unwrap();
        let text = format!("{}{}", serde_json::to_string(&summary.sessions).unwrap(), serde_json::to_string(&out).unwrap());
        for private in ["PRIVATE", "secret-client", "/home/me"] {
            assert!(!text.contains(private), "{private} leaked: {text}");
        }
    }

    // USG-19
    #[test]
    fn a_session_run_in_this_window_is_counted_once_and_keeps_its_row_when_the_agent_history_has_it() {
        let home = Home::new();
        let root = home.dir.path().join("app");
        let mut store = Store::open(&root).unwrap();
        let meta = SessionMeta {
            id: "codex-1".into(),
            title: "codex-1".into(),
            updated: NOW - H,
            cwd: "/w/web".into(),
            command: vec!["codex".into(), "app-server".into()],
            agent_session: "x1".into(),
            ..SessionMeta::default()
        };
        store.save_session(meta.clone()).unwrap();
        let (mut session_log, _) = store.open_session("codex-1").unwrap();
        let end = Event::TurnEnd { stop_reason: "end_turn".into(), tokens: Some(Tokens { input: 5, output: 5, cached: 0, total: 10 }) };
        session_log.append(&[Record { seq: 0, at: NOW - 2 * H, event: end }]).unwrap();
        drop((session_log, store));
        // The history of the same Codex session, and of one that Agent never saw.
        home.codex_file("2026/12/20/rollout-x1.jsonl", &[codex_meta("x1"), codex_turn(), codex_count(NOW - 2 * H, 2000, 300, 2000, 300, Value::Null)]);
        home.codex_file("2026/12/20/rollout-x2.jsonl", &[codex_meta("x2"), codex_turn(), codex_count(NOW - H, 40, 10, 40, 10, Value::Null)]);
        let window = [NOW - DAY_MS, NOW];
        // Not allowed: the window's own log counts, as before.
        let before = summarize(&home.paths(vec![meta.clone()]), &window);
        assert_eq!(total(&before), 10);
        home.answer(&[(UsageAgent::Codex, true)]);
        let after = summarize(&home.paths(vec![meta]), &window);
        // The history is the richer record of the session: 2300 for it, 50 for the other, and not 10 more.
        assert_eq!(total(&after), 2300 + 50);
        let rows: Vec<_> = after.sessions.iter().map(|row| (row.id.as_str(), row.origin)).collect();
        assert!(rows.contains(&("codex-1", UsageOrigin::Outside)), "{rows:?}");
        assert_eq!(after.sessions.len(), 2);
    }

    // USG-20
    #[test]
    fn limits_take_the_newest_report_of_codex_with_its_time_and_say_what_claude_cannot() {
        let home = Home::new();
        seed_outside(&home);
        home.answer(&[(UsageAgent::Claude, true), (UsageAgent::Codex, true)]);
        let out = limits(&home.paths(vec![]), NOW).unwrap();
        let group = out.groups.iter().find(|group| group.provider == "codex").unwrap();
        assert_eq!((group.session.as_str(), group.observed_at), ("", NOW - 2 * H));
        assert!(group.title.contains("api") && !group.title.contains("secret-client"), "{}", group.title);
        assert_eq!(group.windows.iter().map(|window| (window.window.as_str(), window.used)).collect::<Vec<_>>(), vec![("5h", 25.0), ("7d", 8.0)]);
        // Claude Code writes no percent: it has the spending only.
        assert!(out.groups.iter().all(|group| group.provider != "claude"));
        let local: Vec<_> = out.local.iter().map(|row| (row.provider.as_str(), row.requests_5h, row.requests_7d, row.tokens_5h, row.tokens_7d)).collect();
        assert_eq!(local, vec![("claude", 2, 2, 1800, 1800), ("codex", 1, 1, 2300, 2300)]);
        // A newer report from a session of this window wins over the older one in the history.
        let root = home.dir.path().join("app");
        let reported = Event::Limits { limits: Limits { windows: vec![Limit { window: "5h".into(), used: 60.0, resets_at: 7 }], credits: String::new(), reached: false } };
        let mut store = Store::open(&root).unwrap();
        store.save_session(SessionMeta { id: "live".into(), updated: NOW, command: vec!["codex".into(), "app-server".into()], ..SessionMeta::default() }).unwrap();
        let (mut session_log, _) = store.open_session("live").unwrap();
        session_log.append(&[Record { seq: 0, at: NOW - H, event: reported }]).unwrap();
        let metas = store.sessions();
        drop((session_log, store));
        let newer = limits(&home.paths(metas), NOW).unwrap();
        let group = newer.groups.iter().find(|group| group.provider == "codex").unwrap();
        assert_eq!((group.session.as_str(), group.windows[0].used), ("live", 60.0));
    }

    // USG-21
    #[test]
    fn the_folders_come_from_the_agents_own_variables_only_when_absolute() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home/test");
        let claude = root.path().join("data/claude");
        let none = |_: &str| None;
        assert_eq!(outside_dirs(&home, none), (home.join(".claude/projects"), home.join(".codex/sessions")));
        let set = |name: &str| match name {
            "CLAUDE_CONFIG_DIR" => Some(claude.to_string_lossy().into_owned()),
            "CODEX_HOME" => Some("relative/codex".to_string()),
            _ => None,
        };
        assert_eq!(outside_dirs(&home, set), (claude.join("projects"), home.join(".codex/sessions")));
    }
}
