//! What the diagnostics pages work out from what the app reports: numbers as text, which rows of a process tree are
//! open, what an endpoint check says, and what a feedback card shows.
//! The formats and the wording are adapted from T3 Code, apps/web/src/components/settings/DiagnosticsSettings.logic.ts,
//! ResourceTelemetryDiagnostics.logic.ts, TelemetryExportSettings.tsx, apps/web/src/lib/formatBytes.ts,
//! apps/web/src/timestampFormat.ts and packages/client-runtime/src/feedbackRequest.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{HashMap, HashSet};

use ade_host::diagnostics::feedback::{FeedbackKind, FeedbackMode, FeedbackPreview, FeedbackRequest, FeedbackStatus, FeedbackTrace, TraceEntry, TraceEntryKind, TraceOutcome};
use ade_host::diagnostics::{HistoryBucket, HostState, MonitorStatus, OtlpCheck, OtlpSignal, OtlpSignalState, OtlpSource, ProcessCategory, ProcessInfo};
use gpui_kit::{App, SharedString};

use crate::i18n::{tr, tr_with};
use crate::ui::usage::format;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Default,
    Warning,
    Danger,
}

/// What stands for a number the app has not measured yet.
pub const PENDING: &str = "...";
/// What stands for a number this system does not report.
pub const ABSENT: &str = "-";

/// `value` rounded as `Number.toFixed` rounds it: a tie goes up.
pub fn to_fixed(value: f64, places: usize) -> f64 {
    let scaled = value * 10f64.powi(places as i32);
    // Only an eighth is a tie the binary number holds exactly, at two places or less.
    if (value * 8.).fract() == 0. && scaled.fract() == 0.5 {
        return scaled.ceil() / 10f64.powi(places as i32);
    }
    format!("{value:.places$}").parse().unwrap_or(value)
}

fn scaled(value: f64) -> (f64, usize) {
    let two = to_fixed(value, 2);
    if two < 10. {
        return (two, 2);
    }
    let one = to_fixed(value, 1);
    if one < 100. { (one, 1) } else { (to_fixed(value, 0), 0) }
}

/// The page's numbers as text, in the language's digits and separators.
#[derive(Clone)]
pub struct Format {
    tag: String,
}

impl Format {
    pub fn of(cx: &App) -> Format {
        Format { tag: format::tag(cx) }
    }

    pub fn fixed(&self, value: f64, places: usize) -> String {
        format::fixed(value, places, &self.tag)
    }

    /// `value` with `places` decimals, or with none when it is whole.
    fn short(&self, value: f64, places: usize) -> String {
        let value = to_fixed(value, places);
        self.fixed(value, if value.fract() == 0. { 0 } else { places })
    }

    pub fn count(&self, value: impl Into<f64>) -> String {
        format::count(value.into(), &self.tag)
    }

    pub fn bytes(&self, value: f64) -> String {
        if value.round() < 1024. {
            return format!("{} B", self.fixed(value.round(), 0));
        }
        let units = ["KB", "MB", "GB", "TB"];
        let (mut next, mut unit) = (value / 1024., 0);
        let mut shown = scaled(next);
        // The unit is picked after rounding, so 1023.6 KB reads "1.00 MB", not "1024 KB".
        while shown.0 >= 1024. && unit < units.len() - 1 {
            next /= 1024.;
            unit += 1;
            shown = scaled(next);
        }
        format!("{} {}", self.fixed(shown.0, shown.1), units[unit])
    }

    /// Bytes this system may not count for a process.
    pub fn bytes_or_absent(&self, value: Option<u64>) -> String {
        value.map_or(ABSENT.into(), |value| self.bytes(value as f64))
    }

    pub fn rate(&self, value: Option<f64>) -> String {
        value.map_or(ABSENT.into(), |value| format!("{}/s", self.bytes(value)))
    }

    pub fn cpu(&self, value: f64) -> String {
        format!("{}%", self.fixed(to_fixed(value, 1), 1))
    }

    pub fn duration_seconds(&self, value: f64) -> String {
        self.short(value, 2)
    }

    pub fn duration_micros(&self, value: f64) -> String {
        // The unit is picked after rounding, so 999,995 µs never reads "1000 ms".
        if value.round() < 1000. {
            return format!("{} µs", self.fixed(value.round(), 0));
        }
        if to_fixed(value / 1000., 2) < 1000. {
            return format!("{} ms", self.duration_seconds(value / 1000.));
        }
        format!("{} s", self.duration_seconds(value / 1_000_000.))
    }

