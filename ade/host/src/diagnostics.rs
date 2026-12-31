//! Diagnostics (OPS-08 to OPS-13): the app's own processes, its log and trace file, an OTLP export the user sets up,
//! triage, and agent feedback that stays on this machine. T3 Code 6517 is the model; only T3 Connect is left out.
//!
//! Nothing here sends anything unless the user gave an address to send it to: the OTLP export and its Test button
//! are the only network paths, and both go where `settings.json` or the environment says. A feedback report is a
//! local file. Text that can hold a secret passes `ade_core::log::redact` before it is kept or shown.
//!
//! `Diagnostics` is state the app holds. Its methods take what they read (the settings layers, the store), so
//! the tests run them on a store, a process list and a receiver of their own.

pub mod cli;
mod env;
pub mod feedback;
mod files;
mod http;
mod logs;
mod otlp;
pub mod pressure;
pub(crate) mod process;
mod scrub;
mod telemetry;
pub(crate) mod time;
mod trace;
mod triage;

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use crate::shell::{AppHandle, State, Window};
use ade_core::event::Record;
use ade_core::store::{SessionMeta, Store};
use serde::Serialize;
use serde_json::Value;

use env::{Env, Layers};
use feedback::{Answered, Feedback, FeedbackAnswer, FeedbackMode, FeedbackReport, FeedbackRequest, FeedbackSettings, FeedbackSource, Outcome};
use otlp::MetricPoint;
use process::{Monitor, Probe};
use trace::{Span, Tracer};

pub use logs::{LogLevel, LogLine, LogView};
pub use otlp::{OtlpCheck, OtlpSignal, OtlpSignalState, OtlpSource, OtlpState};
pub use process::{
    HistoryBucket, HostState, IoAttribution, MonitorHealth, MonitorStatus, ProcessCategory, ProcessInfo, ProcessSignal, ProcessSummary, ResourceAggregate, ResourceGroups, ResourceHistory,
    ResourceSnapshot, SignalResult,
};
pub use trace::{FailureGroup, SpanFailure, SpanLog, SpanOccurrence, SpanStat, TraceDiagnostics, TraceError, TraceErrorKind};
pub use triage::TriageSession;

/// A `ResourceSnapshot`, sent while a window shows the page.
pub const RESOURCES_EVENT: &str = "diagnostics-resources";
/// A `FeedbackRequest`, sent when a card appears and when it is answered.
pub const FEEDBACK_EVENT: &str = "feedback-request";
/// A snapshot this old is shown as it is; an older one is read again.
const FRESH_MS: u64 = 1000;
const PRIVATE_SESSION: &str = "This is a private session, and nothing about a private session is saved. Agent feedback is not available in it.";

#[derive(Clone, Copy)]
struct Cadence {
    /// Between samples while a window shows the page.
    watching: Duration,
    /// Between samples otherwise: enough for the page's hour of history.
    background: Duration,
    /// A window that stops saying it watches is believed this long: one that closed never says so.
    watch_for: Duration,
}

const CADENCE: Cadence = Cadence { watching: Duration::from_secs(2), background: Duration::from_secs(60), watch_for: Duration::from_secs(45) };

struct Inner {
    env: Env,
    /// This program's path, for the terminal commands the pages show.
    exe: String,
    tracer: Tracer,
    pressure: Mutex<pressure::Monitor>,
    monitor: Monitor,
    feedback: Feedback,
    /// The OTLP configuration read at start: what runs until a restart.
    otlp: otlp::Config,
    cadence: Cadence,
    /// The windows showing the page, each with when it last said so.
    watchers: Mutex<HashMap<String, Instant>>,
    /// Wakes the sampler when a window starts or stops watching.
    wake: Mutex<Option<mpsc::Sender<()>>>,
    os: OnceLock<String>,
    stop: Arc<AtomicBool>,
}

/// The app's diagnostics. Cheap to clone.
#[derive(Clone)]
pub struct Diagnostics(Arc<Inner>);

