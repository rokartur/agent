//! The Usage page's data (T3 Code's `UsagePage`): what the Agent CLI journals and the window's session logs hold about
//! tokens, cost and limits. These local reports are read from files on this computer. The separate credits and quota modules handle opt-in network requests. Nothing is fetched, no account secret or
//! message text is read, and what no file states stays unknown instead of being filled in: a request without a billed
//! cost or a catalog price is counted as unpriced, never as free.
//!
//! The window sends the bucket edges, cut in the user's time zone with its DST; the buckets are
//! `[edges[i], edges[i + 1])`.

mod access;
mod claude;
pub(crate) mod cli;
mod codex;
mod copilot;
mod files;
mod kept;
pub(crate) use files::rfc3339_ms;
pub mod credits;
pub mod quota;
pub mod wrapped;

pub use access::{UsageAccess, UsageAccessAgent, UsageAccessChoice, UsageAccessInput, UsageAccessState, UsageAgent};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use crate::shell::State;
use ade_core::event::{self, Event};
use ade_core::store::{self, SessionMeta, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_EDGES: usize = 1001;
const MAX_SPAN_MS: u64 = 400 * DAY_MS;
/// Rows of the session table; `sessions_total` still counts the rest.
const MAX_SESSIONS: usize = 500;
/// How far back a reported limit still says something: the longest window the providers have is a week.
const LIMIT_AGE_MS: u64 = 7 * DAY_MS;
/// The sessions whose logs are read for limits, newest first.
const LIMIT_SESSIONS: usize = 300;

static KEPT: LazyLock<Mutex<kept::Kept>> = LazyLock::new(Default::default);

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
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
pub struct UsageBucket {
    /// The bucket's position in the edges the window sent.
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
    /// `agent_cli`, `ade_sessions`, `claude_code`, `codex_cli` or `copilot_cli`.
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
    /// Claude Code's `projects` folder, Codex's `sessions` and Copilot's `session-state`. Opened only for an agent
    /// `access` allows.
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub copilot: PathBuf,
    pub access: UsageAccess,
    kept: kept::Kept,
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
    let Ok(Value::Array(mut models)) = serde_json::from_str::<Value>(&text) else { return none };
    // `models.json` has only what the accounts list now; history needs the prices of the rest too.
    let prices = std::fs::read_to_string(path.with_file_name("prices.json")).unwrap_or_default();
    if let Ok(Value::Array(prices)) = serde_json::from_str(&prices) {
        models.extend(prices);
    }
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

/// The price of a model id from a usage record. Native Anthropic, Codex and Antigravity models take their OpenRouter twin's.
fn price<'a>(catalog: &'a [Entry], id: &str) -> Option<&'a Price> {
    if let Some(price) = catalog.iter().find(|entry| entry.id == id).and_then(|entry| entry.price.as_ref()) {
        return Some(price);
    }
    let dashed = pool_id(id).or(id.strip_prefix("antigravity/")).unwrap_or(id).replace('.', "-");
    let twin = |listed: &str| ["anthropic/", "openai/", "google/"].iter().any(|vendor| listed.strip_prefix(vendor).is_some_and(|name| name.replace('.', "-") == dashed));
    catalog.iter().find(|entry| entry.provider == "openrouter" && (entry.id == id || twin(&entry.id)))?.price.as_ref()
}

fn rates_for<'a>(rec: &Rec, price: &'a Price) -> &'a Rates {
    let prompt = rec.input + rec.cache_read + rec.cache_write;
    price.long.iter().filter(|(min, _)| prompt >= *min).max_by_key(|(min, _)| *min).map_or(&price.base, |(_, rates)| rates)
}

