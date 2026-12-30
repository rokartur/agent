//! A bot's own page (`bots-bot.tsx`): its conversations, work, memory, routines, computer and history.

use ade_core::bots::{Action, Bot, BotState, JobState, Kind, Memory, Scope, Version};
use ade_host::bots::{BotChange, View, bots_log};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div};

use super::calendar::CalendarPage;
use super::computer::BotComputer;
use super::figure::Figure;
use super::inbox::{links_line, resume, session_button};
use super::model::{amount, belongings, dollars, folder_name, job_label, job_tone, room_at, status_of};
use super::parts::*;
use super::state::{Acts, BOTS};
use super::{new_job, new_memory};
use crate::look::look;
use crate::look::page::px;
use crate::query::{self, Held};
use crate::ui::automations::model::format_when;
use crate::ui::icons::icon;
use crate::ui::kit::badge::{Badge, Tone};
use crate::ui::kit::button::Variant;
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::input::Input;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::nav::BotPlace;

const TABS: [(&str, &str); 6] = [("chats", "Conversations"), ("work", "Work"), ("memory", "Memory"), ("routines", "Routines"), ("computer", "Computer"), ("activity", "History")];

pub struct BotPage {
    ctx: Ctx,
    id: String,
    tab: usize,
    /// What the job's field and the lesson's hold. They live as long as their tab, as the tab's own places do.
    job: Job,
    memories: Memories,
    calendar: Option<Entity<CalendarPage>>,
    computer: Option<Entity<BotComputer>>,
    log: Option<(Held<Vec<Action>>, Subscription)>,
}

struct Job {
    prompt: Entity<TextareaState>,
    worktree: bool,
    may_merge: bool,
}

struct Memories {
    /// The memory being written, or changed.
    form: Option<MemoryForm>,
    session: String,
    what: Entity<InputState>,
}

struct MemoryForm {
    memory: Memory,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    scope: Scope,
}

impl BotPage {
    pub fn new(id: String, tab: Option<&str>, window: &mut Window, cx: &mut Context<BotPage>) -> BotPage {
        let mut page = BotPage {
            ctx: Ctx::new(cx),
            id,
            tab: 0,
            job: Job { prompt: area("", 3, window, cx), worktree: false, may_merge: false },
            memories: Memories { form: None, session: String::new(), what: field("", window, cx) },
            calendar: None,
            computer: None,
            log: None,
        };
        page.reveal(tab, window, cx);
        page
    }

    /// Shows a tab by the name the web gives it; the first without one.
    pub fn reveal(&mut self, tab: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = TABS.iter().position(|(value, _)| Some(*value) == tab).unwrap_or_default();
        // What a tab holds goes with it.
        (self.calendar, self.computer, self.log) = (None, None, None);
        self.memories.form = None;
        match TABS[self.tab].0 {
            "routines" => {
                let of = self.id.clone();
                self.calendar = Some(cx.new(|cx| CalendarPage::new(Some(of), cx)));
            }
            "computer" => {
                let (of, acts) = (self.id.clone(), self.ctx.acts.clone());
                self.computer = Some(cx.new(|cx| BotComputer::new(of, acts, window, cx)));
            }
            "activity" => {
                let of = self.id.clone();
                let log = query::query(format!("{BOTS}/log/{of}"), move |app| bots_log(app, of.clone()), cx);
                let watched = query::watch(&log, cx);
                self.log = Some((log, watched));
            }
            _ => {}
        }
        cx.notify();
    }

