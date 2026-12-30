//! "Update everything" (T3 Code's UpdateEverythingDialog): what each computer would get, which are left out and why, and
//! the order the updates run in (`update-everything.ts`). A computer's updates run one after another, its provider CLIs
//! first; computers run side by side, and a failure on one stops no other. This app's download runs beside them, and its
//! restart waits for all of them: the restart ends the window that shows the rest.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use ade_host::environments::{HostKind, HostView, Listener};
use ade_host::updates::{CliCheck, Status, UpdateState};
use gpui_kit::{App, SharedString, Task};

use crate::ui::providers::maintenance::Release;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    App,
    Cli,
    Provider,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    /// The environment's id; `local` is this computer.
    pub machine: String,
    pub name: SharedString,
    pub from: String,
    /// None when only the update itself learns the version: that release cannot say it in advance.
    pub to: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub label: SharedString,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub label: SharedString,
    pub reason: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub machines: Vec<Machine>,
    pub skipped: Vec<Skipped>,
}

/// What each part said when it was asked, or why it could not.
pub struct Findings {
    pub app: Result<UpdateState, String>,
    pub cli: Result<CliCheck, String>,
    pub providers: Result<Vec<Release>, String>,
    /// With None for a computer that answered over its route, else why it was not asked or did not answer.
    pub hosts: Vec<(HostView, Option<String>)>,
    /// Why computers may be missing from `hosts`.
    pub notices: Vec<String>,
}

/// `tr` of the window's language.
pub type Translate<'a> = &'a dyn Fn(&str) -> SharedString;

const LOCAL: &str = "local";
pub const APP_ITEM: &str = "app";

/// Whether to ask `host`: one Tailscale merely lists, with no route to it and no agent that answers, is not the user's to
/// update yet.
pub fn is_asked(host: &HostView) -> bool {
    !host.discovered || host.route.is_some() || matches!(host.listener, Listener::Up { .. })
}

/// Whether nothing leads to `host` now: a route of its own reaches it without Tailscale.
pub fn is_out_of_reach(host: &HostView) -> bool {
    host.kind == HostKind::Tailnet && !host.online && host.route.is_none()
}

pub fn plan(found: Findings, t: Translate) -> Plan {
    let mut skipped = Vec::new();
    let mut skip = |label: SharedString, reason: String| skipped.push(Skipped { label, reason: reason.into() });
    let mut local = Vec::new();
    let mut add = |id: String, kind, name: SharedString, from: String, to| local.push(Item { id, kind, machine: LOCAL.into(), name, from, to });

    match found.providers {
        Err(reason) => skip(t("Provider CLIs"), reason),
        Ok(rows) => {
            for row in rows {
                if let Some(error) = row.error.as_ref().filter(|error| !error.is_empty()) {
                    skip(row.package.clone().into(), error.clone());
                } else if let Some(latest) = row.latest.as_ref().filter(|latest| !latest.is_empty() && !row.updated) {
                    add(format!("provider:{}", row.id), Kind::Provider, row.package.clone().into(), row.current.clone(), Some(latest.clone()));
                }
            }
        }
    }
    match found.cli {
        Err(reason) | Ok(CliCheck { message: Some(reason), .. }) => skip("Agent CLI".into(), reason),
        Ok(cli) if cli.latest.as_deref() != Some("") => add("cli".into(), Kind::Cli, "Agent CLI".into(), cli.current, cli.latest),
        Ok(_) => {}
    }
    match found.app {
        Err(reason) => skip(t("This app"), reason),
        Ok(app) => {
            let offers = matches!(app.status, Status::Available | Status::Downloading | Status::Verifying | Status::Downloaded);
            if let Some(version) = app.downloaded_version.or(app.available_version).filter(|_| offers) {
                add(APP_ITEM.into(), Kind::App, t("This app"), app.current_version, Some(version));
            } else if let Some(message) = app.message.filter(|_| matches!(app.status, Status::Disabled | Status::Error)) {
                skip(t("This app"), message);
            }
        }
    }
    for reason in found.notices {
        skip(t("Other computers"), reason);
    }

    let mut machines = Vec::new();
    if !local.is_empty() {
        machines.push(Machine { id: LOCAL.into(), label: t("This computer"), items: local });
    }
    // A check can learn that two entries are one computer. It counts once, by the entry that answered.
    let answered: HashSet<String> = found.hosts.iter().filter(|(_, problem)| problem.is_none()).map(|(host, _)| host.id.clone()).collect();
    let mut listed = HashSet::new();
    for (host, problem) in found.hosts {
        if listed.contains(&host.id) || (problem.is_some() && answered.contains(&host.id)) {
            continue;
        }
        listed.insert(host.id.clone());
        let label = SharedString::from(host.label);
        let facts = host.facts.unwrap_or_default();
        if let Some(problem) = problem {
            skip(label, problem);
        } else if facts.agent.is_empty() {
            skip(label, t("Agent is not installed there.").into());
        } else if let Some(problem) = facts.update_problem.filter(|problem| !problem.is_empty()) {
            skip(label, problem);
        } else if facts.latest.as_deref() != Some("") {
            let from = facts.agent.strip_prefix("agent ").unwrap_or(&facts.agent).to_string();
            let item = Item { id: format!("agent:{}", host.id), kind: Kind::Agent, machine: host.id.clone(), name: "Agent CLI".into(), from, to: facts.latest };
            machines.push(Machine { id: host.id, label, items: vec![item] });
        }
    }
    Plan { machines, skipped }
}

