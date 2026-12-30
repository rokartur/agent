//! The Inbox and the active work (`bots-inbox.tsx`): what waits for the user, answered where it stands, and what runs.

use std::rc::Rc;

use ade_core::bots::{BotState, Kind, Link};
use ade_core::event::Event;
use ade_core::turn::Turn;
use ade_host::bots::{BotChange, View};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, ListAlignment, ListState, Role, SharedString, Subscription, Window, div, list};
use serde_json::{Value, json};

use super::model::{InboxEntry, InboxKind, WorkEntry, WorkFilter, active_work, amount, dollars, folder_name, inbox, job_label, job_tone};
use super::parts::*;
use super::prefs;
use super::state::{Acts, BOTS};
use crate::host;
use crate::look::page::px;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::composer::question_form::{QuestionForm, Request, Send, to_host};
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::Variant;
use crate::ui::kit::part;
use crate::ui::kit::scroll_area::{Kind as Bars, Scrollbars};
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::nav::BotPlace;

fn tone(kind: InboxKind) -> Tone {
    match kind {
        InboxKind::Question | InboxKind::Approval => Tone::Warning,
        InboxKind::Error => Tone::Danger,
        InboxKind::Result => Tone::Success,
        InboxKind::Suggestion | InboxKind::Rule | InboxKind::Message => Tone::Info,
    }
}

/// A long list draws only what is in sight.
struct Rows {
    state: ListState,
    keys: Vec<String>,
}

impl Rows {
    fn new() -> Rows {
        Rows { state: ListState::new(0, ListAlignment::Top, px(400.)), keys: Vec::new() }
    }

    /// The rows are these now; what stays keeps its height and the list its place.
    fn show(&mut self, keys: Vec<String>) {
        if self.keys == keys {
            return;
        }
        let same = self.keys.iter().zip(&keys).take_while(|(one, other)| one == other).count();
        let rest = self.keys[same..].iter().rev().zip(keys[same..].iter().rev()).take_while(|(one, other)| one == other).count();
        self.state.splice(same..self.keys.len() - rest, keys.len() - rest - same);
        self.keys = keys;
    }

    fn draw(&self, id: &'static str, name: &'static str, row: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static) -> AnyElement {
        div()
            .id(id)
            .role(Role::List)
            .aria_label(name)
            .relative()
            .flex_1()
            .min_h_0()
            .child(list(self.state.clone(), row).size_full())
            .child(Scrollbars::new(part(&id.into(), "bars"), &self.state, ScrollbarAxis::Vertical, Bars::System))
            .into_any_element()
    }
}

/// The Inbox and the active work open from one button of the sidebar, so each leads to the other.
fn places(view: &View, now: u64, at: usize, cx: &App) -> impl IntoElement + use<> {
    let (waiting, working) = (inbox(view).len(), active_work(view, &WorkFilter::default(), now).len());
    let counted = |name: &str, count: usize| if count > 0 { format!("{name} ({count})") } else { name.to_string() };
    div().flex().flex_none().child(
        SegmentedControl::new("bots-places", "What to show", [counted("Inbox", waiting), counted("Active work", working)], at)
            .idle(look(cx).text_secondary)
            .on_choose(|index, window, cx| go(if index == 1 { BotPlace::Work } else { BotPlace::Inbox }, window, cx)),
    )
}

/// Every bot once, for a filter.
fn every_bot(view: &View) -> Vec<(String, String)> {
    bot_options(view, ("", "Every bot"))
}

pub struct InboxPage {
    ctx: Ctx,
    kind: String,
    bot: String,
    rows: Rows,
}

impl InboxPage {
    pub fn new(cx: &mut Context<InboxPage>) -> InboxPage {
        InboxPage { ctx: Ctx::new(cx), kind: String::new(), bot: String::new(), rows: Rows::new() }
    }

    fn shown<'a>(&self, view: &'a View) -> Vec<InboxEntry<'a>> {
        let mut entries = inbox(view);
        entries.retain(|entry| (self.kind.is_empty() || entry.kind.key() == self.kind) && (self.bot.is_empty() || entry.bot == self.bot));
        entries
    }
}

