use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, TryLockError};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub mod condense;
pub mod context;
pub mod edit_hooks;
pub mod hooks;
pub mod lineage;
pub mod lsp;
pub mod modes;
pub mod peers;
pub mod permissions;
pub mod prompt;
pub mod search;
pub mod skill_usage;
pub mod snapshots;
pub mod subagent;
pub mod usage;
pub mod workflow;

mod agent_tools;
pub mod agents;
pub(crate) mod answer_files;
mod code;
mod compaction;
pub(crate) mod memory;
mod rewind;
mod session;
mod tool_run;

pub use rewind::{FileChange, RestoredFiles, RewindPoint, rewind_points};
pub use session::{Session, SessionInfo};

use crate::api::models::Model;
use crate::api::{self, Client, Delta, Usage};
use crate::process::now_ms;
use crate::settings::Settings;
use crate::tailnet;
use crate::tools;
use crate::tools::ask::{self, Answer, Question};
use crate::tools::bg::{self, Terminals};
use crate::tools::conflicts;
use crate::tools::goal::{AfterTurn, Goal, Status as GoalStatus};
use crate::tools::guard;
use crate::tools::hashline::Anchors;
use crate::tools::plan::{self, Plan};
use crate::tools::rtk::Rtk;
use crate::tools::todo::Todos;
use permissions::{Decision, Grants, Mode, Request, Step, Verdict};
use snapshots::Snapshots;
pub(crate) use snapshots::store_name;
use subagent::{Launch, Runs};

/// The result of a tool call or wait that Esc stopped.
pub const ABORTED: &str = "Operation aborted";
/// How the ids of the user's own `!cmd` calls start.
pub const USER_BASH: &str = "user-bash-";
/// The refused input stays in the context, so "continue" or any retry is refused again.
const REFUSED: &str = "Stopped: the model refused this request, and every retry will refuse too while it stays in the context. Rewind (Esc Esc) to before the message that caused it, or start a new session. A screenshot of the model's own reasoning is a known cause.";
/// What the agent reports while it works; the TUI renders these, print mode writes them to stdout.
pub enum Event {
    Text(String),
    Thinking(String),
    Notice(String),
    /// An edit hook's command finished; `failure` holds its output when it failed.
    EditHook {
        label: String,
        failure: Option<String>,
    },
    /// A foreground subagent finished; the TUI draws its status line from the run.
    SubagentDone(Arc<subagent::Run>),
    ToolStart {
        id: String,
        name: String,
        input: Value,
    },
    /// What a long call is doing now, such as Video's `transcribing 2:10 / 14:32`.
    ToolProgress {
        id: String,
        text: String,
    },
    ToolEnd {
        id: String,
        output: String,
        is_error: bool,
        wrote: Option<Value>,
    },
    Steered(String),
    /// A subagent's SendMessage, which the parent reads from the headless JSONL and routes.
    Outbox {
        to: String,
        text: String,
    },
    /// Only the typing window may offer a move. No machine, path or authority comes from the model.
    RequestHandoff,
    /// PushNotification: a desktop notification the model asked for.
    Push(String),
    /// A page the Page tool published, for the terminal that typed to open in its browser.
    OpenPage(String),
    /// Finished background work handed to the model.
    FollowUp {
        source: String,
        text: String,
    },
    TurnEnd {
        usage: Usage,
        context_tokens: u64,
        /// Anthropic's names whatever the provider: `end_turn`, `tool_use`, `max_tokens`, `refusal`, `aborted`.
        stop_reason: String,
    },
    Compacted {
        summary: String,
    },
    SessionStarted {
        id: String,
        path: Option<String>,
    },
    /// The session moved to a new session started in `cwd`.
    Moved {
        id: String,
        path: Option<String>,
        cwd: PathBuf,
    },
    /// The session's `project｜topic` name, saved to `session_info`.
    Titled(String),
    /// Ask mode: the agent waits for one Decision on `reply`. `call` is the tool call asking, None for an edit hook's command.
    Permission {
        call: Option<String>,
        request: Request,
        reply: Sender<Decision>,
    },
    /// Auto mode: what the reviewer decided about the call whose row came just before.
    Reviewed {
        allowed: bool,
        reason: String,
        request: Request,
    },
    /// One answer slot per question, plus the blocks the answers name. No slots at all means declined.
    Ask {
        questions: Vec<Question>,
        /// Only AskUserQuestion accepts attachments. A plan transition uses the same form without them.
        files: Option<answer_files::Target>,
        reply: Sender<(Vec<Option<Answer>>, Vec<Value>)>,
    },
}

/// Messages typed mid-turn with their pasted images, read after each tool batch.
/// The optional connection id lets an attached window withdraw only its own pending input.
/// Terminal prompts and process input have no window owner.
pub type PendingInput = (String, Vec<Value>, Option<u64>);
pub type Steering = Arc<Mutex<Vec<PendingInput>>>;
pub type BetweenRequests = Box<dyn FnMut(&mut Agent) + Send>;

/// Work that finished in the background; it reaches the model after the current tool batch or turn, or starts a turn when idle.
pub struct FollowUp {
    /// What produced it, e.g. a terminal id; bg_status on that id withdraws it.
    pub source: String,
    pub text: String,
}

#[derive(Clone)]
pub struct WorktreeSession {
    original_cwd: PathBuf,
    /// None for a worktree entered by `path`, which ExitWorktree never removes.
    created: Option<crate::worktree::Created>,
}

