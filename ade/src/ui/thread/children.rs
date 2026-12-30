//! The subagents of a session that are sessions of their own: their list, the form that starts one
//! (`child-sessions.tsx`), and what they ask to be allowed (`child-approvals.tsx`).

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use ade_core::event::{Event, PermissionOption};
use ade_host::ipc::{self, ChildApproval, Update, children};
use ade_host::providers::{self, ProviderEntry, ProvidersView, RunPath};
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, ElementId, Entity, Render, Role, SharedString, Subscription, Task, Window, div, px};
use serde_json::{Value, json};

use super::agent_row::{AgentRow, stop_button};
use super::agents::Status;
use super::controls::plain_button;
use super::conversation::Conversation;
use super::rows::{Body, Row};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::live;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::surface::small_button;
use crate::ui::kit::textarea::Textarea;
use crate::ui::nav::{self, Go};

/// A session, its title and whether its turn runs.
pub type Child = (String, String, bool);

pub const CHILDREN: &str = "child-sessions/";
const APPROVALS: &str = "child-approvals/";
const EVERY: Duration = Duration::from_secs(5);
const MOST: usize = 8;

const REVIEW: &str = "Review the changes in this folder: the branch's commits since it left its base branch, the staged and unstaged edits, and the untracked files. Do not edit any file. Reply with the findings only, most severe first, each as `path:line`, severity (bug, security, simplicity, style), what is wrong and the smallest fix. No findings: reply \"No findings\".";

/// An answer of the host that is asked for again when a session's records say it may differ, and every five seconds
/// while `busy` says so of it.
pub struct Polled<T: 'static> {
    pub held: Held<T>,
    busy: fn(&T) -> bool,
    _poll: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl<T: Send + 'static> Polled<T> {
    fn new(held: Held<T>, busy: fn(&T) -> bool, stale: fn(&Update) -> bool, cx: &mut Context<Polled<T>>) -> Polled<T> {
        let came = cx.observe(&*held, |this: &mut Polled<T>, _, cx| {
            this.poll(cx);
            cx.notify();
        });
        let heard = live::on_every(cx, move |this: &mut Polled<T>, updates, cx| {
            if updates.iter().any(stale) {
                this.ask(cx);
            }
        });
        let mut this = Polled { held, busy, _poll: None, _heard: [came, heard] };
        this.poll(cx);
        this
    }

    pub fn ask(&self, cx: &mut Context<Polled<T>>) {
        self.held.update(cx, |held, cx| held.refetch(cx));
    }

    fn poll(&mut self, cx: &mut Context<Polled<T>>) {
        let busy = self.held.data(cx).is_some_and(|data| (self.busy)(data));
        self._poll = busy.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EVERY).await;
                let _ = this.update(cx, |this, cx| this.ask(cx));
            })
        });
    }
}

pub type Children = Polled<Option<Vec<Child>>>;

/// The children of session `id`; None within says that it cannot have any.
pub fn children(id: &str, cx: &mut App) -> Entity<Children> {
    let of = id.to_string();
    let held = query::blocking(format!("{CHILDREN}{id}"), move |app| Ok(children::child_sessions(app.state(), of.clone())), cx);
    let works = |list: &Option<Vec<Child>>| list.iter().flatten().any(|child| child.2);
    cx.new(|cx| Polled::new(held, works, |update| matches!(update.record.event, Event::TurnStart | Event::TurnEnd { .. }), cx))
}

/// Provider `entry` as a child can run it: Agent over ACP, not a second view of its session server.
fn runs<'a>(entry: &'a ProviderEntry, all: &'a [ProviderEntry]) -> Option<&'a ProviderEntry> {
    let runs = if entry.run == RunPath::AgentServe { all.iter().find(|other| other.id == "agent")? } else { entry };
    (runs.enabled && runs.path.is_some() && runs.run != RunPath::Terminal).then_some(runs)
}

/// The providers a child can have, by id and name, Agent first.
fn offers(all: &[ProviderEntry]) -> Vec<(String, String)> {
    let mut offered: Vec<&ProviderEntry> = all.iter().filter(|entry| entry.offered).collect();
    if offered.len() < all.len() {
        offered.sort_by_key(|entry| entry.id != "agent-serve");
    }
    offered.into_iter().filter_map(|entry| Some((runs(entry, all)?.id.clone(), entry.name.clone()))).collect()
}

