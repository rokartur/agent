//! The message field of a conversation with everything around it (`Composer` in `composer.tsx`): the state its parts
//! share, what each of them is told, its keys and its picture. Sending is in `sending.rs`, slash commands and dialogs in
//! `commands.rs`.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use ade_core::event::{Command, ConfigOption};
use ade_host::branches::Relations;
use ade_host::environments::EnvironmentsView;
use ade_host::ipc::AgentChoice;
use ade_host::providers::{ProvidersView, SessionLimits};
use ade_host::thread::DraftFresh;
use ade_host::window::SessionInfo;
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, DragMoveEvent, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, Global, KeyUpEvent, Keystroke, ModifiersChangedEvent, MouseDownEvent, Pixels,
    Role, SharedString, Stateful, Subscription, Task, WeakEntity, Window, WindowId, div,
};
use serde_json::Value;

use super::actions::{Action, Press, mid_turn, primary_action};
use super::attachments::{Arrived, Attachment, inbox};
use super::background::Background;
use super::chips::{QuoteActs, citations_row, mentions_row, terminal_row};
use super::citations::{self, known_quotes};
use super::field::{Around, Field, FieldEvent, HIGHLIGHT_LIMIT, Suggested, letters, pad};
use super::files::{Files, FilesEvent};
use super::goals::{self, Adapter};
use super::layout::{COMPACT_WIDTH, NARROW_VIEW, Rest, collapses};
use super::limits::length_problem;
use super::markdown::Edit;
use super::mentions::{Chip, Known, without_chip};
use super::models::{self, Harness};
use super::parallel::Parallel;
use super::parts::{self, Add};
use super::pickers::{self, PickerEvent, Pickers};
use super::pill;
use super::question::secret_request;
use super::question_form::{FormEvent, QuestionForm, Request, to_host};
use super::queue::{Queue, queue_of};
use super::queue_list::{QueueEvent, QueueList};
use super::secret_card::SecretCard;
use super::send::{self, Enter, Primary, PrimaryState};
use super::side_question::SideQuestion;
use super::stash_drawer::{StashDrawer, StashEvent};
use super::trigger_menu::{MenuEvent, Offer, TriggerMenu};
use super::workspace_paths::{WorkspacePaths, prefix};
use crate::i18n::{tr, tr_with};
use crate::look::elements::{self, Asks, Hook};
use crate::look::page::{px, text};
use crate::look::{fade, look, page_width};
use crate::prefs::{self, FollowUp, SendShortcut};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::drafts::{Failed, Writer};
use crate::ui::files::comments;
use crate::ui::files::explorer::mention_suffix;
use crate::ui::files::explorer_view::FileDrag;
use crate::ui::files::review::Chips;
use crate::ui::keys;
use crate::ui::kit::button::Variant;
use crate::ui::kit::{dialog, label, motion};
use crate::ui::nav::{self, Go, Page};
use crate::ui::onboarding::fresh_start::{self, FreshStart};
use crate::ui::sessions::queue::HostQueue;
use crate::ui::sidebar::Carried;
use crate::ui::thread::children::ChildApprovals;
use crate::ui::thread::conversation::Conversation;
use crate::ui::thread::ground::{Ground, Preparing, Said, State, ground};
use crate::ui::thread::permission;
use crate::ui::thread::reply::Replies;
use crate::ui::thread::rows::{Body, Footer, Permission};
use crate::ui::voice::controller::Release;
use crate::ui::voice::dictation::{self, Aim, Dictation, Heard};
use crate::{host, storage};

/// A composer of this width or less does without the words of "Open provider settings".
const SMALL: f32 = 460.;
/// A text over this many lines takes the field's whole row.
const ONE_LINE: f32 = 1.5;

/// The draft as the host keeps it.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Saved {
    text: String,
    paths: Vec<String>,
    fresh: bool,
}

/// What the agent waits on, drawn over the field.
pub(super) enum Asked {
    Permission(Permission),
    Secret(Entity<SecretCard>),
    Question(Entity<QuestionForm>, #[allow(dead_code)] Subscription),
}

/// What the composer reads of its conversation, its session and the host.
#[derive(Default)]
pub(super) struct Facts {
    pub state: State,
    pub info: Option<SessionInfo>,
    /// The command line of the session's agent.
    pub agent: Vec<String>,
    enter_sends: bool,
    hidden_skills: Vec<String>,
    pub config: Vec<ConfigOption>,
    pub commands: Vec<Command>,
    pub goals: Option<Adapter>,
    /// A turn runs.
    pub working: bool,
    /// The agent waits for an answer.
    pub asks: bool,
}

impl Facts {
    /// Where the session runs, as the stash names it: files and keys of a draft are there.
    pub fn environment(&self) -> String {
        match &self.info {
            Some(SessionInfo { remote_host: Some(host), .. }) if !host.is_empty() => format!("host:{host}"),
            Some(info) if info.remote_cwd.as_ref().is_some_and(|cwd| !cwd.is_empty()) => format!("remote-session:{}", info.id),
            _ => "local".into(),
        }
    }

    pub fn remote(&self) -> bool {
        self.environment() != "local"
    }

    pub fn private(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.private == Some(true))
    }

    /// The session leaves no trace of itself.
    pub fn untraced(&self) -> bool {
        self.agent.iter().any(|argument| argument == "--no-session")
    }

    pub fn project(&self) -> String {
        self.info.as_ref().map(|info| if info.project.is_empty() { info.cwd.clone() } else { info.project.clone() }).unwrap_or_default()
    }

    pub fn is_codex(&self) -> bool {
        !self.state.served && self.agent.iter().any(|argument| argument == "app-server")
    }

    /// The agent takes text into its running turn, though it is not Agent's own.
    pub fn claude_steer(&self) -> bool {
        if self.state.served {
            return false;
        }
        let named = |argument: &str| {
            let name = argument.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
            matches!(name.strip_suffix(".exe").unwrap_or(&name), "claude-agent-acp" | "claude-code-acp")
        };
        self.agent.first().is_some_and(|program| matches!(program.as_str(), "ade-grok" | "opencode" | "kiro-cli")) || self.agent.iter().any(|argument| named(argument))
    }

    /// The host names the command `name`.
    pub fn has(&self, name: &str) -> bool {
        self.commands.iter().any(|command| command.name == name)
    }

    pub fn waits(&self, text: &str) -> bool {
        send::waits_for_turn(text, self.commands.iter().map(|command| (command.name.as_str(), command.wait_for_turn)))
    }
}

/// A prompt that was sent, to give back when its turn is stopped before an answer.
pub(super) struct Submitted {
    pub text: String,
    pub files: Vec<Attachment>,
    /// The turn's footer when Stop was pressed.
    pub cancelled: Option<i64>,
}

/// A session a command opened that could not be shown.
#[derive(Clone)]
pub(super) struct Destination {
    pub host: Option<String>,
    pub session: String,
    pub fresh: bool,
}

/// Lists that say what a mention in the draft is, read once it has one.
#[derive(Default)]
struct Lists {
    files: Option<Held<Vec<String>>>,
    relations: Option<Held<Relations>>,
    machines: Option<Held<EnvironmentsView>>,
}

pub struct Composer {
    pub(super) id: String,
    pub(super) lane: bool,
    pub(super) ground: Entity<Ground>,
    pub(super) conversation: Entity<Conversation>,
    pub(super) facts: Rc<Facts>,
    pub(super) field: Entity<Field>,
    pub(super) files: Entity<Files>,
    pub(super) menu: Entity<TriggerMenu>,
    paths: Entity<WorkspacePaths>,
    pub(super) pickers: Entity<Pickers>,
    pub(super) parallel: Entity<Parallel>,
    pub(super) queue: Entity<Queue<Attachment>>,
    list: Entity<QueueList>,
    /// The messages other apps left for the session.
    outside: Entity<HostQueue>,
    /// The comments on files that go with the next message.
    reviews: Entity<Chips>,
    pub(super) drawer: Entity<StashDrawer>,
    approvals: Entity<ChildApprovals>,
    pub(super) dictation: Entity<Dictation>,
    pub(super) fresh: Entity<FreshStart>,
    draft: Entity<Writer<Saved>>,
    /// The open request, by its id and its row.
    asked: Option<(Value, i64, Asked)>,
    /// The request that was open at the last single press.
    pressed_on: Option<Value>,
    providers: Held<ProvidersView>,
    on_path: Option<Held<Vec<AgentChoice>>>,
    limits: Option<Held<SessionLimits>>,
    lists: Lists,
    around: Around,

    /// The composer with its cards and menus.
    pub(super) focus: FocusHandle,
    /// The card of a request.
    card: FocusHandle,
    /// The field had the caret: until then a mention goes to its end.
    used: bool,

    pub(super) problem: SharedString,
    pub(super) notice: SharedString,
    save_error: SharedString,
    /// What a screen reader hears of something that shows by itself.
    said: SharedString,
    pub(super) lost_retry: Option<(String, usize)>,
    pub(super) lost_stash: Option<SharedString>,
    pub(super) destination: Option<Destination>,
    folder_note: Option<(SharedString, Task<()>)>,

    // Sending.
    pub(super) sending: bool,
    pub(super) submitted: Option<Submitted>,
    pub(super) after_send: Option<(nav::After, Option<String>)>,
    pub(super) in_flight: bool,
    pub(super) sending_now: bool,
    /// The message the host was too busy for once already.
    pub(super) deferred: Option<u64>,
    pub(super) steering: BTreeSet<u64>,
    pub(super) recalling: bool,
    pub(super) retrying: bool,
    /// The last footer before a shell command ran: the queue waits for the next.
    pub(super) shell_after: Option<i64>,
    pub(super) pulls: BTreeSet<u64>,
    /// Queue and Steer of a running turn wait for the host.
    mid_turn: bool,
    /// The prompt the agent expects next, and which draft it is for.
    offer: Option<SharedString>,
    pub(super) turn: u64,

