//! What the automations keep and show: scheduled tasks, their runs, webhook deliveries and the settings. The window
//! reads these, and the phone page gets them as JSON; its `automations-ipc.ts` names the same fields.

use ade_core::workspace::plan::Pick;
use serde::{Deserialize, Serialize};

/// The shortest interval a task may repeat at.
pub const MIN_INTERVAL_MS: u64 = 60_000;
pub const MAX_FILTERS: usize = 16;
pub const MIN_COALESCE_SECONDS: u32 = 10;
pub const MAX_COALESCE_SECONDS: u32 = 3600;
pub const DEFAULT_COALESCE_SECONDS: u32 = 120;
pub const DEFAULT_SKIPPED_KEPT: u32 = 500;
pub const MAX_SKIPPED_KEPT: u32 = 10_000;

/// When a task runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    /// Every `every_ms`, counted from the last run.
    Interval { every_ms: u64 },
    /// At `time_of_day` (`HH:MM`) in the task's time zone, on `weekdays` (0 is Sunday); none means every day.
    FixedTime {
        time_of_day: String,
        #[serde(default)]
        weekdays: Vec<u8>,
    },
    /// Five cron fields in the task's time zone, as the Agent CLI's CronCreate takes them.
    Cron { cron: String },
    /// Once at `run_at`, in epoch milliseconds; a time that passed while the app was closed runs when it opens.
    Once { run_at: u64 },
    /// When an issue or a pull request is opened in `project`, for a workflow's script or a bot's routine.
    Opened { project: String, pull_requests: bool, labels: Vec<String>, query: String },
    /// When a pull request of `project` gets `on`. Only a bot's routine has it.
    PullRequest {
        project: String,
        #[serde(default)]
        labels: Vec<String>,
        #[serde(default)]
        query: String,
        on: PullRequestEvent,
    },
    /// When a thread of `project`, or any thread when that is empty, gets `on`. Only a bot's routine has it.
    Thread { project: String, on: ThreadEvent },
    /// On each request to the task's webhook address.
    Webhook {
        #[serde(default)]
        signature: Option<Signature>,
        /// A template such as `{{headers.x-github-delivery}}`: a request whose key was seen in the last 7 days is ignored.
        #[serde(default)]
        replay_key: Option<String>,
        /// Requests with the same key inside the window become one run with the latest request.
        #[serde(default)]
        coalesce_key: Option<String>,
        #[serde(default)]
        coalesce_window_seconds: Option<u32>,
        #[serde(default)]
        filters: Vec<Filter>,
    },
}

impl Trigger {
    pub fn is_webhook(&self) -> bool {
        matches!(self, Trigger::Webhook { .. })
    }

    /// Whether something the app watches starts it, and neither the clock nor a request.
    pub fn is_watch(&self) -> bool {
        matches!(self, Trigger::Opened { .. } | Trigger::PullRequest { .. } | Trigger::Thread { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestEvent {
    /// Once for each commit.
    ChecksFailed,
    /// Once for each commit.
    ChecksPassed,
    Merged,
    /// Without a merge.
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ThreadEvent {
    Finished,
    Failed,
    /// It asks the user something.
    NeedsYou,
}

/// An HMAC-SHA256 check of the raw body against a header. The secret is kept apart and never shown again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Signature {
    pub header: String,
    pub encoding: Encoding,
    /// Text before the digest, such as `sha256=`.
    #[serde(default)]
    pub prefix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Hex,
    Base64,
}

/// A condition on the request: `path` is `headers.x-github-event`, `body.action` or `query.ref`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Filter {
    pub path: String,
    pub op: FilterOp,
    /// One value for equals, not_equals and starts_with, one or more for is_one_of, none for exists.
    #[serde(default)]
    pub values: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Equals,
    NotEquals,
    StartsWith,
    IsOneOf,
    Exists,
}

/// Where a run goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ThreadMode {
    /// A new session each run.
    #[default]
    NewThread,
    /// One session, and each run continues its conversation.
    Continue,
    /// One session, and each run starts a fresh agent session in it.
    FreshSession,
}

/// How a run reaches a session that continues its conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    /// Waits for the running turn to end.
    #[default]
    Queue,
    /// Steers the running turn when the agent takes it, else waits; starts a turn when idle.
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Never,
    Queued,
    Running,
    Succeeded,
    Failed,
}

/// A scheduled task as `tasks.json` keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub enabled: bool,
    pub trigger: Trigger,
    /// The folder a new session starts in; empty for a session without a project.
    #[serde(default)]
    pub project: String,
    /// The agent's command line; empty for the default agent.
    #[serde(default)]
    pub command: Vec<String>,
    /// Where in `project` a new session works. None follows the project's own setting at each run.
    #[serde(default)]
    pub workspace: Option<Pick>,
    /// The model a new session starts with; empty for the agent's default.
    #[serde(default)]
    pub model: String,
    /// The reasoning level a new session starts with; empty for the agent's default.
    #[serde(default)]
    pub effort: String,
    /// The session the one-session modes prompt: chosen by the user, or made by the first run.
    #[serde(default)]
    pub thread: Option<String>,
    #[serde(default)]
    pub thread_mode: ThreadMode,
    #[serde(default)]
    pub send_mode: SendMode,
    /// The saved workflow's file the task runs; `prompt` is then the input its script gets as `args`.
    #[serde(default)]
    pub workflow: Option<String>,
    /// The most runs of this task at once; the rest wait in order. None for no limit.
    #[serde(default)]
    pub concurrency: Option<u32>,
    /// The IANA zone a fixed time or cron is read in; empty for this computer's.
    #[serde(default)]
    pub time_zone: String,
    /// The bot whose job a run becomes; empty for an ordinary session.
    #[serde(default)]
    pub bot: String,
    /// The import and the routine it was made from, as `import/routine`.
    #[serde(default)]
    pub source: String,
    /// Leave out a run that is more than 10 minutes late instead of starting it when the app opens.
    #[serde(default)]
    pub skip_missed: bool,
    /// The loosest permission mode of a session the task starts: the level of the agent that made it. Empty for no limit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[specta(skip)]
    pub max_mode: String,
    /// The user moved the next run here, once.
    #[serde(default)]
    pub postponed: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
    /// The time the schedule counts from: the last run, or when the task was made, resumed or its schedule changed.
    /// Written before a run starts, so a crash never runs it twice.
    #[serde(default)]
    pub anchor: u64,
    #[serde(default)]
    pub last_run_at: Option<u64>,
    #[serde(default)]
    pub last_status: TaskStatus,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub run_count: u64,
}