    /// A span's or an interval's length.
    pub fn duration(&self, value: f64) -> String {
        if value.round() < 1000. {
            return format!("{} ms", self.fixed(value.round(), 0));
        }
        format!("{} s", self.short(value / 1000., if value >= 10_000. { 1 } else { 2 }))
    }

    pub fn cpu_time(&self, seconds: f64, cx: &App) -> SharedString {
        // The unit is picked after rounding, so 59.97 seconds never reads "60s".
        let places = |value: f64| if value >= 10. { 1 } else { 2 };
        if to_fixed(seconds, places(seconds)) < 60. {
            return tr_with("{value}s", &[("value", &self.short(seconds, places(seconds)))], cx);
        }
        let minutes = seconds / 60.;
        if to_fixed(minutes, places(minutes)) < 60. {
            return tr_with("{value}m", &[("value", &self.short(minutes, places(minutes)))], cx);
        }
        tr_with("{value}h", &[("value", &self.short(seconds / 3600., 2))], cx)
    }

    pub fn sampling_status(&self, interval: u32, cx: &App) -> SharedString {
        // The app reports 0 while it samples only when a page asks.
        if interval == 0 {
            return tr("Sampling on demand", cx);
        }
        if interval < 1000 {
            return tr_with("Sampling every {ms} ms", &[("ms", &interval)], cx);
        }
        let shown = format::number(f64::from(interval) / 1000., 0, 1, &self.tag);
        tr_with(if interval == 1000 { "Sampling every {seconds} second" } else { "Sampling every {seconds} seconds" }, &[("seconds", &shown)], cx)
    }
}

pub fn history_window(window: u32, cx: &App) -> SharedString {
    let minutes = (f64::from(window) / 60_000.).round() as u32;
    if minutes < 60 { tr_with("{value}m", &[("value", &minutes)], cx) } else { tr_with("{value}h", &[("value", &(f64::from(minutes) / 60.).round())], cx) }
}

pub fn processes(count: u32, cx: &App) -> SharedString {
    tr_with(if count == 1 { "{count} process" } else { "{count} processes" }, &[("count", &count)], cx)
}

/// A process's name, or the program its command starts with.
pub fn process_name<'a>(name: &'a str, command: &'a str) -> &'a str {
    if !name.trim().is_empty() {
        return name;
    }
    let Some(first) = command.split_whitespace().next() else { return command };
    let first = first.strip_prefix(['\'', '"']).unwrap_or(first);
    let first = first.strip_suffix(['\'', '"']).unwrap_or(first);
    first.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or(first)
}

/// The name cut to fit a narrow column, never inside a character.
pub fn short_process_name(name: &str, command: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation as _;
    let name = process_name(name, command);
    if name.encode_utf16().count() <= 42 {
        return name.into();
    }
    let mut length = 0;
    let kept = name.graphemes(true).take_while(|part| {
        length += part.encode_utf16().count();
        length <= 39
    });
    format!("{}...", kept.collect::<String>())
}

pub fn shorten_trace_id(id: &str) -> String {
    if id.len() <= 32 || !id.is_ascii() { id.into() } else { format!("{}...{}", &id[..18], &id[id.len() - 10..]) }
}

/// A process's identity. A PID alone is reused, so its start time goes with it.
pub type Key = (u32, u64);

pub fn key(process: &ProcessInfo) -> Key {
    (process.pid, process.start_time_ms)
}

/// The rows of the tree to draw: everything but what a collapsed row started.
pub fn visible_processes(processes: Vec<ProcessInfo>, collapsed: &HashSet<Key>) -> Vec<ProcessInfo> {
    let mut children: HashMap<u32, Vec<&ProcessInfo>> = HashMap::new();
    for process in &processes {
        children.entry(process.ppid).or_default().push(process);
    }
    let mut hidden = HashSet::new();
    let mut next: Vec<u32> = processes.iter().filter(|process| collapsed.contains(&key(process))).map(|process| process.pid).collect();
    while let Some(pid) = next.pop() {
        // The app is the root: nothing above it in this list can hide it.
        for child in children.get(&pid).into_iter().flatten().filter(|child| child.depth > 0) {
            if hidden.insert(key(child)) {
                next.push(child.pid);
            }
        }
    }
    drop(children);
    processes.into_iter().filter(|process| !hidden.contains(&key(process))).collect()
}

