//! The bots where the work already is (`bots-session.tsx`): whose bot a session is, what bots were asked about it, and
//! which bots work on an issue or a pull request.

use std::rc::Rc;

use ade_core::bots::{Bot, BotState, Job, JobState, Link};
use ade_host::bots::{BotChange, View};
use ade_host::forge::{ForgeRepo, ForgeScope, forge_repo};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, Window, div};

use super::figure::Figure;
use super::model::{asked_about, asked_bot, job_label, job_tone, jobs_on};
use super::new_job;
use super::parts::*;
use super::state::{change, shown};
use crate::look::look;
use crate::look::page::{px, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::overlay::Popup;
use crate::ui::kit::popover::{Popover, Trigger, closes};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::nav::{BotPlace, Forge};

/// What a place outside the bots' pages keeps while it is drawn: a change of the bots draws it again.
fn own(id: &'static str, of: &str, window: &mut Window, cx: &mut App) -> Entity<Ctx> {
    window.use_keyed_state(SharedString::from(format!("{id}-{of}")), cx, |_, cx| Ctx::new(cx))
}

/// Bots that can work now, those of this project first.
fn ranked<'a>(bots: &'a [Bot], project: &str) -> Vec<&'a Bot> {
    let mut ranked: Vec<&Bot> = bots.iter().filter(|bot| bot.state == BotState::Active).collect();
    ranked.sort_by_cached_key(|bot| (bot.project != project, bot.name.to_lowercase(), bot.name.clone()));
    ranked
}

/// A job about a session, titled by the first line of what it is asked.
fn ask_about(session: &str, bot: &str, prompt: &str) -> Job {
    let title = prompt.trim().lines().next().unwrap_or_default().chars().take(80).collect();
    Job { about: session.into(), title, ..new_job(bot, prompt) }
}

// ---- The bot of the open session ------------------------------------------------------------------------------------

/// The bot of the open session, with what the user can do about it.
pub fn session_bot(session: &str, project: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !crate::prefs::get(cx).show_bots {
        return None;
    }
    let own = own("session-bot", session, window, cx);
    let view = shown(cx).filter(|view| !view.bots.is_empty())?;
    let held = view.sessions.iter().find(|one| one.id == session);
    let bot = held.and_then(|held| view.bots.iter().find(|bot| bot.id == held.bot)).cloned();
    let running = held.is_some_and(|held| held.running);
    let (session, project) = (session.to_string(), project.to_string());
    let chip = bot.clone();
    let shown = Popover::new(SharedString::from(format!("session-bot-popover-{session}")))
        .trigger(move |trigger| Chip { trigger, bot: chip })
        .content(move |popup, _, cx| {
            let ctx = own.read(cx);
            let (acts, busy) = (ctx.acts.clone(), ctx.busy(cx));
            let of = match bot {
                Some(bot) => of_bot(&view, &bot, &session, running, busy, &acts, popup, cx),
                None => {
                    let bots = ranked(&view.bots, &project).into_iter().map(|bot| (bot.id.clone(), bot.name.clone()));
                    let (acts, bots_of) = (acts.clone(), view.clone());
                    vec![
                        Choice::new("give-to", "Give the session to", "")
                            .options([("", "Choose a bot")])
                            .options(bots)
                            .disabled(busy || view.read_only)
                            .on_change(move |to, _, cx| {
                                if to.is_empty() {
                                    return;
                                }
                                let account = bots_of.bots.iter().find(|bot| bot.id == to).map_or("", |bot| &bot.account);
                                let under = if account.is_empty() { String::new() } else { format!(" It goes on under the account {account}, with its history.") };
                                let (session, note) = (session.clone(), format!("Its tools and memory come with the next message.{under}"));
                                acts.update(cx, |acts, cx| acts.change(BotChange::Attach { session, bot: to }, note, cx, |_, _| ()));
                            })
                            .into_any_element(),
                    ]
                }
            };
            div().flex().flex_col().gap(px(8.)).children(of).children(notices(&acts, cx))
        })
        .w(px(240.))
        .p(px(10.));
    Some(shown.into_any_element())
}

