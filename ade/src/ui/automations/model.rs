//! What the scheduled tasks and workflows pages say and check before they ask the host: a task's form and the draft it
//! becomes, how a schedule and a time read, which runs need the user (`automations-model.ts`). The host decides
//! everything again when it saves; this only keeps a mistake from costing a round trip and words every page the same.

use std::sync::atomic::{AtomicU64, Ordering};

use ade_host::automations::model::{
    Cause, DEFAULT_COALESCE_SECONDS, DeliveryOutcome, Encoding, Filter, FilterOp, MAX_COALESCE_SECONDS, MAX_FILTERS, MIN_COALESCE_SECONDS, Question, Run, RunStatus, SendMode, Signature, Task,
    TaskDraft, ThreadMode, Trigger, WebhookAddress,
};
use jiff::tz::TimeZone;
use jiff::{Timestamp, civil};
use serde_json::Value;

use crate::ui::kit::badge::Tone;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Weekdays in the order the form shows them, Monday first; the numbers are cron's, 0 for Sunday.
pub const WEEK: [(u8, &str); 7] = [(1, "Mon"), (2, "Tue"), (3, "Wed"), (4, "Thu"), (5, "Fri"), (6, "Sat"), (0, "Sun")];

/// The kinds of trigger the form makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    Interval,
    FixedTime,
    Cron,
    Once,
    Webhook,
}

impl TriggerKind {
    pub fn label(self) -> &'static str {
        match self {
            TriggerKind::Interval => "Every",
            TriggerKind::FixedTime => "At a time",
            TriggerKind::Cron => "Cron",
            TriggerKind::Once => "Once",
            TriggerKind::Webhook => "Webhook",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Minutes,
    Hours,
    Days,
}

impl Unit {
    pub const ALL: [Unit; 3] = [Unit::Minutes, Unit::Hours, Unit::Days];

    pub fn label(self) -> &'static str {
        match self {
            Unit::Minutes => "minutes",
            Unit::Hours => "hours",
            Unit::Days => "days",
        }
    }

    fn ms(self) -> u64 {
        match self {
            Unit::Minutes => MINUTE,
            Unit::Hours => HOUR,
            Unit::Days => DAY,
        }
    }
}

pub fn thread_mode_label(mode: ThreadMode) -> &'static str {
    match mode {
        ThreadMode::NewThread => "A new session each run",
        ThreadMode::Continue => "Continue one session",
        ThreadMode::FreshSession => "One session, fresh context each run",
    }
}

pub fn send_mode_label(mode: SendMode) -> &'static str {
    match mode {
        SendMode::Queue => "Wait for the turn to end",
        SendMode::Auto => "Steer the running turn",
    }
}

pub const FILTER_OPS: [(FilterOp, &str); 5] =
    [(FilterOp::Equals, "equals"), (FilterOp::NotEquals, "does not equal"), (FilterOp::StartsWith, "starts with"), (FilterOp::IsOneOf, "is one of"), (FilterOp::Exists, "exists")];

/// A filter of a webhook as the user types it; its id tells the rows apart.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterForm {
    pub id: u64,
    pub path: String,
    pub op: FilterOp,
    pub value: String,
}

impl FilterForm {
    pub fn new(path: &str, op: FilterOp, value: &str) -> FilterForm {
        static IDS: AtomicU64 = AtomicU64::new(1);
        FilterForm { id: IDS.fetch_add(1, Ordering::Relaxed), path: path.into(), op, value: value.into() }
    }

    fn values(&self) -> Vec<String> {
        match self.op {
            FilterOp::Exists => vec![],
            FilterOp::IsOneOf => self.value.split(',').map(str::trim).filter(|value| !value.is_empty()).map(String::from).collect(),
            _ => vec![self.value.clone()],
        }
    }
}

