mod ask;
mod attached;
mod btw;
mod client;
mod cmux;
mod commands;
mod complete;
mod console;
mod controls;
mod diff;
mod editor;
mod effort;
mod events;
mod extension_panels;
mod file_links;
mod footer;
mod git_sidebar;
mod hidden;
mod history;
mod input;
mod keybindings;
mod list;
mod login;
mod markdown;
mod memory;
mod motion;
mod nav;
mod notify;
mod palette;
mod panels;
mod permissions_panel;
mod render;
mod screens;
mod selection;
mod server;
mod session_panels;
mod settings_info;
mod settings_panels;
mod sixel;
mod skills;
mod statusline;
mod stream;
mod terminal_setup;
mod thumbnails;
mod transcript;
mod ui_block;
mod view;
mod voice;
mod voice_models;
mod wire;
mod worker;
mod workflow_panels;

pub use client::{Ending, Fullscreen, Target, attach, confirm, ctrl_c_within, notice};
pub(crate) use controls::privacy::{conversation_text, transfer_secret};
pub(crate) use controls::workspace_access;
pub use wire::{CLIENT_TOOLS, EVENTS, LOCAL_SHELL, PLUGIN_STATUS, PROTOCOL, Place, SILENCE, offers};

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, Event as Input, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
#[cfg(unix)]
use crossterm::event::{KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use crossterm::execute;
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Stdout;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::agent::FollowUp;
use crate::agent::modes::{self, CAVEMAN_LEVELS, OUTPUT_STYLES, PONYTAIL_LEVELS};
use crate::agent::peers::Peer;
use crate::agent::permissions::{Decision, Grants, Kind, MODES, Mode, Request, Rules};
use crate::agent::prompt::{Skill, Template};
use crate::agent::skill_usage;
use crate::agent::subagent::{Run, Runs};
use crate::agent::usage::{self, ModelTotal, tokens};
use crate::agent::workflow::{self, StepStatus, Workflow};
use crate::agent::{self, Agent, Event, FileChange, Opened, PromptDisplay, RestoredFiles, RewindPoint, Session, SessionInfo, Spent};
use crate::api::accounts::Policy;
use crate::api::models::{self, Model};
use crate::api::oauth::Tokens;
use crate::api::{AccountStatus, AccountView, Client, Usage};
use crate::image::DROPPED_PATH;
use crate::settings::THINKING_LEVELS;
use crate::settings::{self, CACHE_TTLS, CONFLICT_PRIORITIES, GROUP_TOOLS, MID_TURN, PROVIDER_SORTS, PRUNE_SESSIONS, SPEEDS, Settings, WORKING_ANIMATIONS, model_key};
use crate::tools::bg::{Status as TerminalStatus, Terminal, Terminals};
use crate::tools::goal::{Goal, Status as GoalStatus};
use crate::tools::plan::Plan;
use crate::tools::rtk::strip_ansi;
use crate::tools::todo::{Status, Task, Todos};
use crate::worktree::{self, Worktree};
use commands::*;
use complete::*;
use editor::Editor;
use effort::Efforts;
use footer::*;
use panels::*;
use permissions_panel::*;
use render::{ACTIVE_TAB, BRIGHT, DIM, Line, MUTED, PLAIN, Span, Style, line_width, link_at, overlay_center, overlay_right, plain_text, select, span, take_cursor, text_in, truncate, width, wrap};
use screens::*;
use selection::{Point, Selection};
use session_panels::*;
use settings_panels::*;
use transcript::*;
use view::*;
use worker::*;

const WORKING: &str = "Working";
const THINKING: &str = "Thinking";
const TRANSCRIBING: &str = "Transcribing";
const LOADING_MODELS: &str = "loading models";
// Matched whole: an error hint that mentions Ctrl+C must not arm quitting.
const EXIT_HINT: &str = "Press Ctrl+C again to exit";
const REWIND_HINT: &str = "Press Esc again to rewind";
const MODELS_STILL_LOADING: &str = "The model lists are still loading.";
const TOOL_OUTPUT_LINES: usize = 20;
/// Rows of thinking and of a tool's output the collapsed transcript shows.
const PREVIEW_LINES: usize = 2;
/// One line per tick while a selection drag rests on the transcript edge.
const ANIMATION_TICK: Duration = Duration::from_millis(80);
const DONE_FLASH: Duration = Duration::from_millis(400);
const HINT_LIFETIME: Duration = Duration::from_millis(1500);
/// Other sessions and terminals add worktrees, switch branches and edit files, so the footer polls git.
const GIT_REFRESH: Duration = Duration::from_secs(3);
/// The same while every terminal has reported that it lost focus.
const GIT_REFRESH_UNSEEN: Duration = Duration::from_secs(60);
const RUN_VIEW_REFRESH: Duration = Duration::from_millis(250);
const EDGE_SCROLL: Duration = Duration::from_millis(40);
const ANSWER_FIRST: &str = "Answer the question first.";
const PERMISSION_SETTLE: Duration = Duration::from_millis(400);
const AUTO_DENIALS: usize = 5;

const CLAUDE: Style = MUTED;
const CLAUDE_SHIMMER: Style = BRIGHT;
const PERMISSION: Style = BRIGHT;
const AUTO_ACCEPT: Style = Style::fg(183);
const PLAN_MODE: Style = Style::fg(183);
const BASH_BORDER: Style = Style::rgb(0xff5fb4);
const PROMPT_BORDER: Style = DIM;
const BG_PILL: Style = Style::fg(45);
const WARN: Style = Style::rgb(0xffb340);
const FOOTER_SEPARATOR: &str = " · ";
const SYSTEM: Style = Style::rgb(0x58a6ff);
const OK: Style = Style::rgb(0x3fdc6a);
const ERROR: Style = Style::rgb(0xff5c57);
const UPDATED: Style = Style::rgb(0x5fff5f).bold();
const TOOL_NAME: Style = Style::rgb(0xffffff).bold();
const TOOL_ARGS: Style = Style::rgb(0x6c6c6c);
const NOTICE_TEXT: Style = Style::rgb(0xbbbbbb);
const PROMPT_BG: render::Color = render::Color::Ansi(237);
const PROMPT_LEAD: Style = Style::rgb(0xffffff).bold();

enum Msg {
    Attached(server::Client),
    StopSession(server::StopSession),
    /// A terminal event from the client with this id.
    Input(u64, Input),
    /// An image from the client's computer: its clipboard's after Ctrl+V, or a dropped file with the `paste` that named it.
    Image {
        id: u64,
        paste: Option<String>,
        image: Result<Value, String>,
    },
    /// What the clipboard held after the empty paste with this number (`App::silent_paste`).
    SilentImage(u64, Result<Value, String>),
    /// The client's computer copied what the session asked it to.
    TerminalCopied,
    Redraw(u64),
    /// A terminal that missed frames took its last one: the loop draws after any message, so this one only wakes it.
    CaughtUp,
    Edited {
        id: u64,
        text: Option<String>,
        path: Option<String>,
        unchanged_fast: bool,
        error: Option<String>,
    },
    /// The client's computer could not copy or open what the session asked it to.
    TerminalFailed(String),
    /// Where the client with this id sees the session after /env removed one of its saved environments.
    Place(u64, wire::Place),
    /// The client with this id found its terminal's background light (true) or dark after it regained focus.
    Background(u64, bool),
    Detached(u64),
    /// A window attached for events, with the server pid and seq it saw last when it reconnects.
    Watching(server::Watcher, Option<(u64, u64)>),
    /// An operation addressed to the session host. Its reply is private to the issuing window.
    WindowControl(controls::Request, Value),
    WindowOption(controls::Choice),
    WindowCleared(String),
    WindowResult(controls::Request, Result<Value, String>),
    WindowSave(controls::Request, Result<Box<controls::PreparedWrite>, String>),
    WindowTransfer(Value),
    WindowWorktrees {
        client: u64,
        ticket: u64,
        listing: Box<WorktreesPanel>,
    },
    CheckoutChanged,
    /// A window's prompt as ACP content blocks.
    WindowPrompt {
        client: u64,
        id: Option<u64>,
        blocks: Value,
    },
    WindowCancel,
    /// /move ended: the computer the thread went to, or why it stays.
    Moved(String, Result<(), String>),
    /// A window's answer to the waiting request `request`, shaped as ACP's result.
    WindowAnswer {
        client: u64,
        request: String,
        result: Value,
    },
    Agent(Event),
    Done(Result<String, String>),
    /// Suggested next prompt from `small_model` after a turn completes.
    Suggestion(String),
    PullRequests(Vec<(String, String)>),
    /// Output lines from the custom `status_line` command.
    StatusLine(Vec<String>),
    /// The model lists arrived in a session that started on the cached catalog.
    ModelsListed(crate::api::Listing),
    /// The model the worker settled on with the notice of a swapped model, and the failed model lists.
    ModelSettled {
        model: Result<(String, Option<String>), String>,
        failures: Vec<String>,
        restored_effort: Option<String>,
    },
    Resumed {
        id: String,
        path: Option<String>,
        messages: Vec<Value>,
        context_tokens: u64,
        spent: Spent,
        notice: Option<String>,
        /// Provider to the account id that served the session's last reply.
        accounts: HashMap<String, String>,
    },
    /// The agent's extra directories after /workspace or a resume.
    Workspace(Vec<PathBuf>),
    BtwDelta(String),
    BtwDone(Result<(), String>),
    Cloned {
        id: String,
        path: Option<String>,
    },
    /// /handoff wrote the first prompt of the fresh session it starts.
    HandedOff(String),
    /// /handoff and /plan implement start a turn after replacing the previous history.
    FreshPrompt(String),
    LoginFinished {
        provider: &'static str,
        /// The exchange's cancel flag, which tells it apart from a newer /login.
        cancel: Arc<AtomicBool>,
        result: Result<Tokens, String>,
    },
    /// A device login (Copilot or Grok) got its code; `cancel` belongs to the /login that asked.
    Device {
        cancel: Arc<AtomicBool>,
        device: crate::api::device::Device,
    },
    /// The accounts' usage or model lists arrived.
    UsageFetched,
    /// /usage's session log totals, read off the UI thread: the sessions directory can hold a gigabyte.
    UsageTotals(Box<usage::Totals>),
    WorktreeRemoved(PathBuf, Result<(), String>),
    /// The footer's git state, read off the UI thread in this cwd, and how long the read took.
    Git(PathBuf, Git, Duration),
    /// The git sidebar's checkouts, read off the UI thread in this cwd, and how long the read took.
    GitSidebar(PathBuf, Vec<git_sidebar::Checkout>, Duration),
    /// A diff the git sidebar asked for, with its lines drawn off the UI thread.
    GitDiff {
        checkout: PathBuf,
        change: FileChange,
        lines: Vec<Line>,
        /// Whether hidden characters show as codes in `lines`.
        codes: bool,
    },
    /// The rules of a newly picked ponytail or caveman level finished downloading.
    ModesFetched(Result<(), String>),
    /// A plugin set its status or exited: redraw the footer and /plugins.
    PluginsChanged,
    /// A terminal command's result belongs to its transcript, never to the shared event stream.
    PluginReply(String),
    PluginUpdated(String),
    /// An MCP server connected, failed or exited: redraw /mcp.
    McpChanged,
    Transcribed(Result<String, String>),
    /// Bytes of a whisper model received so far, about once per percent.
    VoiceDownload {
        name: &'static str,
        received: u64,
    },
    VoiceDownloaded {
        name: &'static str,
        result: Result<(), String>,
    },
    RewindPoints(Vec<RewindPoint>),
    /// The unanswered prompt Esc took back, now gone from the session.
    /// The answer to every `Command::Retract`; None when the prompt stays in the conversation.
    Retracted(Option<RewindPoint>),
    /// `entry` is where the rewound prompt sits on screen; None redraws from `messages`.
    Rewound {
        messages: Vec<Value>,
        context_tokens: u64,
        note: String,
        entry: Option<usize>,
        scope: RewindScope,
    },
    /// The model's answer to /rename-title-ai in `session`.
    TitleSuggested {
        session: String,
        title: Result<String, String>,
    },
    Changes(Result<Option<Vec<FileChange>>, String>),
    Context {
        split: agent::context::PerPart,
        instructions: Vec<(String, u64)>,
        session: Usage,
    },
    /// The `agent serve` this process execs once the event loop ends.
    Reload(std::process::Command),
}

enum Command {
    /// Session operations have a private reply, never a synthetic turn.
    Window(controls::Request, controls::Work),
    /// The prompt text and the image blocks pasted into it.
    Prompt(String, Vec<Value>, Option<PromptDisplay>),
    /// `!cmd` typed by the user; `keep` adds its output to the next prompt.
    Bash {
        command: String,
        keep: bool,
    },
    Compact(Option<String>),
    /// /handoff and the next task it names.
    Handoff(Option<String>),
    /// New settings; the worker settles their model and answers with Msg::ModelSettled.
    Apply(Box<Settings>),
    /// Moves the session to these model lists between two requests; the answer is Msg::ModelSettled.
    ModelsListed(crate::api::Listing, Box<Settings>),
    ReloadInstructions(Box<Settings>),
    Clear,
    /// Starts a fresh conversation with this prompt.
    Fresh(String),
    Rename(String),
    RenameTitle,
    Resume(String),
    Worktree(PathBuf),
    Clone,
    Import(PathBuf),
    Export(PathBuf),
    /// `/workspace` and its arguments: add, remove or list the extra directories.
    Workspace(String),
    /// A plugin's slash command: name and args.
    Plugin(String, String),
    /// A row picked in a plugin's panel: plugin name and the `panel_select` event, context added by the worker.
    PluginEvent(String, Value),
    /// Tells plugins the account picked in /account, so footer usage follows it.
    AccountPicked(Option<(String, String)>),
    /// Tells plugins a /login overwrite gave a saved account a new provider account id, so per-id data can follow it.
    AccountReplaced {
        previous_id: String,
        account_id: String,
    },
    /// Writes the goal the UI changed to the session.
    SaveGoal,
    /// Writes the plan mode the UI changed to the session.
    SavePlan,
    SaveSpent(Spent),
    /// Starts a turn from follow-ups that arrived while idle.
    FollowUps,
    RewindPoints,
    /// Drops the last prompt if the model has not answered it.
    Retract,
    /// Goes back to the prompt at message `at` as `scope` says; `entry` passes through to `Msg::Rewound`.
    Rewind {
        at: usize,
        entry: Option<usize>,
        scope: RewindScope,
    },
    Changes,
    Context,
    /// /reload with the UI's settings: installs a newer release, then answers with Msg::Reload.
    Reload {
        settings: Box<Settings>,
        trust_for_run: Option<PathBuf>,
    },
}

const MENU_ROWS: [usize; 5] = [4, 6, 8, 10, 12];
const PANEL_ROWS: usize = 8;
const TASK_NAME_WIDTH: usize = 48;
const PLAN_OPTIONS: [&str; 3] = ["Start fresh and implement", "Export to a _PLAN.md file", "Keep planning"];
const PLAN_FRESH_ROWS: [&str; 3] = ["Model", "Effort", "Start"];
const EDITOR_ROWS: usize = 10;
const SCROLL_LINES: [usize; 5] = [1, 2, 3, 5, 10];
const ALT: &str = if cfg!(target_os = "macos") { "Option" } else { "Alt" };

const PIN_MODELS_HINT: &str =
    if cfg!(target_os = "macos") { "Pin models with Tab in /model to switch between them with Option+Shift+P" } else { "Pin models with Tab in /model to switch between them with Alt+Shift+P" };
const MOVING_TO_BACKGROUND: &str = "Moving running job to background...";
const NOTHING_TO_MOVE: &str = "No command or subagent runs in the foreground";

const HOTKEYS: [(&str, &[(&str, &str)]); 5] = [
    (
        "Send & Prompts",
        &[
            ("!", "shell mode (run a bash command)"),
            ("/", "commands and skills menu"),
            ("@", "file path completion"),
            ("/btw", "ask a side question without saving to the session"),
            ("Enter", "send; while working, steers the turn or queues it per Messages while working"),
            (if cfg!(target_os = "macos") { "Option+Enter" } else { "Alt+Enter" }, "while working, send the other way; otherwise a new line"),
            ("Ctrl+Enter, Ctrl+X Ctrl+S", "while working, send the draft and everything waiting now"),
            ("Shift+Enter, Ctrl+J", "new line"),
            ("Tab", "complete a /command, /skill, @path, or accept ghost suggestion"),
            ("Up, Down", "prompt history and menu selection"),
            ("Ctrl+P, Ctrl+N", "previous / next history entry"),
            ("Ctrl+R", "search previous prompts"),
            (if cfg!(target_os = "macos") { "Option+Up" } else { "Alt+Up" }, "edit queued and steering messages"),
        ],
    ),
    (
        "Edit & Clipboard",
        &[
            (
                if cfg!(target_os = "macos") {
                    "Cmd+Z, Ctrl+_"
                } else if cfg!(windows) {
                    "Ctrl+Z, Ctrl+_"
                } else {
                    "Ctrl+_"
                },
                "undo the last edit",
            ),
            ("Ctrl+A E U K W", "line editing (kills push to kill ring)"),
            (if cfg!(target_os = "macos") { "Ctrl+Y, Option+Y" } else { "Ctrl+Y, Alt+Y" }, "yank killed text, cycle kill ring"),
            (if cfg!(target_os = "macos") { "Option+D, Ctrl+Delete" } else { "Alt+D, Ctrl+Delete" }, "delete word forward"),
            ("Ctrl+G, Ctrl+X Ctrl+E", "open the prompt in $VISUAL / $EDITOR"),
            ("Ctrl+S", "stash or restore the current draft"),
            (if cfg!(windows) { "Alt+V, Ctrl+V" } else { "Ctrl+V" }, "paste image from clipboard"),
            (if cfg!(target_os = "macos") { "Cmd+C" } else { "Ctrl+C" }, "copy selected text"),
            ("Ctrl+C", "clear the editor"),
        ],
    ),
    (
        "View & Modes",
        &[
            ("?", "toggle inline shortcuts sheet (empty editor)"),
            ("Ctrl+O", "expand or collapse tool output and thinking"),
            ("Ctrl+L", "redraw the screen"),
            ("Shift+Tab", "cycle ask, accept edits, plan and auto (also Alt+M)"),
            (if cfg!(target_os = "macos") { "Option+T" } else { "Alt+T" }, "cycle thinking / effort level"),
            ("Shift+Up/Down, Ctrl+X = / -", "step the effort level up or down"),
            ("Ctrl+T", "read and select the transcript with the keyboard"),
            (if cfg!(target_os = "macos") { "Option+Shift+Left/Right, Option+H/L" } else { "Alt+Shift+Left/Right, Alt+H/L" }, "back / forward through the conversations and subagents shown"),
            (if cfg!(target_os = "macos") { "Option+P" } else { "Alt+P" }, "open the model picker"),
            (if cfg!(target_os = "macos") { "Option+Shift+P" } else { "Alt+Shift+P" }, "cycle models pinned with Tab in /model"),
            (if cfg!(target_os = "macos") { "Option+O" } else { "Alt+O" }, "step speed, as /fast"),
            ("PageUp, PageDown", "scroll the transcript"),
            (if cfg!(target_os = "macos") { "Option+Down" } else { "Alt+Down" }, "jump to the latest message"),
            ("Down", "walk shells, agents, sessions and workflows below the prompt (empty editor)"),
            (if cfg!(target_os = "macos") { "Cmd+Shift+B" } else { "Super+Shift+B" }, "switch branch or move session to another worktree"),
        ],
    ),
    (
        "Panels",
        &[
            ("/effort", "Left/Right adjust · Enter set default · s session only · Tab toggle Ultracode"),
            ("/model", "Tab pin · Left/Right adjust effort"),
            ("/config", "Up/Down across tabs, search and settings · Left/Right tabs"),
            ("/git", "Enter open diff · Left/Right fold checkout · f show in the file manager · q close sidebar"),
            ("/voice", "Enter stop and transcribe · Esc or Ctrl+C cancel"),
            ("Ctrl+X O / Y", "inspect or approve last auto-mode denial"),
        ],
    ),
    (
        "Stop",
        &[
            ("Esc", "close shortcuts / panel, or abort the running turn (before any answer, retracts the prompt)"),
            ("Ctrl+B", "move a running foreground command or subagent to the background"),
            ("Esc Esc", "rewind to an earlier prompt, its files or both (idle)"),
            #[cfg(unix)]
            ("Ctrl+Z", "suspend to the shell (fg resumes; the session server keeps running)"),
            ("Ctrl+C Ctrl+C", "quit"),
            ("Ctrl+D", "quit on an empty editor"),
        ],
    ),
];

enum Item {
    Lines(Vec<Line>),
    /// fx's system line: `* source: text`, for agent, command and extension messages.
    System {
        source: String,
        text: String,
        tone: Tone,
    },
    /// The edit hooks of one run: each command's label and, when it failed, its output.
    EditHooks(Vec<(String, Option<String>)>),
    /// A foreground subagent's end: status, label, tool calls, time, tokens.
    Subagent(Arc<Run>),
    Error(String),
    /// A message from another session: folded to its sender, ctrl+o shows the body as markdown.
    Peer {
        source: String,
        text: String,
    },
    User(String),
    /// The `[Image #n]` tags of the prompt above, drawn right under it without a blank line.
    Images(Vec<String>),
    Assistant {
        text: String,
        thinking: String,
    },
    Tool {
        id: String,
        name: String,
        input: Value,
        result: Option<(String, bool)>,
        /// The running call's last ToolProgress, drawn under its row.
        progress: Option<String>,
        /// When the call began, for the seconds on its running row; None for a call replayed from history.
        started: Option<Instant>,
        /// The calls a Code script made while it ran, drawn under its row; a resumed session has none.
        calls: Vec<Item>,
    },
    /// Claude Code's `Update Todos`: the whole list after a Todo call.
    Todos(Vec<Task>),
    /// fx's line after each answer: elapsed time, the prompt's uncached input and output tokens, and the session's total time.
    Done {
        took: Duration,
        usage: Usage,
        total: Duration,
    },
}

/// How loud a system line is: Info stays dim, the others take a mark and a color.
#[derive(Clone, Copy)]
enum Tone {
    Info,
    /// Info only the expanded view (ctrl+o) shows.
    Detail,
    /// A new release is installed and waits for a restart.
    Updated,
    Warn,
    Error,
}

/// A transcript item with its rendered lines cached for one (width, expanded, thinking) triple.
struct Entry {
    item: Item,
    cache: Option<(usize, bool, bool, bool, Vec<Line>)>,
}

#[derive(Default)]
struct Git {
    branch: Option<String>,
    changed: usize,
    /// Commits to push and to pull against the upstream, as of the last fetch.
    ahead: usize,
    behind: usize,
    /// The main checkout, set only when the session runs in a linked worktree.
    main: Option<Worktree>,
    /// Worktrees of this repository besides the one the session runs in.
    others: usize,
    /// Lines added and removed in tracked files against HEAD, for this session's `Shown`.
    added: u64,
    removed: u64,
}

/// How a copy confirms itself: a passing hint, or a transcript line.
enum Copied {
    Hint(String),
    Line(String),
}

/// A composer draft stashed with Ctrl+S and restored on Ctrl+S or after sending another prompt.
struct StashedDraft {
    text: String,
    pastes: Vec<(String, String)>,
    images: Vec<Value>,
}

/// Keyboard transcript navigation / selection state (`Ctrl+T`).
#[derive(Default)]
struct TranscriptNav {
    active: bool,
    /// Line index in the full transcript.
    line: usize,
    /// Display column on `line`.
    col: usize,
    /// Selection anchor `(line, col)` and whether whole-line mode (`V`) is active.
    anchor: Option<(usize, usize, bool)>,
}

/// The mouse holding a scrollbar's thumb.
#[derive(Clone, Copy)]
struct ScrollbarGrab {
    /// The open dialog's scrollbar rather than the transcript's.
    panel: bool,
    /// Rows from the thumb's top down to the mouse.
    below_top: usize,
    /// Screen row the mouse was last on.
    row: usize,
}

struct App {
    entries: Vec<Entry>,
    editor: Editor,
    commands: Sender<Command>,
    working: Option<Instant>,
    /// Session switches also use `working`, but cannot accept messages for either conversation yet.
    accepts_follow_ups: bool,
    /// Esc came before any answer, so the turn's end puts the prompt back into the editor.
    retract: bool,
    /// The turn ended after such an Esc, and the worker has not yet said whether the prompt comes back.
    retracting: bool,
    recording: Option<voice::Recording>,
    transcribing: Option<Instant>,
    /// Whisper models downloading, by name.
    voice_downloads: HashMap<String, voice_models::VoiceDownload>,
    /// When the last turn ended, for the flash on its done row.
    turn_ended: Option<Instant>,
    /// The attached terminals, each drawn the frame sized to the smallest of them.
    clients: Vec<server::Client>,
    /// The client the last input came from, which /detach lets go.
    typing_client: Option<u64>,
    /// A page published while no terminal was attached, for the next one that attaches to open.
    pending_page: Option<String>,
    /// The frame size of the last draw, for mouse events and layout checks outside `frame`.
    size: (usize, usize),
    /// The OSC 0 sequence of the current title, sent again to each terminal that attaches.
    title: String,
    /// Some inside a cmux terminal, whose sidebar shows the turn's state.
    cmux: Option<cmux::Cmux>,
    /// How the last turn ended, reported to Rex once nothing is running or waiting.
    outcome: notify::Status,
    /// The status Rex last got, so each frame sends only a change.
    status_sent: Option<notify::Status>,
    prompt_usage: Usage,
    /// Answer and thinking chars streamed since the last request's usage arrived, for the live token estimate.
    streamed_chars: usize,
    /// The token count the working line shows, counting up to the estimate a step per frame.
    shown_output: u64,
    spent: Spent,
    expanded: bool,
    scroll: usize,
    home: PathBuf,
    settings: Settings,
    trust_for_run: Option<PathBuf>,
    ultracode: bool,
    effort_source: &'static str,
    base_effort: (String, &'static str),
    context_tokens: u64,
    /// The last request's usage, for /context's cache line.
    last_usage: Usage,
    /// This session's usage per model, priced at render so the footer cost appears once the catalog loads.
    session_usage: Vec<ModelTotal>,
    /// The file `session_usage` was read from and how far, so a turn reads only what it appended.
    session_usage_read: (PathBuf, u64),
    cwd: PathBuf,
    /// The path menu's last listing and the cwd and query it answers.
    path_matches: std::cell::RefCell<(String, Vec<(String, String)>)>,
    /// The `#` menu's pull requests from `gh`; empty while they load, None once the menu closes.
    pull_requests: Option<Vec<(String, String)>>,
    git: Git,
    /// When the next background git read starts; None while one runs.
    git_due: Option<Instant>,
    /// The earlier start while a terminal may have focus.
    git_seen_due: Option<Instant>,
    git_sidebar: git_sidebar::GitSidebar,
    nav: nav::Nav,
    /// Columns the git sidebar took in the last frame, its separator included.
    git_sidebar_shown: usize,
    plugins: crate::plugins::Plugins,
    instructions: Arc<Mutex<crate::agent::prompt::Instructions>>,
    memory_indexes: Arc<Mutex<Option<Vec<crate::agent::memory::Index>>>>,
    mcp: crate::mcp::Mcp,
    /// The window whose own MCP servers the session has now; they leave with it.
    tools_client: Option<u64>,
    steering: crate::agent::Steering,
    /// Slash commands, `!bash` and prompts with pasted images typed while the agent works, with those images; they run one by one once it is idle.
    queued_commands: VecDeque<crate::agent::PendingInput>,
    /// A window is changing the live session on the worker. New turns wait until the UI has caught up.
    pending_control: Option<controls::Request>,
    turn_limit: Option<controls::Limit>,
    window_jobs: HashMap<u64, (u64, String)>,
    window_sessions: controls::WindowSessions,
    /// Worker commands picked mid-turn, like a worktree or session from a panel; the worker is busy until the turn ends.
    deferred_commands: VecDeque<Command>,
    abort: Arc<AtomicBool>,
    background_request: Arc<AtomicBool>,
    permission_mode: Arc<Mutex<Mode>>,
    grants: Arc<Mutex<Grants>>,
    /// Calls the auto-mode reviewer denied, newest last, for Ctrl+X O, Ctrl+X Y and /auto-review.
    auto_denials: Vec<Request>,
    /// Ctrl+X was pressed after a denial; the next key finishes the chord.
    ctrl_x: bool,
    /// User-configurable keybindings loaded from `~/.agents/keybindings.json`.
    keymap: keybindings::Keymap,
    /// First key of a two-step chord (with timestamp for `CHORD_TIMEOUT`).
    pending_chord: Option<(KeyEvent, Instant)>,
    /// Shift+Tab reaches full access only in a session that started in it, like Claude Code's bypass mode.
    full_access_in_cycle: bool,
    hint: Option<(String, Instant)>,
    /// Inline Claude Code-style shortcuts sheet toggled with `?` on an empty editor.
    show_shortcuts: bool,
    /// Last mouse hover screen coordinates `(row, column)` in the fullscreen TUI.
    hover: Option<(usize, usize)>,
    /// The option of a question or permission the left button went down on.
    pressed_choice: Option<usize>,
    /// Whether the hovered cell is a clickable link or button (drives OSC 22 pointer).
    pointer_hover: bool,
    /// Shown once the terminal confirms the copy, so a clipboard that failed never reads as copied.
    pending_copy: Option<Copied>,
    /// The number of the clipboard read an empty paste is waiting for and the draft (`Editor::drafts`) it is meant for.
    silent_paste: Option<(u64, u64)>,
    /// How many of those reads were asked for; the last one's number.
    silent_pastes: u64,
    /// Image blocks pasted into the editor; `[Image #n]` in the text refers to `images[n - 1]`.
    images: Vec<Value>,
    /// Thumbnail assets keyed by their transcript tag (e.g. `[Image #1] /path.png`), for inline Kitty thumbnails and click-to-enlarge preview.
    attached_images: HashMap<String, thumbnails::ThumbnailAsset>,
    /// A frame of each video dropped into the editor, keyed by its path, for the `[Video #n]` preview.
    video_frames: HashMap<String, thumbnails::ThumbnailAsset>,
    /// Kitty graphics placements computed for the latest frame.
    kitty_placements: Vec<thumbnails::KittyPlacement>,
    /// Draft stashed with Ctrl+S, restored on next Ctrl+S or after sending a prompt.
    stashed_draft: Option<StashedDraft>,
    /// The external editor holds a question's typed answer, not the prompt.
    editing_answer: bool,
    /// First body row the user scrolled the open dialog to; None follows the focused option.
    panel_scroll: Option<usize>,
    /// Keyboard transcript navigation / selection mode (`#563`).
    transcript_nav: TranscriptNav,
    /// `/raw` mode: disables mouse capture so the terminal's native selection works.
    raw_mode: bool,
    /// True once the user typed a key since the current turn began (skips suggestions when away).
    user_active_for_suggestion: bool,
    /// Last good stdout lines from the custom `status_line` command.
    custom_status_lines: Vec<String>,
    quit: bool,
    /// Set by Msg::Reload together with `quit`.
    reload: Option<std::process::Command>,
    skills: Vec<Skill>,
    templates: Vec<Template>,
    /// Saved and bundled workflows, each run as `/<name>`.
    saved_workflows: Vec<workflow::Saved>,
    /// (name, description) shown under the editor while a slash command is typed.
    slash_commands: Vec<(String, String)>,
    menu_index: usize,
    /// Banner entries kept by /new.
    header_len: usize,
    session_id: String,
    /// The id this process began with, which the sessions it started report to (see `Agent::first_session`).
    first_session: String,
    searches: crate::agent::search::Budget,
    /// The first session id of the session that started this one with StartSession, prefixed `device:` when on another computer.
    started_by: Option<String>,
    /// See `Agent::delegated`.
    delegated: bool,
    /// The running sessions on this computer that this one started, read again each second.
    started_sessions: Vec<Peer>,
    /// This session's `Shown`, as last written.
    shown: crate::serve::Shown,
    session_path: Option<String>,
    sessions_dir: PathBuf,
    panel: Option<Panel>,
    selection: Selection,
    /// A selection drag held on the transcript's top row or below it, replayed on a timer so the view keeps scrolling without mouse motion.
    edge_drag: Option<(MouseEvent, Instant)>,
    /// Set from a left press on a scrollbar until its release.
    scrollbar_grab: Option<ScrollbarGrab>,
    layout: Layout,
    input_selection: Selection,
    /// The last left press landed on the editor, so drags and the release belong to `input_selection`.
    selecting_input: bool,
    todos: Arc<Mutex<Todos>>,
    goal: Arc<Mutex<Option<Goal>>>,
    plan: Arc<Mutex<Plan>>,
    extra_dirs: Vec<PathBuf>,
    follow_ups: Arc<Mutex<Vec<FollowUp>>>,
    at_rest: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    terminals: Arc<Mutex<Terminals>>,
    crons: Arc<Mutex<crate::tools::cron::Crons>>,
    subagents: Arc<Mutex<Runs>>,
    workflows: Arc<Mutex<Vec<Arc<Workflow>>>>,
    viewed: Option<RunView>,
    client: Client,
    events: Sender<Msg>,
    /// The last /btw thread, kept in memory until exit.
    btw: Option<btw::Btw>,
    /// The session's events for the windows attached to it (ADR 0006).
    stream: stream::Stream,
    /// The window whose prompt is being submitted, so the turn it starts names it.
    prompted_by: Option<u64>,
    catalog_ready: bool,
}

/// Session options that still need to be checked against this host's live catalog.
#[derive(Default)]
pub struct ResumeOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// What the TUI needs besides the agent itself.
pub struct Setup {
    pub home: PathBuf,
    /// With the command-line flags applied; /settings writes only the keys it changes to the file.
    pub settings: Settings,
    /// Only a grant from --trust may follow this process across exec. Stored grants are reread.
    pub trust_for_run: Option<PathBuf>,
    pub thinking_flag: bool,
    pub prompt: Option<String>,
    /// `--resume` without an id: start with the /resume list open.
    pub pick_session: bool,
    /// Why the ponytail or caveman rules could not be downloaded at startup.
    pub startup_errors: Vec<String>,
    /// One line per bundled plugin updated, or failed to update, at startup.
    pub plugin_updates: Vec<String>,
    /// The directory a remote start asked for, which is not on this computer, so the session started in home.
    pub missing_cwd: Option<PathBuf>,
    /// A line shown at start: why `--on auto` started the session on this computer, or what /reload installed.
    pub placed: Option<String>,
    /// The hash of the journal the session was resumed from.
    pub journal: String,
}

/// Runs the session for the terminals that attach on `socket`, until one quits or it idles unattached past
/// `unload_idle_sessions_after_minutes`. `model_lists` is the startup load of the account model lists; the worker
/// settles the model on it before its first command, or on the cached catalog when the client has one. Returns the server to exec after /reload.
pub fn run(agent: Agent, setup: Setup, model_lists: JoinHandle<crate::api::Listing>, resume: ResumeOptions, socket: &Path) -> Result<Option<std::process::Command>, String> {
    let prompt = setup.prompt.clone();
    let pick_session = setup.pick_session;
    let (events, inbox) = mpsc::channel();
    let (commands, command_inbox) = mpsc::channel();
    let mut app = App::new(&agent, setup, commands, events.clone());
    app.read_session_usage();
    let wake = events.clone();
    app.plugins.on_change(move || {
        let _ = wake.send(Msg::PluginsChanged);
    });
    let wake = events.clone();
    app.mcp.on_change(move || {
        let _ = wake.send(Msg::McpChanged);
    });
    #[cfg(unix)]
    {
        let events = events.clone();
        crate::tools::shell_snapshot::on_error(move |error| _ = events.send(Msg::Agent(Event::Notice(error))));
    }
    spawn_worker(agent, app.settings.clone(), model_lists, resume, command_inbox, events.clone());
    if crate::update::enabled() && app.settings.auto_update {
        spawn_update(app.home.clone(), app.settings.update_channel.clone(), events.clone());
    }
    spawn_on_start(app.settings.on_start.clone(), events.clone());
    if app.settings.headroom && app.settings.headroom_url.is_empty() && crate::process::installed("headroom") {
        spawn_headroom_sync(app.home.clone(), app.settings.headroom_env.clone(), events.clone());
    }
    server::listen(socket, events)?;
    app.set_title(&app.saved_title(&app.session_id).unwrap_or_else(|| unnamed_title(&app.cwd)));
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // `panic = "abort"` skips Drop, so ffmpeg and bg terminals in their own sessions would outlive the agent.
        crate::process::hang_up_children();
        previous_hook(info);
    }));
    if let Some(prompt) = prompt {
        app.submit(prompt, false);
    }
    if pick_session {
        app.open_resume();
    }
    app.offer_trust();
    app.offer_external_imports();
    let result = event_loop(&mut app, &inbox);
    app.show_progress(false);
    if let Some(cmux) = app.cmux.take() {
        cmux.finish();
    }
    let reload = app.reload.take();
    // A reload keeps them, and the spill dir that holds the terminals' logs.
    if reload.is_none() || result.is_err() {
        app.terminals.lock().unwrap().kill_all();
        app.subagents.lock().unwrap().stop_all();
        crate::tools::remove_spills();
    }
    if let Some(recording) = app.recording.take() {
        recording.cancel();
    }
    let _ = std::fs::remove_file(socket);
    let _ = std::fs::remove_file(socket.with_extension("workspace-write"));
    crate::serve::remove_shown(&app.home);
    // No goodbye: the terminals see the connection drop and reconnect once the new server listens.
    if let Some(command) = reload {
        result?;
        app.stream.reloading();
        let command = crate::handover::prepare(&app.home, command, &app.terminals, &app.subagents, &app.crons, &app.follow_ups, &app.first_session);
        return Ok(Some(command));
    }
    let summary = match &app.session_path {
        Some(path) if std::fs::read_to_string(path).is_ok_and(|text| text.contains(r#""type":"message""#)) => exit_summary(&app, Path::new(path)),
        _ => String::new(),
    };
    for client in std::mem::take(&mut app.clients) {
        client.finish(&summary);
    }
    result.map(|()| None)
}

/// Printed to the normal screen after the TUI leaves, so it stays in the scrollback.
fn exit_summary(app: &App, session_path: &Path) -> String {
    const DIM: &str = "\x1b[38;5;240m";
    const MUTED: &str = "\x1b[38;5;245m";
    const RESET: &str = "\x1b[0m";
    let mut text = format!("\n  {DIM}░▒▓{RESET}\x1b[1m█▶ agent{RESET}   {MUTED}session saved{RESET}\n\n");
    if let Some(title) = app.saved_title(&app.session_id) {
        let title = hidden::visible(title.chars().filter(|c| !c.is_control()).collect());
        text += &format!("  {MUTED}title {RESET}  {title}\n");
    }
    let totals = usage::session_totals(session_path);
    if let Some(cost) = usage::total_cost(&totals, &app.client.catalog()) {
        let mut sum = Usage::default();
        for total in &totals {
            sum.add(total.usage());
        }
        text += &format!("  {MUTED}cost  {RESET}  {} {MUTED}· {}{RESET}\n", usage::dollars(cost), usage::brief(sum));
    }
    text += &format!("  {MUTED}resume{RESET}  \x1b[38;5;75magent --resume {}{RESET}\n\n", app.session_id);
    text
}

fn enter(out: &mut Stdout) -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    // Keys typed before raw mode sit in the tty cooked, Enter as the LF raw mode reads as Ctrl+J, so they go.
    // Fails harmlessly with ENOTTY when stdin is a pipe.
    #[cfg(unix)]
    unsafe {
        libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH)
    };
    setup_screen(out)?;
    // After the mouse capture, which sets the whole console mode.
    #[cfg(windows)]
    console::start();
    Ok(())
}