/// The list of children, and the form that starts another.
pub struct ChildSessions {
    conversation: Entity<Conversation>,
    children: Entity<Children>,
    providers: Option<(Held<ProvidersView>, Subscription)>,
    editing: bool,
    prompt: Entity<TextareaState>,
    model_field: Entity<InputState>,
    provider: SharedString,
    model: SharedString,
    worktree: bool,
    mode: SharedString,
    busy: bool,
    issue: SharedString,
    _heard: [Subscription; 4],
}

impl ChildSessions {
    pub fn new(conversation: Entity<Conversation>, window: &mut Window, cx: &mut Context<ChildSessions>) -> ChildSessions {
        let children = children(&conversation.read(cx).id.clone(), cx);
        let task = tr("Subagent task", cx);
        let prompt = cx.new(|cx| TextareaState::new(window, cx).rows(2).placeholder(task));
        let model_field = cx.new(|cx| InputState::new(window, cx));
        let heard = [
            cx.observe(&children, |_, _, cx| cx.notify()),
            cx.observe(&conversation, |this, _, cx| {
                if this.editing {
                    cx.notify();
                }
            }),
            cx.subscribe(&prompt, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&model_field, |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.model = field.read(cx).value().to_string().into();
                }
            }),
        ];
        ChildSessions {
            conversation,
            children,
            providers: None,
            editing: false,
            prompt,
            model_field,
            provider: SharedString::default(),
            model: SharedString::default(),
            worktree: false,
            mode: "plan".into(),
            busy: false,
            issue: SharedString::default(),
            _heard: heard,
        }
    }

    fn edit(&mut self, cx: &mut Context<ChildSessions>) {
        self.editing = !self.editing;
        if self.editing && self.providers.is_none() {
            let held = query::blocking("child-providers", |app| Ok(providers::providers_view(app.state())), cx).fresh_for(Duration::from_secs(30), cx);
            let watched = query::watch(&held, cx);
            self.providers = Some((held, watched));
        }
        cx.notify();
    }

    fn stop(&self, child: String, cx: &mut Context<ChildSessions>) {
        let stopped = host::blocking(move |app| ipc::cancel_turn(app, child, None), cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = stopped.await {
                let _ = this.update(cx, |this, cx| this.fail(error, cx));
            }
        })
        .detach();
    }

    fn fail(&mut self, error: String, cx: &mut Context<ChildSessions>) {
        self.issue = error.into();
        cx.notify();
    }

    fn start(&mut self, review: bool, window: &mut Window, cx: &mut Context<ChildSessions>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.issue = SharedString::default();
        let id = self.conversation.read(cx).id.clone();
        let some = |text: &SharedString| Some(text.trim().to_string()).filter(|text| !text.is_empty());
        let (provider, model, worktree) = (some(&self.provider), some(&self.model), self.worktree);
        let mode = if review { "plan".into() } else { self.mode.to_string() };
        let starting = host::call(move |app| children::start_child(app, id, provider, mode, review, model, Some(worktree)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = starting.await;
            let sending = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                let next = match started {
                    Ok(next) => next,
                    Err(error) => {
                        this.fail(error, cx);
                        return None;
                    }
                };
                this.editing = false;
                let request = if review { REVIEW.to_string() } else { this.prompt.read(cx).value().trim().to_string() };
                this.prompt.update(cx, |prompt, cx| prompt.set_value("", window, cx));
                this.children.update(cx, |children, cx| children.ask(cx));
                let text = request.clone();
                Some((host::call(move |app| ipc::send_prompt(app, next, text, Vec::new()), cx), request))
            });
            let Ok(Some((sending, request))) = sending else { return };
            let sent = sending.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = sent {
                    if !review && this.prompt.read(cx).value().is_empty() {
                        this.prompt.update(cx, |prompt, cx| prompt.set_value(request, window, cx));
                    }
                    this.fail(error, cx);
                }
                this.children.update(cx, |children, cx| children.ask(cx));
            });
        })
        .detach();
        cx.notify();
    }

    fn form(&self, cx: &mut Context<ChildSessions>) -> AnyElement {
        let config = self.conversation.read(cx).shown.thread.config.clone();
        let choices = config.iter().find(|option| option.category == "model").map(|option| option.choices.clone()).unwrap_or_default();
        let parent = config.iter().find(|option| option.category == "mode").map(|option| option.current.clone()).filter(|mode| !mode.is_empty());
        let offers = self.providers.as_ref().and_then(|(held, _)| held.data(cx)).map(|view| offers(&view.providers)).unwrap_or_default();
        let surface = look(cx).surface;
        // A page's own field: its name, and under it the control without a frame.
        let named = |name: &'static str, control: AnyElement, cx: &App| div().flex().flex_col().child(tr(name, cx)).child(control);
        let bare = |select: Select| select.bare().w_full().h(px(18.5)).min_h(px(18.5)).rounded(px(0.)).bg(surface).text_size(px(14.)).line_height(px(20.));
        let provider = Select::new("child-provider", tr("Provider", cx), self.provider.clone())
            .options(std::iter::once(Choice::new("", tr("Same provider", cx))).chain(offers.into_iter().map(|(id, name)| Choice::new(id, name))))
            .on_change(cx.listener(|this, value: &SharedString, window, cx| {
                (this.provider, this.model) = (value.clone(), SharedString::default());
                this.model_field.update(cx, |field, cx| field.set_value("", window, cx));
                cx.notify();
            }));
        let model = if self.provider.is_empty() && !choices.is_empty() {
            let select = Select::new("child-model", tr("Subagent model", cx), self.model.clone())
                .options(std::iter::once(Choice::new("", tr("Provider default", cx))).chain(choices.into_iter().map(|choice| Choice::new(choice.value, choice.name))))
                .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                    this.model = value.clone();
                    cx.notify();
                }));
            bare(select).into_any_element()
        } else {
            let field = field::Input::new(&self.model_field).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Subagent model", cx));
            let hint = self.model_field.read(cx).value().is_empty().then(|| div().absolute().inset_0().text_color(fade(look(cx).foreground, 0.5)).child(tr("Provider default", cx)));
            let field = field.p_0().h(px(20.)).min_h(px(20.)).text_size(px(14.)).line_height(px(20.));
            div().relative().flex().items_center().w_full().h(px(20.)).bg(surface).children(hint).child(field).into_any_element()
        };
        let toggle = cx.processor(|this: &mut ChildSessions, on: bool, _, cx| {
            this.worktree = on;
            cx.notify();
        });
        let worktree = NativeCheck::new("child-worktree", tr("Create a worktree", cx), self.worktree, toggle).label(tr("Create a worktree", cx));
        let plans = parent.as_deref() == Some("plan");
        let mode = Select::new("child-mode", tr("Permissions", cx), self.mode.clone()).options([Choice::new("plan", tr("Plan", cx)), Choice::new("ask", tr("Ask", cx)).disabled(plans)]).on_change(
            cx.listener(|this, value: &SharedString, _, cx| {
                this.mode = value.clone();
                cx.notify();
            }),
        );
        let empty = self.prompt.read(cx).value().trim().is_empty();
        let start = Button::new("child-start")
            .size_of(Size::Sm)
            .label(tr("Start subagent", cx))
            .disabled(self.busy || parent.is_none() || empty || plans && self.mode == "ask")
            .on_click(cx.listener(|this, _, window, cx| this.start(false, window, cx)));
        let review = Button::new("child-review")
            .size_of(Size::Sm)
            .label(tr("Review changes in plan mode", cx))
            .disabled(self.busy || parent.is_none() || self.worktree || !empty)
            .on_click(cx.listener(|this, _, window, cx| this.start(true, window, cx)));
        text(div(), 400, 14., 20.)
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look(cx).border_subtle)
            .child(named("Provider", bare(provider).into_any_element(), cx))
            .child(named("Subagent model", model, cx))
            .child(worktree)
            .children(self.worktree.then(|| div().child(tr("The new worktree skips setup scripts and shared files.", cx))))
            .child(named("Permissions", bare(mode).into_any_element(), cx))
            .children(parent.is_none().then(|| div().child(tr("Confirm permissions in the parent conversation first.", cx))))
            .child(Textarea::new(&self.prompt, tr("Subagent task", cx)).plain(px(8.)).min_h(px(96.)).rounded(radius::MD).border_color(look(cx).border).bg(gpui_kit::transparent_black()))
            .child(start)
            .child(review)
            .into_any_element()
    }
}