/// What the pages say about this install.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct DiagnosticsAbout {
    pub version: String,
    /// `macos aarch64 (macOS 26.1)`.
    pub os: String,
    pub state_dir: String,
    pub log_path: String,
    pub trace_path: String,
    /// Starts triage in a terminal, for when the window cannot.
    pub triage_command: String,
    pub trace_summary_command: String,
    pub feedback_list_command: String,
}

/// A call of the `agent_feedback` tool, as the bridge that serves Agent's tools to an agent receives it.
pub struct ToolCall<'a> {
    /// The session whose agent called the tool; None outside any.
    pub session: Option<&'a str>,
    /// The call's own id. It is still running, so the report's trace leaves it out.
    pub id: Option<&'a str>,
    /// The arguments as the agent sent them: `feedback::tool_schema` describes them.
    pub arguments: Value,
    /// The names of Agent's own tools: a report's subject and its trace's tool names come from this list.
    pub tools: &'a [String],
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Diagnostics {
    /// `recording` is off for a benchmark: no trace file, no export.
    pub fn new(env: Env, probe: Probe, layers: &Layers, recording: bool) -> Diagnostics {
        Diagnostics::build(env, probe, layers, recording, CADENCE)
    }

    fn build(env: Env, probe: Probe, layers: &Layers, recording: bool, cadence: Cadence) -> Diagnostics {
        let tracer = if recording { Tracer::new(&env.root) } else { Tracer::disabled() };
        let otlp = if recording { otlp::resolve(&env, layers) } else { otlp::Config::default() };
        Diagnostics(Arc::new(Inner {
            exe: std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_default(),
            feedback: Feedback::new(&env.root),
            pressure: Mutex::default(),
            monitor: Monitor::new(probe, env.pid),
            env,
            tracer,
            otlp,
            cadence,
            watchers: Mutex::default(),
            wake: Mutex::default(),
            os: OnceLock::new(),
            stop: Arc::default(),
        }))
    }

    /// Starts the sampler, and the exporter when an address is set for a signal. Without it the monitor samples
    /// when asked and nothing is exported.
    fn start(&self, emit: impl Fn(&ResourceSnapshot) + Send + 'static) {
        for warning in &self.0.otlp.warnings {
            eprintln!("ade: {warning}");
        }
        let (wake, woken) = mpsc::channel();
        *locked(&self.0.wake) = Some(wake);
        let sampler = self.clone();
        if let Err(error) = std::thread::Builder::new().name("diagnostics-sampler".into()).spawn(move || sampler.run_sampler(&woken, &emit)) {
            eprintln!("ade: the process monitor did not start, so it samples only while its page is open: {error}");
        }
        if self.0.otlp.exports() {
            let groups = self.clone();
            otlp::Exporter::new(self.0.otlp.clone(), self.0.tracer.clone(), &self.0.env.root, &self.0.env.version, Box::new(move || groups.metric_points())).start(self.0.stop.clone());
        }
    }

    /// Samples at the cadence in force until the waker is gone, and hands each sample to `emit` while a window watches.
    fn run_sampler(&self, woken: &mpsc::Receiver<()>, emit: &dyn Fn(&ResourceSnapshot)) {
        let mut last = Instant::now();
        loop {
            let every = if self.watching() { self.0.cadence.watching } else { self.0.cadence.background };
            self.0.monitor.set_interval(every.as_millis().min(u128::from(u32::MAX)) as u32);
            match woken.recv_timeout(every.saturating_sub(last.elapsed())) {
                // A window started or stopped watching: the cadence changed, so the wait starts over.
                Ok(()) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            last = Instant::now();
            let snapshot = self.0.monitor.sample(time::now_ms());
            if self.watching() {
                emit(&snapshot);
            }
        }
    }

    /// `window` shows the page, or stopped showing it. The page says so again every few seconds while it is open.
    pub fn watch(&self, window: &str, watching: bool) {
        {
            let mut watchers = locked(&self.0.watchers);
            if watching {
                watchers.insert(window.to_string(), Instant::now());
            } else {
                watchers.remove(window);
            }
        }
        if let Some(wake) = locked(&self.0.wake).as_ref() {
            let _ = wake.send(());
        }
    }

    fn watching(&self) -> bool {
        self.watching_at(Instant::now())
    }

    /// Whether a window watches at `now`. One that has not said so for `watch_for` is forgotten.
    fn watching_at(&self, now: Instant) -> bool {
        let mut watchers = locked(&self.0.watchers);
        watchers.retain(|_, said| now.saturating_duration_since(*said) < self.0.cadence.watch_for);
        !watchers.is_empty()
    }

    /// A span in the trace file, and in the OTLP export when one runs. It ends when dropped; its attributes and
    /// messages are redacted before they are kept.
    pub fn span(&self, name: &str) -> Span {
        self.0.tracer.span(name)
    }

    /// Counts bytes the app read and wrote for `operation` of `component`: a row of "Instrumented application I/O".
    pub fn io(&self, component: &str, operation: &str, read_bytes: u64, write_bytes: u64, took: Duration) {
        self.0.monitor.record_io(component, operation, read_bytes, write_bytes, took);
    }

    fn os(&self) -> &str {
        self.0.os.get_or_init(triage::os_description)
    }

    /// This program as a shell takes it.
    fn program(&self) -> String {
        if self.0.exe.is_empty() { "Agent".to_string() } else { format!("\"{}\"", self.0.exe) }
    }

    pub fn about(&self) -> DiagnosticsAbout {
        let (root, program) = (&self.0.env.root, self.program());
        DiagnosticsAbout {
            version: self.0.env.version.clone(),
            os: self.os().to_string(),
            state_dir: root.display().to_string(),
            log_path: ade_core::log::log_path(root).display().to_string(),
            trace_path: trace::trace_path(root).display().to_string(),
            triage_command: format!("{program} {}", cli::TRIAGE),
            trace_summary_command: format!("{program} {} summary", cli::TRACE),
            feedback_list_command: format!("{program} {} list", cli::FEEDBACK),
        }
    }

    pub fn resources(&self) -> ResourceSnapshot {
        self.0.monitor.snapshot(time::now_ms(), FRESH_MS)
    }

    /// The three groups of the newest sample, for the metrics export.
    fn metric_points(&self) -> Vec<MetricPoint> {
        let snapshot = self.0.monitor.snapshot(time::now_ms(), self.0.cadence.background.as_millis() as u64);
        if snapshot.health.status == MonitorStatus::Unavailable {
            return Vec::new();
        }
        let groups = [("backend", &snapshot.groups.backend), ("desktop", &snapshot.groups.desktop), ("all", &snapshot.groups.all)];
        groups.into_iter().map(|(group, total)| MetricPoint { group, process_count: total.process_count, cpu_percent: total.cpu_percent, resident_bytes: total.resident_bytes }).collect()
    }

    pub fn signal(&self, pid: u32, start_time_ms: u64, signal: ProcessSignal) -> Result<SignalResult, String> {
        let mut span = self.span("process.signal");
        span.attr("pid", pid).attr("signal", signal.name());
        let sent = self.0.monitor.signal(pid, start_time_ms, signal);
        match &sent {
            Ok(_) => span.attr("outcome", "sent"),
            // Refused, not broken: the page showed a process that is gone or not the app's to signal.
            Err(_) => span.attr("outcome", "refused"),
        };
        sent
    }

    pub fn otlp_state(&self, layers: &Layers) -> OtlpState {
        otlp::state(&self.0.otlp, &self.0.env, layers)
    }

    /// Saves the addresses given, in the order traces, metrics, logs; None leaves one as it is. They take effect at
    /// the next start, which the returned state says.
    pub fn save_otlp(&self, store: &mut Store, addresses: [Option<String>; 3]) -> Result<OtlpState, String> {
        let mut span = self.span("otlp.save");
        span.attr("signals", addresses.iter().filter(|address| address.is_some()).count());
        if let Err(error) = otlp::save(store, addresses) {
            span.warn("refused");
            return Err(error);
        }
        Ok(self.otlp_state(&Layers::of(store)))
    }

    /// Posts an empty export to `url`, or to the address that runs for `signal` when None.
    pub fn check_otlp(&self, signal: OtlpSignal, url: Option<&str>, timeout: Duration) -> Result<OtlpCheck, String> {
        let mut span = self.span("otlp.check");
        span.attr("signal", signal.name());
        let checked = otlp::check(&self.0.otlp, signal, url, timeout);
        match &checked {
            Ok(OtlpCheck::Accepted { .. }) => span.attr("result", "accepted"),
            Ok(OtlpCheck::Rejected { status, .. }) => span.attr("result", "rejected").attr("status", status),
            Ok(OtlpCheck::Unreachable { timed_out, .. }) => span.attr("result", if *timed_out { "timed_out" } else { "unreachable" }),
            Err(_) => span.attr("result", "refused"),
        };
        checked
    }

    pub fn feedback_settings(&self, layers: &Layers) -> FeedbackSettings {
        feedback::settings(&self.0.env, layers)
    }

    pub fn set_feedback_mode(&self, store: &mut Store, mode: FeedbackMode) -> Result<FeedbackSettings, String> {
        feedback::set_mode(store, mode)?;
        Ok(self.feedback_settings(&Layers::of(store)))
    }

    pub fn feedback_requests(&self, thread: Option<&str>) -> Result<Vec<FeedbackRequest>, String> {
        self.0.feedback.requests(thread).map_err(|error| format!("Could not read the feedback reports: {error}. The file is unchanged."))
    }

    pub fn feedback_reports(&self) -> Result<Vec<FeedbackReport>, String> {
        self.0.feedback.reports(feedback::LIST_LIMIT).map_err(|error| format!("Could not read the feedback reports: {error}. The file is unchanged."))
    }

    /// The user's answer to a card. The card comes back settled either way; `refused` says why Save kept nothing.
    pub fn answer_feedback(&self, layers: &Layers, id: &str, answer: FeedbackAnswer, include_conversation: bool) -> Result<Answered, String> {
        let mut span = self.span("feedback.answer");
        span.attr("answer", if answer == FeedbackAnswer::Save { "save" } else { "decline" }).attr("conversation", include_conversation);
        let answered = self.0.feedback.answer(&self.0.env, layers, id, answer, include_conversation, time::now_ms());
        match &answered {
            Ok(Answered { refused: None, .. }) => {}
            Ok(Answered { refused: Some(_), .. }) => span.warn("feedback is off"),
            Err(_) => span.warn("not recorded"),
        }
        answered
    }

    /// A report an agent makes with the `agent_feedback` tool. `session` is the thread its agent runs in, with the
    /// thread's records; `git` holds the names its checkout goes by, which the report must not carry.
    pub fn submit_feedback(&self, layers: &Layers, session: Option<(&SessionMeta, &[Record])>, git: &[String], call: &ToolCall) -> Result<Outcome, String> {
        let mut span = self.span("feedback.submit");
        if session.is_some_and(|(meta, _)| meta.private) {
            span.attr("outcome", "refused");
            return Err(PRIVATE_SESSION.to_string());
        }
        let arguments: feedback::Call =
            serde_json::from_value(call.arguments.clone()).map_err(|error| format!("The report could not be read: {error}. Nothing was saved; send kind, subject, expected and actual."))?;
        span.attr("kind", arguments.kind.name()).attr("requested", arguments.user_requested);
        let sensitive = session.map(|(meta, _)| sensitive(meta, git)).unwrap_or_default();
        let input = feedback::Input {
            call: arguments,
            source: FeedbackSource::Agent,
            thread: session.map(|(meta, _)| meta.id.as_str()),
            records: session.map(|(_, records)| records).unwrap_or_default(),
            tool_call: call.id,
            sensitive: &sensitive,
            tools: call.tools,
        };
        let outcome = self.0.feedback.submit(&self.0.env, layers, &input, time::now_ms());
        span.attr(
            "outcome",
            match &outcome {
                Ok(Outcome::AwaitingApproval(_)) => "card",
                Ok(Outcome::Saved(_)) => "saved",
                Err(_) => "refused",
            },
        );
        outcome
    }

    /// The `agent_feedback` tool, for the bridge that serves Agent's tools: reads the calling session, makes the
    /// report or its card, tells the thread's windows about a card, and returns what the agent is told.
    pub fn feedback_tool(&self, app: &AppHandle, call: &ToolCall) -> Result<Value, String> {
        let (layers, session) = {
            let store = app.state::<Mutex<Store>>();
            let store = store.lock().unwrap();
            let session = match call.session.and_then(|id| store.session(id)) {
                // Its records stay unread: a private session is refused before anything is looked at.
                Some(meta) if meta.private => Some((meta, Vec::new())),
                Some(meta) => {
                    let records = app.state::<crate::ipc::Sessions>().records(&store, &meta)?;
                    Some((meta, records))
                }
                None => None,
            };
            (Layers::of(&store), session)
        };
        let git = session.as_ref().filter(|(meta, _)| !meta.private).map(|(meta, _)| git_names(Path::new(&meta.cwd))).unwrap_or_default();
        let outcome = self.submit_feedback(&layers, session.as_ref().map(|(meta, records)| (meta, records.as_slice())), &git, call)?;
        if let Outcome::AwaitingApproval(request) = &outcome {
            let _ = app.emit(FEEDBACK_EVENT, request);
        }
        Ok(outcome.for_agent())
    }

    /// Writes the triage files and makes the scratch session that opens on them, its composer holding the prompt.
    pub fn prepare_triage(&self, store: &Mutex<Store>, command: Vec<String>) -> Result<TriageSession, String> {
        let mut span = self.span("triage.prepare");
        let env = &self.0.env;
        let facts = triage::Facts {
            now_ms: time::now_ms(),
            os: self.os().to_string(),
            app: format!("running (pid {}, version {}); this session runs inside it", env.pid, env.version),
            policy: ade_core::policy::file(),
            trace_summary: format!("{} {} summary --since 30m", self.program(), cli::TRACE),
        };
        let made = triage::prepare(env, triage::Entry::App, &facts).and_then(|prepared| {
            let prompt = triage::app_prompt(&prepared.playbook);
            let mut store = store.lock().unwrap();
            let id = crate::ipc::new_id();
            let scratch = ade_core::workspace::scratch_root(&store.root);
            let cwd = scratch.join(&id);
            std::fs::create_dir_all(&cwd).map_err(|error| format!("Triage did not start. Cannot make {}: {error}. The triage files stay in {}.", cwd.display(), prepared.dir.display()))?;
            let meta = SessionMeta {
                id: id.clone(),
                cwd: cwd.to_string_lossy().into_owned(),
                project: scratch.to_string_lossy().into_owned(),
                title: triage::SESSION_TITLE.to_string(),
                command,
                updated: ade_core::store::now_ms(),
                draft: prompt.clone(),
                ..SessionMeta::default()
            };
            store.save_session(meta).map_err(|error| format!("Triage did not start. {error} The triage files stay in {}.", prepared.dir.display()))?;
            Ok(TriageSession { id, prompt, playbook: prepared.playbook.display().to_string(), context: prepared.context.display().to_string() })
        });
        if made.is_err() {
            span.fail("triage did not start");
        }
        made
    }
}

/// What names the user's work in a session: its folders and ids, and the names its checkout goes by. A report holds
/// none of them. The session's title is left out: it is a few common words, and removing each of them would empty
/// the report.
fn sensitive(meta: &SessionMeta, git: &[String]) -> Vec<String> {
    let folder = |path: &str| Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned());
    let mut values = vec![meta.id.clone(), meta.agent_session.clone(), meta.cwd.clone(), meta.project.clone(), meta.account.clone()];
    values.extend(folder(&meta.cwd));
    values.extend(folder(&meta.project));
    values.extend(git.iter().cloned());
    values.retain(|value| !value.trim().is_empty());
    values.sort();
    values.dedup();
    values
}

