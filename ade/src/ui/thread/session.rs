//! A session in a tab (`SessionThread` of `tab-content.tsx`): its transcript with the records its agent adds while it
//! shows, over its message field, and between them what is the matter with it: a worktree being set up, a folder that is
//! gone, a lost connection, a move, a rewind.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::store::ToolCalls;
use ade_host::branches::{self, BranchOptions};
use ade_host::ipc;
use ade_host::project_sources::CloneSnapshot;
use ade_host::sidebar::views::{ViewsState, sidebar_views_recover_folder};
use ade_host::thread::{self as host_thread, RewindScope};
use ade_host::window::SessionInfo;
use gpui_kit::component::input::{MovePageDown, MovePageUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, ExternalPaths, FocusHandle, Focusable, InspectedPart, KeyDownEvent, Pixels, Render, Role, SharedString, Size as Area, Subscription, Task, Window, canvas,
    div, line_breaks, px, relative,
};

use super::clone::Clone as Unfinished;
use super::conversation::{Changed, Conversation, conversation};
use super::crew::CrewPill;
use super::ground::{Ground, Preparing, Said as Told, State, Wish, ground};
use super::links::{self, LinkKind, link_kind};
use super::now::{Idle, Now};
use super::prose::readable;
use super::rewind::{self, Progress, Target};
use super::shown::ForkRequest;
use super::side::{self, SideAsk};
use super::side_head::SideHead;
use super::speech::{self, Said, Status as Turn};
use super::transcript::{Act, Can, LANE, Transcript};
use super::{clone, earlier};
use crate::live::LiveEvent;
use crate::look::elements::{self, Hook};
use crate::look::{ChatWidth, look, page, radius, text};
use crate::query::{self, Held};
use crate::ui::appearance::backdrop;
use crate::ui::composer::Composer;
use crate::ui::composer::pill::{self, Pill};
use crate::ui::diagnostics::{model::is_triage_prompt, triage};
use crate::ui::environments::linked::{self, LinkRequests, LinkedCall};
use crate::ui::environments::{Handoff, MoveProposal};
use crate::ui::files::link::{Target as FileTarget, file_link};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::neutral::neutral;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{self, Go, Page, Shown};
use crate::ui::navigation::is_scratch;
use crate::ui::projects::{job, toasts};
use crate::ui::tabs::{self, Ask, Status, TabContent};
use crate::ui::terminal::{AgentView, Terminal};
use crate::ui::{bots, data, drafts, files, providers, sidebar};
use crate::{host, i18n, prefs};

/// How long "Press Esc again to rewind" waits for the second press.
const AGAIN: Duration = Duration::from_millis(1000);
/// Orca reads a live region about 200 ms after it changes: a text replaced sooner is lost and the next one said twice.
const HOLD: Duration = Duration::from_millis(500);
/// How often a worktree being made is asked about.
const PREPARING: Duration = Duration::from_millis(500);

/// What the host said of the session with its records. Kept while they are read again.
#[derive(Clone, Default)]
struct Facts {
    served: bool,
    setup: Option<String>,
    log: Vec<String>,
    command: Vec<String>,
    draft: String,
    tool_calls: ToolCalls,
    earlier: bool,
}

impl Facts {
    fn is(&self, setup: &str) -> bool {
        self.setup.as_deref() == Some(setup)
    }

    fn blocked(&self) -> bool {
        self.is("failed") || self.is("interrupted") || self.is("missing")
    }

    /// The agent shows its own interface.
    fn terminal(&self) -> bool {
        self.command.first().is_some_and(|program| program == "terminal")
    }
}

/// An agent is started when the session shows; what it was started for, and how it went.
#[derive(Default)]
struct Warm {
    key: Option<(Vec<String>, String, bool)>,
    up: bool,
    /// The last failure; it stays while another try runs.
    error: Option<SharedString>,
    running: Option<Task<()>>,
}

/// Whether the session's folder is there.
#[derive(Default)]
struct Folder {
    cwd: Option<String>,
    there: Option<bool>,
    failed: bool,
    asking: Option<Task<()>>,
    choosing: bool,
    error: SharedString,
}

struct Rewind {
    target: Target,
    progress: Entity<Progress>,
    dialog: Handle,
}

/// What a window was left for a session: it still runs, or it was stopped.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    Running,
    Stopped,
}

/// The width of the conversation's column in a pane of `width`: `--content-width` over `--content-gutter`.
pub fn column(width: Pixels, choice: ChatWidth) -> Pixels {
    let gutter = (width * 0.1 - page::px(24.)).clamp(page::px(12.), page::px(48.));
    let room = (width - gutter * 2.).max(px(0.));
    match choice {
        ChatWidth::Comfortable => room.min(LANE),
        ChatWidth::Wide => room.min(px(960.)),
        ChatWidth::Full => room,
    }
}

/// Why the message field is closed while the thread has moved or is moving away (`handoffSendBlock`).
fn move_block(session: &SessionInfo) -> Option<SharedString> {
    let transfer = session.transfer.as_ref()?;
    if let Some(moved) = &transfer.moved {
        return Some(format!("Continues on {}", moved.host).into());
    }
    match transfer.move_pending.as_deref().filter(|host| !host.is_empty())? {
        "unavailable" => Some("Transfer state unreadable".into()),
        host => Some(format!("Moving to {host}").into()),
    }
}

/// What a transfer says of this copy at all, also only that it runs with fewer permissions.
fn transferred(session: &SessionInfo) -> bool {
    move_block(session).is_some() || session.transfer.as_ref().and_then(|transfer| transfer.max_mode.as_deref()).is_some_and(|mode| !mode.is_empty())
}

/// The end to end tests read words that are only said as a page's text, which nothing draws.
pub fn undrawn(words: String) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if window.is_inspected() {
                window.inspects_part(InspectedPart { text: Some(words), bounds, ..Default::default() }, |_| {});
            }
        },
        |_, _, _, _| {},
    )
}

/// An unseen live region: VoiceOver reads `words` when this node appears, without moving the focus.
fn live_region(id: &'static str, count: usize, words: SharedString) -> impl IntoElement {
    let told = undrawn(words.to_string());
    // The turn's status is one for a page's reader too; what its details say is only said.
    let role = if id == "said" { Role::Status } else { Role::Label };
    let region = div().id((id, count)).data(id, "").role(role).absolute().size(px(1.)).overflow_hidden().a11y_synthetic_children(move |builder| {
        let node = builder.parent_node();
        node.set_value(words.to_string());
        node.set_live(gpui_kit::accesskit::Live::Polite);
    });
    region.child(told)
}