fn alert(id: impl Into<ElementId>, words: SharedString) -> impl IntoElement {
    div().id(id).role(Role::Alert).aria_label(words.clone()).child(words)
}

impl ChildSessions {
    pub fn listed(&self, cx: &App) -> Vec<Child> {
        self.children.read(cx).held.data(cx).and_then(|data| data.as_ref().clone()).unwrap_or_default()
    }

    /// It shows its form or an error, which takes the place an empty panel's words would have.
    pub fn speaks(&self, cx: &App) -> bool {
        self.editing || !self.issue.is_empty() || self.children.read(cx).held.error(cx).is_some()
    }

    /// The button that opens and closes the form; None in a session that cannot have children.
    pub fn starter(&self, variant: Variant, cx: &mut Context<ChildSessions>) -> Option<Button> {
        let count = self.children.read(cx).held.data(cx)?.as_ref().as_ref()?.len();
        let (glyph, word) = if self.editing { ("x", "Cancel") } else { ("plus", "New subagent") };
        let button = small_button("child-edit", glyph, tr(word, cx), variant).disabled(self.busy || count >= MOST);
        Some(button.on_click(cx.listener(|this, _, _, cx| this.edit(cx))))
    }

    fn row(&self, (id, title, working): Child, cx: &mut Context<ChildSessions>) -> AnyElement {
        let title = SharedString::from(title);
        let status = if working { Status::Running } else { Status::Completed };
        let stop = working.then(|| {
            let child = id.clone();
            stop_button(format!("Stop subagent {title}").into(), false, cx, cx.listener(move |this: &mut ChildSessions, _: &ClickEvent, _, cx| this.stop(child.clone(), cx)))
        });
        let row = SharedString::from(format!("child-{id}"));
        let open = plain_button("open", title.clone()).on_click(move |_, window, cx| nav::go(Go::Related { session: id.clone(), panel: false }, window, cx));
        AgentRow { title, status, ..AgentRow::default() }.draw(row, open, stop, cx)
    }
}