/// The branch checked out in `cwd` and what its `origin` names. Reads the checkout's own files; nothing is fetched.
fn git_names(cwd: &Path) -> Vec<String> {
    let mut names: Vec<String> = ade_core::workspace::branch(cwd).into_iter().collect();
    let origin = std::process::Command::new("git").arg("-C").arg(cwd).args(["config", "--get", "remote.origin.url"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    if let Some(url) = origin.ok().filter(|output| output.status.success()).map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()) {
        names.extend(remote_names(&url));
    }
    names
}

/// What a remote's address names: the address, `owner/name` and the name. `git@host:owner/name.git` and
/// `https://host/owner/name` both end in the two parts that name the repository.
fn remote_names(url: &str) -> Vec<String> {
    let url = url.trim();
    if url.is_empty() {
        return Vec::new();
    }
    let mut parts = url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).filter(|part| !part.is_empty());
    let mut names = vec![url.to_string()];
    if let (Some(name), Some(owner)) = (parts.next(), parts.next()) {
        names.push(format!("{owner}/{name}"));
        names.push(name.to_string());
    }
    names
}

/// The diagnostics of the running app. `background` is off for a benchmark: nothing is recorded, sampled on a timer
/// or exported. To call in `setup`, once the store is managed.
pub fn init(app: &AppHandle, root: &Path, background: bool) -> Diagnostics {
    let layers = Layers::of(&app.state::<Mutex<Store>>().lock().unwrap());
    let diagnostics = Diagnostics::new(Env::from_process(root), Probe::system(), &layers, background);
    if background {
        let emitter = app.clone();
        diagnostics.start(move |snapshot| {
            let _ = emitter.emit(RESOURCES_EVENT, snapshot);
        });
    }
    diagnostics
}