/// Dollars at a price the user typed, which has one rate for every cache write.
fn custom_cost(rec: &Rec, Price { base, .. }: &Price) -> f64 {
    rec.input as f64 * base.input + rec.output as f64 * base.output + rec.cache_read as f64 * base.cache_read + rec.cache_write as f64 * base.cache_write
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

#[derive(Clone, Debug)]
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

/// The `usage` records of one journal. Lines that name a type this reads but do not parse are counted in `malformed`.
fn read_journal(path: &Path) -> std::io::Result<kept::Parsed> {
    let mut journal = Journal {
        id: path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string(),
        started: u64::MAX,
        cwd: String::new(),
        name: String::new(),
        parent: String::new(),
        recs: Vec::new(),
        origin: UsageOrigin::AgentCli,
    };
    let mut recs = Vec::new();
    let mut malformed = 0;
    files::lines(path, &["\"usage\"", "\"session\"", "\"session_info\"", "\"parent\""], |line| {
        let Some(kind) = kind(line) else { return };
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            malformed += 1;
            return;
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
                    malformed += 1;
                } else {
                    let count = |key: &str| entry[key].as_u64().unwrap_or(0);
                    recs.push(Rec {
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
    })?;
    Ok(kept::Parsed { journal, recs, malformed, duplicates: 0, observed: None })
}

/// The journals of `dir` with their records inside `[from, to)`, oldest first, and how the read went.
fn scan_cli(dir: &Path, kept: &kept::Files, from: u64, to: u64) -> (Vec<Journal>, UsageSource) {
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
    let paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|ext| ext == "jsonl")).collect();
    kept.fill(&paths, from, read_journal);
    for path in paths {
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
        match kept.read(&path, read_journal) {
            Ok(parsed) => {
                source.scanned_files += 1;
                source.malformed_records += parsed.malformed;
                journals.push(parsed.within(from, to));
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
                let (mut journals, mut source) = claude::scan(&paths.claude, &paths.kept.claude, from, to);
                source.duplicate_records += dedup(&mut journals);
                outside.journals.append(&mut journals);
                outside.sources.push(source);
            }
            UsageAgent::Codex if paths.access.allows(agent) => {
                let mut scan = codex::scan(&paths.codex, &paths.kept.codex, from, to);
                scan.source.duplicate_records += dedup(&mut scan.journals);
                outside.journals.append(&mut scan.journals);
                outside.sources.push(scan.source);
                outside.observed = scan.observed;
            }
            UsageAgent::Copilot if paths.access.allows(agent) => {
                let mut scan = copilot::scan(&paths.copilot, &paths.kept.copilot, from, to);
                scan.source.duplicate_records += dedup(&mut scan.journals);
                outside.journals.append(&mut scan.journals);
                outside.sources.push(scan.source);
            }
            UsageAgent::Claude => outside.sources.push(off(agent, "claude_code")),
            UsageAgent::Codex => outside.sources.push(off(agent, "codex_cli")),
            UsageAgent::Copilot => outside.sources.push(off(agent, "copilot_cli")),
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
    let kept_since = history_start(&settings, now);
    let from = kept_since.clamp(edges[0], to);
    paths.kept.prune(kept_since);
    let catalog = load_catalog(&paths.catalog);
    let (mut journals, mut cli) = scan_cli(&paths.cli_sessions, &paths.kept.cli, from, to);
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
                    (Some(custom_cost(rec, custom)), Some(custom))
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
            "copilot_cli" => distinct(UsageOrigin::Outside, Some("copilot")),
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
            known_models: catalog.entries.iter().filter(|entry| entry.price.is_some()).map(|entry| &entry.id).collect::<HashSet<_>>().len() as u32,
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

    let kept_since = history_start(&usage_settings(paths), now);
    let (from, to) = (now.saturating_sub(LIMIT_AGE_MS).max(kept_since), now.saturating_add(1));
    paths.kept.prune(kept_since);
    let (mut journals, cli) = scan_cli(&paths.cli_sessions, &paths.kept.cli, from, to);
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

    // Claude Code, Codex and Copilot, for the agents the user allowed: what they spent here lately, and what Codex last wrote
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
    let [claude, codex, copilot] = outside_dirs(&home, |name| std::env::var(name).ok());
    // Taken before the answers are read: maps of a permission that is withdrawn after this are no longer the shared ones.
    let kept = KEPT.lock().unwrap().clone();
    let access = access::read(&root);
    KEPT.lock().unwrap().forget_denied(&access);
    Ok(Paths { cli_sessions: home.join(".agents/sessions"), catalog: home.join(".agents/cache/models.json"), root, metas, claude, codex, copilot, access, kept, chatgpt })
}

/// Where the agents keep their history: their own variables when set to an absolute folder, else under the home folder.
fn outside_dirs(home: &Path, var: impl Fn(&str) -> Option<String>) -> [PathBuf; 3] {
    let chosen = |name: &str, default: &str, sub: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(default)).join(sub);
    [chosen("CLAUDE_CONFIG_DIR", ".claude", "projects"), chosen("CODEX_HOME", ".codex", "sessions"), chosen("COPILOT_HOME", ".copilot", "session-state")]
}

/// Tokens, cost and sessions per bucket of `input.edges`.
#[tauri::command]
pub async fn usage_summary(store: State<'_, Mutex<Store>>, input: UsageSummaryInput) -> Result<UsageSummary, String> {
    check(&input.edges)?;
    let paths = paths(&store)?;
    crate::shell::task::spawn_blocking(move || report(&paths, &input, store::now_ms()))
        .await
        .map_err(|error| format!("Reading usage stopped early ({error}). Nothing was changed. Refresh to try again."))
}

/// The last limits an agent reported, and what the CLI's accounts spent lately.
#[tauri::command]
pub async fn usage_limits(store: State<'_, Mutex<Store>>) -> Result<UsageLimits, String> {
    let paths = paths(&store)?;
    crate::shell::task::spawn_blocking(move || limits(&paths, store::now_ms())).await.map_err(|error| format!("Reading limits stopped early ({error}). Nothing was changed. Refresh to try again."))?
}

fn root(store: &Mutex<Store>) -> PathBuf {
    store.lock().unwrap().root.clone()
}

/// Which agents' own history the user allowed the window to read. Opens nothing but the answers' file.
#[tauri::command]
pub async fn usage_access(store: State<'_, Mutex<Store>>) -> Result<UsageAccess, String> {
    let root = root(&store);
    crate::shell::task::spawn_blocking(move || access::read(&root)).await.map_err(|error| format!("Reading usage access stopped early ({error}). Nothing was changed. Try again."))
}

/// Records the user's answers: allow or revoke, per agent. A revoked agent's history is not opened from then on.
#[tauri::command]
pub async fn usage_access_set(store: State<'_, Mutex<Store>>, input: UsageAccessInput) -> Result<UsageAccess, String> {
    let root = root(&store);
    crate::shell::task::spawn_blocking(move || {
        let result = access::write(&root, &input.choices, store::now_ms())?;
        KEPT.lock().unwrap().forget_denied(&result);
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
    use serde_json::json;

    const H: u64 = 60 * 60 * 1000;

    struct Home {
        dir: tempfile::TempDir,
        kept: kept::Kept,
    }

    impl Home {
        fn new() -> Self {
            let home = Self { dir: tempfile::tempdir().unwrap(), kept: kept::Kept::default() };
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
                copilot: self.dir.path().join("copilot"),
                access,
                kept: self.kept.clone(),
                root,
                metas,
                chatgpt: BTreeSet::new(),
            }
        }

        fn journal(&self, id: &str, lines: &[Value]) {
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(self.dir.path().join("cli").join(format!("{id}.jsonl")), text).unwrap();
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

    fn total(summary: &UsageSummary) -> u64 {
        summary.buckets.iter().map(|bucket| bucket.tokens.total()).sum()
    }

    #[test]
    fn a_model_no_account_lists_any_more_keeps_its_price() {
        let home = Home::new();
        let listed = json!([{"provider": "antigravity", "id": "antigravity/gemini-4-neon", "price": null}]);
        let price = |id: &str, input: f64| json!({"provider": "openrouter", "id": id, "price": {"base": [input, 0.0, 0.0, 0.0], "long_prompt": []}});
        let prices = json!([price("openai/gpt-6.3-astra", 8e-6), price("google/gemini-4-neon", 3e-6)]);
        std::fs::write(home.dir.path().join("models.json"), listed.to_string()).unwrap();
        std::fs::write(home.dir.path().join("prices.json"), prices.to_string()).unwrap();
        home.journal("a", &[header(1, "/p"), usage("gpt-6.3-astra", 10, 1_000_000, 0, json!({})), usage("antigravity/gemini-4-neon", 20, 1_000_000, 0, json!({}))]);
        let summary = summarize(&home.paths(vec![]), &[0, 1000]);
        let mut costs: Vec<_> = summary.buckets.iter().map(|bucket| (bucket.model.as_str(), bucket.cost_usd.round(), bucket.unpriced_records)).collect();
        costs.sort_by_key(|(model, ..)| *model);
        assert_eq!(costs, [("antigravity/gemini-4-neon", 3.0, 0), ("gpt-6.3-astra", 8.0, 0)]);
        assert_eq!(summary.pricing.known_models, 2);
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

    #[test]
    fn a_refresh_parses_only_the_files_that_changed_and_forgets_the_deleted() {
        use std::io::Write;
        let home = Home::new();
        let input = |edges: &[u64]| total(&summarize(&home.paths(vec![]), edges));
        home.journal("a", &[header(1, "/p"), usage("m", 10, 4, 0, json!({})), usage("m", 2000, 100, 0, json!({}))]);
        home.journal("b", &[header(2, "/p"), usage("m", 20, 8, 0, json!({}))]);
        let [a, b] = ["a", "b"].map(|id| home.dir.path().join(format!("cli/{id}.jsonl")));
        assert_eq!(input(&[0, 1000]), 12);
        assert_eq!(input(&[0, 5000]), 112, "a wider window sees the replies the first one left out");
        for path in [&a, &b] {
            assert!(home.kept.cli.read(path, |_| panic!("parsed again")).is_ok());
        }

        let mut open = std::fs::File::options().append(true).open(&b).unwrap();
        write!(open, "{}", usage("m", 30, 1000, 0, json!({}))).unwrap();
        assert_eq!(input(&[0, 5000]), 112, "a line without its end is still being written");
        writeln!(open).unwrap();
        assert_eq!(input(&[0, 5000]), 1112);

        #[cfg(unix)]
        {
            let before = b.metadata().unwrap();
            let other = home.dir.path().join("other");
            std::fs::write(&other, std::fs::read_to_string(&b).unwrap().replace("1000", "3000")).unwrap();
            std::fs::File::options().write(true).open(&other).unwrap().set_modified(before.modified().unwrap()).unwrap();
            std::fs::rename(&other, &b).unwrap();
            let after = b.metadata().unwrap();
            assert_eq!((before.len(), before.modified().unwrap()), (after.len(), after.modified().unwrap()));
            assert_eq!(input(&[0, 5000]), 3112, "another file of the same size and time");
        }

        std::fs::remove_file(&b).unwrap();
        assert_eq!(input(&[0, 5000]), 104);
        assert!(home.kept.cli.read(&b, |_| panic!("the file is gone")).is_err());
        assert_eq!(home.kept.cli.len(), 1, "nothing of a deleted file stays");
    }

    #[test]
    fn withdrawing_the_permission_drops_what_was_read_with_it() {
        let home = Home::new();
        seed_outside(&home);
        let root = home.dir.path().join("app");
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(Store::open(&root).unwrap()));
        let answer = |claude, codex| {
            let choices = [(UsageAgent::Claude, claude), (UsageAgent::Codex, codex)].map(|(agent, allowed)| UsageAccessChoice { agent, allowed }).to_vec();
            crate::shell::task::block_on(usage_access_set(app.state(), UsageAccessInput { choices })).unwrap();
        };
        let held = || {
            let kept = KEPT.lock().unwrap();
            [kept.claude.len(), kept.codex.len()]
        };
        answer(true, true);
        let paths = Paths { kept: KEPT.lock().unwrap().clone(), ..home.paths(vec![]) };
        assert_eq!(total(&summarize(&paths, &[NOW - DAY_MS, NOW])), 4100);
        assert_eq!(held(), [1, 1]);
        answer(false, true);
        assert_eq!(held(), [0, 1]);
        // A read that was allowed when it began ends after the answer.
        summarize(&paths, &[NOW - DAY_MS, NOW]);
        assert_eq!(held(), [0, 1]);
        answer(false, false);
        assert_eq!(held(), [0, 0]);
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
        for kind in ["claude_code", "codex_cli", "copilot_cli"] {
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
}