impl Render for ChildSessions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ChildSessions>) -> impl IntoElement {
        if let Some(error) = self.children.read(cx).held.error(cx).cloned() {
            return div().child(alert("children-error", error));
        }
        let rows: Vec<_> = self.listed(cx).into_iter().map(|child| self.row(child, cx)).collect();
        let form = self.editing.then(|| div().p(px(2.)).pb(px(6.)).child(self.form(cx)));
        let issue = (!self.issue.is_empty()).then(|| div().px(px(8.)).py(px(4.)).text_color(look(cx).danger).child(alert("child-issue", self.issue.clone())));
        div().child(div().id("child-sessions").role(Role::Region).aria_label(tr("Child sessions", cx)).flex().flex_col().children(form).children(issue).children(rows))
    }
}

/// The option `agent` adds for a window: its answer says what to do instead. While it is offered, the agent also reads
/// a note with any other option.
pub const REJECT_WITH_NOTE: &str = "reject_with_note";

/// The options for a place with no field for a note.
pub fn without_note(options: &[PermissionOption]) -> Vec<PermissionOption> {
    options.iter().filter(|option| option.id != REJECT_WITH_NOTE).cloned().collect()
}

/// What an approval was: nothing yet, on its way, given, or refused with an error.
#[derive(Clone, Debug, Default, PartialEq)]
enum Given {
    #[default]
    Open,
    Sent,
    Done,
    Failed(SharedString),
}

impl Given {
    fn pending(&self) -> bool {
        matches!(self, Given::Sent | Given::Done)
    }

    fn error(&self) -> Option<SharedString> {
        if let Given::Failed(error) = self { Some(error.clone()) } else { None }
    }
}

/// Declines with a comment.
struct Feedback {
    parent: String,
    item: ChildApproval,
    text: Entity<TextareaState>,
    given: Given,
    approvals: Entity<Approvals>,
    _heard: Subscription,
}

type Approvals = Polled<Vec<ChildApproval>>;