/// The task form: every field as the user types it.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskForm {
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub kind: TriggerKind,
    pub every: String,
    pub unit: Unit,
    pub time: String,
    pub weekdays: Vec<u8>,
    pub cron: String,
    /// `2026-12-20 09:30`, in this computer's time.
    pub run_at: String,
    pub project: String,
    pub command: Vec<String>,
    pub thread: Option<String>,
    pub thread_mode: ThreadMode,
    pub send_mode: SendMode,
    pub workflow: String,
    pub concurrency: String,
    pub signed: bool,
    pub signature_header: String,
    pub signature_encoding: Encoding,
    pub signature_prefix: String,
    /// Typed now. A saved secret never comes back to the page.
    pub secret: String,
    pub has_secret: bool,
    pub replay_key: String,
    pub coalesce_key: String,
    pub coalesce_window: String,
    pub filters: Vec<FilterForm>,
    /// What the Scheduled tasks page keeps as it is: the bots' calendar sets these.
    pub time_zone: String,
    pub bot: String,
    pub source: String,
    pub skip_missed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Prompt,
    Every,
    Time,
    Cron,
    RunAt,
    SignatureHeader,
    Secret,
    ReplayKey,
    CoalesceKey,
    CoalesceWindow,
    Filters,
    Thread,
    Concurrency,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub field: Field,
    pub message: String,
}

fn whole(text: &str) -> Option<u64> {
    let text = text.trim();
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok())?
}

