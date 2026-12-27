//! The places a conversation has for what other areas draw. Each names whose it is; one that says None has nothing yet.

use std::rc::Rc;

use ade_host::automations::model::Trigger;
use ade_host::providers::SessionLimits;
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AnyView, App, Pixels, SharedString, Window};

use crate::ui::automations::{model, session_workflows};
use crate::ui::projects::{job::Progress, toasts};

/// A clone of the project that has not finished: what it says, and what can be done about it (`cloneBannerFor`).
#[derive(Clone, Debug, PartialEq)]
pub struct Clone {
    pub path: String,
    pub started_at: u64,
    pub title: SharedString,
    pub description: SharedString,
    pub failed: bool,
    pub running: bool,
    /// The action is to cancel it, else to try again.
    pub cancels: bool,
    /// Why a message has to wait, None while the clone runs: it goes out once it is there.
    pub reason: Option<SharedString>,
}

/// Projects: the clone of `project` when it is not done.
pub fn clone(project: &str, cx: &mut App) -> Option<Clone> {
    let clones = toasts::clones(cx);
    let clone = clones.data(cx)?.iter().find(|clone| clone.path == project)?;
    let banner = toasts::banner(clone)?;
    let running = banner.tone == toasts::Tone::Progress;
    Some(Clone {
        path: clone.path.clone(),
        started_at: clone.started_at,
        title: banner.title.into(),
        description: banner.description.into(),
        failed: banner.tone == toasts::Tone::Error,
        running,
        cancels: banner.cancels,
        reason: (!running).then(|| "Repository not cloned".into()),
    })
}

/// Projects: how far the worktree of a new session is (`WorktreeProgress`).
pub fn worktree_progress(session: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let progress = window.use_keyed_state(SharedString::from(format!("worktree progress {session}")), cx, |_, cx| Progress::new(session.into(), cx));
    Some(progress.into_any_element())
}

