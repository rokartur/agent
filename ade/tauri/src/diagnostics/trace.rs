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

    /// A span line as the file holds it, ended at `ended_ms`.
    fn line(name: &str, duration_ms: f64, ended_ms: u64, status: StatusCode, message: Option<&str>) -> String {
        let record = SpanRecord {
            kind: RECORD.into(),
            name: name.into(),
            trace_id: format!("{ended_ms:032x}"),
            span_id: format!("{ended_ms:016x}"),
            parent_span_id: None,
            start_time_unix_nano: "0".into(),
            end_time_unix_nano: (u128::from(ended_ms) * 1_000_000).to_string(),
            duration_ms,
            attributes: BTreeMap::new(),
            events: Vec::new(),
            status: SpanStatus { code: status, message: message.map(str::to_string) },
        };
        format!("{}\n", serde_json::to_string(&record).unwrap())
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_span_is_written_when_it_ends_with_its_status_events_and_parent() {
        let root = scratch("trace-write");
        let tracer = Tracer::new(&root);
        {
            let mut parent = tracer.span("thread.send");
            parent.attr("agent", "codex").attr("attempt", 2);
            {
                let mut child = parent.child("agent.connect");
                child.warn("slow handshake");
                child.fail("the agent closed the connection");
            }
            let mut stopped = parent.child("agent.wait");
            stopped.interrupt();
        }
        let scan = scan(&trace_path(&root));
        assert_eq!(scan.parse_errors, 0);
        let names: Vec<&str> = scan.records.iter().map(|record| record.name.as_str()).collect();
        assert_eq!(names, ["agent.connect", "agent.wait", "thread.send"], "a span is written when it ends");
        let (child, stopped, parent) = (&scan.records[0], &scan.records[1], &scan.records[2]);
        assert_eq!(parent.attributes, BTreeMap::from([("agent".to_string(), "codex".to_string()), ("attempt".to_string(), "2".to_string())]));
        assert_eq!((parent.trace_id.len(), parent.span_id.len(), parent.parent_span_id.as_deref()), (32, 16, None));
        assert_eq!((child.trace_id.as_str(), child.parent_span_id.as_deref()), (parent.trace_id.as_str(), Some(parent.span_id.as_str())));
        assert_eq!(child.status, SpanStatus { code: StatusCode::Error, message: Some("the agent closed the connection".into()) });
        assert_eq!(child.events.iter().map(|event| (event.level.as_str(), event.message.as_str())).collect::<Vec<_>>(), [("warning", "slow handshake"), ("error", "the agent closed the connection")]);
        assert_eq!(stopped.status.code, StatusCode::Interrupted);
        assert_eq!(parent.status.code, StatusCode::Ok);
        // One clock a trace: a span lies within the one it is under, to the nanosecond.
        let nanos = |text: &str| text.parse::<u128>().unwrap();
        for under in [child, stopped] {
            assert!(nanos(&parent.start_time_unix_nano) <= nanos(&under.start_time_unix_nano), "{} starts within its parent", under.name);
            assert!(nanos(&under.start_time_unix_nano) <= nanos(&under.end_time_unix_nano), "{} ends after it starts", under.name);
            assert!(nanos(&under.end_time_unix_nano) <= nanos(&parent.end_time_unix_nano), "{} ends within its parent", under.name);
            assert!((0.0..=parent.duration_ms).contains(&under.duration_ms), "{} takes no longer than its parent", under.name);
        }
        let noted: Vec<u128> = child.events.iter().map(|event| nanos(&event.time_unix_nano)).collect();
        assert!(nanos(&child.start_time_unix_nano) <= noted[0] && noted[0] <= noted[1] && noted[1] <= nanos(&child.end_time_unix_nano));
        assert!(nanos(&child.end_time_unix_nano) <= nanos(&stopped.start_time_unix_nano) && parent.ended_at() >= stopped.ended_at());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(trace_path(&root)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_trace_keeps_its_clock_until_the_wall_clock_has_moved_away_from_it() {
        let anchor = Anchor::now();
        assert_eq!(anchor.kept().wall_nanos, anchor.wall_nanos, "the spans of a trace share one clock");
        // As after a sleep: the steady clock stood still for a minute while the wall clock went on.
        let asleep = Anchor { wall_nanos: anchor.wall_nanos - 60_000_000_000, at: anchor.at };
        assert!(asleep.kept().wall_nanos >= anchor.wall_nanos, "a span that starts after a sleep is dated by the wall clock");
        // And as after the wall clock was set back by a minute.
        let ahead = Anchor { wall_nanos: anchor.wall_nanos + 60_000_000_000, at: anchor.at };
        assert!(ahead.kept().wall_nanos < ahead.wall_nanos);
    }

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

    #[test]
    fn a_span_keeps_a_bounded_number_of_attributes_and_events() {
        let root = scratch("trace-bounds");
        let tracer = Tracer::new(&root);
        {
            let mut span = tracer.span("busy");
            for count in 0..100 {
                span.attr(&format!("key{count:03}"), count);
                span.warn(&format!("warning {count}"));
            }
            span.attr("key000", "set again");
        }
        let record = &scan(&trace_path(&root)).records[0];
        assert_eq!((record.attributes.len(), record.events.len()), (MAX_ATTRIBUTES, MAX_EVENTS));
        assert_eq!(record.attributes["key000"], "set again", "a key already set can still change");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_file_rotates_and_keeps_three_older_ones() {
        let root = scratch("trace-rotate");
        let path = trace_path(&root);
        let tracer = Tracer::new(&root);
        drop(tracer.span("first"));
        // Grow the file past the limit behind the tracer's back, as a long run would; a new tracer sees the size.
        for round in 0..5 {
            let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(&vec![b' '; ROTATE_AT as usize]).unwrap();
            file.write_all(b"\n").unwrap();
            let tracer = Tracer::new(&root);
            // The span that finds the file full starts a new one, and the next span follows it there.
            drop(tracer.span(&format!("round{round}")));
            drop(tracer.span(&format!("after{round}")));
        }
        for count in 1..=KEPT {
            assert!(rotated(&path, count).is_file(), "file {count} is kept");
        }
        assert!(!rotated(&path, KEPT + 1).exists(), "the fourth older file is gone");
        assert!(std::fs::metadata(&path).unwrap().len() < ROTATE_AT);
        let names: Vec<String> = scan(&path).records.into_iter().map(|record| record.name).collect();
        assert_eq!(names.last().map(String::as_str), Some("after4"), "the newest span is read last");
        assert!(!names.contains(&"first".to_string()), "the oldest file was dropped");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_disabled_tracer_writes_nothing_and_the_queue_is_bounded() {
        let root = scratch("trace-off");
        let off = Tracer::disabled();
        off.set_exporting(true);
        drop(off.span("nothing"));
        assert!(off.drain(10).is_empty() && !trace_path(&root).exists());
        let tracer = Tracer::new(&root);
        drop(tracer.span("not exporting"));
        assert!(tracer.drain(10).is_empty(), "without an endpoint no span waits in memory");
        tracer.set_exporting(true);
        for count in 0..QUEUE + 5 {
            drop(tracer.span(&format!("span{count}")));
        }
        let first = tracer.drain(2);
        assert_eq!(first.iter().map(|record| record.name.as_str()).collect::<Vec<_>>(), ["span5", "span6"], "the oldest spans gave way");
        assert_eq!(tracer.drain(usize::MAX).len(), QUEUE - 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_page_counts_failures_slow_spans_names_and_logs() {
        let root = scratch("trace-read");
        let path = trace_path(&root);
        let mut text = String::new();
        text.push_str(&line("thread.send", 1500.0, 1_000, StatusCode::Ok, None));
        text.push_str(&line("thread.send", 20.0, 2_000, StatusCode::Error, Some("the agent closed the connection")));
        text.push_str(&line("thread.send", 30.0, 3_000, StatusCode::Error, Some("the agent closed the connection")));
        text.push_str(&line("otlp.check", 999.9, 4_000, StatusCode::Error, None));
        text.push_str(&line("agent.wait", 1000.0, 5_000, StatusCode::Interrupted, None));
        write(&path, &text);
        let read = read(&path, 9_000);
        assert_eq!((read.record_count, read.parse_error_count, read.failure_count, read.interruption_count, read.slow_span_count), (5, 0, 3, 1, 2));
        assert_eq!((read.first_span_at, read.last_span_at, read.read_at, read.slow_span_threshold_ms), (Some(1_000), Some(5_000), 9_000, 1000));
        assert_eq!((read.partial_failure, &read.error), (false, &None));
        let top: Vec<(&str, u32, u32, f64)> = read.top_spans.iter().map(|stat| (stat.name.as_str(), stat.count, stat.failure_count, stat.max_ms)).collect();
        assert_eq!(top, [("thread.send", 3, 2, 1500.0), ("agent.wait", 1, 0, 1000.0), ("otlp.check", 1, 1, 999.9)], "by count, then by the longest");
        assert!((read.top_spans[0].average_ms - 1550.0 / 3.0).abs() < 1e-9);
        assert_eq!(read.slowest_spans.iter().map(|span| span.duration_ms).collect::<Vec<_>>(), [1500.0, 1000.0, 999.9, 30.0, 20.0]);
        assert_eq!(read.latest_failures.iter().map(|failure| (failure.name.as_str(), failure.ended_at)).collect::<Vec<_>>(), [("otlp.check", 4_000), ("thread.send", 3_000), ("thread.send", 2_000)]);
        assert_eq!(read.latest_failures[0].cause, "No cause recorded");
        let groups: Vec<(&str, &str, u32, u64)> = read.common_failures.iter().map(|group| (group.name.as_str(), group.cause.as_str(), group.count, group.last_seen_at)).collect();
        assert_eq!(groups, [("thread.send", "the agent closed the connection", 2, 3_000), ("otlp.check", "No cause recorded", 1, 4_000)]);
        assert_eq!(read.common_failures[0].trace_id, format!("{:032x}", 3_000), "the trace of the last time it happened");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_broken_line_is_counted_and_rotated_files_are_read_oldest_first() {
        let root = scratch("trace-broken");
        let path = trace_path(&root);
        write(&rotated(&path, 2), &line("oldest", 1.0, 1_000, StatusCode::Ok, None));
        write(&rotated(&path, 1), &format!("{}not json\n{{\"type\":\"ade-span\",\"name\":\"no ids\"}}\n\n", line("older", 1.0, 2_000, StatusCode::Ok, None)));
        // A write in progress: the last line has no end yet.
        write(&path, &format!("{}{}", line("newest", 1.0, 3_000, StatusCode::Ok, None), &line("torn", 1.0, 4_000, StatusCode::Ok, None)[..40]));
        let scanned = scan(&path);
        assert_eq!(scanned.records.iter().map(|record| record.name.as_str()).collect::<Vec<_>>(), ["oldest", "older", "newest"]);
        assert_eq!(scanned.parse_errors, 3, "the bad line, the one without ids and the torn one; the empty line is not a line");
        let read = read(&path, 9_000);
        assert_eq!((read.record_count, read.parse_error_count, read.scanned_files.len()), (3, 3, 3));
        assert!(read.scanned_files[0].ends_with("ade.trace.ndjson.2") && read.scanned_files[2].ends_with("ade.trace.ndjson"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_trace_file_and_an_unreadable_one_are_told_apart() {
        let root = scratch("trace-missing");
        let path = trace_path(&root);
        let missing = read(&path, 1);
        assert_eq!(missing.error, Some(TraceError { kind: TraceErrorKind::TraceFileNotFound, message: "No local trace files were found.".into() }));
        assert_eq!((missing.record_count, missing.partial_failure), (0, false));
        // A folder where a rotated file should be cannot be read as a file; the current file still counts.
        std::fs::create_dir_all(rotated(&path, 1)).unwrap();
        write(&path, &line("kept", 1.0, 1_000, StatusCode::Ok, None));
        let partial = read(&path, 1);
        assert_eq!((partial.record_count, partial.partial_failure), (1, true));
        let error = partial.error.unwrap();
        assert_eq!(error.kind, TraceErrorKind::TraceFileReadFailed);
        assert!(error.message.starts_with("Failed to read local trace file '") && error.message.contains("ade.trace.ndjson.1"), "{}", error.message);
        std::fs::remove_file(&path).unwrap();
        let none = read(&path, 1);
        assert_eq!((none.record_count, none.partial_failure, none.error.map(|error| error.kind)), (0, false, Some(TraceErrorKind::TraceFileReadFailed)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_summary_lists_names_by_count_with_rates_and_percentiles() {
        let root = scratch("trace-summary");
        let path = trace_path(&root);
        let now = time::epoch_ms(2026, 12, 20, 17, 0, 0);
        let mut text = String::new();
        for (count, duration) in [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 1200.0].into_iter().enumerate() {
            text.push_str(&line("thread.send", duration, now - 600_000 + count as u64 * 1000, if count == 9 { StatusCode::Error } else { StatusCode::Ok }, None));
        }
        text.push_str(&line("agent.wait", 12_500.0, now - 300_000, StatusCode::Interrupted, None));
        text.push_str(&line("old", 5.0, now - 7_200_000, StatusCode::Ok, None));
        text.push_str("not a span\n");
        write(&path, &text);

        let all = summary(&path, None, 25, now).unwrap();
        assert!(all.starts_with("12 spans ended from 2026-12-20T15:00:00Z to 2026-12-20T16:55:00Z (115 min).\n\n"), "{all}");
        assert!(all.contains("Skipped 1 line that is not a span.\n"), "{all}");
        let rows: Vec<Vec<&str>> = all.lines().skip(2).take(4).map(|row| row.split_whitespace().collect()).collect();
        assert_eq!(rows[0], ["NAME", "COUNT", "/MIN", "P50", "P90", "MAX", "INTERRUPTED", "FAILED"]);
        assert_eq!(rows[1], ["thread.send", "10", "0.09", "50", "ms", "90", "ms", "1.20", "s", "0", "1"]);
        assert_eq!(rows[2], ["agent.wait", "1", "0.01", "12.5", "s", "12.5", "s", "12.5", "s", "1", "0"]);
        assert_eq!(rows[3][0], "old");

        let window = summary(&path, Some(Duration::from_secs(1800)), 1, now).unwrap();
        assert!(window.starts_with("11 spans ended from 2026-12-20T16:50:00Z to 2026-12-20T16:55:00Z (30 min).\n\n"), "{window}");
        assert!(window.contains("thread.send") && !window.contains("agent.wait  "), "{window}");
        assert!(window.contains("\n1 more span name. Use --limit to show more.\n"), "{window}");
        // Ten spans in thirty minutes.
        assert!(window.lines().nth(3).unwrap().split_whitespace().nth(2) == Some("0.33"), "{window}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_summary_says_when_there_is_nothing_in_the_window() {
        let root = scratch("trace-summary-empty");
        let path = trace_path(&root);
        let none = summary(&path, None, 25, 1).unwrap();
        assert_eq!(none, format!("No spans found in {} or its rotated files.\n", path.display()));
        write(&path, &format!("{}oops\nagain\n", line("old", 5.0, 1_000, StatusCode::Ok, None)));
        let window = summary(&path, Some(Duration::from_secs(60)), 25, 10_000_000).unwrap();
        assert_eq!(window, format!("No spans found in {} or its rotated files in that window.\nSkipped 2 lines that are not spans.\n", path.display()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn durations_and_percentiles_read_as_a_person_expects() {
        assert_eq!((format_ms(0.4), format_ms(340.0), format_ms(999.4)), ("0 ms".to_string(), "340 ms".to_string(), "999 ms".to_string()));
        assert_eq!((format_ms(1000.0), format_ms(1204.0), format_ms(12_540.0)), ("1.00 s".to_string(), "1.20 s".to_string(), "12.5 s".to_string()));
        assert_eq!((percentile(&[7.0], 50), percentile(&[7.0], 90)), (7.0, 7.0));
        assert_eq!((percentile(&[1.0, 2.0, 3.0, 4.0], 50), percentile(&[1.0, 2.0, 3.0, 4.0], 90)), (2.0, 4.0));
        assert_eq!(random_hex(16).len(), 32);
        assert_ne!(random_hex(8), random_hex(8));
    }
}