pub struct Agent {
    pub client: Client,
    pub model: String,
    pub effort: String,
    /// Streamed text goes to stdout (--print, ACP), where a retried reply would print twice, so a cut-off reply fails instead.
    pub text_to_stdout: bool,
    pub system: String,
    /// The ponytail and caveman section, sent after `system` and rebuilt when /settings changes them.
    pub modes: String,
    pub tools: Value,
    pub cwd: PathBuf,
    /// `settings.trusted_projects`, with --trust's root: their `.agents` files load and their edit hooks run.
    pub trusted_projects: Vec<String>,
    pub anchors: Anchors,
    pub rtk: Rtk,
    /// Output of `!cmd` shell escapes, sent ahead of the next prompt.
    pub shell_context: Vec<String>,
    /// Image blocks pasted into the prompt, sent with the next prompt.
    pub images: Vec<Value>,
    /// What the user typed, before the client expanded files and context into the next prompt.
    pub prompt_display: Option<PromptDisplay>,
    /// The current prompt sources shared with /memory, without the contents of the files.
    pub instructions: Arc<Mutex<prompt::Instructions>>,
    /// Nested instructions already delivered by a read or a deferred edit.
    pub nested_instructions: HashSet<PathBuf>,
    /// Set by EnterWorktree until ExitWorktree; only this process knows it, so a resumed session has none.
    pub worktree_session: Option<WorktreeSession>,
    /// Directories outside `cwd` that belong to the task: --add-dir and /workspace.
    pub extra_dirs: Vec<PathBuf>,
    /// The computer the user's terminal is on, when it is not this one: `serve::USER_DEVICE`.
    pub user_device: Option<String>,
    pub history: History,
    pub session: Session,
    pub sessions_dir: PathBuf,
    pub context_window: u64,
    /// What the provider takes, input plus output: the catalog's window, lowered by a limit a "too long" error named.
    /// `context_window` can be a smaller /context-window budget for compaction, which should not cut the output.
    provider_window: u64,
    pub max_tokens: u64,
    /// `small_model` from settings, else the provider's cheapest: titles and Video descriptions.
    pub cheap_model: String,
    /// Auto-mode reviews: `reviewer_model` from settings, else `cheap_model`.
    pub reviewer_model: String,
    /// ImageGenerate's model, the `image_model` setting; empty lets `Client::generate_image` pick.
    image_model: String,
    /// One of `SPEEDS`; anything but "standard" goes out as the request's `speed`, which `api` maps per provider.
    pub speed: String,
    /// One of `CYBER_ACCESS`; `api` sends it only where the model's list offers it.
    pub cyber_access: String,
    pub cache_ttl: String,
    pub auto_compact: bool,
    pub reserve_tokens: u64,
    pub keep_recent_tokens: u64,
    pub last_context_tokens: u64,
    /// The `condense` setting: old tool results are cleared.
    pub condense: bool,
    /// The newest tool use whose result is cleared, with every clearable one before it.
    pub cleared_through: Option<String>,
    /// When the last main-model reply came; the prompt cache expires `cache_ttl` after it.
    last_reply_at: Option<Instant>,
    /// The `last_reply_at` that idle compaction already took (or a resume skipped), so it runs once per reply.
    idle_compacted_for: Option<Instant>,
    /// The `precompute_compaction` setting: the summary starts in the background before compaction is due.
    precompute_compaction: bool,
    precompute: Option<compaction::Precompute>,
    pending_title: Option<PendingTitle>,
    pub usage: Usage,
    pub turns: u64,
    pub tool_calls: u64,
    /// What the Anthropic API holds of this conversation, so a turn that only appends to it sends just the new messages.
    message_thread: api::MessageThread,
    /// Set from the UI thread to stop the stream and kill a running bash command.
    pub abort: Arc<AtomicBool>,
    /// Set by Ctrl+B in the TUI to detach a running foreground command or subagent to the background.
    pub background_request: Arc<AtomicBool>,
    /// Runs before each model request of a turn, so the TUI's commands and settings do not wait for the turn to end.
    pub between_requests: Option<BetweenRequests>,
    /// Messages typed while the agent works; delivered with the next tool results.
    pub steering: Steering,
    /// Blocks the running call returns after its text: AskUserQuestion's pasted images, or Video's frames and the speech between them.
    result_blocks: Vec<Value>,
    /// What PostToolUse hooks said to the model and no tool result has carried yet.
    hook_context: Vec<String>,
    /// The worker waits for a command and holds nothing that a stop would lose. The TUI reads it before a stop.
    pub at_rest: Arc<AtomicBool>,
    /// The process is about to end: its inbox takes no message that nobody would read.
    pub stopping: Arc<AtomicBool>,
    /// Late results of async calls that finished while idle, sent ahead of the next prompt.
    late_results: Vec<Value>,
    /// Files the tool calls of the prompt in progress edited, for the edit hooks at its end.
    edited: Vec<PathBuf>,
    /// The `code_mode` setting: the Code tool is offered.
    code_mode: bool,
    context_source: crate::settings::ContextSource,
    memory_mode: bool,
    memory_notes: String,
    /// The indexes in `memory_notes`, shared with /status; None until they are read.
    pub memory_indexes: Arc<Mutex<Option<Vec<memory::Index>>>>,
    /// A Code script is making the call in progress, so its Bash commands run as written.
    in_script: bool,
    /// The auto-mode reviewer allowed the Code script now running, so its calls skip the reviewer.
    script_reviewed: bool,
    /// Time spent at permission prompts and AskUserQuestion; a Code script's time limit leaves it out.
    waited_on_user: Duration,
    /// The Page tool's server, started by its first call.
    pages: Option<tools::page::Pages>,
    /// Shared with the UI so a mode change applies to the next tool call.
    pub permission_mode: Arc<Mutex<Mode>>,
    /// Shared with the TUI, which grants a call the auto-mode reviewer denied.
    pub grants: Arc<Mutex<Grants>>,
    /// `settings.permissions`: a deny rule refuses a call in every mode.
    pub permission_rules: permissions::Rules,
    pub before_tool: Vec<crate::settings::ToolHook>,
    pub hooks: Value,
    pub sandbox: tools::sandbox::Config,
    /// Shared with the UI, which shows it and lets the user edit it in /todos.
    pub todos: Arc<Mutex<Todos>>,
    /// Shared with the UI for the footer and /goal pause, which must work mid-turn.
    pub goal: Arc<Mutex<Option<Goal>>>,
    /// The last `REVIEW_REQUESTS` texts the user typed, oldest first; the auto-mode reviewer judges calls against them.
    user_requests: Vec<String>,
    /// The text of the turn in progress when a peer, background command or scheduled task started it, not the user.
    follow_up: Option<String>,
    /// Shared with the UI, which opens the plan menu after the turn that completed the plan.
    pub plan: Arc<Mutex<Plan>>,
    pub follow_ups: Arc<Mutex<Vec<FollowUp>>>,
    pub crons: Arc<Mutex<tools::cron::Crons>>,
    /// The last turn yielded to a timer. An active goal must not immediately start another turn.
    yielded_to_wakeup: bool,
    /// Shared with the UI for /tasks and the running count above the editor.
    pub terminals: Arc<Mutex<Terminals>>,
    /// Shared with the UI for /tasks.
    pub subagents: Arc<Mutex<Runs>>,
    /// Shared with the UI for /workflows and the task panel.
    pub workflows: Arc<Mutex<Vec<Arc<workflow::Workflow>>>>,
    /// The parent session's id when this agent is a subagent.
    pub parent: Option<String>,
    /// Interactive sessions listen for cross-session messages here.
    pub inbox: Option<peers::Inbox>,
    /// The address of the session that started this one with StartSession: it gets each answer and each wait for the user.
    pub started_by: Option<String>,
    /// delegate_task started this one: it ends when idle, where a StartSession session stays loaded (ADR 0004).
    pub delegated: bool,
    /// The last report did not reach the session that started this one, which the user has been told.
    orchestrator_missed: bool,
    /// The id this process began with. The sessions it starts report to it, so /clear and /handoff do not lose them.
    pub first_session: String,
    /// The session's `project｜topic` name, shown to other sessions by ListAgents.
    pub title: String,
    /// The run each subagent label reached in SendMessage, so a newer run reusing the label is not messaged by mistake.
    pub addressed: HashMap<String, String>,
    pub subagent_concurrency: usize,
    pub subagent_effort: String,
    /// --tools: the only tools offered, MCP and plugin tools included.
    pub only_tools: Option<Vec<String>>,
    /// Default for a subagent call without `model`; empty means `model`.
    pub subagent_model: String,
    /// Stored web_search and fetch_content responses for get_search_content.
    web: Arc<tools::web::Web>,
    pending_searches: Vec<search::Pending>,
    pub searches: search::Budget,
    pub spent: Spent,
    /// False in print mode: tools that need the user fail instead of waiting.
    pub interactive: bool,
    /// Someone answers `Event::Ask`: the TUI, or an editor with form elicitation. AskUserQuestion and EnterPlanMode need it.
    pub asks: bool,
    /// An ACP editor's terminal, where foreground Bash runs; background runs stay in `terminals`.
    pub editor_terminal: Option<Arc<dyn tools::EditorTerminal>>,
    /// pi's agent dir, for rebuilding the system prompt after /worktree.
    pub agent_dir: PathBuf,
    pub home: PathBuf,
    /// Shared with the UI for the footer and /plugins.
    pub plugins: crate::plugins::Plugins,
    /// Shared with the UI for /mcp.
    pub mcp: crate::mcp::Mcp,
    /// None outside a git repo and in print mode; then a rewind leaves files alone.
    pub snapshots: Option<Snapshots>,
    pub lsp: lsp::Lsp,
}

/// Work tree snapshots around one tool call made while message `at` was the latest.
/// Other sessions' edits outside the call never land here.
/// The changed paths are asked from git when needed: one build can change 80k files.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub at: usize,
    pub before: String,
    pub after: String,
    /// The project's HEAD before the call; None before its first commit and in entries saved without it.
    pub head: Option<String>,
}

/// One file an edit tool wrote that the work tree snapshots leave out: outside the work tree, or ignored.
/// The blob ids are None when the file did not exist.
#[derive(Clone, Debug, PartialEq)]
pub struct FileCheckpoint {
    pub at: usize,
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What the provider sees in place of `messages[..cut]`. The messages stay, so a rewind can go back past the summary.
#[derive(Clone, Debug, PartialEq)]
pub struct Compaction {
    pub cut: usize,
    pub summary: String,
}

/// The conversation a session file replays to: what `History::apply` builds from its entries.
#[derive(Default, Debug, PartialEq)]
pub struct History {
    pub messages: Vec<Value>,
    /// Optional local presentation data is indexed separately from the messages sent to providers.
    prompt_displays: HashMap<usize, PromptDisplay>,
    /// Text block indices for user input inserted in an existing turn, including alongside tool results.
    steering: HashMap<usize, Vec<usize>>,
    /// Marks from tool_time entries belong to the following result message. Preserve execution
    /// order for several edits inside one Code script. They never enter a model request.
    writes: HashMap<usize, Vec<Value>>,
    /// Files changed by this session's own tool calls, oldest first.
    pub checkpoints: Vec<Checkpoint>,
    pub file_checkpoints: Vec<FileCheckpoint>,
    pub compactions: Vec<Compaction>,
    /// The summary that took the place of the messages from this index on; the prompt recorded there carries it.
    tail_summary: Option<(usize, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptDisplay {
    pub text: String,
    pub attachments: Vec<String>,
}

impl PromptDisplay {
    fn label(&self) -> &str {
        if self.text.trim().is_empty() { self.names().next().unwrap_or("Attachment") } else { &self.text }
    }

    /// The attachments without their place in ADE's store.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.attachments.iter().map(|source| source.rsplit('/').next().unwrap_or(source))
    }

    /// `blobs/<folder>/<name>` of a file in ADE's store: ADE finds it by that, and the folder is a random id.
    pub fn stored(source: &str) -> Option<String> {
        let name = Self::filename(source)?;
        let mut folders = source.split(['?', '#']).next()?.rsplit(['/', '\\']).skip(1);
        let folder = folders.next()?;
        (folders.next() == Some("blobs")).then(|| format!("blobs/{folder}/{name}"))
    }

    /// Only a filename can travel to another computer, never its original path or URI parameters.
    pub fn filename(source: &str) -> Option<String> {
        let name = source.split(['?', '#']).next()?.rsplit(['/', '\\']).next()?;
        if matches!(name, "" | "." | "..") || name.chars().any(char::is_control) {
            return None;
        }
        Some(name.chars().take(255).collect())
    }
}

impl History {
    /// A replay omits embedded file bodies and any context the window prepended for the model.
    /// Older sessions have no display data and borrow their original messages.
    pub fn display_messages(&self) -> std::borrow::Cow<'_, [Value]> {
        if self.prompt_displays.is_empty() && self.steering.is_empty() && self.writes.is_empty() {
            return std::borrow::Cow::Borrowed(&self.messages);
        }
        std::borrow::Cow::Owned(self.messages.iter().enumerate().map(|(index, message)| self.display(index, message).unwrap_or_else(|| message.clone())).collect())
    }

