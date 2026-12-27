//! The places a conversation has for what other areas draw. Each names whose it is; one that says None has nothing yet.

use ade_host::window::SessionInfo;
use gpui_kit::{AnyElement, App, Pixels, SharedString, Window};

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
pub fn clone(_project: &str, _: &mut App) -> Option<Clone> {
    None
}

/// Projects: how far the worktree of a new session is (`WorktreeProgress`).
pub fn worktree_progress(_session: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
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
pub fn bot_answers(_session: &str, _take: Option<std::rc::Rc<dyn Fn(String, &mut Window, &mut App)>>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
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

type Act = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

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