/// What the popover offers for a session a bot has.
#[expect(clippy::too_many_arguments)]
fn of_bot(view: &View, bot: &Bot, session: &str, running: bool, busy: bool, acts: &Entity<super::state::Acts>, popup: &Entity<Popup>, cx: &mut App) -> Vec<AnyElement> {
    let job = view.jobs.iter().any(|job| job.session == session && !job.state.ended());
    let about = view.jobs.iter().rev().find(|job| job.session == session && !job.about.is_empty()).map(|job| job.about.clone());
    let plain = |id: &'static str, label: SharedString| button(id, label, Variant::Secondary);
    let (id, close) = (bot.id.clone(), closes(popup));
    let mut offered = vec![
        plain("session-bot-open", format!("Open {}", bot.name).into())
            .on_click(move |event, window, cx| {
                close(event, window, cx);
                open_bot(&id, window, cx);
            })
            .into_any_element(),
    ];
    if let Some(about) = about {
        let close = closes(popup);
        offered.push(
            plain("session-bot-about", "Open the session it is about".into())
                .on_click(move |event, window, cx| {
                    close(event, window, cx);
                    open_session(&about, window, cx);
                })
                .into_any_element(),
        );
    }
    let (taken, popup, of) = (acts.clone(), popup.clone(), session.to_string());
    offered.push(
        plain("session-bot-take", "Take it from the bot".into())
            .disabled(job || running || busy)
            .on_click(move |_, window, cx| {
                let (popup, window) = (popup.clone(), window.window_handle());
                let give = BotChange::Attach { session: of.clone(), bot: String::new() };
                taken.update(cx, |acts, cx| {
                    acts.change(give, "", cx, move |_, cx| {
                        let _ = window.update(cx, |_, window, cx| Popup::close(&popup, window, cx));
                    })
                });
            })
            .into_any_element(),
    );
    if job {
        offered.push(quiet("A job runs here. Cancel it to take the session.", cx).into_any_element());
    }
    let learn = BotChange::Learn { bot: bot.id.clone(), session: session.into(), what: String::new() };
    offered.push(
        plain("session-bot-learn", "Learn how this was done".into())
            .disabled(busy || view.read_only)
            .on_click(acts_on(acts, learn, "It writes the steps down. They wait in the Inbox."))
            .into_any_element(),
    );
    offered
}

/// `.bots-chip`: the bot's figure and name in the title.
#[derive(IntoElement)]
struct Chip {
    trigger: Trigger,
    bot: Option<Bot>,
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (muted, color) = (look(cx).surface_muted, look(cx).text_secondary);
        let name: SharedString = self.bot.as_ref().map_or("No bot".into(), |bot| bot.name.clone().into());
        let title = self.bot.as_ref().map_or("Give this session to a bot".to_string(), |bot| format!("{} works here", bot.name));
        let sign = match &self.bot {
            Some(bot) => Figure::new(bot.avatar, 14.).into_any_element(),
            None => icon("bot", 14.).into_any_element(),
        };
        let focus = &self.trigger.focus;
        let ring = focus_visible(focus, window).then(|| focus_ring(px(6.), 0., 1., cx));
        let chip = text(div(), 400, 12., 16.)
            .id("session-bot-chip")
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_description(title.clone())
            .aria_expanded(self.trigger.open)
            .track_focus(focus)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(28.))
            .max_w(px(160.))
            .gap(px(6.))
            .px(px(8.))
            .rounded(px(6.))
            .text_color(color)
            .hover(move |chip| chip.bg(muted))
            .child(sign)
            .child(div().min_w_0().truncate().child(name))
            .children(ring);
        tooltip::tip(chip, title.into())
    }
}

// ---- Bots a message is for ------------------------------------------------------------------------------------------