    /// Also used by a resume, which already owns a copy for the transcript.
    pub fn apply_displays(&self, messages: &mut [Value]) {
        for (index, message) in messages.iter_mut().enumerate() {
            if let Some(display) = self.display(index, message) {
                *message = display;
            }
        }
    }

    fn display(&self, index: usize, message: &Value) -> Option<Value> {
        if let Some(display) = self.prompt_displays.get(&index) {
            return Some(json!({"role":"user","content":[{"type":"text","text":display.text}],"attachments":display.attachments}));
        }
        let writes = self.writes.get(&index);
        let steering = self.steering.get(&index);
        if steering.is_none() && writes.is_none() {
            return None;
        }
        let mut displayed = message.clone();
        if let Some(indices) = steering {
            let texts: Vec<_> = indices.iter().filter_map(|&i| message["content"][i]["text"].as_str()).collect();
            displayed["steered"] = json!(texts);
        }
        if let Some(writes) = writes {
            displayed["writes"] = json!(writes);
        }
        Some(displayed)
    }

    /// What the next prompt must tell the model about a tail replaced by a summary; None once a prompt told it.
    fn waiting_summary(&self) -> Option<String> {
        let (_, summary) = self.tail_summary.as_ref().filter(|(at, _)| *at == self.messages.len())?;
        Some(format!("The conversation from here on was replaced by this summary:\n\n<summary>\n{summary}\n</summary>"))
    }

    pub fn window_prompts(&self) -> Vec<RewindPoint> {
        rewind_points(&self.display_messages()).into_iter().filter(|point| !self.steering.contains_key(&point.at)).collect()
    }

    /// Applies entries affecting the conversation and its presentation. Other types are left to the caller.
    fn apply(&mut self, mut entry: Value) -> Result<(), String> {
        let kind = entry["type"].as_str().unwrap_or_default().to_string();
        let missing = |field: &str| format!("{kind} without {field}");
        match kind.as_str() {
            "message" => {
                if entry["message"]["role"] == "user"
                    && let Some(text) = entry["display"]["text"].as_str()
                {
                    let attachments = entry["display"]["attachments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter_map(|source| PromptDisplay::stored(source).or_else(|| PromptDisplay::filename(source)))
                        .collect();
                    self.prompt_displays.insert(self.messages.len(), PromptDisplay { text: text.to_string(), attachments });
                } else if entry["message"]["role"] == "user"
                    && let Some(indices) = entry["steered"].as_array()
                {
                    self.steering.insert(self.messages.len(), indices.iter().filter_map(Value::as_u64).filter_map(|n| n.try_into().ok()).collect());
                }
                self.messages.push(entry["message"].take());
            }
            "tool_time" => {
                if entry["id"].is_string() && crate::tools::hashline::valid_write_mark(&entry["wrote"]) {
                    let mut write = json!({"id":entry["id"],"name":entry["name"]});
                    write["wrote"] = entry["wrote"].take();
                    self.writes.entry(self.messages.len()).or_default().push(write);
                }
            }
            "rewind" => {
                let index = saved_index(&entry, "index", "to", &self.compactions).ok_or_else(|| missing("index"))?;
                self.messages.truncate(index);
                self.prompt_displays.retain(|at, _| *at < index);
                self.steering.retain(|at, _| *at < index);
                self.writes.retain(|at, _| *at < index);
                self.checkpoints.retain(|checkpoint| checkpoint.at < index);
                self.file_checkpoints.retain(|checkpoint| checkpoint.at < index);
                self.compactions.retain(|compaction| compaction.cut <= index);
                // Going back only to the summary's place keeps it: the messages before it still need it.
                match entry["summary"].as_str() {
                    Some(summary) => self.tail_summary = Some((index, summary.into())),
                    None => _ = self.tail_summary.take_if(|(at, _)| *at > index),
                }
            }
            "tool_checkpoint" => {
                let text = |field: &str| entry[field].as_str().map(String::from).ok_or_else(|| missing(field));
                let at = saved_index(&entry, "index", "at", &self.compactions).ok_or_else(|| missing("index"))?;
                self.checkpoints.push(Checkpoint { at, before: text("before")?, after: text("after")?, head: entry["head"].as_str().map(String::from) });
            }
            "file_checkpoint" => {
                let at = saved_index(&entry, "index", "at", &self.compactions).ok_or_else(|| missing("index"))?;
                let path = entry["path"].as_str().map(PathBuf::from).ok_or_else(|| missing("path"))?;
                let blob = |field: &str| entry[field].as_str().map(String::from);
                self.file_checkpoints.push(FileCheckpoint { at, path, before: blob("before"), after: blob("after") });
            }
            "checkpoints_reset" => {
                self.checkpoints.clear();
                self.file_checkpoints.clear();
            }
            "compaction" => {
                let cut = saved_index(&entry, "cut", "first_kept", &self.compactions).ok_or_else(|| missing("cut"))?;
                let summary = entry["summary"].as_str().ok_or_else(|| missing("summary"))?;
                // Two processes appending to one session file interleave their messages, so the cut can point past them.
                if cut > self.messages.len() {
                    return Err(format!("compaction keeps from message {cut} of {}", self.messages.len()));
                }
                self.compactions.push(Compaction { cut, summary: summary.to_string() });
            }
            _ => {}
        }
        Ok(())
    }
}

/// A manual rename must win even if the first prompt is still being named in the background.
struct PendingTitle {
    session: String,
    publish: Arc<Mutex<bool>>,
    job: JoinHandle<Result<String, String>>,
}

/// What a saved session restores besides its id.
#[derive(Default)]
pub struct Saved {
    name: String,
    nested_sources: Vec<(usize, prompt::Source)>,
    pub history: History,
    pub todos: Todos,
    pub goal: Option<Goal>,
    pub plan: Plan,
    pub spent: Spent,
    /// Provider to the account id that served the session's last reply, so a resume keeps the same account.
    pub accounts: HashMap<String, String>,
    pub extra_dirs: Vec<PathBuf>,
    pub config: Option<SessionConfig>,
    /// The hash of the journal this was read from; empty for a new session and a copy.
    pub journal: String,
    /// When the last reply came, in ms since the epoch: a resume within `cache_ttl` finds the prompt cache warm.
    pub last_reply_ms: Option<u64>,
}

/// What an opened session brings besides its state: messages for the transcript, the accounts that served it and the
/// config an editor last saved for it.
pub struct Opened {
    pub messages: Vec<Value>,
    pub accounts: HashMap<String, String>,
    pub config: Option<SessionConfig>,
}

/// The mode, model and effort an editor picked for one session over ACP, which leaves settings.json as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionConfig {
    pub mode: Mode,
    pub model: String,
    pub effort: String,
}

/// Time and tokens of the user's commands, saved per command so the footer total survives a resume.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Spent {
    pub input: u64,
    pub output: u64,
    pub time: Duration,
}

impl Spent {
    pub fn add(&mut self, other: Spent) {
        self.input += other.input;
        self.output += other.output;
        self.time += other.time;
    }

    fn entry(&self) -> Value {
        json!({"type": "spent", "timestamp": crate::process::now_ms(), "input": self.input, "output": self.output, "ms": self.time.as_millis() as u64})
    }

    fn from_entry(entry: &Value) -> Spent {
        let number = |key: &str| entry[key].as_u64().unwrap_or_default();
        Spent { input: number("input"), output: number("output"), time: Duration::from_millis(number("ms")) }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.mcp.stop_connecting();
    }
}

