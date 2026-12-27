//! "Update everything" (T3 Code's UpdateEverythingDialog): what each computer would get, which are left out and why, and
//! the order the updates run in (`update-everything.ts`). A computer's updates run one after another, its provider CLIs
//! first; computers run side by side, and a failure on one stops no other. This app's download runs beside them, and its
//! restart waits for all of them: the restart ends the window that shows the rest.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use ade_host::environments::{EnvironmentsView, HostKind, HostView, Listener};
use ade_host::updates::{CliCheck, Status, UpdateState};
use gpui_kit::{App, SharedString, Task};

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

/// A provider CLI as `provider_maintenance` reports it.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct ProviderRelease {
    pub id: String,
    pub package: String,
    pub current: String,
    pub latest: Option<String>,
    pub updated: Option<bool>,
    pub error: Option<String>,
}

impl ProviderRelease {
    fn offers(&self) -> Option<&String> {
        self.latest.as_ref().filter(|latest| !latest.is_empty() && self.updated != Some(true))
    }

    fn problem(&self) -> Option<&String> {
        self.error.as_ref().filter(|error| !error.is_empty())
    }
}

/// What each part said when it was asked, or why it could not.
pub struct Findings {
    pub app: Result<UpdateState, String>,
    pub cli: Result<CliCheck, String>,
    pub providers: Result<Vec<ProviderRelease>, String>,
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

/// An answer older than this says nothing: a computer in use looks for a newer release itself once a day.
const ANSWER_LASTS: u64 = 24 * 60 * 60 * 1000;

/// Whether an answer already here, of a computer or of a provider check, names an update. Asks nothing.
pub fn known_elsewhere(view: Option<&EnvironmentsView>, providers: Option<&[ProviderRelease]>, now: u64) -> bool {
    providers.is_some_and(|rows| rows.iter().any(|row| row.offers().is_some() && row.problem().is_none()))
        || view.is_some_and(|view| {
            let facts = view.hosts.iter().filter_map(|host| host.facts.as_ref());
            facts.into_iter().any(|facts| !facts.agent.is_empty() && facts.latest.as_ref().is_some_and(|latest| !latest.is_empty()) && now.saturating_sub(facts.checked) < ANSWER_LASTS)
        })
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
                if let Some(error) = row.problem() {
                    skip(row.package.clone().into(), error.clone());
                } else if let Some(latest) = row.offers() {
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

    use ade_host::environments::{Facts, Route};
    use gpui_kit::TestAppContext;

    use super::super::tests::at;
    use super::*;

    fn english(source: &str) -> SharedString {
        source.to_string().into()
    }

    fn host(id: &str, agent: &str, latest: Option<&str>) -> HostView {
        HostView {
            id: id.into(),
            name: Some(id.into()),
            label: id.into(),
            icon: String::new(),
            kind: HostKind::Tailnet,
            online: true,
            saved: true,
            discovered: false,
            is_default: false,
            listener: Listener::Unknown,
            route: None,
            weight: 50,
            often_offline: false,
            facts: Some(Facts { agent: agent.into(), latest: latest.map(Into::into), checked: 1000, ..Facts::default() }),
        }
    }

    fn cli(latest: Option<&str>, message: Option<&str>) -> Result<CliCheck, String> {
        Ok(CliCheck { current: "0.1.1".into(), latest: latest.map(Into::into), message: message.map(Into::into) })
    }

    fn nothing() -> Findings {
        Findings { app: Ok(app(Status::UpToDate, None)), cli: cli(Some(""), None), providers: Ok(Vec::new()), hosts: Vec::new(), notices: Vec::new() }
    }

    fn app(status: Status, available: Option<&str>) -> UpdateState {
        UpdateState { current_version: "0.1.1".into(), available_version: available.map(Into::into), ..at(status) }
    }

    fn codex() -> ProviderRelease {
        ProviderRelease { id: "codex".into(), package: "@openai/codex".into(), current: "1.0.0".into(), latest: Some("1.1.0".into()), ..ProviderRelease::default() }
    }

    fn rows(plan: &Plan) -> Vec<String> {
        plan.machines.iter().flat_map(|machine| machine.items.iter().map(move |item| format!("{}: {} {} {}", machine.id, item.name, item.from, item.to.as_deref().unwrap_or("-")))).collect()
    }

    fn left_out(plan: &Plan) -> Vec<(&str, &str)> {
        plan.skipped.iter().map(|skipped| (skipped.label.as_ref(), skipped.reason.as_ref())).collect()
    }

    #[test]
    fn the_plan_is_empty_when_every_part_has_the_newest() {
        let hosts = vec![(host("studio", "agent 0.1.1", Some("")), None)];
        assert_eq!(plan(Findings { hosts, ..nothing() }, &english), Plan::default());
    }

    #[test]
    fn the_plan_lists_providers_the_cli_and_the_app_then_the_other_computers() {
        let qwen = ProviderRelease { id: "qwen".into(), latest: None, ..codex() };
        let made = plan(
            Findings {
                app: Ok(app(Status::Available, Some("0.2.0"))),
                cli: cli(Some("0.2.0"), None),
                providers: Ok(vec![codex(), qwen]),
                // An older release there cannot say what it would install.
                hosts: vec![(host("studio", "agent 0.1.1", Some("0.2.0")), None), (host("mini", "agent 0.1.0", None), None)],
                notices: Vec::new(),
            },
            &english,
        );
        assert_eq!(rows(&made), ["local: @openai/codex 1.0.0 1.1.0", "local: Agent CLI 0.1.1 0.2.0", "local: This app 0.1.1 0.2.0", "studio: Agent CLI 0.1.1 0.2.0", "mini: Agent CLI 0.1.0 -"]);
    }

    #[test]
    fn the_plan_names_what_it_leaves_out_and_why() {
        let mut stuck = host("studio", "agent 0.1.1", None);
        stuck.facts.as_mut().unwrap().update_problem = Some("Only release builds update themselves.".into());
        let made = plan(
            Findings {
                app: Ok(UpdateState { message: Some("A developer's build does not update itself.".into()), ..app(Status::Disabled, None) }),
                cli: cli(None, Some("Managed by your organization.")),
                providers: Err("Provider update checks are off.".into()),
                hosts: vec![(host("laptop", "", None), Some("Not connected.".into())), (host("fresh", "", None), None), (stuck, None)],
                notices: vec!["environments.json is broken.".into()],
            },
            &english,
        );
        assert!(made.machines.is_empty());
        assert_eq!(
            left_out(&made),
            [
                ("Provider CLIs", "Provider update checks are off."),
                ("Agent CLI", "Managed by your organization."),
                ("This app", "A developer's build does not update itself."),
                ("Other computers", "environments.json is broken."),
                ("laptop", "Not connected."),
                ("fresh", "Agent is not installed there."),
                ("studio", "Only release builds update themselves."),
            ]
        );
    }

    #[test]
    fn a_computer_listed_twice_is_updated_once_by_the_entry_that_answered() {
        let studio = || host("studio", "agent 0.1.1", Some("0.2.0"));
        let hosts = vec![(studio(), Some("ssh could not connect to studio.".into())), (studio(), None), (studio(), None)];
        let made = plan(Findings { hosts, ..nothing() }, &english);
        assert_eq!((rows(&made).len(), made.skipped.len()), (1, 0));
    }

    #[test]
    fn what_update_does_beyond_the_versions_is_said_only_where_it_applies() {
        let said = |found: Findings| effects(&plan(found, &english), &english).join("\n");
        assert_eq!(said(Findings { app: Ok(app(Status::Available, Some("0.2.0"))), ..nothing() }), "");
        let providers = said(Findings { providers: Ok(vec![codex()]), ..nothing() });
        assert!(providers.contains("installation scripts with your account’s permissions") && !providers.contains("listener"));
        assert!(said(Findings { hosts: vec![(host("studio", "agent 0.1.1", Some("0.2.0")), None)], ..nothing() }).contains("its listener restarts"));
        assert!(said(Findings { cli: cli(Some("0.2.0"), None), ..nothing() }).contains("its listener restarts"));
    }

    #[test]
    fn a_computer_is_asked_when_it_is_the_users_and_something_leads_to_it() {
        let route = Some(Route::Ssh { target: "box".into() });
        let listed = || HostView { discovered: true, ..host("a", "", None) };
        assert!(!is_asked(&listed()));
        assert!(!is_asked(&HostView { listener: Listener::Down { reason: "refused".into() }, ..listed() }));
        assert!(is_asked(&HostView { discovered: false, ..listed() }));
        assert!(is_asked(&HostView { route: route.clone(), ..listed() }));
        assert!(is_asked(&HostView { listener: Listener::Up { sessions: 0, busy: 0 }, ..listed() }));
        let offline = || HostView { online: false, ..host("a", "", None) };
        assert!(is_out_of_reach(&offline()));
        assert!(!is_out_of_reach(&HostView { route, ..offline() }));
        assert!(!is_out_of_reach(&HostView { kind: HostKind::Ssh, ..offline() }));
    }

    #[test]
    fn the_sidebar_knows_of_provider_updates_that_are_not_done() {
        assert!(!known_elsewhere(None, None, 0));
        assert!(known_elsewhere(None, Some(&[codex()]), 0));
        let done = ProviderRelease { updated: Some(true), ..codex() };
        let failed = ProviderRelease { error: Some("no npm".into()), ..codex() };
        assert!(!known_elsewhere(None, Some(&[done, failed]), 0));
    }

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
            cx.update(|cx| cx.spawn(async move |_| {
                running.await;
                *ended.borrow_mut() += 1;
            })).detach();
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