async fn blocking<T: Send + 'static>(run: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(run).await.map_err(|error| format!("The diagnostics step stopped early ({error}). Agent keeps running; try again."))?
}

fn layers_of(app: &AppHandle) -> Layers {
    Layers::of(&app.state::<Mutex<Store>>().lock().unwrap())
}

#[tauri::command]
pub async fn diagnostics_about(diagnostics: State<'_, Diagnostics>) -> Result<DiagnosticsAbout, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || Ok(diagnostics.about())).await
}

/// The end of the app's log without its secrets; 200 lines unless `lines` says otherwise, 2000 at most.
#[tauri::command]
pub async fn diagnostics_logs(diagnostics: State<'_, Diagnostics>, lines: Option<u32>) -> Result<LogView, String> {
    let root = diagnostics.0.env.root.clone();
    blocking(move || Ok(logs::view(&root, lines))).await
}

/// Shows the folder that holds the log in the system's file manager.
#[tauri::command]
pub fn diagnostics_open_logs(diagnostics: State<'_, Diagnostics>) -> Result<(), String> {
    let folder = &diagnostics.0.env.root;
    crate::outside::open(folder).map_err(|error| format!("Could not open {}: {error}. Open it in your file manager instead.", folder.display()))
}

#[tauri::command]
pub async fn diagnostics_resources(diagnostics: State<'_, Diagnostics>) -> Result<ResourceSnapshot, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || Ok(diagnostics.resources())).await
}

