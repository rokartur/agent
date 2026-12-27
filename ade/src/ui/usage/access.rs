//! Usage access: which agents' own history Usage may read. The Agent CLI's journals and this window's sessions are
//! Agent's data and are always shown. Claude Code and Codex keep history of their own on this computer, so Usage asks
//! first, per agent, before the host opens a single file of it. The answer can be taken back at any time; the host
//! applies it on every read, so what this page does not ask, it cannot read.

use std::collections::HashSet;
use std::rc::Rc;

use ade_host::shell::AppHandle;
use ade_host::usage::{UsageAccess, UsageAccessAgent, UsageAccessChoice, UsageAccessInput, UsageAccessState, UsageAgent};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, SharedString, Subscription, Window, div, px};

use super::model::{access_failure, choices, unanswered};
use super::parts::{action, mark, quiet, small};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::skeleton::Skeleton;
use crate::ui::kit::switch::Switch;

pub const KEY: &str = "usage-access";

pub fn answers(cx: &mut App) -> Held<UsageAccess> {
    query::query(KEY, |app: AppHandle| async move { ade_host::usage::usage_access(app.state()).await }, cx)
}

/// The answers as a part of a key: what was read under other answers is not shown under these.
pub fn signature(access: Option<&UsageAccess>) -> String {
    access.into_iter().flat_map(|access| &access.agents).map(|agent| format!("{}={}", agent.agent.key(), agent.state == UsageAccessState::Allowed)).collect::<Vec<_>>().join(",")
}

/// The saved answers and a change of them on its way.
pub struct Access {
    pub held: Held<UsageAccess>,
    saving: Option<Vec<UsageAccessChoice>>,
    /// What went wrong with the last change, and the change.
    failed: Option<(String, Vec<UsageAccessChoice>)>,
    /// The agents a switch of the question was turned off for.
    declined: HashSet<UsageAgent>,
    _answers: Subscription,
}

impl Access {
    pub fn new(cx: &mut Context<Access>) -> Access {
        let held = answers(cx);
        query::reopened(&held, cx);
        let _answers = query::watch(&held, cx);
        Access { held, saving: None, failed: None, declined: HashSet::new(), _answers }
    }

