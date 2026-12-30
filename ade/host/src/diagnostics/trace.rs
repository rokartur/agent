//! Agent's own trace (OPS-08, OPS-09): spans the app records about its own work, one JSON object a line in
//! `<root>/traces/ade.trace.ndjson`, and what the Diagnostics page and `trace summary` read back from it.
//!
//! A span's name is the code's; every attribute and message is redacted and cut to size before it is written, so the
//! file holds no more of a secret than the log does. The file rotates at 2 MiB and keeps three older ones.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ade_core::log::redact;
use serde::{Deserialize, Serialize};

use super::time;

pub const FILE: &str = "ade.trace.ndjson";
pub const RECORD: &str = "ade-span";
const ROTATE_AT: u64 = 2 << 20;
/// Older files kept beside the one being written.
pub const KEPT: u32 = 3;
const MAX_VALUE: usize = 500;
const MAX_NAME: usize = 200;
const MAX_ATTRIBUTES: usize = 32;
const MAX_EVENTS: usize = 16;
const TRUNCATED: &str = "…[truncated]";
/// A span this long or longer is slow.
pub const SLOW_MS: u32 = 1000;
const TOP: usize = 10;
const RECENT: usize = 20;
/// Finished spans waiting for the exporter; the oldest goes when a receiver is slower than the app.
const QUEUE: usize = 2048;
/// How far a trace's clock may be from the wall clock before a new span stops using it.
const DRIFT: Duration = Duration::from_secs(1);

pub fn trace_path(root: &Path) -> PathBuf {
    root.join("traces").join(FILE)
}

