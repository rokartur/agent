//! The app's own processes (OPS-08): the app, its webview helpers, the agents and terminals it started and whatever
//! those started. Each sample reads the system's process list once, keeps the app's descendants, and remembers an
//! hour of them for the history. A signal goes only to a live descendant whose PID and start time both still match.
//!
//! The list comes from `ps` on macOS and Linux and from CIM on Windows, without the program that read it; disk I/O
//! from `proc_pid_rusage` on macOS and `/proc/<pid>/io` on Linux. `Probe` holds those four calls, so every rule here
//! is tested on a process list of the test's own.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ade_core::log::redact;
use serde::{Deserialize, Serialize};

use super::time;

/// How long a sample stays in the history.
const RETENTION_MS: u64 = 60 * 60 * 1000;
const MAX_SAMPLES: usize = 2000;
const MAX_COMMAND: usize = 2000;
const MAX_SUMMARIES: usize = 200;
/// The host's power state is read this often at most: it costs three `pmset` runs on macOS.
const HOST_EVERY_MS: u64 = 30_000;
/// Two samples closer than this say nothing about CPU use between them.
const MIN_DELTA_MS: u64 = 200;
const AGENTS: &[&str] = &["agent", "codex", "claude", "opencode", "cursor-agent", "gemini", "agy", "copilot", "amp", "goose", "aider"];
/// A command naming one of these as a word runs an agent, whatever started it.
const AGENT_WORDS: &[&str] = &["codex", "claude", "opencode", "cursor"];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh", "nu", "pwsh", "powershell", "cmd"];

/// One process as the system lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub pid: u32,
    pub ppid: u32,
    /// The system's own figure: used until two samples give a measured one.
    pub cpu_percent: f64,
    pub resident_bytes: u64,
    pub virtual_bytes: u64,
    pub cpu_time_ms: u64,
    pub start_time_ms: u64,
    pub status: String,
    pub command: String,
    /// Bytes read and written since the process started, when the list itself says.
    pub io: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoRead {
    Bytes(u64, u64),
    /// The system refused: another user's process, or one that just ended.
    Inaccessible,
    /// This system has no per-process I/O count Agent reads.
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum ProcessSignal {
    #[serde(rename = "SIGINT")]
    Sigint,
    #[serde(rename = "SIGKILL")]
    Sigkill,
}

impl ProcessSignal {
    pub fn name(self) -> &'static str {
        match self {
            ProcessSignal::Sigint => "SIGINT",
            ProcessSignal::Sigkill => "SIGKILL",
        }
    }
}

type Table = Box<dyn Fn() -> Result<Vec<Row>, String> + Send + Sync>;

/// The four calls into the system.
pub struct Probe {
    pub table: Table,
    pub io: Box<dyn Fn(u32) -> IoRead + Send + Sync>,
    pub signal: Box<dyn Fn(u32, ProcessSignal) -> Result<(), String> + Send + Sync>,
    pub host: Box<dyn Fn() -> HostState + Send + Sync>,
}