#[tauri::command]
pub async fn diagnostics_resource_history(diagnostics: State<'_, Diagnostics>, window_ms: u32, bucket_ms: u32) -> Result<ResourceHistory, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.0.monitor.history(window_ms, bucket_ms, time::now_ms())).await
}

/// "Retry monitor": forgets the history and reads the process list again.
#[tauri::command]
pub async fn diagnostics_resource_retry(diagnostics: State<'_, Diagnostics>) -> Result<ResourceSnapshot, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || Ok(diagnostics.0.monitor.retry(time::now_ms()))).await
}

/// The window shows the page (`true`, said again every few seconds) or left it. While any does, a
/// `diagnostics-resources` event carries a new sample every two seconds.
#[tauri::command]
pub fn diagnostics_watch(window: Window, diagnostics: State<'_, Diagnostics>, watching: bool) {
    diagnostics.watch(window.label(), watching);
}

/// Sends SIGINT or SIGKILL to a process of the app's tree. The PID and start time the page showed are checked
/// against a process list read now.
#[tauri::command]
pub async fn diagnostics_signal(diagnostics: State<'_, Diagnostics>, pid: u32, start_time_ms: u64, signal: ProcessSignal) -> Result<SignalResult, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.signal(pid, start_time_ms, signal)).await
}