/// Marks what can be read of `entries` as read: results and errors of jobs, and replies in sessions.
fn read(entries: &[InboxEntry], acts: &Entity<Acts>, cx: &mut App) {
    let jobs: Vec<String> = entries.iter().filter(|entry| entry.key.starts_with("job:")).filter_map(|entry| entry.job.map(|job| job.id.clone())).collect();
    let sessions: Vec<String> = entries.iter().filter(|entry| !entry.session.is_empty()).map(|entry| entry.session.to_string()).collect();
    if jobs.is_empty() {
        return read_sessions(sessions, acts, cx);
    }
    acts.update(cx, |acts, cx| {
        let this = cx.entity();
        acts.change(BotChange::Read { jobs }, "", cx, move |_, cx| read_sessions(sessions, &this, cx));
    });
}

fn read_sessions(sessions: Vec<String>, acts: &Entity<Acts>, cx: &mut App) {
    if !sessions.is_empty() {
        let work = move |app: ade_host::shell::AppHandle| async move { ade_host::sidebar::set_unread(app.state(), app.state(), sessions, false) };
        acts.update(cx, |acts, cx| acts.run("run", "", work, cx, |(), _| ()));
    }
}

fn readable(entry: &InboxEntry) -> bool {
    matches!(entry.kind, InboxKind::Result | InboxKind::Error | InboxKind::Message)
}

impl Render for InboxPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let now = now();
        let (all, shown) = (inbox(&view).len(), self.shown(&view));
        let can_read = shown.iter().any(readable);
        let count = if shown.len() == all { format!("{all} open") } else { format!("{} of {all}", shown.len()) };
        let none = shown.is_empty();
        self.rows.show(shown.iter().map(|entry| entry.key.clone()).collect());
        let this = cx.entity();
        let (kinds, bots, reads) = (this.downgrade(), this.downgrade(), this.downgrade());
        let kind_options = std::iter::once(("", "Everything")).chain(InboxKind::ALL.into_iter().map(|kind| (kind.key(), kind.label())));
        let head = page_head("Inbox", "Questions, approvals, errors and results of every bot.", cx)
            .child(quiet(count, cx).id("inbox-count").role(Role::Status))
            .child(Choice::new("inbox-kind", "Kind", self.kind.clone()).options(kind_options).hide_label().on_change(move |kind, _, cx| {
                let _ = kinds.update(cx, |page, cx| {
                    page.kind = kind;
                    cx.notify();
                });
            }))
            .child(Choice::new("inbox-bot", "Bot", self.bot.clone()).options(every_bot(&view)).hide_label().on_change(move |bot, _, cx| {
                let _ = bots.update(cx, |page, cx| {
                    page.bot = bot;
                    cx.notify();
                });
            }))
            .child(button("mark-read", "Mark shown as read", Variant::Secondary).disabled(!can_read || self.ctx.busy(cx)).on_click(move |_, _, cx| {
                let Some(page) = reads.upgrade() else { return };
                let (view, acts) = (page.read(cx).ctx.view(cx), page.read(cx).ctx.acts.clone());
                let Some(view) = view else { return };
                let mut entries = page.read(cx).shown(&view);
                entries.retain(readable);
                read(&entries, &acts, cx);
            }));
        let body = if none {
            empty(if all > 0 { "Nothing matches the filter." } else { "Nothing waits for you." }, cx).into_any_element()
        } else {
            let row = move |index: usize, window: &mut Window, cx: &mut App| {
                let page = this.read(cx);
                let (Some(view), acts) = (page.ctx.view(cx), page.ctx.acts.clone()) else { return div().into_any_element() };
                // shortcut: the entries are worked out again for each row in sight; keep them once an inbox has thousands.
                let mut entries = page.shown(&view);
                if index >= entries.len() {
                    return div().into_any_element();
                }
                let entry = entries.swap_remove(index);
                row_of(entry_card(&entry, &view, &acts, now, window, cx)).into_any_element()
            };
            self.rows.draw("inbox-entries", "Inbox entries", row).into_any_element()
        };
        page("bots-inbox", "Inbox").child(head).child(places(&view, now, 0, cx)).children(notices(&self.ctx.acts, cx)).child(body).into_any_element()
    }
}