impl Agent {
    /// The agent before plugins, MCP servers and the session's history are loaded into it.
    pub fn new(client: Client, settings: &Settings, home: PathBuf, cwd: PathBuf, session: Session, sessions_dir: PathBuf, parent: Option<String>) -> Agent {
        let agent_dir = home.join(".agents");
        let mut instructions = prompt::Instructions::default();
        Agent {
            client,
            text_to_stdout: false,
            system: instructions.build(&agent_dir, &cwd, settings),
            instructions: Arc::new(Mutex::new(instructions)),
            trusted_projects: settings.trusted_projects.clone(),
            modes: modes::prompt(&home, &settings.ponytail, &settings.caveman, &settings.output_style),
            // agent.load fills it, with the session's swarm prompt.
            tools: Value::Null,
            anchors: Anchors::new(&session.id),
            rtk: if settings.rtk { Rtk::ON } else { Rtk::OFF },
            nested_instructions: HashSet::new(),
            worktree_session: None,
            extra_dirs: Vec::new(),
            user_device: std::env::var(crate::serve::USER_DEVICE).ok(),
            shell_context: Vec::new(),
            images: Vec::new(),
            prompt_display: None,
            model: settings.model.clone(),
            effort: settings.thinking.clone(),
            // settle_model fills these once the model lists arrive.
            context_window: 0,
            provider_window: 0,
            max_tokens: 0,
            cheap_model: String::new(),
            reviewer_model: String::new(),
            image_model: String::new(),
            speed: settings.speed.clone(),
            cyber_access: settings.cyber_access.clone(),
            cache_ttl: settings.cache_ttl.clone(),
            auto_compact: settings.auto_compact,
            reserve_tokens: settings.reserve_tokens,
            keep_recent_tokens: settings.keep_recent_tokens,
            last_context_tokens: 0,
            condense: settings.condense,
            cleared_through: None,
            last_reply_at: None,
            idle_compacted_for: None,
            precompute_compaction: settings.precompute_compaction,
            precompute: None,
            pending_title: None,
            usage: Usage::default(),
            turns: 0,
            tool_calls: 0,
            message_thread: api::MessageThread::default(),
            abort: Arc::default(),
            background_request: Arc::default(),
            between_requests: None,
            steering: Arc::new(Mutex::new(Vec::new())),
            result_blocks: Vec::new(),
            hook_context: Vec::new(),
            at_rest: Arc::default(),
            stopping: Arc::default(),
            late_results: Vec::new(),
            edited: Vec::new(),
            code_mode: settings.code_mode,
            context_source: settings.context_source,
            memory_mode: settings.memory_mode,
            memory_notes: String::new(),
            memory_indexes: Arc::default(),
            in_script: false,
            script_reviewed: false,
            waited_on_user: Duration::ZERO,
            pages: None,
            permission_mode: Arc::new(Mutex::new(settings.permission_mode)),
            grants: Arc::default(),
            permission_rules: settings.permissions.clone(),
            before_tool: settings.before_tool.clone(),
            hooks: settings.hooks.clone(),
            sandbox: settings.sandbox.clone(),
            todos: Arc::default(),
            goal: Arc::default(),
            user_requests: Vec::new(),
            follow_up: None,
            plan: Arc::default(),
            follow_ups: Arc::default(),
            crons: Arc::default(),
            yielded_to_wakeup: false,
            terminals: Arc::default(),
            searches: search::Budget::new(&home, &session.id, parent.is_some()),
            web: Arc::new(tools::web::Web::new(&home, tools::web::store_dir())),
            pending_searches: Vec::new(),
            subagents: {
                let mut runs = Runs::default();
                runs.max_running = settings.max_subagents;
                Arc::new(Mutex::new(runs))
            },
            workflows: Arc::default(),
            parent,
            inbox: None,
            started_by: None,
            delegated: false,
            orchestrator_missed: false,
            first_session: session.id.clone(),
            title: String::new(),
            addressed: HashMap::new(),
            subagent_concurrency: settings.subagent_concurrency,
            subagent_effort: settings.subagent_effort.clone(),
            subagent_model: settings.subagent_model.clone(),
            only_tools: None,
            spent: Spent::default(),
            interactive: false,
            asks: false,
            editor_terminal: None,
            plugins: crate::plugins::Plugins::new(&home),
            mcp: crate::mcp::Mcp::new(&home, &cwd),
            snapshots: None,
            lsp: lsp::Lsp::new(settings.lsp.clone()),
            agent_dir,
            home,
            cwd,
            history: History::default(),
            session,
            sessions_dir,
        }
    }

    /// Whether only this process has something that the session still needs.
    pub fn holds_state(&self) -> bool {
        self.worktree_session.is_some() || self.pages.is_some() || self.naming() || !self.shell_context.is_empty() || !self.late_results.is_empty() || !self.hook_context.is_empty()
    }