fn setup_screen(out: &mut impl std::io::Write) -> std::io::Result<()> {
    execute!(out, EnterAlternateScreen, EnableBracketedPaste, EnableMouseCapture, EnableFocusChange)?;
    // crossterm 0.29 answers Unsupported on Windows, whose console API reports keys without escape codes anyway.
    #[cfg(unix)]
    execute!(out, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES))?;
    Ok(())
}

pub(crate) fn leave(out: &mut Stdout) {
    if thumbnails::supports_kitty_graphics(|name| std::env::var(name).ok(), cfg!(windows)) {
        use std::io::Write;
        let _ = out.write_all(thumbnails::encode_kitty_delete_all().as_bytes());
    }
    if render::supports_osc22(|name| std::env::var(name).ok(), cfg!(windows)) {
        use std::io::Write;
        let _ = out.write_all(render::OSC22_DEFAULT.as_bytes());
    }
    #[cfg(unix)]
    let _ = execute!(out, PopKeyboardEnhancementFlags);
    #[cfg(windows)]
    console::stop();
    let _ = execute!(out, DisableMouseCapture, DisableFocusChange, DisableBracketedPaste, LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

fn event_loop(app: &mut App, inbox: &Receiver<Msg>) -> Result<(), String> {
    let mut progress_sent: Option<Instant> = None;
    let mut unattended_since: Option<Instant> = None;
    let mut started_read: Option<Instant> = None;
    loop {
        let busy = app.working.is_some() && app.settings.progress_bar;
        if let Some(show) = progress_due(busy, progress_sent, Instant::now()) {
            progress_sent = show.then(Instant::now);
            app.show_progress(show);
        }
        app.report_to_cmux();
        app.report_to_rex();
        if !app.clients.is_empty() && started_read.is_none_or(|read| read.elapsed() >= Duration::from_secs(1)) {
            started_read = Some(Instant::now());
            app.started_sessions = crate::serve::live(&app.home).into_iter().filter(|peer| peer.started_by == app.first_session).collect();
        }
        app.record_place();
        app.publish_agents();
        app.publish_shown();
        if app.stream.waiting.is_some() && !matches!(app.panel, Some(Panel::Permission { .. } | Panel::Ask(_))) {
            app.stream.resolve();
        }
        let drawn = Instant::now();
        app.draw();
        let mut wait = app.next_frame(drawn);
        let unattended = app.clients.is_empty() && !app.stream.watching() && app.working.is_none() && !app.background_running();
        unattended_since = if unattended { unattended_since.or(Some(Instant::now())) } else { None };
        if let (Some(since), Some(unload_after)) = (unattended_since, app.unload_after()) {
            let left = unload_after.saturating_sub(since.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            wait = wait.min(left.saturating_sub(drawn.elapsed()));
        }
        match inbox.recv_timeout(wait) {
            Ok(msg) => {
                // A paste queued immediately after the worker's reload reply belongs to this process.
                // Check the restart conditions against the entire batch before committing to exec.
                let mut reload = None;
                for msg in std::iter::once(msg).chain(inbox.try_iter()) {
                    if let Msg::Reload(command) = msg {
                        reload = Some(command);
                    } else {
                        let stop = matches!(&msg, Msg::StopSession(_));
                        app.handle(msg);
                        if stop && app.quit {
                            return Ok(());
                        }
                    }
                }
                if let Some(command) = reload {
                    app.handle(Msg::Reload(command));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("The agent thread stopped.".into()),
        }
        if let Some((mouse, at)) = app.edge_drag
            && at.elapsed() >= EDGE_SCROLL
        {
            app.mouse(mouse);
        }
        if app.git_read_starts(Instant::now(), app.git_due, app.git_seen_due) {
            app.git_due = None;
            let (cwd, events) = (app.cwd.clone(), app.events.clone());
            std::thread::spawn(move || {
                let started = Instant::now();
                let git = git_info(&cwd);
                let _ = events.send(Msg::Git(cwd, git, started.elapsed()));
            });
        }
        if app.git_read_starts(Instant::now(), app.git_sidebar.due, app.git_sidebar.seen_due) {
            app.git_sidebar.due = None;
            let (cwd, events) = (app.cwd.clone(), app.events.clone());
            std::thread::spawn(move || {
                let started = Instant::now();
                let checkouts = git_sidebar::read_checkouts(&cwd);
                let _ = events.send(Msg::GitSidebar(cwd, checkouts, started.elapsed()));
            });
        }
        if app.hint.as_ref().is_some_and(|(_, at)| at.elapsed() > HINT_LIFETIME) {
            app.hint = None;
        }
        // Steering typed after the turn's last check, e.g. while edit hooks ran, still needs a turn.
        if app.working.is_none() && app.pending_control.is_none() && (!app.follow_ups.lock().unwrap().is_empty() || !app.steering.lock().unwrap().is_empty()) {
            app.start(Command::FollowUps);
        }
        if app.working.is_none()
            && app.pending_control.is_none()
            && let Some(command) = app.deferred_commands.pop_front()
        {
            app.start(command);
        }
        while app.working.is_none() && app.pending_control.is_none() && !app.queued_commands.is_empty() {
            let (text, images, client) = app.queued_commands.pop_front().expect("checked non-empty above");
            // Images pasted into the editor meanwhile belong to the next prompt, so they sit out this one.
            let pasted = std::mem::replace(&mut app.images, images);
            app.prompted_by = client;
            app.submit(text, false);
            app.prompted_by = None;
            app.images = pasted;
        }
        app.release_turn_limit();
        if app.quit {
            return Ok(());
        }
    }
}

impl App {
    /// How long the event loop waits for a message before it draws again; it began the last frame at `drawn`.
    fn next_frame(&self, drawn: Instant) -> Duration {
        // A recording, a terminal, subagent or workflow that ends while idle, and a message from another session
        // queue work with nothing else to wake the loop.
        const IDLE: Duration = Duration::from_secs(1);
        if self.edge_drag.is_some() {
            return EDGE_SCROLL;
        }
        let watching = matches!(self.panel, Some(Panel::Tasks { .. } | Panel::Terminal { .. })) && (self.subagents.lock().unwrap().running() > 0 || self.terminals.lock().unwrap().running() > 0);
        if !self.reduced_motion() {
            let animated = self.working.is_some()
                || self.hint.is_some()
                || self.transcribing.is_some()
                || (matches!(self.panel, Some(Panel::Effort { level: "max" | "ultra", .. } | Panel::Effort { ultracode: true, .. })) && std::env::var_os("NO_COLOR").is_none())
                || self.turn_ended.is_some_and(|ended| ended.elapsed() < DONE_FLASH)
                || watching;
            return if animated { ANIMATION_TICK } else { IDLE };
        }
        // Held still, only the seconds of a turn and its tools, output on the screen and a hint running out change by themselves.
        let mut wait = if watching || (self.working.is_some() && self.viewed.is_some()) { RUN_VIEW_REFRESH } else { IDLE };
        let tools = self.entries.iter().filter_map(|entry| match entry.item {
            Item::Tool { result: None, started, .. } => started,
            _ => None,
        });
        // Each count has its own next second: one shared tick would now and then show a second twice and skip the next.
        for started in self.working.into_iter().chain(tools.filter(|_| self.working.is_some())) {
            // Counted from `drawn`: a second that passed while the frame was built is not on the screen yet.
            let left = IDLE - Duration::from_nanos(drawn.saturating_duration_since(started).subsec_nanos().into());
            wait = wait.min(left.saturating_sub(drawn.elapsed()));
        }
        if let Some((_, at)) = &self.hint {
            // Past the lifetime by a moment: the loop drops the hint only then.
            wait = wait.min(HINT_LIFETIME.saturating_sub(at.elapsed()) + Duration::from_millis(1));
        }
        wait
    }

    fn new(agent: &Agent, setup: Setup, commands: Sender<Command>, events: Sender<Msg>) -> App {
        let Setup { home, settings, startup_errors, plugin_updates, missing_cwd, placed, journal, .. } = setup;
        let full_access_in_cycle = settings.permission_mode == Mode::FullAccess;
        diff::set_syntax_theme(&settings.syntax_theme);
        let mut recent_prompts: Vec<String> = history::load(&home.join(".agents")).into_iter().map(|entry| entry.prompt).collect();
        recent_prompts.drain(..recent_prompts.len().saturating_sub(100));
        let slash_commands: Vec<(String, String)> = BUILTIN_COMMANDS.iter().map(|(name, _, description)| (name.to_string(), description.to_string())).collect();
        let source = if setup.thinking_flag {
            "--thinking"
        } else if !settings.default_thinking.is_empty() {
            "default_thinking"
        } else {
            "settings"
        };
        let (keymap, keybinding_warnings) = keybindings::Keymap::load(&home);
        let mut app = App {
            entries: Vec::new(),
            editor: Editor::with_history(recent_prompts),
            commands,
            working: None,
            accepts_follow_ups: false,
            retract: false,
            retracting: false,
            recording: None,
            transcribing: None,
            voice_downloads: HashMap::new(),
            turn_ended: None,
            clients: Vec::new(),
            typing_client: None,
            pending_page: None,
            size: (0, 0),
            title: String::new(),
            cmux: cmux::Cmux::detect(),
            outcome: notify::Status { state: "idle", kind: None, msg: String::new() },
            status_sent: None,
            prompt_usage: Usage::default(),
            streamed_chars: 0,
            shown_output: 0,
            spent: agent.spent,
            ultracode: false,
            effort_source: source,
            base_effort: (settings.thinking.clone(), source),
            expanded: settings.expand_tools,
            scroll: 0,
            home,
            settings,
            trust_for_run: setup.trust_for_run,
            context_tokens: 0,
            last_usage: Usage::default(),
            session_usage: Vec::new(),
            session_usage_read: Default::default(),
            git: Git::default(),
            git_due: Some(Instant::now()),
            git_seen_due: None,
            git_sidebar: git_sidebar::GitSidebar::default(),
            nav: nav::Nav::default(),
            git_sidebar_shown: 0,
            plugins: agent.plugins.clone(),
            instructions: agent.instructions.clone(),
            memory_indexes: agent.memory_indexes.clone(),
            mcp: agent.mcp.clone(),
            tools_client: None,
            cwd: agent.cwd.clone(),
            path_matches: Default::default(),
            pull_requests: None,
            steering: agent.steering.clone(),
            queued_commands: VecDeque::new(),
            pending_control: None,
            turn_limit: None,
            window_jobs: HashMap::new(),
            window_sessions: Default::default(),
            deferred_commands: VecDeque::new(),
            abort: agent.abort.clone(),
            background_request: agent.background_request.clone(),
            permission_mode: agent.permission_mode.clone(),
            grants: agent.grants.clone(),
            auto_denials: Vec::new(),
            ctrl_x: false,
            keymap,
            pending_chord: None,
            full_access_in_cycle,
            hint: None,
            show_shortcuts: false,
            hover: None,
            pointer_hover: false,
            pressed_choice: None,
            pending_copy: None,
            silent_paste: None,
            silent_pastes: 0,
            images: Vec::new(),
            attached_images: HashMap::new(),
            video_frames: HashMap::new(),
            kitty_placements: Vec::new(),
            stashed_draft: None,
            editing_answer: false,
            panel_scroll: None,
            transcript_nav: TranscriptNav::default(),
            raw_mode: false,
            user_active_for_suggestion: false,
            custom_status_lines: Vec::new(),
            quit: false,
            reload: None,
            skills: Vec::new(),
            templates: Vec::new(),
            saved_workflows: Vec::new(),
            slash_commands,
            menu_index: 0,
            header_len: 0,
            session_id: agent.session.id.clone(),
            first_session: agent.first_session.clone(),
            searches: agent.searches.clone(),
            started_by: agent.started_by.clone(),
            delegated: agent.delegated,
            started_sessions: Vec::new(),
            shown: crate::serve::Shown::default(),
            session_path: agent.session.display_path(),
            sessions_dir: agent.sessions_dir.clone(),
            panel: None,
            selection: Selection::default(),
            edge_drag: None,
            scrollbar_grab: None,
            layout: Layout::default(),
            input_selection: Selection::default(),
            selecting_input: false,
            todos: agent.todos.clone(),
            goal: agent.goal.clone(),
            plan: agent.plan.clone(),
            extra_dirs: agent.extra_dirs.clone(),
            follow_ups: agent.follow_ups.clone(),
            at_rest: agent.at_rest.clone(),
            stopping: agent.stopping.clone(),
            terminals: agent.terminals.clone(),
            crons: agent.crons.clone(),
            subagents: agent.subagents.clone(),
            workflows: agent.workflows.clone(),
            viewed: None,
            client: agent.client.clone(),
            events,
            btw: None,
            stream: stream::Stream::new(agent.todos.clone()),
            prompted_by: None,
            catalog_ready: false,
        };
        if agent.started_by.is_some() {
            app.stream.launch_limit = Some(match app.settings.permission_mode {
                Mode::Ask => controls::Limit::Ask,
                Mode::AcceptEdits => controls::Limit::AcceptEdits,
                Mode::Auto => controls::Limit::Auto,
                Mode::FullAccess => controls::Limit::FullAccess,
            });
        }
        app.load_skills_and_prompts();
        app.system("skills", format!("{} loaded", app.enabled_skills().count()));
        app.report_conflicts();
        if agent.instructions.lock().unwrap().sources.iter().any(|row| row.status == crate::agent::prompt::SourceStatus::Pending) {
            app.system("memory", "Review skipped imports in /memory → Instruction sources.");
        }
        let levels = [("ponytail", modes::PONYTAIL_BANNER, app.settings.ponytail.clone()), ("caveman", modes::CAVEMAN_BANNER, app.settings.caveman.clone())];
        for (name, banner, level) in levels {
            if agent.modes.contains(banner) {
                app.system(name, format!("loaded, level {level}"));
            }
        }
        for error in startup_errors {
            app.push(Item::Error(error));
        }
        for warning in keybinding_warnings {
            app.system("keybindings", warning);
        }
        for notice in plugin_updates {
            app.system("plugins", notice);
        }
        if let Some(missing) = missing_cwd {
            let notice =
                format!("{} is not on this computer, so this session started in {}. Move it with !cd <dir>, then /worktree to pick a branch or worktree.", missing.display(), app.cwd.display());
            app.system("session", notice);
        }
        if let Some(placed) = placed {
            app.system("session", placed);
        }
        app.header_len = app.entries.len();
        let messages = agent.history.display_messages();
        app.push_history(&messages);
        app.replay_windows(&messages, agent.last_context_tokens);
        app.stream.journal = journal;
        if let Some(notice) = agent.session.fork_notice(&agent.home) {
            app.warn("session", notice);
        }
        if let Some(notice) = agent.cold_resume_notice() {
            app.system("session", notice);
        }
        app
    }

    /// A resumed transcript has no per-answer lines, since those are not messages, so the session's total time follows it.
    fn push_history(&mut self, messages: &[Value]) {
        for item in history_items(messages) {
            self.push(item);
        }
        if !self.spent.time.is_zero() {
            self.push(Item::Lines(vec![vec![span(format!(" total {}", duration(self.spent.time)), MUTED)]]));
        }
    }

    fn push(&mut self, item: Item) {
        self.entries.push(Entry { item, cache: None });
    }

    /// A Todo call becomes the list after it; a run of such calls keeps only the last list.
    fn show_todos(&mut self, index: usize) {
        let tasks = self.todos.lock().unwrap().visible().cloned().collect();
        self.entries[index] = Entry { item: Item::Todos(tasks), cache: None };
        if index > self.header_len && matches!(self.entries[index - 1].item, Item::Todos(_)) {
            self.entries.remove(index - 1);
        }
    }

    fn system(&mut self, source: &str, text: impl Into<String>) {
        self.push(Item::System { source: source.to_string(), text: text.into(), tone: Tone::Info });
    }

    fn warn(&mut self, source: &str, text: impl Into<String>) {
        self.push(Item::System { source: source.to_string(), text: text.into(), tone: Tone::Warn });
    }

    fn background_running(&self) -> bool {
        self.terminals.lock().unwrap().running() > 0
            || self.subagents.lock().unwrap().running() > 0
            || self.workflows.lock().unwrap().iter().any(|run| run.is_running())
            || !self.voice_downloads.is_empty()
    }

    /// The title of a running background shell, else of a running subagent, else of a running workflow.
    fn background_task(&self) -> Option<String> {
        let shell = self.terminals.lock().unwrap().list.iter().rev().find(|terminal| terminal.status() == TerminalStatus::Running).map(|terminal| terminal.title.clone());
        shell
            .or_else(|| self.subagents.lock().unwrap().list.iter().rev().find(|run| run.is_running()).map(|run| run.label.clone()))
            .or_else(|| self.workflows.lock().unwrap().iter().rev().find(|run| run.is_running()).map(|run| run.name.clone()))
    }

    /// How long this session stays loaded with no terminal and nothing running; None until it is stopped. One that
    /// StartSession started stays: the user or its orchestrator comes back to it, and stops it (ADR 0004).
    fn unload_after(&self) -> Option<Duration> {
        let minutes = self.settings.unload_idle_sessions_after_minutes;
        let managed = self.started_by.is_some() && !self.delegated;
        (minutes > 0 && !managed).then(|| Duration::from_secs(minutes.saturating_mul(60)))
    }

    /// What a window resumes from when a stop now loses nothing: no work, no draft, and a resume that opens the same
    /// session. What only this process holds keeps it running, down to a "don't ask again". Saves the model and effort
    /// for that resume.
    fn sleep(&self) -> Option<Value> {
        let quiet = self.working.is_none()
            && self.at_rest.load(Ordering::SeqCst)
            && !self.background_running()
            && self.crons.lock().unwrap().jobs().is_empty()
            && self.follow_ups.lock().unwrap().is_empty()
            && self.deferred_commands.is_empty()
            && self.pending_control.is_none()
            && self.window_jobs.is_empty()
            && self.recording.is_none()
            && self.transcribing.is_none()
            && self.goal.lock().unwrap().as_ref().is_none_or(|goal| goal.status != GoalStatus::Active);
        let drafted = !self.editor.is_empty() || !self.images.is_empty() || self.stashed_draft.is_some() || self.btw.is_some();
        // The offers of a start: the next one makes them again.
        let answered = matches!(self.panel, None | Some(Panel::Trust { .. } | Panel::ExternalImports { .. }));
        // A session on another computer reports only while the process that started it runs.
        let awaits = self
            .entries
            .iter()
            .any(|entry| matches!(&entry.item, Item::Tool { name, input, started: Some(_), .. } if matches!(name.as_str(), "StartSession" | "delegate_task") && !input["on"].is_null()));
        let path = self.sessions_dir.join(format!("{}.jsonl", self.session_id));
        let stops = quiet
            && !drafted
            && answered
            && !awaits
            && self.check_reload().is_ok()
            && self.started_by.is_none()
            && self.unload_after().is_some()
            && self.grants.lock().unwrap().is_empty()
            && self.resumes_alike()
            && !crate::serve::live(&self.home).iter().any(|peer| peer.started_by == self.first_session)
            && Session::save_config_at(&path, *self.permission_mode.lock().unwrap(), &self.settings.model, &self.settings.thinking).is_ok();
        let text = stops.then(|| std::fs::read_to_string(path).ok())??;
        Some(json!({"seq": self.stream.last_seq(), "journal": crate::process::hash(&text)}))
    }

    /// Whether the settings on disk give a resumed session what this one has. A resume never raises the permission mode.
    fn resumes_alike(&self) -> bool {
        let Ok(resumed) = settings::load_in(&self.home, &self.cwd, false) else { return false };
        let rank = |mode: Mode| crate::agent::permissions::MODES.iter().position(|m| *m == mode);
        self.trust_for_run.is_none()
            && rank(*self.permission_mode.lock().unwrap()) <= rank(resumed.permission_mode)
            && self.settings.speed == resumed.speed
            && self.settings.cyber_access == resumed.cyber_access
    }

    /// Changes, saves and applies settings; the agent thread picks them up before its next request.
    fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let old = self.apply_settings(change);
        if let Err(error) = settings::save_change(&self.home, &old, &self.settings) {
            self.push(Item::Error(error));
        }
    }

    /// Apply in memory and on the worker. Return the previous settings for edits that should also be saved.
    fn apply_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Settings {
        let old = self.settings.clone();
        if let Some(reason) = self.stream.read_only() {
            self.hint = Some((reason, Instant::now()));
            return old;
        }
        change(&mut self.settings);
        if self.settings.permission_mode != old.permission_mode
            && let Some(limit) = self.turn_limit.into_iter().chain(self.stream.permission_limit()).min()
            && let Err(error) = limit.check(&self.settings.permission_mode.label().replace(' ', "-"))
        {
            self.settings.permission_mode = old.permission_mode;
            self.push(Item::Error(error));
        }
        if self.working.is_some() && (self.settings.model != old.model || self.settings.thinking != old.thinking) {
            self.system("settings", "Model and thinking changes apply from the next request to the model.");
        }
        if self.settings.permission_mode != old.permission_mode {
            self.window_sessions.clear_permissions();
        }
        self.expanded = self.settings.expand_tools;
        if self.settings.syntax_theme != old.syntax_theme {
            diff::set_syntax_theme(&self.settings.syntax_theme);
            for entry in &mut self.entries {
                entry.cache = None;
            }
        }
        *self.permission_mode.lock().unwrap() = self.settings.permission_mode;
        self.client.configure(&self.settings);
        // Startup already refreshed the rules; a new level downloads only its missing file, behind the UI: offline that takes 10 s per file.
        if self.settings.ponytail != old.ponytail || self.settings.caveman != old.caveman {
            let (home, ponytail, caveman, events) = (self.home.clone(), self.settings.ponytail.clone(), self.settings.caveman.clone(), self.events.clone());
            std::thread::spawn(move || {
                let _ = events.send(Msg::ModesFetched(modes::fetch(&home, &ponytail, &caveman, false)));
            });
        }
        let sources_changed = self.settings.context_source != old.context_source || self.settings.conflict_priority != old.conflict_priority || self.settings.trusted_projects != old.trusted_projects;
        if sources_changed || self.settings.active_profiles != old.active_profiles {
            self.load_skills_and_prompts();
        }
        if sources_changed {
            self.window_sessions.clear_documents();
            self.report_conflicts();
        }
        let _ = self.commands.send(Command::Apply(Box::new(self.settings.clone())));
        self.refresh_controls(None);
        old
    }

    /// None until the model lists load.
    fn model(&self) -> Option<Model> {
        self.client.catalog().iter().find(|m| m.id == self.settings.model).cloned()
    }

    /// Reads what the session file gained since the last read; an unsaved session has none, so its footer shows no cost.
    fn read_session_usage(&mut self) {
        let path = self.sessions_dir.join(format!("{}.jsonl", self.session_id));
        if self.session_usage_read.0 != path {
            self.session_usage = Vec::new();
            self.session_usage_read = (path, 0);
        }
        let (path, read) = &mut self.session_usage_read;
        let (new, end) = usage::session_totals_from(path, *read);
        *read = end;
        for total in new {
            match self.session_usage.iter_mut().find(|known| known.model == total.model) {
                Some(known) => known.requests.extend(total.requests),
                None => self.session_usage.push(total),
            }
        }
    }

    /// The settings key of the current model; says so when the model lists are still loading.
    fn loaded_model_key(&mut self) -> Option<String> {
        let key = self.model().as_ref().map(model_key);
        if key.is_none() {
            self.system("models", MODELS_STILL_LOADING);
        }
        key
    }

    fn context_window(&self) -> u64 {
        self.model().map_or(0, |model| self.settings.context_window(&model))
    }

    fn rtk_gain(&mut self) {
        match crate::process::command("rtk").arg("gain").output() {
            Ok(output) if output.status.success() => self.system("rtk", String::from_utf8_lossy(&output.stdout).trim_end()),
            Ok(output) => self.push(Item::Error(format!("rtk gain failed: {}", String::from_utf8_lossy(&output.stderr).trim_end()))),
            Err(error) => self.push(Item::Error(format!("Cannot run rtk: {error}"))),
        }
    }

    fn read_usage_totals_in_background(&self) {
        let (dir, session_id, events) = (self.sessions_dir.clone(), self.session_id.clone(), self.events.clone());
        std::thread::spawn(move || {
            let _ = events.send(Msg::UsageTotals(Box::new(usage::totals(&dir, &session_id, crate::process::now_ms()))));
        });
    }

    fn refresh_usage_in_background(&self) {
        let (client, events) = (self.client.clone(), self.events.clone());
        std::thread::spawn(move || {
            client.refresh_all_usage();
            let _ = events.send(Msg::UsageFetched);
        });
    }

    fn login_action(&mut self, action: login::Action) {
        match action {
            login::Action::None => {}
            login::Action::Close => self.panel = None,
            login::Action::Copy(url) => {
                self.copy(&url, Copied::Hint("Copied login link".into()));
            }
            login::Action::Exchange { provider, cancel, exchange } => {
                let events = self.events.clone();
                std::thread::spawn(move || {
                    let result = exchange(&cancel);
                    let _ = events.send(Msg::LoginFinished { provider, cancel, result });
                });
            }
            login::Action::StartDevice { provider, cancel } => {
                let events = self.events.clone();
                std::thread::spawn(move || {
                    let started = if provider == crate::api::xai::PROVIDER { crate::api::xai::start() } else { crate::api::copilot::start(None) };
                    let _ = match started {
                        Ok(device) => events.send(Msg::Device { cancel, device }),
                        Err(error) => events.send(Msg::LoginFinished { provider, cancel, result: Err(error) }),
                    };
                });
            }
            login::Action::Save(account) => {
                self.panel = None;
                let name = account.name.clone();
                let previous_id = self.client.accounts().into_iter().find(|saved| saved.provider == account.provider && saved.name == name).and_then(|saved| saved.account_id);
                let account_id = account.account_id().map(String::from);
                match self.client.add(account) {
                    Ok(()) => {
                        self.system("login", format!("Saved {name}."));
                        self.accounts_changed();
                    }
                    Err(error) => return self.push(Item::Error(error)),
                }
                if let (Some(previous_id), Some(account_id)) = (previous_id, account_id)
                    && previous_id != account_id
                {
                    let _ = self.commands.send(Command::AccountReplaced { previous_id, account_id });
                }
            }
        }
    }

    /// Lists the models again after /login or /logout changed the accounts, so /model shows them without a restart,
    /// and has the agent apply the settings again, so ImageGenerate follows the accounts that can draw.
    fn accounts_changed(&self) {
        let (client, events) = (self.client.clone(), self.events.clone());
        std::thread::spawn(move || {
            for failure in client.load_catalog() {
                let _ = events.send(Msg::Agent(Event::Notice(format!("Model list failed: {failure}"))));
            }
            // An attached window keeps its own copy of the list.
            let _ = events.send(Msg::UsageFetched);
        });
        let _ = self.commands.send(Command::Apply(Box::new(self.settings.clone())));
    }

    /// `None` for a session not saved yet, which has no prompt to name it by.
    fn saved_title(&self, id: &str) -> Option<String> {
        let session = Session::info(&self.sessions_dir.join(format!("{id}.jsonl")))?;
        Some(session.name.unwrap_or(session.title))
    }

    /// Agent messages with text, newest first.
    fn answers(&self) -> impl Iterator<Item = String> + '_ {
        self.entries.iter().rev().filter_map(|entry| match &entry.item {
            Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
    }
}

impl Entry {
    fn lines(&mut self, width: usize, expanded: bool, thinking: bool, inline_diffs: bool, cwd: &Path) -> &Vec<Line> {
        let fresh = matches!(&self.cache, Some((w, e, t, d, _)) if *w == width && *e == expanded && *t == thinking && *d == inline_diffs);
        if !fresh {
            self.cache = Some((width, expanded, thinking, inline_diffs, render_item_opts(&self.item, width, expanded, thinking, inline_diffs, cwd)));
        }
        &self.cache.as_ref().unwrap().4
    }
}

/// "500k", "1m" or "250000", within 100k to 1M.
fn parse_context_window(text: &str) -> Option<u64> {
    let text = text.to_lowercase();
    let (digits, unit) = if let Some(digits) = text.strip_suffix('k') {
        (digits, 1_000)
    } else if let Some(digits) = text.strip_suffix('m') {
        (digits, 1_000_000)
    } else {
        (text.as_str(), 1)
    };
    let window = digits.parse::<u64>().ok()?.checked_mul(unit)?;
    (100_000..=1_000_000).contains(&window).then_some(window)
}

/// The trimmed arguments when `text` is the slash command `name`, alone or followed by a space.
fn command_args<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let rest = text.trim().strip_prefix(name)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

/// OSC 7 tells Ghostty the cwd, so new splits open in the worktree this session moved to.
fn cwd_sequence(cwd: &Path) -> String {
    // Control characters too: an ESC or BEL in a directory name would end the sequence early.
    let mut url = String::new();
    for c in cwd.display().to_string().chars() {
        if c == '%' || c == ' ' || c.is_control() {
            url.push_str(&format!("%{:02X}", c as u32));
        } else {
            url.push(c);
        }
    }
    format!("\x1b]7;file://{url}\x1b\\")
}

/// Ghostty drops a progress bar that sees no update for 15 s, so a long turn resends it.
const PROGRESS_REFRESH: Duration = Duration::from_secs(5);

/// The progress state to send now, if any: `sent` is when "busy" last went out, None while the bar is cleared.
fn progress_due(busy: bool, sent: Option<Instant>, now: Instant) -> Option<bool> {
    match sent {
        None => busy.then_some(true),
        Some(_) if !busy => Some(false),
        Some(at) => (now.duration_since(at) >= PROGRESS_REFRESH).then_some(true),
    }
}

fn unnamed_title(cwd: &Path) -> String {
    let project = cwd.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    format!("{project} | agent")
}

const ULTRACODE_NOTE: &str = "The user requested Ultracode, a direct request for a workflow: write a Workflow script for this task and run it with the Workflow tool.";

/// What Codex's ultra effort means beyond the most reasoning.
const ULTRA_NOTE: &str = "The user chose the ultra effort: give parts of this task that can run side by side to subagents without being asked, and check what they bring back.";

/// Only a prompt the user typed counts; the keyword in a file or tool output starts nothing.
fn mentions_ultracode(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| word.eq_ignore_ascii_case("ultracode"))
}

/// Undoes `take_images`: the kept images go back to the numbers their tags in `text` use, gaps hold Null.
fn image_slots(text: &str, images: Vec<Value>) -> Vec<Value> {
    let mut slots = Vec::new();
    let mut images = images.into_iter().peekable();
    while images.peek().is_some() && slots.len() < text.len() {
        let tagged = text.contains(&format!("[Image #{}]", slots.len() + 1));
        slots.push(if tagged { images.next().unwrap() } else { Value::Null });
    }
    slots
}

/// The entry of the prompt chosen in the rewind panel: match the points to user entries from the end.
/// Whether anything but notices came after the last prompt on screen.
fn answered(entries: &[Entry]) -> bool {
    let mut since_prompt = entries.iter().rev().take_while(|entry| !matches!(entry.item, Item::User(_)));
    !since_prompt.all(|entry| matches!(entry.item, Item::System { .. } | Item::Peer { .. } | Item::Images(_)))
}

fn rewind_entry(entries: &[Entry], points: &[RewindPoint], chosen: usize) -> Option<usize> {
    let mut next = points.len();
    for (position, entry) in entries.iter().enumerate().rev() {
        let Item::User(text) = &entry.item else { continue };
        if *text != points[next - 1].text {
            continue;
        }
        next -= 1;
        if next == chosen {
            return Some(position);
        }
    }
    None
}

/// "[lsp] Cannot read x" shows as source "lsp"; an unprefixed notice comes from "agent".
fn notice_source(text: &str) -> (&str, &str) {
    text.strip_prefix('[').and_then(|rest| rest.split_once("] ")).unwrap_or(("agent", text))
}

/// The first line of a follow-up without its opening up to the id the source label already shows:
/// "Background terminal bt-2 \"make\" exited" under "bt-2" reads "\"make\" exited".
fn follow_up_head<'a>(source: &str, text: &'a str) -> &'a str {
    let head = text.lines().next().unwrap_or_default();
    head.split_once(&format!(" {source} ")).map_or(head, |(_, rest)| rest)
}

/// A peer message or state change under the sender and where it works instead of the delivery boilerplate.
/// None for text from another producer.
fn peer_notice(text: &str) -> Option<Item> {
    if let Some(rest) = text.strip_prefix("Message from another agent session ") {
        let (from, rest) = rest.split_once(" in ")?;
        let (cwd, _) = rest.split_once(", not from the user.")?;
        let body = rest.split_once("\n\n").map_or("", |(_, body)| body);
        return Some(Item::Peer { source: peer_source(from, cwd), text: body.trim().to_string() });
    }
    let rest = text.strip_prefix("Session ")?;
    let (from, rest) = rest.split_once(" (")?;
    let (cwd, state) = rest.split_once(") ")?;
    Some(Item::System { source: peer_source(from, cwd), text: state.trim_end_matches('.').to_string(), tone: Tone::Info })
}

/// "/x/vscode-gpui/.agents/worktrees/m11-layout" reads "vscode-gpui/m11-layout": many sessions share a repo.
fn peer_source(from: &str, cwd: &str) -> String {
    let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let place = match cwd.split_once("/.agents/worktrees/") {
        Some((repo, worktree)) => format!("{}/{worktree}", last(repo)),
        None => last(cwd),
    };
    format!("peer {from} · {place}")
}

// shortcut: notices carry no severity, so the wording decides; give Event::Notice a tone if this misfires.
fn notice_tone(text: &str) -> Tone {
    let text = text.to_lowercase();
    if text.contains("is over the load limit") {
        Tone::Warn
    } else if text.contains("error") || text.contains("fail") {
        Tone::Error
    } else if text.contains("restart agent to use it") {
        Tone::Updated
    } else {
        Tone::Info
    }
}

/// What the second step of the rewind panel does to the conversation and the files from the chosen prompt on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum RewindScope {
    Both,
    Conversation,
    Code,
    Summarize,
}

/// The second step of the rewind panel; None closes it.
const REWIND_OPTIONS: [(Option<RewindScope>, &str); 5] = [
    (Some(RewindScope::Both), "Restore code and conversation"),
    (Some(RewindScope::Conversation), "Restore conversation, keep the files"),
    (Some(RewindScope::Code), "Restore code, keep the conversation"),
    (Some(RewindScope::Summarize), "Summarize from here"),
    (None, "Never mind"),
];

fn rewind_note(scope: RewindScope, files: Option<RestoredFiles>) -> String {
    let start = match scope {
        RewindScope::Conversation => return "Rewound the conversation. Files stay as they are.".into(),
        RewindScope::Summarize => return "Replaced the conversation from that prompt on with a summary, sent with your next prompt. Files stay as they are.".into(),
        RewindScope::Both => "Rewound the conversation",
        RewindScope::Code => "Kept the conversation",
    };
    let Some(files) = files else { return format!("{start}. Files are not tracked outside a git repo.") };
    let mut note = match files.restored.len() {
        0 => format!("{start}. No files to restore."),
        _ => format!("{start} and restored {}.", files.restored.join(", ")),
    };
    if !files.kept.is_empty() {
        note += &format!(" Kept {}: changed after the agent wrote them.", files.kept.join(", "));
    }
    note
}

fn git_info(cwd: &Path) -> Git {
    let run = |args: &[&str]| crate::process::command("git").arg("--no-optional-locks").args(args).current_dir(cwd).stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success());
    let branch = run(&["branch", "--show-current"]).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).map(|b| if b.is_empty() { "detached".to_string() } else { b });
    let status = run(&["status", "--porcelain=v2", "--branch", "--untracked-files=all"]).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let (changed, ahead, behind) = status_counts(&status);
    let (worktrees, current) = worktree::list(cwd).unwrap_or_default();
    let others = worktrees.len().saturating_sub(1);
    let main = worktrees.into_iter().next().filter(|main| main.path != current);
    let numstat = run(&["diff", "--numstat", "HEAD"]).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let (added, removed) = numstat_counts(&numstat);
    Git { branch, changed, ahead, behind, main, others, added, removed }
}

/// (added, removed) lines summed over `git diff --numstat`; binary files count `-` and add nothing.
fn numstat_counts(numstat: &str) -> (u64, u64) {
    let (mut added, mut removed) = (0, 0);
    for line in numstat.lines() {
        let mut columns = line.split('\t');
        added += columns.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        removed += columns.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
    }
    (added, removed)
}

/// (changed files, commits ahead, commits behind) from `git status --porcelain=v2 --branch`.
fn status_counts(status: &str) -> (usize, usize, usize) {
    let (mut changed, mut ahead, mut behind) = (0, 0, 0);
    for line in status.lines() {
        if let Some(counts) = line.strip_prefix("# branch.ab ") {
            for count in counts.split(' ') {
                if let Some(n) = count.strip_prefix('+') {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = count.strip_prefix('-') {
                    behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.starts_with('#') && !line.is_empty() {
            changed += 1;
        }
    }
    (changed, ahead, behind)
}

#[cfg(test)]
mod tests;