/// `9:05` as its hour and minute.
fn clock(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.trim().split_once(':')?;
    let digits = |text: &str, most: usize| (!text.is_empty() && text.len() <= most && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse::<u8>().ok()).flatten();
    let (hour, minute) = (digits(hour, 2)?, digits(minute, 2).filter(|_| minute.len() == 2)?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

fn local(at: u64) -> civil::DateTime {
    Timestamp::from_millisecond(at as i64).unwrap_or_default().to_zoned(TimeZone::system()).datetime()
}

/// A moment as the form writes it, in this computer's time zone.
pub fn local_input(at: u64) -> String {
    local(at).strftime("%Y-%m-%d %H:%M").to_string()
}

/// The moment `2026-12-20 09:30` names here; a `T` between the two is fine.
pub fn parse_local(text: &str) -> Option<u64> {
    let text = text.trim().replace('T', " ");
    let at = civil::DateTime::strptime("%Y-%m-%d %H:%M", &text).ok()?.to_zoned(TimeZone::system()).ok()?;
    u64::try_from(at.timestamp().as_millisecond()).ok()
}

/// The largest unit that divides the interval, so 7 200 000 ms reads as 2 hours.
pub fn split_interval(ms: u64) -> (u64, Unit) {
    let whole = [Unit::Days, Unit::Hours, Unit::Minutes].into_iter().find(|unit| ms >= unit.ms() && ms.is_multiple_of(unit.ms()));
    whole.map_or((((ms + MINUTE / 2) / MINUTE).max(1), Unit::Minutes), |unit| (ms / unit.ms(), unit))
}

impl TaskForm {
    pub fn empty(project: &str, command: Vec<String>) -> TaskForm {
        TaskForm {
            id: None,
            title: String::new(),
            prompt: String::new(),
            kind: TriggerKind::FixedTime,
            every: "1".into(),
            unit: Unit::Hours,
            time: "09:00".into(),
            weekdays: vec![],
            cron: "0 9 * * 1-5".into(),
            run_at: String::new(),
            project: project.into(),
            command,
            thread: None,
            thread_mode: ThreadMode::NewThread,
            send_mode: SendMode::Queue,
            workflow: String::new(),
            concurrency: String::new(),
            signed: false,
            signature_header: "x-hub-signature-256".into(),
            signature_encoding: Encoding::Hex,
            signature_prefix: "sha256=".into(),
            secret: String::new(),
            has_secret: false,
            replay_key: String::new(),
            coalesce_key: String::new(),
            coalesce_window: DEFAULT_COALESCE_SECONDS.to_string(),
            filters: vec![],
            time_zone: String::new(),
            bot: String::new(),
            source: String::new(),
            skip_missed: false,
        }
    }

    /// The form of a saved task; None for one a tracker starts, which its workflow's definition edits.
    pub fn of(task: &Task, has_secret: bool) -> Option<TaskForm> {
        let mut form = TaskForm {
            id: Some(task.id.clone()),
            title: task.title.clone(),
            prompt: task.prompt.clone(),
            thread: task.thread.clone(),
            thread_mode: task.thread_mode,
            send_mode: task.send_mode,
            workflow: task.workflow.clone().unwrap_or_default(),
            concurrency: task.concurrency.filter(|limit| *limit > 0).map(|limit| limit.to_string()).unwrap_or_default(),
            has_secret,
            time_zone: task.time_zone.clone(),
            bot: task.bot.clone(),
            source: task.source.clone(),
            skip_missed: task.skip_missed,
            ..TaskForm::empty(&task.project, task.command.clone())
        };
        match &task.trigger {
            Trigger::Opened { .. } => return None,
            Trigger::Interval { every_ms } => {
                let (every, unit) = split_interval(*every_ms);
                (form.kind, form.every, form.unit) = (TriggerKind::Interval, every.to_string(), unit);
            }
            Trigger::FixedTime { time_of_day, weekdays } => (form.time, form.weekdays) = (time_of_day.clone(), weekdays.clone()),
            Trigger::Cron { cron } => (form.kind, form.cron) = (TriggerKind::Cron, cron.clone()),
            Trigger::Once { run_at } => (form.kind, form.run_at) = (TriggerKind::Once, local_input(*run_at)),
            Trigger::Webhook { signature, replay_key, coalesce_key, coalesce_window_seconds, filters } => {
                form.kind = TriggerKind::Webhook;
                form.signed = signature.is_some();
                if let Some(Signature { header, encoding, prefix }) = signature.clone() {
                    (form.signature_header, form.signature_encoding, form.signature_prefix) = (header, encoding, prefix);
                }
                form.replay_key = replay_key.clone().unwrap_or_default();
                form.coalesce_key = coalesce_key.clone().unwrap_or_default();
                form.coalesce_window = coalesce_window_seconds.unwrap_or(DEFAULT_COALESCE_SECONDS).to_string();
                form.filters = filters.iter().map(|filter| FilterForm::new(&filter.path, filter.op, &filter.values.join(", "))).collect();
            }
        }
        Some(form)
    }

    /// The first thing wrong with the form, in the order the user reads it; None when it can be sent.
    pub fn problem(&self, now: u64) -> Option<Problem> {
        let (field, message) = self.mistake(now)?;
        Some(Problem { field, message })
    }

    fn mistake(&self, now: u64) -> Option<(Field, String)> {
        if self.title.trim().is_empty() {
            return Some((Field::Title, "Give the task a name.".into()));
        }
        if self.prompt.trim().is_empty() && self.workflow.is_empty() {
            return Some((Field::Prompt, "Write the prompt the task sends.".into()));
        }
        let trigger = match self.kind {
            TriggerKind::Interval if whole(&self.every).is_none_or(|every| every == 0) => Some((Field::Every, "Type a whole number, 1 or more.".into())),
            TriggerKind::FixedTime if clock(&self.time).is_none() => Some((Field::Time, "Use HH:MM, such as 09:30.".into())),
            TriggerKind::Cron if self.cron.split_whitespace().count() != 5 => Some((Field::Cron, "Cron takes five fields: minute, hour, day, month, weekday.".into())),
            TriggerKind::Once => match parse_local(&self.run_at) {
                None => Some((Field::RunAt, "Pick the day and time.".into())),
                Some(at) if at <= now => Some((Field::RunAt, "Pick a time in the future.".into())),
                Some(_) => None,
            },
            TriggerKind::Webhook => self.webhook_mistake(),
            _ => None,
        };
        if trigger.is_some() {
            return trigger;
        }
        if self.thread_mode != ThreadMode::NewThread && self.thread.is_none() {
            return Some((Field::Thread, "Open the session the task should use, then make the task from it.".into()));
        }
        let limited = !self.concurrency.trim().is_empty();
        if limited && whole(&self.concurrency).is_none_or(|limit| !(1..=64).contains(&limit)) {
            return Some((Field::Concurrency, "The limit of runs at once is 1 to 64.".into()));
        }
        None
    }

    fn webhook_mistake(&self) -> Option<(Field, String)> {
        if self.signed && self.signature_header.trim().is_empty() {
            return Some((Field::SignatureHeader, "Name the header that carries the signature.".into()));
        }
        if self.signed && self.secret.trim().is_empty() && !self.has_secret {
            return Some((Field::Secret, "Type the secret the sender signs with.".into()));
        }
        for (field, key) in [(Field::ReplayKey, &self.replay_key), (Field::CoalesceKey, &self.coalesce_key)] {
            let names_a_value = names(key).iter().any(|name| name.split_once('.').is_some_and(|(from, value)| is_request_part(from) && !value.is_empty()));
            if !key.trim().is_empty() && !names_a_value {
                return Some((field, "Use a request placeholder, such as {{body.id}} or {{headers.x-github-delivery}}.".into()));
            }
        }
        let window = u64::from(MIN_COALESCE_SECONDS)..=u64::from(MAX_COALESCE_SECONDS);
        if !self.coalesce_key.trim().is_empty() && whole(&self.coalesce_window).is_none_or(|seconds| !window.contains(&seconds)) {
            return Some((Field::CoalesceWindow, format!("The window is {MIN_COALESCE_SECONDS} to {MAX_COALESCE_SECONDS} seconds.")));
        }
        if self.filters.len() > MAX_FILTERS {
            return Some((Field::Filters, format!("A task takes {MAX_FILTERS} filters at most.")));
        }
        for (index, filter) in self.filters.iter().enumerate() {
            let at = index + 1;
            if filter.path != filter.path.trim() || !is_request_part(filter.path.split('.').next().unwrap_or_default()) {
                return Some((Field::Filters, format!("Filter {at}: the path starts with body, headers or query.")));
            }
            if filter.op != FilterOp::Exists && filter.values().iter().all(String::is_empty) {
                return Some((Field::Filters, format!("Filter {at}: type the value to compare with.")));
            }
        }
        None
    }

    fn trigger(&self) -> Trigger {
        let named = |text: &str| Some(text.trim()).filter(|text| !text.is_empty()).map(String::from);
        match self.kind {
            TriggerKind::Interval => Trigger::Interval { every_ms: whole(&self.every).unwrap_or(1) * self.unit.ms() },
            TriggerKind::FixedTime => {
                let (hour, minute) = clock(&self.time).unwrap_or_default();
                let mut weekdays = self.weekdays.clone();
                weekdays.sort_unstable();
                Trigger::FixedTime { time_of_day: format!("{hour:02}:{minute:02}"), weekdays }
            }
            TriggerKind::Cron => Trigger::Cron { cron: self.cron.split_whitespace().collect::<Vec<_>>().join(" ") },
            TriggerKind::Once => Trigger::Once { run_at: parse_local(&self.run_at).unwrap_or_default() },
            TriggerKind::Webhook => {
                let coalesce_key = named(&self.coalesce_key);
                Trigger::Webhook {
                    signature: self.signed.then(|| Signature { header: self.signature_header.trim().into(), encoding: self.signature_encoding, prefix: self.signature_prefix.clone() }),
                    replay_key: named(&self.replay_key),
                    coalesce_window_seconds: coalesce_key.as_ref().and_then(|_| whole(&self.coalesce_window)).map(|seconds| seconds as u32),
                    coalesce_key,
                    filters: self.filters.iter().map(|filter| Filter { path: filter.path.trim().into(), op: filter.op, values: filter.values() }).collect(),
                }
            }
        }
    }

    /// What the host is asked to save. Call it only for a form without a problem.
    pub fn draft(&self) -> TaskDraft {
        let secret = self.secret.trim();
        TaskDraft {
            id: self.id.clone(),
            title: self.title.trim().into(),
            prompt: self.prompt.trim().into(),
            trigger: self.trigger(),
            project: self.project.trim().into(),
            command: self.command.clone(),
            thread: self.thread.clone().filter(|_| self.thread_mode != ThreadMode::NewThread),
            thread_mode: self.thread_mode,
            // Only a conversation that goes on has a running turn to join.
            send_mode: if self.thread_mode == ThreadMode::Continue { self.send_mode } else { SendMode::Queue },
            workflow: Some(self.workflow.clone()).filter(|file| !file.is_empty()),
            concurrency: whole(&self.concurrency).map(|limit| limit as u32),
            time_zone: self.time_zone.clone(),
            bot: self.bot.clone(),
            source: self.source.clone(),
            skip_missed: self.skip_missed,
            enabled: None,
            secret: (self.kind == TriggerKind::Webhook && self.signed && !secret.is_empty()).then(|| secret.into()),
        }
    }
}

fn is_request_part(name: &str) -> bool {
    matches!(name, "body" | "headers" | "query")
}

/// What stands between `{{` and `}}` in a text.
fn names(text: &str) -> Vec<String> {
    text.split("{{").skip(1).filter_map(|rest| rest.split_once("}}")).map(|(name, _)| name.trim()).filter(|name| !name.is_empty() && !name.contains(['{', '}'])).map(String::from).collect()
}

/// The request values a prompt or key names: `{{body.a.b}}`, `{{headers.x}}`, `{{query.x}}`, `{{body}}`, `{{request}}`.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for name in names(text) {
        if (name == "request" || is_request_part(name.split('.').next().unwrap_or_default())) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// A schedule in a few words: "Every 2 hours", "Weekdays at 09:00", "Once, 20 Dec 2026, 14:30".
pub fn describe_trigger(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Opened { pull_requests, labels, query, .. } => {
            let kind = if *pull_requests { "New pull requests" } else { "New issues" };
            let parts = std::iter::once(kind).chain(labels.iter().map(String::as_str)).chain([query.as_str()]);
            parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
        }
        Trigger::Interval { every_ms } => match split_interval(*every_ms) {
            (1, unit) => format!("Every {}", unit.label().trim_end_matches('s')),
            (every, unit) => format!("Every {every} {}", unit.label()),
        },
        Trigger::FixedTime { time_of_day, weekdays } => {
            let mut days = weekdays.clone();
            days.sort_unstable();
            let when = match days.as_slice() {
                [] | [_, _, _, _, _, _, _] => "Daily".into(),
                [1, 2, 3, 4, 5] => "Weekdays".into(),
                [0, 6] => "Weekends".into(),
                _ => WEEK.iter().filter(|(day, _)| days.contains(day)).map(|(_, label)| *label).collect::<Vec<_>>().join(", "),
            };
            format!("{when} at {time_of_day}")
        }
        Trigger::Cron { cron } => format!("Cron {cron}"),
        Trigger::Once { run_at } => format!("Once, {}", format_when(*run_at)),
        Trigger::Webhook { signature, filters, .. } => {
            let signed = if signature.is_some() { ", signed" } else { "" };
            match filters.len() {
                0 => format!("Webhook{signed}"),
                1 => format!("Webhook{signed}, 1 filter"),
                count => format!("Webhook{signed}, {count} filters"),
            }
        }
    }
}

/// A day and time in this computer's time zone: `20 Dec 2026, 14:30`.
pub fn format_when(at: u64) -> String {
    let at = local(at);
    // British English, which writes these dates, shortens September to four letters.
    let month = if at.month() == 9 { "Sept".into() } else { at.strftime("%b").to_string() };
    format!("{} {month} {}, {}", at.day(), at.year(), at.strftime("%H:%M"))
}

/// The same time for a program, as the page's `dateTime` had it.
pub fn iso(at: u64) -> String {
    Timestamp::from_millisecond(at as i64).unwrap_or_default().to_string()
}

/// How far `at` is from `now`: "in 5 min", "2 h ago", "now". Past a week it is the date.
pub fn relative_time(at: u64, now: u64) -> String {
    let distance = at.abs_diff(now);
    if distance < 45_000 {
        return if at > now { "in a moment" } else { "just now" }.into();
    }
    if distance >= 7 * DAY {
        return format_when(at);
    }
    let (by, unit) = match distance {
        0..HOUR => (MINUTE, "min"),
        HOUR..DAY => (HOUR, "h"),
        _ => (DAY, "d"),
    };
    let count = (distance + by / 2) / by;
    if at > now { format!("in {count} {unit}") } else { format!("{count} {unit} ago") }
}

/// UTC+2, UTC-3:30, UTC: the zone fixed times are read in.
pub fn describe_offset(minutes: i32) -> String {
    if minutes == 0 {
        return "UTC".into();
    }
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    format!("UTC{}{hours}{}", if minutes < 0 { "-" } else { "+" }, if rest == 0 { String::new() } else { format!(":{rest:02}") })
}

pub fn status_badge(status: RunStatus) -> (&'static str, Tone) {
    match status {
        RunStatus::Queued => ("Queued", Tone::Neutral),
        RunStatus::Held => ("Held", Tone::Warning),
        RunStatus::Running => ("Running", Tone::Info),
        RunStatus::Waiting => ("Needs you", Tone::Warning),
        RunStatus::Paused => ("Paused", Tone::Warning),
        RunStatus::Succeeded => ("Done", Tone::Success),
        RunStatus::Quiet => ("Done, nothing to report", Tone::Neutral),
        RunStatus::Failed => ("Failed", Tone::Danger),
        RunStatus::Cancelled => ("Cancelled", Tone::Neutral),
        RunStatus::Skipped => ("Skipped", Tone::Neutral),
    }
}

/// What a workflow's checkpoint holds under a path. Its values belong to a user script, so only checked ones are shown.
pub fn checkpoint<'a>(run: &'a Run, path: &str) -> Option<&'a Value> {
    run.checkpoint.as_ref()?.pointer(path).filter(|value| !value.is_null())
}