/// The bots a message of a session can be for, as `@name` at its start.
#[derive(Clone, Default)]
pub struct Asking {
    pub bots: Vec<Bot>,
    session: String,
}

impl Asking {
    /// Sends `message` to the bot it names. None when it is for the session itself; else a task that ends once the bot
    /// has it.
    pub fn ask(&self, message: &str, files: Vec<String>, cx: &mut App) -> Option<Task<Result<(), String>>> {
        let bots: Vec<&Bot> = self.bots.iter().collect();
        let (bot, words) = asked_bot(message, &bots)?;
        if words.trim().is_empty() {
            return Some(Task::ready(Err(format!("Write what {} should do.", bot.name))));
        }
        let made = change(BotChange::Start { job: ask_about(&self.session, &bot.id, words), attachments: files }, cx);
        Some(cx.background_spawn(async move { made.await.map(|_| ()) }))
    }
}

/// Whom a message of `session` can be for; `off` for a session that leaves no trace. A bot's own session names none:
/// what is written there is for that bot.
pub fn bots_to_ask(session: &str, off: bool, cx: &mut App) -> Asking {
    let view = if off { None } else { shown(cx) };
    let bots = view.filter(|view| !view.sessions.iter().any(|one| one.id == session)).map(|view| ranked(&view.bots, "").into_iter().cloned().collect());
    Asking { bots: bots.unwrap_or_default(), session: session.into() }
}

/// What the composer does with an answer.
pub type Use = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// What bots were asked about this session, over its composer, until the user puts the answer away.
pub fn answers(session: &str, on_use: Option<Use>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !crate::prefs::get(cx).show_bots {
        return None;
    }
    let own = own("bot-answers", session, window, cx);
    let view = shown(cx)?;
    let jobs = asked_about(&view, session);
    if jobs.is_empty() {
        return None;
    }
    let ctx = own.read(cx);
    let (acts, busy) = (ctx.acts.clone(), ctx.busy(cx));
    let cards: Vec<AnyElement> = jobs.into_iter().map(|job| answer(&view, job, &on_use, &acts, busy, window, cx)).collect();
    let answers = text(div(), 400, 14., 20.)
        .id("bot-answers")
        .role(Role::Region)
        .aria_label("Bots asked about this session")
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(768.))
        .gap(px(8.))
        .mx_auto()
        .px(px(16.))
        .pb(px(8.))
        .children(cards)
        .children(notices(&acts, cx));
    Some(answers.into_any_element())
}

fn answer(view: &View, job: &Job, on_use: &Option<Use>, acts: &Entity<super::state::Acts>, busy: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = |part: &str| SharedString::from(format!("answer-{}-{part}", job.id));
    let bot = view.bots.iter().find(|bot| bot.id == job.bot);
    let name = bot.map_or("A bot".to_string(), |bot| bot.name.clone());
    let read = BotChange::Read { jobs: vec![job.id.clone()] };
    let over = job.state.ended();
    let named = bot_name(id("bot"), bot, true, window, cx);
    let opens = (!job.session.is_empty()).then(|| {
        let session = job.session.clone();
        button(id("session"), if job.state == JobState::Waiting { "Answer it" } else { "Its session" }, Variant::Ghost).on_click(move |_, window, cx| open_session(&session, window, cx))
    });
    let uses = on_use.clone().filter(|_| job.state == JobState::Done).map(|on_use| {
        let (said, acts, read) = (format!("{name} says:\n\n{}", job.report), acts.clone(), read.clone());
        button(id("use"), "Use in the message", Variant::Secondary).on_click(move |_, window, cx| {
            on_use(said.clone(), window, cx);
            acts.update(cx, |acts, cx| acts.change(read.clone(), "", cx, |_, _| ()));
        })
    });
    let last = if over {
        button(id("dismiss"), "Dismiss", Variant::Ghost).disabled(busy).on_click(acts_on(acts, read, ""))
    } else {
        button(id("cancel"), "Cancel", Variant::Ghost).disabled(busy).on_click(acts_on(acts, BotChange::Cancel { job: job.id.clone() }, ""))
    };
    let high = (f32::from(window.viewport_size().height) * 0.4).min(320.);
    let report = (over && !job.report.trim().is_empty())
        .then(|| ScrollArea::plain(id("report"), ScrollbarAxis::Vertical).focusable().role(Role::Group).name("Its answer").max_h(px(high)).child(markdown(id("answer"), &job.report)));
    card(id("card"), format!("{name}: {}", job.title), cx)
        .child(
            line()
                .min_w_0()
                .child(named)
                .child(Badge::new(id("state"), job_label(job.state)).small().tone(job_tone(job.state)))
                .child(quiet(SharedString::from(job.title.clone()), cx).flex_1().min_w_0().truncate())
                .children(opens)
                .children(uses.filter(|_| over))
                .child(last),
        )
        .children(report)
        .into_any_element()
}

