//! What a view may ask of its window, and what it may read of it. A view anywhere in a window says `go(…)`; the window's
//! root does it, after the running handler. `shown` is where the window stands now: a view observes it.
//!
//! A dialog is not asked for here: whoever wants one opens it with its area's own function.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Global, SharedString, Window, WindowId};

/// The pages that take the place of the panes, and those that open in a modal over them: [`Page::is_modal`].
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The settings; None where they were left, else a page of theirs (`Appearance`, `Scheduled tasks`) or a row
    /// (`/settings/projects#import-projects`), as `settings-routes.ts` reads it.
    Settings(Option<String>),
    Projects,
    Activity,
    Usage,
    Workflows,
    /// The view of pull requests or issues: of the session in front, or at the one a link names.
    Forge(Forge, Option<PullRequest>),
    Bots(BotPlace),
}

impl Page {
    /// Whether it opens over what the window shows. Of the bots, only a bot and a group conversation are places to stay in.
    pub fn is_modal(&self) -> bool {
        match self {
            Page::Settings(_) | Page::Usage => true,
            Page::Bots(BotPlace::Bot(..)) => false,
            Page::Bots(BotPlace::Room(id)) => id.is_empty(),
            Page::Bots(_) => true,
            Page::Projects | Page::Activity | Page::Workflows | Page::Forge(..) => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Forge {
    PullRequests,
    Issues,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PullRequest {
    pub session: String,
    pub project: String,
    pub number: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BotPlace {
    Inbox,
    Work,
    Calendar,
    /// A bot, at a tab of its page.
    Bot(String, Option<String>),
    /// None makes a new bot, in `project` when it is given.
    Edit(Option<String>, Option<String>),
    /// A group conversation; the empty id makes a new one.
    Room(String),
    Import(String),
}

/// A file as a view asks for it, by its path in the session's folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenFile {
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub preview: Option<bool>,
}

/// An edit of the transcript to show in the review; the recorded texts stay usable when Git no longer has the file.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffRequest {
    pub owner: String,
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// What another view puts into a session's composer.
#[derive(Clone, Debug, PartialEq)]
pub enum Insert {
    /// A file of its folder, as a mention.
    File(String),
    /// The link of another session.
    Session(String),
    /// Markdown: a terminal's output, a handoff.
    Text(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// Sent to the background: a new session takes its place.
    Background,
    New,
    Next,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// The chat shows this session, in front of any page.
    Session(String),
    /// Shows a session in a lane beside the chat, or in the place of the lane of `replace`.
    Lane {
        session: String,
        replace: Option<String>,
    },
    /// Shows a side conversation or its parent: in the right panel, or in the chat.
    Related {
        session: String,
        panel: bool,
    },
    /// A side conversation ends: its lane goes, or the chat goes back to its parent.
    CloseSide {
        session: String,
        parent: String,
    },
    /// A message was sent with an intent for what the pane shows next; `lane` is the session of the lane it was sent in.
    Advance {
        lane: Option<String>,
        after: After,
        next: Option<String>,
    },
    /// Shows the session where it already is: its own window, its lane, or the chat.
    Reveal(String),
    /// Shows a tab, where it is or in the place its kind has.
    Tab(Tab),
    CloseTab(Tab),
    /// The same without the question for a running program.
    RemoveTab(Tab),
    Page(Page),
    /// Leaves the modal, or without one the page for the panes.
    Panes,
    Back,
    Forward,
    /// Starts a session: in `project`, an empty one for none, or in the project in front. `command` is the agent's
    /// command line, None for the computer the sidebar's filter leaves.
    New {
        project: Option<String>,
        command: Option<Vec<String>>,
    },
    /// Starts a session, or asks for its project first when there are several; `here` never asks.
    StartThread {
        here: bool,
    },
    /// Opens a project's latest session, or its first.
    Project(String),
    /// The worktree of this session's review was removed: its tabs close and a session of the repository opens.
    WorktreeRemoved {
        tab: Tab,
        repository: String,
    },
    /// Shows the browser, at `url`.
    Browser {
        url: Option<String>,
        remember: bool,
    },
    /// A page another app opens, Agent being the default browser: a tab beside the page that shows, else a session of
    /// its own with the page large.
    WebPage(String),
    /// The tabs of the agents of the session in front; `front` comes to the front.
    AgentTabs {
        tabs: Vec<Tab>,
        front: Option<Tab>,
    },
    /// A page over the chat in a small window, in the tab `agent` of an agent when it is there; None closes it.
    FloatPage(Option<(String, Option<String>)>),
    /// A browser tab of its own.
    BrowserTab {
        url: Option<String>,
        profile: Option<String>,
    },
    /// A terminal for the session, in the drawer or the right panel.
    Terminal {
        owner: Option<String>,
        panel: bool,
    },
    /// Shows a terminal a project action has started.
    AddTerminal(String),
    /// Shows the file in the session's file view.
    File {
        owner: String,
        file: OpenFile,
    },
    /// The file in a tab of its own; `document` shows a page of HTML without access to the app.
    FileTab {
        owner: String,
        file: OpenFile,
        document: bool,
    },
    /// The file view of `tab` shows another file now, None when it shows none.
    FileShown {
        tab: Tab,
        owner: String,
        file: Option<OpenFile>,
    },
    Diff {
        request: DiffRequest,
        lane: Option<String>,
    },
    /// The panel of subagents, at a call.
    Subagent {
        session: String,
        call: Option<String>,
        automatic: bool,
    },
    /// The panel of linked pull requests and issues, at one of them.
    Linked {
        session: String,
        item: Option<(Forge, u64)>,
    },
    /// Shows the session's composer with this in it.
    Insert {
        session: String,
        insert: Insert,
    },
    /// The conversation goes to a window of its own, or comes back from it.
    ThreadWindow(String),
    /// The device floats over the chat, or goes back to the panel.
    FloatDevice(bool),
    /// Shows or hides the card of thread details.
    Details,
    /// Says in a toast what is wrong.
    Problem(SharedString),
    /// Threads were settled: their projects' settle actions run.
    Settled(Vec<String>),
    /// Runs a command of the keymap.
    Command(super::keys::Command),
}

/// Where a window stands. `Workspace` writes it; every other view only reads.
#[derive(Default, PartialEq)]
pub struct Shown {
    /// The session in the chat.
    pub session: Option<String>,
    pub page: Option<Page>,
    /// The page in the modal over the window.
    pub modal: Option<Page>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The keys of the tabs at the front of their groups, in open docks and the center.
    pub front: Vec<String>,
    /// What the conversation of the chat gives up on its right for the card of thread details.
    pub inset: f32,
    /// A page or the sidebar lies over the panes, where a native view would show through.
    pub covered: bool,
    /// See `overlay::under_pages`.
    pub under: bool,
    /// The sidebar: whether it shows, and lies over the panes.
    pub sidebar: bool,
    pub compact: bool,
    /// The sessions in windows of their own, with the windows' labels.
    pub popped_out: BTreeMap<String, String>,
    /// How many terminals of each session are open.
    pub terminals: HashMap<String, usize>,
    /// The file each session's file view shows.
    pub file: Option<(String, OpenFile)>,
}

type Handler = Rc<dyn Fn(Go, &mut Window, &mut App)>;

struct Root {
    handler: Handler,
    shown: Entity<Shown>,
}

#[derive(Default)]
struct Roots(HashMap<WindowId, Root>);

impl Global for Roots {}

/// The window's root goes where its views ask.
pub fn serve(window: &Window, shown: Entity<Shown>, cx: &mut App, handler: impl Fn(Go, &mut Window, &mut App) + 'static) {
    let id = window.window_handle().window_id();
    if !cx.has_global::<Roots>() {
        cx.on_window_closed(|cx, closed| drop(cx.global_mut::<Roots>().0.remove(&closed))).detach();
    }
    cx.default_global::<Roots>().0.insert(id, Root { handler: Rc::new(handler), shown });
}

/// Goes there after the running handler: a view may ask from inside its own update.
pub fn go(to: Go, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let Some(handler) = cx.default_global::<Roots>().0.get(&id).map(|root| root.handler.clone()) else { return };
    window.defer(cx, move |window, cx| handler(to, window, cx));
}

/// Where the window stands, to read and observe; one that never changes for a window without a workspace.
pub fn shown(window: &Window, cx: &mut App) -> Entity<Shown> {
    let id = window.window_handle().window_id();
    match cx.default_global::<Roots>().0.get(&id) {
        Some(root) => root.shown.clone(),
        None => cx.new(|_| Shown::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bot_and_a_group_conversation_are_pages_of_the_bots() {
        let modal = |place: BotPlace| Page::Bots(place).is_modal();
        let lists =
            [BotPlace::Inbox, BotPlace::Work, BotPlace::Calendar, BotPlace::Edit(None, None), BotPlace::Edit(Some("a".into()), None), BotPlace::Room(String::new()), BotPlace::Import(String::new())];
        assert!(lists.into_iter().all(modal));
        assert!(!modal(BotPlace::Bot("a".into(), None)) && !modal(BotPlace::Room("r".into())));
    }
}