impl Feedback {
    fn new(parent: String, item: ChildApproval, approvals: Entity<Approvals>, window: &mut Window, cx: &mut Context<Feedback>) -> Feedback {
        let hint = tr("Explain why Claude should not do this…", cx);
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).submit_on_enter(true).placeholder(hint));
        let heard = cx.subscribe(&text, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.decline(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Feedback { parent, item, text, given: Given::Open, approvals, _heard: heard }
    }

    fn decline(&mut self, cx: &mut Context<Feedback>) {
        let comment = self.text.read(cx).value().trim().to_string();
        if self.given.pending() || comment.is_empty() {
            return;
        }
        self.given = Given::Sent;
        let (parent, child, token) = (self.parent.clone(), self.item.child.clone(), self.item.token.clone());
        let sent = host::call(move |app| async move { ipc::reject_with_feedback(app.state(), app.state(), parent, child, token, comment).await }, cx);
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                this.given = sent.map_or_else(|error| Given::Failed(error.into()), |_| Given::Done);
                this.approvals.update(cx, |approvals, cx| approvals.ask(cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Feedback {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Feedback>) -> impl IntoElement {
        let pending = self.given.pending();
        let name = tr_with("Feedback for {name}", &[("name", &self.item.name)], cx);
        let empty = self.text.read(cx).value().trim().is_empty();
        let send = Button::new("decline")
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .label(tr("Decline with feedback", cx))
            .disabled(pending || empty)
            .on_click(cx.listener(|this, _, _, cx| this.decline(cx)));
        let field =
            Textarea::new(&self.text, name).plain(px(8.)).disabled(pending).min_h(px(38.)).min_w(px(160.)).flex_1().rounded(radius::SM).border_color(look(cx).border).bg(gpui_kit::transparent_black());
        let error = self.given.error().map(|error| text(div(), 400, 14., 20.).text_color(look(cx).danger).child(alert("feedback-error", error)));
        div().flex().flex_col().gap(px(4.)).child(div().flex().flex_wrap().items_center().gap(px(8.)).child(field).child(send)).children(error)
    }
}

/// A request of a subagent that shares this conversation's turn.
struct Inline {
    row: i64,
    name: SharedString,
    title: SharedString,
    request: Value,
    options: Vec<PermissionOption>,
}

/// The requests of the turn that runs, other than `open`, which the message field shows.
fn inline(rows: &[Rc<Row>], open: Option<i64>) -> Vec<Inline> {
    let start = rows.iter().rev().find_map(|row| row.open_footer()).filter(|_| open.is_some()).map(|footer| footer.start.min(rows.len()));
    let of = |row: &Rc<Row>| {
        let Body::Permission(permission) = &row.body else { return None };
        let name = permission.subagent.clone().filter(|name| !name.is_empty())?;
        let waits = permission.answer.is_none() && Some(row.id) != open;
        waits.then(|| Inline { row: row.id, name: name.into(), title: permission.title.clone().into(), request: permission.request.clone(), options: without_note(&permission.options) })
    };
    start.map(|start| rows[start..].iter().filter_map(of).collect()).unwrap_or_default()
}

/// What the subagents of a conversation ask to be allowed, over its message field. These are click targets, never
/// candidates for an Enter in the parent's draft.
pub struct ChildApprovals {
    conversation: Entity<Conversation>,
    /// The request the message field shows.
    open: Option<i64>,
    approvals: Entity<Approvals>,
    given: std::collections::HashMap<String, Given>,
    feedback: Vec<Entity<Feedback>>,
    _heard: [Subscription; 2],
}

impl ChildApprovals {
    pub fn new(conversation: Entity<Conversation>, cx: &mut Context<ChildApprovals>) -> ChildApprovals {
        let id = conversation.read(cx).id.clone();
        let parent = id.clone();
        let held = query::blocking(format!("{APPROVALS}{id}"), move |app| Ok(ipc::child_approvals(app.state(), app.state(), parent.clone(), Some(true))), cx);
        let stale = |update: &Update| {
            matches!(
                update.record.event,
                Event::Permission { .. }
                    | Event::Answered { .. }
                    | Event::TurnEnd { .. }
                    | Event::Replay
                    | Event::Link { .. }
                    | Event::TransferChanged { .. }
                    | Event::Title { .. }
                    | Event::Handoff { .. }
            )
        };
        let approvals = cx.new(|cx| Polled::new(held, |list: &Vec<ChildApproval>| !list.is_empty(), stale, cx));
        let heard = [cx.observe(&approvals, |_, _, cx| cx.notify()), cx.observe(&conversation, |_, _, cx| cx.notify())];
        ChildApprovals { conversation, open: None, approvals, given: Default::default(), feedback: Vec::new(), _heard: heard }
    }

    /// The row of the request the message field shows now.
    pub fn set_open(&mut self, open: Option<i64>, cx: &mut Context<ChildApprovals>) {
        if std::mem::replace(&mut self.open, open) != open {
            cx.notify();
        }
    }

    /// What waits for an answer, as the host last read it.
    fn waiting(&self, cx: &App) -> Vec<ChildApproval> {
        let held = &self.approvals.read(cx).held;
        held.data(cx).filter(|_| held.error(cx).is_none()).map(|list| list.to_vec()).unwrap_or_default()
    }

    /// The conversation's own open request, when it takes a note.
    fn own(&self, waiting: &[ChildApproval], cx: &App) -> Option<ChildApproval> {
        let conversation = self.conversation.read(cx);
        let asked = self.open.and_then(|open| conversation.shown.thread.rows.iter().find(|row| row.id == open)).and_then(|row| match &row.body {
            Body::Permission(permission) if permission.subagent.as_ref().is_none_or(String::is_empty) => Some(permission.title.clone()),
            _ => None,
        })?;
        waiting.iter().find(|item| item.child == conversation.id && item.feedback && item.title == asked).cloned()
    }

    /// Whether it has anything to show: without it the message field leaves no gap for it.
    pub fn shows(&self, cx: &App) -> bool {
        let (waiting, conversation) = (self.waiting(cx), self.conversation.read(cx));
        waiting.iter().any(|item| item.child != conversation.id) || !inline(&conversation.shown.thread.rows, self.open).is_empty() || self.own(&waiting, cx).is_some()
    }

    fn give(&mut self, key: String, answer: Task<Result<(), String>>, cx: &mut Context<ChildApprovals>) {
        self.given.insert(key.clone(), Given::Sent);
        cx.spawn(async move |this, cx| {
            let answered = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.given.insert(key, answered.map_or_else(|error| Given::Failed(error.into()), |_| Given::Done));
                this.approvals.update(cx, |approvals, cx| approvals.ask(cx));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn feedback_of(&mut self, item: &ChildApproval, window: &mut Window, cx: &mut Context<ChildApprovals>) -> Entity<Feedback> {
        if let Some(known) = self.feedback.iter().find(|known| known.read(cx).item.token == item.token) {
            return known.clone();
        }
        let (parent, approvals) = (self.conversation.read(cx).id.clone(), self.approvals.clone());
        let made = cx.new(|cx| Feedback::new(parent, item.clone(), approvals, window, cx));
        self.feedback.push(made.clone());
        made
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        key: String,
        name: SharedString,
        title: SharedString,
        command: Option<String>,
        options: Vec<PermissionOption>,
        choose: impl Fn(&mut ChildApprovals, String, &mut Context<ChildApprovals>) + Clone + 'static,
        under: Option<Entity<Feedback>>,
        cx: &mut Context<ChildApprovals>,
    ) -> AnyElement {
        let given = self.given.get(&key).cloned().unwrap_or_default();
        let pending = given.pending();
        let buttons: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(at, option)| {
                let choose = choose.clone();
                let label = if option.name.is_empty() { option.id.clone() } else { option.name.clone() };
                Button::new(("option", at))
                    .size_of(Size::Sm)
                    .variant(Variant::Secondary)
                    .label(label)
                    .disabled(pending)
                    .on_click(cx.listener(move |this, _, _, cx| choose(this, option.id.clone(), cx)))
            })
            .collect();
        let look = look(cx);
        let command = command.filter(|command| !command.is_empty()).map(|command| {
            let words = text(div(), 400, 12., 16.).font_family(look.mono.family.clone()).p(px(8.)).child(command);
            ScrollArea::plain("command", gpui_kit::base::ScrollbarAxis::Vertical).max_h(px(112.)).rounded(radius::SM).bg(look.surface_muted).child(words)
        });
        let error = given.error().map(|error| div().text_color(look.danger).child(alert("error", error)));
        let aria: SharedString = format!("{name} · {title}").into();
        text(div(), 400, 14., 20.)
            .data("consent", &key)
            .id(ElementId::Name(key.into()))
            .role(Role::Group)
            .aria_label(aria)
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .child(div().font_weight(gpui_kit::FontWeight::BOLD).child(name))
            .child(div().child(title))
            .children(command)
            .child(div().flex().flex_wrap().gap(px(8.)).children(buttons))
            .children(under)
            .children(error)
            .into_any_element()
    }
}

impl Render for ChildApprovals {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ChildApprovals>) -> impl IntoElement {
        let conversation = self.conversation.clone();
        let (parent, rows) = (conversation.read(cx).id.clone(), conversation.read(cx).shown.thread.rows.clone());
        let list = self.waiting(cx);
        let known: HashSet<&str> = list.iter().map(|item| item.token.as_str()).collect();
        self.feedback.retain(|feedback| known.contains(feedback.read(cx).item.token.as_str()));
        let own = self.own(&list, cx).map(|item| self.feedback_of(&item, window, cx));
        let mut cards = Vec::new();
        for item in list.iter().filter(|item| item.child != parent) {
            let under = item.feedback.then(|| self.feedback_of(item, window, cx));
            let (parent, child, token) = (parent.clone(), item.child.clone(), item.token.clone());
            let choose = move |this: &mut ChildApprovals, option: String, cx: &mut Context<ChildApprovals>| {
                let (parent, child, token, key) = (parent.clone(), child.clone(), token.clone(), token.clone());
                let answer = host::call(move |app| async move { ipc::answer_child_approval(app.state(), app.state(), parent, child, token, option).await }, cx);
                this.give(key, answer, cx);
            };
            cards.push(self.card(item.token.clone(), item.name.clone().into(), item.title.clone().into(), item.command.clone(), without_note(&item.options), choose, under, cx));
        }
        for item in inline(&rows, self.open) {
            let key = format!("inline-{}", item.row);
            let (session, request, own) = (parent.clone(), item.request, key.clone());
            let choose = move |this: &mut ChildApprovals, option: String, cx: &mut Context<ChildApprovals>| {
                let (session, request) = (session.clone(), request.clone());
                let answer = json!({"outcome": {"outcome": "selected", "optionId": option}});
                let answer = host::call(move |app| async move { ipc::answer(app.state(), session, request, answer).await }, cx);
                this.give(own.clone(), answer, cx);
            };
            cards.push(self.card(key, item.name, item.title, None, item.options, choose, None, cx));
        }
        let list = (!cards.is_empty()).then(|| {
            let title = tr("Subagent approvals", cx);
            let head = text(div(), 400, 12., 16.).flex_none().text_color(look(cx).text_secondary).child(title.clone());
            let area = ScrollArea::plain("child-approvals", gpui_kit::base::ScrollbarAxis::Vertical).name(title).max_h(window.viewport_size().height * 0.35);
            area.child(div().flex().flex_col().gap(px(8.)).child(head).children(cards))
        });
        div().flex().flex_col().children(own).children(list)
    }
}

#[cfg(test)]
mod tests {
    use ade_host::providers::ModelSource;

    use super::*;

    fn provider(id: &str, run: RunPath, offered: bool, enabled: bool) -> ProviderEntry {
        ProviderEntry {
            accent: String::new(),
            project_enabled: Default::default(),
            id: id.into(),
            name: id.to_uppercase(),
            t3: None,
            custom: false,
            offered,
            run,
            command: Vec::new(),
            runs: Vec::new(),
            program: String::new(),
            path: Some("/bin/agent".into()),
            install: String::new(),
            enabled,
            accounts_supported: false,
            accounts: Vec::new(),
            default_account: String::new(),
            can_login: false,
            can_logout: false,
            login_methods: Vec::new(),
            models: ModelSource::Session,
            env: Vec::new(),
            note: String::new(),
        }
    }

    #[test]
    fn a_child_runs_agent_itself_and_not_its_session_server() {
        let all = [
            provider("codex", RunPath::Codex, true, true),
            provider("agent-serve", RunPath::AgentServe, true, true),
            provider("agent", RunPath::Acp, false, true),
            provider("aider", RunPath::Terminal, true, true),
            provider("off", RunPath::Acp, true, false),
        ];
        assert_eq!(offers(&all), [("agent".to_string(), "AGENT-SERVE".to_string()), ("codex".to_string(), "CODEX".to_string())]);
    }

    #[test]
    fn a_place_without_a_field_leaves_out_the_answer_with_a_note() {
        let option = |id: &str| PermissionOption { id: id.into(), name: String::new(), kind: String::new() };
        assert_eq!(without_note(&[option("allow"), option(REJECT_WITH_NOTE)]), [option("allow")]);
    }
}