/// Whether a run waits for a signal rather than for the user.
fn waits_for_signal(run: &Run) -> bool {
    run.status == RunStatus::Waiting && checkpoint(run, "/wait").is_some()
}

pub fn workflow_status(run: &Run) -> (&'static str, Tone) {
    if waits_for_signal(run) { ("Waiting for a signal", Tone::Info) } else { status_badge(run.status) }
}

pub fn delivery_badge(outcome: DeliveryOutcome) -> (&'static str, Tone) {
    match outcome {
        DeliveryOutcome::Accepted => ("Accepted", Tone::Success),
        DeliveryOutcome::Coalesced => ("Joined a pending run", Tone::Neutral),
        DeliveryOutcome::Filtered => ("Filtered out", Tone::Neutral),
        DeliveryOutcome::Duplicate => ("Duplicate", Tone::Neutral),
        DeliveryOutcome::BadSignature => ("Bad signature", Tone::Danger),
        DeliveryOutcome::RateLimited => ("Rate limited", Tone::Warning),
        DeliveryOutcome::Blocked => ("Not run", Tone::Warning),
    }
}

pub fn cause_label(cause: Cause) -> &'static str {
    match cause {
        Cause::Schedule => "Schedule",
        Cause::Manual => "Run now",
        Cause::Webhook => "Webhook",
        Cause::Opened => "New issue or pull request",
    }
}