/// A card in its list. The line of its text is 22.4 px high, and the web's list takes whole heights.
fn row_of(card: impl IntoElement) -> Div {
    div().pb(px(7.6)).child(card)
}

fn entry_card(entry: &InboxEntry, view: &View, acts: &Entity<Acts>, now: u64, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = |name: &str| SharedString::from(format!("{}:{name}", entry.key));
    let bot = view.bots.iter().find(|bot| bot.id == entry.bot);
    let busy = acts.read(cx).is_busy();
    let locked = busy || view.read_only;
    let title = if entry.title.is_empty() { "Untitled".to_string() } else { entry.title.clone() };
    let captain = entry.job.filter(|job| !job.parent.is_empty()).and_then(|job| view.jobs.iter().find(|one| one.id == job.parent));
    let header = line()
        .child(Badge::new(id("kind"), entry.kind.label()).small().tone(tone(entry.kind)))
        .child(bot_name(id("bot"), bot, true, window, cx))
        .children(captain.map(|captain| quiet(format!("part of {}", captain.title), cx)))
        .child(spacer())
        .when(entry.at > 0, |line| line.child(when(entry.at, now, cx)));
    let mut card = card(entry.key.clone(), format!("{}: {}", entry.kind.label(), entry.title), cx).child(header).child(heading(title));
    card = if entry.kind == InboxKind::Question && !entry.session.is_empty() {
        let (session, fallback) = (entry.session.to_string(), entry.text.clone());
        let asked = window.use_keyed_state(id("question"), cx, |_, cx| SessionQuestion::new(session, fallback, cx));
        card.child(asked)
    } else {
        card.children(written(id("text"), &entry.text))
    };
    if let Some(approval) = entry.approval {
        let of = match (approval.number, approval.kind.as_str()) {
            (0, _) => String::new(),
            (number, "pr") => format!(" pull request #{number}"),
            (number, _) => format!(" issue #{number}"),
        };
        let head: String = approval.head.chars().take(10).collect();
        let head = if head.is_empty() { head } else { format!(" at {head}. A newer commit needs a new approval.") };
        card = card.child(quiet(format!("{}{of}{head}", approval.repo), cx));
    }
    if let Some(memory) = entry.memory {
        if let Some(held) = memory.versions.last() {
            card = card.child(quiet(format!("Now: {}", if held.text.is_empty() { "forgotten" } else { &held.text }), cx));
        }
        if let Some(proposed) = memory.proposed.as_ref().filter(|proposed| !proposed.source.quote.is_empty()) {
            card = card.child(quote(proposed.source.quote.clone(), cx));
        }
    }
    let mut footer = line();
    match (entry.kind, entry.approval, entry.memory, entry.job) {
        (InboxKind::Approval, Some(approval), ..) => {
            let yes = |yes| BotChange::Approve { approval: approval.id.clone(), yes };
            footer = footer
                .child(button(id("approve"), if approval.merge { "Approve the merge" } else { "Approve" }, Variant::Primary).disabled(locked).on_click(acts_on(acts, yes(true), "Approved.")))
                .child(button(id("refuse"), "Refuse", Variant::Secondary).disabled(busy).on_click(acts_on(acts, yes(false), "Refused.")));
        }
        (InboxKind::Suggestion, _, _, Some(job)) => {
            let yes = |yes| BotChange::Accept { job: job.id.clone(), yes };
            footer = footer
                .child(button(id("start"), "Start", Variant::Primary).disabled(busy).on_click(acts_on(acts, yes(true), "Started.")))
                .child(button(id("not-now"), "Not now", Variant::Secondary).disabled(busy).on_click(acts_on(acts, yes(false), "")));
        }
        (InboxKind::Rule, _, Some(memory), _) => {
            let accept = |accept| BotChange::Decide { memory: memory.id.clone(), accept };
            footer = footer
                .child(button(id("remember"), "Remember", Variant::Primary).disabled(busy).on_click(acts_on(acts, accept(true), "Saved.")))
                .child(button(id("do-not"), "Do not", Variant::Secondary).disabled(busy).on_click(acts_on(acts, accept(false), "")));
            if memory.kind == Kind::Procedure {
                let test = BotChange::Test { memory: memory.id.clone() };
                footer = footer.child(button(id("test"), "Test it first", Variant::Ghost).disabled(locked).on_click(acts_on(acts, test, "The test runs in Active work.")));
            }
        }
        (InboxKind::Error, _, _, Some(job)) => footer = footer.child(resume(id("resume"), &job.id, acts, view.read_only, window, cx)),
        _ => {}
    }
    if readable(entry) && (entry.job.is_some() || entry.key.starts_with("session:")) {
        let (job, session, acts) = (entry.job.map(|job| job.id.clone()), entry.session.to_string(), acts.clone());
        footer = footer.child(button(id("read"), "Mark as read", Variant::Secondary).disabled(busy).on_click(move |_, _, cx| {
            let sessions: Vec<String> = Some(session.clone()).filter(|session| !session.is_empty()).into_iter().collect();
            match job.clone() {
                Some(job) => acts.update(cx, |acts, cx| {
                    let this = cx.entity();
                    acts.change(BotChange::Read { jobs: vec![job] }, "", cx, move |_, cx| read_sessions(sessions, &this, cx));
                }),
                None => read_sessions(sessions, &acts, cx),
            }
        }));
    }
    if let Some(import) = entry.import {
        let of = import.id.clone();
        footer = footer.child(button(id("import"), "Open the import", Variant::Secondary).on_click(move |_, window, cx| go(BotPlace::Import(of.clone()), window, cx)));
    }
    if !entry.session.is_empty() {
        footer = footer.child(session_button(id("session"), "Open session", Variant::Ghost, entry.session));
    }
    card.child(footer).into_any_element()
}