/// The PIDs that started another process of the list: the rows that fold.
pub fn parent_pids(processes: &[ProcessInfo]) -> HashSet<u32> {
    let listed: HashSet<u32> = processes.iter().map(|process| process.pid).collect();
    processes.iter().filter(|process| process.depth > 0 && listed.contains(&process.ppid)).map(|process| process.ppid).collect()
}

/// What the app started to do its work: agents, terminals and what they run. Its own window helpers are left out.
pub fn backend_processes(processes: &[ProcessInfo]) -> Vec<ProcessInfo> {
    processes.iter().filter(|process| !matches!(process.category, ProcessCategory::App | ProcessCategory::Window)).cloned().collect()
}

pub fn category_label(category: ProcessCategory, cx: &App) -> SharedString {
    let label = match category {
        ProcessCategory::App => "App",
        ProcessCategory::Window => "Webview",
        ProcessCategory::Agent => "Agent",
        ProcessCategory::Terminal => "Terminal",
        ProcessCategory::Child => "Child process",
    };
    tr(label, cx)
}

/// What a row of the live processes is: an agent the app started, another process it started, or one of theirs.
pub fn process_type(process: &ProcessInfo, cx: &App) -> SharedString {
    let label = if process.depth > 1 {
        "Subprocess"
    } else if process.category == ProcessCategory::Agent {
        "Agent"
    } else {
        "Process"
    };
    tr(label, cx)
}

pub fn monitor_tone(status: MonitorStatus) -> Tone {
    match status {
        MonitorStatus::Ok => Tone::Default,
        MonitorStatus::Degraded => Tone::Warning,
        MonitorStatus::Unavailable => Tone::Danger,
    }
}

pub fn monitor_status_label(status: MonitorStatus, cx: &App) -> SharedString {
    let label = match status {
        MonitorStatus::Ok => "healthy",
        MonitorStatus::Degraded => "degraded",
        MonitorStatus::Unavailable => "unavailable",
    };
    tr(label, cx)
}

/// "Retry monitor" is offered when the monitor reads nothing or reads only part.
pub fn shows_monitor_retry(status: Option<MonitorStatus>, failed: bool) -> bool {
    status.map_or(failed, |status| status != MonitorStatus::Ok)
}

pub fn power_source_label(source: Option<&str>, cx: &App) -> SharedString {
    let label = match source {
        Some("battery") => "Battery",
        Some("ac") => "External power",
        Some("ups") => "UPS",
        _ => "Unknown",
    };
    tr(label, cx)
}

/// Whether the system says anything about its power. Without it the host panel says so in one place.
pub fn has_host_signal(host: &HostState) -> bool {
    host.power_source.is_some() || host.low_power_mode.is_some() || host.cpu_speed_limit_percent.is_some()
}

/// Whether a refused signal says the process is gone, which is news and not a failure.
pub fn is_stale_signal(message: &str) -> bool {
    message.contains("not a live descendant")
}

/// A megabyte a second written is worth a look, ten is worth a warning.
pub fn write_tone(bytes_per_second: Option<f64>) -> Tone {
    const MEGABYTE: f64 = 1024. * 1024.;
    match bytes_per_second {
        Some(bytes) if bytes >= 10. * MEGABYTE => Tone::Danger,
        Some(bytes) if bytes >= MEGABYTE => Tone::Warning,
        _ => Tone::Default,
    }
}

/// What the live processes add up to, for the lines under the monitor's numbers.
#[derive(Debug, PartialEq)]
pub struct Totals {
    pub cpu_time_ms: u64,
    pub peak_resident_bytes: u64,
    pub io_read_bytes: Option<u64>,
    pub io_write_bytes: Option<u64>,
}

pub fn process_totals(processes: &[ProcessInfo]) -> Totals {
    let sum = |of: fn(&ProcessInfo) -> Option<u64>| processes.iter().filter_map(of).reduce(|total, value| total + value);
    Totals {
        cpu_time_ms: processes.iter().map(|process| process.cpu_time_ms).sum(),
        peak_resident_bytes: processes.iter().map(|process| process.peak_resident_bytes).sum(),
        io_read_bytes: sum(|process| process.io_read_bytes),
        io_write_bytes: sum(|process| process.io_write_bytes),
    }
}