/// What the window sends to make or change a task.
#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct TaskDraft {
    /// None makes a task.
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub trigger: Trigger,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub workspace: Option<Pick>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub effort: String,
    #[serde(default)]
    pub thread: Option<String>,
    #[serde(default)]
    pub thread_mode: ThreadMode,
    #[serde(default)]
    pub send_mode: SendMode,
    #[serde(default)]
    pub workflow: Option<String>,
    #[serde(default)]
    pub concurrency: Option<u32>,
    /// The IANA zone a fixed time or cron is read in; empty for this computer's.
    #[serde(default)]
    pub time_zone: String,
    /// The bot whose job a run becomes; empty for an ordinary session.
    #[serde(default)]
    pub bot: String,
    /// The import and the routine it was made from, as `import/routine`.
    #[serde(default)]
    pub source: String,
    /// Leave out a run that is more than 10 minutes late instead of starting it when the app opens.
    #[serde(default)]
    pub skip_missed: bool,
    /// Whether the task is on. None keeps a saved one's switch and starts a new one on.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// The signature's secret, when the user typed one; None keeps the stored one.
    #[serde(default)]
    pub secret: Option<String>,
    /// The limit of a new task an agent makes. The window sends none, and a saved task keeps its own.
    #[serde(skip)]
    #[specta(skip)]
    pub max_mode: String,
}

/// A task with what the list shows beside it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct TaskView {
    #[serde(flatten)]
    pub task: Task,
    pub next_run_at: Option<u64>,
    /// Why the task cannot run whatever `enabled` says: webhooks or workflows are off.
    pub blocked: Option<String>,
    /// Only for a webhook task: whether a signature secret is stored.
    pub has_secret: bool,
    /// Runs of the task that have not ended.
    pub active_runs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Waits for its session's turn to end, for a place under the task's limit, or for a retry.
    Queued,
    /// Workflows are off: kept as it is until they are on again.
    Held,
    Running,
    /// A question waits for the user.
    Waiting,
    /// Stopped after a failure; Resume starts it again.
    Paused,
    Succeeded,
    /// Ended without a reply; its session was settled without an alert.
    Quiet,
    Failed,
    Cancelled,
    /// Did not start: a duplicate, or its time passed.
    Skipped,
}