#[tauri::command]
pub async fn diagnostics_traces(diagnostics: State<'_, Diagnostics>) -> Result<TraceDiagnostics, String> {
    let path = trace::trace_path(&diagnostics.0.env.root);
    blocking(move || Ok(trace::read(&path, time::now_ms()))).await
}

#[tauri::command]
pub fn otlp_state(store: State<'_, Mutex<Store>>, diagnostics: State<'_, Diagnostics>) -> OtlpState {
    diagnostics.otlp_state(&Layers::of(&store.lock().unwrap()))
}

/// Saves the addresses given; a missing one stays as it is and an empty one turns its signal off. A restart applies them.
#[tauri::command]
pub fn otlp_save(store: State<'_, Mutex<Store>>, diagnostics: State<'_, Diagnostics>, traces: Option<String>, metrics: Option<String>, logs: Option<String>) -> Result<OtlpState, String> {
    diagnostics.save_otlp(&mut store.lock().unwrap(), [traces, metrics, logs])
}

/// The Test button: an empty export to `url`, or to the running address when it is missing. Five seconds at most.
#[tauri::command]
pub async fn otlp_check(diagnostics: State<'_, Diagnostics>, signal: OtlpSignal, url: Option<String>) -> Result<OtlpCheck, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.check_otlp(signal, url.as_deref(), otlp::CHECK_TIMEOUT)).await
}