pub fn session_button(id: impl Into<gpui_kit::ElementId>, label: &'static str, variant: Variant, session: &str) -> crate::ui::kit::button::Button {
    let session = session.to_string();
    button(id, label, variant).on_click(move |_, window, cx| open_session(&session, window, cx))
}

/// The question or permission a session waits on, answered here; its session goes on, and only that one.
pub struct SessionQuestion {
    session: String,
    fallback: String,
    asked: Held<Option<Event>>,
    /// The form of the question it waits on, by the request it answers.
    form: Option<(Value, Entity<QuestionForm>)>,
    focus: FocusHandle,
    error: SharedString,
    busy: bool,
    _changes: Subscription,
}

impl SessionQuestion {
    pub fn new(session: String, fallback: String, cx: &mut Context<SessionQuestion>) -> SessionQuestion {
        let of = session.clone();
        // Under the bots' key: answered elsewhere, or asked something else meanwhile, the old question must not stay.
        let asked = query::blocking(
            format!("{BOTS}/question/{session}"),
            move |app| {
                let records = ade_host::thread::session_records(app.state(), app.state(), of.clone())?.records;
                Ok(Turn::of(&records).requests().last().cloned())
            },
            cx,
        );
        let _changes = query::watch(&asked, cx);
        SessionQuestion { session, fallback, asked, form: None, focus: cx.focus_handle(), error: SharedString::default(), busy: false, _changes }
    }