    fn head(&self, bot: &Bot, view: &View, cx: &mut Context<Self>) -> AnyElement {
        let (acts, busy) = (&self.ctx.acts, self.ctx.busy(cx));
        let status = status_of(bot, Some(&belongings(view, &bot.id)));
        let state = |state, note| acts_on(acts, BotChange::State { bot: bot.id.clone(), state }, note);
        let facts = [
            if bot.captain { "Captain" } else { "Performer" },
            &bot.role,
            &bot.group,
            if bot.project.is_empty() { "No project" } else { folder_name(&bot.project) },
            if bot.state == BotState::Archived { "Archived" } else { status.label() },
        ];
        let facts = facts.into_iter().filter(|fact| !fact.is_empty()).collect::<Vec<_>>().join(" · ");
        let edit = bot.id.clone();
        let first = match bot.state {
            BotState::Active => button("chat", "New conversation", Variant::Primary).disabled(busy || view.read_only).on_click(cx.listener(|page, _, window, cx| page.chat(window, cx))),
            BotState::Paused => button("wake", "Resume", Variant::Primary).disabled(busy).on_click(state(BotState::Active, "Back to work.")),
            BotState::Archived => button("wake", "Restore", Variant::Primary).disabled(busy).on_click(state(BotState::Active, "Back to work.")),
        };
        head()
            .child(Figure::new(bot.avatar, 36.).lives("bot-figure", bot.id.clone(), status, bot.state == BotState::Paused))
            .child(div().flex_1().min_w_0().child(crate::look::text(div(), 600, 18., 26.).child(SharedString::from(bot.name.clone()))).child(quiet(facts, cx)))
            .child(first)
            .when(bot.state == BotState::Active, |head| {
                head.child(button("pause", "Pause", Variant::Secondary).disabled(busy).on_click(state(BotState::Paused, "Paused. Its running turns were stopped.")))
            })
            .child(button("edit", "Edit", Variant::Secondary).on_click(move |_, window, cx| go(BotPlace::Edit(Some(edit.clone()), None), window, cx)))
            .when(!bot.project.is_empty(), |head| {
                let note = "Written to .agents/bots. Commit it, and everyone who works in the project can add this bot.";
                head.child(
                    button("share", "Keep in the repository", Variant::Ghost)
                        .tooltip("Writes its profile to .agents/bots of the project, without its access, account or agent")
                        .disabled(busy)
                        .on_click(acts_on(acts, BotChange::Share { bot: bot.id.clone() }, note)),
                )
            })
            .when(bot.state != BotState::Archived, |head| {
                head.child(button("archive", "Archive", Variant::Ghost).disabled(busy).on_click(state(BotState::Archived, "Archived. Its history and sessions stay.")))
            })
            .into_any_element()
    }

