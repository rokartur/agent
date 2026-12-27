//! The first run and the choice of a project for a new session (`onboarding-*.ts*`). A store with nothing in it opens
//! the welcome page in place of the workspace, once per launch; a store in use opens the workspace. The host decides
//! (`onboarding_state`); a test harness turns the page off with `ADE_ONBOARDING=off`.

mod agents;
pub mod fresh_start;
mod model;
mod new_session;
mod page;
mod projects;
mod settings;
mod setup;

use std::time::Duration;

use ade_host::onboarding::{self as host_side, Decision, OnboardingState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, Global, Stateful, Subscription, WeakEntity, Window, div, px};

use super::data;
use super::environments::client_access::{self, PairReview};
use super::kit::toast_stack::{self, Stays, Toast};
use super::nav::{Go, Page, go};
use super::quit::Quit;
use super::workspace::Workspace;
use super::workspace::controls::drags_window;
use crate::host;
use crate::query::{self, Held};

pub use model::age_label;
pub use new_session::choose_project;
pub use settings::{import_projects_setting, welcome_page_setting};

const ONBOARDING: &str = "onboarding";

/// The welcome state, read again when any window changed it.
fn state(cx: &mut App) -> Held<OnboardingState> {
    query::refresh_on(host_side::EVENT, ONBOARDING, cx);
    query::blocking(ONBOARDING, host_side::onboarding_state, cx).fresh_for(query::ALWAYS, cx)
}

/// `h-10`: the strip of the title bar, by which the window moves.
fn strip() -> Stateful<Div> {
    drags_window(div().id("strip")).h(px(40.)).flex_none()
}

/// Where the workspace lands after the welcome page.
#[derive(Clone, Debug, PartialEq)]
pub enum Exit {
    /// The page of projects, which the review of found projects was opened from.
    Projects,
    /// A new session in `project`, then the settings that pair a phone.
    Land { project: Option<String>, pair_phone: bool },
}

enum Shows {
    /// The host has not said yet, or could not when the page itself was asked for.
    Waiting,
    Welcome(Entity<page::Welcome>),
    Workspace,
}

/// The main window: the workspace, or the welcome page in its place (`FirstRunGate`).
pub struct FirstRun {
    state: Held<OnboardingState>,
    shows: Shows,
    /// Made when it is first shown, and kept under the welcome page Settings opens.
    workspace: Option<Entity<Workspace>>,
    /// The page was asked for: whether to review the found projects, and an agent to set up.
    asked: Option<(bool, Option<String>)>,
    /// The owner reads a pairing a command asked for: a second command never replaces it.
    reviews: bool,
    /// Asks before Agent quits until the workspace, which has its own, is there.
    quit: Option<Entity<Quit>>,
    _hears: [Subscription; 2],
}

struct Gate(WeakEntity<FirstRun>);

impl Global for Gate {}

impl FirstRun {
    pub fn new(window: &mut Window, cx: &mut Context<FirstRun>) -> FirstRun {
        cx.set_global(Gate(cx.weak_entity()));
        let state = state(cx);
        let hears = cx.observe_in(&*state, window, |gate: &mut FirstRun, _, window, cx| gate.decide(window, cx));
        let pairs = host::on_in("review-client-pairing", window, cx, |gate: &mut FirstRun, asked: PairReview, window, cx| {
            if gate.reviews || !matches!(gate.shows, Shows::Workspace) {
                return;
            }
            gate.reviews = true;
            let gate = cx.weak_entity();
            client_access::review(asked, move |_, cx| drop(gate.update(cx, |gate, _| gate.reviews = false)), window, cx);
        });
        let mut gate = FirstRun { state, shows: Shows::Waiting, workspace: None, asked: None, reviews: false, quit: Some(cx.new(|cx| Quit::new(window, cx))), _hears: [hears, pairs] };
        gate.decide(window, cx);
        gate
    }