    // Commands.
    /// What a command answered shows.
    pub(super) panel: bool,
    pub(super) replies: Entity<Replies>,
    pub(super) side: Entity<SideQuestion>,
    pub(super) waiting: bool,
    pub(super) revision: u64,
    pub(super) handling: bool,
    pub(super) exit_until: Option<Instant>,
    pub(super) feedback: Option<Entity<super::commands::Feedback>>,
    pub(super) comment: Option<super::citation_comment::Comment>,
    pub(super) dangerous: Option<(ConfigOption, String, dialog::Handle)>,
    pub(super) background: Option<(Entity<Background>, Subscription)>,

    // The picture.
    /// The draft takes a row of its own, until the field is empty again.
    expanded: bool,
    /// It takes more than one line now.
    tall: bool,
    /// Files of the system are over the window.
    dropping: bool,
    /// The one-line row was pressed: the field is drawn, so that it can take the focus.
    unfolded: bool,
    width: Pixels,
    /// Where the field is in the window: what flies there needs it.
    pub(super) place: Option<Bounds<Pixels>>,
    todos: bool,
    /// The model a link asked for, until the agent says which it offers.
    pub(super) linked: Option<super::linked::Asked>,
    _heard: Vec<Subscription>,
}

/// The composers on screen, for what is done to one from elsewhere.
#[derive(Default)]
struct Shown(Vec<(WindowId, String, WeakEntity<Composer>)>);

impl Global for Shown {}

/// The composer of session `id`, that of `window` first.
pub fn shown(id: &str, window: Option<WindowId>, cx: &mut App) -> Option<Entity<Composer>> {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|(_, _, composer)| composer.upgrade().is_some());
    let of = |entry: &&(WindowId, String, WeakEntity<Composer>)| entry.1 == id;
    shown.iter().filter(of).find(|entry| Some(entry.0) == window).or_else(|| shown.iter().find(of)).and_then(|(_, _, composer)| composer.upgrade())
}

/// A side question is never kept as a draft.
fn draft_text(text: String) -> String {
    let words = text.trim_start();
    let side = words.get(..4).is_some_and(|name| name.eq_ignore_ascii_case("/btw")) && words[4..].chars().next().is_none_or(char::is_whitespace);
    if side { String::new() } else { text }
}

fn hidden(info: Option<&SessionInfo>, cx: &App) -> Vec<String> {
    let host = info.and_then(|info| info.remote_host.clone()).filter(|host| !host.is_empty());
    let folder = info.and_then(|info| if host.is_some() { info.remote_cwd.clone() } else { Some(info.project.clone()) }).filter(|folder| !folder.is_empty());
    let read = |folder: Option<String>| -> Vec<String> { storage::load(&format!("agent.skills.hidden.v1:{}", serde_json::json!([host, folder])), cx).unwrap_or_default() };
    let mut hidden = read(None);
    if folder.is_some() {
        hidden.extend(read(folder));
    }
    hidden
}

impl Focusable for Composer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<()> for Composer {}

impl Composer {
    /// The composer of session `id`; `lane` is one beside the chat. The conversation's records are read already.
    pub fn new(id: String, lane: bool, window: &mut Window, cx: &mut Context<Composer>) -> Composer {
        // The window's keys hear a press before the composer does: only so it knows a held key from a new press.
        keys::install(window, cx);
        let ground = ground(&id, lane, window, cx);
        let conversation = ground.read(cx).conversation.clone();
        let (text, paths, armed) = {
            let live = conversation.read(cx).live.read(cx);
            live.transcript.as_ref().map(|transcript| (transcript.draft.clone(), transcript.draft_attachments.clone(), transcript.draft_fresh)).unwrap_or_default()
        };
        let folded = super::pastes::fold(&text, &super::pastes::pastes_of(&id, cx).borrow());
        let field = cx.new(|cx| Field::new(&id, &folded, window, cx));
        let files = cx.new(|cx| Files::new(&id, &paths, cx));
        let menu = cx.new(|cx| TriggerMenu::new(&id, &field, cx));
        let folders = cx.new(|cx| WorkspacePaths::new(&id, &field, cx));
        let parallel = cx.new(|_| Parallel::new(&id));
        let pickers = cx.new(|cx| Pickers::new(parallel.clone(), cx));
        let queue = queue_of::<Attachment>(&id, cx);
        let list = cx.new(|cx| QueueList::new(queue.clone(), cx));
        let outside = cx.new(|cx| HostQueue::new(id.clone(), cx));
        let reviews = cx.new(|cx| Chips::new(id.clone(), cx));
        let drawer = cx.new(|cx| StashDrawer::new(&id, cx));
        let replies = super::commands::replies(&id, cx);
        let side = {
            let (into, reports) = (cx.weak_entity(), cx.weak_entity());
            let insert = Rc::new(move |words: String, window: &mut Window, cx: &mut App| drop(into.update(cx, |this, cx| this.field.update(cx, |field, cx| field.set(words, window, cx)))));
            let report = Rc::new(move |problem: String, _: &mut Window, cx: &mut App| drop(reports.update(cx, |this, cx| this.report(problem, cx))));
            cx.new(|cx| SideQuestion::new(&id, insert, report, window, cx))
        };
        let approvals = cx.new(|cx| ChildApprovals::new(conversation.clone(), cx));
        let dictation = cx.new(|cx| Dictation::new(None, window, cx));
        let fresh = cx.new(|_| FreshStart::new(id.clone(), armed, true));
        let saved = Saved { text, paths, fresh: armed };
        let draft = {
            let (id, this, live) = (id.clone(), cx.weak_entity(), conversation.read(cx).live.downgrade());
            cx.new(|_| {
                Writer::new(saved, move |next: &Saved, before: &Saved, cx: &mut App| {
                    // The session as other views keep it goes along: opened again, it starts with this draft.
                    let keep = |saved: &Saved| {
                        let (live, saved) = (live.clone(), saved.clone());
                        move |cx: &mut App| drop(live.update(cx, |live, _| live.drafted(saved.text, saved.paths, saved.fresh)))
                    };
                    keep(next)(cx);
                    let undo = keep(before);
                    let (id, next, before) = (id.clone(), next.clone(), before.clone());
                    let fresh = DraftFresh { previous: before.fresh, value: next.fresh };
                    let saving = host::blocking(move |app| ade_host::thread::save_draft(app, id, next.text, Some(next.paths), Some(before.text), Some(before.paths), Some(fresh)), cx);
                    let this = this.clone();
                    cx.spawn(async move |cx| {
                        let saved = saving.await;
                        if saved.is_ok() {
                            let _ = this.update(cx, |this, cx| {
                                if !std::mem::take(&mut this.save_error).is_empty() {
                                    cx.notify();
                                }
                            });
                        } else {
                            cx.update(undo);
                        }
                        saved
                    })
                })
            })
        };
        let providers = query::blocking("providers", |app| Ok(ade_host::providers::providers_view(app.state())), cx).fresh_for(Duration::from_secs(30), cx);
        let sessions = (*data::sessions(cx)).clone();
        let inbox = inbox(cx);
        let stash = super::stash::stash(cx);
        let (focus, card) = (cx.focus_handle(), cx.focus_handle());
        let typed = field.focus_handle(cx);
        ground.update(cx, |ground, _| ground.field = Some(typed));

        let mut heard = vec![
            cx.observe_in(&conversation, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&ground, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&*providers, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&sessions, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&files, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&queue, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&stash, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&fresh, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&parallel, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe_in(&dictation, window, |this, _, window, cx| this.changed(window, cx)),
            cx.observe(&menu, |_, _, cx| cx.notify()),
            cx.observe(&approvals, |_, _, cx| cx.notify()),
            cx.observe(&outside, |_, _, cx| cx.notify()),
            cx.observe(&reviews, |_, _, cx| cx.notify()),
            cx.observe_global::<crate::ui::appearance::Appearance>(|_, cx| cx.notify()),
            cx.observe_self(|this, cx| {
                let problem = tr(&this.problem, cx);
                this.replies.update(cx, |replies, cx| replies.wait(this.waiting, problem, cx));
            }),
            super::linked::listen(&id, window, cx),
            storage::observe("agent.skills.hidden.v1:", cx, |_, _, cx| cx.notify()),
            cx.subscribe_in(&ground, window, Self::wished),
            cx.subscribe_in(&field, window, Self::typed),
            cx.subscribe_in(&menu, window, |this, _, event, window, cx| match event {
                MenuEvent::PullRequest(number) => this.attach_pull_request(*number, window, cx),
                MenuEvent::Report(problem) => this.report(problem.clone(), cx),
            }),
            cx.subscribe_in(&files, window, |this, _, event, window, cx| match event {
                FilesEvent::Refused(reason) => this.report(reason.clone(), cx),
                FilesEvent::Back => this.focus_field(window, cx),
            }),
            cx.subscribe_in(&pickers, window, |this, _, event, window, cx| match event {
                PickerEvent::Agent(command) => {
                    this.parallel.update(cx, |parallel, cx| parallel.clear(cx));
                    this.pick_agent(command.clone(), window, cx);
                }
                PickerEvent::Option(option, value) => this.pick_option(option.clone(), value.clone(), window, cx),
                PickerEvent::Back => this.focus_answer(window, cx),
            }),
            cx.subscribe_in(&list, window, |this, _, event, window, cx| match event {
                QueueEvent::SendNow(id) => this.send_entry_now(*id, cx),
                QueueEvent::Edit(id) => this.edit_entry(*id, window, cx),
                QueueEvent::CancelEdit => this.cancel_edit(window, cx),
                QueueEvent::Resume => this.queue.update(cx, |queue, cx| {
                    queue.resume();
                    cx.notify();
                }),
            }),
            cx.subscribe_in(&drawer, window, |this, _, event, window, cx| {
                let StashEvent::Restore(id) = event;
                this.restore_stash(id, window, cx);
            }),
            cx.subscribe_in(&dictation, window, Self::dictated),
            cx.subscribe_in(&fresh, window, |this, _, event, window, cx| match event {
                fresh_start::Event::Opened(next) => this.open_session(next.clone(), true, window, cx),
                fresh_start::Event::Focus => this.focus_field(window, cx),
                fresh_start::Event::Failed(error) => this.report(error.clone(), cx),
            }),
            cx.subscribe(&draft, |this, _, failed: &Failed, cx| {
                this.save_error = failed.0.clone().into();
                cx.notify();
            }),
            cx.subscribe_in(&inbox, window, |this, _, arrived: &Arrived, _, cx| {
                if arrived.0 == this.id {
                    this.take_arrived(cx);
                }
            }),
            cx.on_focus_out(&focus, window, |this, _, _, cx| {
                this.exit_until = None;
                cx.notify();
            }),
            cx.on_focus_in(&focus, window, |_, _, cx| cx.notify()),
            cx.on_focus_in(&field.focus_handle(cx), window, |this, _, _| this.used = true),
            cx.on_release(|this: &mut Composer, cx| {
                // What was typed last is still on its way to the host.
                Writer::flush(&this.draft, cx).detach();
            }),
        ];
        let (this, owner) = (cx.weak_entity(), window.window_handle());
        heard.push(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != owner || keys::taken(cx) {
                return;
            }
            if this.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or(false) {
                keys::take(cx);
            }
        }));
        let sent = conversation.clone();
        let (session, weak) = (id.clone(), cx.weak_entity());
        field.update(cx, |field, _| {
            field.history(move |cx| {
                let conversation = sent.read(cx);
                let (prompts, _) = crate::ui::thread::earlier::sent_prompts(conversation.rows(), usize::MAX);
                super::history::entries(prompts.into_iter().map(|prompt| super::history::Entry { id: prompt.row.to_string(), text: prompt.text }))
            });
            field.on_paste(move |pasted, window, cx| {
                let back = weak.clone();
                let insert = move |words: &str, window: &mut Window, cx: &mut App| {
                    let _ = back.update(cx, |this, cx| this.insert_key(words, window, cx));
                };
                super::pasted_key_dialog::paste(&session, pasted, insert, window, cx)
            });
        });
        let at = cx.weak_entity();
        cx.default_global::<Shown>().0.push((window.window_handle().window_id(), id.clone(), at));
        cx.defer_in(window, |this, _, cx| this.take_arrived(cx));