    /// A conversation with the bot alone.
    fn chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        open_with(&self.ctx.acts, &self.id, "", window, cx);
    }

    fn chats(&self, bot: &Bot, view: &View, now: u64, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut sessions: Vec<_> = view.sessions.iter().filter(|session| session.bot == bot.id).collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
        let rooms: Vec<_> = view.rooms.iter().filter(|room| room.members.contains(&bot.id)).collect();
        if sessions.is_empty() && rooms.is_empty() {
            return vec![empty("No conversations yet.", cx).into_any_element()];
        }
        let busy = self.ctx.busy(cx);
        let mut rows = stacked();
        for room in rooms {
            let of = room.id.clone();
            rows = rows.child(
                line_row(cx)
                    .child(icon("users", 16.))
                    .child(link(SharedString::from(format!("room:{of}")), room.name.clone(), window, cx).flex_1().on_click(move |_, window, cx| go(BotPlace::Room(of.clone()), window, cx)))
                    .child(when(room_at(room), now, cx)),
            );
        }
        for session in sessions {
            let id = |name: &str| SharedString::from(format!("{name}:{}", session.id));
            let of = session.id.clone();
            let title = if session.title.is_empty() { "New conversation" } else { &session.title };
            let take = BotChange::Attach { session: session.id.clone(), bot: String::new() };
            rows = rows.child(
                line_row(cx)
                    .child(icon(if session.archived { "archive" } else { "message-circle" }, 16.))
                    .child(link(id("open"), title.to_string(), window, cx).flex_1().on_click(move |_, window, cx| open_session(&of, window, cx)))
                    .when(session.running, |row| row.child(Badge::new(id("working"), "Working").small()))
                    .when(session.asks, |row| row.child(Badge::new(id("asks"), "Needs you").small().tone(Tone::Warning)))
                    .when(session.unread, |row| row.child(dot(id("unread"))))
                    .child(quiet(folder_name(&session.project).to_string(), cx).flex_none())
                    .child(when(session.updated, now, cx))
                    .child(button(id("take"), "Take from the bot", Variant::Ghost).disabled(busy || session.running).on_click(acts_on(
                        &self.ctx.acts,
                        take,
                        "The session is yours now. Its history stays.",
                    ))),
            );
        }
        vec![rows.into_any_element()]
    }

    fn jobs(&self, bot: &Bot, view: &View, now: u64, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let busy = self.ctx.busy(cx);
        if bot.state == BotState::Active {
            let own = bot.worktree;
            let starts = self.ctx.acts.read(cx).busy == "start";
            let ready = !self.job.prompt.read(cx).value().trim().is_empty() && !view.read_only;
            let form = card("new-job", "New job", cx)
                .role(Role::Form)
                .child(Textarea::new(&self.job.prompt, if bot.captain { "Give the team a job" } else { "Give it a job" }).muted(look(cx).text_secondary).labelled())
                .child(
                    line()
                        .child(Checkbox::new("job-worktree", self.job.worktree || own).label("Work in a new worktree").disabled(bot.project.is_empty() || own).on_change(cx.processor(
                            |page, on, _, cx| {
                                page.job.worktree = on;
                                cx.notify();
                            },
                        )))
                        .child(Checkbox::new("job-no-merge", !self.job.may_merge).label("Nothing may be merged").on_change(cx.processor(|page, on: bool, _, cx| {
                            page.job.may_merge = !on;
                            cx.notify();
                        })))
                        .child(spacer())
                        .child(button("job-start", "Start", Variant::Primary).disabled(!ready).loading(starts).on_click(cx.listener(|page, _, window, cx| page.start(window, cx)))),
                );
            parts.push(form.into_any_element());
        }
        let mut jobs: Vec<_> = view.jobs.iter().filter(|job| job.bot == bot.id).collect();
        jobs.sort_by_key(|job| std::cmp::Reverse(job.created));
        if jobs.is_empty() {
            parts.push(empty("No jobs yet.", cx).into_any_element());
        }
        let mut list = stacked();
        for job in jobs.into_iter().take(100) {
            let id = |name: &str| SharedString::from(format!("{name}:{}", job.id));
            let spent = if job.cost > 0. { format!("{} tokens, {}", amount(job.tokens), dollars(job.cost)) } else { format!("{} tokens", amount(job.tokens)) };
            let part = (!job.parent.is_empty()).then(|| view.jobs.iter().find(|one| one.id == job.parent).map_or(String::new(), |parent| parent.title.clone()));
            let (told, words) = if job.report.is_empty() { ("Prompt", job.prompt.clone()) } else { ("Report", job.report.clone()) };
            let shown = id("words");
            let ended = matches!(job.state, JobState::Done | JobState::Failed | JobState::Cancelled);
            let mut footer = line();
            if matches!(job.state, JobState::Failed | JobState::Cancelled) {
                footer = footer.child(resume(id("resume"), &job.id, &self.ctx.acts, view.read_only, window, cx));
            }
            if !ended {
                let cancel = BotChange::Cancel { job: job.id.clone() };
                footer = footer.child(button(id("cancel"), "Cancel", Variant::Ghost).disabled(busy).on_click(acts_on(&self.ctx.acts, cancel, "Cancelled, with its parts.")));
            }
            if !job.session.is_empty() {
                footer = footer.child(session_button(id("session"), "Open session", Variant::Ghost, &job.session));
            }
            list = list.child(
                card(id("job"), job.title.clone(), cx)
                    .child(
                        line()
                            .child(Badge::new(id("state"), job_label(job.state)).small().tone(job_tone(job.state)))
                            .children(part.map(|title| quiet(format!("part of {title}"), cx)))
                            .child(spacer())
                            .child(quiet(spent, cx))
                            .child(when(job.updated, now, cx)),
                    )
                    .child(heading(job.title.clone()))
                    .children(links_line(&job.links, cx))
                    .child(details(id("more"), told, 0., window, cx, move |_, _| div().children(written(shown, &words)).into_any_element()))
                    .child(footer),
            );
        }
        parts.push(list.into_any_element());
        parts
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.job.prompt.read(cx).value().to_string();
        let job = ade_core::bots::Job { worktree: self.job.worktree, no_merge: !self.job.may_merge, ..new_job(&self.id, &prompt) };
        let (field, window) = (self.job.prompt.downgrade(), window.window_handle());
        self.ctx.acts.update(cx, |acts, cx| {
            acts.change(BotChange::Start { job, attachments: Vec::new() }, "Queued.", cx, move |_, cx| {
                let _ = window.update(cx, |_, window, cx| field.update(cx, |field, cx| field.set_value("", window, cx)));
            });
        });
    }

    // ---- Memory -----------------------------------------------------------------------------------------------------

    fn write(&mut self, memory: Memory, window: &mut Window, cx: &mut Context<Self>) {
        let rows = if memory.kind == Kind::Procedure { 8 } else { 2 };
        let held = memory.versions.last().map(|version| version.text.clone()).unwrap_or_default();
        self.memories.form = Some(MemoryForm { title: field(memory.title.clone(), window, cx), text: area(held, rows, window, cx), scope: memory.scope, memory });
        cx.notify();
    }

    fn memories(&self, bot: &Bot, view: &View, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let form_of = |id: &str, kind: Kind| self.memories.form.as_ref().filter(|form| form.memory.id == id && form.memory.kind == kind);
        for (kind, title, add) in KINDS {
            let own: Vec<_> = view.memories.iter().filter(|memory| memory.bot == bot.id && memory.kind == kind).collect();
            let adding = form_of("", kind);
            let of = bot.id.clone();
            let mut list = stacked();
            for memory in &own {
                list = list.child(match form_of(&memory.id, kind) {
                    Some(form) => self.memory_form(form, bot, cx),
                    None => self.memory_card(memory, bot, view, window, cx),
                });
            }
            let section = div()
                .id(title)
                .role(Role::Region)
                .aria_label(title)
                .flex()
                .flex_col()
                .child(
                    subhead(title)
                        .when(!add.is_empty(), |head| head.child(button(add, add, Variant::Ghost).on_click(cx.listener(move |page, _, window, cx| page.write(new_memory(&of, kind), window, cx))))),
                )
                .children(adding.map(|form| self.memory_form(form, bot, cx)))
                .when(own.is_empty() && adding.is_none(), |section| section.child(quiet("None.", cx)))
                .child(list);
            parts.push(section.into_any_element());
        }
        parts.push(self.lesson(bot, view, cx));
        // What other bots share with this one, shown so the brief holds no surprise.
        let shared: Vec<_> = view.memories.iter().filter(|memory| shared_with(memory, bot, &view.bots)).collect();
        if !shared.is_empty() {
            let mut list = stacked();
            for memory in shared {
                let from = view.bots.iter().find(|one| one.id == memory.bot).map_or("", |bot| &bot.name);
                let words = memory.versions.last().map(|version| version.text.clone()).unwrap_or_default();
                list = list.child(
                    card(SharedString::from(format!("shared:{}", memory.id)), words.clone(), cx)
                        .role(Role::ListItem)
                        .child(SharedString::from(words))
                        .child(quiet(format!("From {from}, for {}", if memory.scope == Scope::Team { "the team" } else { "the project" }), cx)),
                );
            }
            parts.push(div().id("shared").role(Role::Region).aria_label("Shared with it").child(subhead("Shared with it")).child(list).into_any_element());
        }
        parts
    }

    /// "Show it how": the bot writes down what was done in a session.
    fn lesson(&self, bot: &Bot, view: &View, cx: &mut Context<Self>) -> AnyElement {
        let sessions = view.sessions.iter().filter(|session| session.bot == bot.id && !session.archived).map(|session| {
            let title = if session.title.is_empty() { "New conversation" } else { &session.title };
            (session.id.clone(), title.to_string())
        });
        let options = std::iter::once((String::new(), "Choose a session".to_string())).chain(sessions);
        let off = self.memories.session.is_empty() || self.ctx.busy(cx) || view.read_only;
        let this = cx.weak_entity();
        let form = card("lesson", "Show it how", cx)
            .role(Role::Form)
            .child(quiet("Do the task once in a session, by hand or with the bot. It reads the session, writes the steps down and asks you before it keeps them. You can test them first.", cx))
            .child(Choice::new("lesson-session", "Session", self.memories.session.clone()).options(options).on_change(move |session, _, cx| {
                let _ = this.update(cx, |page, cx| {
                    page.memories.session = session;
                    cx.notify();
                });
            }))
            .child(Input::new(&self.memories.what, "What to look at").muted(look(cx).text_secondary).labelled())
            .child(line().child(button("learn", "Learn from it", Variant::Primary).disabled(off).on_click(cx.listener(|page, _, window, cx| {
                let what = page.memories.what.read(cx).value().to_string();
                let change = BotChange::Learn { bot: page.id.clone(), session: page.memories.session.clone(), what };
                let (field, window) = (page.memories.what.downgrade(), window.window_handle());
                page.ctx.acts.update(cx, |acts, cx| {
                    acts.change(change, "It writes the steps down. They wait in the Inbox.", cx, move |_, cx| {
                        let _ = window.update(cx, |_, window, cx| field.update(cx, |field, cx| field.set_value("", window, cx)));
                    });
                });
            }))));
        div().id("show-it-how").role(Role::Region).aria_label("Show it how").child(subhead("Show it how")).child(form).into_any_element()
    }

    fn memory_form(&self, form: &MemoryForm, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let procedure = form.memory.kind == Kind::Procedure;
        let ready = !form.text.read(cx).value().trim().is_empty() && (!procedure || !form.title.read(cx).value().trim().is_empty());
        let known = if bot.project.is_empty() { 2 } else { 3 };
        let this = cx.weak_entity();
        card("memory-form", "Memory", cx)
            .role(Role::Form)
            .when(procedure, |card| card.child(Input::new(&form.title, "Name").muted(look(cx).text_secondary).labelled()))
            .child(Textarea::new(&form.text, if procedure { "Steps" } else { "Text" }).muted(look(cx).text_secondary).labelled())
            .child(Choice::new("memory-scope", "Who reads it", scope_key(form.scope)).options(SCOPES.iter().take(known).map(|(scope, label)| (scope_key(*scope), *label))).on_change(
                move |chosen, _, cx| {
                    let _ = this.update(cx, |page, cx| {
                        let scope = SCOPES.iter().find(|(scope, _)| scope_key(*scope) == chosen).map(|(scope, _)| *scope);
                        if let (Some(form), Some(scope)) = (&mut page.memories.form, scope) {
                            form.scope = scope;
                        }
                        cx.notify();
                    });
                },
            ))
            .child(line().child(button("memory-save", "Save", Variant::Primary).disabled(!ready || self.ctx.busy(cx)).on_click(cx.listener(|page, _, _, cx| page.remember(cx)))).child(
                button("memory-cancel", "Cancel", Variant::Ghost).on_click(cx.listener(|page, _, _, cx| {
                    page.memories.form = None;
                    cx.notify();
                })),
            ))
            .into_any_element()
    }

    fn remember(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.memories.form else { return };
        let project = self.ctx.view(cx).and_then(|view| view.bots.iter().find(|bot| bot.id == self.id).map(|bot| bot.project.clone())).unwrap_or_default();
        let memory = Memory { title: form.title.read(cx).value().to_string(), scope: form.scope, project: if form.scope == Scope::Project { project } else { String::new() }, ..form.memory.clone() };
        let (change, this) = (BotChange::Remember { memory, text: form.text.read(cx).value().to_string() }, cx.weak_entity());
        self.ctx.acts.update(cx, |acts, cx| {
            acts.change(change, "Saved. The next prompt follows it.", cx, move |_, cx| {
                let _ = this.update(cx, |page, cx| {
                    page.memories.form = None;
                    cx.notify();
                });
            });
        });
    }

    fn memory_card(&self, memory: &Memory, bot: &Bot, view: &View, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = |name: &str| SharedString::from(format!("{name}:{}", memory.id));
        let (acts, busy) = (&self.ctx.acts, self.ctx.busy(cx));
        let now = memory.versions.last();
        let held = now.map_or("", |version| version.text.as_str());
        let name = [memory.title.as_str(), held, "Proposed"].into_iter().find(|name| !name.is_empty()).unwrap_or_default().to_string();
        let long = matches!(memory.kind, Kind::Procedure | Kind::Summary);
        let scope = SCOPES.iter().find(|(scope, _)| *scope == memory.scope).map_or("", |(_, label)| label);
        let header = line()
            .when(!memory.title.is_empty(), |line| line.child(heading(memory.title.clone())))
            .when(now.is_some() && held.is_empty(), |line| line.child(Badge::new(id("forgotten"), "Forgotten").small()))
            .when(memory.proposed.is_some(), |line| line.child(Badge::new(id("waits"), "Change waits for you").small().tone(Tone::Warning)))
            .child(spacer())
            .child(quiet(scope, cx));
        let mut card = card(id("memory"), name, cx).child(header);
        if !held.is_empty() {
            card = if long { card.children(written(id("text"), held)) } else { card.child(SharedString::from(held.to_string())) };
        }
        if let Some(proposed) = &memory.proposed {
            let words = if proposed.text.is_empty() { "forget it" } else { &proposed.text };
            card = card.child(
                gpui_kit::StyledText::new(format!("Proposed: {words}")).with_highlights([(0..9, gpui_kit::HighlightStyle { font_weight: Some(gpui_kit::FontWeight::BOLD), ..Default::default() })]),
            );
        }
        card = card.children(self.source(now.or(memory.proposed.as_ref()), memory, view, window, cx));
        let several = memory.versions.len() > 1;
        if several {
            let versions: Vec<Version> = memory.versions.iter().rev().cloned().collect();
            card = card.child(details(id("versions"), format!("{} versions", versions.len()), 0., window, cx, move |_, cx| {
                let lines = versions.iter().map(|version| {
                    let words = if version.text.is_empty() { "forgotten" } else { &version.text };
                    let said = format!("{} {}: {words}", format_when(version.at), if version.by_user { "you" } else { "the bot" });
                    let muted = gpui_kit::HighlightStyle { color: Some(look(cx).text_secondary), ..Default::default() };
                    let at = format_when(version.at).len();
                    div().child(gpui_kit::StyledText::new(said).with_highlights([(0..at, muted)]))
                });
                div().flex().flex_col().gap(px(4.)).pt(px(6.)).children(lines).into_any_element()
            }));
        }
        let decide = |accept| BotChange::Decide { memory: memory.id.clone(), accept };
        let edited = memory.clone();
        let footer = line()
            .when(memory.proposed.is_some(), |line| {
                line.child(button(id("accept"), "Accept", Variant::Primary).disabled(busy).on_click(acts_on(acts, decide(true), "Saved.")))
                    .child(button(id("refuse"), "Refuse", Variant::Secondary).disabled(busy).on_click(acts_on(acts, decide(false), "")))
            })
            .child(button(id("edit"), "Edit", Variant::Ghost).on_click(cx.listener(move |page, _, window, cx| page.write(edited.clone(), window, cx))))
            .when(several, |line| {
                let undo = BotChange::Undo { memory: memory.id.clone() };
                line.child(button(id("undo"), "Undo the last change", Variant::Ghost).disabled(busy).on_click(acts_on(acts, undo, "The version before holds again.")))
            })
            .when(memory.kind == Kind::Procedure, |line| {
                let test = BotChange::Test { memory: memory.id.clone() };
                let off = busy || view.read_only || bot.state != BotState::Active;
                line.child(button(id("test"), "Test", Variant::Ghost).disabled(off).on_click(acts_on(acts, test, "The test runs in Active work.")))
            })
            .when(!held.is_empty(), |line| {
                let forget = BotChange::Remember { memory: memory.clone(), text: String::new() };
                line.child(button(id("forget"), "Forget", Variant::Ghost).disabled(busy).on_click(acts_on(acts, forget, "Forgotten. Undo brings it back.")))
            });
        card.child(footer).into_any_element()
    }

    /// Where a memory comes from.
    fn source(&self, version: Option<&Version>, memory: &Memory, view: &View, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(version) = version else { return Vec::new() };
        let source = &version.source;
        let from = if version.by_user {
            "Written by you"
        } else if memory.import.is_empty() {
            "From a conversation"
        } else {
            "From an import"
        };
        let mut said = quiet(format!("{from}, {}", format_when(version.at)), cx).flex().flex_wrap().gap_x(px(3.));
        if view.sessions.iter().any(|session| session.id == source.session) {
            let of = source.session.clone();
            let open = link(SharedString::from(format!("source:{}", memory.id)), "Open its source", window, cx);
            said = said.child("·").child(open.on_click(move |_, window, cx| open_session(&of, window, cx)));
        }
        if !source.conversation.is_empty() && !memory.import.is_empty() {
            let of = memory.import.clone();
            let open = link(SharedString::from(format!("import:{}", memory.id)), "Open the import", window, cx);
            said = said.child("·").child(open.on_click(move |_, window, cx| go(BotPlace::Import(of.clone()), window, cx)));
        }
        let mut parts = Vec::new();
        if !source.quote.is_empty() {
            parts.push(quote(source.quote.clone(), cx).into_any_element());
        }
        parts.push(said.into_any_element());
        parts
    }

    // ---- History ----------------------------------------------------------------------------------------------------

    fn history(&self, view: &View, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let Some((log, _)) = &self.log else { return div().into_any_element() };
        if let Some(error) = log.error(cx).cloned() {
            return div().id("log-failed").role(Role::Alert).child(SharedString::from(format!("The history could not be read. {error}"))).into_any_element();
        }
        let Some(log) = log.data(cx).cloned() else { return empty("Reading the history…", cx).into_any_element() };
        if log.is_empty() {
            return empty("It has not changed anything yet.", cx).into_any_element();
        }
        let danger = look(cx).danger;
        let rows = log.iter().take(300).enumerate().map(|(index, action)| {
            let known = view.sessions.iter().any(|session| session.id == action.session);
            let (what, tool) = (if action.what.is_empty() { &action.tool } else { &action.what }, &action.tool);
            let sign = icon(if action.ok { "check" } else { "circle-alert" }, 16.).when(!action.ok, |sign| sign.text_color(danger));
            line_row(cx)
                .child(sign)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().flex().flex_wrap().items_baseline().gap_x(px(4.)).child(SharedString::from(what.clone())).child(quiet(tool.clone(), cx)))
                        .when(!action.result.is_empty(), |words| words.child(quiet(action.result.clone(), cx))),
                )
                .when(known, |row| row.child(session_button(SharedString::from(format!("log:{index}")), "Session", Variant::Ghost, &action.session)))
                .child(when(action.at, now, cx))
        });
        stacked().id("log").role(Role::List).aria_label("History").children(rows).into_any_element()
    }
}