/// The height of a bar in percent of the chart, at least `least` for anything over zero.
pub fn bar_height(value: f64, max: f64, least: f64) -> f64 {
    if value <= 0. { 0. } else { (value / max.max(1.) * 100.).max(least) }
}

pub fn cpu_scale(buckets: &[HistoryBucket], of: fn(&HistoryBucket) -> f64) -> f64 {
    buckets.iter().map(of).fold(1., f64::max)
}

const MINUTE: u32 = 60_000;

/// The periods of the resource timeline, each with the bucket its bars stand for.
pub const TIMELINE_WINDOWS: [(u32, u32); 4] = [(5 * MINUTE, 15_000), (15 * MINUTE, 30_000), (30 * MINUTE, MINUTE), (60 * MINUTE, 2 * MINUTE)];
/// The periods of the process history.
pub const HISTORY_WINDOWS: [(u32, u32); 4] = [(5 * MINUTE, 30_000), (15 * MINUTE, MINUTE), (30 * MINUTE, 2 * MINUTE), (60 * MINUTE, 5 * MINUTE)];
/// Fifteen minutes, in both.
pub const DEFAULT_WINDOW: usize = 1;

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;

/// When the label of the time since `at` changes next.
pub fn next_relative_change(at: u64, now: u64) -> u64 {
    let elapsed = now.saturating_sub(at);
    let unit = if elapsed < HOUR_MS {
        MINUTE_MS
    } else if elapsed < DAY_MS {
        HOUR_MS
    } else {
        DAY_MS
    };
    at + (elapsed / unit + 1) * unit
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelativeTime {
    /// `5m`, or `just now`.
    pub value: SharedString,
    /// The value is an elapsed time, `5m` ago.
    pub ago: bool,
    pub label: SharedString,
}

pub fn relative_time(elapsed: u64, cx: &App) -> RelativeTime {
    let of = |count: u64, value: &str, label: &str| RelativeTime { value: tr_with(value, &[("count", &count)], cx), ago: true, label: tr_with(label, &[("count", &count)], cx) };
    if elapsed < MINUTE_MS {
        let now = tr("just now", cx);
        RelativeTime { value: now.clone(), ago: false, label: now }
    } else if elapsed < HOUR_MS {
        of(elapsed / MINUTE_MS, "{count}m", "{count}m ago")
    } else if elapsed < DAY_MS {
        of(elapsed / HOUR_MS, "{count}h", "{count}h ago")
    } else {
        of(elapsed / DAY_MS, "{count}d", "{count}d ago")
    }
}

/// A message's text before and after one of its values, for a value drawn in its own type.
pub fn around_value(source: &str, name: &str, cx: &App) -> (String, String) {
    const PLACE: &str = "\u{E000}";
    let text = tr_with(source, &[(name, &PLACE)], cx);
    let (before, after) = text.split_once(PLACE).unwrap_or((&text, ""));
    (before.into(), after.into())
}

/// One test of an address. `result` is None while the answer is on its way.
#[derive(Clone, Debug, PartialEq)]
pub struct EndpointCheck {
    pub url: String,
    pub result: Option<OtlpCheck>,
}

pub fn is_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://"));
    rest.is_some_and(|rest| !rest.is_empty())
}

pub const OTLP_SIGNALS: [(OtlpSignal, &str); 3] = [(OtlpSignal::Traces, "Traces endpoint"), (OtlpSignal::Metrics, "Metrics endpoint"), (OtlpSignal::Logs, "Logs endpoint")];

/// The dot beside a signal's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Quiet,
    Waiting,
    Good,
    Bad,
}

/// What a signal's row says about its address, and the dot beside it.
pub fn endpoint_status(url: &str, check: Option<&EndpointCheck>, cx: &App) -> (SharedString, Dot) {
    if url.is_empty() {
        return (tr("Off", cx), Dot::Quiet);
    }
    let Some(check) = check.filter(|check| check.url == url) else { return (tr("Not checked", cx), Dot::Quiet) };
    match &check.result {
        None => (tr("Checking…", cx), Dot::Waiting),
        Some(OtlpCheck::Accepted { latency_ms }) => (tr_with("Connected · {ms} ms", &[("ms", latency_ms)], cx), Dot::Good),
        Some(OtlpCheck::Rejected { status, .. }) => (tr_with("Rejected · HTTP {status}", &[("status", status)], cx), Dot::Bad),
        Some(OtlpCheck::Unreachable { timed_out, .. }) => (tr(if *timed_out { "Timed out" } else { "Unreachable" }, cx), Dot::Bad),
    }
}