    /// Runs a `!cmd` the user typed, without asking; with `keep`, pi's "Ran `cmd`" block goes into the next prompt.
    /// shortcut: output kept before a /new, /resume or quit without a prompt is dropped; save it to the session if that matters.
    pub fn run_bash(&mut self, command: &str, keep: bool, emit: &mut dyn FnMut(Event)) {
        let id = format!("{USER_BASH}{}", now_ms());
        let input = json!({"command": command});
        emit(Event::ToolStart { id: id.clone(), name: "Bash".into(), input: input.clone() });
        let (output, is_error) = match tools::cd_target(command) {
            Some(dir) => match self.cd(dir, emit) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            },
            None => tools::run("Bash", &input, &self.cwd, &mut self.anchors, &Rtk::OFF, &self.abort),
        };
        if keep {
            self.shell_context.push(format!("Ran `{command}`\n```\n{}\n```", output.trim_end()));
        }
        emit(Event::ToolEnd { id, output, is_error, wrote: None });
    }

    fn record_usage(&mut self, usage: Usage) {
        self.usage.add(usage);
        if let Some(goal) = self.goal.lock().unwrap().as_mut().filter(|g| g.status == GoalStatus::Active) {
            // Cache reads are left out: they re-read context an earlier request already paid for.
            goal.tokens_used += usage.input + usage.cache_write + usage.output;
        }
    }

    /// Runs the model and its tool calls until it ends the turn; returns the last assistant text.
    /// Leaves the abort flag to the caller, so a cancel that came while the caller set up this turn still stops it.
    pub fn prompt(&mut self, text: &str, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if !self.interactive && self.parent.is_none() {
            self.searches.switch(format!("turn-{}", api::oauth::random_hex(12)));
        }
        self.turn(text, true, emit)
    }

    /// `typed` is false for a prompt the agent wrote itself, as a goal continuation is.
    fn turn(&mut self, text: &str, typed: bool, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        self.yielded_to_wakeup = false;
        let mut prompt = self.plugin_input(text, emit).inspect_err(|error| self.report_to_orchestrator(&format!("The turn failed: {error}"), emit))?;
        if typed && !prompt.is_empty() {
            let cfg = self.hook_config();
            if cfg.has_active("UserPromptSubmit") {
                let payload = json!({
                    "session_id": self.session.id,
                    "prompt": prompt,
                });
                let outcome = cfg.run("UserPromptSubmit", None, &payload, &self.cwd);
                if let Some(reason) = outcome.blocked {
                    self.report_to_orchestrator(&format!("The turn failed: {reason}"), emit);
                    return Err(reason);
                }
                if !outcome.additional_context.is_empty() {
                    prompt.push_str("\n\n");
                    prompt.push_str(&outcome.additional_context.join("\n"));
                }
            }
        }
        if typed && self.follow_up.is_none() {
            // Only the user's own words may authorize a tool call. Neither attached context nor
            // a plugin's rewrite should change the request seen by the reviewer or on replay.
            if self.interactive && self.prompt_display.is_none() && prompt != text {
                self.prompt_display = Some(PromptDisplay { text: text.into(), attachments: Vec::new() });
            }
            self.user_requests.push(self.prompt_display.as_ref().map_or(text, |display| display.text.as_str()).to_string());
            let extra = self.user_requests.len().saturating_sub(permissions::REVIEW_REQUESTS);
            self.user_requests.drain(..extra);
        }
        let result = self.answer_prompt(&prompt, typed, emit);
        let stop_event = if self.parent.is_some() { "SubagentStop" } else { "Stop" };
        let cfg = self.hook_config();
        if cfg.has_active(stop_event) {
            let payload = json!({
                "session_id": self.session.id,
                "stop_hook_active": true,
                "error": result.as_ref().err(),
            });
            let outcome = cfg.run(stop_event, None, &payload, &self.cwd);
            if let Some(reason) = outcome.blocked {
                emit(Event::Notice(format!("{stop_event} hook: {reason}")));
            }
        }
        if let Some(title) = self.finished_title() {
            emit(Event::Titled(title));
        }
        self.describe_to_peers(false);
        if let Some(inbox) = &self.inbox {
            inbox.went_idle(&self.session.id, &self.cwd);
        }
        match &result {
            Ok(answer) if answer.trim().is_empty() => self.report_to_orchestrator("The turn ended without a text answer.", emit),
            Ok(answer) => self.report_to_orchestrator(answer, emit),
            Err(error) => self.report_to_orchestrator(&format!("The turn failed: {error}"), emit),
        }
        self.plugins.event(json!({"type": "prompt_end", "error": result.as_ref().err(), "context": self.plugin_context()}));
        result
    }

    /// Every exit returns to `turn`, which marks the session idle and reports to its orchestrator.
    fn answer_prompt(&mut self, text: &str, typed: bool, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        self.describe_to_peers(true);
        // A session started with --title keeps that name; `load` empties it for the sessions after it.
        if self.interactive && self.history.messages.is_empty() && self.title.is_empty() {
            self.start_naming(text);
        }
        self.end_lost_calls()?;
        self.record_prompt(text, typed)?;
        let turns_before = self.turns;
        let result = self.run_turns(emit);
        // Never deliver an interrupted turn's results to a later prompt.
        self.pending_searches.clear();
        if let Err(error) = &result {
            if self.turns == turns_before {
                // No reply means the API refused this prompt (e.g. a 400 on its image); resending it would fail again.
                self.rewind(self.history.messages.len() - 1).map_err(|e| format!("{error}; {e}"))?;
            } else {
                self.answer_unpaired_calls(error).map_err(|e| format!("{error}; {e}"))?;
            }
        }
        result
    }

    fn record_prompt(&mut self, text: &str, typed: bool) -> Result<(), String> {
        let mut content = std::mem::take(&mut self.late_results);
        content.extend(self.history.waiting_summary().map(|text| json!({"type": "text", "text": text})));
        content.extend(self.shell_context.drain(..).map(|text| json!({"type": "text", "text": text})));
        let todos = self.todos.lock().unwrap();
        let changed = (!todos.user_notes.is_empty()).then_some(todos);
        if let Some(todos) = &changed {
            content.push(json!({"type": "text", "text": todos.user_notes.join("\n")}));
        }
        if !content.is_empty() && typed && self.follow_up.is_none() && self.interactive && self.prompt_display.is_none() {
            self.prompt_display = Some(PromptDisplay { text: text.into(), attachments: Vec::new() });
        }
        content.extend(image_blocks(std::mem::take(&mut self.images)));
        // A turn that only hands the model late results has no text of its own.
        if !text.is_empty() {
            content.push(json!({"type": "text", "text": text}));
        }
        // Keep this outside the provider's message. Session readers that predate display metadata
        // still read the complete prompt, and the model receives no client-only fields.
        let mut entry = json!({"type":"message","message":{"role":"user","content":content}});
        if let Some(display) = self.prompt_display.take() {
            entry["display"] = json!({"text":display.text,"attachments":display.attachments});
        } else if !typed && !text.is_empty() {
            // A goal continues inside this turn. Its text was already sent as Event::Steered.
            entry["steered"] = json!([content.len() - 1]);
        }
        if let Some(mut todos) = changed {
            // Hold the list only for the paired append so a concurrent edit cannot be lost.
            let notes = std::mem::take(&mut todos.user_notes);
            if let Err(error) = self.session.append_after(&entry, Some(&todos.entry())) {
                todos.user_notes = notes;
                return Err(error);
            }
        } else {
            self.session.append(&entry)?;
        }
        self.history.apply(entry)
    }

    /// A turn that failed between a reply's tool calls and their results leaves calls the API requires answers to,
    /// so every later prompt would get a 400. Answering them with the error keeps the files the calls changed.
    fn answer_unpaired_calls(&mut self, error: &str) -> Result<(), String> {
        let Some(last) = self.history.messages.last().filter(|message| message["role"] == "assistant") else { return Ok(()) };
        let results: Vec<Value> = last["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|block| block["type"] == "tool_use")
            .map(|call| json!({"type": "tool_result", "tool_use_id": call["id"], "content": format!("Interrupted: {error}"), "is_error": true}))
            .collect();
        if results.is_empty() {
            return Ok(());
        }
        self.push(json!({"role": "user", "content": results}))
    }

    /// Ends each async call no terminal will report on, as one that ran when the agent quit: the model would wait for it forever.
    fn end_lost_calls(&mut self) -> Result<(), String> {
        let mut lost = Vec::new();
        for id in open_calls(&self.history.messages) {
            // Status before the queue: a terminal queues its report before it reads as exited.
            let terminal = self.terminals.lock().unwrap().list.iter().find(|terminal| terminal.call.as_deref() == Some(id.as_str())).cloned();
            let running = terminal.as_ref().is_some_and(|terminal| terminal.status() == bg::Status::Running);
            let queued = terminal.is_some_and(|terminal| self.follow_ups.lock().unwrap().iter().any(|follow_up| follow_up.source == terminal.id));
            if !running && !queued && !self.async_search(&id) && !self.late_results.iter().any(|result| result["tool_use_id"] == id.as_str()) {
                let text = "This tool call was stopped before it finished. Its outcome is unknown.";
                lost.push(json!({"type": "tool_result", "tool_use_id": id, "content": text, "status": "failed"}));
            }
        }
        if lost.is_empty() {
            return Ok(());
        }
        self.push(json!({"role": "user", "content": lost}))
    }

    /// The prompt as the plugins let it through. A block on the session's account moves the session to the next
    /// account and asks the plugins again; each account is tried once.
    fn plugin_input(&self, text: &str, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let mut tried = Vec::new();
        loop {
            let context = self.plugin_context();
            let block = match self.plugins.input(text, &context) {
                Ok(text) => return Ok(text),
                Err(block) => block,
            };
            tried.push(context["accountName"].clone());
            let Some(until) = block.account_until else { return Err(block.reason) };
            if !self.client.switch_account_until(&self.model, until) {
                return Err(block.reason);
            }
            let next = self.plugin_context()["accountName"].clone();
            if tried.contains(&next) {
                return Err(block.reason);
            }
            emit(Event::Notice(format!("Switched to {}: {}", next.as_str().unwrap_or_default(), block.reason)));
            self.plugins.event(json!({"type": "account_change", "context": self.plugin_context()}));
        }
    }

    /// Sent with every plugin message; see plugins/README.md.
    pub fn plugin_context(&self) -> Value {
        Self::plugin_context_for(&self.client, &self.model, &self.cwd, &self.session.id)
    }

    pub(crate) fn plugin_context_for(client: &Client, model: &str, cwd: &Path, session: &str) -> Value {
        // None when every model list failed at startup.
        let catalog = client.catalog();
        let provider = catalog.iter().find(|m| m.id == model).map(|m| m.provider.as_str());
        let (account_name, account_id) = provider.and_then(|provider| client.account(provider)).unzip();
        let usage = provider.zip(account_name.as_deref()).and_then(|(provider, name)| client.account_usage(provider, name));
        json!({
            "provider": provider,
            "model": model,
            "accountId": account_id.flatten(),
            "accountName": account_name,
            "accountUsage": usage.map(|u| json!({"fiveHourPct": u.five_hour, "sevenDayPct": u.seven_day})),
            "cwd": cwd,
            "sessionId": session,
        })
    }

    fn run_turns(&mut self, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        self.edited.clear();
        let mut fix_rounds = 0;
        let mut compacted_for_size = false;
        loop {
            if let Some(mut work) = self.between_requests.take() {
                work(self);
                self.between_requests = Some(work);
            }
            if self.auto_compact && self.last_context_tokens > self.context_window.saturating_sub(self.reserve_tokens) {
                self.compact_in_turn(emit)?;
            }
            self.refresh_memory(emit);
            let messages = self.provider_view();
            let (system, tools) = self.system_and_tools();
            let cwd_section = self.cwd_section();
            let input = context::estimate(&format!("{system}{cwd_section}"), &tools, &messages);
            let max_tokens = context::output_tokens(self.max_tokens, self.provider_window, input);
            let mut request = api::request(&self.model, max_tokens, &self.effort, &self.cache_ttl, &system, &cwd_section, &tools, &messages);
            if self.speed != "standard" {
                request["speed"] = json!(self.speed);
            }
            if !self.cyber_access.is_empty() {
                request["cyber_access"] = json!(self.cyber_access);
            }
            let mut cleared_through = None;
            if let Some(edits) = self.advance_clearing(&messages) {
                request["context_management"] = edits;
                cleared_through = self.cleared_through.clone();
            }
            let sent = self.client.send_in_thread(&request, &mut self.message_thread, &self.abort, self.text_to_stdout, &mut |delta| match delta {
                Delta::Text(text) => emit(Event::Text(text.to_string())),
                Delta::Thinking(text) => emit(Event::Thinking(text.to_string())),
                Delta::Notice(text) => emit(Event::Notice(text.to_string())),
                // shortcut: accept edits and auto ask too, as agy's and muse's paths and commands skip the agent's own checks; map them to their modes if that asks too often.
                Delta::Permission(_, reply) if *self.permission_mode.lock().unwrap() == Mode::FullAccess => _ = reply.send(Decision::Allow),
                Delta::Permission(request, reply) => emit(Event::Permission { call: None, request, reply }),
            });
            let mut reply = match sent {
                Ok(reply) => reply,
                // Images fill the size limit long before the token limit that auto-compact watches.
                Err(error) if error.starts_with(api::TOO_LARGE) => {
                    if self.auto_compact && !compacted_for_size && self.compact_in_turn(emit)? {
                        compacted_for_size = true;
                        continue;
                    }
                    return Err(format!("{error} The conversation is too large to send: /compact it, or /rewind to before the last images."));
                }
                Err(error) => {
                    // Each retry needs a strictly lower limit, so a provider repeating the same one ends the turn.
                    let Some(limit) = context::limit_in_error(&error).filter(|&limit| limit < self.provider_window) else { return Err(error) };
                    self.provider_window = limit;
                    self.context_window = self.context_window.min(limit);
                    emit(Event::Notice(format!("{} takes at most {} tokens of context; retrying within that.", self.model, limit)));
                    continue;
                }
            };
            compacted_for_size = false;
            drop_reminders(&mut reply.message);
            self.turns += 1;
            self.record_usage(reply.usage);
            let mut entry = usage::reply_entry(&reply, now_ms());
            // The cut moved when this differs from the previous record's: cache misses are measured against it.
            if let Some(id) = cleared_through {
                entry["cleared_through"] = json!(id);
            }
            self.session.append(&entry)?;
            self.last_context_tokens = reply.context_tokens;
            self.last_reply_at = Some(Instant::now());
            emit(Event::TurnEnd { usage: reply.usage, context_tokens: reply.context_tokens, stop_reason: reply.stop_reason.clone() });
            if let Some(title) = self.finished_title() {
                emit(Event::Titled(title));
                self.describe_to_peers(true);
            }
            let aborted = reply.stop_reason == "aborted";
            if aborted {
                keep_finished_text(&mut reply.message);
            }
            let calls: Vec<Value> = reply.message["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use").cloned().collect();
            let answer = text_of(&reply.message);
            if reply.message["content"].as_array().is_some_and(|c| !c.is_empty()) {
                self.push(reply.message)?;
            }
            // After a final reply only the TUI starts it: a one-shot run would exit before the summary is used.
            if !calls.is_empty() || self.interactive {
                self.start_precompute();
            }
            if aborted {
                emit(Event::Notice(ABORTED.into()));
                return Ok(answer);
            }
            if calls.is_empty() {
                if reply.stop_reason == "refusal" {
                    emit(Event::Notice(REFUSED.into()));
                    return Ok(answer);
                }
                if reply.stop_reason == "max_tokens" {
                    emit(Event::Notice("Stopped: max_tokens".into()));
                    return Ok(answer);
                }
                // Only wait once the model has no independent work left.
                while !self.pending_searches.is_empty() && !self.search_ready() && self.follow_ups.lock().unwrap().is_empty() && self.steering.lock().unwrap().is_empty() {
                    if self.abort.load(Ordering::Relaxed) {
                        emit(Event::Notice(ABORTED.into()));
                        return Ok(answer);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                let mut queued = Vec::new();
                self.collect_searches(&mut queued, emit)?;
                let indices = self.append_queued(&mut queued, emit);
                if queued.is_empty() {
                    if self.edits_need_a_fix(&mut fix_rounds, emit)? {
                        continue;
                    }
                    return Ok(answer);
                }
                self.record(json!({"type":"message","message":{"role":"user","content":queued},"steered":indices}))?;
                continue;
            }
            for bad in &reply.bad_tool_inputs {
                self.session.append(&json!({"type": "bad_tool_input", "id": bad.id, "error": bad.error, "raw": bad.raw}))?;
            }
            let mut results = Vec::new();
            let alone = calls.len() == 1;
            let mut scheduled = false;
            self.instructions.lock().unwrap().begin_batch();
            for call in calls {
                let id = call["id"].as_str().unwrap_or_default();
                let name = call["name"].as_str().unwrap_or_default();
                if name == "wait" {
                    results.extend(self.answer_wait(id, &call["input"], alone, emit)?);
                    continue;
                }
                let bad_input = reply.bad_tool_inputs.iter().find(|bad| bad.id == id).map(|bad| bad.error.as_str());
                let (content, _, is_error) = self.run_call(id, name, &call["input"], bad_input, emit)?;
                scheduled |= !is_error && name == "ScheduleWakeup";
                // The API refuses `is_error` beside `status`, even when false.
                let running = !is_error && (self.async_search(id) || self.terminals.lock().unwrap().list.iter().any(|terminal| terminal.call.as_deref() == Some(id)));
                results.push(if running {
                    json!({"type": "tool_result", "tool_use_id": id, "content": content, "status": "running"})
                } else {
                    json!({"type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error})
                });
            }
            // An aborted turn leaves steering queued, so the idle TUI sends it as the next turn.
            let stopped = self.abort.load(Ordering::Relaxed);
            let had = results.len();
            if !stopped {
                self.collect_searches(&mut results, emit)?;
            }
            let collected = results.len() > had;
            let queued = self.push_tool_results(results, stopped, emit)?;
            // Do not swallow steering, a concurrent result or a timer that already fired during this batch.
            if scheduled && !stopped && !queued && !collected && self.pending_searches.is_empty() && self.crons.lock().unwrap().has_wakeup() {
                // The turn the wakeup starts forgets these edits, so their hooks run now.
                if self.edits_need_a_fix(&mut fix_rounds, emit)? {
                    continue;
                }
                self.yielded_to_wakeup = true;
                return Ok(answer);
            }
            if stopped {
                emit(Event::Notice(ABORTED.into()));
                return Ok(answer);
            }
        }
    }

    /// Runs the edit hooks at the end of a turn; true once their failures are in the history for the model to fix.
    fn edits_need_a_fix(&mut self, fix_rounds: &mut usize, emit: &mut dyn FnMut(Event)) -> Result<bool, String> {
        // Every file edited this prompt, so a fix round that leaves a failing file alone still sees it fail.
        let failures = self.run_edit_hooks(self.edited.clone(), emit);
        if failures.is_empty() || self.abort.load(Ordering::Relaxed) {
            return Ok(false);
        }
        *fix_rounds += 1;
        let (message, retry) = edit_hooks::report(&failures, *fix_rounds);
        if !retry {
            emit(Event::Notice(message.lines().next().unwrap_or_default().into()));
            return Ok(false);
        }
        self.push(json!({"role": "user", "content": [{"type": "text", "text": message}]}))?;
        Ok(true)
    }

    /// Steering and finished background work, taken after each tool batch and at turn end.
    fn take_queued(&mut self, emit: &mut dyn FnMut(Event)) -> Vec<Value> {
        let mut blocks = Vec::new();
        self.append_queued(&mut blocks, emit);
        blocks
    }

    /// Return the text block indices, so a replay can distinguish steering from background reports
    /// without copying the user's text into the session file twice or adding fields to provider messages.
    fn append_queued(&mut self, results: &mut Vec<Value>, emit: &mut dyn FnMut(Event)) -> Vec<usize> {
        let follow_ups = std::mem::take(&mut *self.follow_ups.lock().unwrap());
        let mut blocks = Vec::new();
        // A late tool result must precede any text, including steering.
        let mut late_results = Vec::new();
        for FollowUp { source, text } in follow_ups {
            let call = self.terminals.lock().unwrap().find(&source).ok().and_then(|terminal| terminal.call.clone());
            match call {
                Some(call) => late_results.push(json!({"type": "tool_result", "tool_use_id": call, "content": text})),
                None => blocks.push(json!({"type": "text", "text": text})),
            }
            emit(Event::FollowUp { source, text });
        }
        // Haiku 5.5 disregards a late result more often beside the user's text, so that text waits for the next reply.
        let hold_typed = !late_results.is_empty() && self.model.contains("haiku-5-5");
        let steering = if hold_typed { Vec::new() } else { std::mem::take(&mut *self.steering.lock().unwrap()) };
        results.extend(late_results);
        let mut indices = Vec::new();
        for (text, images, _) in steering {
            emit(Event::Steered(text.clone()));
            results.extend(image_blocks(images));
            indices.push(results.len());
            results.push(json!({"type": "text", "text": text}));
        }
        results.extend(blocks);
        indices
    }

    /// Work whose result has yet to reach the model. Follow-ups are read last: a run queues its own while it flips to done.
    pub fn has_background_work(&self) -> bool {
        !self.pending_searches.is_empty()
            || self.workflows.lock().unwrap().iter().any(|run| run.is_running())
            || self.subagents.lock().unwrap().list.iter().any(|run| run.background.load(Ordering::Relaxed) && run.is_running())
            || !self.follow_ups.lock().unwrap().is_empty()
    }

    /// Starts a turn from queued follow-ups while idle; Ok("") when another turn already took them.
    pub fn run_follow_ups(&mut self, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let mut texts = Vec::new();
        let mut reports = Vec::new();
        for block in self.take_queued(emit) {
            if block["type"] == "tool_result" {
                reports.push(block["content"].as_str().unwrap_or_default().to_string());
                self.late_results.push(block);
            } else if is_image_path(&block) {
                self.images.push(block);
            } else if let Some(text) = block["text"].as_str() {
                texts.push(text.to_string());
            } else {
                self.images.push(block);
            }
        }
        if texts.is_empty() && reports.is_empty() {
            return Ok(String::new());
        }
        self.follow_up = Some([reports, texts.clone()].concat().join("\n\n"));
        let result = self.pursue(&texts.join("\n\n"), emit);
        self.follow_up = None;
        result
    }

    pub fn describe_to_peers(&self, busy: bool) {
        if let Some(inbox) = &self.inbox {
            let public_title = self.session.path.as_ref().map(|_| self.title.as_str());
            inbox.describe(&self.session.id, &self.first_session, public_title, &self.cwd, busy, self.started_by.as_deref());
        }
    }

    /// Returns whether there was anything old enough to summarize.
    fn compact_in_turn(&mut self, emit: &mut dyn FnMut(Event)) -> Result<bool, String> {
        emit(Event::Notice("Compacting context...".into()));
        let Some(summary) = self.compact(None)? else { return Ok(false) };
        emit(Event::Compacted { summary });
        Ok(true)
    }

    fn push_tool_results(&mut self, mut results: Vec<Value>, stopped: bool, emit: &mut dyn FnMut(Event)) -> Result<bool, String> {
        let count = results.len();
        let indices = if stopped { Vec::new() } else { self.append_queued(&mut results, emit) };
        let queued = results.len() > count;
        let mut entry = json!({"type":"message","message":{"role":"user","content":results}});
        if !indices.is_empty() {
            entry["steered"] = json!(indices);
        }
        let mut trace = self.instructions.lock().unwrap();
        let added = trace.finish_batch().to_vec();
        let notices: Vec<_> = added.iter().filter_map(prompt::Source::skipped_notice).collect();
        if !added.is_empty() {
            entry["instruction_sources"] = Value::Array(added.iter().map(prompt::Source::entry).collect());
            trace.deliver(self.history.messages.len(), &added);
            trace.keep_latest_sources();
        }
        drop(trace);
        for notice in notices {
            emit(Event::Notice(notice));
        }
        self.record(entry)?;
        Ok(queued)
    }

    fn push(&mut self, message: Value) -> Result<(), String> {
        self.record(json!({"type": "message", "message": message}))
    }

    /// Saves `entry` to the session file, then applies it to `history`, so memory matches what a resume rebuilds.
    fn record(&mut self, mut entry: Value) -> Result<(), String> {
        if let Some(message) = entry.get_mut("message") {
            crate::image::fit_history(std::slice::from_mut(message));
        }
        self.session.append(&entry)?;
        self.history.apply(entry)
    }

    pub fn hook_config(&self) -> hooks::HookConfig {
        hooks::HookConfig::load(&self.home, &self.cwd, prompt::is_trusted(&self.trusted_projects, &self.cwd), &self.hooks)
    }

    /// Applies settings changed in /settings; `model` is the catalog entry for `settings.model`, `cheap_model` the `small_model` setting or its provider's cheapest.
    pub(crate) fn apply(&mut self, settings: &Settings, model: &Model, cheap_model: &str) {
        self.trusted_projects = settings.trusted_projects.clone();
        self.permission_rules = settings.permissions.clone();
        self.before_tool = settings.before_tool.clone();
        self.hooks = settings.hooks.clone();
        self.sandbox = settings.sandbox.clone();
        self.model = settings.model.clone();
        self.effort = settings.thinking.clone();
        self.speed = settings.speed.clone();
        self.cyber_access = settings.cyber_access.clone();
        self.cache_ttl = settings.cache_ttl.clone();
        self.size(settings, model, cheap_model);
        self.image_model = settings.image_model.clone();
        self.auto_compact = settings.auto_compact;
        self.precompute_compaction = settings.precompute_compaction;
        self.reserve_tokens = settings.reserve_tokens;
        self.keep_recent_tokens = settings.keep_recent_tokens;
        self.condense = settings.condense;
        self.subagent_concurrency = settings.subagent_concurrency;
        self.subagents.lock().unwrap().max_running = settings.max_subagents;
        self.subagent_effort = settings.subagent_effort.clone();
        self.subagent_model = settings.subagent_model.clone();
        self.code_mode = settings.code_mode;
        self.reload_instructions(settings);
        self.memory_mode = settings.memory_mode;
        self.tools = self.tool_schemas();
        self.rtk = if settings.rtk { Rtk::ON } else { Rtk::OFF };
        self.modes = modes::prompt(&self.home, &settings.ponytail, &settings.caveman, &settings.output_style);
    }

    fn size(&mut self, settings: &Settings, model: &Model, cheap_model: &str) {
        self.context_window = settings.context_window(model);
        self.provider_window = model.context_window;
        self.max_tokens = model.max_tokens;
        self.cheap_model = cheap_model.to_string();
        self.reviewer_model = reviewer_model(settings, cheap_model);
    }

    pub fn reload_instructions(&mut self, settings: &Settings) {
        let mut trace = self.instructions.lock().unwrap();
        let source_changed = self.context_source != settings.context_source || trace.external_imports != settings.imports_external(&self.cwd);
        let changed = trace.invalidate_nested(source_changed, settings);
        if changed {
            self.nested_instructions.clear();
        }
        self.context_source = settings.context_source;
        self.system = trace.build(&self.agent_dir, &self.cwd, settings);
        drop(trace);
        if changed {
            self.forget_memory();
        }
    }

    /// Applies `settings` except the permission mode, whose owner writes it: a late write here could undo a newer, stricter one.
    /// Swaps a model no account lists for one an account lists, then for OpenRouter's public list.
    /// Returns the notice for a swapped model.
    pub fn settle_model(&mut self, settings: &mut Settings) -> Result<Option<String>, String> {
        let Some((model, cheap_model)) = settled_models(settings, &self.client.catalog()) else {
            return Err("No provider listed any model.".into());
        };
        let notice = (model.id != settings.model).then(|| format!("{} is not on any account's model list; using {}.", settings.model, model.id));
        settings.model = model.id.clone();
        self.apply(settings, &model, &cheap_model);
        Ok(notice)
    }

    /// `settle_model` for a catalog that arrived in a running session. While the model is still listed only its sizes
    /// change: a full apply rereads AGENTS.md, and an edited one would cost the prompt cache.
    pub fn resettle_model(&mut self, settings: &mut Settings) -> Result<Option<String>, String> {
        settings.model.clone_from(&self.model);
        let Some((model, cheap_model)) = settled_models(settings, &self.client.catalog()).filter(|(model, _)| model.id == self.model) else {
            return self.settle_model(settings);
        };
        self.size(settings, &model, &cheap_model);
        Ok(None)
    }

    /// Offers only `names`; an error names one no built-in, plugin or MCP tool has.
    pub fn limit_tools(&mut self, names: &[String]) -> Result<(), String> {
        let shell = crate::process::Shell::active();
        let names: Vec<String> = names.iter().map(|name| shell.own(name).to_string()).collect();
        self.only_tools = None;
        let (_, offered) = self.system_and_tools();
        let offered = offered.as_array().expect("tool schemas are an array");
        if let Some(unknown) = names.iter().find(|name| !offered.iter().any(|tool| tool["name"] == name.as_str())) {
            return Err(format!("--tools: no tool is named {unknown}."));
        }
        self.only_tools = Some(names);
        Ok(())
    }

    /// The system prompt and tool schemas the next request sends, with modes, plugin tools and plan mode applied.
    fn system_and_tools(&self) -> (String, Value) {
        let mut system = if self.modes.is_empty() { self.system.clone() } else { format!("{}\n\n{}", self.system, self.modes) };
        // Only the TUI draws these blocks; elsewhere they would show as raw JSON.
        if self.interactive {
            system = format!("{system}\n\n{}", prompt::UI_BLOCKS);
        }
        let mut tools = self.tools.clone();
        let list = tools.as_array_mut().expect("tool schemas are an array");
        list.extend(self.plugins.tools());
        list.extend(self.mcp.tools());
        if *self.plan.lock().unwrap() != Plan::Off {
            system = format!("{system}\n\n{}", crate::process::Shell::active().named(plan::PROMPT));
            list.push(plan::tool());
        }
        // A one-shot run (-p, --headless, acp, a child) has no UI to notify or schedule in, and asks only through an editor: these tools only fail there.
        if !self.interactive {
            list.retain(|tool| !tools::facts(tool["name"].as_str().unwrap_or_default()).is_some_and(|facts| facts.needs_ui));
        }
        if !self.asks {
            list.retain(|tool| tool["name"] != "AskUserQuestion" && tool["name"] != "EnterPlanMode");
        }
        // One generation: a session that StartSession started starts none itself.
        if self.started_by.is_some() {
            list.retain(|tool| tool["name"] != "StartSession" && tool["name"] != "delegate_task");
        }
        if self.session.path.is_none() || self.started_by.is_some() {
            list.retain(|tool| tool["name"] != "RequestHandoff");
        }
        // A private session (--no-session) leaves nothing behind, so it neither writes nor reads Home Screen widgets.
        if self.session.path.is_none() {
            list.retain(|tool| !tools::widgets::NAMES.contains(&tool["name"].as_str().unwrap_or_default()));
        }
        // prompt::system_prompt lists the skills under this tag; with none, Skill has nothing to load.
        if !self.system.contains("<skills>\n") {
            list.retain(|tool| tool["name"] != "Skill");
        }
        if let Some(only) = &self.only_tools {
            list.retain(|tool| only.iter().any(|name| tool["name"] == name.as_str()));
        }
        // Every request of an async-tools model carries it: one with a running or late result is a 400 without it.
        if self.client.async_tools(&self.model) {
            list.push(api::wait_tool());
        }
        (system, tools)
    }

    fn cwd_section(&self) -> String {
        let rex = prompt::rex_section(|name| std::env::var(name).ok());
        let mut section = format!("{}{rex}", prompt::cwd_section(&self.cwd, &self.extra_dirs, self.user_device.as_deref()));
        if self.memory_mode {
            section.push_str(&memory::Directories::new(&self.home, &self.cwd).instructions(self.context_source));
        }
        section
    }

    /// The last request's context tokens split across `context::PARTS`, and the system prompt's part across its sources.
    pub fn context_split(&self) -> (context::PerPart, Vec<(String, u64)>) {
        let (system, tools) = self.system_and_tools();
        let system = format!("{system}{}", self.cwd_section());
        let split = context::split(&system, &tools, &self.provider_view(), self.last_context_tokens);
        (split, context::instructions(&system, split[0]))
    }

    /// Set after a resume or rewind, so auto-compact runs before a first request that would not fit.
    fn estimate_context_tokens(&mut self) {
        let (system, tools) = self.system_and_tools();
        let system = format!("{system}{}", self.cwd_section());
        self.last_context_tokens = context::estimate(&system, &tools, &self.provider_view());
    }

    fn tool_schemas(&self) -> Value {
        tools::schemas(
            &subagent::swarm_prompt(&self.agent_dir, &self.cwd, prompt::is_trusted(&self.trusted_projects, &self.cwd), &self.subagent_effort),
            self.client.generates_images(),
            self.code_mode,
        )
    }

    fn provider_view(&self) -> Vec<Value> {
        let mut messages = answer_missing_results(self.compacted());
        // Keep disk contents at user level and out of the saved conversation.
        if self.memory_mode && !self.memory_notes.is_empty() {
            messages.insert(0, json!({"role": "user", "content": [{"type": "text", "text": format!("Saved memory notes for reference:{}", self.memory_notes)}]}));
        }
        settle_late_results(messages)
    }

    pub fn summary(&self, answer: &str) -> Value {
        json!({
            "session_id": self.session.id,
            "model": self.model,
            "turns": self.turns,
            "tool_calls": self.tool_calls,
            "usage": {
                "input_tokens": self.usage.input,
                "output_tokens": self.usage.output,
                "cache_read_input_tokens": self.usage.cache_read,
                "cache_creation_input_tokens": self.usage.cache_write,
            },
            "final_output": answer,
        })
    }
}

/// The API rejects a whole request when any tool call lacks a result in the next message, so one call cut off
/// mid-run (the process quit or crashed before its result was saved) would make every later prompt a 400.
/// A tool search the model asked for after a client tool call ends the reply unrun, with no result to answer it, so it goes.
fn answer_missing_results(mut messages: Vec<Value>) -> Vec<Value> {
    let mut index = 0;
    while index < messages.len() {
        if let Some(content) = messages[index]["content"].as_array_mut() {
            let answered: Vec<Value> = content.iter().map(|b| b["tool_use_id"].clone()).collect();
            content.retain(|b| b["type"] != "server_tool_use" || answered.contains(&b["id"]));
        }
        let calls: Vec<Value> = match messages[index]["role"].as_str() {
            Some("assistant") => messages[index]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use").map(|b| b["id"].clone()).collect(),
            _ => Vec::new(),
        };
        index += 1;
        if calls.is_empty() {
            continue;
        }
        if messages.get(index).is_none_or(|next| next["role"] != "user") {
            messages.insert(index, json!({"role": "user", "content": []}));
        }
        let next = &mut messages[index]["content"];
        if let Some(text) = next.as_str() {
            *next = json!([{"type": "text", "text": text}]);
        }
        let content = next.as_array_mut().expect("user content is a string or an array");
        let missing: Vec<Value> = calls
            .into_iter()
            .filter(|id| !content.iter().any(|b| b["type"] == "tool_result" && b["tool_use_id"] == *id))
            .map(|id| json!({"type": "tool_result", "tool_use_id": id, "content": "Interrupted: no result was saved for this call.", "is_error": true}))
            .collect();
        // The API wants tool results ahead of any text in the message.
        content.splice(0..0, missing);
    }
    messages
}

/// An async call (`status: "running"`) takes more results in later user messages, and the API merges consecutive
/// user messages. So each run of them becomes one message with its results first, where a call's newer result
/// replaces an older one (the reply between was empty and left out), a result after the call's final one goes, and
/// a result whose call a compaction cut away becomes text.
fn settle_late_results(messages: Vec<Value>) -> Vec<Value> {
    let mut settled: Vec<Value> = Vec::new();
    let mut calls = HashSet::new();
    let mut ended = HashSet::new();
    for message in messages {
        if message["role"] != "user" {
            calls.extend(message["content"].as_array().into_iter().flatten().filter(|block| block["type"] == "tool_use").filter_map(|block| block["id"].as_str().map(String::from)));
            settled.push(message);
            continue;
        }
        let blocks = match &message["content"] {
            Value::String(text) => vec![json!({"type": "text", "text": text})],
            content => content.as_array().cloned().unwrap_or_default(),
        };
        if settled.last().is_none_or(|last| last["role"] != "user") {
            settled.push(json!({"role": "user", "content": []}));
        }
        let content = settled.last_mut().and_then(|last| last["content"].as_array_mut()).expect("the run's message was just pushed");
        for block in blocks {
            let id = block["tool_use_id"].as_str().unwrap_or_default().to_string();
            if block["type"] != "tool_result" {
                content.push(block);
            } else if !calls.contains(&id) {
                content.extend(api::result_blocks(&block["content"]));
            } else if ended.contains(&id) {
                continue;
            } else {
                if block["status"] != "running" {
                    ended.insert(id.clone());
                }
                let results = content.iter().take_while(|block| block["type"] == "tool_result").count();
                match content[..results].iter().position(|result| result["tool_use_id"] == id.as_str()) {
                    Some(older) => content[older] = block,
                    None => content.insert(results, block),
                }
            }
        }
    }
    // The API rejects an empty message.
    settled.retain(|message| message["content"].as_array().is_none_or(|content| !content.is_empty()));
    settled
}

/// The async calls whose latest result says they still run.
fn open_calls(messages: &[Value]) -> Vec<String> {
    let mut open = Vec::new();
    let user_blocks = messages.iter().filter(|message| message["role"] == "user").flat_map(|message| message["content"].as_array().into_iter().flatten());
    for result in user_blocks.filter(|block| block["type"] == "tool_result") {
        let id = result["tool_use_id"].as_str().unwrap_or_default().to_string();
        open.retain(|open: &String| *open != id);
        if result["status"] == "running" {
            open.push(id);
        }
    }
    open
}

/// An aborted stream can end inside a tool call or a thinking block; only finished text is valid history.
fn keep_finished_text(message: &mut Value) {
    if let Some(content) = message["content"].as_array_mut() {
        content.retain(|block| block["type"] == "text" && block["text"].as_str().is_some_and(|t| !t.is_empty()));
    }
}

const IMAGE_PATH: &str = "[The image below is saved at ";

/// The blocks the API takes for `images`: each one's file path goes into a text ahead of it.
fn image_blocks(images: Vec<Value>) -> Vec<Value> {
    let mut blocks = Vec::new();
    for mut image in images {
        // A null holds the place of an image whose tag was deleted.
        let Some(fields) = image.as_object_mut() else { continue };
        // A file name with a line break could pose as more of the prompt.
        if let Some(Value::String(path)) = fields.remove(crate::image::DROPPED_PATH)
            && !path.contains(char::is_control)
        {
            blocks.push(json!({"type": "text", "text": format!("{IMAGE_PATH}{path}]")}));
        }
        blocks.push(image);
    }
    blocks
}

/// The text `image_blocks` puts ahead of an image, for the model only.
pub(crate) fn is_image_path(block: &Value) -> bool {
    block["text"].as_str().is_some_and(|text| text.starts_with(IMAGE_PATH))
}

/// The source of a text the agent added to a user message itself (finished background work, `!cmd` output, a move),
/// matched by the openings their producers write. shortcut: a new producer counts as a typed prompt until it is listed here.
pub fn harness_source(text: &str) -> Option<&'static str> {
    const OPENINGS: [(&str, &str); 15] = [
        ("Background WebSearch ", "web"),
        ("Background terminal ", "terminal"),
        ("[edit-hooks] ", "edit-hooks"),
        ("Edit hooks still fail ", "edit-hooks"),
        ("Subagent ", "subagent"),
        ("Answer from ", "subagent"),
        ("Message from subagent ", "subagent"),
        ("Message from another agent session ", "peer"),
        ("Workflow ", "workflow"),
        ("Scheduled task ", "cron"),
        ("Ran `", "shell"),
        ("Session moved from ", "session"),
        ("The user set todo #", "todo"),
        ("The user deleted todo #", "todo"),
        (IMAGE_PATH, "image"),
    ];
    OPENINGS.iter().find(|(opening, _)| text.starts_with(opening)).map(|(_, source)| *source)
}

/// The message index of position `view_index` in the compacted view, where the summary takes index 0.
fn message_index(compactions: &[Compaction], view_index: usize) -> usize {
    match compactions.last() {
        Some(compaction) => compaction.cut + view_index - 1,
        None => view_index,
    }
}

/// A message index saved under `key`. Sessions written before 0.2 saved positions in the compacted view under `view_key`.
fn saved_index(entry: &Value, key: &str, view_key: &str, compactions: &[Compaction]) -> Option<usize> {
    if let Some(index) = entry[key].as_u64() {
        return Some(index as usize);
    }
    entry[view_key].as_u64().map(|position| message_index(compactions, position as usize))
}

/// Models trained on Claude Code sometimes write a harness `<system-reminder>` themselves, e.g. a made-up terminal exit.
pub fn without_reminders(text: &str) -> String {
    const OPEN: &str = "<system-reminder>";
    const CLOSE: &str = "</system-reminder>";
    let mut kept = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        kept.push_str(&rest[..start]);
        // An unclosed one is still streaming, or the reply stopped inside it.
        rest = rest[start..].find(CLOSE).map_or("", |end| &rest[start + end + CLOSE.len()..]);
    }
    kept.push_str(rest);
    kept
}

fn drop_reminders(message: &mut Value) {
    let Some(content) = message["content"].as_array_mut() else { return };
    for block in content.iter_mut() {
        if let Some(text) = block["text"].as_str().filter(|t| t.contains("<system-reminder>")) {
            block["text"] = json!(without_reminders(text).trim());
        }
    }
    // The API rejects an empty text block.
    content.retain(|block| block["type"] != "text" || block["text"] != "");
}

/// The session model, `settings.model` or the listed model that stands in for it, and the model for small jobs:
/// `small_model`, else the cheapest of the session model's provider. None when the catalog is empty.
pub(crate) fn settled_models(settings: &Settings, catalog: &[Model]) -> Option<(Model, String)> {
    let model = catalog
        .iter()
        .find(|m| m.id == settings.model)
        .or_else(|| api::models::default_claude(catalog).filter(|m| settings.model == crate::settings::DEFAULT_MODEL && !m.accounts.is_empty()))
        .or_else(|| catalog.iter().find(|m| !m.accounts.is_empty()))
        .or_else(|| catalog.first())?;
    let cheap_model = if settings.small_model.is_empty() { api::models::small_model(catalog, model).id.clone() } else { settings.small_model.clone() };
    Some((model.clone(), cheap_model))
}

/// The model auto mode asks: `reviewer_model`, else the model for small jobs.
pub(crate) fn reviewer_model(settings: &Settings, cheap_model: &str) -> String {
    if settings.reviewer_model.is_empty() { cheap_model.to_string() } else { settings.reviewer_model.clone() }
}

pub(crate) fn text_of(message: &Value) -> String {
    let blocks = message["content"].as_array().into_iter().flatten();
    blocks.filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