// ---- Giving a session to a bot --------------------------------------------------------------------------------------

/// Asks a bot about a session, or hands the session to it.
pub fn give(session: String, title: String, project: String, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| Give::new(session, project, window, cx));
    let shown = form.clone();
    let handle = Dialog::new(move |handle, _, _| div().child(Header::new(handle).title("Give to a bot").description(title.clone())).child(body().child(shown.clone()))).w(px(512.)).open(window, cx);
    form.update(cx, |form, _| form.dialog = Some(handle));
}

struct Give {
    ctx: Ctx,
    session: String,
    project: String,
    /// The bot the user chose; empty for the first of the list.
    picked: String,
    hand: bool,
    text: Entity<TextareaState>,
    dialog: Option<Handle>,
}

impl Give {
    fn new(session: String, project: String, window: &mut Window, cx: &mut Context<Give>) -> Give {
        let text = area("", 4, window, cx);
        Give { ctx: Ctx::new(cx), session, project, picked: String::new(), hand: false, text, dialog: None }
    }

    /// The bots that can take it: not the one that has it.
    fn bots(&self, view: &View) -> Vec<Bot> {
        let owner = view.sessions.iter().find(|one| one.id == self.session).map(|one| one.bot.as_str());
        ranked(&view.bots, &self.project).into_iter().filter(|bot| Some(bot.id.as_str()) != owner).cloned().collect()
    }

    fn give(&mut self, bot: String, window: &mut Window, cx: &mut Context<Self>) {
        let (session, words, hand) = (self.session.clone(), self.text.read(cx).value().to_string(), self.hand);
        let job = ask_about(&session, &bot, &words);
        let job = if hand { Job { about: String::new(), session: session.clone(), ..job } } else { job };
        let (dialog, window, acts) = (self.dialog.clone(), window.window_handle(), self.ctx.acts.clone());
        let of = session.clone();
        let ends = move |cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| {
                if let Some(dialog) = dialog {
                    dialog.close(window, cx);
                }
                if hand {
                    open_session(&of, window, cx);
                }
            });
        };
        let after = acts.clone();
        let starts = move |cx: &mut App| {
            if words.trim().is_empty() {
                return ends(cx);
            }
            after.update(cx, |acts, cx| acts.change(BotChange::Start { job, attachments: Vec::new() }, "", cx, move |_, cx| ends(cx)));
        };
        if !hand {
            return starts(cx);
        }
        acts.update(cx, |acts, cx| acts.change(BotChange::Attach { session, bot }, "", cx, move |_, cx| starts(cx)));
    }
}

/// The two buttons a dialog of the bots ends with.
fn foot(dialog: &Option<Handle>, does: Button) -> gpui_kit::Div {
    let dialog = dialog.clone();
    let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| {
        if let Some(dialog) = &dialog {
            dialog.close(window, cx);
        }
    });
    div().flex().justify_end().gap(px(8.)).child(cancel).child(does)
}