impl Plan {
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.machines.iter().flat_map(|machine| &machine.items)
    }
}

/// What Update does beyond the versions the plan lists, for the user to know before choosing it.
pub fn effects(plan: &Plan, t: Translate) -> Vec<SharedString> {
    let has = |kind| plan.items().any(|item| item.kind == kind);
    let mut said = Vec::new();
    if has(Kind::Provider) {
        said.push(t("Provider CLIs are global npm installs. Their packages may run installation scripts with your account’s permissions."));
    }
    if has(Kind::Cli) || has(Kind::Agent) {
        said.push(t("Where the Agent CLI is updated, its listener restarts: terminals and windows attached through it reconnect once. Sessions keep running."));
    }
    said
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    /// With what it says now.
    Running(SharedString),
    Done(SharedString),
    Failed(SharedString),
}

pub type Progresses = BTreeMap<String, Progress>;

/// Says what a running update does now.
pub type Said = Rc<dyn Fn(SharedString, &mut App)>;
/// Updates one item: what it did, or why it did not.
pub type Update = Rc<dyn Fn(&Item, Said, &mut App) -> Task<Result<String, String>>>;
/// Gets every change.
pub type Heard = Rc<dyn Fn(&str, Progress, &mut App)>;

/// Runs the items `only` names, or all, and is done once each has ended.
pub fn run(plan: &Plan, only: Option<&BTreeSet<String>>, update: Update, heard: Heard, cx: &mut App) -> Task<()> {
    let mut lanes: Vec<(String, Vec<Item>)> = Vec::new();
    for item in plan.items().filter(|item| only.is_none_or(|only| only.contains(&item.id))) {
        heard(&item.id, Progress::Waiting, cx);
        let lane = if item.kind == Kind::App { APP_ITEM.into() } else { format!("machine:{}", item.machine) };
        match lanes.iter_mut().find(|(name, _)| *name == lane) {
            Some((_, items)) => items.push(item.clone()),
            None => lanes.push((lane, vec![item.clone()])),
        }
    }
    let running: Vec<Task<()>> = lanes
        .into_iter()
        .map(|(_, items)| {
            let (update, heard) = (update.clone(), heard.clone());
            cx.spawn(async move |cx| {
                for item in items {
                    let done = cx.update(|cx| {
                        heard(&item.id, Progress::Running(SharedString::default()), cx);
                        let (id, says) = (item.id.clone(), heard.clone());
                        update(&item, Rc::new(move |said, cx| says(&id, Progress::Running(said), cx)), cx)
                    });
                    let end = match done.await {
                        Ok(detail) => Progress::Done(detail.into()),
                        Err(error) => Progress::Failed(error.into()),
                    };
                    cx.update(|cx| heard(&item.id, end, cx));
                }
            })
        })
        .collect();
    cx.spawn(async move |_| {
        for lane in running {
            lane.await;
        }
    })
}

/// How far a run is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// The computers all of whose updates are done.
    pub done: usize,
    pub total: usize,
    pub failed: BTreeSet<String>,
    /// The app's download is in place, so a restart installs it.
    pub restart: bool,
}