/// The question a run waits on, if it still waits.
pub fn open_question(run: &Run) -> Option<&Question> {
    run.question.as_ref().filter(|question| run.status == RunStatus::Waiting && question.answered_at.is_none())
}

/// Runs the user has to act on: an open question, a pause, or a hold. Oldest first, as they were asked.
pub fn needs_you(runs: &[Run]) -> Vec<Run> {
    let mut runs: Vec<Run> = runs.iter().filter(|run| open_question(run).is_some() || matches!(run.status, RunStatus::Paused | RunStatus::Held)).cloned().collect();
    runs.sort_by_key(|run| run.question.as_ref().map_or(run.created_at, |question| question.asked_at));
    runs
}

/// One line under a run's title: why it waits, what went wrong, or when it ended.
pub fn run_detail(run: &Run, now: u64) -> String {
    if let Some(question) = open_question(run) {
        return question.title.clone();
    }
    if waits_for_signal(run) {
        let text = |path| checkpoint(run, path).and_then(Value::as_str);
        return match (text("/wait/channel"), text("/name")) {
            (Some(channel), _) => format!("Waiting for channel {channel}"),
            (None, Some(name)) => format!("Waiting for signal {name}"),
            (None, None) => "Waiting for a signal".into(),
        };
    }
    if let (RunStatus::Queued, Some(at)) = (run.status, run.retry_at) {
        // A step's own retries are counted in its checkpoint, the engine's in the run.
        let tries = checkpoint(run, "/retry/tries").and_then(|tries| tries.as_object()?.values().next()?.as_u64()).unwrap_or(0);
        let error = run.error.as_ref().map(|error| format!(". {error}")).unwrap_or_default();
        return format!("Attempt {} {}{error}", u64::from(run.attempts) + tries + 1, relative_time(at, now));
    }
    if let Some(said) = run.error.as_ref().or(run.reason.as_ref()).filter(|said| !said.is_empty()) {
        return said.clone();
    }
    match (run.status, run.started_at, run.ended_at) {
        (RunStatus::Queued, Some(_), _) => "Waits behind the session's turn".into(),
        (RunStatus::Queued, None, _) => "Waits to start".into(),
        (_, _, Some(ended)) => format!("Ended {}", relative_time(ended, now)),
        (_, Some(started), None) => format!("Started {}", relative_time(started, now)),
        _ => format!("Made {}", relative_time(run.created_at, now)),
    }
}