impl Render for Give {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.ctx.view(cx);
        let bots = view.as_ref().map(|view| self.bots(view)).unwrap_or_default();
        let bot = if self.picked.is_empty() { bots.first().map(|bot| bot.id.clone()).unwrap_or_default() } else { self.picked.clone() };
        let account = bots.iter().find(|one| one.id == bot).map(|bot| bot.account.clone()).filter(|account| self.hand && !account.is_empty());
        let this = cx.weak_entity();
        let who = if bots.is_empty() {
            quiet("No bot can take it now. Make one, or resume a paused one.", cx)
        } else {
            Choice::new("give-bot", "Bot", bot.clone()).options(bots.iter().map(|bot| (bot.id.clone(), bot.name.clone()))).on_change(move |next, _, cx| {
                let _ = this.update(cx, |form, cx| {
                    form.picked = next;
                    cx.notify();
                });
            })
        };
        let this = cx.weak_entity();
        let how = Choice::new("give-how", "How", if self.hand { "hand" } else { "ask" })
            .options([("ask", "Ask it: the session stays yours and the answer comes back"), ("hand", "Hand it over: the bot goes on in this session")])
            .on_change(move |next, _, cx| {
                let _ = this.update(cx, |form, cx| {
                    form.hand = next == "hand";
                    cx.notify();
                });
            });
        let written = !self.text.read(cx).value().trim().is_empty();
        let locked = view.is_none_or(|view| view.read_only);
        let does = Button::new("give")
            .variant(Variant::Primary)
            .label(if self.hand { "Hand it over" } else { "Ask" })
            .disabled(bot.is_empty() || locked || (!self.hand && !written))
            .loading(self.ctx.busy(cx))
            .on_click(cx.listener(move |form, _, window, cx| form.give(bot.clone(), window, cx)));
        div()
            .id("give-form")
            .role(Role::Form)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(who)
            .child(how)
            .children(account.map(|account| quiet(format!("It goes on under the account {account}, with its history."), cx)))
            .child(Textarea::new(&self.text, if self.hand { "What to do next (optional)" } else { "What to do" }).muted(look(cx).text_secondary).labelled())
            .children(notices(&self.ctx.acts, cx))
            .child(foot(&self.dialog, does))
    }
}

// ---- Bots on an issue or a pull request -----------------------------------------------------------------------------

/// What the row over an issue reads: the bots, the repository and the sessions.
struct Item {
    repo: Held<ForgeRepo>,
    sessions: Held<Vec<SessionInfo>>,
    _changes: [Subscription; 3],
}

impl Item {
    fn new(session: String, cx: &mut Context<Item>) -> Item {
        let bots = super::state::bots(cx);
        // The same key as the forge's own pages use for the folder of the session itself.
        let repo = query::query(format!("forge-repo/{session}/"), move |app| forge_repo(app.state(), ForgeScope::Session(session.clone())), cx);
        let sessions = data::sessions(cx);
        let _changes = [query::watch(&bots, cx), query::watch(&repo, cx), query::watch(&sessions, cx)];
        Item { repo, sessions, _changes }
    }
}

fn word(kind: Forge) -> &'static str {
    match kind {
        Forge::Issues => "issue",
        Forge::PullRequests => "pr",
    }
}