    fn answer(&mut self, request: Value, answer: Value, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, SharedString::default());
        cx.notify();
        let session = self.session.clone();
        let sent = host::call(move |app| async move { ade_host::ipc::answer(app.state(), session, request, answer).await }, cx);
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match sent {
                    Ok(()) => query::invalidate(BOTS, cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SessionQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loading = self.asked.read(cx).data.is_none() && self.asked.read(cx).error.is_none();
        let asked = self.asked.data(cx).and_then(|asked| asked.as_ref().clone());
        match asked {
            Some(Event::Question { request, message, schema }) => {
                if self.form.as_ref().is_none_or(|(of, _)| *of != request) {
                    let asks = Request { session: self.session.clone(), request: request.clone(), message, schema };
                    let send = to_host(self.session.clone(), request.clone());
                    // Once the answer is there, the entry goes and the panel counts one less.
                    let send: Send = Rc::new(move |value, cx| {
                        let sent = send(value, cx);
                        cx.spawn(async move |cx| {
                            sent.await?;
                            cx.update(|cx| query::invalidate(BOTS, cx));
                            Ok(())
                        })
                    });
                    let form = cx.new(|cx| {
                        let mut form = QuestionForm::new(asks, self.focus.clone(), send, window, cx);
                        form.enter_sends(false);
                        form
                    });
                    self.form = Some((request, form));
                }
                div().track_focus(&self.focus).children(self.form.as_ref().map(|(_, form)| form.clone()))
            }
            Some(Event::Permission { request, title, options, .. }) => {
                let choices = options.into_iter().map(|option| {
                    let (request, id) = (request.clone(), option.id.clone());
                    let variant = if option.kind.starts_with("allow") { Variant::Primary } else { Variant::Secondary };
                    button(SharedString::from(format!("option-{id}")), if option.name.is_empty() { option.id } else { option.name }, variant).disabled(self.busy).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.answer(request.clone(), json!({ "outcome": { "outcome": "selected", "optionId": id } }), cx);
                        },
                    ))
                });
                let danger = look(cx).danger;
                div().child(
                    div()
                        .id("permission")
                        .role(Role::Group)
                        .aria_label(SharedString::from(title.clone()))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(SharedString::from(title)))
                        .children(choices)
                        .when(!self.error.is_empty(), |line| line.child(div().id("answer-error").role(Role::Alert).w_full().text_color(danger).child(self.error.clone()))),
                )
            }
            _ => div().children(written("fallback", if loading { "Reading the question…" } else { &self.fallback })),
        }
    }
}

/// "Resume…", which asks what the job should do now.
pub fn resume(id: impl Into<gpui_kit::ElementId>, job: &str, acts: &Entity<Acts>, disabled: bool, window: &mut Window, cx: &mut App) -> Entity<Resume> {
    let (job, acts) = (job.to_string(), acts.clone());
    let form = window.use_keyed_state(id, cx, |_, _| Resume { job, acts, disabled, text: None });
    form.update(cx, |form, _| form.disabled = disabled);
    form
}

pub struct Resume {
    job: String,
    acts: Entity<Acts>,
    disabled: bool,
    text: Option<Entity<TextareaState>>,
}

impl Render for Resume {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.acts.read(cx).is_busy();
        let Some(text) = &self.text else {
            return div().child(button("resume", "Resume…", Variant::Primary).disabled(self.disabled || busy).on_click(cx.listener(|form, _, window, cx| {
                let text = cx.new(|cx| TextareaState::new(window, cx).rows(2).placeholder("Leave it empty to go on where it stopped."));
                text.update(cx, |text, cx| text.focus(window, cx));
                form.text = Some(text);
                cx.notify();
            })));
        };
        div().flex().flex_col().w_full().gap(px(8.)).child(Textarea::new(text, "What should it do now?").muted(look(cx).text_secondary).labelled()).child(
            div()
                .flex()
                .gap(px(8.))
                .child(button("go-on", "Resume", Variant::Primary).disabled(busy).on_click(cx.listener(|form, _, _, cx| {
                    let text = form.text.as_ref().map(|text| text.read(cx).value().to_string()).unwrap_or_default();
                    let (change, this) = (BotChange::Resume { job: form.job.clone(), text }, cx.weak_entity());
                    let closes = move |_, cx: &mut App| {
                        let _ = this.update(cx, |form, cx| {
                            form.text = None;
                            cx.notify();
                        });
                    };
                    form.acts.update(cx, |acts, cx| acts.change(change, "It goes on.", cx, closes));
                })))
                .child(button("cancel", "Cancel", Variant::Ghost).on_click(cx.listener(|form, _, _, cx| {
                    form.text = None;
                    cx.notify();
                }))),
        )
    }
}

// ---- Active work ----------------------------------------------------------------------------------------------------

pub struct WorkPage {
    ctx: Ctx,
    rows: Rows,
    /// The job whose next bot is being chosen.
    giving: Option<String>,
    _prefs: Subscription,
}

