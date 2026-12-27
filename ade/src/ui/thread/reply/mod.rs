//! What a command of the session answers, in a dialog of its own (`session-reply.tsx`): a private reply never becomes a
//! message of the conversation. The message field runs the commands and keeps the answer; [`Replies`] shows it.

mod choices;
mod effort;
mod git;
mod history;
mod models;
mod nature;
mod parts;
mod plan;
mod plugin_setting;
pub mod restart;
mod settings;
mod tasks;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use ade_host::ipc::SessionReply;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Entity, FocusHandle, KeyDownEvent, Render, SharedString, Subscription, Window, div, relative};

pub use self::parts::{Close, Desk, Run, Wait, mono, opens, pane, scroll};
pub(super) use self::parts::{GROUPS, NextGroup, PreviousGroup, bind_groups};
pub use self::plugin_setting::field as plugin_field;
use super::plugins::{Plugins, account_labels};
use crate::ui::automations::session_workflows;
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::overlay::{Initial, Reason};
use crate::ui::providers::session_accounts::{Ran, SessionAccounts};

/// How wide most of the dialogs are.
const WIDTH: f32 = 672.;

/// The answer to a command, as the message field keeps it.
#[derive(Clone)]
pub struct Panel {
    pub command: String,
    pub reply: Rc<SessionReply>,
    /// `/copy` has written it to the clipboard of this window.
    pub copied: bool,
    /// Which kind of the tasks shows first, and which workflow.
    pub scope: Option<SharedString>,
    pub first: Option<String>,
}

impl Panel {
    pub fn new(command: impl Into<String>, reply: Rc<SessionReply>) -> Panel {
        Panel { command: command.into(), reply, copied: false, scope: None, first: None }
    }
}

/// What one kind of answer shows in the dialog.
trait Page: Render + Sized {
    const WIDTH: f32 = WIDTH;
    /// Whether the content keeps the dialog's margin.
    const PADDED: bool = true;

    fn title(&self) -> SharedString;

    fn description(&self) -> Option<SharedString> {
        None
    }

    /// What has the focus once it shows; the dialog's first control without one.
    fn first(&self, cx: &App) -> Option<FocusHandle>;

    /// It shows, and `first` has the focus.
    fn started(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Another answer to the same command.
    fn renew(&mut self, _: Panel, _: &mut Window, _: &mut Context<Self>) {}

    /// Hears a key before what has the focus does; true keeps it from there.
    fn key(&mut self, _: &KeyDownEvent, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// Whether the dialog closes, asked for `Reason`.
    fn ask(&mut self, _: Reason, _: &mut Window, _: &mut Context<Self>) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plugin,
    Settings,
    Plan,
    Accounts,
    Git,
    History,
    Workflows,
    Choices,
}

fn kind(command: &str, reply: &SessionReply) -> Kind {
    if reply.panel.is_some() {
        Kind::Choices
    } else if plugin_setting::field(command, reply.draft.as_deref()).is_some() {
        Kind::Plugin
    } else if settings::ready(command, reply) {
        Kind::Settings
    } else if plan::ready(command, reply) {
        Kind::Plan
    } else if command.trim() == "/account" && !nature::accounts(reply).is_empty() {
        Kind::Accounts
    } else if command == "/git" && reply.git.is_some() {
        Kind::Git
    } else if nature::is(command, "/history") && history::is_page(reply) {
        Kind::History
    } else if command.trim() == "/workflows" && reply.workflows.is_some() {
        Kind::Workflows
    } else {
        Kind::Choices
    }
}

type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Says<T> = Rc<dyn Fn(&App) -> T>;
type Asks = Rc<dyn Fn(Reason, &mut Window, &mut App) -> bool>;
type Presses = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) -> bool>;

/// A page as the dialog knows it.
#[derive(Clone)]
struct Shown {
    key: (Kind, String),
    view: AnyView,
    width: f32,
    padded: bool,
    head: Says<(SharedString, Option<SharedString>)>,
    first: Says<Option<FocusHandle>>,
    started: On<()>,
    renew: On<Panel>,
    pressed: Presses,
    ask: Asks,
    _heard: Rc<Subscription>,
}

impl Shown {
    fn of<P: Page>(key: (Kind, String), page: Entity<P>, cx: &mut Context<Replies>) -> Shown {
        let heard = cx.observe(&page, |_, _, cx| cx.notify());
        let (head, first, started, renew, pressed, ask) = (page.clone(), page.clone(), page.clone(), page.clone(), page.clone(), page.clone());
        Shown {
            key,
            width: P::WIDTH,
            padded: P::PADDED,
            head: Rc::new(move |cx| (head.read(cx).title(), head.read(cx).description())),
            first: Rc::new(move |cx| first.read(cx).first(cx)),
            started: Rc::new(move |(), window, cx| started.update(cx, |page, cx| page.started(window, cx))),
            renew: Rc::new(move |panel, window, cx| renew.update(cx, |page, cx| page.renew(panel, window, cx))),
            pressed: Rc::new(move |event, window, cx| pressed.update(cx, |page, cx| page.key(event, window, cx))),
            ask: Rc::new(move |reason, window, cx| ask.update(cx, |page, cx| page.ask(reason, window, cx))),
            view: page.into(),
            _heard: Rc::new(heard),
        }
    }
}

/// The dialog of private replies of one message field.
pub struct Replies {
    desk: Desk,
    /// Stays while the dialog fades.
    shown: Option<Shown>,
    open: Option<Handle>,
    /// Which dialog is open: one that fades tells nothing about the next.
    turn: usize,
    /// How the last command goes, as the page of accounts reads it.
    ran: Entity<Ran>,
    _heard: Subscription,
}

impl Replies {
    /// `run` runs a command the user chose in an answer; `close` is told that the answer is done with. Both are called
    /// outside any view.
    pub fn new(session: impl Into<SharedString>, run: Run, close: Close, cx: &mut Context<Replies>) -> Replies {
        let wait = cx.new(|_| Wait::default());
        let heard = cx.observe(&wait, |_, _, cx| cx.notify());
        Replies { desk: Desk { session: session.into(), wait, run, close }, shown: None, open: None, turn: 0, ran: cx.new(|_| Ran::default()), _heard: heard }
    }