/// The bots on an issue or a pull request, and a way to order work on it. Its assignees on the host are not touched.
pub fn on_item(session: &str, kind: Forge, number: u64, title: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let view = shown(cx);
    if !crate::prefs::get(cx).show_bots {
        return None;
    }
    let of = session.to_string();
    let item = window.use_keyed_state(SharedString::from(format!("forge-bots-{session}")), cx, |_, cx| Item::new(of, cx));
    let view = view.filter(|view| !view.bots.is_empty())?;
    let item = item.read(cx);
    let remote = item.repo.data(cx)?.remote.as_ref()?;
    let repo = format!("{}/{}/{}", remote.host, remote.owner, remote.name).to_lowercase();
    let project = item.sessions.data(cx).and_then(|list| list.iter().find(|one| one.id == session)).map(|one| one.project.clone()).unwrap_or_default();
    let mut named: Vec<AnyElement> = Vec::new();
    for job in jobs_on(&view, &repo, word(kind), number) {
        let id = |part: &str| SharedString::from(format!("forge-job-{}-{part}", job.id));
        let session = job.session.clone();
        // It leads to the work, not to the bot.
        let bot = match view.bots.iter().find(|bot| bot.id == job.bot) {
            Some(bot) => text(pressable(id("bot"), bot.name.clone(), crate::look::radius::SM, window, cx), 500, 14., 20.)
                .hover(|name| name.underline())
                .on_click(move |_, window, cx| if session.is_empty() { go(BotPlace::Work, window, cx) } else { open_session(&session, window, cx) })
                .flex()
                .min_w_0()
                .max_w(px(256.))
                .items_center()
                .gap(px(6.))
                .child(Figure::new(bot.avatar, 14.))
                .child(div().truncate().child(SharedString::from(bot.name.clone())))
                .into_any_element(),
            None => bot_name(id("bot"), None, false, window, cx),
        };
        named.push(div().flex().items_center().gap(px(4.)).child(bot).child(Badge::new(id("state"), job_label(job.state)).small().tone(job_tone(job.state))).into_any_element());
    }
    let order = Work { bots: ranked(&view.bots, &project).into_iter().cloned().collect(), kind, number, title: title.into(), repo, project };
    let secondary = look(cx).text_secondary;
    let row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(text(div(), 400, 14., 20.).text_color(secondary).child("Bots"))
        .children(named)
        .child(button("give-item", "Give to a bot…", Variant::Secondary).disabled(view.read_only).on_click(move |_, window, cx| order.clone().ask(window, cx)));
    Some(row.into_any_element())
}

/// The issue or the pull request a bot is given.
#[derive(Clone)]
struct Work {
    bots: Vec<Bot>,
    kind: Forge,
    number: u64,
    title: String,
    repo: String,
    project: String,
}

impl Work {
    fn what(&self) -> String {
        format!("{} #{}", if self.kind == Forge::PullRequests { "Pull request" } else { "Issue" }, self.number)
    }

    fn task(&self) -> &'static str {
        match self.kind {
            Forge::Issues => "Do what the issue asks, open a pull request that names it and report what you did and what is left.",
            Forge::PullRequests => "Review the pull request, fix what you find on its branch, answer the open threads and report.",
        }
    }

    fn job(&self, bot: &str, words: &str, worktree: bool, no_merge: bool) -> Job {
        Job {
            title: format!("#{} {}", self.number, self.title),
            links: vec![Link { repo: self.repo.clone(), kind: word(self.kind).into(), number: self.number }],
            project: self.project.clone(),
            worktree,
            no_merge,
            ..new_job(bot, &format!("{} of {}: {}\n\n{words}", self.what(), self.repo, self.title))
        }
    }

    fn ask(self, window: &mut Window, cx: &mut App) {
        let (heading, title) = (format!("Give {} to a bot", self.what().to_lowercase()), self.title.clone());
        let form = cx.new(|cx| Order::new(self, window, cx));
        let shown = form.clone();
        let handle =
            Dialog::new(move |handle, _, _| div().child(Header::new(handle).title(heading.clone()).description(title.clone())).child(body().child(shown.clone()))).w(px(512.)).open(window, cx);
        form.update(cx, |form, _| form.dialog = Some(handle));
    }
}

/// The form that orders work on an issue or a pull request.
struct Order {
    ctx: Ctx,
    work: Work,
    bot: String,
    text: Entity<TextareaState>,
    worktree: bool,
    no_merge: bool,
    dialog: Option<Handle>,
}