impl WorkPage {
    pub fn new(cx: &mut Context<WorkPage>) -> WorkPage {
        let _prefs = crate::storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify());
        WorkPage { ctx: Ctx::new(cx), rows: Rows::new(), giving: None, _prefs }
    }

    fn card(&self, entry: &WorkEntry, view: &View, now: u64, this: &Entity<WorkPage>, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = |name: &str| SharedString::from(format!("{}:{name}", entry.key));
        let acts = &self.ctx.acts;
        let bot = view.bots.iter().find(|bot| bot.id == entry.bot);
        let title = if entry.title.is_empty() { "Untitled" } else { entry.title };
        let header = line()
            .child(Badge::new(id("state"), job_label(entry.state)).small().tone(job_tone(entry.state)))
            .child(bot_name(id("bot"), bot, true, window, cx))
            .when(!entry.project.is_empty(), |line| line.child(quiet(folder_name(entry.project).to_string(), cx)))
            .child(spacer())
            .child(when(entry.at, now, cx));
        let (done, all) = entry.parts;
        let mut facts: Vec<String> = Vec::new();
        if all > 0 {
            facts.push(format!("{done} of {all} parts ended"));
        }
        if let Some(job) = entry.job {
            let of = if job.budget > 0 && job.parent.is_empty() { format!(" of {}", amount(job.budget)) } else { String::new() };
            facts.push(format!("{} tokens{of}", amount(entry.tokens)));
        }
        if entry.cost > 0. {
            facts.push(dollars(entry.cost));
        }
        match entry.job {
            Some(job) => {
                if job.resumed > 0 {
                    facts.push(format!("resumed {} times after a restart", job.resumed));
                }
                if job.no_merge {
                    facts.push("nothing may be merged".into());
                }
            }
            None => facts.push("a turn in a conversation".into()),
        }
        let mut footer = line();
        if !entry.session.is_empty() {
            let waits = entry.state == ade_core::bots::JobState::Waiting;
            footer = footer.child(session_button(id("session"), if waits { "Answer in the session" } else { "Open session" }, Variant::Secondary, entry.session));
        }
        if let Some(job) = entry.job {
            let (page, of, cancel) = (this.downgrade(), job.id.clone(), BotChange::Cancel { job: job.id.clone() });
            footer = footer
                .child(button(id("give"), "Give to another bot", Variant::Ghost).disabled(view.read_only).on_click(move |_, _, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.giving = if page.giving.as_ref() == Some(&of) { None } else { Some(of.clone()) };
                        cx.notify();
                    });
                }))
                .child(button(id("cancel"), "Cancel", Variant::Ghost).disabled(acts.read(cx).is_busy()).on_click(acts_on(acts, cancel, "Cancelled, with its parts.")));
            if self.giving.as_ref() == Some(&job.id) {
                let others = view.bots.iter().filter(|one| one.state == BotState::Active && one.id != job.bot).map(|one| (one.id.clone(), one.name.clone()));
                let (page, of, acts) = (this.downgrade(), job.id.clone(), acts.clone());
                let options = std::iter::once((String::new(), "Choose a bot".to_string())).chain(others);
                footer = footer.child(Choice::new(id("to"), "Give it to", "").options(options).on_change(move |bot, _, cx| {
                    if bot.is_empty() {
                        return;
                    }
                    let _ = page.update(cx, |page, cx| {
                        page.giving = None;
                        cx.notify();
                    });
                    acts.update(cx, |acts, cx| acts.change(BotChange::HandOver { job: of.clone(), bot }, "Handed over.", cx, |_, _| ()));
                }));
            }
        }
        let links = entry.job.map(|job| job.links.as_slice()).unwrap_or_default();
        let indent = 20. * entry.depth.min(3) as f32;
        let card = card(entry.key.clone(), title.to_string(), cx)
            .ml(px(indent))
            .child(header)
            .child(heading(title.to_string()))
            .when(!entry.why.is_empty(), |card| card.child(quiet(entry.why.clone(), cx)))
            .child(quiet(facts.join(" · "), cx))
            .when(entry.job.is_some() && all > 0, |card| card.child(progress(id("parts"), "Parts that ended", done, all, cx)))
            .children(links_line(links, cx))
            .child(footer);
        card.into_any_element()
    }
}