pub fn tally(plan: &Plan, progress: &Progresses) -> Tally {
    let done = |item: &Item| matches!(progress.get(&item.id), Some(Progress::Done(_)));
    Tally {
        done: plan.machines.iter().filter(|machine| machine.items.iter().all(done)).count(),
        total: plan.machines.len(),
        failed: plan.items().filter(|item| matches!(progress.get(&item.id), Some(Progress::Failed(_)))).map(|item| item.id.clone()).collect(),
        restart: plan.items().any(|item| item.kind == Kind::App && done(item)),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_computers_updates_follow_each_other_and_a_failure_stops_no_other(cx: &mut TestAppContext) {
        let item = |id: &str, machine: &str, kind| Item { id: id.into(), kind, machine: machine.into(), name: id.to_string().into(), from: "1".into(), to: Some("2".into()) };
        let machine = |id: &str, items| Machine { id: id.into(), label: id.to_string().into(), items };
        let made = Plan {
            machines: vec![
                machine("local", vec![item("codex", "local", Kind::Provider), item("cli", "local", Kind::Cli), item("app", "local", Kind::App)]),
                machine("studio", vec![item("agent:studio", "studio", Kind::Agent)]),
                machine("mini", vec![item("agent:mini", "mini", Kind::Agent)]),
            ],
            skipped: Vec::new(),
        };
        let log: Rc<RefCell<Vec<String>>> = Rc::default();
        let ends: Rc<RefCell<BTreeMap<String, async_channel::Sender<Result<String, String>>>>> = Rc::default();
        let progress: Rc<RefCell<Progresses>> = Rc::default();
        let (logs, sends) = (log.clone(), ends.clone());
        let update: Update = Rc::new(move |item, said, cx| {
            logs.borrow_mut().push(item.id.clone());
            said("half".into(), cx);
            let (send, end) = async_channel::bounded(1);
            sends.borrow_mut().insert(item.id.clone(), send);
            cx.spawn(async move |_| end.recv().await.unwrap())
        });
        let shown = progress.clone();
        let heard: Heard = Rc::new(move |id, next, _| {
            shown.borrow_mut().insert(id.into(), next);
        });
        let end = |id: &str, how: Result<&str, &str>, cx: &mut TestAppContext| {
            ends.borrow()[id].try_send(how.map(Into::into).map_err(Into::into)).unwrap();
            cx.run_until_parked();
        };
        let ended: Rc<RefCell<usize>> = Rc::default();
        let start = |only: Option<&BTreeSet<String>>, cx: &mut TestAppContext| {
            let (running, ended) = (cx.update(|cx| run(&made, only, update.clone(), heard.clone(), cx)), ended.clone());
            cx.update(|cx| {
                cx.spawn(async move |_| {
                    running.await;
                    *ended.borrow_mut() += 1;
                })
            })
            .detach();
        };
        start(None, cx);
        cx.run_until_parked();
        log.borrow_mut().sort();
        assert_eq!(*log.borrow(), ["agent:mini", "agent:studio", "app", "codex"]);
        assert_eq!((&progress.borrow()["cli"], &progress.borrow()["app"]), (&Progress::Waiting, &Progress::Running("half".into())));
        end("agent:studio", Err("no space there"), cx);
        end("app", Ok("ok"), cx);
        assert_eq!(tally(&made, &progress.borrow()), Tally { done: 0, total: 3, failed: ["agent:studio".to_string()].into(), restart: true });
        end("codex", Err("no space there"), cx);
        assert_eq!(log.borrow().last().unwrap(), "cli", "the CLI's update does not depend on a provider's");
        end("cli", Ok("ok"), cx);
        end("agent:mini", Ok("ok"), cx);
        assert_eq!(*ended.borrow(), 1);
        let failed = tally(&made, &progress.borrow()).failed;
        assert_eq!(failed, ["agent:studio".to_string(), "codex".to_string()].into());

        // A retry runs only what failed.
        log.borrow_mut().clear();
        start(Some(&failed), cx);
        cx.run_until_parked();
        for id in &failed {
            end(id, Ok("ok"), cx);
        }
        assert_eq!(*ended.borrow(), 2);
        assert_eq!(log.borrow().len(), 2);
        assert_eq!(tally(&made, &progress.borrow()), Tally { done: 3, total: 3, failed: BTreeSet::new(), restart: true });
    }
}
