//! What Set up does (`useWelcomeAgents` and `useWelcomeSetup` of `onboarding-agents.tsx`): it knows the agents with
//! their checks, turns them on and installs them one at a time, and signs the open one in. Installs and sign-ins run in
//! the host; this asks after them while they run.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use ade_host::onboarding::{self as host_side, AuthFlow, AuthPhase, InstallPhase, InstallState};
use ade_host::providers::{self, AuthAction, ProviderChange, ProviderEntry, ProviderStatus, ProvidersView};
use gpui_kit::prelude::*;
use gpui_kit::{AsyncWindowContext, Context, Entity, Subscription, Task, WeakEntity, Window};

use super::model::{Agent, Groups, SetupStep, enqueue, group_agents, installing, offered, signing_in};
use crate::host;
use crate::query::{self, Held};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::providers as provider_views;

/// The providers page's keys, so both pages share one check of each agent.
const PROVIDERS: &str = "providers";

fn status_key(entry: &ProviderEntry) -> String {
    format!("provider-status/{}/{}", entry.id, entry.default_account)
}

/// How often the page asks after a running install or sign-in.
const POLL: Duration = Duration::from_millis(400);
/// How often Set up looks whether the agent's status has moved on.
const LOOK: Duration = Duration::from_millis(100);
/// How long Set up waits for the agent's status to show a finished step before it stops.
const STEP_SETTLE: Duration = Duration::from_secs(45);

/// What Set up knows of one agent.
#[derive(Default)]
pub struct Run {
    /// The latest install this page started, and why one could not start.
    pub install: Option<InstallState>,
    pub install_error: Option<String>,
    /// Set up is at it, or it waits for its turn.
    pub preparing: bool,
    /// The latest sign-in, as the host last reported it, and why one could not start.
    pub flow: Option<AuthFlow>,
    pub sign_in_error: Option<String>,
    /// A sign-in was asked for and has not answered yet.
    pub starting: bool,
    /// The sign-in method the user picked under Other ways to sign in.
    pub method: Option<String>,
    /// The sign-in already started for this Set up, or went to a terminal: it starts by itself only once.
    begun: bool,
    /// Counts the stopped preparations and sign-ins, so work that goes on after a stop knows of it.
    preparations: usize,
    sign_ins: usize,
    /// Asks after the running sign-in; a newer one or Cancel drops it.
    watch: Option<Task<()>>,
}

impl Run {
    fn failed(&self) -> bool {
        self.install_error.is_some()
            || self.sign_in_error.is_some()
            || self.install.as_ref().is_some_and(|install| install.phase == InstallPhase::Failed)
            || self.flow.as_ref().is_some_and(|flow| flow.phase == AuthPhase::Failed)
    }
}

pub struct Setup {
    view: Held<ProvidersView>,
    checks: HashMap<String, (Held<ProviderStatus>, Subscription)>,
    pub queue: Vec<String>,
    runs: HashMap<String, Run>,
    /// The agents to prepare. Global npm installs can write to the same prefix, so one goes at a time.
    line: VecDeque<(String, usize)>,
    working: bool,
    /// An agent to start on arrival, once it is listed.
    arriving: Option<String>,
    _hears: Subscription,
}

type Cx<'a> = Context<'a, Setup>;

impl Setup {
    pub fn new(arriving: Option<String>, window: &mut Window, cx: &mut Cx) -> Setup {
        let view = query::blocking(PROVIDERS, |app| Ok(providers::providers_view(app.state())), cx);
        let hears = cx.observe_in(&*view, window, |setup: &mut Setup, _, window, cx| setup.sync(window, cx));
        let mut setup = Setup { view, checks: HashMap::new(), queue: Vec::new(), runs: HashMap::new(), line: VecDeque::new(), working: false, arriving, _hears: hears };
        setup.sync(window, cx);
        setup
    }

    /// The agents are listed: Set up can start.
    pub fn listed(&self, cx: &gpui_kit::App) -> bool {
        self.view.data(cx).is_some()
    }