/// `<progress>`, 4 px high.
pub fn progress(id: SharedString, name: &'static str, done: usize, all: usize, cx: &App) -> impl IntoElement {
    let look = look(cx);
    let part = done as f32 / all.max(1) as f32;
    div()
        .id(id)
        .role(Role::ProgressIndicator)
        .aria_label(name)
        .h(px(4.))
        .w_full()
        .rounded(radius::SM)
        .overflow_hidden()
        .bg(look.control_track)
        .child(div().h_full().rounded(radius::SM).w(gpui_kit::relative(part)).bg(look.accent))
}

/// The issues and pull requests a job is about.
pub fn links_line(links: &[Link], cx: &App) -> Option<gpui_kit::Div> {
    let named = |link: &Link| format!("{} {} #{}", link.repo, if link.kind == "pr" { "PR" } else { "issue" }, link.number);
    (!links.is_empty()).then(|| quiet(links.iter().map(named).collect::<Vec<_>>().join(" · "), cx))
}

fn set_work(change: impl FnOnce(&mut WorkFilter), cx: &mut App) {
    prefs::change(|prefs| change(&mut prefs.work), cx);
}

impl Render for WorkPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let (now, work) = (now(), prefs::get(cx).work);
        let all = active_work(&view, &WorkFilter::default(), now);
        let shown = active_work(&view, &work, now);
        let mut projects: Vec<String> = Vec::new();
        for project in all.iter().map(|entry| entry.project).filter(|project| !project.is_empty()) {
            if !projects.iter().any(|known| known == project) {
                projects.push(project.into());
            }
        }
        let filtered = work != WorkFilter::default();
        let count = if filtered { format!("{} of {}", shown.len(), all.len()) } else { format!("{} active", all.len()) };
        self.rows.show(shown.iter().map(|entry| entry.key.clone()).collect());
        let states = [("", "Any state"), ("working", "Working"), ("queued", "Queued"), ("waiting", "Needs you")];
        let mut head = page_head("Active work", "Running, queued and waiting jobs.", cx)
            .child(quiet(count, cx).id("work-count").role(Role::Status))
            .child(Choice::new("work-bot", "Bot", work.bot.clone()).options(every_bot(&view)).hide_label().on_change(|bot, _, cx| set_work(|work| work.bot = bot, cx)))
            .child(Choice::new("work-state", "State", work.state.clone()).options(states).hide_label().on_change(|state, _, cx| set_work(|work| work.state = state, cx)));
        if !projects.is_empty() {
            let options = std::iter::once((String::new(), "Any project".to_string())).chain(projects.into_iter().map(|path| (path.clone(), folder_name(&path).to_string())));
            head = head.child(Choice::new("work-project", "Project", work.project.clone()).options(options).hide_label().on_change(|project, _, cx| set_work(|work| work.project = project, cx)));
        }
        if filtered {
            head = head.child(button("work-all", "Show all", Variant::Ghost).on_click(|_, _, cx| set_work(|work| *work = WorkFilter::default(), cx)));
        }
        let body = if shown.is_empty() {
            empty(if all.is_empty() { "No bot works now." } else { "Nothing matches the filter." }, cx).into_any_element()
        } else {
            let this = cx.entity();
            let row = move |index: usize, window: &mut Window, cx: &mut App| {
                let Some(view) = this.read(cx).ctx.view(cx) else { return div().into_any_element() };
                let entries = active_work(&view, &prefs::get(cx).work, now);
                let Some(entry) = entries.get(index) else { return div().into_any_element() };
                let card = this.update(cx, |page, cx| page.card(entry, &view, now, &cx.entity(), window, cx));
                row_of(card).into_any_element()
            };
            self.rows.draw("active-jobs", "Active jobs", row).into_any_element()
        };
        page("bots-work", "Active work").child(head).child(places(&view, now, 1, cx)).children(notices(&self.ctx.acts, cx)).child(body).into_any_element()
    }
}