/// The file `count` rotations back.
pub fn rotated(path: &Path, count: u32) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{count}"));
    path.with_file_name(name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusCode {
    #[default]
    Ok,
    Error,
    Interrupted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanStatus {
    pub code: StatusCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanEvent {
    pub time_unix_nano: String,
    /// `warning` or `error`.
    pub level: String,
    pub message: String,
}

/// One line of the trace file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanRecord {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub trace_id: String,
    pub span_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    pub start_time_unix_nano: String,
    pub end_time_unix_nano: String,
    pub duration_ms: f64,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub events: Vec<SpanEvent>,
    #[serde(default)]
    pub status: SpanStatus,
}

impl SpanRecord {
    /// When the span ended, in milliseconds since the Unix epoch.
    pub fn ended_at(&self) -> u64 {
        self.end_time_unix_nano.parse::<u128>().map_or(0, |nanos| (nanos / 1_000_000) as u64)
    }
}

/// `bytes` random bytes as hex: a span's ids, a report's one-off id.
pub fn random_hex(bytes: usize) -> String {
    use ring::rand::SecureRandom as _;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut buffer = vec![0u8; bytes];
    if ring::rand::SystemRandom::new().fill(&mut buffer).is_err() {
        // No system randomness: the ids only have to differ, which a mixed clock and counter do.
        let mut seed = time::now_ms() ^ (u64::from(std::process::id()) << 32) ^ COUNT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for byte in &mut buffer {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            *byte = (seed >> 56) as u8;
        }
    }
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `text` without secrets and no longer than `max` characters.
pub fn clean(text: &str, max: usize) -> String {
    let clean = redact(text);
    match clean.char_indices().nth(max) {
        Some((at, _)) => format!("{}{TRUNCATED}", &clean[..at]),
        None => clean,
    }
}

struct Sink {
    file: std::fs::File,
    size: u64,
}

struct Inner {
    /// None records nothing: a benchmark's run.
    path: Option<PathBuf>,
    sink: Mutex<Option<Sink>>,
    queue: Mutex<VecDeque<SpanRecord>>,
    /// A traces endpoint is configured, so finished spans are kept for the exporter.
    exporting: AtomicBool,
    reported: AtomicBool,
}

/// Records spans into the trace file. Cheap to clone; every clone writes the same file.
#[derive(Clone)]
pub struct Tracer(Arc<Inner>);

impl Tracer {
    pub fn new(root: &Path) -> Tracer {
        Tracer::over(Some(trace_path(root)))
    }

    /// A tracer that records nothing.
    pub fn disabled() -> Tracer {
        Tracer::over(None)
    }

    fn over(path: Option<PathBuf>) -> Tracer {
        Tracer(Arc::new(Inner { path, sink: Mutex::new(None), queue: Mutex::new(VecDeque::new()), exporting: AtomicBool::new(false), reported: AtomicBool::new(false) }))
    }

    /// A span that ends when it is dropped.
    pub fn span(&self, name: &str) -> Span {
        self.start(name, random_hex(16), None, Anchor::now())
    }

    fn start(&self, name: &str, trace_id: String, parent: Option<String>, anchor: Anchor) -> Span {
        let started = Instant::now();
        let record = SpanRecord {
            kind: RECORD.to_string(),
            name: clean(name, MAX_NAME),
            trace_id,
            span_id: random_hex(8),
            parent_span_id: parent,
            start_time_unix_nano: anchor.nanos(started).to_string(),
            end_time_unix_nano: String::new(),
            duration_ms: 0.0,
            attributes: BTreeMap::new(),
            events: Vec::new(),
            status: SpanStatus::default(),
        };
        Span { tracer: self.clone(), record, started, anchor }
    }

    pub fn set_exporting(&self, exporting: bool) {
        self.0.exporting.store(exporting, Ordering::Relaxed);
    }

    /// Up to `max` finished spans the exporter has not taken yet, oldest first.
    pub fn drain(&self, max: usize) -> Vec<SpanRecord> {
        let mut queue = self.0.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let count = max.min(queue.len());
        queue.drain(..count).collect()
    }

    fn finish(&self, record: SpanRecord) {
        let Some(path) = &self.0.path else { return };
        if let Err(error) = self.write(path, &record)
            && !self.0.reported.swap(true, Ordering::Relaxed)
        {
            eprintln!("ade: the trace file {} is not being written: {error}", path.display());
        }
        if self.0.exporting.load(Ordering::Relaxed) {
            let mut queue = self.0.queue.lock().unwrap_or_else(PoisonError::into_inner);
            if queue.len() == QUEUE {
                queue.pop_front();
            }
            queue.push_back(record);
        }
    }

    fn write(&self, path: &Path, record: &SpanRecord) -> Result<(), String> {
        let mut line = serde_json::to_string(record).map_err(|error| error.to_string())?;
        line.push('\n');
        let mut sink = self.0.sink.lock().unwrap_or_else(PoisonError::into_inner);
        if sink.is_none() {
            *sink = Some(open(path)?);
        }
        if sink.as_ref().is_some_and(|sink| sink.size >= ROTATE_AT) {
            // Closed before the rename: Windows does not rename an open file.
            *sink = None;
            rotate(path);
            *sink = Some(open(path)?);
        }
        let sink = sink.as_mut().expect("opened above");
        sink.file.write_all(line.as_bytes()).map_err(|error| error.to_string())?;
        sink.size += line.len() as u64;
        Ok(())
    }
}

fn open(path: &Path) -> Result<Sink, String> {
    super::files::private_dir(path.parent().unwrap_or(Path::new(".")))?;
    let file = super::files::create_private(path, true).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    Ok(Sink { file, size })
}

/// Moves each file one place back; the oldest of them goes.
fn rotate(path: &Path) {
    let _ = std::fs::remove_file(rotated(path, KEPT));
    for count in (1..KEPT).rev() {
        let _ = std::fs::rename(rotated(path, count), rotated(path, count + 1));
    }
    let _ = std::fs::rename(path, rotated(path, 1));
}

/// Where a trace's clock starts: the wall clock when its first span began, and the steady clock at that moment. Every
/// span of the trace reads its times from this pair, so a span starts and ends within the one it is under whatever
/// the wall clock does meanwhile. A span that read the wall clock for itself could end a millisecond after its parent.
#[derive(Clone, Copy)]
struct Anchor {
    wall_nanos: u128,
    at: Instant,
}

impl Anchor {
    fn now() -> Anchor {
        Anchor { wall_nanos: u128::from(time::now_ms()) * 1_000_000, at: Instant::now() }
    }

    /// Nanoseconds since the Unix epoch at `at` by this clock.
    fn nanos(&self, at: Instant) -> u128 {
        self.wall_nanos + at.saturating_duration_since(self.at).as_nanos()
    }

    /// This clock while it agrees with the wall clock, else a new one. The steady clock stands still while the
    /// machine sleeps, and a span that starts after that is not dated before it.
    fn kept(self) -> Anchor {
        let fresh = Anchor::now();
        if fresh.wall_nanos.abs_diff(self.nanos(fresh.at)) > DRIFT.as_nanos() { fresh } else { self }
    }
}

/// A piece of the app's work being timed. Dropping it ends it; one that was not failed ended well.
pub struct Span {
    tracer: Tracer,
    record: SpanRecord,
    started: Instant,
    anchor: Anchor,
}

impl Span {
    /// Sets an attribute. The value is redacted and cut to 500 characters before it is kept.
    pub fn attr(&mut self, key: &str, value: impl std::fmt::Display) -> &mut Span {
        if self.record.attributes.len() < MAX_ATTRIBUTES || self.record.attributes.contains_key(key) {
            self.record.attributes.insert(clean(key, 64), clean(&value.to_string(), MAX_VALUE));
        }
        self
    }

    /// Notes something that went wrong without failing the span.
    pub fn warn(&mut self, message: &str) {
        self.event("warning", message);
    }

    /// Ends the span as failed with `message` as its cause.
    pub fn fail(&mut self, message: &str) {
        self.record.status = SpanStatus { code: StatusCode::Error, message: Some(clean(message, MAX_VALUE)) };
        self.event("error", message);
    }

    /// Ends the span as stopped before it finished: a cancel, not a failure.
    pub fn interrupt(&mut self) {
        self.record.status = SpanStatus { code: StatusCode::Interrupted, message: None };
    }

    /// A span of the same trace under this one.
    pub fn child(&self, name: &str) -> Span {
        self.tracer.start(name, self.record.trace_id.clone(), Some(self.record.span_id.clone()), self.anchor.kept())
    }

    fn event(&mut self, level: &str, message: &str) {
        if self.record.events.len() < MAX_EVENTS {
            self.record.events.push(SpanEvent { time_unix_nano: self.anchor.nanos(Instant::now()).to_string(), level: level.to_string(), message: clean(message, MAX_VALUE) });
        }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let ended = Instant::now();
        self.record.end_time_unix_nano = self.anchor.nanos(ended).to_string();
        self.record.duration_ms = (ended.saturating_duration_since(self.started).as_secs_f64() * 1_000_000.0).round() / 1000.0;
        let record = std::mem::take(&mut self.record);
        self.tracer.finish(record);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TraceErrorKind {
    TraceFileNotFound,
    TraceFileReadFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TraceError {
    pub kind: TraceErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SpanStat {
    pub name: String,
    pub count: u32,
    pub failure_count: u32,
    pub average_ms: f64,
    pub max_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SpanOccurrence {
    pub name: String,
    pub duration_ms: f64,
    pub ended_at: u64,
    pub trace_id: String,
    pub span_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SpanFailure {
    pub name: String,
    pub cause: String,
    pub duration_ms: f64,
    pub ended_at: u64,
    pub trace_id: String,
    pub span_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct FailureGroup {
    pub name: String,
    pub cause: String,
    pub count: u32,
    pub last_seen_at: u64,
    pub trace_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct SpanLog {
    pub at: u64,
    pub level: String,
    pub span: String,
    pub message: String,
    pub trace_id: String,
    pub span_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct LevelCount {
    pub level: String,
    pub count: u32,
}

/// What the trace files say, for the Diagnostics page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct TraceDiagnostics {
    pub trace_file: String,
    pub scanned_files: Vec<String>,
    pub read_at: u64,
    pub record_count: u32,
    pub parse_error_count: u32,
    pub first_span_at: Option<u64>,
    pub last_span_at: Option<u64>,
    pub failure_count: u32,
    pub interruption_count: u32,
    pub slow_span_threshold_ms: u32,
    pub slow_span_count: u32,
    pub log_level_counts: Vec<LevelCount>,
    pub top_spans: Vec<SpanStat>,
    pub slowest_spans: Vec<SpanOccurrence>,
    pub common_failures: Vec<FailureGroup>,
    pub latest_failures: Vec<SpanFailure>,
    pub latest_logs: Vec<SpanLog>,
    /// A file could not be read, so the numbers may be short.
    pub partial_failure: bool,
    pub error: Option<TraceError>,
}

/// The spans of the trace file and its rotated files, oldest file first.
struct Scan {
    records: Vec<SpanRecord>,
    parse_errors: u32,
    scanned: Vec<PathBuf>,
    /// The first file that could not be read, and why.
    failed: Option<(PathBuf, String)>,
}

fn scan(path: &Path) -> Scan {
    let mut scan = Scan { records: Vec::new(), parse_errors: 0, scanned: Vec::new(), failed: None };
    let files = (1..=KEPT).rev().map(|count| rotated(path, count)).chain(std::iter::once(path.to_path_buf()));
    for file in files {
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                if scan.failed.is_none() {
                    scan.failed = Some((file, error.to_string()));
                }
                continue;
            }
        };
        scan.scanned.push(file);
        for line in String::from_utf8_lossy(&bytes).lines().filter(|line| !line.trim().is_empty()) {
            match serde_json::from_str::<SpanRecord>(line) {
                Ok(record) if !record.name.is_empty() && !record.trace_id.is_empty() && !record.span_id.is_empty() && record.duration_ms.is_finite() && record.ended_at() > 0 => {
                    scan.records.push(record)
                }
                _ => scan.parse_errors += 1,
            }
        }
    }
    scan
}

fn cause(record: &SpanRecord) -> String {
    record.status.message.clone().filter(|message| !message.is_empty()).unwrap_or_else(|| "No cause recorded".to_string())
}

/// Reads the trace at `path` with its rotated files and counts what the page shows.
pub fn read(path: &Path, now_ms: u64) -> TraceDiagnostics {
    let scan = scan(path);
    let mut diagnostics = TraceDiagnostics {
        trace_file: path.display().to_string(),
        scanned_files: scan.scanned.iter().map(|file| file.display().to_string()).collect(),
        read_at: now_ms,
        record_count: scan.records.len() as u32,
        parse_error_count: scan.parse_errors,
        first_span_at: scan.records.iter().map(SpanRecord::ended_at).min(),
        last_span_at: scan.records.iter().map(SpanRecord::ended_at).max(),
        failure_count: 0,
        interruption_count: 0,
        slow_span_threshold_ms: SLOW_MS,
        slow_span_count: 0,
        log_level_counts: Vec::new(),
        top_spans: Vec::new(),
        slowest_spans: Vec::new(),
        common_failures: Vec::new(),
        latest_failures: Vec::new(),
        latest_logs: Vec::new(),
        partial_failure: scan.failed.is_some() && !scan.scanned.is_empty(),
        error: None,
    };
    diagnostics.error = match &scan.failed {
        Some((file, error)) => Some(TraceError { kind: TraceErrorKind::TraceFileReadFailed, message: format!("Failed to read local trace file '{}': {error}.", file.display()) }),
        None if scan.scanned.is_empty() => Some(TraceError { kind: TraceErrorKind::TraceFileNotFound, message: "No local trace files were found.".to_string() }),
        None => None,
    };

    let mut by_name: HashMap<&str, (u32, u32, f64, f64)> = HashMap::new();
    let mut failures: HashMap<(&str, String), FailureGroup> = HashMap::new();
    let mut levels: BTreeMap<&str, u32> = BTreeMap::new();
    for record in &scan.records {
        let failed = record.status.code == StatusCode::Error;
        diagnostics.failure_count += u32::from(failed);
        diagnostics.interruption_count += u32::from(record.status.code == StatusCode::Interrupted);
        diagnostics.slow_span_count += u32::from(record.duration_ms >= f64::from(SLOW_MS));
        let stat = by_name.entry(&record.name).or_default();
        *stat = (stat.0 + 1, stat.1 + u32::from(failed), stat.2 + record.duration_ms, stat.3.max(record.duration_ms));
        diagnostics.slowest_spans.push(SpanOccurrence {
            name: record.name.clone(),
            duration_ms: record.duration_ms,
            ended_at: record.ended_at(),
            trace_id: record.trace_id.clone(),
            span_id: record.span_id.clone(),
        });
        if failed {
            let cause = cause(record);
            diagnostics.latest_failures.push(SpanFailure {
                name: record.name.clone(),
                cause: cause.clone(),
                duration_ms: record.duration_ms,
                ended_at: record.ended_at(),
                trace_id: record.trace_id.clone(),
                span_id: record.span_id.clone(),
            });
            let group = failures.entry((record.name.as_str(), cause.clone())).or_insert_with(|| FailureGroup { name: record.name.clone(), cause, count: 0, last_seen_at: 0, trace_id: String::new() });
            group.count += 1;
            if record.ended_at() >= group.last_seen_at {
                group.last_seen_at = record.ended_at();
                group.trace_id = record.trace_id.clone();
            }
        }
        for event in &record.events {
            *levels.entry(&event.level).or_default() += 1;
            let at = event.time_unix_nano.parse::<u128>().map_or(record.ended_at(), |nanos| (nanos / 1_000_000) as u64);
            diagnostics.latest_logs.push(SpanLog {
                at,
                level: event.level.clone(),
                span: record.name.clone(),
                message: event.message.clone(),
                trace_id: record.trace_id.clone(),
                span_id: record.span_id.clone(),
            });
        }
    }
    diagnostics.log_level_counts = levels.into_iter().map(|(level, count)| LevelCount { level: level.to_string(), count }).collect();
    diagnostics.top_spans =
        by_name.into_iter().map(|(name, (count, failure_count, total, max_ms))| SpanStat { name: name.to_string(), count, failure_count, average_ms: total / f64::from(count), max_ms }).collect();
    diagnostics.top_spans.sort_by(|a, b| b.count.cmp(&a.count).then(b.max_ms.total_cmp(&a.max_ms)).then_with(|| a.name.cmp(&b.name)));
    diagnostics.top_spans.truncate(TOP);
    diagnostics.slowest_spans.sort_by(|a, b| b.duration_ms.total_cmp(&a.duration_ms).then(b.ended_at.cmp(&a.ended_at)));
    diagnostics.slowest_spans.truncate(RECENT);
    diagnostics.latest_failures.sort_by_key(|failure| std::cmp::Reverse(failure.ended_at));
    diagnostics.latest_failures.truncate(RECENT);
    diagnostics.latest_logs.sort_by_key(|log| std::cmp::Reverse(log.at));
    diagnostics.latest_logs.truncate(RECENT);
    diagnostics.common_failures = failures.into_values().collect();
    diagnostics.common_failures.sort_by(|a, b| b.count.cmp(&a.count).then(b.last_seen_at.cmp(&a.last_seen_at)).then_with(|| a.name.cmp(&b.name)));
    diagnostics.common_failures.truncate(TOP);
    diagnostics
}

/// A duration for a terminal: `340 ms`, `1.20 s`, `12.5 s`.
pub fn format_ms(ms: f64) -> String {
    if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else if ms < 10_000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{:.1} s", ms / 1000.0)
    }
}

/// The value at `percent` of `sorted`, nearest rank.
fn percentile(sorted: &[f64], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted[rank - 1]
}

/// `trace summary`: one line a span name with its count, rate and durations, for the spans that ended in the last
/// `since`, or all of them. `limit` names are listed, busiest first.
pub fn summary(path: &Path, since: Option<Duration>, limit: usize, now_ms: u64) -> Result<String, String> {
    let scan = scan(path);
    if let (Some((file, error)), true) = (&scan.failed, scan.scanned.is_empty()) {
        return Err(format!("Cannot read {}: {error}. The trace files are unchanged; check their permissions and try again.", file.display()));
    }
    let from = since.map(|since| now_ms.saturating_sub(since.as_millis() as u64));
    let records: Vec<&SpanRecord> = scan.records.iter().filter(|record| from.is_none_or(|from| record.ended_at() >= from)).collect();
    let mut text = String::new();
    if records.is_empty() {
        text.push_str(&format!("No spans found in {} or its rotated files{}.\n", path.display(), if since.is_some() { " in that window" } else { "" }));
    } else {
        let first = records.iter().map(|record| record.ended_at()).min().unwrap_or(now_ms);
        let last = records.iter().map(|record| record.ended_at()).max().unwrap_or(now_ms);
        // A rate over less than a minute would read as a burst that never happened.
        let minutes = (since.map_or(last - first, |since| since.as_millis() as u64) as f64 / 60_000.0).max(1.0);
        text.push_str(&format!("{} span{} ended from {} to {} ({minutes:.0} min).\n\n", records.len(), if records.len() == 1 { "" } else { "s" }, time::iso(first), time::iso(last)));
        let mut names: HashMap<&str, Vec<&SpanRecord>> = HashMap::new();
        for record in &records {
            names.entry(&record.name).or_default().push(record);
        }
        let mut names: Vec<(&str, Vec<&SpanRecord>)> = names.into_iter().collect();
        names.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
        let width = names.iter().take(limit).map(|(name, _)| name.chars().count()).max().unwrap_or(4).max(4);
        text.push_str(&format!("{:<width$}  {:>6}  {:>7}  {:>8}  {:>8}  {:>8}  {:>11}  {:>6}\n", "NAME", "COUNT", "/MIN", "P50", "P90", "MAX", "INTERRUPTED", "FAILED"));
        for (name, spans) in names.iter().take(limit) {
            let mut durations: Vec<f64> = spans.iter().map(|span| span.duration_ms).collect();
            durations.sort_by(f64::total_cmp);
            let count = |code| spans.iter().filter(|span| span.status.code == code).count();
            text.push_str(&format!(
                "{name:<width$}  {:>6}  {:>7.2}  {:>8}  {:>8}  {:>8}  {:>11}  {:>6}\n",
                spans.len(),
                spans.len() as f64 / minutes,
                format_ms(percentile(&durations, 50)),
                format_ms(percentile(&durations, 90)),
                format_ms(durations[durations.len() - 1]),
                count(StatusCode::Interrupted),
                count(StatusCode::Error),
            ));
        }
        if names.len() > limit {
            let more = names.len() - limit;
            text.push_str(&format!("\n{more} more span name{}. Use --limit to show more.\n", if more == 1 { "" } else { "s" }));
        }
    }
    if scan.parse_errors > 0 {
        let (lines, are) = if scan.parse_errors == 1 { ("line", "is not a span") } else { ("lines", "are not spans") };
        text.push_str(&format!("Skipped {} {lines} that {are}.\n", scan.parse_errors));
    }
    if let Some((file, error)) = &scan.failed {
        text.push_str(&format!("Could not read {} ({error}), so the numbers may be short.\n", file.display()));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::super::env::test_support::scratch;
    use super::*;

    #[test]
    fn a_span_never_writes_a_secret_and_cuts_a_long_value() {
        let root = scratch("trace-secret");
        let tracer = Tracer::new(&root);
        tracer.set_exporting(true);
        {
            let mut span = tracer.span("otlp.export");
            span.attr("command", "curl -H 'Authorization: Bearer fake-bearer-value-0123456789' https://example.invalid");
            span.attr("token", "ghp_FAKEfakeFAKEfakeFAKE0123456789abcd");
            span.attr("long", "x".repeat(600));
            span.fail("refused: API_KEY=fake-value-2 was rejected");
        }
        let written = std::fs::read_to_string(trace_path(&root)).unwrap();
        let exported = serde_json::to_string(&tracer.drain(10)).unwrap();
        for text in [&written, &exported] {
            for secret in ["fake-bearer-value-0123456789", "ghp_FAKE", "fake-value-2"] {
                assert!(!text.contains(secret), "{secret} leaked: {text}");
            }
            assert!(text.contains(ade_core::event::SECRET));
        }
        let record = &scan(&trace_path(&root)).records[0];
        assert_eq!(record.attributes["long"].chars().count(), MAX_VALUE + TRUNCATED.chars().count());
        assert!(record.attributes["long"].ends_with(TRUNCATED));
        // A cut through a multi-byte character would panic: the cut counts characters.
        assert_eq!(clean(&"ż".repeat(MAX_VALUE + 1), MAX_VALUE), format!("{}{TRUNCATED}", "ż".repeat(MAX_VALUE)));
        assert_eq!(clean("short", MAX_VALUE), "short");
        let _ = std::fs::remove_dir_all(&root);
    }
}