    pub fn entries<'a>(&self, cx: &'a gpui_kit::App) -> &'a [ProviderEntry] {
        self.view.data(cx).map_or(&[], |view| &view.providers)
    }

    /// Every provider is offered, so the page has more agents to add.
    pub fn offers_all(&self, cx: &gpui_kit::App) -> bool {
        self.entries(cx).iter().all(|entry| entry.offered)
    }

    fn told(&self, entry: ProviderEntry, cx: &gpui_kit::App) -> Agent {
        let check = self.checks.get(&status_key(&entry)).map(|(check, _)| check).filter(|_| entry.enabled && entry.path.is_some());
        let status = check.and_then(|check| check.data(cx)).map(|status| (**status).clone());
        let failure = check.and_then(|check| check.error(cx)).map(|error| error.to_string());
        Agent { entry, status, failure }
    }

    pub fn agent(&self, id: &str, cx: &gpui_kit::App) -> Option<Agent> {
        let entry = self.entries(cx).iter().find(|entry| entry.id == id)?.clone();
        Some(self.told(entry, cx))
    }

    pub fn groups(&self, cx: &gpui_kit::App) -> Groups {
        let mut groups = group_agents(offered(self.entries(cx)).into_iter().map(|entry| self.told(entry, cx)).collect());
        groups.checking |= !self.listed(cx);
        groups
    }

    pub fn run(&self, id: &str) -> Option<&Run> {
        self.runs.get(id)
    }

    fn at(&mut self, id: &str) -> &mut Run {
        self.runs.entry(id.into()).or_default()
    }

    /// The agent open on the page: the first one queued that still needs work, one that failed last.
    pub fn open(&self, groups: &Groups) -> Option<String> {
        let work = |id: &&String| groups.first_class.iter().any(|agent| agent.id() == *id && agent.step() != SetupStep::Done);
        let queued = self.queue.iter();
        queued.clone().filter(work).find(|id| !self.runs.get(*id).is_some_and(Run::failed)).or_else(|| queued.clone().find(work)).cloned()
    }

    /// The agents or their checks changed.
    fn sync(&mut self, window: &mut Window, cx: &mut Cx) {
        for entry in offered(self.entries(cx)) {
            let key = status_key(&entry);
            if entry.enabled && entry.path.is_some() && !self.checks.contains_key(&key) {
                let (id, account) = (entry.id, entry.default_account);
                let check = query::query(&key, move |app| providers::provider_status(app, id.clone(), account.clone(), false, false), cx).fresh_for(Duration::from_secs(300), cx);
                let hears = cx.observe_in(&*check, window, |setup: &mut Setup, _, window, cx| setup.moved(window, cx));
                self.checks.insert(key, (check, hears));
            }
        }
        self.moved(window, cx);
    }

    /// Something of an agent changed: a finished one leaves the queue, so that a later change of its status offers Set
    /// up instead of opening it again, and the open one's sign-in starts once its step is there.
    fn moved(&mut self, window: &mut Window, cx: &mut Cx) {
        cx.notify();
        let groups = self.groups(cx);
        let done = |id: &String| groups.first_class.iter().any(|agent| agent.id() == id && agent.step() == SetupStep::Done);
        self.queue.retain(|id| !done(id));
        if self.listed(cx)
            && let Some(id) = self.arriving.take_if(|id| groups.first_class.iter().any(|agent| agent.id() == id))
        {
            return self.start(&[id], window, cx);
        }
        let Some(agent) = self.open(&groups).and_then(|id| groups.first_class.iter().find(|agent| agent.id() == id)) else { return };
        let run = self.at(agent.id());
        if agent.step() == SetupStep::SignIn && !signing_in(run.flow.as_ref()) && !std::mem::replace(&mut run.begun, true) {
            self.sign_in(agent.id(), window, cx);
        }
    }

    /// Queues agents in the order given. A failed install does not stop the next one.
    pub fn start(&mut self, ids: &[String], window: &mut Window, cx: &mut Cx) {
        for id in ids {
            // An agent already queued keeps its Set up, including a sign-in handed to a terminal.
            if !self.queue.contains(id) {
                self.at(id).begun = false;
            }
        }
        enqueue(&mut self.queue, ids);
        for id in ids {
            self.prepare(id, window, cx);
        }
        self.moved(window, cx);
    }

    /// Turns the agent on and installs it, after the ones that came before it.
    pub fn prepare(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        let run = self.at(id);
        if std::mem::replace(&mut run.preparing, true) {
            return;
        }
        let turn = (id.to_string(), run.preparations);
        self.line.push_back(turn);
        cx.notify();
        if std::mem::replace(&mut self.working, true) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some((id, turn))) = this.update(cx, |setup, _| {
                let next = setup.line.pop_front();
                setup.working = next.is_some();
                next
            }) {
                prepare(&this, &id, turn, cx).await;
                let _ = this.update(cx, |setup, cx| {
                    let run = setup.at(&id);
                    run.preparing &= run.preparations != turn;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn turn_on(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| turn_on(&this, &id, cx).await).detach();
    }

    /// Signs the agent in with the method picked for it, its first one when none was.
    pub fn sign_in(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        let run = self.at(id);
        (run.starting, run.sign_in_error) = (true, None);
        let (turn, method, id) = (run.sign_ins, run.method.clone(), id.to_string());
        cx.notify();
        let started = host::blocking(
            {
                let id = id.clone();
                move |app| host_side::onboarding_auth_start(app, id, method)
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let running = started.as_ref().ok().filter(|flow| signing_in(Some(flow))).map(|flow| flow.id.clone());
            let taken = this.update_in(cx, |setup, window, cx| {
                let run = setup.at(&id);
                run.starting = false;
                cx.notify();
                if run.sign_ins != turn {
                    return false;
                }
                match started {
                    Ok(flow) => setup.watch(&id, flow, window, cx),
                    Err(error) => run.sign_in_error = Some(error),
                }
                true
            });
            // The stop, or the page that closed, could not see this sign-in while it was starting.
            if !taken.unwrap_or(false)
                && let Some(flow) = running
            {
                let _ = cx.update(|_, cx| host::blocking(move |app| host_side::onboarding_auth_cancel(app, flow), cx)).map(Task::detach);
            }
        })
        .detach();
    }

    /// Asks after the sign-in until it ends, a newer one starts or the page closes.
    fn watch(&mut self, id: &str, flow: AuthFlow, window: &mut Window, cx: &mut Cx) {
        let (id, asked) = (id.to_string(), flow.id.clone());
        let run = self.at(&id);
        run.flow = Some(flow);
        let of = id.clone();
        let watch = cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(phase) = this.update(cx, |setup, _| setup.runs.get(&id).and_then(|run| run.flow.as_ref()).map(|flow| (signing_in(Some(flow)), flow.phase))) else { return };
                match phase {
                    Some((true, _)) => {}
                    Some((false, AuthPhase::Succeeded)) => return refresh(&this, &id, cx).await,
                    _ => return,
                }
                cx.background_executor().timer(POLL).await;
                let flow = asked.clone();
                let Ok(next) = cx.update(|_, cx| host::blocking(move |app| host_side::onboarding_auth_state(app, flow), cx)) else { return };
                let next = next.await;
                let gone = next.is_none();
                let _ = this.update_in(cx, |setup, window, cx| match next {
                    Some(flow) => setup.show_flow(&id, flow, window, cx),
                    None => {
                        setup.at(&id).sign_in_error = Some("This sign-in is no longer running. Start it again.".into());
                        cx.notify();
                    }
                });
                if gone {
                    return;
                }
            }
        });
        self.at(&of).watch = Some(watch);
    }

    /// The host answered with the sign-in as it is now.
    pub fn show_flow(&mut self, id: &str, flow: AuthFlow, window: &mut Window, cx: &mut Cx) {
        self.at(id).flow = Some(flow);
        self.moved(window, cx);
    }

    /// Stops the running sign-in; true once nothing runs and no newer one was asked for.
    fn stop(&mut self, id: &str, window: &mut Window, cx: &mut Cx) -> Task<bool> {
        let run = self.at(id);
        run.sign_ins += 1;
        run.watch = None;
        let turn = run.sign_ins;
        let running = run.flow.as_ref().filter(|flow| signing_in(Some(flow))).map(|flow| flow.id.clone());
        let stopped = running.map(|flow| host::blocking(move |app| host_side::onboarding_auth_cancel(app, flow), cx));
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let stopped = match stopped {
                Some(stopped) => stopped.await,
                None => None,
            };
            let still = this.update_in(cx, |setup, window, cx| {
                let still = setup.at(&id).sign_ins == turn;
                if let Some(flow) = stopped.filter(|_| still) {
                    setup.show_flow(&id, flow, window, cx);
                }
                still
            });
            still.unwrap_or(false)
        })
    }

    /// Starts the sign-in again with another method, such as an API key instead of the browser.
    pub fn switch_method(&mut self, id: &str, method: String, window: &mut Window, cx: &mut Cx) {
        let (stopped, id) = (self.stop(id, window, cx), id.to_string());
        cx.spawn_in(window, async move |this, cx| {
            if stopped.await {
                let _ = this.update_in(cx, |setup, window, cx| {
                    setup.at(&id).method = Some(method);
                    setup.sign_in(&id, window, cx);
                });
            }
        })
        .detach();
    }

    /// Hands the sign-in to a terminal: stops the one on the page, which does not start again by itself.
    pub fn use_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        self.at(id).begun = true;
        let (stopped, id) = (self.stop(id, window, cx), id.to_string());
        cx.spawn_in(window, async move |this, cx| {
            if stopped.await {
                let _ = this.update_in(cx, |setup, window, cx| setup.open_terminal(&id, window, cx));
            }
        })
        .detach();
    }

    /// Signs the agent in with its own command in a terminal, and checks it again once that is closed.
    pub fn open_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        let Some(entry) = self.entries(cx).iter().find(|entry| entry.id == id) else { return };
        let (id, name, account) = (entry.id.clone(), entry.name.clone(), entry.default_account.clone());
        let command = host::blocking(
            {
                let id = id.clone();
                move |app| providers::provider_auth_command(app.state(), app.state(), app.state(), id, account, AuthAction::Login, None)
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let command = command.await;
            let _ = cx.update(|window, cx| match command {
                Ok(command) => {
                    let closed = move |_: bool, window: &mut Window, cx: &mut gpui_kit::App| {
                        let id = id.clone();
                        let _ = this.update(cx, |_, cx| cx.spawn_in(window, async move |this, cx| refresh(&this, &id, cx).await).detach());
                    };
                    crate::ui::terminal::sign_in(command, closed, window, cx);
                }
                Err(error) => {
                    toast_stack::show(Toast::error(format!("Could not open a terminal for {name}")).description(error), window, cx);
                }
            });
        })
        .detach();
    }

    /// Stops the agent's install or sign-in and closes it, which opens the next queued agent.
    pub fn cancel(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        self.queue.retain(|queued| queued != id);
        let run = self.at(id);
        run.preparations += 1;
        run.preparing = false;
        // Only an install this page started: the one it shows as running.
        if installing(run.install.as_ref()) {
            let id = id.to_string();
            let cancelled = host::blocking(
                {
                    let id = id.clone();
                    move |app| host_side::onboarding_install_cancel(app, id)
                },
                cx,
            );
            cx.spawn(async move |this, cx| {
                if let Some(state) = cancelled.await {
                    let _ = this.update(cx, |setup, cx| {
                        setup.at(&id).install = Some(state);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        self.stop(id, window, cx).detach();
        self.moved(window, cx);
    }

    /// The providers page, or an agent added there, may have changed any of them.
    pub fn reread(&mut self, cx: &mut Cx) {
        query::invalidate(PROVIDERS, cx);
        query::invalidate("provider-status/", cx);
    }
}

type This = WeakEntity<Setup>;

/// The agent's step once `moved` holds for it; None when Set up was stopped or nothing moved in time.
async fn wait_for(this: &This, id: &str, turn: usize, within: Option<Duration>, moved: impl Fn(SetupStep) -> bool, cx: &mut AsyncWindowContext) -> Option<SetupStep> {
    let mut waited = Duration::ZERO;
    loop {
        let (goes_on, step) = this.update(cx, |setup, cx| (setup.at(id).preparations == turn, setup.agent(id, cx).map(|agent| agent.step()))).ok()?;
        if !goes_on || within.is_some_and(|within| waited >= within) {
            return None;
        }
        if let Some(step) = step.filter(|step| moved(*step)) {
            return Some(step);
        }
        cx.background_executor().timer(LOOK).await;
        waited += LOOK;
    }
}

/// Turns the agent on and installs it. Each pass takes one step; a step the status does not move past in time ends it.
async fn prepare(this: &This, id: &str, turn: usize, cx: &mut AsyncWindowContext) {
    let mut next = wait_for(this, id, turn, None, |step| step != SetupStep::Wait, cx).await;
    for _ in 0..4 {
        let Some(step) = next else { return };
        let done = match step {
            SetupStep::TurnOn => turn_on(this, id, cx).await,
            SetupStep::Install => install(this, id, turn, cx).await,
            _ => return,
        };
        if !done {
            return;
        }
        // The first status after a step can still be the old one, so wait for the step to change.
        next = wait_for(this, id, turn, Some(STEP_SETTLE), |moved| moved != SetupStep::Wait && moved != step, cx).await;
    }
}

async fn turn_on(this: &This, id: &str, cx: &mut AsyncWindowContext) -> bool {
    let change = ProviderChange::Enable { id: id.into(), enabled: true };
    let Ok(changed) = cx.update(|_, cx| host::blocking(move |app| providers::provider_change(app.state(), app.state(), change), cx)) else { return false };
    let changed = changed.await;
    let id = id.to_string();
    let on = this.update_in(cx, |setup, window, cx| match changed {
        Ok(view) => {
            query::set(PROVIDERS, view, cx);
            cx.spawn_in(window, async move |this, cx| refresh(&this, &id, cx).await).detach();
            true
        }
        Err(error) => {
            let name = setup.agent(&id, cx).map_or(id, |agent| agent.entry.name);
            toast_stack::show(Toast::error(format!("Could not turn on {name}")).description(error), window, cx);
            false
        }
    });
    on.unwrap_or(false)
}

async fn install(this: &This, id: &str, turn: usize, cx: &mut AsyncWindowContext) -> bool {
    let started = this.update(cx, |setup, cx| {
        let run = setup.at(id);
        (run.install, run.install_error) = (None, None);
        cx.notify();
        let id = id.to_string();
        host::blocking(move |app| host_side::onboarding_install_start(app, id), cx)
    });
    let Ok(started) = started else { return false };
    let mut state = match started.await {
        Ok(state) => state,
        Err(error) => {
            let _ = this.update(cx, |setup, cx| {
                let run = setup.at(id);
                if run.preparations == turn {
                    run.install_error = Some(error);
                }
                cx.notify();
            });
            return false;
        }
    };
    let mut began = false;
    loop {
        let shown = this.update(cx, |setup, cx| {
            let run = setup.at(id);
            let goes_on = run.preparations == turn;
            if goes_on {
                run.install = Some(state.clone());
                cx.notify();
            }
            goes_on
        });
        if !shown.unwrap_or(false) {
            // Cancel, or the page that closed, stops what this start began once it answers.
            if !began && installing(Some(&state)) {
                let id = id.to_string();
                let _ = cx.update(|_, cx| host::blocking(move |app| host_side::onboarding_install_cancel(app, id), cx)).map(Task::detach);
            }
            return false;
        }
        began = true;
        if !installing(Some(&state)) {
            break;
        }
        cx.background_executor().timer(POLL).await;
        let asked = id.to_string();
        let Ok(next) = cx.update(|_, cx| host::blocking(move |app| host_side::onboarding_install_state(app, asked), cx)) else { return false };
        let Some(next) = next.await else { break };
        state = next;
    }
    if state.phase != InstallPhase::Succeeded {
        return false;
    }
    // A finished install leaves the row to the agent's status; a failed one keeps its message and output.
    let _ = this.update(cx, |setup, _| setup.at(id).install = None);
    refresh(this, id, cx).await;
    true
}

/// Reads the agent's catalog entry and checks it again: after an install, a sign-in or a terminal.
async fn refresh(this: &This, id: &str, cx: &mut AsyncWindowContext) {
    let Ok(view) = cx.update(|_, cx| host::blocking(|app| providers::providers_view(app.state()), cx)) else { return };
    let view = view.await;
    let entry = view.providers.iter().find(|entry| entry.id == id && entry.enabled && entry.path.is_some()).cloned();
    let checked = this.update(cx, |_, cx| {
        query::set(PROVIDERS, view, cx);
        entry.map(|entry| {
            let key = status_key(&entry);
            (key, host::call(move |app| providers::provider_status(app, entry.id, entry.default_account, true, false), cx))
        })
    });
    let Ok(Some((key, checked))) = checked else { return };
    let checked = checked.await;
    let _ = this.update(cx, |_, cx| match checked {
        Ok(status) => query::set(&key, status, cx),
        // Asked for again, the check says itself what is wrong.
        Err(_) => query::invalidate(&key, cx),
    });
}

/// The ids of the first-class agents Set up has something to do for, in their order.
pub fn to_set_up(groups: &Groups) -> Vec<String> {
    groups.first_class.iter().filter(|agent| agent.step() != SetupStep::Done).map(|agent| agent.id().to_string()).collect()
}

/// Whether every one of `ids` is queued.
pub fn all_queued(setup: &Entity<Setup>, ids: &[String], cx: &gpui_kit::App) -> bool {
    let queue: HashSet<&String> = setup.read(cx).queue.iter().collect();
    ids.iter().all(|id| queue.contains(id))
}