impl Order {
    fn new(work: Work, window: &mut Window, cx: &mut Context<Order>) -> Order {
        let text = area(work.task(), 4, window, cx);
        Order { ctx: Ctx::new(cx), bot: work.bots.first().map(|bot| bot.id.clone()).unwrap_or_default(), work, text, worktree: true, no_merge: true, dialog: None }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let job = self.work.job(&self.bot, &self.text.read(cx).value(), self.worktree, self.no_merge);
        let (dialog, window) = (self.dialog.clone(), window.window_handle());
        self.ctx.acts.update(cx, |acts, cx| {
            acts.change(BotChange::Start { job, attachments: Vec::new() }, "", cx, move |_, cx| {
                let _ = window.update(cx, |_, window, cx| {
                    if let Some(dialog) = dialog {
                        dialog.close(window, cx);
                    }
                });
            })
        });
    }
}

impl Render for Order {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A bot that always works in a worktree of its own does so here too.
        let own = self.work.bots.iter().any(|bot| bot.id == self.bot && bot.worktree);
        let this = cx.weak_entity();
        let who = Choice::new("order-bot", "Bot", &self.bot).options(self.work.bots.iter().map(|bot| (bot.id.clone(), bot.name.clone()))).on_change(move |next, _, cx| {
            let _ = this.update(cx, |form, cx| {
                form.bot = next;
                cx.notify();
            });
        });
        let ready = !self.bot.is_empty() && !self.text.read(cx).value().trim().is_empty();
        let does = Button::new("order").variant(Variant::Primary).label("Start").disabled(!ready).loading(self.ctx.busy(cx)).on_click(cx.listener(|form, _, window, cx| form.start(window, cx)));
        div()
            .id("order-form")
            .role(Role::Form)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(who)
            .child(Textarea::new(&self.text, "What to do").muted(look(cx).text_secondary).labelled())
            .child(Checkbox::new("order-worktree", self.worktree || own).label("In a new worktree").disabled(own).on_change(cx.processor(|form: &mut Order, on: bool, _, cx| {
                form.worktree = on;
                cx.notify();
            })))
            .child(Checkbox::new("order-merge", self.no_merge).label("Do not merge").description("It holds even when every check passes.").on_change(cx.processor(
                |form: &mut Order, on: bool, _, cx| {
                    form.no_merge = on;
                    cx.notify();
                },
            )))
            .children(notices(&self.ctx.acts, cx))
            .child(foot(&self.dialog, does))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(name: &str, project: &str, state: BotState) -> Bot {
        Bot { id: name.to_lowercase(), name: name.into(), project: project.into(), state, ..Bot::default() }
    }

    #[test]
    fn bots_of_the_project_stand_first_and_a_paused_one_is_not_offered() {
        let bots = [bot("Zoe", "/a", BotState::Active), bot("ana", "/b", BotState::Active), bot("Bo", "/a", BotState::Active), bot("Off", "/a", BotState::Paused)];
        let names = |project: &str| ranked(&bots, project).into_iter().map(|bot| bot.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("/a"), ["Bo", "Zoe", "ana"]);
        assert_eq!(names(""), ["ana", "Bo", "Zoe"]);
    }

    #[test]
    fn a_job_about_a_session_is_titled_by_its_first_line() {
        let job = ask_about("s", "ana", "  Fix the tests\nand report");
        assert_eq!((job.title.as_str(), job.about.as_str(), job.bot.as_str()), ("Fix the tests", "s", "ana"));
        assert_eq!(ask_about("s", "ana", &"x".repeat(200)).title.len(), 80);
    }

    #[test]
    fn an_order_names_the_item_and_keeps_the_merge_to_the_user() {
        let work = Work { bots: Vec::new(), kind: Forge::PullRequests, number: 7, title: "A fix".into(), repo: "github.com/me/app".into(), project: "/app".into() };
        let job = work.job("ana", "Look at it.", true, true);
        assert_eq!(job.title, "#7 A fix");
        assert_eq!(job.prompt, "Pull request #7 of github.com/me/app: A fix\n\nLook at it.");
        assert_eq!(job.links, [Link { repo: "github.com/me/app".into(), kind: "pr".into(), number: 7 }]);
        assert!(job.worktree && job.no_merge);
    }
}