    /// Whether a command of the dialog runs, and what went wrong with the last one.
    pub fn wait(&mut self, pending: bool, error: impl Into<SharedString>, cx: &mut Context<Replies>) {
        let error = error.into();
        self.ran.update(cx, |ran, cx| {
            (ran.pending, ran.error) = (pending, error.clone());
            cx.notify();
        });
        self.desk.wait.update(cx, |wait, cx| {
            if wait.pending != pending || wait.error != error {
                *wait = Wait { pending, error };
                cx.notify();
            }
        });
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Shows an answer in place of the one before it; none closes the dialog.
    pub fn show(&mut self, panel: Option<Panel>, window: &mut Window, cx: &mut Context<Replies>) {
        let Some(panel) = panel else {
            self.shut(window, cx);
            return;
        };
        let key = (kind(&panel.command, &panel.reply), nature::key(&panel.command).to_string());
        if let Some(shown) = self.shown.clone().filter(|shown| self.open.is_some() && shown.key == key) {
            window.defer(cx, move |window, cx| (shown.renew)(panel, window, cx));
            return;
        }
        // Two answers have a dialog of their own, by the areas that own their pages.
        if matches!(key.0, Kind::Workflows | Kind::Accounts) {
            self.shut(window, cx);
            let closed = self.closed(cx);
            let session = self.desk.session.to_string();
            let own = if key.0 == Kind::Workflows {
                session_workflows::open(session, panel.reply, panel.first.as_deref(), closed, window, cx)
            } else {
                let plugins = Plugins::of(&session, cx);
                let accounts = nature::accounts(&panel.reply);
                let labels = Rc::new(move |cx: &App| {
                    let named = plugins.read(cx).list(cx);
                    accounts.iter().map(|(command, provider, name)| (command.clone(), account_labels(named, provider, name).join(" · "))).collect()
                });
                let desk = self.desk.clone();
                let run = Rc::new(move |command: &str, window: &mut Window, cx: &mut App| desk.run(command, window, cx));
                SessionAccounts { session, reply: panel.reply, labels, ran: self.ran.clone(), run }.open(closed, window, cx)
            };
            (self.open, self.shown) = (Some(own), None);
            return;
        }
        let desk = self.desk.clone();
        let shown = match key.0 {
            Kind::Plugin => {
                let field = plugin_setting::field(&panel.command, panel.reply.draft.as_deref()).expect("its kind says so");
                let page = cx.new(|cx| plugin_setting::PluginSetting::new(desk, field, window, cx));
                Shown::of(key, page, cx)
            }
            Kind::Settings => {
                let page = cx.new(|cx| settings::Settings::new(desk, panel.reply, window, cx));
                Shown::of(key, page, cx)
            }
            Kind::Plan => {
                let page = cx.new(|cx| plan::Plan::new(desk, panel.reply, cx));
                Shown::of(key, page, cx)
            }
            Kind::Git => {
                let page = cx.new(|cx| git::Git::new(desk, panel.reply, cx));
                Shown::of(key, page, cx)
            }
            Kind::History => {
                let page = cx.new(|cx| history::History::new(desk, &panel.command, panel.reply, window, cx));
                Shown::of(key, page, cx)
            }
            Kind::Accounts | Kind::Workflows | Kind::Choices => {
                let page = cx.new(|cx| choices::Choices::new(desk, panel, window, cx));
                Shown::of(key, page, cx)
            }
        };
        let (first, started) = ((shown.first)(cx), shown.started.clone());
        let stands = self.open.is_some() && self.shown.is_some();
        self.shown = Some(shown);
        if stands {
            // The dialog stays and shows the new page, which then has the focus.
            window.defer(cx, move |window, cx| {
                if let Some(first) = first {
                    first.focus(window, cx);
                }
                started((), window, cx);
            });
        } else {
            self.shut(window, cx);
            self.open(first, window, cx);
            window.defer(cx, move |window, cx| started((), window, cx));
        }
        cx.notify();
    }

    fn shut(&mut self, window: &mut Window, cx: &mut Context<Replies>) {
        if let Some(open) = self.open.take() {
            window.defer(cx, move |window, cx| open.close(window, cx));
        }
    }

    /// What the next dialog says when it has closed: the message field hears it, unless it closed the dialog itself.
    fn closed(&mut self, cx: &mut Context<Replies>) -> impl Fn(&mut Window, &mut App) + 'static {
        self.turn += 1;
        let (me, turn) = (cx.weak_entity(), self.turn);
        move |window, cx| {
            let _ = me.update(cx, |this, cx| {
                if this.turn == turn && this.open.take().is_some() {
                    this.desk.close(window, cx);
                }
            });
        }
    }