impl RunStatus {
    pub fn ended(self) -> bool {
        matches!(self, RunStatus::Succeeded | RunStatus::Quiet | RunStatus::Failed | RunStatus::Cancelled | RunStatus::Skipped)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Schedule,
    Manual,
    Webhook,
    Opened,
    /// What a bot's routine watches happened.
    Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Choice {
    pub value: String,
    #[serde(default)]
    pub description: String,
    /// The answer needs a reason typed with it.
    #[serde(default)]
    pub require_reason: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// A question a run's session asked, as the session server reports it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Question {
    /// The session server's id of the request; the answer names it.
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub kind: Option<String>,
    /// The form field a choice answers, and the one a typed reason goes to. Without `field` the question is a form
    /// only its session can show.
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub reason_field: Option<String>,
    pub asked_at: u64,
    /// When a workflow stops waiting for an answer and goes on without one.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// What the workflow calls questions of this `kind`.
    #[serde(default)]
    pub kind_label: Option<String>,
    #[serde(default)]
    pub answered_at: Option<u64>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// One run of a task, in `runs.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Run {
    /// Completed TypeScript steps, the source revision, and the next suspended operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(skip)]
    pub checkpoint: Option<serde_json::Value>,
    pub id: String,
    pub task: String,
    /// The task's title when it ran, kept after the task is gone.
    pub title: String,
    /// The workflow's file, for a workflow run.
    #[serde(default)]
    pub workflow: Option<String>,
    pub cause: Cause,
    pub status: RunStatus,
    /// The folder and agent a new session starts with, as the task had them when the run was made.
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub workspace: Option<Pick>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub effort: String,
    /// The bot whose job the run is; the job has the run's id.
    #[serde(default)]
    pub bot: String,
    #[serde(default)]
    pub session: Option<String>,
    /// The prompt the session gets. For a webhook the request's values are already framed as untrusted.
    pub prompt: String,
    pub created_at: u64,
    #[serde(default)]
    pub started_at: Option<u64>,
    #[serde(default)]
    pub ended_at: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
    /// Starts that failed so far.
    #[serde(default)]
    pub attempts: u32,
    /// When a failed start is tried again.
    #[serde(default)]
    pub retry_at: Option<u64>,
    /// A start with a key already used returns that run instead.
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub question: Option<Question>,
    /// Why the user cancelled it.
    #[serde(default)]
    pub reason: Option<String>,
    /// The webhook delivery that caused it.
    #[serde(default)]
    pub delivery: Option<String>,
    /// The thread whose event caused it, which the bot may read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[specta(skip)]
    pub about: String,
    /// The task's limit when the run was made.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[specta(skip)]
    pub max_mode: String,
    /// Its input or a signal came from a run that a webhook or a tracker item started.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(skip)]
    pub untrusted: bool,
}

impl Run {
    pub fn is_untrusted(&self) -> bool {
        self.untrusted || matches!(self.cause, Cause::Webhook | Cause::Opened | Cause::Event)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryOutcome {
    Accepted,
    /// Held for its coalesce window; `Accepted` once the window's run starts.
    Coalesced,
    Filtered,
    Duplicate,
    BadSignature,
    RateLimited,
    /// The task is paused, or webhooks are off.
    Blocked,
}

/// One request a webhook task received, as the Deliveries list keeps it: credentials are redacted and a long body cut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Delivery {
    pub id: String,
    pub task: String,
    pub at: u64,
    pub outcome: DeliveryOutcome,
    /// What the outcome was about: the filter that failed, the header that was missing.
    #[serde(default)]
    pub detail: String,
    pub method: String,
    /// The query, with credentials redacted.
    #[serde(default)]
    pub query: String,
    /// The headers as `name: value` lines, with credentials redacted.
    #[serde(default)]
    pub headers: Vec<String>,
    pub body: String,
    /// The body was longer than what is kept.
    #[serde(default)]
    pub truncated: bool,
    /// The prompt as the session got it, when a run started.
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub run: Option<String>,
}

/// What `settings.json` under the automations folder keeps. Everything that reaches further than this app is off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Settings {
    /// Listen for webhook requests, on this computer's loopback address only.
    #[serde(default)]
    pub webhooks: bool,
    /// The loopback port, kept so the addresses stay the same; 0 until the first start.
    #[serde(default)]
    pub port: u16,
    /// Labs: workflows.
    #[serde(default)]
    pub workflows: bool,
    #[serde(default = "skipped_kept")]
    pub skipped_runs_kept: u32,
}

fn skipped_kept() -> u32 {
    DEFAULT_SKIPPED_KEPT
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { webhooks: false, port: 0, workflows: false, skipped_runs_kept: DEFAULT_SKIPPED_KEPT }
    }
}

/// A change to the settings; None leaves a field as it is.
#[derive(Clone, Debug, Default, Deserialize, specta::Type)]
pub struct SettingsPatch {
    #[serde(default)]
    pub webhooks: Option<bool>,
    #[serde(default)]
    pub workflows: Option<bool>,
    #[serde(default)]
    pub skipped_runs_kept: Option<u32>,
}

/// Whether the webhook listener runs, and where.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ListenerView {
    pub running: bool,
    /// `http://127.0.0.1:<port>`, when it runs.
    pub origin: Option<String>,
    pub error: Option<String>,
}

/// A run the calendar shows before it starts.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Upcoming {
    pub task: String,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct View {
    /// Why the policy keeps webhook tasks off, naming who set it; null when it does not.
    pub webhook_denial: Option<String>,
    pub tasks: Vec<TaskView>,
    pub settings: Settings,
    pub listener: ListenerView,
    /// This computer's offset from UTC now, in minutes, for the times of fixed schedules.
    pub utc_offset_minutes: i32,
    /// Changes with every write, so a page knows its copy is old.
    pub revision: u64,
}

/// A webhook task's address. Whoever has it can start the task, so it is shown only on ask.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct WebhookAddress {
    pub path: String,
    /// None while the listener is off.
    pub url: Option<String>,
    pub has_secret: bool,
}

/// A saved workflow script.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Definition {
    pub file: String,
    /// From the script's `meta`; empty when it has none that reads.
    pub name: String,
    pub description: String,
    pub phases: Vec<String>,
    /// Why the script cannot run: its `meta` block does not read.
    pub problem: Option<String>,
    /// The text's SHA-256, which a save names so it never overwrites an edit made elsewhere.
    pub hash: String,
    pub modified: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct DefinitionText {
    pub definition: Definition,
    pub text: String,
}