/// Where J, K and the arrows move the selection in a list of `count` rows; it stops at the ends.
pub fn move_selection(index: Option<usize>, key: &str, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let at = index.map(|index| index.min(last));
    match key {
        "j" | "down" => Some(at.map_or(0, |at| (at + 1).min(last))),
        "k" | "up" => Some(at.map_or(0, |at| at.saturating_sub(1))),
        "home" => Some(0),
        "end" => Some(last),
        _ => at,
    }
}

/// The choice a digit key picks: 1 for the first. None past the choices, and for a question the session answers.
pub fn choice_for_digit<'a>(question: &'a Question, key: &str) -> Option<&'a str> {
    question.field.as_ref()?;
    let at: usize = key.parse().ok().filter(|at| (1..=9).contains(at))?;
    question.choices.get(at - 1).map(|choice| choice.value.as_str())
}

/// A request the user can paste into a terminal to try the address. A signed task needs the sender's own signature.
pub fn curl_example(address: &WebhookAddress) -> Option<String> {
    let url = address.url.as_ref()?;
    Some(format!(r#"curl -X POST '{url}' -H 'Content-Type: application/json' -d '{{"hello":"world"}}'"#))
}

fn is_typescript(name: &str) -> bool {
    name.trim().to_lowercase().ends_with(".ts")
}

/// `review.js` from `Review`, `nightly-triage.js` from "Nightly triage": the file a new workflow is saved as.
pub fn workflow_file(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let stem = name.strip_suffix(".js").or(name.strip_suffix(".ts")).unwrap_or(&name);
    let mut slug = String::new();
    for char in stem.chars() {
        if char.is_ascii_alphanumeric() || "._-".contains(char) {
            slug.push(char);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches(['-', '.']);
    if slug.is_empty() { String::new() } else { format!("{slug}.{}", if is_typescript(&name) { "ts" } else { "js" }) }
}

/// A script the Agent CLI's Workflow tool runs as it is, to start a new definition from.
pub fn workflow_template(name: &str) -> String {
    let title = Some(name.trim()).filter(|name| !name.is_empty()).unwrap_or("workflow");
    let quoted = |text: &str| Value::from(text).to_string();
    if is_typescript(title) {
        let file = workflow_file(title);
        return format!(
            r#"const {{ workflow, title, step, ask, stop, agent }} = T3;

export default workflow(
  {},
  {{ version: 1, payload: Schema.Unknown }},
  Effect.fn(function* (input: unknown) {{
    yield* title({});
    const brief = yield* step("brief", {{ returns: Schema.String }}, Effect.succeed("Review " + JSON.stringify(input)));
    const answer = yield* ask("confirm", {{ title: brief, choices: ["Continue", "Stop"] }});
    if (Option.isNone(answer) || answer.value.choice === "Stop") return yield* stop("Cancelled");
    const result = yield* agent("review", {{ brief }});
    return result.value;
  }})
);
"#,
            quoted(file.strip_suffix(".ts").unwrap_or(&file)),
            quoted(&title[..title.len() - 3])
        );
    }
    format!(
        r#"export const meta = {{
  name: {},
  description: "What this workflow does, in one line",
  phases: [{{ title: "Work" }}],
}}

const result = await agent(`Do the work. Input: ${{JSON.stringify(args ?? null)}}`, {{ label: "work", phase: "Work" }})
return result
"#,
        quoted(title)
    )
}

pub fn folder_name(path: &str) -> &str {
    path.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(path)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_the_file_a_new_workflow_is_saved_as() {
        for (name, file) in [
            ("Nightly triage", "nightly-triage.js"),
            (" review.js ", "review.js"),
            (" Nightly triage.TS ", "nightly-triage.ts"),
            (".ts", ""),
            ("../../etc/passwd", "etc-passwd.js"),
            (".hidden", "hidden.js"),
            (" ./- ", ""),
        ] {
            assert_eq!(workflow_file(name), file, "{name}");
        }
    }
}