#[tauri::command]
pub fn feedback_settings(store: State<'_, Mutex<Store>>, diagnostics: State<'_, Diagnostics>) -> FeedbackSettings {
    diagnostics.feedback_settings(&Layers::of(&store.lock().unwrap()))
}

#[tauri::command]
pub fn feedback_set_mode(store: State<'_, Mutex<Store>>, diagnostics: State<'_, Diagnostics>, mode: FeedbackMode) -> Result<FeedbackSettings, String> {
    diagnostics.set_feedback_mode(&mut store.lock().unwrap(), mode)
}

/// The cards of `thread`, or every card, oldest first.
#[tauri::command]
pub async fn feedback_requests(diagnostics: State<'_, Diagnostics>, thread: Option<String>) -> Result<Vec<FeedbackRequest>, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.feedback_requests(thread.as_deref())).await
}

/// The newest fifty saved reports, newest first.
#[tauri::command]
pub async fn feedback_reports(diagnostics: State<'_, Diagnostics>) -> Result<Vec<FeedbackReport>, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.feedback_reports()).await
}

/// The user's answer to a card, taken once. The settled card goes to every window as a `feedback-request` event; a
/// Save that kept nothing, because feedback was turned off meanwhile, comes back as the error that says so.
#[tauri::command]
pub async fn feedback_answer(app: AppHandle, diagnostics: State<'_, Diagnostics>, id: String, answer: FeedbackAnswer, include_conversation: bool) -> Result<FeedbackRequest, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || {
        let answered = diagnostics.answer_feedback(&layers_of(&app), &id, answer, include_conversation)?;
        let _ = app.emit(FEEDBACK_EVENT, &answered.request);
        match answered.refused {
            Some(reason) => Err(reason),
            None => Ok(answered.request),
        }
    })
    .await
}

/// "Triage an issue": the playbook and the machine's facts in a folder of their own, and a scratch session on
/// `command`'s agent whose composer opens with the prompt that names them.
#[tauri::command]
pub async fn triage_prepare(app: AppHandle, diagnostics: State<'_, Diagnostics>, command: Vec<String>) -> Result<TriageSession, String> {
    let diagnostics = diagnostics.inner().clone();
    blocking(move || diagnostics.prepare_triage(&app.state::<Mutex<Store>>(), command)).await
}

#[cfg(test)]
mod tests;