/// Opens a new conversation with the bot in `project`, or in its own folder.
pub fn open_with(acts: &Entity<Acts>, bot: &str, project: &str, window: &mut Window, cx: &mut App) {
    let window = window.window_handle();
    let change = BotChange::Open { bot: bot.into(), project: project.into() };
    acts.update(cx, |acts, cx| {
        acts.change(change, "", cx, move |made, cx| {
            query::invalidate(crate::ui::data::SESSIONS, cx);
            let _ = window.update(cx, |_, window, cx| open_session(&made, window, cx));
        });
    });
}

const KINDS: [(Kind, &str, &str); 5] = [
    (Kind::Rule, "Rules", "New rule"),
    (Kind::Fact, "Facts", "New fact"),
    (Kind::Procedure, "Procedures", "New procedure"),
    (Kind::Open, "Open", "New open point"),
    (Kind::Summary, "Where the work stands", ""),
];

const SCOPES: [(Scope, &str); 3] = [(Scope::Private, "Only this bot"), (Scope::Team, "The captain and its team"), (Scope::Project, "Every bot in the project")];

fn scope_key(scope: Scope) -> &'static str {
    match scope {
        Scope::Private => "private",
        Scope::Team => "team",
        Scope::Project => "project",
    }
}

fn shared_with(memory: &Memory, bot: &Bot, bots: &[Bot]) -> bool {
    let held = memory.versions.last().is_some_and(|version| !version.text.is_empty());
    let team = |captain: &Bot| {
        let member = |id: &String| captain.id == *id || captain.team.contains(id);
        captain.captain && member(&memory.bot) && member(&bot.id)
    };
    memory.bot != bot.id
        && held
        && match memory.scope {
            Scope::Project => !bot.project.is_empty() && memory.project == bot.project,
            Scope::Team => bots.iter().any(team),
            Scope::Private => false,
        }
}