        let mut composer = Composer {
            id,
            lane,
            ground,
            conversation,
            facts: Rc::default(),
            field,
            files,
            menu,
            paths: folders,
            pickers,
            parallel,
            queue,
            list,
            outside,
            reviews,
            drawer,
            approvals,
            dictation,
            fresh,
            draft,
            asked: None,
            pressed_on: None,
            providers,
            on_path: None,
            limits: None,
            lists: Lists::default(),
            around: Around::default(),
            focus,
            card,
            used: false,
            problem: SharedString::default(),
            notice: SharedString::default(),
            save_error: SharedString::default(),
            said: SharedString::default(),
            lost_retry: None,
            lost_stash: None,
            destination: None,
            folder_note: None,
            sending: false,
            submitted: None,
            after_send: None,
            in_flight: false,
            sending_now: false,
            deferred: None,
            steering: BTreeSet::new(),
            recalling: false,
            retrying: false,
            shell_after: None,
            pulls: BTreeSet::new(),
            mid_turn: false,
            offer: None,
            turn: 0,
            panel: false,
            replies,
            side,
            waiting: false,
            revision: 0,
            handling: false,
            exit_until: None,
            feedback: None,
            comment: None,
            dangerous: None,
            background: None,
            expanded: false,
            tall: false,
            dropping: false,
            unfolded: false,
            width: px(0.),
            place: None,
            todos: false,
            linked: None,
            _heard: heard,
        };
        composer.sync(window, cx);
        composer
    }

    // --- What it knows ---------------------------------------------------------------------------------------------

    fn read(&self, cx: &mut App) -> Facts {
        let info = data::session(&self.id, cx);
        let state = self.ground.read(cx).state.clone();
        let conversation = self.conversation.read(cx);
        let thread = &conversation.shown.thread;
        let live = conversation.live.read(cx);
        let transcript = live.transcript.as_ref();
        let agent = transcript.map(|transcript| transcript.command.clone()).unwrap_or_default();
        let goals = goals::adapter(&agent, state.served, thread.agent_version.as_deref(), &thread.commands);
        let mut hidden_skills = transcript.map(|transcript| transcript.hidden_skills.clone()).unwrap_or_default();
        hidden_skills.extend(hidden(info.as_ref(), cx));
        Facts {
            enter_sends: transcript.is_none_or(|transcript| transcript.enter_sends),
            hidden_skills,
            config: thread.config.clone(),
            commands: goals::menu(goals, &thread.commands),
            goals,
            working: conversation.working(),
            asks: conversation.working() && thread.open_request().is_some(),
            agent,
            info,
            state,
        }
    }

    /// The last footer of the thread: a turn's, or that of a shell command.
    pub(super) fn last_footer(&self, cx: &App) -> Option<(i64, Footer)> {
        self.conversation.read(cx).rows().iter().rev().find_map(|row| Some((row.id, row.footer()?.clone())))
    }

    /// A turn runs, or a message is on its way.
    pub(super) fn busy(&self, cx: &App) -> bool {
        let shell = self.shell_after.is_some_and(|after| {
            let footer = self.last_footer(cx);
            !self.facts.state.offline && footer.is_none_or(|(id, footer)| id == after || footer.ended.is_none())
        });
        self.facts.working || self.sending || shell
    }

    /// A served turn runs, takes messages and asks nothing.
    fn live(&self, cx: &App) -> bool {
        let facts = &self.facts;
        facts.state.served && self.busy(cx) && !facts.asks && self.queue.read(cx).editing.is_none() && !facts.state.offline
    }

    pub(super) fn shortcut(&self, cx: &App) -> SendShortcut {
        prefs::get(cx).send_shortcut.unwrap_or(if self.facts.enter_sends { SendShortcut::Enter } else { SendShortcut::ModEnter })
    }

    pub(super) fn follow_up(&self, cx: &App) -> FollowUp {
        let prefs = prefs::get(cx);
        if prefs.follow_up_override { prefs.follow_up_behavior } else { FollowUp::Steer }
    }

    /// The agents a thread can go on with. Old installations may only have what is on the `PATH`; a provider that was
    /// turned off stays hidden.
    pub(super) fn agents(&mut self, cx: &mut Context<Self>) -> Vec<Harness> {
        if self.providers.error(cx).is_some() {
            let on_path = self.on_path.get_or_insert_with(|| query::query("agents", |app| async move { ade_host::ipc::agents_on_path(app.state()).await }, cx).fresh_for(Duration::from_secs(30), cx));
            return on_path.data(cx).map(|agents| agents.iter().map(|agent| Harness { name: agent.name.clone(), command: agent.command.clone() }).collect()).unwrap_or_default();
        }
        let project = self.facts.project();
        let Some(view) = self.providers.data(cx) else { return Vec::new() };
        let on = |entry: &&ade_host::providers::ProviderEntry| entry.project_enabled.get(&project).copied().unwrap_or(entry.enabled) && entry.path.is_some();
        view.providers.iter().filter(on).map(|entry| Harness { name: entry.name.clone(), command: entry.command.clone() }).collect()
    }

    /// Codex runs on the account's ChatGPT plan.
    fn chatgpt(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.facts.agent.iter().any(|argument| argument == "app-server") {
            return false;
        }
        let id = self.id.clone();
        let limits = self.limits.get_or_insert_with(|| query::blocking(format!("session-limits/{id}"), move |app| ade_host::providers::session_limits(app, id.clone()), cx));
        limits.data(cx).is_some_and(|limits| limits.chatgpt)
    }

    /// What the names in the draft are. A list is read once the draft can name something of it.
    fn known(&mut self, value: &str, cx: &mut Context<Self>) -> Known {
        let id = self.id.clone();
        let facts = self.facts.clone();
        let mentions = value.contains('@');
        let links = value.contains("://session/") || value.contains("://threads/");
        if mentions && self.lists.files.is_none() {
            let of = id.clone();
            self.lists.files = Some(
                query::query(
                    format!("composer/{id}/files"),
                    move |app| {
                        let of = of.clone();
                        async move { ade_host::thread::session_files(app.state(), of).await }
                    },
                    cx,
                )
                .fresh_for(Duration::from_secs(60), cx),
            );
            self.lists.machines = Some(query::blocking("composer/machines", |app| ade_host::environments::environments_view(app.state(), app.state()), cx).fresh_for(Duration::from_secs(30), cx));
        }
        if (mentions || links) && self.lists.relations.is_none() {
            self.lists.relations = Some(query::blocking(format!("composer/{id}/relations"), move |app| ade_host::branches::branch_relations(app.state(), app.state(), id.clone()), cx));
        }
        let skills = facts.commands.iter().filter_map(|command| command.name.strip_prefix("skill:").map(str::to_string)).collect();
        // A project is named by its path alone.
        let projects = if mentions || value.contains(['/', '\\']) { data::projects(cx).data(cx).cloned() } else { None };
        let projects = projects.map(|list| list.iter().map(|project| (project.path.clone(), project.name.clone())).collect());
        if !mentions && !links {
            return Known { projects, skills: Some(skills), ..Known::default() };
        }
        let mut sessions: std::collections::BTreeMap<String, String> =
            data::sessions(cx).data(cx).map(|list| list.iter().map(|session| (session.id.clone(), session.title.clone())).collect()).unwrap_or_default();
        if let Some(relations) = self.lists.relations.as_ref().and_then(|held| held.data(cx)) {
            let untitled = tr("Side chat", cx);
            sessions.extend(relations.side_chats.iter().map(|side| (side.id.clone(), if side.title.is_empty() { untitled.to_string() } else { side.title.clone() })));
        }
        let environments = self.lists.machines.as_ref().and_then(|held| held.data(cx)).map(|view| {
            let local = if view.local.name.is_empty() { tr("This computer", cx).to_string() } else { view.local.name.clone() };
            std::iter::once(("local".to_string(), local)).chain(view.hosts.iter().map(|host| (host.id.replace('@', "%40"), host.label.clone()))).collect()
        });
        Known {
            projects,
            files: self.lists.files.as_ref().and_then(|held| held.data(cx)).map(|files| files.iter().cloned().collect()),
            skills: Some(skills),
            sessions: (!sessions.is_empty()).then_some(sessions),
            models: Some(models::mentions(&facts.config, &facts.agent).into_iter().map(|model| (model.id, model.label)).collect()),
            environments,
        }
    }

    // --- What its parts are told -----------------------------------------------------------------------------------

    pub(super) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(window, cx);
        cx.notify();
    }

    /// Tells every part what it depends on, and sends what waits when it can go. It changes nothing when nothing did.
    pub(super) fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let facts = Rc::new(self.read(cx));
        let before = std::mem::replace(&mut self.facts, facts.clone());
        if facts.working && !before.working {
            // A turn someone else starts leaves the offer without its answer.
            self.offer = None;
            self.move_on(window, cx);
        } else if before.working && !facts.working {
            self.give_back(window, cx);
        }
        self.follow_request(window, cx);
        self.follow_linked(window, cx);
        self.follow_dangerous(window, cx);
        if self.shell_after.is_some() && self.last_footer(cx).is_some_and(|(id, footer)| Some(id) != self.shell_after && footer.ended.is_some()) {
            self.shell_after = None;
        }

        let value = self.field.read(cx).value(cx);
        let names: Vec<String> = self.files.read(cx).list.iter().map(|file| file.sized.name.clone()).collect();
        if value.is_empty() && names.is_empty() {
            self.expanded = false;
        } else if !names.is_empty() || value.contains('\n') {
            self.expanded = true;
        }
        let busy = self.busy(cx);
        let queue = self.queue.read(cx);
        let (queued, editing) = (queue.entries.len(), queue.editing.is_some());
        let prefs = prefs::get(cx);
        let (rich, skills) = (prefs.composer_rich_text_enabled, prefs.show_skills_in_slash_menu);
        let held = self.fresh.read(cx).held().is_some();
        let known = self.known(&value, cx);
        let known = if *self.around.known == known { self.around.known.clone() } else { Rc::new(known) };
        let cli = facts.state.served.then(|| self.conversation.read(cx).shown.thread.transcript.clone()).flatten();
        let own = [(facts.state.served, "CliHistory"), (facts.state.served && facts.has("worktree"), "CliWorktree"), (self.live(cx), "CliTurn")];
        let around = Around {
            contexts: own.into_iter().filter_map(|(is, name)| is.then_some(name)).collect(),
            rich,
            known,
            placeholder: facts.state.missing_agent.then(|| tr("Enable a provider in Settings to send a message", cx)),
            shortcut: Some(self.shortcut(cx)),
            working: busy,
            served: facts.state.served,
            pristine: facts.state.blank,
            queued,
            editing,
            request: facts.asks,
            files: names,
            suggestion: self.offer.clone(),
            vim: cli.as_ref().is_some_and(|cli| cli.vim),
            background: facts.state.served,
            copies: cli.as_ref().is_some_and(|cli| cli.copy_on_select),
            scroll_lines: cli.as_ref().map(|cli| cli.scroll_lines as f32),
            disabled: held,
        };
        if self.around != around {
            self.around = around.clone();
            self.field.update(cx, |field, cx| field.around(around, cx));
        }
        let folders = facts.state.served && prefix(&value).is_some();
        let mut commands = facts.commands.clone();
        if facts.state.can_branch {
            commands = branch_menu(commands, facts.state.served);
        }
        let offer = Offer {
            remote: facts.remote(),
            served: facts.state.served,
            commands,
            config: facts.config.clone(),
            agent: facts.agent.clone(),
            show_skills: skills,
            hidden_skills: facts.hidden_skills.clone(),
            traceless: facts.agent.iter().any(|argument| argument == "--no-session"),
            suspended: folders || held,
        };
        self.menu.update(cx, |menu, cx| menu.offer(offer, cx));
        let no_files = self.files.read(cx).list.is_empty();
        self.paths.update(cx, |paths, cx| paths.offer(facts.state.served && no_files && !held, cx));

        let session = pickers::Session {
            id: self.id.clone(),
            agents: self.agents(cx),
            agent: facts.agent.clone(),
            config: facts.config.clone(),
            chatgpt: self.chatgpt(cx),
            compact: self.width > px(0.) && self.width < px(COMPACT_WIDTH),
            disabled: held,
        };
        self.pickers.update(cx, |pickers, cx| pickers.session(session, cx));
        let several = facts.state.blank && !facts.private() && !facts.remote() && !busy && facts.state.preparing.is_none() && facts.state.blocked.is_none() && !facts.asks;
        self.parallel.update(cx, |parallel, cx| {
            if std::mem::replace(&mut parallel.enabled, several) != several {
                cx.notify();
            }
        });

        let hears = |option: &ConfigOption| option.category == "model" && option.choices.iter().any(|choice| choice.value == option.current && choice.audio_input == Some(true));
        let accepts_audio = !facts.private() && !facts.state.served && facts.config.iter().any(hears);
        let answer = self.form().and_then(|form| form.read(cx).editor(cx));
        let aim = answer.map_or(Aim::Message, Aim::Answer);
        let project = Some(facts.project()).filter(|project| !project.is_empty());
        self.dictation.update(cx, |dictation, cx| {
            (dictation.project, dictation.disabled, dictation.accepts_audio) = (project, held, accepts_audio);
            dictation.aim(aim, cx);
        });

        let row = self.asked.as_ref().map(|(_, row, _)| *row);
        self.approvals.update(cx, |approvals, cx| approvals.set_open(row, cx));
        if let Some(form) = self.form().cloned() {
            form.update(cx, |form, _| {
                form.stops(busy);
                form.enter_sends(facts.enter_sends);
            });
        }
        let live = self.live(cx);
        let first = self.queue.read(cx).entries.first().cloned();
        let send_now = if !busy {
            "Start a turn with this message"
        } else if first.as_ref().is_some_and(|entry| self.steerable(entry)) {
            "Send into the current turn"
        } else {
            "Stop the turn and send this message"
        };
        let send_now = tr(send_now, cx);
        let shortcut: SharedString = if !cfg!(target_os = "macos") {
            "ctrl+shift+enter"
        } else if live {
            "mod+shift+enter"
        } else {
            "ctrl+enter"
        }
        .into();
        self.list.update(cx, |list, cx| {
            if list.send_now != send_now || list.shortcut.as_ref() != Some(&shortcut) {
                (list.send_now, list.shortcut) = (send_now, Some(shortcut));
                cx.notify();
            }
        });
        let stash: SharedString = if cfg!(target_os = "macos") { "mod+s" } else { "ctrl+s" }.into();
        self.drawer.update(cx, |drawer, _| drawer.shortcut = Some(stash));
        self.ground.update(cx, |ground, cx| ground.set_busy(busy, cx));
        self.save(cx);
        self.pump(window, cx);
    }

    /// The stored draft follows the field. A message on its way to a fresh session stays the draft until it is there.
    fn save(&mut self, cx: &mut Context<Self>) {
        let fresh = self.fresh.read(cx);
        let saved = match fresh.held() {
            Some(held) => Saved { text: held.text.clone(), paths: held.paths.clone(), fresh: true },
            None => Saved { text: draft_text(self.field.read(cx).full(cx)), paths: self.files.read(cx).paths(), fresh: fresh.armed() },
        };
        if *self.draft.read(cx).latest() == saved {
            return;
        }
        // Another view of the thread, as after a step back and forward, starts from here and not from what was read first.
        let live = self.conversation.read(cx).live.clone();
        live.update(cx, |live, _| {
            if let Some(transcript) = &mut live.transcript {
                (transcript.draft, transcript.draft_attachments, transcript.draft_fresh) = (saved.text.clone(), saved.paths.clone(), saved.fresh);
            }
        });
        self.draft.update(cx, |draft, cx| draft.update(saved, cx));
    }

    /// Whether the agent waits for an answer, for which the composer may be higher.
    pub fn asks(&self) -> bool {
        self.asked.is_some()
    }

    pub(super) fn form(&self) -> Option<&Entity<QuestionForm>> {
        match &self.asked {
            Some((_, _, Asked::Question(form, _))) => Some(form),
            _ => None,
        }
    }

    /// The card of the agent's request, made once for each.
    fn follow_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nobody waits for the answer to a question whose agent is gone.
        let conversation = self.conversation.read(cx);
        let row = conversation.working().then(|| conversation.shown.thread.open_request().cloned()).flatten();
        let request = row.as_ref().and_then(|row| match &row.body {
            Body::Permission(permission) => Some(&permission.request),
            Body::Question(question) => Some(&question.request),
            _ => None,
        });
        if self.asked.as_ref().map(|(known, ..)| known) == request {
            return;
        }
        let focused = self.asked.is_some() && self.card.contains_focused(window, cx);
        self.asked = row.as_ref().zip(request.cloned()).map(|(row, request)| {
            let send = to_host(self.id.clone(), request.clone());
            let asked = match &row.body {
                Body::Question(question) => match secret_request(&question.schema) {
                    Some(secret) => Asked::Secret(cx.new(|cx| SecretCard::new(&self.id, &question.message, secret, send, window, cx))),
                    None => {
                        let asks = Request { session: self.id.clone(), request: request.clone(), message: question.message.clone(), schema: question.schema.clone() };
                        let form = cx.new(|cx| QuestionForm::new(asks, self.focus.clone(), send, window, cx));
                        let this = cx.weak_entity();
                        form.update(cx, |form, _| {
                            form.controls(move |window, cx| this.update(cx, |this, cx| this.answer_controls(window, cx)).unwrap_or_else(|_| div().into_any_element()));
                        });
                        let heard = cx.subscribe_in(&form, window, |this, _, event, window, cx| match event {
                            FormEvent::Following(following) => {
                                if *following {
                                    this.focus_field(window, cx);
                                }
                                this.changed(window, cx);
                            }
                            FormEvent::Stop => this.stop_turn(cx),
                        });
                        Asked::Question(form, heard)
                    }
                },
                Body::Permission(permission) => Asked::Permission(permission.clone()),
                _ => unreachable!("a request is one of the two"),
            };
            (request, row.id, asked)
        });
        // The card takes the focus with it as it goes, and a screen reader says no status while nothing has it.
        if focused && self.asked.is_none() {
            self.focus_field(window, cx);
        }
    }

    // --- What it hears ---------------------------------------------------------------------------------------------

    fn typed(&mut self, _: &Entity<Field>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed => {
                let value = self.field.read(cx).value(cx);
                // A device token belongs in the masked account dialog, never in a stored draft.
                if self.facts.state.served && super::sending::is_token(&value) {
                    self.field.update(cx, |field, cx| field.set("/usagefleet ", window, cx));
                    return self.report("Enter the token in the private UsageFleet dialog. Send /usagefleet to open it.", cx);
                }
                if !value.is_empty() {
                    self.clear_offer();
                }
                self.exit_until = None;
                self.files.update(cx, |files, cx| files.follow_text(&value, cx));
                self.changed(window, cx);
            }
            FieldEvent::Send(intent) => self.send(*intent, window, cx),
            FieldEvent::EditQueued => {
                if let Some(last) = self.queue.read(cx).entries.last().map(|entry| entry.id) {
                    self.edit_entry(last, window, cx);
                }
            }
            FieldEvent::Stash => self.stash_key(window, cx),
            FieldEvent::Stop => self.stop_turn(cx),
            FieldEvent::Background => self.show_background(window, cx),
            FieldEvent::Suggested(outcome) => {
                debug_assert!(matches!(outcome, Suggested::Accepted | Suggested::Dismissed));
                self.clear_offer();
                self.changed(window, cx);
            }
            FieldEvent::Files(files) => {
                let files = files.clone();
                self.files.update(cx, |list, cx| list.add(files, cx));
            }
            FieldEvent::Report(problem) => self.report(problem.clone(), cx),
        }
    }

    fn dictated(&mut self, _: &Entity<Dictation>, event: &Heard, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Heard::Words(words) => {
                let state = self.field.read(cx).state.clone();
                if dictation::insert(&state, words, window, cx) {
                    self.announce("Voice input added to the message.", cx);
                }
            }
            Heard::Answer(field, words) => {
                if dictation::insert(field, words, window, cx) {
                    self.announce("Voice input added to the answer.", cx);
                }
            }
            Heard::Audio(sound) => {
                let file = super::sending::sound(sound);
                self.files.update(cx, |files, cx| files.add(vec![file], cx));
            }
            Heard::Send => self.submit(None, false, window, cx),
            Heard::Said(words) => self.announce(*words, cx),
            Heard::Focus => self.focus_field(window, cx),
        }
    }

    fn take_arrived(&mut self, cx: &mut Context<Self>) {
        let files = inbox(cx).update(cx, |inbox, _| inbox.take(&self.id));
        if !files.is_empty() {
            self.files.update(cx, |list, cx| list.add(files, cx));
        }
    }

    pub(super) fn report(&mut self, problem: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.problem = problem.into();
        cx.notify();
    }

    pub(super) fn note(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = notice.into();
        cx.notify();
    }

    pub(super) fn announce(&mut self, words: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.said = tr(&words.into(), cx);
        cx.notify();
    }

    pub(super) fn focus_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.read(cx).state.clone().focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The keyboard goes back to where the words are typed: an open answer, or the message.
    fn focus_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.form().and_then(|form| form.read(cx).editor(cx)) {
            Some(answer) => answer.focus_handle(cx).focus(window, cx),
            None => self.focus_field(window, cx),
        }
    }

    pub(super) fn clear_offer(&mut self) {
        self.turn += 1;
        self.offer = None;
    }

    pub(super) fn offer(&mut self, words: String, cx: &mut Context<Self>) {
        self.offer = Some(words.into());
        cx.notify();
    }

    pub(super) fn used(&self) -> bool {
        self.used
    }

    // --- Keys ------------------------------------------------------------------------------------------------------

    /// A key press of the window before anything in it has it; true when it was the composer's.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hidden() || dialog::any_open(window, cx) {
            return false;
        }
        let repeated = keys::held(cx);
        let within = self.focus.contains_focused(window, cx);
        let typing = self.field.focus_handle(cx).is_focused(window);
        if !within {
            return self.outside_key(stroke, repeated, window, cx);
        }
        let answer = self.form().and_then(|form| form.read(cx).editor(cx)).filter(|answer| answer.focus_handle(cx).is_focused(window));
        if typing || answer.is_some() || self.dictation.read(cx).recording(cx) {
            let value = self.field.read(cx).value(cx);
            let selected = match &answer {
                Some(answer) => !answer.read(cx).selected_range().is_empty(),
                None => !self.field.read(cx).text(cx).1.is_empty(),
            };
            let sends = answer.is_none() && !send::requires_modifier(self.shortcut(cx), &value);
            let menu = typing && self.menu.read(cx).is_open();
            if self.dictation.update(cx, |dictation, cx| dictation.key(stroke, repeated, selected, sends, menu, cx)) {
                return true;
            }
        }
        if self.pickers.update(cx, |pickers, cx| pickers.key(stroke, cx)) {
            return true;
        }
        if !typing {
            return self.outside_key(stroke, repeated, window, cx);
        }
        // While an input method composes, every key is its own.
        if self.field.read(cx).state.read(cx).is_composing() {
            return false;
        }
        (self.facts.state.served && (self.served_key(stroke, repeated, window, cx) || self.command_key(stroke, repeated, window, cx)))
            || (self.field.read(cx).leads_menus(cx) && self.menu_key(stroke, repeated, window, cx))
            || self.field.update(cx, |field, cx| field.key(stroke, window, cx))
    }

    /// An open list over the field has the keys that steer it. It reads and writes the field, so the field must not be the
    /// one that asks it. One list at a time: the drawer gives way to the menu of a trigger.
    fn menu_key(&mut self, stroke: &Keystroke, repeated: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        (!self.menu.read(cx).is_open() && self.drawer.update(cx, |drawer, cx| drawer.key(stroke, repeated, cx)))
            || self.paths.update(cx, |paths, cx| paths.key(stroke, window, cx))
            || self.menu.update(cx, |menu, cx| menu.key(stroke, window, cx))
    }

    /// The keys that work with the focus outside the field: on the thread, on a button, or nowhere.
    fn outside_key(&mut self, stroke: &Keystroke, repeated: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = stroke.modifiers;
        let alone = held.number_of_modifiers();
        let escape = stroke.key == "escape" && alone == 0;
        let steer = stroke.key == "enter" && held.secondary(cx) && held.shift && alone == 2;
        let now = cfg!(target_os = "macos") && stroke.key == "enter" && held.control && alone == 1;
        if repeated || !(escape || steer || now) || !self.owns_key(window, cx) {
            return false;
        }
        let queued = !self.queue.read(cx).entries.is_empty();
        if escape && self.busy(cx) {
            self.stop_turn(cx);
        } else if now && self.live(cx) {
            self.send(Enter::Now, window, cx);
        } else if (steer || now) && queued {
            self.steer_queued(window, cx);
        } else {
            return false;
        }
        true
    }

    /// Whether a key pressed outside the field is for this composer: something of its thread has the focus that takes no
    /// typing, or nothing has it and this is the only composer. An open menu or list closes first.
    fn owns_key(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        const OTHERS: [&str; 10] = ["Input", "Terminal", "Editor", "Browser", "Dialog", "Menu", "Select", "Combobox", "List", "Tree"];
        if window.context_stack().iter().any(|context| OTHERS.iter().any(|name| context.contains(name))) {
            return false;
        }
        let Some(scope) = self.ground.read(cx).scope.clone() else { return false };
        if window.has_focus() {
            return scope.contains_focused(window, cx);
        }
        let id = window.window_handle().window_id();
        let shown = cx.default_global::<Shown>().0.iter().filter(|(window, _, composer)| *window == id && composer.upgrade().is_some()).count();
        shown == 1
    }

    /// The CLI's keys in the field of a served session.
    fn served_key(&mut self, stroke: &Keystroke, repeated: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = stroke.modifiers;
        let mac = cfg!(target_os = "macos");
        let only = |modifier: bool| modifier && held.number_of_modifiers() == 1;
        let (value, selection) = self.field.read(cx).text(cx);
        // The usual paste is Cmd+V on macOS. Elsewhere Ctrl+V stays the text's.
        if mac && stroke.key == "v" && only(held.control) {
            if !repeated {
                self.paste_image(window, cx);
            }
            return true;
        }
        let editing = self.queue.read(cx).editing.is_some();
        if self.busy(cx) && !editing && !self.facts.asks && stroke.key == "up" && only(held.alt) {
            if !repeated {
                self.recall_follow_ups(window, cx);
            }
            return true;
        }
        if self.live(cx) && stroke.key == "b" && only(held.control) {
            if !repeated {
                self.send_to_background(cx);
            }
            return true;
        }
        let option = |letter: &str, symbol: &str| super::line_keys::is_option_key(stroke, letter, symbol);
        if option("P", "π") {
            if !repeated {
                self.pickers.update(cx, |pickers, cx| pickers.toggle_models(window, cx));
            }
            return true;
        }
        let typed = stroke.key_char.as_deref() == Some("?") && !held.control && !held.platform && !held.alt;
        let outdents = || self.around.rich && super::markdown::indent_lines(&value, selection.start, selection.end, true).is_some();
        let action = if typed && value.is_empty() {
            "hotkeys"
        } else if stroke.key == "b" && held.secondary(cx) && held.shift && held.number_of_modifiers() == 2 {
            "worktree"
        } else if option("Shift+P", "∏") {
            "model"
        } else if option("O", "ø") {
            "fast"
        } else if option("T", "†") || (stroke.key == "tab" && only(held.shift) && !outdents()) {
            "effort"
        } else {
            return false;
        };
        if !self.facts.has(action) {
            return false;
        }
        if !repeated {
            match action {
                "worktree" | "hotkeys" => self.run(format!("/{action}"), window, cx),
                _ => self.cycle(format!("/{action}{}", if action == "fast" { "" } else { " --cycle" }), cx),
            }
        }
        true
    }

    fn wished(&mut self, _: &Entity<Ground>, wish: &crate::ui::thread::ground::Wish, window: &mut Window, cx: &mut Context<Self>) {
        self.wish(wish.clone(), window, cx);
    }

    // --- The picture -----------------------------------------------------------------------------------------------

    /// A question stays on screen while the session is offline: the answer being written is only there, and sending it
    /// says why it did not go out.
    fn hidden(&self) -> bool {
        self.facts.state.offline && !matches!(self.asked, Some((_, _, Asked::Question(..) | Asked::Secret(_))))
    }

    fn action(&self, value: &str, files: usize, cx: &App) -> Action {
        let facts = &self.facts;
        let queue = self.queue.read(cx);
        let (queued, editing) = (queue.entries.len(), queue.editing.is_some());
        let busy = self.busy(cx);
        let steers = facts.claude_steer() && !value.trim_start().starts_with('/') && queued == 0 && !facts.asks;
        let kind = send::primary(PrimaryState {
            cloning: facts.state.blocked.is_some(),
            missing_agent: facts.state.missing_agent,
            command: send::is_command(value) || (facts.state.served && value.starts_with('!')),
            served: facts.state.served || steers,
            content: !value.trim().is_empty() || files > 0,
            files,
            editing,
            working: busy,
            held: queue.paused && queued > 0,
            follow_up: self.follow_up(cx),
        });
        let modifier = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        let both = (facts.state.served || steers) && files == 0;
        let hint = match kind {
            Primary::Steer => Some(tr_with("Click to steer, {modifier}-click to queue", &[("modifier", &modifier)], cx)),
            Primary::Queue if both => Some(tr_with("Click to queue, {modifier}-click to steer", &[("modifier", &modifier)], cx)),
            _ => None,
        };
        let content = !value.trim().is_empty() || files > 0;
        let blocked = if content { self.files.read(cx).blocked(cx) } else { Some(SharedString::default()) };
        let shortcut = match (send::requires_modifier(self.shortcut(cx), value), cfg!(target_os = "macos")) {
            (true, true) => "mod+enter",
            (true, false) => "ctrl+enter",
            _ => "enter",
        };
        Action { kind, working: busy, blocked, hint, shortcut: Some(shortcut.into()) }
    }

    fn primary(&self, value: &str, files: usize, grouped: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let this = cx.weak_entity();
        let press = Rc::new(move |press: Press, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| match press {
                Press::Send { alternate } => this.submit(alternate.then_some(Enter::Alternate), true, window, cx),
                Press::Stop => this.stop_turn(cx),
                Press::Resume => this.queue.update(cx, |queue, cx| {
                    queue.resume();
                    cx.notify();
                }),
                Press::Update => this.save_edit(window, cx),
                Press::Retry => this.ground.update(cx, |_, cx| cx.emit(Said::Retry)),
            });
        });
        primary_action(self.action(value, files, cx), grouped, press, cx)
    }

    /// The pickers and dictation in the footer of a question that is answered in writing.
    fn answer_controls(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (pill, button, error) = self.dictation.update(cx, |dictation, cx| (dictation.pill(cx), dictation.button(false, cx), dictation.error(cx)));
        let phase = self.dictation.read(cx).phase_name(cx);
        div().id("answer-controls").data("voice", phase).flex().min_w_0().items_center().gap(px(4.)).child(self.pickers.clone()).children(error).children(pill).children(button).into_any_element()
    }

    fn add_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let files = self.files.read(cx);
        let (pictures, mentions) = (super::files::pictures(&files.list), files.mentions());
        let audio = dictation::status(cx).data(cx).is_some();
        let this = cx.weak_entity();
        let act = Rc::new(move |add: Add, window: &mut Window, cx: &mut App| drop(this.update(cx, |this, cx| this.add(add, window, cx))));
        let menu = parts::add_menu(&pictures, mentions, audio, self.around.disabled, &self.field.focus_handle(cx), act, cx);
        let look = look(cx);
        let bubble = self.folder_note.as_ref().map(|(words, _)| {
            let bubble = text(div(), 400, 12., 16.)
                .id("folder-note")
                .data("owner", "composer-add")
                .role(Role::Status)
                .absolute()
                .bottom(px(40.))
                .left_0()
                .w(px(288.))
                .rounded(px(8.))
                .bg(look.surface_raised)
                .p(px(8.))
                .text_color(look.text_secondary);
            parts::above(bubble.shadow(vec![super::outline(look.composer_outline), crate::look::shadow(0.1, 4., 12., 0.)]).child(words.clone()))
        });
        div().id("add-place").data("owns", "composer-add").relative().flex_none().child(menu).children(bubble).into_any_element()
    }

    /// Rows of the file tree are named after the whole draft: a selection in it is kept, not written over.
    fn drop_files(&mut self, dropped: &FileDrag, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.field.read(cx).value(cx);
        if let Some(mention) = mention_suffix(&value, &dropped.mentions(cx)) {
            self.append(&value, &mention, window, cx);
        }
    }

    /// A thread of the sidebar, too. It is not mentioned in itself, and its id is one word of the mention.
    fn drop_session(&mut self, dropped: &Carried, window: &mut Window, cx: &mut Context<Self>) {
        let word = !dropped.id.is_empty() && dropped.id.chars().all(|letter| letter.is_ascii_alphanumeric() || "_.-".contains(letter));
        if dropped.id == self.id || !word {
            return;
        }
        let value = self.field.read(cx).value(cx);
        let apart = if value.is_empty() || value.ends_with(char::is_whitespace) { "" } else { " " };
        self.append(&value, &format!("{apart}@thread:{} ", dropped.id), window, cx);
    }

    fn append(&mut self, value: &str, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.insert(words, value.len()..value.len(), window, cx));
        self.focus_field(window, cx);
    }

    pub(super) fn say_folder(&mut self, words: &str, cx: &mut Context<Self>) {
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(8)).await;
            let _ = this.update(cx, |this, cx| {
                this.folder_note = None;
                cx.notify();
            });
        });
        self.folder_note = Some((tr(words, cx), gone));
        cx.notify();
    }

    /// The chips of what the draft names, over the field.
    fn chips(&self, value: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = |act: fn(&mut Composer, &citations::Quote, &mut Window, &mut Context<Composer>)| {
            let this = cx.weak_entity();
            let act: super::chips::Act<citations::Quote> = Rc::new(move |quote, window, cx| drop(this.update(cx, |this, cx| act(this, quote, window, cx))));
            act
        };
        let this = cx.weak_entity();
        let comment = Rc::new(move |quote: &citations::Quote, at, window: &mut Window, cx: &mut App| drop(this.update(cx, |this, cx| this.comment_quote(quote, at, window, cx))));
        let acts = QuoteActs { open: on(Self::open_quote), comment, remove: on(|this, quote, window, cx| this.remove_quote(&quote.range, window, cx)) };
        let chip = |act: fn(&mut Composer, &Chip, &mut Window, &mut Context<Composer>)| {
            let this = cx.weak_entity();
            let act: super::chips::Act<Chip> = Rc::new(move |chip, window, cx| drop(this.update(cx, |this, cx| act(this, chip, window, cx))));
            act
        };
        let (open, remove) = (chip(Self::open_mention), chip(Self::remove_chip));
        let this = cx.weak_entity();
        let terminal: super::chips::Act<std::ops::Range<usize>> = Rc::new(move |range, window, cx| drop(this.update(cx, |this, cx| this.remove_quote(range, window, cx))));
        let quotes = known_quotes(value, cx);
        let mut rows = Vec::new();
        rows.extend(terminal_row(value, terminal, window, cx));
        rows.extend(citations_row(quotes, |_| true, &acts, cx));
        rows.extend(mentions_row(value, &self.around.known, open, remove, cx));
        rows
    }

    fn remove_chip(&mut self, chip: &Chip, window: &mut Window, cx: &mut Context<Self>) {
        let (value, selection) = self.field.read(cx).text(cx);
        let next = without_chip(&value, chip.kind, &chip.value, &self.around.known);
        if next != *value {
            let mut caret = selection.start.min(next.len());
            while !next.is_char_boundary(caret) {
                caret -= 1;
            }
            self.field.update(cx, |field, cx| field.apply(Edit::at(next, caret), window, cx));
        }
    }

    fn notes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let act = |act: fn(&mut Composer, &mut Window, &mut Context<Composer>)| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                drop(this.update(cx, |this, cx| {
                    act(this, window, cx);
                    cx.notify();
                }))
            }
        };
        let small = |id: &'static str, label: &str, variant: Variant, run| parts::small(id, tr(label, cx), variant, act(run));
        let mut notes = Vec::new();
        if let Some(to) = &self.destination {
            let retry = small("open-again", "Retry opening", Variant::Secondary, |this, window, cx| this.visit_again(window, cx)).disabled(self.waiting);
            let dismiss = small("dismiss-destination", "Dismiss", Variant::Ghost, |this, _, _| this.destination = None);
            notes.push(parts::offer("destination", tr_with("Session {session} is saved.", &[("session", &to.session)], cx), false, vec![retry, dismiss], cx));
        }
        if !self.problem.is_empty() && !self.panel {
            notes.push(pill::note("problem", tr(&self.problem, cx), true, cx));
        }
        if self.lost_retry.is_some() {
            let send = small("retry-without", "Send without attachments", Variant::Secondary, |this, window, cx| {
                if let Some((prompt, nth)) = this.lost_retry.take() {
                    this.retry_prompt(prompt, nth, Vec::new(), window, cx);
                }
            });
            let dismiss = small("dismiss-retry", "Dismiss", Variant::Ghost, |this, _, _| this.lost_retry = None);
            let words = tr("The attachments of that prompt are no longer available, so it was not sent again. Your draft is unchanged.", cx);
            notes.push(parts::offer("retry-lost", words, true, vec![send, dismiss], cx));
        }
        if let Some(names) = &self.lost_stash {
            let again = small("attach-again", "Attach again", Variant::Secondary, |this, window, cx| this.add(Add::Files, window, cx));
            let remove = small("remove-lost", "Remove unavailable attachments", Variant::Ghost, |this, _, _| this.lost_stash = None);
            let words = tr_with("Attachments unavailable after a restart or 24 hours: {names}", &[("names", names)], cx);
            notes.push(parts::offer("stash-lost", words, true, vec![again, remove], cx));
        }
        if !self.notice.is_empty() {
            notes.push(div().data("composer-notice", "").child(pill::note("notice", tr(&self.notice, cx), false, cx)).into_any_element());
        }
        if !self.save_error.is_empty() {
            let retry = small("save-again", "Retry saving", Variant::Ghost, |this, _, cx| {
                let saving = crate::ui::drafts::flush(cx);
                cx.spawn(async move |this, cx| {
                    let saved = saving.await;
                    let _ = this.update(cx, |this, cx| {
                        this.save_error = saved.err().unwrap_or_default().into();
                        cx.notify();
                    });
                })
                .detach();
                let _ = this;
            });
            notes.push(parts::offer("save-error", self.save_error.clone(), true, vec![retry], cx));
        }
        notes
    }

    /// What stands over the form, in its order.
    fn above(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let facts = self.facts.clone();
        let mut above: Vec<AnyElement> = crate::ui::voice::read_aloud::bar(window, cx).into_iter().collect();
        above.extend(self.notes(cx));
        if !facts.private() && !facts.state.offline && self.approvals.read(cx).shows(cx) {
            above.push(self.approvals.clone().into_any_element());
        }
        if let Some((request, _, asked)) = &self.asked {
            let card = match asked {
                Asked::Permission(permission) => permission::card(permission, &self.focus, to_host(self.id.clone(), request.clone()), window, cx),
                Asked::Secret(card) => card.clone().into_any_element(),
                Asked::Question(form, _) => form.clone().into_any_element(),
            };
            above.push(div().flex().flex_none().flex_col().items_center().w_full().track_focus(&self.card).child(card).into_any_element());
        }
        let queue = self.queue.read(cx);
        let waits = !queue.entries.is_empty() && !queue.paused;
        if let Some(preparing) = facts.state.preparing.filter(|_| waits) {
            let words = match preparing {
                Preparing::Clone => "Your message will send when cloning finishes.",
                Preparing::Worktree => "Your message will send when the worktree is ready.",
            };
            above.push(text(div(), 400, 14., 20.).id("preparing").role(Role::Status).px(px(12.)).py(px(8.)).text_color(look(cx).text_secondary).child(tr(words, cx)).into_any_element());
        }
        if facts.state.served {
            let plan = self.conversation.read(cx).rows().iter().rev().find_map(|row| if let Body::Plan(entries) = &row.body { Some(entries.clone()) } else { None });
            let this = cx.weak_entity();
            let toggle = Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.todos = !this.todos;
                    cx.notify();
                });
            });
            above.extend(plan.and_then(|plan| parts::todos(&plan, self.todos, toggle, window, cx)));
        }
        above.extend(self.parallel.update(cx, |parallel, cx| parallel.summary(&facts.config, cx)));
        if !comments::scopes(&self.id, cx).is_empty() {
            above.push(self.reviews.clone().into_any_element());
        }
        if !self.queue.read(cx).entries.is_empty() {
            above.push(self.list.clone().into_any_element());
        }
        if self.outside.read(cx).waits(cx) {
            above.push(self.outside.clone().into_any_element());
        }
        above.extend(fresh_start::banner(&self.fresh, window, cx).map(IntoElement::into_any_element));
        if self.form().is_none_or(|form| form.read(cx).editor(cx).is_none()) {
            let error = self.dictation.update(cx, |dictation, cx| dictation.error(cx));
            above.extend(error.map(|error| div().flex().flex_none().flex_col().items_center().gap(px(8.)).child(error).into_any_element()));
        }
        if !super::stash::stash(cx).read(cx).list.is_empty() {
            above.push(div().flex().flex_none().justify_end().gap(px(4.)).mx(px(22.)).mb(px(-8.)).child(self.drawer.clone()).into_any_element());
        }
        above
    }

    /// The box with the field in it.
    fn form_box(&mut self, collapsed: bool, value: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let recording = self.dictation.read(cx).recording(cx);
        let count = self.files.read(cx).list.len();
        let primary = self.primary(value, count, !collapsed, cx);
        let this = cx.weak_entity();
        let opener = this.clone();
        let strip = self.files.update(cx, |files, cx| files.strip(move |id, window, cx| drop(opener.update(cx, |this, cx| this.open_file(id, window, cx))), cx));
        let over = length_problem(&self.field.read(cx).full(cx));
        if !self.expanded && !collapsed && !value.is_empty() {
            // A draft too long for one line gets the whole row in the frame it is written.
            let (size, _) = letters(cx);
            let style = label::styled(window, window.text_style().font(), 400, size.into(), look(cx).foreground);
            let room = self.place.map(|place| place.size.width - pad() * 2.);
            self.expanded = room.is_some_and(|room| label::width(value.clone(), 0., &style, window) > room);
        }
        let wide = self.expanded || recording || strip.is_some();

        let inside = if collapsed {
            let expand = Rc::new(move |window: &mut Window, cx: &mut App| {
                drop(this.update(cx, |this, cx| {
                    this.unfolded = true;
                    this.focus_field(window, cx);
                }))
            });
            let placeholder = self.offer.clone().or_else(|| self.around.placeholder.clone()).unwrap_or_else(|| tr("Ask Agent…  @ files, / commands, $ skills", cx));
            // One line of a button: the web draws its blanks in a row as one.
            let placeholder: SharedString = placeholder.split_whitespace().collect::<Vec<_>>().join(" ").into();
            vec![parts::collapsed(value, placeholder, &self.around.known, primary, expand, cx)]
        } else {
            let measured = this.clone();
            let body = |body: Stateful<Div>| body.data("slot", "prompt-input-body");
            let field = div().id("message").when(!recording, body).relative().w_full().min_w_0().child(self.field.clone()).on_prepaint(move |bounds, window, cx| {
                let _ = measured.update(cx, |this, cx| {
                    // Other things stand in the field too, such as the mode of its vim keys, so its height alone does not tell.
                    let tall = bounds.size.height > letters(cx).1 * ONE_LINE + pad() * 2. && this.field.read(cx).wraps(cx).unwrap_or(true);
                    this.place = Some(bounds);
                    if this.tall != tall {
                        this.tall = tall;
                        // A field that is alone in its row again keeps it until it is emptied.
                        this.expanded |= tall;
                        window.draw_again();
                        cx.defer_in(window, |_, _, cx| cx.notify());
                    }
                });
            });
            let chips = self.chips(value, window, cx);
            // In the page only a field that draws its Markdown changes the box as it is typed in.
            let drawn = prefs::get(cx).composer_rich_text_enabled && value.len() <= HIGHLIGHT_LIMIT;
            let key = format!("{} {}", chips.len(), if drawn { value.as_ref() } else { "" });
            let before = {
                let (value, selection) = self.field.read(cx).text(cx);
                value[..selection.start].to_string()
            };
            let voice = recording.then(|| self.dictation.update(cx, |dictation, cx| dictation.field(&before, window, cx))).flatten();
            let field = match voice {
                // The field stays under the recording unseen: it keeps the focus, and Enter and Escape reach the
                // recording through it.
                Some(voice) => div().data("slot", "prompt-input-body").relative().w_full().child(div().absolute().inset_0().overflow_hidden().opacity(0.).child(field)).child(voice),
                None => div().w_full().min_w_0().flex().flex_col().gap(px(4.)).when(wide, |body| body.pt(px(4.)).pb(px(6.))).px(px(4.)).children(chips).child(field),
            };
            let field = motion::morph("message box", key.into(), Duration::from_millis(225), field, window, cx);
            let live = self.facts.working && self.facts.state.served;
            let mut actions = Vec::new();
            if live && send::is_text(value, count) {
                let act = |action| {
                    let this = this.clone();
                    move |window: &mut Window, cx: &mut App| drop(this.update(cx, |this, cx| this.join_turn(action, window, cx)))
                };
                actions.extend(mid_turn(self.mid_turn, act(ade_host::ipc::SessionAction::Queue), act(ade_host::ipc::SessionAction::Steer), cx));
            }
            if self.facts.state.missing_agent {
                let label = if self.width < px(SMALL) { SharedString::default() } else { tr("Open provider settings", cx) };
                actions.push(parts::setting("provider-settings", "circle-alert", label, |window, cx| nav::go(Go::Page(Page::Settings(Some("Providers".into()))), window, cx), cx));
            }
            let voice = self.dictation.update(cx, |dictation, cx| dictation.button(true, cx));
            let phase = self.dictation.read(cx).phase_name(cx);
            let group = div().id("send-group").data("voice", phase).flex().flex_none().items_center().rounded(px(12.)).bg(fade(look(cx).foreground, 0.07)).children(voice).children(primary);
            let actions = div().flex().flex_none().items_center().gap(px(8.)).children(actions).child(group);
            let add = self.add_menu(cx);
            let over = over.map(|over| {
                text(div(), 400, 12., 16.)
                    .id("too-long")
                    .data("chat-composer-validation", "prompt-length")
                    .role(Role::Alert)
                    .px(px(12.))
                    .pt(px(4.))
                    .text_color(look(cx).danger)
                    .child(SharedString::from(over))
                    .into_any_element()
            });
            if wide {
                let row = div().flex().w_full().items_end().justify_between().child(add).child(actions);
                if recording {
                    // The buttons lie over the foot of the recording.
                    let field = div().relative().w_full().child(field).child(row.absolute().bottom_0().left_0());
                    return self.boxed(strip.into_iter().chain(over).chain([field.into_any_element()]).collect(), window, cx);
                }
                strip.into_iter().chain([field.into_any_element()]).chain(over).chain([row.into_any_element()]).collect()
            } else {
                // Tab comes to the message before the buttons on both of its sides.
                let field = div().tab_group().tab_index(-1).flex_1().min_w_0().self_center().child(field);
                let row = div().tab_group().flex().w_full().items_end().child(add).child(field).child(actions);
                std::iter::once(row.into_any_element()).chain(over).collect()
            }
        };
        self.boxed(inside, window, cx)
    }

    fn boxed(&mut self, inside: Vec<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let within = self.field.focus_handle(cx).contains_focused(window, cx);
        let high = look.choice.high_contrast;
        let line = match (high, within) {
            (true, true) => look.foreground,
            (true, false) => look.border_strong,
            // Neutral, so that no accent here reads as the action to take: 45 % of the text's color is the focus here.
            (false, true) => fade(look.foreground, 0.45 * 0.65),
            _ => look.composer_outline,
        };
        // A glow around the box: a shadow would show through its glass.
        let ring = within.then(|| div().absolute().inset(px(-3.)).rounded(px(19.)).border(px(3.)).border_color(fade(look.foreground, 0.45 * 0.18)));
        let places = (self.menu.clone(), self.paths.clone(), self.drawer.clone());
        let hint = (self.dropping && !self.locked(cx)).then(|| parts::drop_hint(window, cx));
        let form = div()
            .id("composer-form")
            .role(Role::Form)
            .aria_label(tr("Composer", cx))
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .min_w_0()
            .p(px(6.))
            .border_1()
            .border_color(line)
            .rounded(px(16.))
            .map(|form| crate::look::glass(form, cx))
            .shadow(vec![crate::look::shadow(0.05, 1., 2., 0.)])
            .max_h(px(480.).min(window.viewport_size().height * 0.56))
            .overflow_y_scroll()
            .on_prepaint(move |bounds, _, cx| anchor(&places, bounds.dilate(px(1.)), cx))
            .children(inside)
            .children(hint);
        div().relative().flex().flex_none().flex_col().children(ring).child(elements::hook(form, Hook::ComposerBox, cx)).into_any_element()
    }

    /// The row under the field, with its height: where the thread runs on the left, its agent on the right.
    fn tray(&mut self, collapsed: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<(f32, AnyElement)> {
        let facts = self.facts.clone();
        let branch = facts.info.as_ref().is_some_and(|info| info.branch.is_some());
        // Under a started thread the row stays only where the appearance keeps it.
        let row = facts.state.blank || cx.try_global::<crate::ui::appearance::Appearance>().is_none_or(|appearance| appearance.shown.persist_composer_context_strip);
        let workspace = facts.info.as_ref().filter(|_| row && (facts.state.blank || branch)).map(|info| crate::ui::projects::workspace_controls(info, window, cx));
        let permissions = (row && facts.state.missing_agent).then(|| {
            let foreground = fade(look(cx).foreground, 0.7);
            let over = look(cx).surface_muted;
            let button = text(div(), 400, 12., 16.)
                .id("permissions")
                .role(Role::Button)
                .tab_index(0)
                .flex()
                .h(px(24.))
                .items_center()
                .gap(px(4.))
                .px(px(7.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(foreground);
            let button = button.hover(move |style| style.bg(over)).child(crate::ui::icons::icon("shield", 12.)).child(tr("Permissions", cx));
            let button = button.on_click(|_, window, cx| nav::go(Go::Page(Page::Settings(Some("Providers".into()))), window, cx));
            crate::ui::kit::tooltip::tip(button, tr("Configure an agent before selecting permissions", cx))
        });
        let thread = &self.conversation.read(cx).shown.thread;
        let (usage, cost) = (thread.usage.filter(|(_, size)| *size > 0), thread.cost);
        // `agent` has no picker of agents, however many there are.
        let picks = !facts.config.is_empty() || !self.pickers.read(cx).harnesses().is_empty() || usage.is_some();
        if !picks && permissions.is_none() && workspace.is_none() {
            return None;
        }
        // A composer at rest hides the pickers and keeps the edge of their row.
        let height = if collapsed && permissions.is_none() && workspace.is_none() { parts::TRAY - 24. } else { parts::TRAY };
        let meta = row.then(|| div().flex().flex_1().min_w_0().items_center().children(workspace).children(permissions));
        let pickers = (picks && !collapsed).then(|| div().flex().min_w_0().items_center().ml_auto().child(self.pickers.clone()).children(usage.map(|usage| parts::context_usage(usage, cost, cx))));
        let tray = parts::tray(height).data("class", "composer-meta composer-pickers").children(meta).children(pickers);
        Some((height, tray.into_any_element()))
    }

    fn open_file(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.files.read(cx).list.iter().find(|file| file.id == id).cloned() else { return };
        super::commands::show_file(&file, window, cx);
    }

    pub(super) fn set_mid_turn(&mut self, waits: bool, cx: &mut Context<Self>) {
        self.mid_turn = waits;
        cx.notify();
    }

    fn released(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dictation.update(cx, |dictation, cx| dictation.released(Release::Key(&event.keystroke), cx));
    }

    fn modified(&mut self, event: &ModifiersChangedEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dictation.update(cx, |dictation, cx| dictation.released(Release::Modifiers(event.modifiers), cx));
    }
}

/// Tells what stands on the form's top edge where that is.
fn anchor((menu, paths, drawer): &(Entity<TriggerMenu>, Entity<WorkspacePaths>, Entity<StashDrawer>), bounds: Bounds<Pixels>, cx: &mut App) {
    menu.update(cx, |menu, cx| {
        if menu.anchor != bounds {
            menu.anchor = bounds;
            // Told once the frame is drawn: a view says nothing while it is.
            let this = cx.entity_id();
            cx.defer(move |cx| cx.notify(this));
        }
    });
    paths.update(cx, |paths, cx| {
        if paths.anchor != bounds {
            paths.anchor = bounds;
            let this = cx.entity_id();
            cx.defer(move |cx| cx.notify(this));
        }
    });
    drawer.update(cx, |drawer, cx| {
        if drawer.anchor != bounds {
            drawer.anchor = bounds;
            let this = cx.entity_id();
            cx.defer(move |cx| cx.notify(this));
        }
    });
}

/// The `/` menu of a thread that can branch: the window's own commands replace the agent's of the same name. A session
/// server answers `/btw` itself.
fn branch_menu(mut commands: Vec<Command>, served: bool) -> Vec<Command> {
    let own = [
        ("btw", "Ask in a side chat, in place of the agent's own /btw", "question", false),
        ("side", "Ask in a side chat while this thread keeps working", "question", false),
        ("fork", "Fork this thread from its last reply", "", true),
    ];
    let own = own.into_iter().filter(|(name, ..)| !served || *name != "btw");
    let own: Vec<Command> = own.map(|(name, description, hint, waits)| Command { name: name.into(), description: description.into(), hint: hint.into(), wait_for_turn: Some(waits) }).collect();
    commands.retain(|command| !own.iter().any(|own| own.name == command.name));
    commands.extend(own);
    commands
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        // Files that left the window end without a word.
        self.dropping &= cx.has_active_drag();
        if self.hidden() {
            return div().into_any_element();
        }
        let value = self.field.read(cx).value(cx);
        let focused = self.focus.contains_focused(window, cx);
        self.unfolded &= !focused;
        let collapsed = collapses(Rest {
            narrow: page_width(window, cx) < NARROW_VIEW,
            focused: focused || self.unfolded,
            text: &value,
            wrapped: self.tall,
            files: self.files.read(cx).list.len(),
            request: self.asked.is_some(),
            dictating: self.dictation.read(cx).recording(cx),
            editing: self.queue.read(cx).editing.is_some(),
        });
        let above = self.above(window, cx);
        let approvals = !self.facts.private() && !self.facts.state.offline && self.approvals.read(cx).shows(cx);
        // An answer in writing has the message field's place; the draft waits until a follow-up brings the field back.
        let answering = self.form().is_some_and(|form| form.read(cx).is_editor(cx));
        let form = (!answering).then(|| self.form_box(collapsed, &value, window, cx));
        let tray = if answering { None } else { self.tray(collapsed, window, cx) };
        let (ground, tray) = tray.map(|(height, tray)| (parts::tray_ground(height, cx), tray)).unzip();
        let exits = self.exit_until.is_some_and(|until| Instant::now() < until) && value.is_empty();
        let exits = exits.then(|| text(div(), 400, 14., 20.).id("exit-hint").role(Role::Status).text_color(look(cx).text_secondary).child(tr("Press Ctrl+C again to exit", cx)));
        let said = div().id("said").role(Role::Status).absolute().size(px(1.)).overflow_hidden().opacity(0.).child(self.said.clone());
        let asks = self.asked.is_some();
        let this = cx.weak_entity();
        let wrap = div()
            .id("composer")
            .relative()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .gap(px(8.))
            .when(asks, |wrap| wrap.overflow_y_scroll())
            .when(answering && !self.facts.state.blank, |wrap| wrap.mb(px(-4.)))
            .on_drag_move(cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                if !std::mem::replace(&mut this.dropping, true) {
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dropped: &FileDrag, window, cx| this.drop_files(dropped, window, cx)))
            .on_drop(cx.listener(|this, dropped: &Carried, window, cx| this.drop_session(dropped, window, cx)))
            .capture_any_mouse_down(cx.listener(|this, press: &MouseDownEvent, _, cx| {
                let open = this.asked.as_ref().map(|(request, ..)| request);
                if press.click_count == 1 {
                    this.pressed_on = open.cloned();
                } else if this.pressed_on.as_ref() != open {
                    // The first press of a double click answered the request: the second is not for what took its place.
                    cx.stop_propagation();
                }
            }))
            .on_key_up(cx.listener(Self::released))
            .on_modifiers_changed(cx.listener(Self::modified))
            .on_prepaint(move |bounds, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let folds = |width: Pixels| (width < px(COMPACT_WIDTH), width < px(SMALL));
                    let turned = folds(this.width) != folds(bounds.size.width) || this.width == px(0.);
                    this.width = bounds.size.width;
                    if turned {
                        window.draw_again();
                        cx.defer_in(window, |this, window, cx| this.changed(window, cx));
                    }
                });
            })
            .children((asks || approvals).then_some(Asks))
            .children(above)
            .children(exits)
            // While the answer has the field's place nothing stands here, and an empty box would still take a gap.
            .children(form.map(|form| div().relative().flex().flex_none().flex_col().gap(px(8.)).children(ground).child(form).children(tray)))
            .children(self.background.as_ref().map(|(rows, _)| rows.clone()))
            .child(self.menu.clone())
            .child(self.paths.clone())
            .children(self.comment_panel(cx))
            .child(said);
        elements::hook(wrap, Hook::Composer, cx).into_any_element()
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
