//! A session: its stored events, the agent process it owns, and what the composer needs to know of it.

use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::task::Poll;
use std::time::{Duration, Instant};

use base64::Engine as _;
use gpui_kit::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use serde_json::{Value, json};

use crate::agents::{self, Agent, Launch};
use crate::event::{self, Command, ConfigOption, Event, Record};
use crate::store::{Log, SessionMeta, Store, now_ms};
use crate::turn::{Effect, Turn};
use crate::wake::{self, Reaction, Wake};

/// Mechanic 1: after a batch of agent events commits, the next waits this long, so a burst commits once a frame.
const FRAME: Duration = Duration::from_millis(16);
/// A start shorter than this shows no banner, so a warm or fast agent does not flash one.
const STARTING_BANNER_AFTER: Duration = Duration::from_millis(500);

pub struct Session {
    pub meta: SessionMeta,
    pub records: Vec<Record>,
    pub config: Vec<ConfigOption>,
    pub commands: Vec<Command>,
    /// Context tokens used and the window's size, from the last `usage_update`.
    pub usage: Option<(u64, u64)>,
    /// The session's cost so far in dollars, from the last `usage_update` that carried one.
    pub cost: Option<f64>,
    /// The account's usage limits as the agent last reported them.
    pub limits: Option<crate::event::Limits>,
    /// The version the running agent reported, empty before it starts.
    pub agent_version: String,
    /// The Turn state folded from `records`.
    pub turn: Turn,
    /// Shown in the window: a turn that ends here is read, and the agent does not hibernate.
    visible: bool,
    hibernation: Option<Task<()>>,
    /// A `terminal` agent's TUI works: its prompts end at once, so its turns show only in its hooks or title.
    tui_working: bool,
    /// The next start loads the agent session through `session/load`, so the chat shows what ran in the TUI.
    replay: bool,
    /// The model a switch to another agent asked for, set once that agent lists its models.
    wanted_model: Option<String>,
    /// The mode a child session was started in, set once its agent lists its modes.
    wanted_mode: Option<String>,
    _tui_watch: Option<Task<()>>,
    store: Rc<RefCell<Store>>,
    log: Log,
    agent: Option<Rc<Agent>>,
    /// Closed when a start in progress ends; each caller that wants the agent waits on it. With the time the start began.
    starting: Option<(async_channel::Receiver<()>, Instant)>,
    /// Closed when the session's worktree is set up (mechanic 21); the agent starts, and so the first prompt goes, after.
    setup: Option<async_channel::Receiver<()>>,
    /// Why the agent must not start: the session closed, or its worktree was not created. A start waiting on the
    /// setup gate gives up with it.
    refused: Option<String>,
    /// Diff comments not yet sent to the agent.
    pub comments: Vec<crate::review::Comment>,
    /// The setup script's last lines while the worktree is created, for the setup card; not kept.
    pub setup_output: Vec<String>,
    /// The `gh` program; tests point it at a fake one.
    pub gh: String,
    /// Polls the pull request of `meta.wake` while it is set.
    watch: Option<Task<()>>,
    /// The ids of the background commands whose exit wakes the session.
    background: Vec<String>,
    events: async_channel::Sender<Event>,
    _intake: Task<()>,
}

/// The records in this range were appended.
pub struct Appended(pub Range<usize>);

/// `Session::setup_output` changed.
pub struct SetupOutput;

/// The user stopped the session's turn; its children stop with it.
pub struct Stopped;

pub use crate::turn::Queued;

/// One glyph each in the sidebar. The order is the attention order: what needs the user sorts first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    NeedsYou,
    Failed,
    Done,
    Working,
    /// Sleeping on its pull request: a watch wakes it.
    Waiting,
    Starting,
    Idle,
    Asleep,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::NeedsYou => "Needs you",
            Status::Failed => "Failed",
            Status::Done => "Done",
            Status::Working => "Working",
            Status::Waiting => "Waiting",
            Status::Starting => "Starting",
            Status::Idle => "Idle",
            Status::Asleep => "Asleep",
        }
    }

    /// The status of a session that is not open: what its index record says.
    pub fn of(meta: &SessionMeta) -> Status {
        if meta.failed {
            Status::Failed
        } else if meta.unread {
            Status::Done
        } else if meta.wake.is_some() {
            Status::Waiting
        } else if meta.asleep {
            Status::Asleep
        } else {
            Status::Idle
        }
    }
}

/// Why a session waits on the user. System notifications, the Dock badge, the bell and the attention pill all read it
/// through `waiting`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    NeedsYou,
    /// A turn ended while the session was not shown, and it has not been shown since.
    Finished,
}

/// Each session that waits on the user, with why, in the index's order. An open session answers from its records, any
/// other from its index record: only a running agent can wait on a request.
pub fn waiting(store: &Store, open: &[gpui_kit::Entity<Session>], cx: &gpui_kit::App) -> Vec<(String, Attention)> {
    let mut waiting = Vec::new();
    for meta in store.sessions().into_iter().filter(|meta| !meta.archived) {
        let session = open.iter().map(|session| session.read(cx)).find(|session| session.meta.id == meta.id);
        if session.is_some_and(Session::waits_on_user) {
            waiting.push((meta.id, Attention::NeedsYou));
        } else if session.map_or(meta.unread, |session| session.meta.unread) {
            waiting.push((meta.id, Attention::Finished));
        }
    }
    waiting
}

impl EventEmitter<Appended> for Session {}
impl EventEmitter<SetupOutput> for Session {}
impl EventEmitter<Stopped> for Session {}

/// The setup script's lines the setup card keeps and shows: the last ones.
pub const SETUP_LINES: usize = 12;
/// A side turn (a title, a branch name, a commit message, a pull request) that runs past this is stopped.
pub const SIDE_TURN_LIMIT: Duration = Duration::from_secs(120);
/// ADR 0004: at most this many child sessions per session on one computer.
pub const MAX_CHILDREN: usize = 8;

impl Session {
    pub fn open(store: Rc<RefCell<Store>>, meta: SessionMeta, cx: &mut Context<Session>) -> Result<Session, String> {
        let (mut log, records) = store.borrow().open_session(&meta.id)?;
        let mut records = event::retire(records);
        let mut turn = Turn::of(&records);
        // Mechanic 6: a Turn a crash or a quit left open ends as aborted; the index learns it at the next save.
        if turn.open {
            let seq = records.last().map_or(0, |record| record.seq + 1);
            let aborted = Record { seq, at: now_ms(), event: Event::TurnEnd { stop_reason: "aborted".into(), tokens: None } };
            log.append(std::slice::from_ref(&aborted))?;
            turn.apply(std::slice::from_ref(&aborted), false);
            records.push(aborted);
        }
        let (events, intake) = intake(cx);
        let mut session = Session {
            meta,
            records: Vec::new(),
            config: Vec::new(),
            commands: Vec::new(),
            usage: None,
            cost: None,
            limits: None,
            agent_version: String::new(),
            turn,
            visible: false,
            hibernation: None,
            tui_working: false,
            replay: false,
            wanted_model: None,
            wanted_mode: None,
            _tui_watch: None,
            store,
            log,
            agent: None,
            starting: None,
            setup: None,
            refused: None,
            comments: Vec::new(),
            setup_output: Vec::new(),
            gh: "gh".into(),
            watch: None,
            background: Vec::new(),
            events,
            _intake: intake,
        };
        for record in &records {
            session.note(&record.event);
        }
        // A stored version names a process that has exited; the next start reports its own.
        session.agent_version.clear();
        session.records = records;
        session.meta.working = false;
        // A new session starts under its agent's account and in its default mode.
        if session.records.is_empty() {
            let own = session.agent_settings();
            if session.meta.account.is_empty() {
                session.meta.account = own.account;
            }
            session.wanted_mode = Some(own.mode).filter(|mode| !mode.is_empty());
            let policy = session.store.borrow().policy.max_mode.clone();
            if let Some(mode) = session.wanted_mode.as_deref().filter(|mode| !policy.is_empty() && !event::mode_within(mode, &policy)) {
                session.refused = Some(format!("{} caps the permission mode at {policy}; this agent's settings start it in {mode}.", crate::policy::PATH));
            }
        }
        // ADR 0006: a session server that runs on without the window shows what it did meanwhile.
        if agents::attaches(&command_of(&session.meta)) && agents::attach::serving(&command_of(&session.meta), &session.meta.agent_session) {
            cx.spawn(async move |this, cx| {
                if let Err(error) = agent(this.clone(), cx).await {
                    let _ = this.update(cx, |session, cx| session.push(vec![Event::Error { text: error }], cx));
                }
            })
            .detach();
        }
        Ok(session)
    }

    pub fn new_meta(cwd: &str, command: Vec<String>) -> SessionMeta {
        // The count keeps two sessions made in one millisecond, as a coordinator's crew, apart.
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        SessionMeta { id: format!("{:x}{:x}{made:x}", now_ms(), std::process::id()), cwd: cwd.into(), command, updated: now_ms(), ..SessionMeta::default() }
    }

    pub fn working(&self) -> bool {
        self.turn.open
    }

    /// The loosest mode the session may run in, the tighter of its parent's and the policy's; empty for none.
    pub fn max_mode(&self) -> String {
        crate::policy::tighter(&self.meta.max_mode, &self.store.borrow().policy.max_mode)
    }

    /// The agent's options with the modes past `max_mode` left out, which the pickers offer.
    pub fn offered(&self) -> Vec<ConfigOption> {
        let max = self.max_mode();
        let mut options = self.config.clone();
        for option in options.iter_mut().filter(|option| option.category == "mode" && !max.is_empty()) {
            option.choices.retain(|choice| choice.value == option.current || event::mode_within(&choice.value, &max));
        }
        options
    }

    /// The permission mode the agent runs in, empty when it has no mode picker.
    pub fn mode(&self) -> &str {
        self.config.iter().find(|option| option.category == "mode").map_or("", |option| &option.current)
    }

    /// The record of a child session in `cwd` on `command`, to start in `mode`. ADR 0004: one generation, at most
    /// `MAX_CHILDREN` per session, and never a mode looser than this session's.
    pub fn child_meta(&self, cwd: &str, command: Vec<String>, mode: &str) -> Result<SessionMeta, String> {
        if !self.meta.parent.is_empty() {
            return Err("A child session cannot start sessions of its own.".into());
        }
        let children = self.store.borrow().sessions().iter().filter(|meta| meta.parent == self.meta.id && !meta.archived).count();
        if children >= MAX_CHILDREN {
            return Err(format!("A session runs at most {MAX_CHILDREN} child sessions."));
        }
        if !event::mode_within(mode, self.mode()) {
            return Err(format!("A child cannot run in {mode}: this session runs in {}.", self.mode()));
        }
        Ok(SessionMeta { parent: self.meta.id.clone(), max_mode: self.mode().to_string(), ..Session::new_meta(cwd, command) })
    }

    /// The reply of the last turn when it ended on its own with nothing queued: what a child reports to its parent.
    pub fn final_report(&self) -> Option<String> {
        let ended = self.records.iter().rev().find_map(|record| match &record.event {
            Event::TurnEnd { stop_reason, .. } => Some(stop_reason.as_str()),
            _ => None,
        });
        if ended != Some("end_turn") || !self.turn.queued.is_empty() {
            return None;
        }
        let prompt = self.records.iter().rposition(|record| matches!(record.event, Event::User { .. }))?;
        let mut reply = String::new();
        for record in &self.records[prompt..] {
            if let Event::AgentText { text } = &record.event {
                reply.push_str(text);
            }
        }
        Some(reply.trim().to_string()).filter(|reply| !reply.is_empty())
    }