    fn open(&mut self, first: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Replies>) {
        let (me, asked, closed) = (cx.entity(), cx.weak_entity(), self.closed(cx));
        // Each answer it goes on to names it anew.
        let named = me.clone();
        let name = move |cx: &App| named.read(cx).shown.as_ref().map(|shown| (shown.head)(cx).0).unwrap_or_default();
        let handle = Dialog::new(move |_, _, _| me.clone())
            .names(name)
            .w_auto()
            .max_w(relative(0.94))
            .initial_focus(first.map_or(Initial::First, Initial::This))
            .on_ask(move |reason, window, cx| {
                let ask = asked.upgrade().and_then(|this| this.read(cx).shown.as_ref().map(|shown| shown.ask.clone()));
                ask.is_none_or(|ask| ask(reason, window, cx))
            })
            .on_close(closed)
            .open(window, cx);
        self.open = Some(handle);
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Replies>) {
        if self.shown.clone().is_some_and(|shown| (shown.pressed)(event, window, cx)) {
            cx.stop_propagation();
            window.prevent_default();
        }
    }
}

impl Render for Replies {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Replies>) -> impl IntoElement {
        let Some(shown) = self.shown.clone() else { return div().id("reply") };
        let (title, description) = (shown.head)(cx);
        let header = self.open.as_ref().map(|open| {
            let header = Header::new(open).title(title);
            match description {
                Some(description) => header.description(description),
                None => header,
            }
        });
        let content = if shown.padded { dialog::body().child(shown.view) } else { div().child(shown.view) };
        // The end to end tests know the page of `/git` by this.
        let name = if shown.key.0 == Kind::Git { "session-git" } else { "session-reply" };
        div().id("reply").data("testid", name).w(parts::outer(shown.width, window)).capture_key_down(cx.listener(Self::pressed)).children(header).child(content)
    }
}