impl Probe {
    pub fn system() -> Probe {
        Probe { table: Box::new(system_table), io: Box::new(system_io), signal: Box::new(system_signal), host: Box::new(system_host) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ProcessCategory {
    /// The app's own process.
    App,
    /// A helper of the webview: renderer, GPU, utility.
    Webview,
    Agent,
    /// A shell the app started for a terminal.
    Terminal,
    /// Anything else the app or one of the above started.
    Child,
}

impl ProcessCategory {
    fn desktop(self) -> bool {
        matches!(self, ProcessCategory::App | ProcessCategory::Webview)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ProcessInfo {
    pub pid: u32,
    /// With `pid`, the process's identity: a PID alone is reused.
    pub start_time_ms: u64,
    pub ppid: u32,
    /// 0 for the app, 1 for what it started, and so on.
    pub depth: u32,
    pub name: String,
    /// The command line without secrets, cut to 2000 characters.
    pub command: String,
    pub status: String,
    pub category: ProcessCategory,
    pub cpu_percent: f64,
    pub cpu_time_ms: u64,
    pub resident_bytes: u64,
    pub peak_resident_bytes: u64,
    pub virtual_bytes: u64,
    pub io_read_bytes: Option<u64>,
    pub io_write_bytes: Option<u64>,
    pub io_read_per_second: Option<f64>,
    pub io_write_per_second: Option<f64>,
    /// `diagnostics_signal` accepts this process.
    pub signalable: bool,
    pub first_seen_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ResourceAggregate {
    pub process_count: u32,
    pub cpu_percent: f64,
    pub resident_bytes: u64,
    pub io_read_per_second: Option<f64>,
    pub io_write_per_second: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ResourceGroups {
    /// Agents, terminals and what they run.
    pub backend: ResourceAggregate,
    /// The app and its webview helpers.
    pub desktop: ResourceAggregate,
    pub all: ResourceAggregate,
}

/// What the machine says about its power; each None where the system does not tell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HostState {
    /// `ac`, `battery` or `ups`.
    pub power_source: Option<String>,
    pub low_power_mode: Option<bool>,
    /// Under 100 when the system slows the CPU to shed heat.
    pub cpu_speed_limit_percent: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MonitorStatus {
    #[default]
    Ok,
    /// The list was read, and something in it is missing.
    Degraded,
    /// The list could not be read.
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct MonitorHealth {
    pub status: MonitorStatus,
    pub message: Option<String>,
    pub last_sample_at: Option<u64>,
    /// How long the last sample took to collect.
    pub collection_ms: u32,
    /// Processes on the machine, and how many of them are the app's.
    pub scanned: u32,
    pub retained: u32,
    /// The app's processes whose I/O the system would not tell.
    pub inaccessible: u32,
    /// Times "Retry monitor" started the history over.
    pub restarts: u32,
    pub io_supported: bool,
}

/// Bytes the app itself read and wrote for one purpose, counted where the code does the work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct IoAttribution {
    pub component: String,
    pub operation: String,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub count: u64,
    pub duration_micros: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ResourceSnapshot {
    pub read_at: u64,
    /// How often the app samples now; 0 when it samples only on request.
    pub sample_interval_ms: u32,
    pub app_pid: u32,
    /// The app first, each process before what it started.
    pub processes: Vec<ProcessInfo>,
    pub groups: ResourceGroups,
    pub host: HostState,
    pub attribution: Vec<IoAttribution>,
    pub health: MonitorHealth,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HistoryBucket {
    pub start_at: u64,
    pub samples: u32,
    pub cpu_percent_average: f64,
    pub cpu_percent_peak: f64,
    pub resident_bytes_peak: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ProcessSummary {
    pub pid: u32,
    pub start_time_ms: u64,
    pub name: String,
    pub command: String,
    pub category: ProcessCategory,
    /// In the newest sample.
    pub alive: bool,
    pub samples: u32,
    /// CPU time spent inside the window.
    pub cpu_time_ms: u64,
    pub cpu_percent_current: f64,
    pub cpu_percent_average: f64,
    pub cpu_percent_peak: f64,
    pub resident_bytes_peak: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ResourceHistory {
    pub read_at: u64,
    pub window_ms: u32,
    pub bucket_ms: u32,
    pub sample_interval_ms: u32,
    pub sample_count: u32,
    pub cpu_time_ms: u64,
    pub buckets: Vec<HistoryBucket>,
    pub processes: Vec<ProcessSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SignalResult {
    pub pid: u32,
    pub signal: ProcessSignal,
    pub signaled: bool,
    pub message: String,
}

type Identity = (u32, u64);

struct Seen {
    name: String,
    command: String,
    category: ProcessCategory,
    first_seen_at: u64,
    last_seen_at: u64,
    peak_resident_bytes: u64,
}

struct SampleProcess {
    identity: Identity,
    cpu_percent: f64,
    cpu_time_ms: u64,
    resident_bytes: u64,
    io: Option<(u64, u64)>,
}

struct Sample {
    at: u64,
    processes: Vec<SampleProcess>,
}

impl Sample {
    fn find(&self, identity: Identity) -> Option<&SampleProcess> {
        self.processes.iter().find(|process| process.identity == identity)
    }
}

#[derive(Default)]
struct State {
    samples: VecDeque<Sample>,
    seen: HashMap<Identity, Seen>,
    last: Option<ResourceSnapshot>,
    host: Option<(u64, HostState)>,
    restarts: u32,
    interval_ms: u32,
    attribution: BTreeMap<(String, String), IoAttribution>,
}

pub struct Monitor {
    probe: Probe,
    app_pid: u32,
    state: Mutex<State>,
}

/// The last part of a path, without a login shell's leading dash or `.exe`.
fn basename(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).trim_start_matches('-');
    name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name)
}

/// The program a command line runs. A path inside an app bundle holds spaces, so it runs up to the first option.
fn program(command: &str) -> &str {
    let executable = if command.contains(".app/") { command.split(" -").next() } else { command.split_whitespace().next() };
    basename(executable.unwrap_or_default().trim())
}

fn has_word(text: &str, word: &str) -> bool {
    let inside = |char: Option<char>| char.is_some_and(|char| char.is_ascii_alphanumeric() || char == '_');
    text.match_indices(word).any(|(at, _)| !inside(text[..at].chars().next_back()) && !inside(text[at + word.len()..].chars().next()))
}

/// The kind of webview helper a command line starts, from the `--type=` every one of them carries.
fn webview_kind(command: &str) -> Option<&str> {
    let kind = command.split(" --type=").nth(1)?.split_whitespace().next()?;
    Some(match kind {
        "renderer" => "Renderer",
        "gpu-process" => "GPU",
        "utility" => "Utility",
        "zygote" => "Zygote",
        _ => "Helper",
    })
}

fn categorize(command: &str, depth: u32) -> ProcessCategory {
    if depth == 0 {
        return ProcessCategory::App;
    }
    if webview_kind(command).is_some() {
        return ProcessCategory::Webview;
    }
    let program = program(command).to_ascii_lowercase();
    let lower = command.to_ascii_lowercase();
    if AGENTS.contains(&program.as_str()) || AGENT_WORDS.iter().any(|word| has_word(&lower, word)) {
        return ProcessCategory::Agent;
    }
    if depth == 1 && SHELLS.contains(&program.as_str()) {
        return ProcessCategory::Terminal;
    }
    ProcessCategory::Child
}

fn display_name(command: &str, category: ProcessCategory) -> String {
    match (category, webview_kind(command)) {
        (ProcessCategory::Webview, Some(kind)) => format!("Webview {kind}"),
        _ => {
            let name = program(command);
            if name.is_empty() { "(unnamed)".to_string() } else { name.chars().take(80).collect() }
        }
    }
}

/// The rows of the app at `root` and of everything it started, each with its depth, parents before children.
fn descendants(rows: &[Row], root: u32) -> Vec<(&Row, u32)> {
    let mut children: HashMap<u32, Vec<&Row>> = HashMap::new();
    for row in rows {
        children.entry(row.ppid).or_default().push(row);
    }
    for list in children.values_mut() {
        list.sort_by_key(|row| row.pid);
    }
    let Some(app) = rows.iter().find(|row| row.pid == root) else { return Vec::new() };
    let mut tree = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![(app, 0u32)];
    while let Some((row, depth)) = stack.pop() {
        // A process list read while processes come and go can name a parent twice or in a ring.
        if !visited.insert(row.pid) {
            continue;
        }
        tree.push((row, depth));
        for child in children.get(&row.pid).into_iter().flatten().rev() {
            stack.push((child, depth + 1));
        }
    }
    tree
}

fn add(aggregate: &mut ResourceAggregate, process: &ProcessInfo) {
    aggregate.process_count += 1;
    aggregate.cpu_percent += process.cpu_percent;
    aggregate.resident_bytes += process.resident_bytes;
    if let Some(rate) = process.io_read_per_second {
        *aggregate.io_read_per_second.get_or_insert(0.0) += rate;
    }
    if let Some(rate) = process.io_write_per_second {
        *aggregate.io_write_per_second.get_or_insert(0.0) += rate;
    }
}

impl Monitor {
    pub fn new(probe: Probe, app_pid: u32) -> Monitor {
        Monitor { probe, app_pid, state: Mutex::new(State::default()) }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says how often the caller samples, for the page to show.
    pub fn set_interval(&self, interval_ms: u32) {
        self.state().interval_ms = interval_ms;
    }

    /// Counts bytes the app read and wrote for `operation` of `component`.
    pub fn record_io(&self, component: &str, operation: &str, read_bytes: u64, write_bytes: u64, took: Duration) {
        let mut state = self.state();
        if state.attribution.len() >= 256 && !state.attribution.contains_key(&(component.to_string(), operation.to_string())) {
            return;
        }
        let entry = state.attribution.entry((component.to_string(), operation.to_string())).or_insert_with(|| IoAttribution {
            component: component.to_string(),
            operation: operation.to_string(),
            ..IoAttribution::default()
        });
        entry.read_bytes += read_bytes;
        entry.write_bytes += write_bytes;
        entry.count += 1;
        entry.duration_micros += took.as_micros() as u64;
    }

    /// The newest sample when it is no older than `max_age_ms`, else a new one.
    pub fn snapshot(&self, now_ms: u64, max_age_ms: u64) -> ResourceSnapshot {
        if let Some(last) = self.state().last.as_ref().filter(|last| now_ms.saturating_sub(last.read_at) <= max_age_ms) {
            return last.clone();
        }
        self.sample(now_ms)
    }

    /// Forgets the history and samples again: "Retry monitor".
    pub fn retry(&self, now_ms: u64) -> ResourceSnapshot {
        {
            let mut state = self.state();
            state.samples.clear();
            state.seen.clear();
            state.host = None;
            state.restarts += 1;
        }
        self.sample(now_ms)
    }

    /// Reads the process list and keeps the app's part of it.
    pub fn sample(&self, now_ms: u64) -> ResourceSnapshot {
        let started = Instant::now();
        let table = (self.probe.table)();
        let host = self.host(now_ms);
        let mut state = self.state();
        let mut health = MonitorHealth { restarts: state.restarts, last_sample_at: state.samples.back().map(|sample| sample.at), ..MonitorHealth::default() };
        let mut processes = Vec::new();
        match table {
            Err(error) => {
                health.status = MonitorStatus::Unavailable;
                health.message = Some(format!("The process list could not be read: {}. The rest of this page still works; Retry monitor reads it again.", redact(&error)));
            }
            Ok(rows) => {
                let tree = descendants(&rows, self.app_pid);
                health.scanned = rows.len() as u32;
                health.retained = tree.len() as u32;
                if tree.is_empty() {
                    health.status = MonitorStatus::Degraded;
                    health.message = Some(format!("The system's process list does not hold the app's own process {}, so its processes cannot be told from the others.", self.app_pid));
                }
                let previous = state.samples.back();
                let elapsed_ms = previous.map_or(0, |previous| now_ms.saturating_sub(previous.at));
                let mut sample = Sample { at: now_ms, processes: Vec::with_capacity(tree.len()) };
                let mut known = Vec::with_capacity(tree.len());
                for (row, depth) in tree {
                    let identity = (row.pid, row.start_time_ms);
                    let io = match row.io.map_or_else(|| (self.probe.io)(row.pid), |(read, written)| IoRead::Bytes(read, written)) {
                        IoRead::Bytes(read, written) => {
                            health.io_supported = true;
                            Some((read, written))
                        }
                        IoRead::Inaccessible => {
                            health.inaccessible += 1;
                            None
                        }
                        IoRead::Unsupported => None,
                    };
                    let before = previous.and_then(|previous| previous.find(identity)).filter(|_| elapsed_ms >= MIN_DELTA_MS);
                    let cpu_percent = before.map_or(row.cpu_percent, |before| row.cpu_time_ms.saturating_sub(before.cpu_time_ms) as f64 * 100.0 / elapsed_ms as f64);
                    let rate = |now: Option<u64>, then: Option<u64>| Some(now?.saturating_sub(then?) as f64 * 1000.0 / elapsed_ms as f64);
                    let before_io = before.and_then(|before| before.io);
                    let category = categorize(&row.command, depth);
                    known.push((identity, category, row.resident_bytes));
                    processes.push(ProcessInfo {
                        pid: row.pid,
                        start_time_ms: row.start_time_ms,
                        ppid: row.ppid,
                        depth,
                        name: display_name(&row.command, category),
                        command: super::trace::clean(&row.command, MAX_COMMAND),
                        status: row.status.clone(),
                        category,
                        cpu_percent,
                        cpu_time_ms: row.cpu_time_ms,
                        resident_bytes: row.resident_bytes,
                        peak_resident_bytes: row.resident_bytes,
                        virtual_bytes: row.virtual_bytes,
                        io_read_bytes: io.map(|io| io.0),
                        io_write_bytes: io.map(|io| io.1),
                        io_read_per_second: rate(io.map(|io| io.0), before_io.map(|io| io.0)),
                        io_write_per_second: rate(io.map(|io| io.1), before_io.map(|io| io.1)),
                        signalable: depth > 0 && !category.desktop(),
                        first_seen_at: now_ms,
                    });
                    sample.processes.push(SampleProcess { identity, cpu_percent, cpu_time_ms: row.cpu_time_ms, resident_bytes: row.resident_bytes, io });
                }
                for ((identity, category, resident_bytes), process) in known.into_iter().zip(&mut processes) {
                    let seen = state.seen.entry(identity).or_insert_with(|| Seen {
                        name: process.name.clone(),
                        command: process.command.clone(),
                        category,
                        first_seen_at: now_ms,
                        last_seen_at: now_ms,
                        peak_resident_bytes: 0,
                    });
                    // A program can replace itself: the same process, another command.
                    if seen.category != category || seen.command != process.command {
                        (seen.name, seen.command, seen.category) = (process.name.clone(), process.command.clone(), category);
                    }
                    seen.last_seen_at = now_ms;
                    seen.peak_resident_bytes = seen.peak_resident_bytes.max(resident_bytes);
                    process.peak_resident_bytes = seen.peak_resident_bytes;
                    process.first_seen_at = seen.first_seen_at;
                }
                health.last_sample_at = Some(now_ms);
                state.samples.push_back(sample);
                while state.samples.len() > MAX_SAMPLES || state.samples.front().is_some_and(|oldest| now_ms.saturating_sub(oldest.at) > RETENTION_MS) {
                    state.samples.pop_front();
                }
                state.seen.retain(|_, seen| now_ms.saturating_sub(seen.last_seen_at) <= RETENTION_MS);
            }
        }
        let mut groups = ResourceGroups::default();
        for process in &processes {
            add(&mut groups.all, process);
            add(if process.category.desktop() { &mut groups.desktop } else { &mut groups.backend }, process);
        }
        health.collection_ms = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
        let snapshot = ResourceSnapshot {
            read_at: now_ms,
            sample_interval_ms: state.interval_ms,
            app_pid: self.app_pid,
            processes,
            groups,
            host,
            attribution: state.attribution.values().cloned().collect(),
            health,
        };
        state.last = Some(snapshot.clone());
        snapshot
    }

    fn host(&self, now_ms: u64) -> HostState {
        if let Some((_, host)) = self.state().host.as_ref().filter(|(at, _)| now_ms.saturating_sub(*at) < HOST_EVERY_MS) {
            return host.clone();
        }
        let host = (self.probe.host)();
        self.state().host = Some((now_ms, host.clone()));
        host
    }

    /// The samples of the last `window_ms`, in steps of `bucket_ms`, and what each process did in them.
    pub fn history(&self, window_ms: u32, bucket_ms: u32, now_ms: u64) -> Result<ResourceHistory, String> {
        if !(60_000..=3_600_000).contains(&window_ms) || !(5_000..=600_000).contains(&bucket_ms) || bucket_ms > window_ms || window_ms.div_ceil(bucket_ms) > 240 {
            return Err("Choose a window from 1 to 60 minutes and a step from 5 seconds to 10 minutes, at most 240 steps.".into());
        }
        struct Totals {
            samples: u32,
            cpu_sum: f64,
            cpu_peak: f64,
            resident_peak: u64,
            cpu_time_ms: u64,
            read: u64,
            written: u64,
        }
        let state = self.state();
        let from = now_ms.saturating_sub(u64::from(window_ms));
        let count = window_ms.div_ceil(bucket_ms);
        let mut buckets: Vec<HistoryBucket> = (0..count).map(|index| HistoryBucket { start_at: from + u64::from(index) * u64::from(bucket_ms), ..HistoryBucket::default() }).collect();
        let mut totals: HashMap<Identity, Totals> = HashMap::new();
        // The sample before the window says what the first one inside it added.
        let mut previous = state.samples.iter().rev().find(|sample| sample.at < from);
        let mut sample_count = 0;
        for sample in state.samples.iter().filter(|sample| sample.at >= from && sample.at <= now_ms) {
            sample_count += 1;
            let bucket = &mut buckets[(((sample.at - from) / u64::from(bucket_ms)) as usize).min(count as usize - 1)];
            let cpu: f64 = sample.processes.iter().map(|process| process.cpu_percent).sum();
            bucket.samples += 1;
            bucket.cpu_percent_average += cpu;
            bucket.cpu_percent_peak = bucket.cpu_percent_peak.max(cpu);
            bucket.resident_bytes_peak = bucket.resident_bytes_peak.max(sample.processes.iter().map(|process| process.resident_bytes).sum());
            for process in &sample.processes {
                let before = previous.and_then(|previous| previous.find(process.identity));
                let (read, written) = match (process.io, before.and_then(|before| before.io)) {
                    (Some(now), Some(then)) => (now.0.saturating_sub(then.0), now.1.saturating_sub(then.1)),
                    _ => (0, 0),
                };
                bucket.io_read_bytes += read;
                bucket.io_write_bytes += written;
                let total = totals.entry(process.identity).or_insert(Totals { samples: 0, cpu_sum: 0.0, cpu_peak: 0.0, resident_peak: 0, cpu_time_ms: 0, read: 0, written: 0 });
                total.samples += 1;
                total.cpu_sum += process.cpu_percent;
                total.cpu_peak = total.cpu_peak.max(process.cpu_percent);
                total.resident_peak = total.resident_peak.max(process.resident_bytes);
                total.cpu_time_ms += before.map_or(0, |before| process.cpu_time_ms.saturating_sub(before.cpu_time_ms));
                total.read += read;
                total.written += written;
            }
            previous = Some(sample);
        }
        for bucket in &mut buckets {
            if bucket.samples > 0 {
                bucket.cpu_percent_average /= f64::from(bucket.samples);
            }
        }
        let newest = state.samples.back();
        let mut processes: Vec<ProcessSummary> = totals
            .into_iter()
            .filter_map(|(identity, total)| {
                let seen = state.seen.get(&identity)?;
                let current = newest.and_then(|newest| newest.find(identity));
                Some(ProcessSummary {
                    pid: identity.0,
                    start_time_ms: identity.1,
                    name: seen.name.clone(),
                    command: seen.command.clone(),
                    category: seen.category,
                    alive: current.is_some(),
                    samples: total.samples,
                    cpu_time_ms: total.cpu_time_ms,
                    cpu_percent_current: current.map_or(0.0, |current| current.cpu_percent),
                    cpu_percent_average: total.cpu_sum / f64::from(total.samples),
                    cpu_percent_peak: total.cpu_peak,
                    resident_bytes_peak: total.resident_peak,
                    io_read_bytes: total.read,
                    io_write_bytes: total.written,
                })
            })
            .collect();
        processes.sort_by(|a, b| b.cpu_time_ms.cmp(&a.cpu_time_ms).then(b.cpu_percent_peak.total_cmp(&a.cpu_percent_peak)).then(a.pid.cmp(&b.pid)));
        let cpu_time_ms = processes.iter().map(|process| process.cpu_time_ms).sum();
        processes.truncate(MAX_SUMMARIES);
        Ok(ResourceHistory { read_at: now_ms, window_ms, bucket_ms, sample_interval_ms: state.interval_ms, sample_count, cpu_time_ms, buckets, processes })
    }

    /// Sends `signal` to the process the page showed as `pid` started at `start_time_ms`. The process list is read
    /// again first: what the page showed may be seconds old, and a PID is reused.
    pub fn signal(&self, pid: u32, start_time_ms: u64, signal: ProcessSignal) -> Result<SignalResult, String> {
        if pid == self.app_pid {
            return Err("Refusing to signal the Agent app's own process.".into());
        }
        let rows = (self.probe.table)().map_err(|error| format!("Could not refresh process {pid} ({}); refusing to signal a stale identity.", redact(&error)))?;
        let tree = descendants(&rows, self.app_pid);
        let Some((row, depth)) = tree.iter().find(|(row, _)| row.pid == pid) else {
            return Err(format!("Process {pid} is not a live descendant of the Agent app. It might already have exited."));
        };
        if row.start_time_ms != start_time_ms {
            return Err(format!("Process {pid} no longer matches the selected process identity: another process has this PID now. Nothing was signaled."));
        }
        if categorize(&row.command, *depth).desktop() {
            return Err(format!("Process {pid} is part of the Agent window and cannot be signaled from here."));
        }
        (self.probe.signal)(pid, signal).map_err(|error| format!("Could not send {} to process {pid}: {error}", signal.name()))?;
        Ok(SignalResult { pid, signal, signaled: true, message: format!("Sent {} to process {pid}.", signal.name()) })
    }
}

/// A word of `rest` and what follows it.
fn word<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let text = rest.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    *rest = after;
    (!word.is_empty()).then_some(word)
}

/// CPU time as `ps` prints it: `1:02.34` on macOS, `01:02:03` or `2-01:02:03` on Linux.
fn parse_cpu_time(text: &str) -> Option<u64> {
    let (days, clock) = match text.split_once('-') {
        Some((days, clock)) => (days.parse::<u64>().ok()?, clock),
        None => (0, text),
    };
    let mut seconds = 0.0;
    for part in clock.split(':') {
        seconds = seconds * 60.0 + part.replace(',', ".").parse::<f64>().ok().filter(|part| *part >= 0.0)?;
    }
    Some(days * 86_400_000 + (seconds * 1000.0).round() as u64)
}

/// `Dec 20 17:05:11 2026`, the rest of `lstart` after its weekday, read as UTC: `ps` is run with `TZ=UTC`.
fn parse_start(month: &str, day: &str, clock: &str, year: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS.iter().position(|name| *name == month)? as u32 + 1;
    let mut clock = clock.split(':').map(|part| part.parse::<u32>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    Some(time::epoch_ms(year.parse().ok()?, month, day.parse().ok()?, hour, minute, second))
}

/// The columns asked of `ps`, each with an empty header so no header line is printed. One `-o` each: procps reads
/// `pid=,ppid=` as a single column in some personalities.
const PS_COLUMNS: [&str; 9] = ["pid=", "ppid=", "pcpu=", "rss=", "vsz=", "time=", "lstart=", "state=", "command="];

/// The rows of `ps -A -ww` with `PS_COLUMNS`. A line that does not read as one is left out: a process that ended
/// while `ps` printed it.
pub fn parse_ps(text: &str) -> Vec<Row> {
    text.lines()
        .filter_map(|line| {
            let mut rest = line;
            let pid = word(&mut rest)?.parse().ok()?;
            let ppid = word(&mut rest)?.parse().ok()?;
            let cpu_percent = word(&mut rest)?.replace(',', ".").parse().ok()?;
            let resident_kib: u64 = word(&mut rest)?.parse().ok()?;
            let virtual_kib: u64 = word(&mut rest)?.parse().ok()?;
            let cpu_time_ms = parse_cpu_time(word(&mut rest)?)?;
            let (_weekday, month, day, clock, year) = (word(&mut rest)?, word(&mut rest)?, word(&mut rest)?, word(&mut rest)?, word(&mut rest)?);
            let start_time_ms = parse_start(month, day, clock, year)?;
            let status = word(&mut rest)?.to_string();
            Some(Row { pid, ppid, cpu_percent, resident_bytes: resident_kib * 1024, virtual_bytes: virtual_kib * 1024, cpu_time_ms, start_time_ms, status, command: rest.trim().to_string(), io: None })
        })
        .collect()
}

/// User and system time of `/proc/<pid>/stat` in milliseconds, at the 100 ticks a second every Linux build uses.
/// The command in parentheses may hold spaces and parentheses, so the fields count from the last `)`.
fn proc_stat_cpu_ms(stat: &str) -> Option<u64> {
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    // After the command: state is field 3, utime 14 and stime 15.
    let user: u64 = fields.nth(11)?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some((user + system) * 10)
}

/// `read_bytes` and `write_bytes` of `/proc/<pid>/io`: what reached the disk.
fn proc_io(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok());
    Some((field("read_bytes:")?, field("write_bytes:")?))
}

/// The processes of `Get-CimInstance Win32_Process | … | ConvertTo-Json`: an array, or one object for one process.
pub fn parse_cim(text: &str) -> Result<Vec<Row>, String> {
    let value: serde_json::Value = serde_json::from_str(text.trim()).map_err(|error| format!("the process list is not JSON ({error})"))?;
    let entries = match value {
        serde_json::Value::Array(entries) => entries,
        entry @ serde_json::Value::Object(_) => vec![entry],
        _ => return Err("the process list is neither a list nor a process".into()),
    };
    let number = |entry: &serde_json::Value, key: &str| entry[key].as_u64().or_else(|| entry[key].as_f64().map(|value| value.max(0.0) as u64)).unwrap_or(0);
    Ok(entries
        .iter()
        .filter(|entry| entry["ProcessId"].is_number())
        .map(|entry| {
            let name = entry["Name"].as_str().unwrap_or_default();
            Row {
                pid: number(entry, "ProcessId") as u32,
                ppid: number(entry, "ParentProcessId") as u32,
                cpu_percent: 0.0,
                resident_bytes: number(entry, "WorkingSetSize"),
                virtual_bytes: number(entry, "VirtualSize"),
                // Both in units of 100 nanoseconds.
                cpu_time_ms: (number(entry, "KernelModeTime") + number(entry, "UserModeTime")) / 10_000,
                start_time_ms: number(entry, "Start"),
                status: "running".to_string(),
                command: entry["CommandLine"].as_str().filter(|command| !command.trim().is_empty()).unwrap_or(name).to_string(),
                io: Some((number(entry, "ReadTransferCount"), number(entry, "WriteTransferCount"))),
            }
        })
        .collect())
}

const CIM_SCRIPT: &str = "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine,WorkingSetSize,VirtualSize,KernelModeTime,UserModeTime,ReadTransferCount,WriteTransferCount,@{n='Start';e={if ($_.CreationDate) {([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds()} else {0}}} | ConvertTo-Json -Compress";

/// Runs `command` to its end: the PID it ran under, and what it printed.
fn run_child(command: &mut Command, what: &str) -> Result<(u32, String), String> {
    let cannot = |error: std::io::Error| format!("cannot run {what}: {error}");
    let child = command.stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(cannot)?;
    let pid = child.id();
    let output = child.wait_with_output().map_err(cannot)?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{what} failed: {}", error.lines().next().unwrap_or("no message").trim()));
    }
    Ok((pid, String::from_utf8_lossy(&output.stdout).into_owned()))
}

fn run(command: &mut Command, what: &str) -> Result<String, String> {
    run_child(command, what).map(|(_, text)| text)
}

/// The programs this module runs to read the system (`ps`, `powershell`, `pmset`, `taskkill`) run one at a time. Each
/// is a child of the app while it runs, so a process list read beside another of them would hold it.
static HELPERS: Mutex<()> = Mutex::new(());

fn one_helper() -> std::sync::MutexGuard<'static, ()> {
    HELPERS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn system_table() -> Result<Vec<Row>, String> {
    let _alone = one_helper();
    let (reader, mut rows) = if cfg!(windows) {
        let (reader, text) = run_child(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", CIM_SCRIPT]), "powershell")?;
        (reader, parse_cim(&text)?)
    } else {
        // The system's own `ps`, not whichever comes first on PATH.
        let ps = ["/bin/ps", "/usr/bin/ps"].into_iter().find(|path| std::path::Path::new(path).is_file()).unwrap_or("ps");
        let (reader, text) = run_child(Command::new(ps).args(["-A", "-ww"]).args(PS_COLUMNS.into_iter().flat_map(|column| ["-o", column])).env("LC_ALL", "C").env("TZ", "UTC"), "ps")?;
        let rows = parse_ps(&text);
        if rows.is_empty() {
            return Err("ps listed no process in a form Agent reads".into());
        }
        (reader, rows)
    };
    // The program that read the list is in it, as a child of the app. It has ended by the time the list is shown: no
    // process of the app's to show, count or signal. What it started itself hangs from no row then, and goes with it.
    rows.retain(|row| row.pid != reader);
    if cfg!(target_os = "linux") {
        // `ps` prints CPU time in whole seconds there; the kernel's own count is a hundred times finer.
        for row in &mut rows {
            if let Some(cpu_time_ms) = std::fs::read_to_string(format!("/proc/{}/stat", row.pid)).ok().as_deref().and_then(proc_stat_cpu_ms) {
                row.cpu_time_ms = cpu_time_ms;
            }
        }
    }
    Ok(rows)
}

fn system_io(pid: u32) -> IoRead {
    if cfg!(target_os = "linux") {
        return std::fs::read_to_string(format!("/proc/{pid}/io")).ok().as_deref().and_then(proc_io).map_or(IoRead::Inaccessible, |(read, written)| IoRead::Bytes(read, written));
    }
    native_io(pid).unwrap_or(IoRead::Unsupported)
}

/// The disk bytes of `pid` where this system counts them for a process; None where Agent reads no such count.
#[cfg(target_os = "macos")]
fn native_io(pid: u32) -> Option<IoRead> {
    Some(native_usage(pid).map_or(IoRead::Inaccessible, |info| IoRead::Bytes(info[16], info[17])))
}

#[cfg(target_os = "macos")]
pub(super) fn footprint(pid: u32) -> Option<u64> {
    // ri_phys_footprint is the eighth counter after the UUID.
    native_usage(pid).map(|info| info[7])
}

#[cfg(target_os = "macos")]
fn native_usage(pid: u32) -> Option<[u64; 64]> {
    /// `rusage_info_v4` begins with a 16-byte UUID and goes on in 64-bit counters; the buffer is larger than any
    /// version of it, so the call cannot write past it.
    #[repr(C)]
    struct RusageInfo {
        _uuid: [u8; 16],
        counters: [u64; 64],
    }
    const RUSAGE_INFO_V4: i32 = 4;
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut std::ffi::c_void) -> i32;
    }
    let mut info = RusageInfo { _uuid: [0; 16], counters: [0; 64] };
    // SAFETY: the buffer is a live, writable `RusageInfo`, larger than the `rusage_info_v4` flavor 4 fills in.
    let status = unsafe { proc_pid_rusage(pid as i32, RUSAGE_INFO_V4, (&raw mut info).cast()) };
    (status == 0).then_some(info.counters)
}

#[cfg(not(target_os = "macos"))]
fn native_io(_pid: u32) -> Option<IoRead> {
    None
}

fn system_signal(pid: u32, signal: ProcessSignal) -> Result<(), String> {
    if cfg!(windows) {
        let _alone = one_helper();
        // Windows has no SIGINT for another process: without /F the process is asked to close, with it it is ended.
        let mut command = Command::new("taskkill");
        if signal == ProcessSignal::Sigkill {
            command.arg("/F");
        }
        return run(command.args(["/PID", &pid.to_string()]), "taskkill").map(drop);
    }
    native_signal(pid, signal)
}

#[cfg(unix)]
fn native_signal(pid: u32, signal: ProcessSignal) -> Result<(), String> {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    let pid = i32::try_from(pid).ok().filter(|pid| *pid > 1).ok_or("that is not a process a signal may go to")?;
    // SIGINT is 2 and SIGKILL 9 on every Unix.
    let number = match signal {
        ProcessSignal::Sigint => 2,
        ProcessSignal::Sigkill => 9,
    };
    // SAFETY: `kill` takes two integers and touches no memory of this process. The PID is positive, so it names one
    // process, never a group or every process.
    if unsafe { kill(pid, number) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
}

#[cfg(not(unix))]
fn native_signal(_pid: u32, _signal: ProcessSignal) -> Result<(), String> {
    Err("this system has no signals".into())
}

/// `Now drawing from 'AC Power'`, the first line of `pmset -g batt`.
fn pmset_power_source(text: &str) -> Option<String> {
    let source = text.lines().next()?.split('\'').nth(1)?;
    let kind = if source.starts_with("AC") {
        "ac"
    } else if source.starts_with("Battery") {
        "battery"
    } else {
        "ups"
    };
    Some(kind.to_string())
}

/// ` lowpowermode 1` or ` powermode 1` among the settings of `pmset -g`.
fn pmset_low_power(text: &str) -> Option<bool> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        matches!(words.next()?, "lowpowermode" | "powermode").then(|| words.next() == Some("1"))
    })
}

/// `CPU_Speed_Limit = 100` in `pmset -g therm`.
fn pmset_speed_limit(text: &str) -> Option<u32> {
    text.lines().find_map(|line| line.trim().strip_prefix("CPU_Speed_Limit")?.trim_start_matches([' ', '\t', '=']).trim().parse().ok())
}

fn system_host() -> HostState {
    if cfg!(target_os = "macos") {
        let _alone = one_helper();
        let pmset = |arguments: &[&str]| run(Command::new("/usr/bin/pmset").args(arguments), "pmset").ok();
        return HostState {
            power_source: pmset(&["-g", "batt"]).as_deref().and_then(pmset_power_source),
            low_power_mode: pmset(&["-g"]).as_deref().and_then(pmset_low_power),
            cpu_speed_limit_percent: pmset(&["-g", "therm"]).as_deref().and_then(pmset_speed_limit),
        };
    }
    if cfg!(target_os = "linux") {
        // A mains supply that is online, else a battery that exists.
        let supplies: Vec<std::path::PathBuf> = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        let read = |path: std::path::PathBuf| std::fs::read_to_string(path).ok().map(|text| text.trim().to_string());
        let mains = supplies.iter().any(|supply| read(supply.join("type")).as_deref() == Some("Mains") && read(supply.join("online")).as_deref() == Some("1"));
        let battery = supplies.iter().any(|supply| read(supply.join("type")).as_deref() == Some("Battery"));
        let power_source = if mains {
            Some("ac")
        } else if battery {
            Some("battery")
        } else {
            None
        };
        return HostState { power_source: power_source.map(str::to_string), ..HostState::default() };
    }
    HostState::default()
}

#[cfg(test)]
pub mod test_support {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A process list a test writes, and what was signaled through it.
    #[derive(Clone)]
    pub struct Fake {
        pub rows: Arc<Mutex<Result<Vec<Row>, String>>>,
        pub signaled: Arc<Mutex<Vec<(u32, ProcessSignal)>>>,
        pub io: Arc<Mutex<HashMap<u32, IoRead>>>,
    }

    impl Default for Fake {
        fn default() -> Fake {
            Fake { rows: Arc::new(Mutex::new(Ok(Vec::new()))), signaled: Arc::default(), io: Arc::default() }
        }
    }

    impl Fake {
        pub fn probe(&self) -> Probe {
            let (rows, signaled, io) = (self.rows.clone(), self.signaled.clone(), self.io.clone());
            Probe {
                table: Box::new(move || rows.lock().unwrap().clone()),
                io: Box::new(move |pid| io.lock().unwrap().get(&pid).copied().unwrap_or(IoRead::Unsupported)),
                signal: Box::new(move |pid, signal| {
                    signaled.lock().unwrap().push((pid, signal));
                    Ok(())
                }),
                host: Box::new(|| HostState { power_source: Some("ac".into()), low_power_mode: Some(false), cpu_speed_limit_percent: Some(100) }),
            }
        }

        pub fn set(&self, rows: Vec<Row>) {
            *self.rows.lock().unwrap() = Ok(rows);
        }
    }

    pub fn row(pid: u32, ppid: u32, command: &str) -> Row {
        Row {
            pid,
            ppid,
            cpu_percent: 1.0,
            resident_bytes: 1 << 20,
            virtual_bytes: 1 << 30,
            cpu_time_ms: 0,
            start_time_ms: 1_000 + u64::from(pid),
            status: "S".into(),
            command: command.into(),
            io: None,
        }
    }

    /// The app at PID 100 with a webview helper, an agent with a tool, a terminal with a job, and two strangers.
    pub fn family() -> Vec<Row> {
        vec![
            row(1, 0, "/sbin/launchd"),
            row(100, 1, "/Applications/Agent.app/Contents/MacOS/Agent"),
            row(110, 100, "/Applications/Agent.app/Contents/Frameworks/Agent Helper (Renderer).app/Contents/MacOS/Agent Helper (Renderer) --type=renderer --lang=en"),
            row(120, 100, "/usr/local/bin/agent serve --title fake"),
            row(121, 120, "/bin/sleep 30"),
            row(130, 100, "-zsh"),
            row(131, 130, "node server.js"),
            row(200, 1, "/usr/bin/ssh-agent -l"),
            row(201, 200, "/bin/sleep 99"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    fn monitor(fake: &Fake) -> Monitor {
        Monitor::new(fake.probe(), 100)
    }

    #[test]
    fn ps_output_of_macos_and_linux_reads_into_rows() {
        let mac = "  100     1   0.5  20480 400000   1:02.34 Sun Dec 20 17:05:11 2026 S    /Applications/Agent.app/Contents/MacOS/Agent\n  110   100  12,5   1024   2048 123:45.67 Tue Dec  1 09:00:00 2026 R+   /path with spaces/Agent Helper (Renderer) --type=renderer\n";
        let rows = parse_ps(mac);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            Row {
                pid: 100,
                ppid: 1,
                cpu_percent: 0.5,
                resident_bytes: 20480 * 1024,
                virtual_bytes: 400_000 * 1024,
                cpu_time_ms: 62_340,
                start_time_ms: 1_797_786_311_000,
                status: "S".into(),
                command: "/Applications/Agent.app/Contents/MacOS/Agent".into(),
                io: None
            }
        );
        assert_eq!((rows[1].cpu_percent, rows[1].cpu_time_ms, rows[1].status.as_str()), (12.5, (123 * 60 + 45) * 1000 + 670, "R+"));
        assert_eq!(rows[1].start_time_ms, time::epoch_ms(2026, 12, 1, 9, 0, 0));
        assert_eq!(rows[1].command, "/path with spaces/Agent Helper (Renderer) --type=renderer");

        let linux = "    1     0  0.0  1024  2048 00:00:03 Sun Dec 20 10:00:00 2026 S /sbin/init splash\n  900     1 99.9  4096  8192 2-01:02:03 Sun Dec 20 10:00:05 2026 R stress --cpu 1\n  901   900  0.0     0     0 00:00:00 Sun Dec 20 10:00:06 2026 Z\nnot a row at all\n  902   900  x.y     0     0 00:00:00 Sun Dec 20 10:00:06 2026 S broken\n";
        let rows = parse_ps(linux);
        assert_eq!(rows.iter().map(|row| row.pid).collect::<Vec<_>>(), [1, 900, 901], "a line that is not a row is left out");
        assert_eq!(rows[1].cpu_time_ms, ((2 * 24 + 1) * 3600 + 2 * 60 + 3) * 1000);
        assert_eq!((rows[2].status.as_str(), rows[2].command.as_str()), ("Z", ""), "a process with no command left");
        assert_eq!((parse_cpu_time("0:00.05"), parse_cpu_time("00:01:00"), parse_cpu_time("x"), parse_cpu_time("1:-2")), (Some(50), Some(60_000), None, None));
        assert_eq!((parse_start("Feb", "30", "25:00:00", "x"), parse_start("Foo", "1", "0:0:0", "2026"), parse_start("Jan", "1", "0:0", "2026")), (None, None, None));
    }

    #[test]
    fn the_snapshot_holds_the_app_and_its_descendants_only_parents_first() {
        let fake = Fake::default();
        fake.set(family());
        let snapshot = monitor(&fake).sample(5_000);
        let listed: Vec<(u32, u32, ProcessCategory, &str, bool)> =
            snapshot.processes.iter().map(|process| (process.pid, process.depth, process.category, process.name.as_str(), process.signalable)).collect();
        assert_eq!(
            listed,
            [
                (100, 0, ProcessCategory::App, "Agent", false),
                (110, 1, ProcessCategory::Webview, "Webview Renderer", false),
                (120, 1, ProcessCategory::Agent, "agent", true),
                (121, 2, ProcessCategory::Child, "sleep", true),
                (130, 1, ProcessCategory::Terminal, "zsh", true),
                (131, 2, ProcessCategory::Child, "node", true),
            ]
        );
        assert_eq!((snapshot.health.status, snapshot.health.scanned, snapshot.health.retained, snapshot.health.last_sample_at), (MonitorStatus::Ok, 9, 6, Some(5_000)));
        assert_eq!((snapshot.groups.all.process_count, snapshot.groups.desktop.process_count, snapshot.groups.backend.process_count), (6, 2, 4));
        assert_eq!((snapshot.groups.all.resident_bytes, snapshot.groups.backend.cpu_percent), (6 << 20, 4.0));
        assert_eq!((snapshot.app_pid, snapshot.read_at, snapshot.host.power_source.as_deref()), (100, 5_000, Some("ac")));
        assert_eq!(snapshot.processes[1].start_time_ms, 1_110, "the identity the page signals with");
    }

    #[test]
    fn a_process_is_sorted_into_its_kind_by_its_command() {
        let kinds = [
            ("/usr/local/bin/agent serve", 1, ProcessCategory::Agent),
            ("node /opt/claude-agent-acp/dist/index.js", 2, ProcessCategory::Agent),
            ("/opt/homebrew/bin/codex app-server", 1, ProcessCategory::Agent),
            ("sh -c 'opencode run'", 1, ProcessCategory::Agent),
            ("C:\\Tools\\Codex.EXE --acp", 1, ProcessCategory::Agent),
            ("/usr/bin/ssh-agent -l", 1, ProcessCategory::Child),
            ("gpg-agent --daemon", 1, ProcessCategory::Child),
            ("/bin/bash -il", 1, ProcessCategory::Terminal),
            ("/bin/bash -c make", 2, ProcessCategory::Child),
            ("-fish", 1, ProcessCategory::Terminal),
            ("git status", 1, ProcessCategory::Child),
            ("/a/Agent.app/Contents/Frameworks/Agent Helper.app/Contents/MacOS/Agent Helper --type=gpu-process", 1, ProcessCategory::Webview),
            ("/a/Agent Helper --type=utility --utility-sub-type=network.mojom.NetworkService", 1, ProcessCategory::Webview),
            ("precursor --flag", 1, ProcessCategory::Child),
            ("my_codex_wrapper", 1, ProcessCategory::Child),
        ];
        for (command, depth, category) in kinds {
            assert_eq!(categorize(command, depth), category, "{command}");
        }
        assert_eq!(categorize("anything at all", 0), ProcessCategory::App);
        assert_eq!(display_name("/a/Agent Helper --type=gpu-process", ProcessCategory::Webview), "Webview GPU");
        assert_eq!(display_name("/a/Agent Helper --type=ppapi", ProcessCategory::Webview), "Webview Helper");
        assert_eq!(display_name("", ProcessCategory::Child), "(unnamed)");
        assert_eq!(display_name("/Applications/My App.app/Contents/MacOS/My App --flag x", ProcessCategory::Child), "My App");
    }

    #[test]
    fn a_command_line_is_shown_without_its_secrets() {
        let fake = Fake::default();
        let mut rows = family();
        rows[3].command = "/usr/local/bin/agent serve --api-key sk-FAKEfakeFAKEfakeFAKEfake0123456789 --title fake".into();
        rows[6].command = format!("node server.js {}", "x".repeat(MAX_COMMAND * 2));
        fake.set(rows);
        let monitor = monitor(&fake);
        let snapshot = monitor.sample(5_000);
        let shown = serde_json::to_string(&snapshot).unwrap();
        assert!(!shown.contains("sk-FAKE"), "{shown}");
        assert!(snapshot.processes[2].command.contains(ade_core::event::SECRET) && snapshot.processes[2].command.ends_with("--title fake"));
        assert!(snapshot.processes[5].command.chars().count() < MAX_COMMAND + 20);
        let history = serde_json::to_string(&monitor.history(60_000, 5_000, 5_000).unwrap()).unwrap();
        assert!(!history.contains("sk-FAKE"), "the history keeps the redacted command");
    }

    #[test]
    fn cpu_and_io_rates_come_from_two_samples() {
        let fake = Fake::default();
        let mut rows = family();
        rows[3].cpu_percent = 7.0;
        fake.set(rows.clone());
        fake.io.lock().unwrap().extend([(120, IoRead::Bytes(1_000, 5_000)), (121, IoRead::Inaccessible), (130, IoRead::Bytes(0, 0))]);
        let monitor = monitor(&fake);
        let first = monitor.sample(10_000);
        let agent = &first.processes[2];
        assert_eq!((agent.cpu_percent, agent.io_read_bytes, agent.io_read_per_second), (7.0, Some(1_000), None), "one sample has the system's figure and no rate");
        assert_eq!((first.health.inaccessible, first.health.io_supported), (1, true));
        assert_eq!(first.groups.backend.io_read_per_second, None);

        rows[3].cpu_time_ms = 500;
        rows[3].resident_bytes = 5 << 20;
        fake.set(rows.clone());
        fake.io.lock().unwrap().insert(120, IoRead::Bytes(3_000, 5_000));
        let second = monitor.sample(12_000);
        let agent = &second.processes[2];
        assert_eq!(agent.cpu_percent, 25.0, "500 ms of CPU in 2 s");
        assert_eq!((agent.io_read_per_second, agent.io_write_per_second), (Some(1_000.0), Some(0.0)));
        assert_eq!((second.processes[3].io_read_bytes, second.processes[3].io_read_per_second), (None, None));
        assert_eq!((second.groups.backend.io_read_per_second, second.groups.desktop.io_read_per_second), (Some(1_000.0), None));
        assert_eq!((agent.peak_resident_bytes, agent.first_seen_at), (5 << 20, 10_000));

        rows[3].resident_bytes = 1 << 20;
        fake.set(rows.clone());
        // Too close to the last sample to measure: the system's figure again.
        let third = monitor.sample(12_050);
        assert_eq!((third.processes[2].cpu_percent, third.processes[2].peak_resident_bytes), (7.0, 5 << 20));
        // The same PID with another start time is another process: nothing carries over.
        rows[3].start_time_ms += 1;
        rows[3].cpu_time_ms = 9_000;
        fake.set(rows);
        let reused = monitor.sample(20_000);
        assert_eq!((reused.processes[2].cpu_percent, reused.processes[2].first_seen_at, reused.processes[2].peak_resident_bytes), (7.0, 20_000, 1 << 20));
    }

    #[test]
    fn a_process_list_that_cannot_be_read_leaves_the_page_working() {
        let fake = Fake::default();
        *fake.rows.lock().unwrap() = Err("cannot run ps: fake failure with API_KEY=fake-value-5".into());
        let monitor = monitor(&fake);
        let down = monitor.sample(1_000);
        assert_eq!((down.health.status, down.processes.len(), down.health.last_sample_at), (MonitorStatus::Unavailable, 0, None));
        let message = down.health.message.unwrap();
        assert!(message.contains("Retry monitor") && !message.contains("fake-value-5"), "{message}");
        assert!(monitor.history(60_000, 5_000, 1_000).unwrap().processes.is_empty());

        fake.set(family());
        let up = monitor.retry(2_000);
        assert_eq!((up.health.status, up.health.restarts, up.processes.len()), (MonitorStatus::Ok, 1, 6));
        // The app's own process missing from the list: nothing can be told apart.
        fake.set(family().into_iter().filter(|row| row.pid != 100).collect());
        let lost = monitor.sample(3_000);
        assert_eq!((lost.health.status, lost.processes.len(), lost.health.scanned), (MonitorStatus::Degraded, 0, 8));
        assert!(lost.health.message.unwrap().contains("process 100"));
    }

    #[test]
    fn a_ring_of_parents_does_not_hang_the_sample() {
        let fake = Fake::default();
        fake.set(vec![row(100, 300, "Agent"), row(200, 100, "a"), row(300, 200, "b"), row(100, 1, "Agent twice")]);
        let snapshot = monitor(&fake).sample(1);
        assert_eq!(snapshot.processes.iter().map(|process| process.pid).collect::<Vec<_>>(), [100, 200, 300]);
    }

    #[test]
    fn the_snapshot_is_reused_while_it_is_fresh() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        monitor.set_interval(2_000);
        assert_eq!(monitor.snapshot(1_000, 1_000).read_at, 1_000);
        assert_eq!(monitor.snapshot(1_900, 1_000).read_at, 1_000, "under a second old: the same sample");
        let fresh = monitor.snapshot(2_500, 1_000);
        assert_eq!((fresh.read_at, fresh.sample_interval_ms), (2_500, 2_000));
        assert_eq!(monitor.snapshot(2_600, 1_000).read_at, 2_500, "and the new sample is the one reused next");
    }

    #[test]
    fn a_signal_goes_to_a_live_descendant_with_the_same_identity_only() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        let sent = monitor.signal(121, 1_121, ProcessSignal::Sigint).unwrap();
        assert_eq!(sent, SignalResult { pid: 121, signal: ProcessSignal::Sigint, signaled: true, message: "Sent SIGINT to process 121.".into() });
        monitor.signal(120, 1_120, ProcessSignal::Sigkill).unwrap();
        monitor.signal(130, 1_130, ProcessSignal::Sigkill).unwrap();
        assert_eq!(*fake.signaled.lock().unwrap(), [(121, ProcessSignal::Sigint), (120, ProcessSignal::Sigkill), (130, ProcessSignal::Sigkill)]);
        assert_eq!(serde_json::to_string(&ProcessSignal::Sigkill).unwrap(), "\"SIGKILL\"");
    }

    #[test]
    fn a_signal_is_refused_for_the_app_a_stranger_a_reused_pid_and_the_window() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        let refused = [
            (100, 1_100, "Refusing to signal the Agent app's own process."),
            (201, 1_201, "Process 201 is not a live descendant of the Agent app. It might already have exited."),
            (200, 1_200, "Process 200 is not a live descendant of the Agent app. It might already have exited."),
            (1, 1_001, "Process 1 is not a live descendant of the Agent app. It might already have exited."),
            (4242, 0, "Process 4242 is not a live descendant of the Agent app. It might already have exited."),
            (121, 1_122, "Process 121 no longer matches the selected process identity: another process has this PID now. Nothing was signaled."),
            (110, 1_110, "Process 110 is part of the Agent window and cannot be signaled from here."),
        ];
        for (pid, start, message) in refused {
            for signal in [ProcessSignal::Sigint, ProcessSignal::Sigkill] {
                assert_eq!(monitor.signal(pid, start, signal), Err(message.to_string()), "{pid}");
            }
        }
        assert!(fake.signaled.lock().unwrap().is_empty(), "nothing was signaled");
    }

    #[test]
    fn a_signal_reads_the_process_list_again_and_refuses_when_it_cannot() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        monitor.sample(1_000);
        // The process the page still shows ended, and its PID went to a stranger's child.
        fake.set(family().into_iter().map(|row| if row.pid == 121 { Row { ppid: 200, ..row } } else { row }).collect());
        assert_eq!(monitor.signal(121, 1_121, ProcessSignal::Sigkill), Err("Process 121 is not a live descendant of the Agent app. It might already have exited.".to_string()));
        *fake.rows.lock().unwrap() = Err("ps failed: fake".into());
        assert_eq!(monitor.signal(121, 1_121, ProcessSignal::Sigkill), Err("Could not refresh process 121 (ps failed: fake); refusing to signal a stale identity.".to_string()));
        assert!(fake.signaled.lock().unwrap().is_empty());

        // The system's own refusal reaches the page with the signal's name.
        let mut probe = fake.probe();
        probe.signal = Box::new(|_, _| Err("Operation not permitted".into()));
        fake.set(family());
        assert_eq!(Monitor::new(probe, 100).signal(121, 1_121, ProcessSignal::Sigint), Err("Could not send SIGINT to process 121: Operation not permitted".to_string()));
    }

    #[test]
    fn the_history_buckets_samples_and_sums_what_each_process_did() {
        let fake = Fake::default();
        let monitor = monitor(&fake);
        let mut rows = family();
        // A sample every 10 s for 100 s. The agent uses 1 s of CPU and reads 1000 bytes in each step; the terminal's
        // job uses half a second in each of the last three.
        for step in 0..=10u64 {
            rows[3].cpu_time_ms = step * 1_000;
            fake.io.lock().unwrap().insert(120, IoRead::Bytes(step * 1_000, step * 10));
            if step == 6 {
                // The tool ends halfway.
                rows.retain(|row| row.pid != 121);
            }
            if step >= 8 {
                rows.iter_mut().find(|row| row.pid == 131).unwrap().cpu_time_ms += 500;
            }
            fake.set(rows.clone());
            monitor.sample(1_000_000 + step * 10_000);
        }
        let history = monitor.history(60_000, 30_000, 1_100_000).unwrap();
        assert_eq!((history.window_ms, history.bucket_ms, history.sample_count, history.buckets.len()), (60_000, 30_000, 7, 2));
        assert_eq!(
            history.buckets.iter().map(|bucket| (bucket.start_at, bucket.samples, bucket.io_read_bytes, bucket.io_write_bytes)).collect::<Vec<_>>(),
            [(1_040_000, 3, 3_000, 30), (1_070_000, 4, 4_000, 40)]
        );
        // Measured from CPU time between samples: the agent's 10 % alone, then 15 % with the job in three samples of four.
        assert_eq!((history.buckets[0].cpu_percent_average, history.buckets[0].cpu_percent_peak, history.buckets[0].resident_bytes_peak), (10.0, 10.0, 6 << 20));
        assert_eq!((history.buckets[1].cpu_percent_average, history.buckets[1].cpu_percent_peak, history.buckets[1].resident_bytes_peak), (13.75, 15.0, 5 << 20));
        let agent = &history.processes[0];
        assert_eq!((agent.pid, agent.name.as_str(), agent.category, agent.alive, agent.samples), (120, "agent", ProcessCategory::Agent, true, 7));
        assert_eq!((agent.cpu_time_ms, agent.cpu_percent_average, agent.cpu_percent_peak, agent.cpu_percent_current), (7_000, 10.0, 10.0, 10.0));
        assert_eq!((agent.io_read_bytes, agent.io_write_bytes, history.cpu_time_ms), (7_000, 70, 8_500));
        let job = &history.processes[1];
        assert_eq!((job.pid, job.cpu_time_ms, job.cpu_percent_peak, job.cpu_percent_current, job.samples), (131, 1_500, 5.0, 5.0, 7));
        let tool = history.processes.iter().find(|process| process.pid == 121).unwrap();
        assert_eq!((tool.alive, tool.samples, tool.cpu_percent_current), (false, 2, 0.0), "in the window until it ended");
        assert_eq!(history.processes.len(), 6);

        // An empty window has its buckets and no process.
        let later = monitor.history(60_000, 5_000, 2_000_000).unwrap();
        assert_eq!((later.sample_count, later.buckets.len(), later.processes.len()), (0, 12, 0));
    }

    #[test]
    fn the_history_refuses_a_window_it_cannot_draw() {
        let monitor = monitor(&Fake::default());
        for (window, bucket) in [(59_999, 5_000), (3_600_001, 60_000), (60_000, 4_999), (600_000, 600_001), (60_000, 120_000), (3_600_000, 5_000)] {
            assert!(monitor.history(window, bucket, 1).unwrap_err().starts_with("Choose a window from 1 to 60 minutes"), "{window} {bucket}");
        }
        assert!(monitor.history(3_600_000, 15_000, 1).is_ok());
        assert_eq!(monitor.history(300_000, 15_000, 1).unwrap().buckets.len(), 20);
    }

    #[test]
    fn old_samples_leave_the_history() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        monitor.sample(1_000);
        monitor.sample(1_000 + RETENTION_MS);
        monitor.sample(1_001 + RETENTION_MS);
        assert_eq!(monitor.state().samples.len(), 2, "the hour-old sample is gone");
        fake.set(family().into_iter().filter(|row| row.pid != 131).collect());
        monitor.sample(2_002 + 2 * RETENTION_MS);
        assert!(!monitor.state().seen.contains_key(&(131, 1_131)), "and what it knew of a process long gone");
    }

    #[test]
    fn io_the_app_counts_itself_adds_up_by_purpose() {
        let fake = Fake::default();
        fake.set(family());
        let monitor = monitor(&fake);
        monitor.record_io("diagnostics", "log.read", 100, 0, Duration::from_micros(40));
        monitor.record_io("diagnostics", "log.read", 50, 0, Duration::from_micros(60));
        monitor.record_io("feedback", "store.write", 0, 900, Duration::from_micros(5));
        assert_eq!(
            monitor.sample(1).attribution,
            [
                IoAttribution { component: "diagnostics".into(), operation: "log.read".into(), read_bytes: 150, write_bytes: 0, count: 2, duration_micros: 100 },
                IoAttribution { component: "feedback".into(), operation: "store.write".into(), read_bytes: 0, write_bytes: 900, count: 1, duration_micros: 5 },
            ]
        );
    }

    #[test]
    fn the_systems_own_files_and_commands_read_as_expected() {
        assert_eq!(proc_stat_cpu_ms("4242 (tmux: server (1)) S 1 4242 4242 0 -1 4194560 100 0 0 0 150 50 0 0 20 0 1 0 12345 1000 200 18446744073709551615"), Some(2_000));
        assert_eq!((proc_stat_cpu_ms("4242 (x) S 1"), proc_stat_cpu_ms("nothing")), (None, None));
        assert_eq!(proc_io("rchar: 10\nwchar: 20\nsyscr: 1\nsyscw: 2\nread_bytes: 4096\nwrite_bytes: 8192\ncancelled_write_bytes: 0\n"), Some((4096, 8192)));
        assert_eq!(proc_io("rchar: 10\n"), None);
        assert_eq!(pmset_power_source("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged;\n").as_deref(), Some("ac"));
        assert_eq!(pmset_power_source("Now drawing from 'Battery Power'\n").as_deref(), Some("battery"));
        assert_eq!((pmset_power_source("Now drawing from 'UPS Power'\n").as_deref(), pmset_power_source("")), (Some("ups"), None));
        assert_eq!(pmset_low_power("System-wide power settings:\nCurrently in use:\n standby              1\n lowpowermode         1\n"), Some(true));
        assert_eq!((pmset_low_power(" powermode            0\n"), pmset_low_power(" standby 1\n")), (Some(false), None));
        assert_eq!(pmset_speed_limit("CPU Power notify\n\tCPU_Scheduler_Limit \t= 100\n\tCPU_Available_CPUs \t= 10\n\tCPU_Speed_Limit \t= 78\n"), Some(78));
        assert_eq!(pmset_speed_limit("Note: No thermal warning level has been recorded\n"), None);

        let cim = r#"[{"ProcessId":100,"ParentProcessId":4,"Name":"Agent.exe","CommandLine":"\"C:\\Program Files\\Agent\\Agent.exe\"","WorkingSetSize":1048576,"VirtualSize":2097152,"KernelModeTime":10000000,"UserModeTime":20000000,"ReadTransferCount":10,"WriteTransferCount":20,"Start":1797786311000},{"ProcessId":4,"ParentProcessId":0,"Name":"System","CommandLine":null,"WorkingSetSize":null,"Start":0},{"Name":"no id"}]"#;
        let rows = parse_cim(cim).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].pid, rows[0].ppid, rows[0].cpu_time_ms, rows[0].start_time_ms, rows[0].io), (100, 4, 3_000, 1_797_786_311_000, Some((10, 20))));
        assert_eq!((rows[0].command.as_str(), rows[1].command.as_str(), rows[1].resident_bytes), ("\"C:\\Program Files\\Agent\\Agent.exe\"", "System", 0));
        assert_eq!(parse_cim(r#"{"ProcessId":7,"Name":"one.exe"}"#).unwrap().len(), 1, "one process comes as an object, not a list");
        assert!(parse_cim("Get-CimInstance : Access denied").is_err() && parse_cim("3").is_err());
    }

    /// `ps` lists itself, as a child of the process that started it. The list this module hands on leaves that one
    /// out: it has ended by the time anyone could look at it, so it is no process of the app's to show, count or
    /// offer a signal. Read from several threads at once, no list holds another thread's `ps` either.
    #[cfg(unix)]
    #[test]
    fn the_system_table_leaves_out_the_ps_that_read_it() {
        let own = PS_COLUMNS.map(|column| format!("-o {column}")).join(" ");
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for _ in 0..4 {
                        let rows = system_table().unwrap();
                        assert!(rows.iter().any(|row| row.pid == std::process::id()), "this process is in the list");
                        // Another copy of these tests may run on this machine: only this process's readers count.
                        let readers: Vec<&Row> = rows.iter().filter(|row| row.ppid == std::process::id() && row.command.contains(&own)).collect();
                        assert!(readers.is_empty(), "{readers:?}");
                    }
                });
            }
        });
    }

    /// The real calls, on a process this test starts itself: the system's list holds it as this process's child, a
    /// signal ends it, and nothing but that child is ever signaled. SIGKILL, because a test run in the background
    /// hands its children an ignored SIGINT.
    #[cfg(unix)]
    #[test]
    fn the_system_probe_lists_and_signals_a_child_of_this_process() {
        let mut child = Command::new("/bin/sleep").arg("600").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let monitor = Monitor::new(Probe::system(), std::process::id());
        let snapshot = monitor.sample(time::now_ms());
        assert_eq!(snapshot.health.status, MonitorStatus::Ok, "{:?}", snapshot.health.message);
        assert_eq!((snapshot.processes[0].pid, snapshot.processes[0].category), (std::process::id(), ProcessCategory::App));
        assert!(!snapshot.processes.iter().any(|process| process.command.contains("-o pid= -o ppid=")), "the `ps` that read the list is not shown as a process of the app");
        let listed = snapshot.processes.iter().find(|process| process.pid == child.id()).expect("the child is in the list").clone();
        assert_eq!((listed.depth, listed.category, listed.signalable, listed.name.as_str()), (1, ProcessCategory::Child, true, "sleep"));
        assert!(listed.start_time_ms > 1_600_000_000_000 && listed.resident_bytes > 0, "{listed:?}");
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert!(snapshot.health.io_supported && listed.io_read_bytes.is_some(), "disk I/O is read for the app's own processes");
        }

        assert!(monitor.signal(child.id(), listed.start_time_ms + 1_000, ProcessSignal::Sigint).unwrap_err().contains("no longer matches"));
        assert!(monitor.signal(1, 0, ProcessSignal::Sigkill).is_err(), "the system's first process is nobody's child here");
        assert!(child.try_wait().unwrap().is_none(), "a refused signal left the child running");
        monitor.signal(child.id(), listed.start_time_ms, ProcessSignal::Sigkill).unwrap();
        let ended = child.wait().unwrap();
        assert_eq!(std::os::unix::process::ExitStatusExt::signal(&ended), Some(9), "the signal ended it");
        assert!(monitor.signal(child.id(), listed.start_time_ms, ProcessSignal::Sigkill).unwrap_err().contains("not a live descendant"));
    }
}