    /// The events of the first `turns` turns and what came before them: a fork's copy. A turn the copy cuts open is
    /// closed, so the fork does not show it as aborted.
    pub fn fork_events(&self, turns: usize) -> Vec<Event> {
        let end = self.records.iter().enumerate().filter(|(_, record)| matches!(record.event, Event::User { .. })).nth(turns).map_or(self.records.len(), |(at, _)| at);
        // Without `Started`, which names the agent session the copy must not resume, and without the source's title.
        let copied = |record: &&Record| !matches!(record.event, Event::Started { .. } | Event::Replay | Event::Title { .. });
        let mut events: Vec<Event> = self.records[..end].iter().filter(copied).map(|record| record.event.clone()).collect();
        if Turn::of(&self.records[..end]).open {
            events.push(Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None });
        }
        events
    }

    /// "Rewind to here" on the `nth` prompt shown: that prompt and all after it are retired (mechanic 5), the agent
    /// session is let go, and the next prompt starts a new one with the history that is left. The prompt's text.
    pub fn rewind(&mut self, nth: usize, cx: &mut Context<Session>) -> Option<String> {
        if self.working() {
            return None;
        }
        let (from, text) = self
            .records
            .iter()
            .filter_map(|record| match &record.event {
                Event::User { text, .. } => Some((record.seq, text.clone())),
                _ => None,
            })
            .nth(nth)?;
        self.release_agent();
        self.meta.agent_session.clear();
        self.meta.handoff = true;
        self.push(vec![Event::Rewind { from }], cx);
        self.save_meta();
        Some(text)
    }

    /// Sets the mode once the agent lists its modes; a child's start calls it with the mode `child_meta` allowed.
    pub fn want_mode(&mut self, mode: String) {
        self.wanted_mode = Some(mode);
    }

    /// The permission request or question the agent waits on, if any: the "needs you" card.
    pub fn needs_you(&self) -> Option<&Event> {
        self.turn.request()
    }

    /// What the sidebar row says under the title: the worktree creation's step, the request the agent waits on, else
    /// the tool call it runs.
    pub fn doing(&self) -> Option<String> {
        if self.setting_up() {
            let step = self.records.iter().rev().find_map(|record| match &record.event {
                Event::Notice { text } => Some(text.clone()),
                _ => None,
            });
            return Some(step.unwrap_or_else(|| "Creating the worktree".into()));
        }
        match self.needs_you() {
            Some(Event::Permission { title, .. }) => return Some(title.clone()),
            Some(Event::Question { message, .. }) => return Some(message.clone()),
            _ => {}
        }
        if let Some(question) = self.gate() {
            return Some(question.to_string());
        }
        self.turn.tool().map(String::from).or_else(|| self.meta.wake.as_ref().map(crate::wake::Wake::status))
    }

    /// The coordinator's decision gate the user has not answered yet.
    pub fn gate(&self) -> Option<&str> {
        self.turn.gate()
    }

    /// The agent waits on a request, or a coordinator on a decision.
    pub fn waits_on_user(&self) -> bool {
        self.needs_you().is_some() || self.gate().is_some()
    }

    /// The session pushed its branch: it sleeps on the branch's pull request, and as the last to push gets its events.
    pub fn watch(&mut self, cx: &mut Context<Session>) {
        self.meta.pushed = now_ms();
        if self.meta.wake.is_none() {
            self.meta.wake = Some(Wake::new(now_ms()));
        }
        self.save_meta();
        self.poll_watch(cx);
        cx.notify();
    }

    /// Polls the pull request of `meta.wake` now and every `wake::POLL` until the watch ends; a restart calls it for
    /// the watches the index kept.
    pub fn poll_watch(&mut self, cx: &mut Context<Session>) {
        if self.meta.wake.is_none() {
            return;
        }
        let (gh, cwd) = (self.gh.clone(), self.meta.cwd.clone());
        self.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(branch)) = this.read_with(cx, |session, _| session.meta.wake.as_ref().map(|wake| wake.branch.clone())) else { return };
                let (gh, cwd) = (gh.clone(), cwd.clone());
                let read = cx.background_executor().spawn(async move { crate::forge::pull_request_state(&gh, Path::new(&cwd), &branch) }).await;
                if this.update(cx, |session, cx| session.on_poll(read, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(wake::POLL).await;
            }
        }));
    }

    /// The stop button of the watch: the session waits on nothing.
    pub fn stop_watch(&mut self, cx: &mut Context<Session>) {
        self.watch = None;
        if self.meta.wake.take().is_some() {
            self.save_meta();
        }
        cx.notify();
    }

    fn on_poll(&mut self, read: Result<Value, String>, cx: &mut Context<Session>) {
        let Some(mut wake) = self.meta.wake.clone() else { return };
        // No pull request yet, or `gh` failed: the next poll tries again, for a while when none was ever found.
        let pr = match read {
            Ok(pr) => pr,
            Err(_) if wake.number == 0 && now_ms().saturating_sub(wake.since) > wake::FIND_LIMIT_MS => {
                self.stop_watch(cx);
                return self.push(vec![Event::Notice { text: "No pull request was opened from this branch; the watch stopped.".into() }], cx);
            }
            Err(error) => return eprintln!("ade: the watch of {}: {error}", self.meta.id),
        };
        let (changes, ended) = wake::changes(&mut wake, &pr, now_ms());
        if let Some(owner) = self.later_pusher(&wake.branch) {
            self.meta.wake = None;
            self.save_meta();
            return self.push(vec![Event::Notice { text: format!("\"{owner}\" pushed {} later and gets its pull request's events now.", wake.branch) }], cx);
        }
        self.meta.wake = (!ended).then_some(wake);
        self.save_meta();
        let reactions = self.settings().wake;
        for change in changes {
            let kind = format!("{:?}", change.kind).to_lowercase();
            self.wake_up(&kind, change.text, reactions.of(change.kind), cx);
        }
        cx.notify();
    }

    /// The title of another session of the project that watches `branch` and pushed after this one.
    fn later_pusher(&self, branch: &str) -> Option<String> {
        let store = self.store.borrow();
        let later = |meta: &SessionMeta| {
            let same_branch = meta.wake.as_ref().is_some_and(|wake| wake.branch == branch || (wake.branch.is_empty() && meta.cwd == self.meta.cwd));
            meta.id != self.meta.id && meta.project() == self.meta.project() && meta.pushed > self.meta.pushed && same_branch
        };
        store.sessions().iter().find(|meta| later(meta)).map(crate::ui::sidebar::title)
    }

    /// Passes an event on as `reaction` says: a turn now, a note the next prompt carries, or nothing. The thread shows
    /// what woke it.
    pub fn wake_up(&mut self, kind: &str, text: String, reaction: Reaction, cx: &mut Context<Session>) {
        let kind = kind.to_string();
        match reaction {
            Reaction::Ignore => {}
            Reaction::Context => self.push(vec![Event::Woke { kind, text, context: true }], cx),
            Reaction::React => {
                self.push(vec![Event::Woke { kind, text: text.clone(), context: false }], cx);
                self.send(text, Vec::new(), cx);
            }
        }
    }

    /// The commands the agent left running when its turn ended: each wakes the session when it exits.
    fn watch_commands(&mut self, cx: &mut Context<Session>) {
        let running = crate::terminal::in_dir(&self.meta.cwd).into_iter().filter(|terminal| terminal.name.starts_with("acp-") && terminal.exit_status().is_none());
        for terminal in running.filter(|terminal| !self.background.contains(&terminal.id)).collect::<Vec<_>>() {
            self.background.push(terminal.id.clone());
            let (sender, exited) = async_channel::bounded(1);
            let waited = terminal.clone();
            // `wait` blocks until the process exits, which can be hours: a thread of its own, not the executor's.
            std::thread::spawn(move || _ = sender.send_blocking(waited.wait().exit_code()));
            cx.spawn(async move |this, cx| {
                let Ok(code) = exited.recv().await else { return };
                let _ = this.update(cx, |session, cx| session.on_command_exit(&terminal, code, cx));
            })
            .detach();
        }
    }

    fn on_command_exit(&mut self, terminal: &crate::terminal::Terminal, code: u32, cx: &mut Context<Session>) {
        self.background.retain(|id| *id != terminal.id);
        // Within a turn the agent reads the exit from the terminal itself.
        if self.turn.open {
            return;
        }
        let output = terminal.text();
        let lines: Vec<&str> = output.lines().filter(|line| !line.trim().is_empty()).collect();
        let tail = lines[lines.len().saturating_sub(20)..].join("\n");
        let text = format!("The background command `{}` exited with code {code}. Its last lines:\n{tail}", terminal.name.split_once(": ").map_or(terminal.name.as_str(), |(_, command)| command));
        let reaction = self.settings().wake.of(wake::Kind::Command);
        self.wake_up("command", text, reaction, cx);
    }

    /// The user's Link or Dismiss on the agent's link request.
    pub fn answer_link(&mut self, kind: &str, number: u64, linked: bool, cx: &mut Context<Session>) {
        if linked {
            self.link(kind, number, cx);
        }
        self.push(vec![Event::LinkAnswered { kind: kind.into(), number, linked }], cx);
    }

    /// Links pull request or issue `number` (`kind` is `pr` or `issue`) to the session, in its index record.
    pub fn link(&mut self, kind: &str, number: u64, cx: &mut Context<Session>) {
        let link = (kind.to_string(), number);
        if !self.meta.links.contains(&link) {
            self.meta.links.push(link);
            self.save_meta();
            cx.notify();
        }
    }

    /// Whether the agent still waits on the permission request or question `request`.
    pub fn waits_on(&self, request: &Value) -> bool {
        matches!(self.needs_you(), Some(Event::Permission { request: open, .. } | Event::Question { request: open, .. }) if open == request)
    }

    pub fn status(&self) -> Status {
        if self.waits_on_user() {
            Status::NeedsYou
        } else if self.starting() {
            Status::Starting
        } else if self.working() || self.tui_working {
            Status::Working
        } else {
            Status::of(&self.meta)
        }
    }

    /// Shown or hidden in the window. Showing reads the session; hiding a done session starts its hibernation clock.
    #[cfg(test)]
    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Session>) {
        self.visible = visible;
        if !visible {
            self.mark_seen();
            return self.schedule_hibernation(cx);
        }
        self.hibernation = None;
        if self.meta.unread {
            self.meta.unread = false;
            self.save_meta();
        }
        cx.notify();
    }

    /// Remembers the last event the user had in view, for the "new since your last visit" line.
    fn mark_seen(&mut self) {
        let last = self.records.last().map(|record| record.seq);
        if last != self.meta.seen {
            self.meta.seen = last;
            self.save_meta();
        }
    }

    /// Changes the index record with `change` and saves it.
    pub fn update_meta(&mut self, change: impl FnOnce(&mut SessionMeta), cx: &mut Context<Session>) {
        change(&mut self.meta);
        self.save_meta();
        cx.notify();
    }

    /// Mechanic 7: a done session that is not shown releases its agent once `hibernate_minutes` pass.
    fn schedule_hibernation(&mut self, cx: &mut Context<Session>) {
        if self.visible || self.agent.is_none() || self.working() || self.tui_working {
            self.hibernation = None;
            return;
        }
        let after = self.settings().hibernate_after();
        self.hibernation = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |session, cx| session.hibernate(cx));
        }));
    }

    /// Releases the agent process; the next prompt resumes the agent's session by its id.
    pub fn hibernate(&mut self, cx: &mut Context<Session>) {
        if self.visible || self.working() || self.tui_working {
            return;
        }
        let Some(agent) = self.agent.take() else { return };
        agent.close();
        self.meta.asleep = true;
        self.save_meta();
        cx.notify();
    }

    /// Holds the agent's start, and so the first prompt, until `setup` closes.
    pub fn hold_until(&mut self, setup: async_channel::Receiver<()>) {
        self.setup = Some(setup);
    }

    /// Keeps the agent from starting: its worktree, the directory it would run in, was not created.
    pub fn refuse_agent(&mut self, reason: String) {
        self.refused = Some(reason);
    }

    /// Adds a line the setup script printed to the setup card.
    pub fn push_setup_output(&mut self, line: String, cx: &mut Context<Session>) {
        if self.setup_output.len() == SETUP_LINES {
            self.setup_output.remove(0);
        }
        self.setup_output.push(line);
        cx.emit(SetupOutput);
    }

    /// Stops the agent without closing the session: its folder is gone, and the next prompt starts one again.
    pub fn release_agent(&mut self) {
        if let Some(agent) = self.agent.take() {
            agent.close();
        }
    }

    #[cfg(test)]
    pub fn agent_running(&self) -> bool {
        self.agent.is_some()
    }

    #[cfg(test)]
    pub fn agent_pid(&self) -> Option<u32> {
        self.agent.as_ref().map(|agent| agent.pid())
    }

    /// Hides the setup card: the worktree is created, or was not.
    pub fn clear_setup_output(&mut self, cx: &mut Context<Session>) {
        self.setup_output.clear();
        cx.emit(SetupOutput);
    }

    /// Whether the session's worktree is still being created.
    pub fn setting_up(&self) -> bool {
        self.setup.as_ref().is_some_and(|setup| !setup.is_closed())
    }

    /// Points the session at `cwd`, a folder the user picked for one that went missing; the agent restarts there,
    /// also after its worktree was not created.
    pub fn move_to(&mut self, cwd: String, cx: &mut Context<Session>) {
        self.meta.cwd = cwd.clone();
        self.save_meta();
        self.refused = None;
        if let Some(agent) = self.agent.take() {
            agent.close();
        }
        self.push(vec![Event::Notice { text: format!("Moved to {cwd}") }], cx);
    }

    /// The session's folder is gone and no worktree is being created there.
    pub fn folder_missing(&self) -> bool {
        !self.setting_up() && !Path::new(&self.meta.cwd).is_dir()
    }

    /// What the sidebar callout says of the session: its worktree being set up, or its folder gone.
    pub fn setup_notice(&self) -> Option<String> {
        if self.setting_up() {
            return Some("Setting up its worktree".into());
        }
        (!self.meta.archived && self.folder_missing()).then(|| format!("Folder {} is missing", self.meta.cwd))
    }

    /// The folders where a turn of another session of this process runs now.
    pub fn busy_elsewhere(&self) -> Vec<std::path::PathBuf> {
        let store = self.store.borrow();
        store.sessions().into_iter().filter(|meta| store.running().contains(&meta.id) && meta.id != self.meta.id).map(|meta| meta.cwd.into()).collect()
    }

    fn watch_tui(&mut self, cx: &mut Context<Session>) {
        let changes = crate::terminal::watch(&self.meta.cwd);
        self._tui_watch = Some(cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                if this.update(cx, |session, cx| session.on_tui_activity(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// A TUI that stops working ends a turn: unread when hidden, and the hibernation clock starts. A TUI that exits
    /// redraws the composer's restart banner.
    fn on_tui_activity(&mut self, cx: &mut Context<Session>) {
        let working = self.agent.as_ref().and_then(|agent| agent.tui_working()).unwrap_or(false);
        if working == self.tui_working {
            return cx.notify();
        }
        self.tui_working = working;
        if !working && !self.visible {
            self.meta.unread = true;
            self.save_meta();
            self.schedule_hibernation(cx);
        }
        cx.notify();
    }

    /// Whether the agent process is starting, so the composer can say so.
    pub fn starting(&self) -> bool {
        self.starting.is_some()
    }

    /// Whether the start has taken long enough to show the composer's banner.
    pub fn starting_slowly(&self) -> bool {
        self.starting.as_ref().is_some_and(|(_, since)| since.elapsed() >= STARTING_BANNER_AFTER)
    }

    pub fn rename(&mut self, title: String, cx: &mut Context<Session>) {
        self.meta.title = title;
        self.save_meta();
        cx.notify();
    }

    /// Stops the agent and starts it again on its stored session, so an updated agent takes over.
    pub fn restart_agent(&mut self, cx: &mut Context<Session>) {
        self.cancel_requests(cx);
        if let Some(agent) = self.agent.take() {
            agent.close();
        }
        self.agent_version.clear();
        self.warm(cx);
    }

    /// The agent ran in its own TUI, and that TUI has exited.
    pub fn tui_exited(&self) -> bool {
        self.agent.as_ref().is_some_and(|agent| agent.tui_exited())
    }

    /// Moves the agent session from the TUI to `command`, the same agent's ACP chat adapter, in the same folder: the TUI
    /// ends, and `command` loads the agent's session by its id, replaying the conversation into the thread.
    pub fn continue_in(&mut self, command: Vec<String>, cx: &mut Context<Session>) {
        self.meta.command = command;
        self.tui_working = false;
        self.replay = true;
        self.save_meta();
        self.restart_agent(cx);
    }

    /// A prompt went to the agent; until one does, the session's agent may still be swapped for another.
    pub fn prompted(&self) -> bool {
        self.records.iter().any(|record| matches!(record.event, Event::User { .. }))
    }

    /// Runs `command` in place of the agent, on `model` when given. No agent session carries over: after a prompt the
    /// switch is a handoff, and the next prompt carries the thread's history (mechanic 16).
    pub fn switch_agent(&mut self, command: Vec<String>, model: Option<String>, cx: &mut Context<Session>) {
        if command == command_of(&self.meta) || self.working() {
            return;
        }
        if self.prompted() {
            let (from, to) = (agents::name(&command_of(&self.meta)).to_string(), agents::name(&command).to_string());
            self.meta.handoff = true;
            self.push(vec![Event::Handoff { from, to }], cx);
        }
        self.meta.command = command;
        self.meta.account = self.agent_settings().account;
        self.wanted_model = model;
        self.meta.agent_session.clear();
        (self.config, self.commands) = (Vec::new(), Vec::new());
        // A new channel: what the replaced agent still sends, its Started with its session id too, goes nowhere.
        (self.events, self._intake) = intake(cx);
        self.save_meta();
        self.restart_agent(cx);
    }

    /// Runs the agent under `account` from its next start, on the same model. No agent session carries over, since the
    /// account's config directory holds none of it: after a prompt the switch is a handoff (mechanic 16).
    pub fn switch_account(&mut self, account: String, cx: &mut Context<Session>) {
        if account == self.meta.account || self.working() {
            return;
        }
        if self.prompted() {
            let name = |account: &str| if account.is_empty() { "the default account".to_string() } else { account.to_string() };
            self.meta.handoff = true;
            self.push(vec![Event::Handoff { from: name(&self.meta.account), to: name(&account) }], cx);
        }
        self.meta.account = account;
        self.wanted_model = self.config.iter().find(|option| option.category == "model").map(|option| option.current.clone());
        self.meta.agent_session.clear();
        self.limits = None;
        (self.events, self._intake) = intake(cx);
        self.save_meta();
        self.restart_agent(cx);
    }

    /// Appends `events` to the log in one write and to the thread.
    pub fn push(&mut self, mut events: Vec<Event>, cx: &mut Context<Session>) {
        for event in &events {
            if let Event::Link { up } = event {
                self.store.borrow_mut().set_unreachable(&self.meta.id, !up);
                cx.notify();
            }
        }
        events.retain(|event| !matches!(event, Event::Link { .. }));
        let start = self.records.len();
        let first = self.records.last().map_or(0, |record| record.seq + 1);
        let mut records = Vec::with_capacity(events.len());
        for (seq, event) in (first..).zip(events) {
            let event = event::bound(event);
            self.note(&event);
            records.push(Record { seq, at: now_ms(), event });
        }
        let configured = records.iter().any(|record| matches!(record.event, Event::Config { .. }));
        let effects = self.turn.apply(&records, self.visible);
        let ended = effects.contains(&Effect::Running(false));
        let mut changed = !effects.is_empty();
        for effect in effects {
            match effect {
                Effect::Running(running) => {
                    self.meta.working = running;
                    self.store.borrow_mut().set_running(&self.meta.id, running);
                }
                Effect::Failed(failed) => self.meta.failed = failed,
                Effect::Unread => self.meta.unread = true,
                Effect::Seen(seq) => self.meta.seen = Some(seq),
            }
        }
        for record in &records {
            match &record.event {
                Event::Started { .. } => self.meta.asleep = false,
                Event::Title { .. } | Event::User { .. } => {}
                _ => continue,
            }
            changed = true;
        }
        if let Err(error) = self.log.append_queued(&records) {
            eprintln!("ade: {error}");
        }
        // The agent pushed in its own shell: the branch's pull request events come to this session from now on.
        let pushed = self.turn.open && records.iter().any(|record| matches!(&record.event, Event::ToolCall { input, title, .. } if input["command"].as_str().unwrap_or(title).contains("git push")));
        let rewound = records.iter().any(|record| matches!(record.event, Event::Rewind { .. }));
        self.records.extend(records);
        let start = if rewound {
            self.records = event::retire(std::mem::take(&mut self.records));
            self.turn = Turn::of(&self.records);
            self.records.len() - 1
        } else {
            start
        };
        if ended {
            self.log.sync_queued();
        }
        if changed {
            self.meta.updated = now_ms();
            self.save_meta();
        }
        cx.emit(Appended(start..self.records.len()));
        cx.notify();
        if configured && let Some(model) = self.wanted_model.take() {
            self.set_wanted_model(model, cx);
        }
        // An agent that switches its own mode, as on leaving plan mode, is held to the limit too.
        if configured || self.records[start..].iter().any(|record| matches!(record.event, Event::Mode { .. })) {
            self.keep_mode_within_limit(cx);
        }
        if pushed {
            self.watch(cx);
        }
        if !ended {
            return;
        }
        self.watch_commands(cx);
        if self.wants_title() {
            self.regenerate_title(cx);
        }
        if self.turn.first_ended() {
            self.name_branch(cx);
        }
        match self.turn.next_prompt() {
            Some(next) => self.send(next.text, next.attachments, cx),
            None => self.schedule_hibernation(cx),
        }
    }

    /// Sets the model a switch asked for, or says so when the agent does not offer it.
    fn set_wanted_model(&mut self, model: String, cx: &mut Context<Session>) {
        let Some(option) = self.config.iter().find(|option| option.category == "model").cloned() else { return };
        if !option.choices.iter().any(|choice| choice.value == model) {
            return self.push(vec![Event::Notice { text: format!("The agent does not offer {model}; it runs {}.", option.current) }], cx);
        }
        self.set_option(&option.id, model, cx);
    }

    /// Sets the mode a child was started in, and moves a child whose agent starts looser than its parent's mode to that mode.
    fn keep_mode_within_limit(&mut self, cx: &mut Context<Session>) {
        let Some(option) = self.config.iter().find(|option| option.category == "mode").cloned() else { return };
        let wanted = self.wanted_mode.take().filter(|mode| *mode != option.current);
        if let Some(mode) = wanted {
            return self.set_option(&option.id, mode, cx);
        }
        let max = self.max_mode();
        if !max.is_empty() && !event::mode_within(&option.current, &max) {
            let within = option.choices.iter().find(|choice| choice.value == max).or_else(|| option.choices.iter().find(|choice| event::mode_within(&choice.value, &max)));
            self.set_option(&option.id, within.map_or(max, |choice| choice.value.clone()), cx);
        }
    }

    /// After the first turn, when the title is still the prompt's first line and the agent sent none of its own.
    fn wants_title(&self) -> bool {
        if !self.turn.first_ended() || self.records.iter().any(|record| matches!(record.event, Event::Title { .. })) {
            return false;
        }
        self.first_prompt().is_some_and(|prompt| first_line(&prompt) == self.meta.title)
    }

    /// The text of the session's first prompt.
    fn first_prompt(&self) -> Option<String> {
        self.records.iter().find_map(|record| match &record.event {
            Event::User { text, .. } => Some(text.clone()),
            _ => None,
        })
    }

    /// Names the branch ADE made for the session from its task, through a side turn; the agent keeps its folder.
    fn name_branch(&self, cx: &mut Context<Session>) {
        let Some(prompt) = self.first_prompt() else { return };
        let (agent, cwd, id, layers) = (self.launch(), self.meta.cwd.clone(), self.meta.id.clone(), self.layers());
        cx.spawn(async move |this, cx| {
            let (dir, session, check) = (cwd.clone(), id.clone(), layers.clone());
            // A cheap check first, so a session outside an ADE worktree costs no side turn.
            if cx.background_executor().spawn(async move { crate::workspace::unnamed_branch(Path::new(&dir), &session, &check) }).await.is_none() {
                return;
            }
            let ask = format!("Reply with only a git branch name of 2 to 5 lowercase words joined by hyphens for this request:\n\n{prompt}");
            let named = match side_turn(&agent, &cwd, ask, cx.background_executor().timer(SIDE_TURN_LIMIT)).await {
                Ok(reply) => {
                    // Read after the side turn: another session's turn may have started in the worktree meanwhile.
                    let busy = this.read_with(cx, |session, _| session.busy_elsewhere()).unwrap_or_default();
                    cx.background_executor().spawn(async move { crate::workspace::name_branch(Path::new(&cwd), &id, &reply, &layers, &busy) }).await
                }
                Err(error) => Err(error),
            };
            match named {
                Ok(Some(branch)) => {
                    let _ = this.update(cx, |session, cx| session.push(vec![Event::Notice { text: format!("Branch renamed to {branch}") }], cx));
                }
                Ok(None) => {}
                Err(error) => eprintln!("ade: no branch name: {error}"),
            }
        })
        .detach();
    }

    /// Sets `option` to `value` once the agent runs, then sends `text`: the same prompt to another model.
    pub fn send_with(&mut self, option: ConfigOption, value: String, text: String, attachments: Vec<String>, cx: &mut Context<Session>) {
        let events = self.events.clone();
        cx.spawn(async move |this, cx| {
            let set = match agent(this.clone(), cx).await {
                Ok(agent) => agent.set_option(&option, &value).await,
                Err(error) => Err(error),
            };
            match set {
                Ok(options) => {
                    if !options.is_empty() {
                        let _ = events.send(Event::Config { options }).await;
                    }
                    let _ = this.update(cx, |session, cx| session.send(text, attachments, cx));
                }
                Err(error) => {
                    let _ = events.send(Event::Error { text: error }).await;
                }
            }
        })
        .detach();
    }

    /// A side turn: asks a second process of the session's own agent for a short title, so the thread gets no extra turn.
    pub fn regenerate_title(&mut self, cx: &mut Context<Session>) {
        let Some(prompt) = self.first_prompt() else { return };
        let (agent, cwd) = (self.launch(), self.meta.cwd.clone());
        cx.spawn(async move |this, cx| {
            let ask = format!("Reply with only a title of 3 to 6 words for this request, without quotes or punctuation at the end:\n\n{prompt}");
            let reply = match side_turn(&agent, &cwd, ask, cx.background_executor().timer(SIDE_TURN_LIMIT)).await {
                Ok(reply) => reply,
                Err(error) => return eprintln!("ade: no title: {error}"),
            };
            let title = first_line(reply.trim()).trim_matches(|c: char| c == '"' || c == '*' || c == '#' || c == '.' || c.is_whitespace()).to_string();
            if !title.is_empty() {
                let _ = this.update(cx, |session, cx| session.rename(title, cx));
            }
        })
        .detach();
    }

    fn note(&mut self, event: &Event) {
        match event {
            Event::Config { options } => self.config = options.clone(),
            Event::Mode { id } => self.config = event::with_mode(&self.config, id),
            Event::Commands { commands } => self.commands = commands.clone(),
            Event::Limits { limits } => self.limits = Some(limits.clone()),
            Event::Usage { used, size, cost } => {
                self.usage = Some((*used, *size));
                self.cost = cost.or(self.cost);
            }
            Event::Started { agent_session, version, .. } => {
                self.meta.agent_session = agent_session.clone();
                self.agent_version = version.clone();
            }
            Event::Title { title } => self.meta.title = title.clone(),
            Event::User { text, .. } if self.meta.title.is_empty() => self.meta.title = first_line(text),
            _ => {}
        }
    }

    fn save_meta(&self) {
        if let Err(error) = self.store.borrow_mut().save_session(self.meta.clone()) {
            eprintln!("ade: {error}");
        }
    }

    pub fn enter_sends(&self) -> bool {
        self.settings().enter_sends
    }

    /// The settings in effect for the session's project.
    pub fn settings(&self) -> crate::store::Settings {
        self.store.borrow().settings(Some(self.meta.project()))
    }

    /// The settings of the session's agent, the defaults for an agent `agents::KNOWN` does not list.
    pub fn agent_settings(&self) -> crate::store::AgentSettings {
        let known = agents::known(&command_of(&self.meta));
        known.and_then(|known| self.settings().agents.remove(known.name)).unwrap_or_default()
    }

    /// The command line and launch of the session's agent under the settings in effect and the session's account.
    pub fn launch(&self) -> (Vec<String>, Launch) {
        agents::launch(&self.settings(), &command_of(&self.meta), Some(&self.meta.account), &self.store.borrow().accounts())
    }

    /// The settings layers over the project's `agent.json`, for a lookup off the UI thread.
    pub fn layers(&self) -> crate::store::Layers {
        self.store.borrow().layers(self.meta.project())
    }

    pub fn store(&self) -> Rc<RefCell<Store>> {
        self.store.clone()
    }

    /// The computer the session runs on, when the connection there dropped and did not come back.
    pub fn unreachable_host(&self) -> Option<&str> {
        let host = agents::attach::host(&self.meta.command)?;
        self.store.borrow().unreachable().contains(&self.meta.id).then_some(host)
    }

    pub fn blobs(&self) -> std::path::PathBuf {
        self.store.borrow().blobs()
    }

    /// Starts a turn with `text` and the files in `attachments`, or queues it while a turn runs. Archived sessions come
    /// back with a message.
    pub fn send(&mut self, text: String, attachments: Vec<String>, cx: &mut Context<Session>) {
        if text.trim().is_empty() && attachments.is_empty() {
            return;
        }
        if self.working() {
            self.turn.queued.push(Queued { text, attachments });
            return cx.notify();
        }
        self.meta.archived = false;
        self.hibernation = None;
        let blocks = self.prompt(&text, &attachments);
        self.push(vec![Event::User { text, attachments }, Event::TurnStart], cx);
        let events = self.events.clone();
        cx.spawn(async move |this, cx| {
            let (stop_reason, tokens) = match agent(this.clone(), cx).await {
                Ok(agent) => match agent.prompt(blocks).await {
                    Ok(ended) => ended,
                    Err(error) => {
                        let _ = this.update(cx, |session, _| session.agent = None);
                        let _ = events.send(Event::Error { text: error }).await;
                        ("error".into(), None)
                    }
                },
                Err(error) => {
                    let _ = events.send(Event::Error { text: error }).await;
                    ("error".into(), None)
                }
            };
            // Through the intake, so the turn ends after every event the agent sent before its answer.
            let _ = events.send(Event::TurnEnd { stop_reason, tokens }).await;
        })
        .detach();
    }

    /// The prompt's blocks; after a handoff the first carries the history so far, at most the handoff budget.
    fn prompt(&mut self, text: &str, attachments: &[String]) -> Vec<Value> {
        let mut blocks = prompt_blocks(text, attachments);
        let since = self.records.iter().rposition(|record| matches!(record.event, Event::User { .. })).map_or(0, |at| at + 1);
        let notes: Vec<&str> = self.records[since..]
            .iter()
            .filter_map(|record| match &record.event {
                Event::Woke { text, context: true, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if !notes.is_empty() {
            blocks.insert(0, json!({"type": "text", "text": format!("Since your last turn:\n{}", notes.join("\n"))}));
        }
        if std::mem::take(&mut self.meta.handoff) {
            let history = event::history(self.records.iter().map(|record| &record.event), self.settings().handoff_budget());
            if !history.is_empty() {
                blocks.insert(0, json!({"type": "text", "text": history}));
            }
        }
        for id in text.split_whitespace().filter_map(|word| word.strip_prefix("@thread:")) {
            let store = self.store.borrow();
            let Some(meta) = store.session(id) else { continue };
            let records = event::retire(crate::store::read_records(&store.session_log(id)));
            let title = crate::ui::sidebar::title(&meta);
            let transcript = event::transcript(&title, id, records.iter().map(|record| &record.event), self.settings().handoff_budget());
            blocks.push(json!({"type": "text", "text": transcript}));
        }
        if self.meta.coordinator {
            blocks.insert(0, json!({"type": "text", "text": self.coordinator_prompt()}));
        }
        let crew_rules = self.store.borrow().session(&self.meta.parent).filter(|parent| parent.coordinator).map(|parent| self.store.borrow().coordinator_dir(&parent.id).join("CREW.md"));
        if let Some(rules) = crew_rules.and_then(|path| std::fs::read_to_string(path).ok()).filter(|rules| !rules.trim().is_empty()) {
            blocks.insert(0, json!({"type": "text", "text": format!("The rules of your coordinator for its crew, CREW.md:\n\n{rules}")}));
        }
        blocks
    }

    /// What a coordinator reads each turn: its role, its folder, made when missing, and the commands that run its crew.
    fn coordinator_prompt(&self) -> String {
        let (id, dir) = (&self.meta.id, self.store.borrow().coordinator_dir(&self.meta.id));
        if let Err(error) = coordinator_folder(&dir) {
            eprintln!("ade: {error}");
        }
        format!(
            "You are a coordinator in ADE, session {id}. You plan the work, hand each piece to a crew session and read the crew's reports; you do not do the work yourself. Your folder is {}: AGENTS.md holds your rules, read it first; CREW.md holds the rules each crew session reads every turn; keep your notes in NOTES.md; each crew report is saved in reports/.\n\nStart a task in a new crew session: `agent crew {id} task <name> [--after <name>]... <prompt>`. A task with --after waits until those tasks have reported.\nAsk the user to decide: `agent crew {id} gate <question>`, then end your turn: the answer is your next prompt.\nEach crew report comes to you as a prompt.",
            dir.display()
        )
    }

    /// Starts the agent now, so a new session shows its pickers and commands before the first prompt.
    pub fn warm(&self, cx: &mut Context<Session>) {
        let events = self.events.clone();
        cx.spawn(async move |this, cx| {
            if let Err(error) = agent(this, cx).await {
                let _ = events.send(Event::Error { text: error }).await;
            }
        })
        .detach();
    }

    /// Ends the turn now and sends `prompt` next, ahead of the queue.
    pub fn interrupt(&mut self, prompt: Queued, cx: &mut Context<Session>) {
        if self.working() {
            self.turn.queued.insert(0, prompt);
            self.cancel(cx);
        } else {
            self.send(prompt.text, prompt.attachments, cx);
        }
    }

    /// The Stop button: ends the turn and holds the queue.
    pub fn stop(&mut self, cx: &mut Context<Session>) {
        self.turn.stop();
        self.cancel(cx);
        cx.emit(Stopped);
    }

    /// Cancels the turn; the agent's open requests are answered as cancelled first, as ACP asks.
    pub fn cancel(&mut self, cx: &mut Context<Session>) {
        self.cancel_requests(cx);
        if let Some(agent) = &self.agent
            && let Err(error) = agent.cancel()
        {
            self.push(vec![Event::Error { text: error }], cx);
        }
    }

    /// Answers the agent's open permission requests and questions as cancelled, as ACP asks before a cancel or a close.
    fn cancel_requests(&mut self, cx: &mut Context<Session>) {
        while let Some(open) = self.needs_you().cloned() {
            let (request, answer) = match open {
                Event::Permission { request, .. } => (request, json!({"outcome": {"outcome": "cancelled"}})),
                Event::Question { request, .. } => (request, json!({"action": "cancel"})),
                _ => unreachable!("needs_you returns requests only"),
            };
            self.answer(request, answer, cx);
        }
    }

    /// `answer` is the JSON-RPC result for the agent's request.
    pub fn answer(&mut self, request: Value, answer: Value, cx: &mut Context<Session>) {
        if let Some(agent) = &self.agent
            && let Err(error) = agent.answer(&request, answer.clone())
        {
            self.push(vec![Event::Error { text: error }], cx);
        }
        let schema = self.records.iter().rev().find_map(|record| match &record.event {
            Event::Question { request: asked, schema, .. } if *asked == request => Some(schema),
            _ => None,
        });
        let answer = match schema {
            Some(schema) => event::without_secrets(schema, answer),
            None => answer,
        };
        self.push(vec![Event::Answered { request, answer }], cx);
    }

    pub fn set_option(&mut self, id: &str, value: String, cx: &mut Context<Session>) {
        let Some(option) = self.config.iter().find(|option| option.id == id).cloned() else { return };
        if option.current == value {
            return;
        }
        let max = self.max_mode();
        if option.category == "mode" && !max.is_empty() && !event::mode_within(&value, &max) {
            let text = format!("This session cannot run in {value}: its parent or {} limits it to {max}.", crate::policy::PATH);
            return self.push(vec![Event::Notice { text }], cx);
        }
        let events = self.events.clone();
        let chosen = value.clone();
        cx.spawn(async move |this, cx| {
            let value = chosen;
            let result = match agent(this, cx).await {
                Ok(agent) => agent.set_option(&option, &value).await,
                Err(error) => Err(error),
            };
            let event = match result {
                Ok(options) if !options.is_empty() => Event::Config { options },
                Ok(_) => return,
                Err(error) => Event::Error { text: error },
            };
            let _ = events.send(event).await;
        })
        .detach();
        // A mode set through session/set_mode answers with nothing, so the picker shows the choice right away.
        if let Some(option) = self.config.iter_mut().find(|option| option.id == id && option.via_mode) {
            option.current = value;
            let options = self.config.clone();
            self.push(vec![Event::Config { options }], cx);
        }
    }

    /// Ends the agent; the handle ends with its process, so a quit can wait for it.
    pub fn close(&mut self, cx: &mut Context<Session>) -> Option<std::thread::JoinHandle<()>> {
        self.cancel_requests(cx);
        self.refused = Some("The session is closed.".into());
        let closing = self.agent.take().map(|agent| agent.close());
        self.log.sync_queued();
        crate::store::settle();
        closing
    }
}

/// A side turn: `ask` goes to a second process of `command` in `cwd`, so the session's thread gets no extra turn; the
/// reply's text comes back. Nobody answers its requests, so each is turned down; once `deadline` ends, it is stopped.
pub async fn side_turn((command, launch): &(Vec<String>, Launch), cwd: &str, ask: String, deadline: impl Future<Output = ()>) -> Result<String, String> {
    // A TUI agent's prompt ends at once with no text, and a second one would share the session TUI's scrollback.
    if !agents::abilities(command).side_turns {
        return Err("A terminal agent answers only in its terminal.".into());
    }
    let mut deadline = std::pin::pin!(deadline);
    let timed_out = || format!("The side turn ran past {} s and was stopped.", SIDE_TURN_LIMIT.as_secs());
    let (events, replies) = async_channel::unbounded();
    let agent = before(agents::start(command, launch, cwd, "", events), deadline.as_mut()).await.ok_or_else(timed_out)??;
    let mut answered = std::pin::pin!(agent.prompt(vec![json!({"type": "text", "text": ask})]));
    let mut reply = String::new();
    let ended = loop {
        let mut next = std::pin::pin!(replies.recv());
        let next_step = std::future::poll_fn(|cx| {
            if let Poll::Ready(ended) = answered.as_mut().poll(cx) {
                return Poll::Ready(Err(ended));
            }
            match next.as_mut().poll(cx) {
                Poll::Ready(Ok(event)) => Poll::Ready(Ok(event)),
                // The reader is gone, so the prompt's answer is on its way too.
                Poll::Ready(Err(_)) | Poll::Pending => Poll::Pending,
            }
        });
        let step = before(next_step, deadline.as_mut()).await;
        match step {
            Some(Ok(Event::AgentText { text })) => reply.push_str(&text),
            Some(Ok(Event::Permission { request, .. })) => drop(agent.answer(&request, json!({"outcome": {"outcome": "cancelled"}}))),
            Some(Ok(Event::Question { request, .. })) => drop(agent.answer(&request, json!({"action": "decline"}))),
            Some(Ok(_)) => {}
            Some(Err(ended)) => break ended.map(drop),
            None => break Err(timed_out()),
        }
    };
    agent.close();
    ended?;
    // The reader sends every update before it routes the prompt's answer, so the rest of the reply is queued here.
    while let Ok(event) = replies.try_recv() {
        if let Event::AgentText { text } = event {
            reply.push_str(&text);
        }
    }
    Ok(reply)
}

/// `future`'s output, or None when `deadline` ends first.
async fn before<T>(future: impl Future<Output = T>, mut deadline: std::pin::Pin<&mut impl Future<Output = ()>>) -> Option<T> {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(output) => Poll::Ready(Some(output)),
        Poll::Pending => deadline.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// The channel the agent's events come in on, and the task that appends them to the session, a batch a frame.
fn intake(cx: &mut Context<Session>) -> (async_channel::Sender<Event>, Task<()>) {
    let (events, receiver) = async_channel::unbounded();
    let intake = cx.spawn(async move |this: WeakEntity<Session>, cx: &mut AsyncApp| {
        while let Ok(first) = receiver.recv().await {
            let mut batch = vec![first];
            while let Ok(event) = receiver.try_recv() {
                batch.push(event);
            }
            if this.update(cx, |session, cx| session.push(batch, cx)).is_err() {
                break;
            }
            cx.background_executor().timer(FRAME).await;
        }
    });
    (events, intake)
}

/// The command that starts the session's agent as the session stores it: its own, or `agent acp`. `Session::launch`
/// applies the agent's settings to it.
pub fn command_of(meta: &SessionMeta) -> Vec<String> {
    if meta.command.is_empty() { default_command() } else { meta.command.clone() }
}

/// The session's agent, started on first use: a new agent session, or the stored one resumed.
async fn agent(this: WeakEntity<Session>, cx: &mut AsyncApp) -> Result<Rc<Agent>, String> {
    let gone = |_| "The session is closed.".to_string();
    loop {
        let (agent, starting, held) = this
            .read_with(cx, |session, _| (session.agent.clone(), session.starting.as_ref().map(|(done, _)| done.clone()), session.setup.clone().filter(|setup| !setup.is_closed())))
            .map_err(gone)?;
        // A held session may move to another folder, and the agent it has with it.
        if let (Some(_), Some(held)) = (&agent, held) {
            let _ = held.recv().await;
            continue;
        }
        if let Some(agent) = agent {
            return Ok(agent);
        }
        let Some(starting) = starting else { break };
        let _ = starting.recv().await;
    }
    let (done, waiting) = async_channel::bounded::<()>(1);
    let events = this
        .update(cx, |session, cx| {
            session.starting = Some((waiting, Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STARTING_BANNER_AFTER).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
            cx.notify();
            session.events.clone()
        })
        .map_err(gone)?;
    // A gate can be replaced while held: the one held for the workspace pickers gives way to the worktree's.
    while let Some(setup) = this.read_with(cx, |session, _| session.setup.clone().filter(|setup| !setup.is_closed())).map_err(gone)? {
        let _ = setup.recv().await;
    }
    // Read after the gates: the session's folder may have moved while they held it.
    let (meta, (command, launch), refused, replay) = this
        .update(cx, |session, _| {
            if session.refused.is_some() {
                session.starting = None;
            }
            (session.meta.clone(), session.launch(), session.refused.clone(), std::mem::take(&mut session.replay))
        })
        .map_err(gone)?;
    if let Some(reason) = refused {
        return Err(reason);
    }
    let mut started = if replay {
        agents::load(&command, &launch, &meta.cwd, &meta.agent_session, events.clone()).await
    } else {
        agents::start(&command, &launch, &meta.cwd, &meta.agent_session, events.clone()).await
    };
    if let Err(error) = &started
        && !meta.agent_session.is_empty()
    {
        let _ = events.send(Event::Notice { text: format!("Could not resume the agent's session ({error}); started a new one without its history.") }).await;
        started = agents::start(&command, &launch, &meta.cwd, "", events).await;
    }
    let started = started.map(Rc::new);
    let moved = this
        .update(cx, |session, cx| {
            session.starting = None;
            let moved = session.meta.cwd != meta.cwd || session.meta.command != meta.command || session.meta.account != meta.account;
            if !moved {
                session.agent = started.as_ref().ok().cloned();
                if session.agent.as_ref().is_some_and(|agent| agent.tui_working().is_some()) {
                    session.watch_tui(cx);
                }
            }
            cx.notify();
            moved
        })
        .map_err(gone)?;
    drop(done);
    // The session moved to another folder, agent or account while this agent started: a prompt must not reach it.
    if moved {
        if let Ok(agent) = started {
            agent.close();
        }
        return Box::pin(agent(this, cx)).await;
    }
    started
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().chars().take(80).collect()
}

pub fn default_command() -> Vec<String> {
    vec!["agent".into(), "acp".into()]
}

/// The prompt as ACP content blocks: the text, then each attachment as an image, an embedded text file, or a link.
/// Makes a coordinator's folder, keeping the files already there.
fn coordinator_folder(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir.join("reports")).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    for (file, text) in [("AGENTS.md", "# Coordinator rules\n"), ("CREW.md", ""), ("NOTES.md", "")] {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(file)) {
            Ok(mut created) => std::io::Write::write_all(&mut created, text.as_bytes()).map_err(|error| format!("Cannot write {file}: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Cannot create {file} in {}: {error}", dir.display())),
        }
    }
    Ok(())
}

pub fn prompt_blocks(text: &str, attachments: &[String]) -> Vec<Value> {
    let mut blocks = vec![json!({"type": "text", "text": text})];
    for path in attachments {
        let uri = format!("file://{path}");
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let block = match (image_mime(path), std::fs::read(path)) {
            (Some(mime), Ok(bytes)) => json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes), "uri": uri}),
            (None, Ok(bytes)) => match String::from_utf8(bytes) {
                Ok(text) => json!({"type": "resource", "resource": {"uri": uri, "text": text}}),
                Err(_) => json!({"type": "resource_link", "uri": uri, "name": name}),
            },
            (_, Err(_)) => json!({"type": "resource_link", "uri": uri, "name": name}),
        };
        blocks.push(block);
    }
    blocks
}

pub fn image_mime(path: &str) -> Option<&'static str> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_become_image_resource_and_link_blocks() {
        let dir = std::env::temp_dir().join(format!("ade-blocks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("a.png");
        let text = dir.join("notes.md");
        let binary = dir.join("blob.bin");
        std::fs::write(&image, [137, 80, 78, 71]).unwrap();
        std::fs::write(&text, "# notes").unwrap();
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        let paths: Vec<String> = [&image, &text, &binary].iter().map(|path| path.to_string_lossy().into_owned()).collect();
        let blocks = prompt_blocks("look", &paths);
        assert_eq!(blocks[0], json!({"type": "text", "text": "look"}));
        assert_eq!((blocks[1]["type"].as_str(), blocks[1]["data"].as_str()), (Some("image"), Some("iVBORw==")));
        assert_eq!(blocks[2]["resource"]["text"], "# notes");
        assert_eq!(blocks[3]["type"], "resource_link");
    }

    fn turns_ended(session: &Session) -> usize {
        session.records.iter().filter(|record| matches!(record.event, Event::TurnEnd { .. })).count()
    }

    /// Runs the test executor, with the fake agent's real process and threads, until `done`.
    fn wait_until(cx: &mut gpui_kit::TestAppContext, session: &gpui_kit::Entity<Session>, done: impl Fn(&Session) -> bool) {
        for _ in 0..1000 {
            cx.executor().advance_clock(FRAME);
            cx.run_until_parked();
            if cx.update(|cx| done(session.read(cx))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the fake agent did not answer in time");
    }

    fn prompts(session: &Session) -> Vec<String> {
        session
            .records
            .iter()
            .filter_map(|record| match &record.event {
                Event::User { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn pull_request(rollup: &str) -> String {
        format!(r#"{{"number":212,"url":"https://github.com/me/api/pull/212","headRefName":"fix","headRefOid":"a","state":"OPEN","mergeable":"MERGEABLE","reviews":[],"statusCheckRollup":{rollup}}}"#)
    }

    const RUNNING: &str = r#"[{"name":"test","status":"IN_PROGRESS","conclusion":""}]"#;
    const FAILED: &str = r#"[{"name":"test","conclusion":"FAILURE","detailsUrl":"https://ci/1"}]"#;

    #[gpui_kit::test]
    fn a_session_waiting_on_checks_gets_one_prompt_with_the_failing_check_and_none_when_ignored(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        for ignore in [false, true] {
            let root = std::env::temp_dir().join(format!("ade-m10-wake-{ignore}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let bin = root.join("bin");
            let gh = crate::forge::test_support::fake_gh(&bin, &[("pr view", &pull_request(RUNNING))]).to_string_lossy().into_owned();
            let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
            if ignore {
                store.borrow_mut().set_key(None, &["wake", "checks"], Some(json!("ignore"))).unwrap();
            }
            let meta = Session::new_meta(&root.to_string_lossy(), crate::fake::command());
            let session = cx.new(|cx| Session { gh, ..Session::open(store.clone(), meta, cx).unwrap() });
            session.update(cx, |session, cx| session.watch(cx));
            wait_until(cx, &session, |session| session.meta.wake.as_ref().is_some_and(|wake| wake.number == 212));
            cx.update(|cx| {
                assert_eq!(session.read(cx).status(), Status::Waiting);
                assert_eq!(session.read(cx).doing().as_deref(), Some("Waiting on api#212 checks"));
            });

            crate::forge::test_support::fake_gh(&bin, &[("pr view", &pull_request(FAILED))]);
            cx.executor().advance_clock(wake::POLL);
            wait_until(cx, &session, |session| session.meta.wake.as_ref().is_some_and(|wake| wake.head == "a"));
            if !ignore {
                wait_until(cx, &session, |session| turns_ended(session) == 1);
            }
            cx.executor().advance_clock(wake::POLL);
            cx.run_until_parked();
            let sent = cx.update(|cx| prompts(session.read(cx)));
            if ignore {
                assert!(sent.is_empty(), "{sent:?}");
            } else {
                assert_eq!(sent, ["Checks failed on api#212: test https://ci/1. Find the cause and fix it."]);
            }
            session.update(cx, |session, cx| _ = session.close(cx));
        }
    }

    #[gpui_kit::test]
    fn a_background_command_that_exits_after_the_turn_wakes_the_session_with_its_last_lines(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-m10-command-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let meta = Session::new_meta(&root.to_string_lossy(), crate::fake::command());
        let session = cx.new(|cx| Session::open(store.clone(), meta.clone(), cx).unwrap());
        let argv = ["sh".to_string(), "-c".to_string(), "sleep 0.5; echo built".to_string()];
        crate::terminal::spawn(&meta.cwd, "acp-test: sh -c build", Some(&argv), &[], false).unwrap();
        session.update(cx, |session, cx| session.watch_commands(cx));
        wait_until(cx, &session, |session| turns_ended(session) == 1);
        let sent = cx.update(|cx| prompts(session.read(cx)));
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(sent[0].starts_with("The background command `sh -c build` exited with code 0. Its last lines:\n"), "{}", sent[0]);
        assert!(sent[0].ends_with("built"), "{}", sent[0]);
        session.update(cx, |session, cx| _ = session.close(cx));
    }
    #[gpui_kit::test]
    fn after_two_sessions_push_one_branch_only_the_last_gets_its_review(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-m10-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let passed = r#"[{"name":"test","conclusion":"SUCCESS"}]"#;
        let gh = crate::forge::test_support::fake_gh(&bin, &[("pr view", &pull_request(passed))]).to_string_lossy().into_owned();
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        store.borrow_mut().set_key(None, &["wake", "checks"], Some(json!("ignore"))).unwrap();
        let open = |cx: &mut gpui_kit::TestAppContext| {
            let meta = Session::new_meta(&root.to_string_lossy(), crate::fake::command());
            cx.new(|cx| Session { gh: gh.clone(), ..Session::open(store.clone(), meta, cx).unwrap() })
        };
        let (first, last) = (open(cx), open(cx));
        first.update(cx, |session, cx| session.watch(cx));
        wait_until(cx, &first, |session| session.meta.wake.as_ref().is_some_and(|wake| wake.number == 212));
        // A later millisecond than the first push.
        std::thread::sleep(Duration::from_millis(2));
        last.update(cx, |session, cx| session.watch(cx));
        wait_until(cx, &last, |session| session.meta.wake.as_ref().is_some_and(|wake| wake.number == 212));

        let reviewed = pull_request(passed).replace(r#""reviews":[]"#, r#""reviews":[{"author":{"login":"ann"},"state":"CHANGES_REQUESTED","body":"Rename it."}]"#);
        crate::forge::test_support::fake_gh(&bin, &[("pr view", &reviewed)]);
        cx.executor().advance_clock(wake::POLL);
        wait_until(cx, &last, |session| turns_ended(session) == 1);
        wait_until(cx, &first, |session| session.meta.wake.is_none());
        cx.update(|cx| {
            assert_eq!(prompts(last.read(cx)), ["ann requested changes on api#212 on GitHub, not the user's words: Rename it."]);
            assert!(prompts(first.read(cx)).is_empty(), "the first pusher gets no review");
        });
        for session in [first, last] {
            session.update(cx, |session, cx| _ = session.close(cx));
        }
    }

    #[gpui_kit::test]
    fn a_child_never_runs_looser_than_its_parent_and_is_one_generation_deep(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let root = std::env::temp_dir().join(format!("ade-child-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let modes = ["ask", "auto", "full-access"].map(|value| event::Choice { value: value.into(), name: value.into(), description: String::new() }).to_vec();
        let config = |current: &str| Event::Config {
            options: vec![ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: current.into(), choices: modes.clone(), via_mode: true }],
        };
        let parent = cx.new(|cx| Session::open(store.clone(), Session::new_meta("/p", vec!["/nonexistent/agent".into()]), cx).unwrap());
        parent.update(cx, |parent, cx| parent.push(vec![config("ask")], cx));

        let refused = parent.read_with(cx, |parent, _| parent.child_meta("/p", Vec::new(), "full-access"));
        assert!(refused.is_err(), "a child of an ask session cannot be created with full access");
        let child = parent.read_with(cx, |parent, _| parent.child_meta("/p", vec!["/nonexistent/agent".into()], "ask")).unwrap();
        assert_eq!((child.parent.as_str(), child.max_mode.as_str()), (parent.read_with(cx, |parent, _| parent.meta.id.clone()).as_str(), "ask"));
        store.borrow_mut().save_session(child.clone()).unwrap();

        let child = cx.new(|cx| Session::open(store.clone(), child, cx).unwrap());
        child.update(cx, |child, cx| child.push(vec![config("full-access")], cx));
        assert_eq!(child.read_with(cx, |child, _| child.mode().to_string()), "ask", "an agent that starts looser is moved to the parent's mode");
        child.update(cx, |child, cx| child.set_option("mode", "auto".into(), cx));
        assert_eq!(child.read_with(cx, |child, _| child.mode().to_string()), "ask", "the picker cannot loosen a child");
        child.update(cx, |child, cx| child.push(vec![Event::Mode { id: "full-access".into() }], cx));
        assert_eq!(child.read_with(cx, |child, _| child.mode().to_string()), "ask", "nor can the agent itself");
        assert!(child.read_with(cx, |child, _| child.child_meta("/p", Vec::new(), "ask")).is_err(), "a child starts no children");

        for _ in 1..MAX_CHILDREN {
            let meta = parent.read_with(cx, |parent, _| parent.child_meta("/p", Vec::new(), "ask")).unwrap();
            store.borrow_mut().save_session(meta).unwrap();
        }
        assert!(parent.read_with(cx, |parent, _| parent.child_meta("/p", Vec::new(), "ask")).is_err(), "at most {MAX_CHILDREN} children");
    }

    #[gpui_kit::test]
    fn a_policy_that_caps_the_mode_at_ask_hides_full_access_and_fails_a_start_in_it(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (store, _) = dumping_store("policy");
        store.borrow_mut().policy.max_mode = "ask".into();
        let modes = ["ask", "auto", "full-access"].map(|value| event::Choice { value: value.into(), name: value.into(), description: String::new() }).to_vec();
        let config = Event::Config { options: vec![ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: "ask".into(), choices: modes, via_mode: true }] };
        let free = cx.new(|cx| Session::open(store.clone(), Session::new_meta("/p", vec!["/nonexistent/agent".into()]), cx).unwrap());
        free.update(cx, |session, cx| session.push(vec![config], cx));
        let offered = free.read_with(cx, |session, _| session.offered()[0].choices.iter().map(|choice| choice.value.clone()).collect::<Vec<_>>());
        assert_eq!(offered, ["ask"], "full access is not offered");
        free.update(cx, |session, cx| session.set_option("mode", "full-access".into(), cx));
        assert_eq!(free.read_with(cx, |session, _| session.mode().to_string()), "ask");

        store.borrow_mut().change_settings(None, |settings| settings.agents.get_mut("Claude Code").unwrap().mode = "full-access".into()).unwrap();
        let meta = Session::new_meta(&std::env::temp_dir().to_string_lossy(), vec!["claude-agent-acp".into()]);
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());
        session.update(cx, |session, cx| session.send("hello".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| session.records.iter().any(|record| matches!(&record.event, Event::Error { text } if text.contains(crate::policy::PATH))));
        assert!(cx.update(|cx| session.read(cx).agent.is_none()), "the agent never started");
    }

    #[gpui_kit::test]
    fn a_rewind_retires_rows_that_stay_retired_after_a_reopen_while_the_log_keeps_them(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let root = std::env::temp_dir().join(format!("ade-rewind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = SessionMeta { agent_session: "old".into(), ..Session::new_meta("/p", vec!["/nonexistent/agent".into()]) };
        store.borrow_mut().save_session(meta.clone()).unwrap();
        let (mut log, _) = store.borrow().open_session(&meta.id).unwrap();
        let turn = |prompt: &str, reply: &str| {
            [Event::User { text: prompt.into(), attachments: Vec::new() }, Event::TurnStart, Event::AgentText { text: reply.into() }, Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }]
        };
        let events = turn("first", "one").into_iter().chain(turn("second", "two"));
        let records: Vec<Record> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        log.append(&records).unwrap();
        drop(log);
        let users = |session: &Session| session.records.iter().filter(|record| matches!(record.event, Event::User { .. })).count();

        let session = cx.new(|cx| Session::open(store.clone(), meta.clone(), cx).unwrap());
        let text = session.update(cx, |session, cx| session.rewind(1, cx));
        assert_eq!(text.as_deref(), Some("second"));
        session.read_with(cx, |session, _| {
            assert_eq!(users(session), 1);
            assert!(session.meta.handoff && session.meta.agent_session.is_empty(), "the next prompt starts a new agent session");
        });
        drop(session);

        let reopened = cx.new(|cx| Session::open(store.clone(), store.borrow().session(&meta.id).unwrap(), cx).unwrap());
        reopened.read_with(cx, |session, _| {
            assert_eq!(users(session), 1, "the retired rows stay retired");
            assert!(matches!(session.records.last().unwrap().event, Event::Rewind { from: 4 }));
            assert!(session.meta.handoff);
        });
        let (_, kept) = store.borrow().open_session(&meta.id).unwrap();
        assert_eq!(kept.len(), 9, "the file still holds every row");
        assert_eq!(
            event::history(reopened.read_with(cx, |session, _| session.records.clone()).iter().map(|record| &record.event), event::HANDOFF_BUDGET),
            "Earlier in this conversation, with another agent session:\n\nUser: first\n\nAgent: one\n\n"
        );
    }

    #[gpui_kit::test]
    fn a_handoff_of_a_200000_token_thread_sends_at_most_16000_tokens(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let root = std::env::temp_dir().join(format!("ade-handoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/p", vec!["/nonexistent/agent".into()]);
        let (mut log, _) = store.borrow().open_session(&meta.id).unwrap();
        // 100 turns of 2,000 bytes: 200,000 tokens at 1 token per byte.
        let events = (0..100).flat_map(|i| [Event::User { text: format!("prompt {i}"), attachments: Vec::new() }, Event::AgentText { text: "x".repeat(2_000 - 10) }]);
        let records: Vec<Record> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        assert!(records.iter().map(|record| serde_json::to_string(&record.event).unwrap().len()).sum::<usize>() >= 200_000);
        log.append(&records).unwrap();
        drop(log);
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());

        session.update(cx, |session, cx| session.switch_agent(vec!["/nonexistent/other".into()], None, cx));
        session.read_with(cx, |session, _| {
            assert!(session.meta.handoff);
            assert!(matches!(&session.records.last().unwrap().event, Event::Handoff { to, .. } if to == "other"));
        });
        let blocks = session.update(cx, |session, _| session.prompt("go on", &[]));
        let history = blocks[0]["text"].as_str().unwrap();
        assert!(history.len() <= 16_000 && history.len() > 16_000 - 2_100, "{} bytes", history.len());
        assert!(history.contains("prompt 99") && !history.contains("prompt 0\n"), "the newest turns are kept");
        assert_eq!(blocks[1]["text"], "go on");
        assert!(!session.read_with(cx, |session, _| session.meta.handoff), "only the next prompt carries it");
        assert_eq!(session.update(cx, |session, _| session.prompt("again", &[])).len(), 1);
    }

    #[gpui_kit::test]
    fn an_at_thread_attaches_that_threads_transcript(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let root = std::env::temp_dir().join(format!("ade-at-thread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let other = SessionMeta { id: "other".into(), title: "API work".into(), ..Session::new_meta("/p", vec!["/nonexistent/agent".into()]) };
        store.borrow_mut().save_session(other).unwrap();
        let (mut log, _) = store.borrow().open_session("other").unwrap();
        let events = [Event::User { text: "rename the endpoint".into(), attachments: Vec::new() }, Event::AgentText { text: "renamed to /v2/items".into() }];
        log.append(&(0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect::<Vec<_>>()).unwrap();
        let session = cx.new(|cx| Session::open(store.clone(), Session::new_meta("/p", vec!["/nonexistent/agent".into()]), cx).unwrap());

        let blocks = session.update(cx, |session, _| session.prompt("follow @thread:other and @thread:missing", &[]));
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[1]["text"], "The thread \"API work\" (session other), as attached with @thread:other:\n\nUser: rename the endpoint\n\nAgent: renamed to /v2/items\n\n");
    }

    #[gpui_kit::test]
    fn a_turn_left_open_by_a_crash_ends_as_aborted(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let root = std::env::temp_dir().join(format!("ade-aborted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta("/p", Vec::new());
        let (mut log, _) = store.borrow().open_session(&meta.id).unwrap();
        log.append(&[Record { seq: 0, at: 0, event: Event::TurnStart }, Record { seq: 1, at: 0, event: Event::AgentText { text: "half".into() } }]).unwrap();
        drop(log);
        let open = |cx: &mut gpui_kit::TestAppContext| cx.new(|cx| Session::open(store.clone(), meta.clone(), cx).unwrap());
        let session = open(cx);
        session.read_with(cx, |session, _| {
            assert_eq!(session.records.last().unwrap().event, Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
            assert_eq!(session.records.last().unwrap().seq, 2);
            assert!(!session.working());
        });
        assert_eq!(open(cx).read_with(cx, |session, _| session.records.len()), 3);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn close_cancels_open_requests_and_its_handle_ends_with_the_agent(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-close-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta(&std::env::temp_dir().to_string_lossy(), crate::fake::command());
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        session.update(cx, |session, cx| session.send("hold".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| session.agent.is_some());
        let pid = cx.update(|cx| session.read(cx).agent.as_ref().unwrap().pid()) as i32;
        let permission = Event::Permission { request: json!("p1"), title: "Run ls?".into(), options: Vec::new(), tool: Value::Null };
        session.update(cx, |session, cx| session.push(vec![permission], cx));

        let closing = session.update(cx, |session, cx| session.close(cx)).expect("the agent ran");
        closing.join().unwrap();

        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the agent is gone once the handle ends");
        let cancelled = Event::Answered { request: json!("p1"), answer: json!({"outcome": {"outcome": "cancelled"}}) };
        cx.update(|cx| assert!(session.read(cx).records.iter().any(|record| record.event == cancelled)));
    }

    /// A session on Claude Code under `account`, its agent the fake one of `dumping_store`, and its agent's pid once it
    /// runs.
    fn start_dumping(cx: &mut gpui_kit::TestAppContext, store: &Rc<RefCell<Store>>, account: &str) -> (gpui_kit::Entity<Session>, u32) {
        use gpui_kit::AppContext as _;
        let mut meta = Session::new_meta(&std::env::temp_dir().to_string_lossy(), vec!["claude-agent-acp".into()]);
        meta.account = account.into();
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());
        session.update(cx, |session, cx| session.send("hello".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| session.agent.is_some());
        let pid = cx.update(|cx| session.read(cx).agent.as_ref().unwrap().pid());
        (session, pid)
    }

    /// The store of a test whose Claude Code is the fake agent dumping into `<root>/dump`, with two accounts.
    fn dumping_store(name: &str) -> (Rc<RefCell<Store>>, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("ade-m12-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dump = root.join("dump");
        std::fs::create_dir_all(&dump).unwrap();
        let mut store = Store::open(&root).unwrap();
        let env = [("ADE_FAKE_DUMP".to_string(), dump.to_string_lossy().into_owned())].into();
        let claude = crate::store::AgentSettings { command: crate::fake::command(), env, accounts: vec!["work".into(), "home".into()], account: "work".into(), ..Default::default() };
        store.change_settings(None, |settings| _ = settings.agents.insert("Claude Code".into(), claude)).unwrap();
        (Rc::new(RefCell::new(store)), dump)
    }

    fn dumped(dump: &std::path::Path, pid: u32) -> Value {
        serde_json::from_str(&std::fs::read_to_string(dump.join(format!("{pid}.json"))).unwrap()).unwrap()
    }

    #[gpui_kit::test]
    fn an_imported_claude_session_resumes_its_agent_by_the_files_session_id(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let (store, dump) = dumping_store("import");
        let mut meta = crate::ui::history::import(&mut store.borrow_mut(), &crate::ui::history::tests::fixture()).unwrap();
        meta.cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());
        assert_eq!(cx.update(|cx| session.read(cx).records.len()), 10, "the imported conversation shows");
        session.update(cx, |session, cx| session.send("go on".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| session.agent.is_some());
        let pid = cx.update(|cx| session.read(cx).agent.as_ref().unwrap().pid());
        let started = dumped(&dump, pid);
        assert_eq!(started["method"], "session/resume");
        assert_eq!(started["params"]["sessionId"], "5f0c0c1e-1111-4222-8333-944455556666");
        session.update(cx, |session, cx| drop(session.close(cx).map(|closing| closing.join())));
    }

    #[gpui_kit::test]
    fn two_sessions_under_two_accounts_each_start_their_agent_in_its_own_config_directory(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let (store, dump) = dumping_store("accounts");
        let accounts = store.borrow().accounts();
        let (work, work_pid) = start_dumping(cx, &store, "work");
        let (home, home_pid) = start_dumping(cx, &store, "home");
        assert_ne!(work_pid, home_pid);
        let config = |pid| dumped(&dump, pid)["env"]["CLAUDE_CONFIG_DIR"].as_str().map(std::path::PathBuf::from);
        assert_eq!(config(work_pid), Some(accounts.join("Claude Code").join("work")));
        assert_eq!(config(home_pid), Some(accounts.join("Claude Code").join("home")));
        for session in [work, home] {
            session.update(cx, |session, cx| drop(session.close(cx).map(|closing| closing.join())));
        }
    }

    #[gpui_kit::test]
    fn a_new_session_takes_the_account_its_agent_picks_and_its_agent_gets_the_mcp_servers(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let (store, dump) = dumping_store("mcp");
        let server = json!({"name": "docs", "command": "docs-mcp", "args": ["--stdio"], "env": []});
        store.borrow_mut().change_settings(None, |settings| settings.mcp_servers = vec![server.clone(), json!({"type": "http", "name": "web", "url": "https://mcp.example", "headers": []})]).unwrap();
        let (session, pid) = start_dumping(cx, &store, "");
        cx.update(|cx| assert_eq!(session.read(cx).meta.account, "work", "a new session starts under the agent's account"));
        // The fake names no http in its mcpCapabilities, so it gets only the stdio server.
        assert_eq!(dumped(&dump, pid)["params"]["mcpServers"], json!([server]));
        session.update(cx, |session, cx| drop(session.close(cx).map(|closing| closing.join())));
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_hibernated_session_releases_its_agent_and_resumes_the_same_agent_session(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-hibernate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let meta = Session::new_meta(&std::env::temp_dir().to_string_lossy(), crate::fake::command());
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());
        session.update(cx, |session, cx| session.send("hello".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| turns_ended(session) == 1);
        // The fake agent answers the title request from a second process with its usual three chunks.
        wait_until(cx, &session, |session| session.meta.title == "chunk 0 chunk 1 chunk 2");
        let pid = cx.update(|cx| session.read(cx).agent.as_ref().expect("the agent runs").pid()) as i32;
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0);

        let after = session.read_with(cx, |session, _| session.settings().hibernate_after());
        cx.executor().advance_clock(after);
        cx.run_until_parked();
        cx.update(|cx| assert!(session.read(cx).agent.is_none() && session.read(cx).meta.asleep));
        let gone = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while unsafe { libc::kill(pid, 0) } == 0 && std::time::Instant::now() < gone {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the agent process is gone");

        session.update(cx, |session, cx| session.send("again".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| turns_ended(session) == 2);
        cx.update(|cx| {
            let session = session.read(cx);
            let started: Vec<(&str, bool)> = session
                .records
                .iter()
                .filter_map(|record| match &record.event {
                    Event::Started { agent_session, resumed, .. } => Some((agent_session.as_str(), *resumed)),
                    _ => None,
                })
                .collect();
            assert_eq!(started.len(), 2);
            assert_eq!((started[1].0, started[1].1), (started[0].0, true));
            assert!(!session.meta.asleep);
        });
        session.update(cx, |session, cx| session.close(cx));
    }
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_claude_code_session_that_exits_in_its_terminal_restarts_and_resumes_in_chat_with_the_same_agent_session(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-continue-in-chat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // A stand-in `claude` TUI: it writes its arguments, one run a line, and exits.
        let claude = root.join("claude");
        let args = root.join("args");
        std::fs::write(&claude, format!("#!/bin/sh\necho \"$@\" >> '{}'\n", args.display())).unwrap();
        std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let cwd = root.to_string_lossy().into_owned();
        let meta = Session::new_meta(&cwd, vec!["terminal".into(), claude.to_string_lossy().into_owned()]);
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        let started = |session: &Session| -> Vec<(String, bool)> {
            let started = session.records.iter().filter_map(|record| match &record.event {
                Event::Started { agent_session, resumed, .. } => Some((agent_session.clone(), *resumed)),
                _ => None,
            });
            started.collect()
        };

        session.update(cx, |session, cx| session.warm(cx));
        wait_until(cx, &session, |session| session.tui_exited());
        let id = cx.update(|cx| session.read(cx).meta.agent_session.clone());
        assert!(!id.is_empty(), "the terminal agent named its agent session");
        session.update(cx, |session, cx| session.restart_agent(cx));
        wait_until(cx, &session, |session| started(session).len() == 2 && session.tui_exited());
        let runs = std::fs::read_to_string(&args).unwrap();
        assert_eq!(runs.lines().collect::<Vec<_>>(), [format!("--session-id {id}"), format!("--session-id {id}")], "the restart keeps the agent session");

        session.update(cx, |session, cx| session.continue_in(crate::fake::command(), cx));
        session.update(cx, |session, cx| session.send("hi".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| turns_ended(session) == 1);
        cx.update(|cx| {
            let session = session.read(cx);
            assert_eq!(started(session).last(), Some(&(id.clone(), true)), "the chat resumed the terminal's agent session");
            assert_eq!(session.meta.cwd, cwd);
            assert!(session.records.iter().any(|record| matches!(record.event, Event::AgentText { .. })));
        });
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn an_agent_picked_while_the_warm_one_starts_gets_none_of_its_events(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-switch-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // An ACP agent named `name` that answers initialize after `delay` seconds and names its session `name`.
        let agent = |name: &str, delay: &str| {
            let script = root.join(format!("{name}.sh"));
            let init = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1,"agentInfo":{{"name":"{name}","version":"{name}"}}}}}}"#);
            let new = format!(r#"{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"{name}"}}}}"#);
            std::fs::write(&script, format!("read -r line; sleep {delay}; echo '{init}'\nread -r line; echo '{new}'\ncat > /dev/null\n")).unwrap();
            vec!["sh".to_string(), script.to_string_lossy().into_owned()]
        };
        let (warm, picked) = (agent("warm", "1"), agent("picked", "0"));
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let session = cx.new(|cx| Session::open(store, Session::new_meta(&root.to_string_lossy(), warm), cx).unwrap());
        session.update(cx, |session, cx| session.warm(cx));
        cx.run_until_parked();
        session.update(cx, |session, cx| session.switch_agent(picked, None, cx));
        // The warm agent sends its Started before the picked one starts, so by then any of its events got in.
        wait_until(cx, &session, |session| session.agent_version == "picked" && session.agent.is_some());
        cx.update(|cx| {
            let session = session.read(cx);
            assert_eq!(session.meta.agent_session, "picked");
            for record in &session.records {
                match &record.event {
                    Event::Started { agent_session, .. } => assert_eq!(agent_session, "picked"),
                    Event::Notice { text } => assert!(!text.contains("Could not resume"), "{text}"),
                    _ => {}
                }
            }
        });
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn the_first_turn_names_the_branch_of_the_sessions_worktree(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let repo = crate::workspace::test_support::repo("session-branch");
        let worktree = crate::workspace::test_support::new_worktree(&repo, "s1");
        let store = Rc::new(RefCell::new(Store::open(&repo.parent().unwrap().join("store")).unwrap()));
        let meta = SessionMeta { id: "s1".into(), ..Session::new_meta(&worktree.path.to_string_lossy(), crate::fake::command()) };
        let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
        session.update(cx, |session, cx| session.send("hello".into(), Vec::new(), cx));
        wait_until(cx, &session, |session| session.records.iter().any(|record| matches!(&record.event, Event::Notice { text } if text.starts_with("Branch renamed"))));
        // The fake agent answers each side turn with "chunk 0 chunk 1 chunk 2"; the slug keeps five words.
        assert_eq!(crate::workspace::git(&worktree.path, &["branch", "--show-current"]).unwrap(), "ade/chunk-0-chunk-1-chunk");
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn a_side_turn_turns_down_a_permission_request_and_ends_at_its_deadline(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let dir = std::env::temp_dir().join(format!("ade-m3-side-turn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Asks for a permission on the prompt, then says whether the answer turned it down.
        let agent = dir.join("asking-agent.sh");
        std::fs::write(
            &agent,
            r#"read -r line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r line; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}'
read -r line; echo '{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"title":"rm"},"options":[]}}'
read -r answer
case "$answer" in *cancelled*) heard=cancelled ;; *) heard=other ;; esac
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'$heard'"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
cat > /dev/null
"#,
        )
        .unwrap();
        let command = vec!["sh".to_string(), agent.to_string_lossy().into_owned()];
        let cwd = dir.to_string_lossy().into_owned();
        let reply = cx.foreground_executor().block_test(side_turn(&(command.clone(), Launch::default()), &cwd, "go".into(), std::future::pending()));
        assert_eq!(reply.unwrap(), "cancelled");
        // Never answers, not even initialize: the deadline, already over, stops the side turn.
        let silent = vec!["sh".to_string(), "-c".to_string(), "cat > /dev/null".to_string()];
        let (ended, end) = async_channel::bounded::<()>(1);
        drop(ended);
        let stopped = cx.foreground_executor().block_test(side_turn(&(silent, Launch::default()), &cwd, "go".into(), async move {
            let _ = end.recv().await;
        }));
        assert!(stopped.unwrap_err().contains("ran past"));
    }

    #[gpui_kit::test]
    fn a_side_turn_of_a_terminal_agent_starts_no_second_tui(cx: &mut gpui_kit::TestAppContext) {
        let cwd = std::env::temp_dir().join(format!("ade-side-tui-{}", std::process::id())).to_string_lossy().into_owned();
        let command = vec!["terminal".to_string(), "cat".to_string()];
        let reply = cx.foreground_executor().block_test(side_turn(&(command.clone(), Launch::default()), &cwd, "go".into(), std::future::pending()));
        assert!(reply.unwrap_err().contains("terminal"));
        assert!(crate::terminal::in_dir(&cwd).is_empty(), "the side turn started a TUI");
    }

    #[gpui_kit::test]
    fn a_terminal_agent_shows_its_tui_working_and_a_finished_turn_while_hidden_as_unread(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        // The TUI's PTY reader and its hooks report from their own threads.
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("ade-tui-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Rc::new(RefCell::new(Store::open(&root).unwrap()));
        let cwd = root.to_string_lossy().into_owned();
        let meta = Session::new_meta(&cwd, vec!["terminal".into(), "cat".into()]);
        let session = cx.new(|cx| Session::open(store.clone(), meta, cx).unwrap());
        session.update(cx, |session, cx| session.warm(cx));
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(session.read(cx).status(), Status::Idle));
        let tui = crate::terminal::in_dir(&cwd).into_iter().find(|terminal| terminal.name == "agent").expect("the TUI runs");

        tui.report(true, true);
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(session.read(cx).status(), Status::Working));
        session.update(cx, |session, cx| session.hibernate(cx));
        cx.update(|cx| assert!(session.read(cx).agent.is_some(), "a working TUI is not hibernated"));

        tui.report(false, true);
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(session.read(cx).status(), Status::Done));
        assert!(store.borrow().session(&cx.update(|cx| session.read(cx).meta.id.clone())).unwrap().unread);
        session.update(cx, |session, cx| _ = session.close(cx));
    }
}