/// Computers: the offer to go on with the session on another computer (`MoveProposal`).
pub fn move_proposal(_session: &SessionInfo, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Computers: a session that moves or has moved (`HandoffWindow`).
pub fn handoff(_session: &SessionInfo, _detached: bool, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Computers: a linked computer asks to be let in (`LinkRequestsGate`).
pub fn link_requests(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Files: a loopback address of a remote session, to forward its port (`ForwardedPorts`).
pub fn forwarded_ports(_session: &str, _host: &str, _url: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Files: asks for a file outside the session's folder, which a link names (`OutsideFilePreview`).
pub fn open_outside(_file: crate::ui::files::link::OutsideFile, _: &mut Window, _: &mut App) {}

/// Tools: an MCP server of the session waits for a sign-in (`McpSignInCard`).
pub fn mcp_sign_in(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Providers: the account's limit is near or reached (`UsageLimitBanner`).
pub fn usage_limit(_session: &str, _running: bool, _revision: u64, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Bots: what the session's bots answered (`BotAnswers`); a click on one gives its text to `take`.
pub fn bot_answers(_session: &str, _take: Option<Rc<dyn Fn(String, &mut Window, &mut App)>>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Settings: the picture behind a conversation that has not begun (`ChatBackdrop`), for a column of `width` that ends
/// `inset` before the window's edge.
pub fn backdrop(_width: Pixels, _inset: Pixels, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Diagnostics: the greeting of a session that looks into a problem (`TriageHero`).
pub fn triage(_draft: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Computers: watches a session on a linked computer (`linked::session::watch`).
pub fn watch_linked(_call: super::calls::LinkedSession, _: &mut Window, _: &mut App) {}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// An agent that shows its own interface instead of a transcript.
pub struct AgentPlace {
    pub session: String,
    pub cwd: String,
    /// The terminal's name: a new one is a new terminal.
    pub terminal: String,
    pub busy: bool,
    pub restart: Act,
    /// Goes back to the transcript once the interface has ended, where the agent can.
    pub resume: Option<Act>,
}

/// Terminal: the agent's own interface (`TerminalView` with an `agentSession`).
pub fn agent_terminal(_place: AgentPlace, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Files: opens the session's folder in an editor (`OpenInPicker`): a row of the card of details, or the small button of
/// its machine's row. The card keeps the view while it shows.
pub fn open_in(_session: &str, _remote: bool, _toolbar: bool, _: &mut Window, _: &mut App) -> Option<AnyView> {
    None
}

/// Review: the pull requests and issues of a session (`ThreadLinks`).
pub fn links(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyView> {
    None
}

/// The Git actions of a session, and whether they show. They stay alive hidden: they also open the forms of a commit
/// and a pull request that a command asks for.
pub struct GitActions {
    pub view: AnyView,
    pub show: Rc<dyn Fn(bool, &mut App)>,
}

/// Review: `ForgeGitActions`.
pub fn git_actions(_session: &str, _: &mut Window, _: &mut App) -> Option<GitActions> {
    None
}

/// Review: what the session changed (`ThreadChanges`).
pub fn changes(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyView> {
    None
}

/// Projects: "Other repositories", for a session that can take in more of them.
pub fn repositories(session: &SessionInfo, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    crate::ui::projects::actions::repositories_row(session, window, cx)
}

/// Whose color the bar of a usage row has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    /// What its percent says.
    Percent,
    Plain,
    Warning,
}

/// A label, a bar and a value in one line, with more in a tooltip (`UsageRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub icon: Option<&'static str>,
    pub label: &'static str,
    pub percent: i64,
    pub value: String,
    pub title: String,
    pub details: Vec<String>,
    pub tone: Tone,
}

/// Usage: rows whose labels and values stand under each other (`UsageRows`).
pub fn usage_rows(_id: &'static str, _rows: Vec<Usage>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Usage: the windows of the session's account (`LimitRows`).
pub fn limit_rows(_session: &str, _limits: &SessionLimits, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Usage: the plan of the ChatGPT connection the session runs on (`ChatGptPlan`).
pub fn chatgpt_plan(_: &mut Window, _: &mut App) -> Option<AnyView> {
    None
}

/// Usage: the quotas of an account that are no windows (`QuotaLimits`).
pub fn quota(_instance: &str, _: &mut Window, _: &mut App) -> Option<AnyView> {
    None
}

/// What the work on this computer waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    Cpu,
    Memory,
    Disk,
}

/// Diagnostics: what this computer is short of now (`useLocalPressure`).
pub fn pressure(_: &mut App) -> Vec<Short> {
    Vec::new()
}

/// Providers: the mark of the provider of a model, as Agent names it (`ProviderMark`).
pub fn provider_mark(_provider: &str, _size: f32, _: &App) -> Option<AnyElement> {
    None
}

/// Automations: when a task runs, "Every 2 hours" (`describeTrigger`).
pub fn trigger(trigger: &Trigger) -> Option<String> {
    Some(model::describe_trigger(trigger))
}

/// Automations: "in 5 min" (`relativeTime`).
pub fn relative_time(at: u64, now: u64) -> Option<String> {
    Some(model::relative_time(at, now))
}

/// Sidebar: the mark of a session's state (`StatusGlyph`).
pub fn status_glyph(_status: ade_core::sidebar::Status, _: &App) -> Option<AnyElement> {
    None
}

/// Projects: the live workflows of a session, in a dialog of their own (`SessionWorkflowsPanel`).
pub fn workflows(desk: &super::reply::Desk, panel: &super::reply::Panel, window: &mut Window, cx: &mut App) -> Option<crate::ui::kit::dialog::Handle> {
    Some(session_workflows::open(desk.session.to_string(), panel.reply.clone(), panel.first.as_deref(), window, cx))
}

/// Usage: the accounts of a session's agent, in a dialog of their own (`SessionAccounts`).
pub fn accounts(_desk: &super::reply::Desk, _panel: &super::reply::Panel, _: &mut Window, _: &mut App) -> Option<crate::ui::kit::dialog::Handle> {
    None
}