/// A session over its message field, in the chat or in a lane beside it.
pub struct Thread {
    id: String,
    lane: bool,
    /// This view's name for the host, which counts who shows a session.
    view: String,
    info: Option<SessionInfo>,
    sessions: Held<Vec<SessionInfo>>,
    /// Held while the thread shows: `group_of` would ask the host again with every frame.
    _views: Held<ViewsState>,
    conversation: Entity<Conversation>,
    transcript: Entity<Transcript>,
    ground: Entity<Ground>,
    composer: Option<Entity<Composer>>,
    /// Asked for before the message field was there.
    wishes: Vec<Wish>,
    now: Entity<Now>,
    idle: Option<Entity<Idle>>,
    head: Option<Entity<SideHead>>,
    window: Entity<Shown>,
    status: Entity<Status>,
    focus: FocusHandle,
    facts: Option<Facts>,
    log_open: Option<bool>,
    left: Option<Left>,
    warm: Warm,
    folder: Folder,
    options: Option<(String, Held<BranchOptions>, Subscription)>,
    forking: bool,
    rewind: Option<Rewind>,
    picker: Option<Handle>,
    escaped: Option<Instant>,
    hint: Option<Task<()>>,
    notice: SharedString,
    problem: SharedString,
    /// An agent with an interface of its own, by the name of its terminal.
    agent: Option<(String, Entity<Terminal>)>,
    /// The offer to go on elsewhere, and other computers that ask to be let in: they hear the host all the time.
    proposal: Entity<MoveProposal>,
    requests: Entity<LinkRequests>,
    /// What the plugins of the session's agent say, for as long as the thread is attached.
    plugins: Entity<super::plugins::Plugins>,
    handoff: Option<(bool, Entity<Handoff>)>,
    clones: Held<Vec<CloneSnapshot>>,
    offline_folded: bool,
    changing_clone: bool,
    /// The interface of an agent that has one: how often it was started anew.
    generation: usize,
    restarting: bool,
    said: Said,
    said_at: Instant,
    saying: Option<Task<()>>,
    spoken: (usize, SharedString),
    pending_speech: String,
    pub(super) subagents: super::subagents::Bar,
    /// Made once the session has a crew.
    crew: Option<Entity<CrewPill>>,
    size: Rc<Cell<Area<Pixels>>>,
    visible: bool,
    _poll: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl Thread {
    pub fn new(session: String, lane: bool, window: &mut Window, cx: &mut Context<Thread>) -> Thread {
        let conversation = conversation(&session, cx);
        conversation.update(cx, |conversation, cx| conversation.opened(cx));
        let transcript = cx.new(|cx| Transcript::new(conversation.clone(), window, cx));
        let ground = ground(&session, lane, window, cx);
        let (sessions, views) = (data::sessions(cx), data::views(cx));
        let shown = nav::shown(window, cx);
        let now = cx.new(|cx| Now::new(conversation.clone(), cx));
        let live = conversation.read(cx).live.clone();
        let clones = toasts::clones(cx);
        let (id, linked) = (session.clone(), session.clone());
        let proposal = cx.new(|cx| MoveProposal::new(id, window, cx));
        let requests = cx.new(|cx| LinkRequests::new(linked, cx));
        let heard = vec![
            cx.observe_in(&*clones, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe_in(&conversation, window, |this, _, event, window, cx| {
                if matches!(event, Changed::Read) {
                    this.read(cx);
                }
                this.follow(window, cx);
            }),
            // An answer that failed changes nothing in the rows.
            cx.observe_in(&live, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe(&live, |this, live, event, cx| {
                if let LiveEvent::Appended(range) = event {
                    let records = live.read(cx).records()[range.clone()].to_vec();
                    this.speak(&records, cx);
                }
            }),
            cx.observe_in(&sessions, window, |this, _, window, cx| this.follow(window, cx)),
            query::watch(&views, cx),
            cx.observe(&shown, |this, shown, cx| {
                let shown = shown.read(cx);
                // A sheet lies over the chat only: another thread may stand in it.
                let covered = shown.under || shown.covered && (shown.page.is_some() || shown.session.as_ref() == Some(&this.id));
                this.transcript.update(cx, |transcript, cx| transcript.cover(covered, cx));
                cx.notify();
            }),
            cx.subscribe_in(&transcript, window, |this, _, act, window, cx| this.act(act.clone(), window, cx)),
            cx.subscribe_in(&ground, window, |this, _, told: &Told, window, cx| this.told(told.clone(), window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.check_folder(true, window, cx);
                }
            }),
            cx.on_release_in(window, |this, window, cx| this.leave(window, cx)),
        ];
        let view = ipc::new_id();
        let turn = Turn::of(&conversation.read(cx).shown);
        let ended = conversation.read(cx).shown.ended;
        let plugins = super::plugins::Plugins::of(&session, cx);
        let mut thread = Thread {
            id: session,
            plugins,
            lane,
            view,
            info: None,
            sessions,
            _views: views,
            conversation,
            transcript,
            ground,
            composer: None,
            wishes: Vec::new(),
            now,
            idle: None,
            head: None,
            window: shown,
            status: cx.new(|_| Status::default()),
            focus: cx.focus_handle(),
            facts: None,
            log_open: None,
            left: None,
            warm: Warm::default(),
            folder: Folder::default(),
            options: None,
            forking: false,
            rewind: None,
            picker: None,
            escaped: None,
            hint: None,
            notice: SharedString::default(),
            problem: SharedString::default(),
            agent: None,
            proposal,
            requests,
            handoff: None,
            clones,
            offline_folded: false,
            changing_clone: false,
            generation: 0,
            restarting: false,
            said: Said { status: turn, ended, text: "" },
            said_at: Instant::now(),
            saying: None,
            spoken: (0, SharedString::default()),
            pending_speech: String::new(),
            subagents: Default::default(),
            crew: None,
            size: Rc::default(),
            visible: true,
            _poll: None,
            _heard: heard,
        };
        thread.show_session(true, window, cx);
        thread.read(cx);
        thread.follow(window, cx);
        thread
    }

    /// Tells the host that this view shows the session, or no longer does.
    fn show_session(&self, shown: bool, window: &Window, cx: &mut App) {
        let (caller, id, view) = (host::caller(window, cx), self.id.clone(), self.view.clone());
        let told = host::blocking(move |app| ipc::show_thread(caller, app.state(), app.state(), id, shown, Some(view)), cx);
        cx.spawn(async move |cx| {
            let _ = told.await;
            if shown {
                cx.update(|cx| {
                    query::invalidate(data::SIDEBAR, cx);
                    query::invalidate(data::ACTIVITY, cx);
                });
            }
        })
        .detach();
    }

    /// Leaving the thread marks its last record seen, for the visit line the next time it opens.
    fn leave(&mut self, window: &mut Window, cx: &mut App) {
        self.subagents = Default::default();
        if self.left.is_none() {
            self.show_session(false, window, cx);
        }
        if let Some(seen) = self.conversation.read(cx).last(cx) {
            let (id, live) = (self.id.clone(), self.conversation.read(cx).live.clone());
            live.update(cx, |live, _| live.saw(seen));
            host::blocking(move |app| host_thread::mark_seen(app.state(), id, seen), cx).detach();
        }
    }

    /// Takes over what the host said with the records.
    fn read(&mut self, cx: &mut Context<Thread>) {
        let live = self.conversation.read(cx).live.clone();
        let Some(transcript) = &live.read(cx).transcript else { return };
        let facts = Facts {
            served: transcript.served,
            setup: transcript.setup_status.clone(),
            log: transcript.worktree_setup.clone(),
            command: transcript.command.clone(),
            draft: transcript.draft.clone(),
            tool_calls: transcript.tool_calls,
            earlier: transcript.previous_session.is_some(),
        };
        if self.facts.as_ref().is_none_or(|old| old.setup != facts.setup) {
            self.log_open = None;
        }
        self._poll = facts.is("preparing").then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREPARING).await;
                let _ = this.update(cx, |this, cx| this.reload(cx));
            })
        });
        self.facts = Some(facts);
    }

    fn reload(&self, cx: &mut App) {
        let live = self.conversation.read(cx).live.clone();
        live.update(cx, |live, cx| live.read(cx));
    }

    fn remote(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.remote_host.is_some() || info.remote_cwd.is_some())
    }

    fn private(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.private == Some(true))
    }

    fn moves(&self) -> Option<SharedString> {
        self.info.as_ref().and_then(move_block)
    }

    fn served(&self) -> bool {
        self.facts.as_ref().is_some_and(|facts| facts.served)
    }

    /// The clone of the project while it is not done.
    fn clone_of(&self, cx: &App) -> Option<Unfinished> {
        clone::of(self.clones.data(cx)?, &self.info.as_ref()?.project)
    }

    /// The folder can be checked: it is on this computer and nothing else holds the session up.
    fn has_folder(&self, cx: &mut App) -> bool {
        let Some(info) = &self.info else { return false };
        let ready = self.facts.as_ref().is_some_and(|facts| !facts.is("preparing"));
        ready && self.left.is_none() && !self.remote() && info.transfer.is_none() && !info.cwd.is_empty() && self.clone_of(cx).is_none()
    }

    fn missing(&self) -> bool {
        self.folder.there == Some(false)
    }

    fn blocked(&self) -> bool {
        self.missing() || self.facts.as_ref().is_some_and(Facts::blocked)
    }

    fn offline(&self, cx: &App) -> bool {
        let lost = self.info.as_ref().is_some_and(|info| info.remote_host.is_some()) && self.warm.error.is_some();
        self.conversation.read(cx).shown.thread.offline || lost
    }

    fn can_compose(&self, cx: &App) -> bool {
        self.facts.is_some() && self.left.is_none() && self.moves().is_none() && !self.offline(cx)
    }

    fn missing_agent(&self) -> bool {
        self.served() && self.warm.error.as_ref().is_some_and(|error| error.contains("not found on PATH"))
    }

    /// Nothing was said and nothing runs: the greeting stands over the message field.
    fn blank(&self, cx: &App) -> bool {
        let conversation = self.conversation.read(cx);
        let Some(facts) = &self.facts else { return false };
        !conversation.working() && !facts.earlier && !conversation.has_previous() && conversation.shown.thread.rows.is_empty() && facts.setup.is_none() && !conversation.shown.thread.offline
    }

    /// Takes in whatever changed: starts what the session needs next and tells its parts where it stands.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        let info = self.sessions.data(cx).and_then(|list| list.iter().find(|session| session.id == self.id).cloned());
        if info.is_some() {
            self.info = info;
        }
        self.check_folder(false, window, cx);
        self.warm(false, window, cx);
        self.ask_options(cx);
        if self.warm.up && self.left.is_none() {
            self.conversation.update(cx, |conversation, cx| conversation.read_previous(cx));
        }
        self.make_parts(window, cx);
        if self.crew.is_none() && self.conversation.read(cx).shown.thread.crew.goes_on() {
            let conversation = self.conversation.clone();
            self.crew = Some(cx.new(|cx| CrewPill::new(conversation, cx)));
        }
        self.tell(cx);
        self.announce(cx);
        let conversation = self.conversation.read(cx);
        let (rows, working) = (conversation.shown.thread.rows.clone(), conversation.working());
        let proactive = !self.lane && prefs::get(cx).proactive_panels_enabled;
        if working && self.left.is_none() && self.visible {
            self.subagents.follow(&self.id, &rows, proactive, window, cx);
        }
        cx.notify();
    }

    fn make_parts(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        if self.facts.is_none() {
            return;
        }
        let Some(info) = self.info.clone() else { return };
        if let Some(parent) = info.side_parent.clone().filter(|_| self.head.is_none()) {
            let (conversation, lane, panel) = (self.conversation.clone(), self.lane, self.panel(cx));
            self.head = Some(cx.new(|cx| SideHead::new(conversation, parent, lane, panel, cx)));
        }
        if self.composer.is_none() && self.moves().is_none() && self.left.is_none() {
            self.compose(window, cx);
        }
        let claude = info.command.first().is_some_and(|program| program == "claude-agent-acp");
        if self.idle.is_none() && claude && !self.served() && !self.remote() && !self.private() && info.side_parent.is_none() {
            let conversation = self.conversation.clone();
            self.idle = Some(cx.new(|cx| Idle::new(conversation, cx)));
        }
    }

    /// Makes the message field, anew after a rewind: its draft is then the prompt that was taken back.
    fn compose(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        self.ground.update(cx, |ground, _| (ground.field, ground.scope) = (None, Some(self.focus.clone())));
        let (id, lane) = (self.id.clone(), self.lane);
        self.composer = Some(cx.new(|cx| Composer::new(id, lane, window, cx)));
        for wish in std::mem::take(&mut self.wishes) {
            self.ground.update(cx, |_, cx| cx.emit(wish));
        }
    }

    fn wish(&mut self, wish: Wish, cx: &mut Context<Thread>) {
        if self.composer.is_some() {
            self.ground.update(cx, |_, cx| cx.emit(wish));
        } else {
            self.wishes.push(wish);
        }
    }

    /// The window shows a conversation beside the chat.
    fn panel(&self, cx: &App) -> bool {
        !self.window.read(cx).compact
    }

    fn reasons(&self, cx: &App) -> Option<Rc<BranchOptions>> {
        self.options.as_ref().and_then(|(_, held, _)| held.data(cx).cloned())
    }

    /// What a fork or a side chat of the session may be now. The host answers anew once its turn or setup has changed.
    fn ask_options(&mut self, cx: &mut Context<Thread>) {
        let Some(facts) = &self.facts else { return };
        let conversation = self.conversation.read(cx);
        let started = side::has_prompt(conversation.rows());
        let key = format!("{}{}/{started}/{}/{}", side::OPTIONS, self.id, conversation.working(), facts.setup.as_deref().unwrap_or_default());
        if self.options.as_ref().is_some_and(|(asked, ..)| *asked == key) {
            return;
        }
        let id = self.id.clone();
        let held = query::blocking(key.clone(), move |app| branches::branch_options(app.state(), id.clone(), started), cx);
        let watched = cx.observe(&*held, |this, _, cx| {
            this.tell(cx);
            cx.notify();
        });
        self.options = Some((key, held, watched));
    }

    /// Tells the message field and the transcript what can be done now.
    fn tell(&mut self, cx: &mut Context<Thread>) {
        let clone = self.clone_of(cx);
        let (can, working) = (self.can_compose(cx), self.conversation.read(cx).working());
        let facts = self.facts.clone().unwrap_or_default();
        let offline = self.offline(cx);
        let blocked = self.blocked();
        let connected = facts.served && self.warm.up && clone.is_none() && !blocked;
        let runs = clone.as_ref().is_some_and(|clone| clone.running);
        let state = State {
            blank: self.blank(cx),
            offline,
            connected,
            served: facts.served,
            preparing: if runs { Some(Preparing::Clone) } else { facts.is("preparing").then_some(Preparing::Worktree) },
            blocked: match &clone {
                _ if offline => Some("This thread is offline".into()),
                _ if self.missing() => Some("The session folder is missing".into()),
                _ if blocked => Some("Worktree setup is blocked".into()),
                Some(clone) if !clone.running => clone.reason.clone(),
                _ => None,
            },
            missing_agent: self.missing_agent(),
            can_branch: can,
            panel: self.panel(cx),
        };
        self.ground.update(cx, |ground, cx| ground.set(state, cx));
        let fed = facts.served && self.left.is_none() && !blocked && !self.private() && self.info.as_ref().is_some_and(|info| info.remote_host.is_none());
        self.plugins.update(cx, |plugins, cx| plugins.feed(fed, cx));
        self.now.update(cx, |now, cx| now.set_connected(connected, cx));
        let reasons = self.reasons(cx);
        let free = |reason: fn(&BranchOptions) -> &String| reasons.as_ref().is_none_or(|reasons| reason(reasons).is_empty());
        let (local, private) = (!self.remote(), self.private());
        let conversation = self.conversation.read(cx);
        let allowed = conversation.shown.thread.config.iter().any(|option| option.category == "mode" && matches!(option.current.as_str(), "full-access" | "bypassPermissions"));
        let can = Can {
            rewind: can && !working,
            edit: can,
            cite: can,
            reply: can,
            retry: can && !working,
            fork: can && free(|reasons| &reasons.fork),
            summarize: free(|reasons| &reasons.summary),
            side_chat: can && free(|reasons| &reasons.side_chat),
            subagents: true,
            diff: true,
            browser: true,
            local_images: local && !private && !facts.served && allowed,
        };
        let folder = self.info.as_ref().filter(|_| local).map(|info| info.cwd.clone().into());
        self.transcript.update(cx, |transcript, cx| {
            if transcript.can != can || transcript.folder != folder || transcript.tool_calls != facts.tool_calls {
                (transcript.can, transcript.folder, transcript.tool_calls) = (can, folder, facts.tool_calls);
                transcript.sync(cx);
            }
        });
        let turn = Turn::of(&self.conversation.read(cx).shown);
        let reader = (turn != Turn::Idle).then(|| turn.title().into());
        self.status.update(cx, |status, cx| {
            if status.reader != reader {
                status.reader = reader;
                cx.notify();
            }
        });
        if let Some(head) = &self.head {
            let panel = self.panel(cx);
            head.update(cx, |head, _| head.panel = panel);
        }
    }

    // The agent.

    /// Starts the session's agent once its records are read, so that it answers the first message at once.
    fn warm(&mut self, again: bool, window: &mut Window, cx: &mut Context<Thread>) {
        let Some(facts) = self.facts.clone() else { return };
        let Some(info) = &self.info else { return };
        let (missing, failed) = (self.missing(), facts.is("failed"));
        let started = !self.conversation.read(cx).live.read(cx).records().is_empty();
        let checked = !self.has_folder(cx) || self.folder.there.is_some() || self.folder.failed;
        let cwd = info.cwd.clone();
        let wanted = self.left.is_none()
            && self.clone_of(cx).is_none()
            && (!self.blocked() || (failed && !missing))
            && checked
            && !facts.is("preparing")
            && (failed || facts.served || facts.terminal() || !started);
        let key = (facts.command.clone(), cwd, missing);
        if self.warm.key.as_ref() != Some(&key) {
            self.warm = Warm { key: Some(key), ..Warm::default() };
        } else if !again && (self.warm.up || self.warm.error.is_some() || self.warm.running.is_some()) {
            return;
        }
        if !wanted {
            return;
        }
        let id = self.id.clone();
        let warming = host::call(move |app| async move { ipc::warm_session(app, id).await }, cx);
        self.warm.running = Some(cx.spawn_in(window, async move |this, cx| {
            let warmed = warming.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.warm.running = None;
                (this.warm.up, this.warm.error) = (warmed.is_ok(), warmed.err().map(SharedString::from));
                this.follow(window, cx);
            });
        }));
        cx.notify();
    }

    /// The window lets go of the session, which goes on or is ended.
    fn detach(&mut self, stop: bool, window: &mut Window, cx: &mut Context<Thread>) {
        let (caller, id, view) = (host::caller(window, cx), self.id.clone(), self.view.clone());
        let saved = drafts::flush(cx);
        cx.spawn_in(window, async move |this, cx| {
            let left = async {
                saved.await?;
                cx.update(|_, cx| host::call(move |app| async move { ipc::close_session(caller, app.state(), app.state(), id, Some(view), Some(stop)).await }, cx))
                    .map_err(|error| error.to_string())?
                    .await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = left {
                    this.problem = error.into();
                    return cx.notify();
                }
                earlier::forget(&this.id, cx);
                this.left = Some(if stop { Left::Stopped } else { Left::Running });
                this.composer = None;
                this.warm = Warm::default();
                query::invalidate(data::SIDEBAR, cx);
                this.follow(window, cx);
            });
        })
        .detach();
    }

    fn come_back(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        self.left = None;
        self.show_session(true, window, cx);
        self.reload(cx);
        self.follow(window, cx);
    }

    // The folder.

    fn check_folder(&mut self, again: bool, window: &mut Window, cx: &mut Context<Thread>) {
        if !self.has_folder(cx) {
            self.folder = Folder { choosing: self.folder.choosing, ..Folder::default() };
            return;
        }
        let Some(cwd) = self.info.as_ref().map(|info| info.cwd.clone()) else { return };
        let new = self.folder.cwd.as_ref() != Some(&cwd);
        if new {
            self.folder = Folder { cwd: Some(cwd.clone()), choosing: self.folder.choosing, ..Folder::default() };
        } else if !again {
            return;
        }
        let id = self.id.clone();
        let checking = host::blocking(move |app| sidebar_views_recover_folder(app.state(), app.state(), id, cwd, None, None, None), cx);
        self.folder.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let there = checking.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match there {
                    Ok(there) => (this.folder.there, this.folder.failed) = (Some(there), false),
                    Err(_) => this.folder.failed = true,
                }
                this.follow(window, cx);
            });
        }));
    }

    /// The folder and the project are one: a new folder is the project's.
    fn project_folder(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.cwd == info.project && !is_scratch(&info.project))
    }

    fn check_again(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        let Some(cwd) = self.info.as_ref().map(|info| info.cwd.clone()).filter(|_| !self.folder.choosing) else { return };
        (self.folder.choosing, self.folder.error) = (true, SharedString::default());
        let id = self.id.clone();
        let checking = host::blocking(move |app| sidebar_views_recover_folder(app.state(), app.state(), id, cwd, None, None, None), cx);
        cx.spawn_in(window, async move |this, cx| {
            let there = checking.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.folder.choosing = false;
                match there {
                    Ok(there) => {
                        this.folder.there = Some(there);
                        if !there {
                            this.folder.error = "The folder is still missing.".into();
                        }
                    }
                    Err(error) => this.folder.error = error.into(),
                }
                this.follow(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Goes on in a folder the person chooses, or in a new empty one without a project.
    fn recover(&mut self, scratch: bool, window: &mut Window, cx: &mut Context<Thread>) {
        let Some(cwd) = self.info.as_ref().map(|info| info.cwd.clone()).filter(|_| !self.folder.choosing) else { return };
        (self.folder.choosing, self.folder.error) = (true, SharedString::default());
        let (id, project, caller) = (self.id.clone(), self.project_folder(), host::caller(window, cx));
        let recovering = host::call(
            move |app| async move {
                let chosen = if scratch { None } else { ade_host::folder_dialog::project_pick_folder(caller, Some(cwd.clone())).await? };
                if !scratch && chosen.is_none() {
                    return Ok(false);
                }
                let recover = move || sidebar_views_recover_folder(app.state(), app.state(), id, cwd, chosen, Some(scratch), Some(!scratch && project));
                ade_host::shell::task::spawn_blocking(recover).await.map_err(|error| error.to_string())??;
                Ok::<_, String>(true)
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let recovered = recovering.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.folder.choosing = false;
                match recovered {
                    Ok(false) => {}
                    Ok(true) => {
                        this.folder.cwd = None;
                        for prefix in [data::SESSIONS, data::SIDEBAR, data::PROJECTS, data::ACTIVITY] {
                            query::invalidate(prefix, cx);
                        }
                        this.reload(cx);
                    }
                    Err(error) => this.folder.error = if error.is_empty() { "Could not reopen the folder.".into() } else { error.into() },
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn resume_setup(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        self.problem = SharedString::default();
        let id = self.id.clone();
        let resumed = host::blocking(move |app| ipc::continue_after_setup(app.state(), app.state(), id), cx);
        cx.spawn_in(window, async move |this, cx| {
            let resumed = resumed.await;
            let _ = this.update(cx, |this, cx| {
                match resumed {
                    Ok(()) => this.reload(cx),
                    Err(error) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Rewinding.

    fn pick_prompt(&mut self, window: &mut Window, cx: &mut Context<Thread>) {
        let prompts = self.conversation.read(cx).prompts();
        if prompts.is_empty() {
            self.notice = "Nothing to rewind yet".into();
            return cx.notify();
        }
        let (me, gone) = (cx.weak_entity(), cx.weak_entity());
        let choose = move |target: Target, window: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                if this.can_compose(cx) && !this.conversation.read(cx).working() {
                    this.ask_rewind(target, window, cx);
                }
            });
        };
        let closed = move |_: &mut Window, cx: &mut App| drop(gone.update(cx, |this, _| this.picker = None));
        self.picker = Some(rewind::pick(prompts, choose, closed, window, cx));
    }

    fn ask_rewind(&mut self, target: Target, window: &mut Window, cx: &mut Context<Thread>) {
        self.problem = SharedString::default();
        let progress = cx.new(|_| Progress::default());
        let me = cx.weak_entity();
        let restore = {
            let me = me.clone();
            move |scope: RewindScope, window: &mut Window, cx: &mut App| drop(me.update(cx, |this, cx| this.restore(scope, window, cx)))
        };
        let stop = {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| drop(me.update(cx, |this, cx| this.stop_summary(cx)))
        };
        let closed = move |_: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                this.rewind = None;
                cx.notify();
            });
        };
        let dialog = rewind::ask(target.expected.clone(), progress.clone(), restore, stop, closed, window, cx);
        self.rewind = Some(Rewind { target, progress, dialog });
        cx.notify();
    }

    fn stop_summary(&mut self, cx: &mut Context<Thread>) {
        let Some(progress) = self.rewind.as_ref().map(|rewind| rewind.progress.clone()) else { return };
        let id = self.id.clone();
        let stopped = host::blocking(move |app| host_thread::cancel_rewind(app, id), cx);
        cx.spawn(async move |_, cx| {
            if let Err(error) = stopped.await {
                progress.update(cx, |progress, cx| {
                    progress.problem = error.into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Does what the rewind's dialog was answered.
    fn restore(&mut self, scope: RewindScope, window: &mut Window, cx: &mut Context<Thread>) {
        let Some((target, progress)) = self.rewind.as_ref().map(|rewind| (rewind.target.clone(), rewind.progress.clone())) else { return };
        if progress.read(cx).busy.is_some() {
            return;
        }
        progress.update(cx, |progress, cx| {
            *progress = Progress { busy: Some(scope), problem: SharedString::default() };
            cx.notify();
        });
        self.take_back(target, scope, window, cx);
    }

    fn take_back(&mut self, target: Target, scope: RewindScope, window: &mut Window, cx: &mut Context<Thread>) {
        let id = self.id.clone();
        let saved = drafts::flush(cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = async {
                saved.await?;
                cx.update(|_, cx| host::call(move |app| async move { host_thread::rewind_session(app, id, target.nth, scope, target.expected).await }, cx)).map_err(|error| error.to_string())?.await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let shown = this.rewind.as_ref().map(|rewind| (rewind.progress.clone(), rewind.dialog.clone()));
                match done {
                    Ok(result) => {
                        this.composer = None;
                        this.facts = None;
                        this.reload(cx);
                        // Closing tells this view so, which is being changed here.
                        if let Some((_, dialog)) = shown {
                            window.defer(cx, move |window, cx| dialog.close(window, cx));
                        }
                        this.notice = result.into();
                    }
                    Err(error) => match shown {
                        Some((progress, _)) => progress.update(cx, |progress, cx| {
                            *progress = Progress { busy: None, problem: error.into() };
                            cx.notify();
                        }),
                        None => this.problem = error.into(),
                    },
                }
                cx.notify();
            });
        })
        .detach();
    }

    // What the transcript and the message field ask.

    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Thread>) {
        match act {
            Act::Link { url, modified } => self.open(&url, modified, window, cx),
            Act::Browser(url) => nav::go(Go::Browser { url: Some(url), remember: false }, window, cx),
            Act::Outside(url) => self.open_outside(url, cx),
            Act::Watch(call) => linked::watch(LinkedCall { environment: call.environment, session: call.session }, window, cx),
            Act::Edit(text) => self.wish(Wish::Edit(text), cx),
            Act::Rewind { nth, prompt } => {
                let target = Target { nth, expected: prompt };
                if self.served() { self.ask_rewind(target, window, cx) } else { self.take_back(target, RewindScope::Conversation, window, cx) }
            }
            Act::Fork(request) => self.fork(request, window, cx),
            Act::Cite(citation, at) => self.wish(Wish::Cite(citation, at), cx),
            Act::Reply(citation) => self.wish(Wish::Reply(citation), cx),
            Act::SideChat(citation) => self.side_chat(Some(citation.markdown), window, cx),
            Act::Retry(retry) => self.wish(Wish::Retry(retry), cx),
            Act::Subagent(call) => nav::go(Go::Subagent { session: self.id.clone(), call: Some(call), automatic: false }, window, cx),
            Act::Diff(request) => nav::go(Go::Diff { request, lane: self.lane.then(|| self.id.clone()) }, window, cx),
        }
    }

    fn told(&mut self, told: Told, window: &mut Window, cx: &mut Context<Thread>) {
        match told {
            Told::Citing => self.transcript.update(cx, |transcript, cx| transcript.citing(cx)),
            Told::Cited => self.transcript.update(cx, |transcript, cx| transcript.cited(window, cx)),
            Told::Rewind => self.pick_prompt(window, cx),
            Told::Leave { stop } => self.detach(stop, window, cx),
            Told::Answer { command, text } => self.transcript.update(cx, |transcript, cx| transcript.say(command, text, cx)),
            Told::Retry => self.warm(true, window, cx),
            Told::Reveal(row) => drop(self.transcript.update(cx, |transcript, cx| transcript.reveal(row, cx))),
            Told::Open { url, modified } => self.open(&url, modified, window, cx),
            Told::Reload => self.reload(cx),
        }
    }

    fn fork(&mut self, request: ForkRequest, window: &mut Window, cx: &mut Context<Thread>) {
        // One fork at a time: a second click while the first is being made would make a second fork.
        if std::mem::replace(&mut self.forking, true) {
            return;
        }
        let source = self.ground.read(cx).source(cx);
        let made = side::fork(source, request, window, cx);
        cx.spawn(async move |this, cx| {
            made.await;
            let _ = this.update(cx, |this, _| this.forking = false);
        })
        .detach();
    }

    fn side_chat(&mut self, quote: Option<String>, window: &mut Window, cx: &mut Context<Thread>) {
        let source = self.ground.read(cx).source(cx);
        let place = side::place(side::preference(cx), false, source.panel);
        side::start_side_chat(source, SideAsk { quote, ..SideAsk::default() }, place, window, cx);
    }

    fn open_outside(&mut self, url: String, cx: &mut Context<Thread>) {
        let id = self.id.clone();
        let opened = host::call(move |app| async move { host_thread::open_link(app.state(), id, url).await }, cx);
        cx.spawn(async move |this, cx| {
            if opened.await.is_err() {
                let _ = this.update(cx, |this, cx| {
                    this.notice = "Could not open this link.".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Opens a link of the conversation. `modified` with the platform's key held.
    fn open(&mut self, url: &str, modified: bool, window: &mut Window, cx: &mut Context<Thread>) {
        let Some(info) = self.info.clone() else { return };
        if let Some(host) = info.remote_host.as_ref().filter(|_| modified && links::loopback_port(url).is_some()) {
            let show = |url: String, window: &mut Window, cx: &mut App| nav::go(Go::Browser { url: Some(url), remember: false }, window, cx);
            return files::forward_ports(self.id.clone(), host, Some(url.into()), show, window, cx);
        }
        if let Some(session) = url.strip_prefix(links::SESSION) {
            let to = if self.lane { Go::Lane { session: session.into(), replace: Some(self.id.clone()) } } else { Go::Session(session.into()) };
            return nav::go(to, window, cx);
        }
        match link_kind(url) {
            LinkKind::Web | LinkKind::Mail => return self.open_outside(url.into(), cx),
            LinkKind::File | LinkKind::App => {}
            _ => return,
        }
        let cwd = if self.remote() { info.remote_cwd.unwrap_or_default() } else { info.cwd };
        match file_link(&cwd, url, "") {
            None => {}
            Some(FileTarget::Outside(_)) if self.remote() => {
                self.notice = "This file is outside the remote workspace.".into();
                cx.notify();
            }
            Some(FileTarget::Outside(file)) => files::outside::open(file, window, cx),
            Some(FileTarget::Inside(file)) => files::dialog::open_link(self.id.clone(), file, window, cx),
        }
    }

    // What a screen reader hears.

    /// The last announcement changes only on a change of status worth saying, so the live region speaks once.
    fn announce(&mut self, cx: &mut Context<Thread>) {
        let shown = &self.conversation.read(cx).shown;
        let next = self.said.next(Turn::of(shown), shown.ended);
        if next == self.said || self.saying.is_some() {
            return;
        }
        let wait = HOLD.saturating_sub(self.said_at.elapsed());
        if wait.is_zero() {
            (self.said, self.said_at) = (next, Instant::now());
            // The state may have gone on while it was held.
            return self.announce(cx);
        }
        self.saying = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.saying = None;
                this.said_at = Instant::now() - HOLD;
                this.announce(cx);
                cx.notify();
            });
        }));
    }

    fn speak(&mut self, records: &[ade_core::event::Record], cx: &mut Context<Thread>) {
        let level = prefs::get(cx).screen_reader_announcements;
        let words = speech::detail(records, level, &mut self.pending_speech);
        let begins = records.iter().any(|record| matches!(record.event, ade_core::event::Event::TurnStart));
        if !words.is_empty() || begins {
            self.spoken = (self.spoken.0 + 1, words.into());
            cx.notify();
        }
    }

    // Keys.

    /// The message field would move its caret by a page and keep the key.
    fn turn_page(&mut self, forward: bool, window: &Window, cx: &mut Context<Thread>) {
        let in_field = self.ground.read(cx).field.as_ref().is_some_and(|field| field.is_focused(window));
        if in_field && self.can_compose(cx) && self.served() {
            cx.stop_propagation();
            self.transcript.update(cx, |transcript, cx| transcript.scroll_page(forward, cx));
        }
    }

    /// The keys of the message field that move the transcript, once the field and its menus had them.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Thread>) {
        self.hint = None;
        let before = self.escaped.take();
        let in_field = self.ground.read(cx).field.as_ref().is_some_and(|field| field.is_focused(window));
        if !in_field || !self.can_compose(cx) || !self.served() {
            return;
        }
        let (key, keys) = (&event.keystroke, event.keystroke.modifiers);
        let transcript = self.transcript.clone();
        match key.key.as_str() {
            "o" if keys.control && !keys.alt && !keys.shift && !keys.platform => {
                cx.stop_propagation();
                if !event.is_held {
                    transcript.update(cx, |transcript, cx| transcript.toggle_details(cx));
                }
            }
            "down" if keys.alt && !keys.control && !keys.shift && !keys.platform => {
                cx.stop_propagation();
                transcript.update(cx, |transcript, cx| transcript.go_to_end(cx));
            }
            "escape" if !keys.modified() && !event.is_held && self.rewind.is_none() && self.picker.is_none() && !self.conversation.read(cx).working() => {
                if before.is_none_or(|before| before.elapsed() > AGAIN) {
                    self.escaped = Some(Instant::now());
                    if !self.conversation.read(cx).prompts().is_empty() {
                        self.hint = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(AGAIN).await;
                            let _ = this.update(cx, |this, cx| {
                                this.hint = None;
                                cx.notify();
                            });
                        }));
                    }
                } else if !self.conversation.read(cx).prompts().is_empty() {
                    cx.stop_propagation();
                    self.pick_prompt(window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn command(&mut self, command: &SharedString, window: &mut Window, cx: &mut Context<Thread>) -> bool {
        let transcript = self.transcript.clone();
        match command.as_ref() {
            "ade::FindInThread" => transcript.update(cx, |transcript, cx| transcript.find(window, cx)),
            "ade::PreviousTurn" => transcript.update(cx, |transcript, cx| transcript.step_turn(false, cx)),
            "ade::NextTurn" => transcript.update(cx, |transcript, cx| transcript.step_turn(true, cx)),
            "ade::ForkThread" if self.can_compose(cx) => self.fork(ForkRequest { turns: side::WHOLE, summary: false }, window, cx),
            "ade::ForkThread" => self.problem = "Open an active conversation to fork it.".into(),
            "ade::SideChat" if self.can_compose(cx) => self.side_chat(None, window, cx),
            "ade::SideChat" => self.problem = "Open an active conversation to start a side chat.".into(),
            "ade::CiteSelection" => {
                if !transcript.update(cx, |transcript, cx| transcript.cite_selection(cx)) {
                    toast_stack::show(Toast::warning("Select text in a response to cite it."), window, cx);
                }
            }
            "thread::ScrollUp" => transcript.update(cx, |transcript, cx| transcript.scroll_lines(-1., cx)),
            "thread::ScrollDown" => transcript.update(cx, |transcript, cx| transcript.scroll_lines(1., cx)),
            "thread::ScrollToTop" => transcript.update(cx, |transcript, cx| transcript.go_to_start(cx)),
            "thread::ScrollToBottom" => transcript.update(cx, |transcript, cx| transcript.go_to_end(cx)),
            _ if self.composer.is_some() => self.wish(Wish::Command(command.clone()), cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    // An agent with an interface of its own.

    fn restart(&mut self, chat: bool, window: &mut Window, cx: &mut Context<Thread>) {
        if std::mem::replace(&mut self.restarting, true) {
            return;
        }
        self.problem = SharedString::default();
        let id = self.id.clone();
        let done = host::call(
            move |app| async move {
                let (of, to) = (id.clone(), app.clone());
                let restart = move || ipc::restart_provider(to, of, Some(if chat { "chat" } else { "restart" }.into()), None);
                ade_host::shell::task::spawn_blocking(restart).await.map_err(|error| error.to_string())??;
                ipc::warm_session(app, id).await
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.restarting = false;
                this.wait_agent(cx);
                match done {
                    Ok(()) if !chat => this.generation += 1,
                    Ok(()) => {}
                    Err(error) => this.problem = if error.is_empty() { "Could not restart this agent.".into() } else { error.into() },
                }
                this.reload(cx);
                query::invalidate(data::SESSIONS, cx);
                cx.notify();
            });
        })
        .detach();
        self.wait_agent(cx);
        cx.notify();
    }

    /// The buttons of the agent's own interface wait while it is started anew.
    fn wait_agent(&self, cx: &mut Context<Thread>) {
        if let Some((_, terminal)) = &self.agent {
            terminal.update(cx, |terminal, cx| terminal.set_busy(self.restarting, cx));
        }
    }
}

impl Thread {
    /// The banner of a session that moves or has moved, anew once this window gave the session up or took it back.
    fn handoff(&mut self, session: &SessionInfo, window: &mut Window, cx: &mut Context<Thread>) -> Entity<Handoff> {
        let detached = self.left.is_some();
        if self.handoff.as_ref().is_none_or(|(left, _)| *left != detached) {
            self.handoff = Some((detached, cx.new(|cx| Handoff::banner(session.clone(), detached, window, cx))));
        }
        self.handoff.as_ref().expect("it was just made").1.clone()
    }
}

impl Focusable for Thread {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.ground.read(cx).field.clone().unwrap_or_else(|| self.focus.clone())
    }
}

impl TabContent for Thread {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }

    /// The transcript and the composer.
    fn areas(&self, cx: &App) -> Vec<tabs::Area> {
        let field = self.ground.read(cx).field.clone();
        let composer = self.composer.as_ref().map(|composer| composer.focus_handle(cx)).or(field.clone());
        let list = (!self.blank(cx)).then(|| self.transcript.focus_handle(cx)).map(|list| tabs::Area { first: Some(list.clone()), within: list });
        list.into_iter().chain(composer.map(|within| tabs::Area { within, first: field })).collect()
    }

    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match ask {
            Ask::Insert(insert) => self.wish(Wish::Insert(insert), cx),
            Ask::Focus => self.wish(Wish::Focus, cx),
            Ask::Command(command) => return self.command(&command, window, cx),
            _ => return false,
        }
        true
    }

    fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = shown;
        self.transcript.update(cx, |transcript, cx| transcript.show(shown, cx));
        if let Some((_, terminal)) = &self.agent {
            terminal.update(cx, |terminal, cx| terminal.show(shown, window, cx));
        }
        if shown {
            self.follow(window, cx);
        }
    }
}

// How it looks.

fn small(id: &'static str, label: impl Into<SharedString>, variant: Variant) -> Button {
    Button::new(id).variant(variant).size_of(Size::Sm).label(label)
}

/// Where the last line of `words` begins, set at 14 px in `room`.
fn last_line(words: &str, room: Pixels, window: &Window) -> usize {
    let mut start = words.rfind('\n').map_or(0, |at| at + 1);
    let rest = SharedString::from(words[start..].to_string());
    let line = window.text_system().shape_line(rest.clone(), px(14.), &[window.text_style().to_run(rest.len())], None);
    let (from, mut fits) = (start, start);
    for place in line_breaks(&rest) {
        let end = rest[..place].trim_end().len();
        if fits > start && line.x_for_index(end) - line.x_for_index(start - from) > room {
            start = fits;
        }
        fits = from + place;
    }
    start
}

impl Thread {
    /// "What should we work on?" over the project's name.
    fn welcome(&self, width: Pixels, window: &mut Window, cx: &mut Context<Thread>) -> AnyElement {
        let draft = self.facts.as_ref().map(|facts| facts.draft.clone()).unwrap_or_default();
        if self.info.as_ref().is_some_and(|info| is_scratch(&info.project)) && is_triage_prompt(&draft) {
            return triage::hero(window, cx);
        }
        let Some(info) = &self.info else { return div().into_any_element() };
        let last = info.project.rsplit(['/', '\\']).find(|part| !part.is_empty());
        let name: SharedString = if is_scratch(&info.project) { "No project".into() } else { last.map_or_else(|| info.folder.clone(), str::to_string).into() };
        let over = look(cx).surface_muted;
        let project = super::controls::plain_button("project", name.clone())
            .max_w_full()
            .rounded(radius::SM)
            .hover(move |button| button.bg(over))
            .child(page::text(div(), 500, 14., 20.).truncate().child(name))
            .on_click(|_, window, cx| nav::go(Go::Page(Page::Projects), window, cx));
        let project = crate::ui::kit::tooltip::tip(project, info.folder.clone().into());
        let group = sidebar::prefs::group_of(&self.id, cx).map(|group| {
            let mark = sidebar::marks::group_mark(group.icon.as_deref(), group.color.as_deref(), 13., cx);
            let name = div().min_w_0().truncate().child(group.name);
            page::text(div(), 400, 14., 20.).data("class", "welcome-group").flex().items_center().gap(page::px(6.)).max_w_full().text_color(look(cx).text_secondary).child(mark).child(name)
        });
        div()
            .id("welcome")
            .data("class", "welcome")
            .flex()
            .flex_col()
            .items_center()
            .gap(page::px(10.))
            .mx_auto()
            .mb(page::px(18.))
            .w(width)
            .children(group)
            .child(
                page::text(div(), 400, 30., 36.)
                    .id("question")
                    .role(Role::Heading)
                    .aria_level(1)
                    .w_full()
                    .text_center()
                    .child(crate::ui::kit::label::Label::new("What should we work on?").tracking(-0.025).balance()),
            )
            .child(project)
            .into_any_element()
    }

    fn setup(&self, window: &mut Window, cx: &mut Context<Thread>) -> Option<AnyElement> {
        let facts = self.facts.as_ref()?;
        let setup = facts.setup.as_deref()?;
        let (border, blocked) = (look(cx).border, self.blocked());
        let id = self.id.clone();
        let progress = (setup == "preparing").then(|| window.use_keyed_state("worktree", cx, |_, cx| job::Progress::new(id, cx)));
        let open = self.log_open.unwrap_or(blocked);
        let log = (!facts.log.is_empty()).then(|| {
            let label = if blocked { "Worktree setup failed" } else { "Setup log" };
            let head = super::controls::disclosure(
                "setup-log",
                open,
                None,
                label,
                false,
                look(cx).foreground,
                cx.listener(move |this, _, _, cx| {
                    this.log_open = Some(!open);
                    cx.notify();
                }),
            );
            let lines =
                open.then(|| text(div(), 400, 12., 16.).id("setup-text").data("tag", "pre").my(px(4.)).font_family(crate::look::mono_family(cx)).child(readable("setup-lines", facts.log.join("\n"))));
            div().id("setup-details").data("tag", "details").child(head).children(lines)
        });
        let skip = (blocked && !self.missing() && setup != "missing")
            .then(|| small("skip-setup", "Continue without setup", Variant::Secondary).on_click(cx.listener(|this, _, window, cx| this.resume_setup(window, cx))));
        let section = text(div(), 400, 14., 20.)
            .id("setup")
            .role(Role::Region)
            .aria_label("Worktree setup")
            .flex_none()
            .max_h(relative(0.28))
            .overflow_y_scroll()
            .border_b_1()
            .border_color(border)
            .px(px(16.))
            .py(px(8.))
            .children(progress)
            .children(log)
            .children(skip.map(|skip| div().flex().child(skip)));
        Some(section.into_any_element())
    }

    fn alerts(&self, banner: bool, wide: Pixels, window: &Window, cx: &mut Context<Thread>) -> Vec<AnyElement> {
        let mut alerts = Vec::new();
        let look = look(cx);
        let line = |id: &'static str| text(div(), 400, 14., 20.).id(id).flex_none().role(Role::Alert).px(px(16.)).py(px(8.)).text_color(look.danger);
        if let Some(error) = self.warm.error.clone().filter(|_| self.left.is_none() && !self.offline(cx) && !self.missing_agent() && !self.blocked() && !banner) {
            let retry = small("warm-again", "Retry", Variant::Ghost).on_click(cx.listener(|this, _, window, cx| this.warm(true, window, cx)));
            // The button stands in the text, after its last word.
            let last = last_line(&error, wide - px(32.), window);
            let words = SharedString::from(error[last..].to_string());
            let end = div().flex().flex_wrap().items_center().gap_x(px(4.)).child(div().min_w_0().child(words)).child(retry);
            alerts.push(line("warm-error").children((last > 0).then(|| div().child(SharedString::from(error[..last].trim_end().to_string())))).child(end).into_any_element());
        }
        if self.rewind.is_none() && !self.problem.is_empty() {
            alerts.push(line("problem").child(self.problem.clone()).into_any_element());
        }
        if self.hint.is_some() && !self.conversation.read(cx).working() {
            alerts
                .push(text(div(), 400, 12., 16.).id("rewind-hint").flex_none().role(Role::Status).text_center().text_color(look.text_secondary).child("Press Esc again to rewind").into_any_element());
        }
        if !self.notice.is_empty() {
            let dismiss = small("dismiss", "Dismiss", Variant::Ghost).on_click(cx.listener(|this, _, _, cx| {
                this.notice = SharedString::default();
                cx.notify();
            }));
            let note = div().flex().items_center().gap(px(8.)).child(pill::note("thread-notice", self.notice.clone(), false, cx)).child(dismiss);
            alerts.push(div().flex().flex_none().justify_center().my(px(8.)).child(note).into_any_element());
        }
        alerts
    }

    fn missing_folder(&self, cx: &mut Context<Thread>) -> Option<AnyElement> {
        let cwd = self.info.as_ref().filter(|_| self.missing())?.cwd.clone();
        let look = look(cx);
        let (busy, working, project) = (self.folder.choosing, self.conversation.read(cx).working(), self.project_folder());
        let choose = if project { "Change project folder" } else { "Choose folder" };
        let help = "Changing the project folder updates conversations using that folder. Continuing without a project moves only this conversation to a new empty folder.";
        let section = text(div(), 400, 14., 20.)
            .id("missing-folder")
            .role(Role::Region)
            .aria_label("Missing folder")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(look.border)
            .px(px(16.))
            .py(px(8.))
            .child(div().id("missing").role(Role::Alert).flex_1().min_w_0().child(format!("Folder {cwd} is missing.")))
            .child(small("check-again", "Check again", Variant::Secondary).disabled(busy).on_click(cx.listener(|this, _, window, cx| this.check_again(window, cx))))
            .child(small("choose-folder", choose, Variant::Secondary).disabled(busy || working).on_click(cx.listener(|this, _, window, cx| this.recover(false, window, cx))))
            .child(small("no-project", "Continue without project", Variant::Secondary).disabled(busy || working).on_click(cx.listener(|this, _, window, cx| this.recover(true, window, cx))))
            .when(project, |section| section.child(text(div(), 400, 12., 16.).w_full().text_color(look.text_muted).child(help)))
            .when(!self.folder.error.is_empty(), |section| section.child(div().id("folder-error").role(Role::Status).w_full().child(self.folder.error.clone())));
        Some(section.into_any_element())
    }

    fn change_clone(&mut self, clone: &Unfinished, discard: bool, window: &mut Window, cx: &mut Context<Thread>) {
        if std::mem::replace(&mut self.changing_clone, true) {
            return;
        }
        self.problem = SharedString::default();
        let (path, cancels) = (clone.path.clone(), clone.cancels);
        if discard {
            // Without the clone nothing holds the messages that wait, and they must not go to an empty checkout.
            let others = self.sessions.data(cx).into_iter().flat_map(|list| list.iter()).filter(|session| session.project == path).map(|session| session.id.clone());
            let held: Vec<String> = others.chain([self.id.clone()]).collect();
            held.iter().for_each(|id| crate::ui::composer::pause_queue(id, cx));
        }
        let changed = host::call(
            move |app| async move {
                use ade_host::project_sources::{project_clone_cancel, project_clone_discard, project_clone_retry};
                match (discard, cancels) {
                    (true, _) => project_clone_discard(app, path).await,
                    (_, true) => project_clone_cancel(app, path).await.map(drop),
                    _ => project_clone_retry(app, path).await.map(drop),
                }
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                this.changing_clone = false;
                if let Err(error) = changed {
                    this.problem = if error.is_empty() { "Could not change the clone. Your draft is still here. Try again.".into() } else { error.into() };
                }
                query::invalidate("clones", cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ask_discard(&mut self, clone: Unfinished, window: &mut Window, cx: &mut Context<Thread>) {
        let me = cx.weak_entity();
        Dialog::new(move |handle, _, _| {
            let (cancel, close, me, clone) = (handle.clone(), handle.clone(), me.clone(), clone.clone());
            let path = clone.path.clone();
            let discard = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                close.close(window, cx);
                let _ = me.update(cx, |this, cx| {
                    // Another clone may have taken its place since the question was asked.
                    if this.clone_of(cx).is_some_and(|now| !now.cancels && (&now.path, now.started_at) == (&clone.path, clone.started_at)) {
                        this.change_clone(&clone, true, window, cx);
                    }
                });
            };
            let buttons = div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.))
                .child(Button::new("cancel").variant(Variant::Secondary).label("Cancel").on_click(move |_, window, cx| cancel.close(window, cx)))
                .child(Button::new("discard").variant(Variant::Primary).label("Discard clone").on_click(discard));
            let header =
                Header::new(handle).title("Discard unfinished clone?").description("This removes the incomplete checkout. The project, folder and draft will stay. Queued messages will pause.");
            div().child(header).child(dialog::body().child(div().mb(px(12.)).child(path)).child(buttons))
        })
        .open(window, cx);
    }

    fn clone_banner(&self, clone: Unfinished, cx: &mut Context<Thread>) -> AnyElement {
        let act = if clone.cancels { "Cancel clone" } else { "Retry clone" };
        let (first, second) = (clone.clone(), clone.clone());
        let discard = (!clone.cancels).then(|| {
            small("discard-clone", "Discard clone", Variant::Secondary).disabled(self.changing_clone).on_click(cx.listener(move |this, _, window, cx| this.ask_discard(first.clone(), window, cx)))
        });
        text(div(), 400, 14., 20.)
            .id("clone")
            .role(Role::Region)
            .aria_label("Repository clone")
            .mx_auto()
            .flex()
            .flex_none()
            .w_full()
            .max_w(px(768.))
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .child(
                div()
                    .id("clone-says")
                    .role(if clone.failed { Role::Alert } else { Role::Status })
                    .flex_1()
                    .min_w_0()
                    .child(text(div(), 700, 14., 20.).child(clone.title.clone()))
                    .child(clone.description.clone()),
            )
            .children(discard)
            .child(small("change-clone", act, Variant::Secondary).disabled(self.changing_clone).on_click(cx.listener(move |this, _, window, cx| this.change_clone(&second, false, window, cx))))
            .into_any_element()
    }

    fn left_note(&self, left: Left, cx: &mut Context<Thread>) -> AnyElement {
        let (words, label) = match left {
            Left::Stopped => ("Session stopped.", "Resume session"),
            Left::Running => ("Detached. Your session is still running.", "Reconnect"),
        };
        let back = !(left == Left::Stopped && self.private());
        let button = back.then(|| small("come-back", label, Variant::Primary).on_click(cx.listener(|this, _, window, cx| this.come_back(window, cx))));
        text(div(), 400, 14., 20.).mx_auto().flex().flex_none().items_center().gap(px(12.)).p(px(16.)).child(div().id("left").role(Role::Status).child(words)).children(button).into_any_element()
    }

    fn offline_pill(&self, cx: &mut Context<Thread>) -> AnyElement {
        let busy = self.warm.running.is_some();
        let error = self.warm.error.as_ref().map(|error| format!(" {error}")).unwrap_or_default();
        let words = format!("This thread is read-only. Your draft is saved here.{error}");
        let again = small("reconnect", "Reconnect", Variant::Secondary).disabled(busy).on_click(cx.listener(|this, _, window, cx| this.warm(true, window, cx)));
        let me = cx.weak_entity();
        let pill = Pill::new("offline", if busy { "Reconnecting…" } else { "Disconnected" }).icon(if busy { "loader" } else { "circle-alert" }).open(!self.offline_folded).on_toggle(move |_, cx| {
            let _ = me.update(cx, |this, cx| {
                this.offline_folded = !this.offline_folded;
                cx.notify();
            });
        });
        let line = div().flex().items_center().gap(px(12.)).px(px(4.)).child(div().flex_1().min_w_0().child(words)).child(again);
        div().id("offline-note").role(Role::Status).flex().flex_none().flex_col().pb(px(16.)).child(pill.child(line)).into_any_element()
    }

    /// The conversation before a `/clear`: that it is being read, or what it changed.
    fn previous(&self, cx: &mut Context<Thread>) -> Option<AnyElement> {
        let conversation = self.conversation.read(cx);
        let previous = conversation.previous().filter(|_| self.left.is_none() && self.warm.up && self.facts.as_ref().is_some_and(|facts| facts.earlier))?.clone();
        let look = look(cx);
        let line = |id: &'static str| text(div(), 400, 12., 16.).id(id).flex().flex_none().items_center().justify_center().gap(px(8.)).px(px(16.)).py(px(4.));
        if let Some(error) = previous.error(cx).cloned() {
            let retry = small("previous-again", "Retry", Variant::Ghost).on_click(move |_, _, cx| previous.update(cx, |previous, cx| previous.refetch(cx)));
            return Some(line("previous-error").role(Role::Alert).child(error).child(retry).into_any_element());
        }
        let Some(history) = previous.data(cx).cloned() else {
            return Some(line("previous-loading").role(Role::Status).text_color(look.text_secondary).child("Loading earlier messages…").into_any_element());
        };
        let changes = history.changes.as_ref()?;
        let (shown, truncated): (SharedString, bool) = (changes.text.clone().into(), changes.truncated);
        let open = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            let shown = shown.clone();
            Dialog::new(move |handle, window, cx| {
                let done = handle.clone();
                let code = text(div(), 400, 12., 20.)
                    .id("previous-text")
                    .min_h(px(32.))
                    .flex_1()
                    .overflow_scroll()
                    .font_family(crate::look::mono_family(cx))
                    .whitespace_nowrap()
                    .child(readable("previous-changes", shown.clone()));
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .max_h(window.viewport_size().height * 0.72)
                    .when(truncated, |body| body.child(div().id("truncated").role(Role::Status).child("Some changes could not be displayed.")))
                    .child(code)
                    .child(div().flex().justify_end().child(small("done", "Done", Variant::Primary).on_click(move |_, window, cx| done.close(window, cx))));
                div().child(Header::new(handle).title("Previous changes").description("Read-only changes saved before the new conversation.")).child(dialog::body().child(body))
            })
            .w(px(800.))
            .max_w(window.viewport_size().width * 0.94)
            .open(window, cx);
        };
        Some(line("previous-changes").px(px(0.)).py(px(0.)).child(small("view-previous", "View previous changes", Variant::Ghost).on_click(open)).into_any_element())
    }

    /// The agent's own interface, in place of a transcript.
    fn interface(&mut self, window: &mut Window, cx: &mut Context<Thread>) -> Option<AnyElement> {
        let shows = self.facts.as_ref().is_some_and(|facts| facts.terminal() && !facts.is("preparing"));
        let shows = shows && !self.blocked() && self.left.is_none() && self.warm.error.is_none() && self.clone_of(cx).is_none();
        // Its program ends with the view that shows it.
        if !shows || !self.warm.up {
            self.agent = None;
            return shows.then(|| div().id("connecting").role(Role::Status).child("Connecting terminal…").into_any_element());
        }
        let facts = self.facts.as_ref()?;
        let act = |chat: bool| {
            let me = cx.weak_entity();
            let act: super::reply::Close = Rc::new(move |window, cx| drop(me.update(cx, |this, cx| this.restart(chat, window, cx))));
            act
        };
        let claude = facts.command.get(1).and_then(|program| program.rsplit(['/', '\\']).next()) == Some("claude");
        // A new name is a new terminal.
        let name = format!("agent-{}-{}", self.view, self.generation);
        if self.agent.as_ref().is_none_or(|(shown, _)| *shown != name) {
            let agent = AgentView { session: self.id.clone(), cwd: self.info.as_ref().map(|info| info.cwd.clone()), resume: claude.then(|| act(true)), restart: act(false) };
            let terminal = cx.new(|cx| Terminal::agent(name.clone(), agent, window, cx));
            terminal.update(cx, |terminal, cx| terminal.show(self.visible, window, cx));
            self.agent = Some((name, terminal));
        }
        let shown = self.agent.as_ref().map(|(_, terminal)| terminal.clone())?;
        let problem = (!self.problem.is_empty()).then(|| div().id("problem").role(Role::Alert).child(self.problem.clone()));
        Some(div().size_full().flex().flex_col().children(problem).child(div().flex_1().min_h_0().child(shown)).into_any_element())
    }

    fn measure(&self, cx: &Context<Thread>) -> impl IntoElement + use<> {
        let (size, me) = (self.size.clone(), cx.weak_entity());
        canvas(
            move |bounds, window, cx| {
                if size.replace(bounds.size) != bounds.size {
                    window.draw_again();
                    let me = me.clone();
                    window.defer(cx, move |_, cx| drop(me.update(cx, |_, cx| cx.notify())));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

/// A part of the column that keeps its height.
fn slot(part: AnyElement) -> Div {
    div().flex().flex_none().flex_col().child(part)
}

impl Render for Thread {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Thread>) -> impl IntoElement {
        let inset = if self.lane { px(0.) } else { px(self.window.read(cx).inset) };
        let name = if self.lane { format!("lane-{}", self.id) } else { "chat".into() };
        let ground =
            div().id(if self.lane { "lane" } else { "chat" }).data("testid", name).data("thread", &self.id).relative().size_full().track_focus(&self.focus).on_key_down(cx.listener(Self::key));
        let ground = ground
            .capture_action(cx.listener(|this, _: &MovePageUp, window, cx| this.turn_page(false, window, cx)))
            .capture_action(cx.listener(|this, _: &MovePageDown, window, cx| this.turn_page(true, window, cx)));
        if let Some(interface) = self.interface(window, cx) {
            return ground.pr(inset).child(interface);
        }
        let area = self.size.get();
        let (wide, tall) = (area.width - inset, area.height);
        let column = column(wide, look(cx).choice.chat_width);
        let blank = self.blank(cx);
        let clone = self.clone_of(cx);
        let (moves, session, read) = (self.moves(), self.info.clone(), self.facts.is_some());
        let served = self.served();

        let mut top: Vec<AnyElement> = self.head.iter().map(|head| slot(head.clone().into_any_element()).into_any_element()).collect();
        if !self.lane {
            // The page's heading, for a screen reader alone.
            let title = session.as_ref().map(|session| session.title.clone()).filter(|title| !title.is_empty()).unwrap_or_else(|| "Agent".into());
            top.push(div().id("name").role(Role::Heading).aria_level(1).aria_label(title).absolute().size(px(1.)).into_any_element());
        }
        top.push(live_region("said", self.said.ended * 8 + self.said.status as usize, self.said.text.into()).into_any_element());
        top.push(live_region("turn-detail", self.spoken.0, self.spoken.1.clone()).into_any_element());
        top.extend(self.setup(window, cx));
        top.extend(self.alerts(clone.is_some(), wide, window, cx));
        if let Some(session) = &session {
            if transferred(session) {
                top.push(slot(self.handoff(session, window, cx).into_any_element()).into_any_element());
            } else if served && self.left.is_none() && !self.private() && session.remote_host.is_none() && !self.offline(cx) {
                top.push(slot(self.proposal.clone().into_any_element()).into_any_element());
            }
        }
        top.extend(self.previous(cx));
        if self.left.is_none() && moves.is_none() {
            top.extend(self.crew.iter().map(|crew| slot(neutral(crew.clone()).into_any_element()).into_any_element()));
        }

        let error = self.conversation.read(cx).error(cx).map(|error| text(div(), 400, 14., 20.).id("records-error").role(Role::Alert).p(px(16.)).text_color(look(cx).danger).child(error));
        let transcript = if blank {
            div().flex_none().children(error).child(self.welcome(column, window, cx))
        } else {
            let list = div().flex_1().min_h_0().child(self.transcript.clone());
            div().relative().flex().flex_col().flex_1().min_h_0().children(error).child(list)
        };

        let mut under: Vec<AnyElement> = self.missing_folder(cx).into_iter().collect();
        let working = self.conversation.read(cx).working();
        if working && self.left.is_none() && self.visible {
            under.extend(self.subagents.draw(&self.id, cx.weak_entity(), cx));
        }
        under.push(slot(self.requests.clone().into_any_element()).into_any_element());
        let open = read && clone.is_none() && !self.blocked();
        if open && self.visible && self.left.is_none() && !self.private() && !self.remote() {
            under.extend(providers::mcp_sign_in_card(&self.id, window, cx).map(|part| slot(part).into_any_element()));
        }
        if open && !served {
            let revision = self.conversation.read(cx).shown.thread.limits_revision;
            under.extend(providers::usage_limit(&self.id, working, revision, window, cx).map(|part| slot(part).into_any_element()));
        }
        if let Some(clone) = clone {
            under.push(self.clone_banner(clone, cx));
        }
        if let Some(left) = self.left {
            under.push(self.left_note(left, cx));
        }
        let offline = self.offline(cx);
        if self.left.is_none() && moves.is_none() && offline {
            under.push(self.offline_pill(cx));
        }
        if let Some(block) = &moves {
            under.push(text(div(), 400, 14., 20.).id("moved").flex_none().role(Role::Status).mx_auto().p(px(16.)).text_color(look(cx).text_secondary).child(block.clone()).into_any_element());
        }
        let take = self.can_compose(cx).then(|| {
            let me = cx.weak_entity();
            let take: super::reply::Run = Rc::new(move |text, _, cx| drop(me.update(cx, |this, cx| this.wish(Wish::Append(text), cx))));
            take
        });
        under.extend(bots::answers(&self.id, take, window, cx).map(|part| slot(part).into_any_element()));
        if moves.is_none() && self.left.is_none() && read {
            under.push(slot(neutral(self.now.clone()).into_any_element()).into_any_element());
            if open && !offline {
                under.extend(self.idle.iter().map(|idle| slot(idle.clone().into_any_element()).into_any_element()));
            }
            under.extend(self.composer.iter().map(|composer| {
                let most = if composer.read(cx).asks() { 0.85 } else { 0.65 };
                let field = div().mx_auto().flex().flex_none().flex_col().w(column).max_h(relative(most)).when(!blank, |field| field.pt(page::px(8.)).pb(page::px(24.)));
                field.child(neutral(composer.clone())).into_any_element()
            }));
        }
        let backdrop = blank.then(|| backdrop::behind(column, inset, window, cx)).flatten();
        let ends = (tall - page::px(340.)).clamp(px(0.), page::px(100.));
        let body = div()
            .data("class", "chat-body")
            .data("empty", blank)
            .relative()
            .size_full()
            .pr(inset)
            .flex()
            .flex_col()
            .when(blank, |body| body.justify_center().pb(ends))
            .children(backdrop)
            .children(top)
            .child(transcript)
            .children(under);
        // The sidebar and the files take what is dropped on them, the window what no part of it takes.
        let id = self.id.clone();
        ground
            .when(self.composer.is_some(), |ground| ground.on_drop(move |dropped: &ExternalPaths, window, cx| crate::ui::composer::attach(&id, dropped.paths().to_vec(), window, cx)))
            .child(self.measure(cx))
            .child(elements::hook(body, Hook::Chat, cx))
    }
}

/// What a session is (the Overview tab): its folder, branch and agent.
pub struct Overview {
    id: String,
    sessions: Held<Vec<SessionInfo>>,
    focus: FocusHandle,
    _watched: Subscription,
}

impl Overview {
    pub fn new(session: String, _: &mut Window, cx: &mut Context<Overview>) -> Overview {
        let sessions = data::sessions(cx);
        let watched = query::watch(&sessions, cx);
        Overview { id: session, sessions, focus: cx.focus_handle(), _watched: watched }
    }
}

impl Focusable for Overview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TabContent for Overview {}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Overview>) -> impl IntoElement {
        let ground = text(div(), 400, 14., 20.).id("overview").track_focus(&self.focus).size_full().overflow_y_scroll().p(px(20.));
        let Some(session) = self.sessions.data(cx).and_then(|list| list.iter().find(|session| session.id == self.id).cloned()) else {
            return ground.child("Select a session");
        };
        let muted = look(cx).text_secondary;
        let title: SharedString = if session.title.is_empty() { i18n::tr("New session", cx) } else { session.title.clone().into() };
        let agent = session.command.first().filter(|program| !program.is_empty()).cloned().unwrap_or_else(|| "agent".into());
        let facts = [("Folder", Some(session.folder.clone())), ("Branch", session.branch.clone()), ("Agent", Some(agent))];
        let lines = facts.into_iter().filter_map(|(label, value)| {
            let value = value.filter(|value| !value.is_empty())?;
            Some(div().child(text(div(), 400, 12., 16.).mb(px(4.)).text_color(muted).child(label)).child(readable(label, value)))
        });
        ground.child(text(div(), 500, 14., 20.).mb(px(20.)).child(title)).child(div().flex().flex_col().gap(px(16.)).children(lines))
    }
}

/// The chat while no thread is in front of it, though there are some (`NoActiveThreadState`).
pub fn none_active(_: &mut App) -> AnyElement {
    let state = crate::ui::kit::empty_state::EmptyState::new("none-active", "Pick a thread to continue").description("Select an existing thread or create a new one to get started.");
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(div().id("no-thread").data("testid", "chat").role(Role::Region).aria_label("No active thread").w_full().max_w(px(512.)).px(px(32.)).py(px(48.)).child(state))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_keeps_a_gutter_that_grows_with_the_pane() {
        let wide = |width: f32, choice| f32::from(column(px(width), choice));
        assert_eq!(wide(300., ChatWidth::Comfortable), 276.);
        assert_eq!(wide(600., ChatWidth::Comfortable), 528.);
        assert_eq!(wide(1200., ChatWidth::Comfortable), 736.);
        assert_eq!(wide(1200., ChatWidth::Wide), 960.);
        assert_eq!(wide(1200., ChatWidth::Full), 1104.);
        assert_eq!(wide(0., ChatWidth::Full), 0.);
    }

    #[test]
    fn a_thread_that_moves_closes_the_field_and_one_with_fewer_permissions_does_not() {
        let session = |transfer: serde_json::Value| {
            let mut session = super::super::tests::session("a");
            session.transfer = serde_json::from_value(transfer).unwrap();
            session
        };
        assert_eq!(move_block(&session(serde_json::Value::Null)), None);
        let pending = session(serde_json::json!({"movePending": "studio"}));
        assert_eq!(move_block(&pending).as_deref(), Some("Moving to studio"));
        let limited = session(serde_json::json!({"maxMode": "ask"}));
        assert_eq!((move_block(&limited), transferred(&limited)), (None, true));
    }
}