    /// Decides once, from the first answer, so that a later change, such as a project added meanwhile, never takes the
    /// user out of the workspace. A state that cannot be read opens the workspace and says why.
    fn decide(&mut self, window: &mut Window, cx: &mut Context<FirstRun>) {
        cx.notify();
        if !matches!(self.shows, Shows::Waiting) {
            return;
        }
        let error = self.state.error(cx).cloned();
        let Some(state) = self.state.data(cx).cloned() else {
            if let Some(error) = error.filter(|_| self.asked.is_none()) {
                self.enter(window, cx);
                toast_stack::show(Toast::error("Could not read the welcome state").description(error).stays(Stays::UntilClosed), window, cx);
            }
            return;
        };
        match self.asked.take() {
            None if state.decision == Decision::App => self.enter(window, cx),
            asked => {
                let (review, setup) = asked.unwrap_or_default();
                let gate = cx.weak_entity();
                let leave = move |exit: Option<Exit>, window: &mut Window, cx: &mut App| {
                    let _ = gate.update(cx, |gate, cx| gate.land(exit, window, cx));
                };
                self.shows = Shows::Welcome(cx.new(|cx| page::Welcome::new(&state, review, setup, leave, window, cx)));
            }
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<FirstRun>) {
        self.shows = Shows::Workspace;
        self.quit = None;
        self.workspace.get_or_insert_with(|| cx.new(|cx| Workspace::new(window, cx)));
        cx.notify();
    }

    fn land(&mut self, exit: Option<Exit>, window: &mut Window, cx: &mut Context<FirstRun>) {
        let returns = self.workspace.is_some();
        self.enter(window, cx);
        let Some(exit) = exit else {
            // The settings the page was opened from close with it.
            return if returns {
                go(Go::Panes, window, cx)
            };
        };
        cx.spawn_in(window, async move |_, cx| {
            // The workspace takes a session only once it knows the ones there are.
            while !cx.update(|_, cx| data::sessions(cx).data(cx).is_some() || data::sessions(cx).error(cx).is_some()).unwrap_or(true) {
                cx.background_executor().timer(Duration::from_millis(20)).await;
            }
            let started = cx.update(|window, cx| match exit {
                Exit::Projects => {
                    go(Go::Page(Page::Projects), window, cx);
                    None
                }
                Exit::Land { project: None, .. } => Some((None, true)),
                Exit::Land { project: Some(project), pair_phone } => Some((Some(data::start(data::Start::In { project, command: None }, cx)), pair_phone)),
            });
            let Ok(Some((starting, pair_phone))) = started else { return };
            // Opening a conversation closes the settings, so the pairing waits for the project.
            let started = match starting {
                Some(starting) => starting.await,
                None => Ok(None),
            };
            let _ = cx.update(|window, cx| {
                match started {
                    Ok(Some(session)) => go(Go::Session(session), window, cx),
                    Ok(None) => {}
                    Err(error) => go(Go::Problem(error.into()), window, cx),
                }
                if pair_phone {
                    go(Go::Page(Page::Settings(Some("Sharing & access".into()))), window, cx);
                }
            });
        })
        .detach();
    }
}

/// Opens the welcome page in place of the workspace: `review` lists every project found, `setup` starts an agent's Set
/// up. The caller saves the drafts first.
pub fn open(review: bool, setup: Option<String>, _: &mut Window, cx: &mut App) {
    let Some(gate) = cx.try_global::<Gate>().map(|gate| gate.0.clone()) else { return };
    // Outside this window: it is the main one, as a rule, and a window cannot be reached from within itself.
    cx.defer(move |cx| {
        let Some(main) = crate::host::window("main", cx) else { return };
        let _ = main.update(cx, |_, window, cx| {
            let _ = gate.update(cx, |gate, cx| {
                // From Start until the landing, leaving would drop the import or the landing.
                if matches!(&gate.shows, Shows::Welcome(welcome) if welcome.read(cx).importing) {
                    toast_stack::show(Toast::info("Finishing setup").id("welcome-finishing").description("One moment."), window, cx);
                    return;
                }
                (gate.shows, gate.asked) = (Shows::Waiting, Some((review, setup)));
                gate.decide(window, cx);
            });
        });
    });
}

impl Render for FirstRun {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FirstRun>) -> impl IntoElement {
        let page = match &self.shows {
            Shows::Workspace => return div().size_full().children(self.workspace.clone()).into_any_element(),
            Shows::Welcome(welcome) => welcome.clone().into_any_element(),
            Shows::Waiting => match self.state.error(cx).cloned() {
                None => strip().into_any_element(),
                Some(error) => {
                    let retry = cx.listener(|gate, _, _, cx| gate.state.update(cx, |state, cx| state.refetch(cx)));
                    let enter = cx.listener(|gate, _, window, cx| {
                        gate.asked = None;
                        gate.enter(window, cx);
                    });
                    page::unread(error, retry, enter, cx).into_any_element()
                }
            },
        };
        let quit = self.quit.clone().or_else(|| Some(self.workspace.as_ref()?.read(cx).quit.clone()));
        super::root(cx).relative().child(page).child(toast_stack::stack(window, cx)).children(quit).into_any_element()
    }
}

#[cfg(test)]
pub mod view_tests;