/// The address a variable or the policy decides, which the page cannot change: what runs is what counts.
#[derive(Debug, PartialEq)]
pub struct Override {
    pub url: String,
    pub label: SharedString,
    pub variable: Option<String>,
}

pub fn running_override(state: &OtlpSignalState, cx: &App) -> Option<Override> {
    match state.source {
        OtlpSource::Environment => Some(Override { url: state.running.clone().unwrap_or_default(), label: tr("Set by environment", cx), variable: state.variable.clone() }),
        OtlpSource::Policy => Some(Override { url: String::new(), label: tr("Set by policy", cx), variable: None }),
        _ => None,
    }
}

pub const FEEDBACK_MODES: [(FeedbackMode, &str); 3] = [(FeedbackMode::Off, "Off"), (FeedbackMode::OnRequest, "When I ask"), (FeedbackMode::Auto, "Automatic")];

pub fn feedback_mode_description(mode: FeedbackMode) -> &'static str {
    match mode {
        FeedbackMode::Off => "Agents file no reports about Agent.",
        FeedbackMode::OnRequest => "When you ask, agents show you a short report about Agent and save it on this machine if you approve.",
        FeedbackMode::Auto => "Agents also report Agent problems they hit on their own, such as an Agent tool that failed. Reports stay on this machine.",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedbackDisplay {
    Pending,
    /// Shown in a thread that did not ask: only the thread that asked can answer it.
    PendingElsewhere,
    Saved,
    NotSaved(&'static str),
}

impl FeedbackDisplay {
    pub fn of(status: FeedbackStatus, local: bool) -> FeedbackDisplay {
        match status {
            FeedbackStatus::Pending if local => FeedbackDisplay::Pending,
            FeedbackStatus::Pending => FeedbackDisplay::PendingElsewhere,
            FeedbackStatus::Saved => FeedbackDisplay::Saved,
            FeedbackStatus::Declined => FeedbackDisplay::NotSaved("Not saved"),
            FeedbackStatus::Cancelled => FeedbackDisplay::NotSaved("Closed without saving"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FeedbackDisplay::Pending => "",
            FeedbackDisplay::PendingElsewhere => "Waiting in the original thread",
            FeedbackDisplay::Saved => "Saved",
            FeedbackDisplay::NotSaved(label) => label,
        }
    }
}

/// Exactly what Save keeps: the outline, or with the conversation included, its text too.
pub fn feedback_card_preview(request: &FeedbackRequest, include_conversation: bool) -> FeedbackPreview {
    let trace = request.conversation_trace.clone().filter(|_| include_conversation);
    FeedbackPreview { trace: trace.or_else(|| request.preview.trace.clone()), ..request.preview.clone() }
}

fn feedback_kind_label(kind: FeedbackKind) -> &'static str {
    match kind {
        FeedbackKind::Bug => "Bug",
        FeedbackKind::Confusing => "Confusing",
        FeedbackKind::MissingCapability => "Missing capability",
        FeedbackKind::WrongDocs => "Wrong docs",
        FeedbackKind::Other => "Other",
    }
}

/// The label of the field that says what a report is about. A message is its English text, and the settings already
/// translate "About" as the page about the app, so this one carries a note that English never shows.
fn about_label(cx: &App) -> SharedString {
    const NOTED: &str = "About (what a report is about)";
    let translated = tr(NOTED, cx);
    if translated == NOTED { "About".into() } else { translated }
}

/// The report's fields in reading order, the empty workaround left out.
pub fn feedback_fields(preview: &FeedbackPreview, cx: &App) -> Vec<(SharedString, SharedString)> {
    let fields = [
        (tr("Kind", cx), tr(feedback_kind_label(preview.kind), cx)),
        (about_label(cx), preview.subject.clone().into()),
        (tr("Expected", cx), preview.expected.clone().into()),
        (tr("Happened", cx), preview.actual.clone().into()),
        (tr("Did instead", cx), preview.workaround.clone().into()),
    ];
    fields.into_iter().filter(|(_, value)| !value.is_empty()).collect()
}

fn trace_line(entry: &TraceEntry, cx: &App) -> SharedString {
    let what = if entry.kind == TraceEntryKind::Tool {
        let outcome = entry.outcome.map(|outcome| match outcome {
            TraceOutcome::Ok => "ok",
            TraceOutcome::Error => "error",
            TraceOutcome::Unfinished => "unfinished",
        });
        let took = entry.duration_ms.map(|ms| format!("{:.*} s", usize::from(ms < 10_000), to_fixed(f64::from(ms) / 1000., usize::from(ms < 10_000))));
        let parts = [Some(entry.tool.clone().unwrap_or_else(|| "tool".into())), outcome.map(Into::into), took];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    } else {
        let speaker = tr(if entry.kind == TraceEntryKind::User { "You" } else { "Agent" }, cx);
        let count = entry.length.unwrap_or(0);
        tr_with(if count == 1 { "{speaker} · {count} character" } else { "{speaker} · {count} characters" }, &[("speaker", &speaker), ("count", &count)], cx).into()
    };
    tr_with("Turn {turn} · {what}", &[("turn", &entry.turn), ("what", &what)], cx)
}

/// One line per outline entry, plus the message text that goes with it.
pub fn feedback_trace_lines(trace: &FeedbackTrace, cx: &App) -> Vec<(SharedString, Option<SharedString>)> {
    trace.entries.iter().map(|entry| (trace_line(entry, cx), entry.text.clone().map(Into::into))).collect()
}

/// Counted back to the oldest turn with text, so a newer turn without any is still inside it.
fn text_span(trace: &FeedbackTrace) -> u32 {
    let oldest = trace.entries.iter().filter(|entry| entry.text.is_some()).map(|entry| entry.turn).min();
    oldest.map_or(0, |oldest| trace.turns - oldest + 1)
}

/// What the outline holds, in one line.
pub fn feedback_trace_summary(trace: &FeedbackTrace, cx: &App) -> String {
    let span = text_span(trace);
    let outline = tr_with(if trace.turns == 1 { "Outline of {turns} recent turn" } else { "Outline of {turns} recent turns" }, &[("turns", &trace.turns)], cx);
    let text = match span {
        0 => tr("no message text", cx),
        1 => tr("message text of the last turn", cx),
        _ => tr_with("message text of the last {textTurns} turns", &[("textTurns", &span)], cx),
    };
    let shortened = if trace.truncated { tr(", shortened to fit", cx) } else { SharedString::default() };
    format!("{outline}, {text}{shortened}")
}

/// What the conversation switch adds: the text of the turns the agent said the problem spans.
pub fn feedback_conversation_hint(trace: &FeedbackTrace, cx: &App) -> SharedString {
    match text_span(trace) {
        1 => tr("Adds the text of your messages and the agent's replies in the last turn.", cx),
        span => tr_with("Adds the text of your messages and the agent's replies in the last {textTurns} turns.", &[("textTurns", &span)], cx),
    }
}

/// A saved report as text to paste somewhere the user chooses.
pub fn feedback_report_text(preview: &FeedbackPreview, cx: &App) -> String {
    let mut lines: Vec<String> = feedback_fields(preview, cx).iter().map(|(label, value)| format!("{label}: {value}")).collect();
    if let Some(trace) = &preview.trace {
        lines.extend([String::new(), feedback_trace_summary(trace, cx)]);
        for (line, text) in feedback_trace_lines(trace, cx) {
            lines.push(line.into());
            lines.extend(text.iter().flat_map(|text| text.split('\n')).map(|line| format!("    {line}")));
        }
    }
    lines.join("\n")
}

/// Where a user may post a report they copied. Agent never posts one itself.
pub const FEEDBACK_TRACKER_URL: &str = "https://github.com/rokartur/agent/issues/new?template=bug_report.yml";

/// Whether a composer holds a triage session's opening prompt, with or without what the user wrote after it: the prompt
/// names the playbook file.
pub fn is_triage_prompt(prompt: &str) -> bool {
    prompt.contains("triage-playbook.md")
}

#[cfg(test)]
#[path = "model_tests.rs"]
pub mod tests;