impl Render for BotPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let Some(bot) = view.bots.iter().find(|bot| bot.id == self.id) else {
            return page("bots-bot", "Bot").child(empty("This bot no longer exists.", cx)).into_any_element();
        };
        let now = now();
        let id = self.id.clone();
        let tabs = SegmentedControl::new("bot-tabs", "Show", TABS.map(|(_, label)| label), self.tab)
            .idle(look(cx).text_secondary)
            .on_choose(move |index, window, cx| go(BotPlace::Bot(id.clone(), Some(TABS[index].0.into())), window, cx));
        let body = match TABS[self.tab].0 {
            "computer" => div().flex().flex_col().flex_1().min_h_0().children(self.computer.clone()).into_any_element(),
            tab => {
                let parts = match tab {
                    "work" => self.jobs(bot, &view, now, window, cx),
                    "memory" => self.memories(bot, &view, window, cx),
                    "routines" => self.calendar.iter().map(|page| page.clone().into_any_element()).collect(),
                    "activity" => vec![self.history(&view, now, cx)],
                    _ => self.chats(bot, &view, now, window, cx),
                };
                // Another tab starts at its top.
                scroll(SharedString::from(format!("bot-{tab}"))).child(column().children(parts)).into_any_element()
            }
        };
        page("bots-bot", bot.name.clone()).child(self.head(bot, &view, cx)).children(notices(&self.ctx.acts, cx)).child(div().flex().flex_col().flex_none().child(tabs)).child(body).into_any_element()
    }
}