    fn save(&mut self, answers: Vec<UsageAccessChoice>, cx: &mut Context<Access>) {
        if self.saving.is_some() {
            return;
        }
        (self.saving, self.failed) = (Some(answers.clone()), None);
        let input = UsageAccessInput { choices: answers.clone() };
        let saved = crate::host::call(move |app| async move { ade_host::usage::usage_access_set(app.state(), input).await }, cx);
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = None;
                match saved {
                    // What was read under the other answers goes with the keys of the page's queries.
                    Ok(access) => query::set(KEY, access, cx),
                    Err(error) => this.failed = Some((error, answers)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn failure(&self, id: &'static str, cx: &mut Context<Access>) -> Option<Alert> {
        let (error, answers) = self.failed.clone()?;
        let retry = cx.listener(move |this, _, _, cx| this.save(answers.clone(), cx));
        let alert = Alert::new(id, Tone::Danger).title("Usage access was not saved").description(access_failure(&error));
        Some(alert.child(action("retry", "Try again").on_click(retry)))
    }

    /// The current answers as switches. A switch saves at once and takes effect on the next read.
    fn panel(&self, cx: &mut Context<Access>) -> gpui_kit::AnyElement {
        let answers = self.held.read(cx);
        let Some(access) = answers.data.clone() else {
            let Some(error) = answers.error.clone() else {
                return Skeleton::new("access-loading").lines(2).label("Loading usage access").into_any_element();
            };
            let again = action("again", "Try again").on_click(|_, _, cx| query::invalidate(KEY, cx));
            return Alert::new("access-unread", Tone::Danger).title("Usage access could not be read").description(access_failure(&error)).child(again).into_any_element();
        };
        let agents: Vec<(UsageAccessAgent, bool)> = access
            .agents
            .iter()
            .map(|agent| {
                let pending = self.saving.iter().flatten().find(|choice| choice.agent == agent.agent);
                (agent.clone(), pending.map_or(agent.state == UsageAccessState::Allowed, |choice| choice.allowed))
            })
            .collect();
        let off = self.saving.is_some() || access.locked;
        let toggle = cx.listener(|this, (agent, allowed): &(UsageAgent, bool), _, cx| this.save(vec![UsageAccessChoice { agent: *agent, allowed: *allowed }], cx));
        let intro = "The Agent CLI's journals and the sessions run here are always counted. These agents keep history of their own on this computer, and Agent opens it only while a switch is on. Nothing is sent \
                     anywhere, and sign-ins are never read.";
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(small(intro, cx))
            .children(access.notice.clone().map(notice))
            .child(rows(agents, off, Rc::new(move |agent, on, window, cx| toggle(&(agent, on), window, cx)), cx))
            .children(self.failure("access-failed", cx))
            .when(!unanswered(&access.agents).is_empty(), |panel| panel.child(small("An agent that was never answered is treated as off.", cx)))
            .into_any_element()
    }

    /// What the page shows in place of its content until every agent of `agents` has an answer. Closing the page without
    /// answering asks again next time.
    pub fn question(&self, agents: Vec<UsageAccessAgent>, message: Option<String>, window: &Window, cx: &mut Context<Access>) -> impl IntoElement + use<> {
        let saving = self.saving.is_some();
        let none = agents.iter().all(|agent| self.declined.contains(&agent.agent));
        let toggle = cx.listener(|this, (agent, on): &(UsageAgent, bool), _, cx| {
            if *on { this.declined.remove(agent) } else { this.declined.insert(*agent) };
            cx.notify();
        });
        let answer = |allow: bool| {
            let agents = agents.clone();
            move |this: &mut Access, _: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut Context<Access>| this.save(choices(&agents, &this.declined, allow), cx)
        };
        let (deny, allow) = (cx.listener(answer(false)), cx.listener(answer(true)));
        let shown = agents.iter().map(|agent| (agent.clone(), !self.declined.contains(&agent.agent))).collect();
        let intro = "Agent reads these from each agent's own history on this computer, never from its sign-in. Pick which agents to allow. You can change this later.";
        let title = "Show agent usage?";
        div()
            .id("usage-access")
            .data("aria-labelledby", "usage-access-title")
            .role(Role::Region)
            .aria_label(title)
            .mx_auto()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(20.))
            .w_full()
            .max_w(px(384.))
            .min_h((window.viewport_size().height * 0.7).min(px(544.)))
            .child(div().flex().flex_col().gap(px(4.)).child(text(div(), 400, 20., 27.5).id("title").role(Role::Heading).aria_level(2).aria_label(title).child(title)).child(quiet(intro, cx)))
            .child(rows(shown, saving, Rc::new(move |agent, on, window, cx| toggle(&(agent, on), window, cx)), cx))
            .children(message.map(notice))
            .children(self.failure("question-failed", cx))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(Button::new("deny").variant(Variant::Secondary).label("Don't allow").disabled(saving).on_click(deny))
                    .child(Button::new("allow").label("Allow").disabled(saving || none).loading(saving).on_click(allow)),
            )
    }
}

impl Render for Access {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Access>) -> impl IntoElement {
        self.panel(cx)
    }
}

type Toggle = Rc<dyn Fn(UsageAgent, bool, &mut Window, &mut App)>;

fn rows(agents: Vec<(UsageAccessAgent, bool)>, off: bool, toggle: Toggle, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let rows = agents.into_iter().enumerate().map(|(at, (agent, on))| {
        let (toggle, of) = (toggle.clone(), agent.agent);
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(12.))
            .when(at > 0, |row| row.border_t_1().border_color(look.border))
            .child(mark(of.key(), 16., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(text(div(), 500, 14., 20.).truncate().child(agent.label.clone()))
                    .child(small(agent.reads.clone(), cx)),
            )
            .child(Switch::new(SharedString::from(agent.label.clone()), on).name(agent.label).disabled(off).on_change(move |on, window, cx| toggle(of, on, window, cx)))
    });
    div().flex().flex_col().overflow_hidden().rounded(radius::XL).border_1().border_color(look.border).bg(look.surface).children(rows)
}

/// What the saved answers' file says about itself when it cannot be used as it is.
pub fn notice(message: String) -> Alert {
    Alert::new("access-notice", Tone::Warning).role(Role::Status).description(message)
}

/// The panel in a dialog, opened from the page's header.
pub fn open(window: &mut Window, cx: &mut App) {
    let panel: Entity<Access> = cx.new(Access::new);
    let dialog = Dialog::new(move |dialog, _, _| {
        let header = Header::new(dialog).title("Usage access").description("Which agents' own history Usage may read. Turn one off to stop reading it.");
        div().child(header).child(body().child(panel.clone()))
    });
    dialog.name("Usage access").w(px(480.)).open(window, cx);
}

pub fn button(wide: bool) -> Button {
    let button = Button::new("access").variant(Variant::Secondary).size_of(Size::Sm).name("Usage access").tooltip("Usage access").icon("shield", 16.);
    button.when(wide, |button| button.child("Access")).on_click(|_, window, cx| open(window, cx))
}
