//! GitHub stacks (T3-128): pull requests whose base is the head of the one under them. Merge stack merges the picked
//! layer and every open one below it, bottom first; Rebase stack updates the remote branches bottom to top. Neither
//! touches the local checkout or force-pushes: a layer that is blocked or conflicts stops the run and is named.

use std::path::Path;
use std::time::{Duration, Instant};

use ade_core::forge;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::confirm::{ForgeConfirm, ask};
use super::run::{Cli, Program, WRITE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeStackAction {
    Merge,
    Rebase,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeStackLayer {
    pub number: u64,
    pub title: String,
    /// `merged`, `rebased`, `blocked`, or `waiting` for a layer the run did not reach.
    pub result: String,
    /// Why it is blocked.
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeStackOutcome {
    /// Every layer was merged or rebased.
    pub done: bool,
    pub confirm: Option<ForgeConfirm>,
    /// Bottom first.
    pub layers: Vec<ForgeStackLayer>,
    pub message: String,
}

const LAYER: &str = "number,title,state,isDraft,headRefName,baseRefName,headRefOid,mergeStateStatus,mergeable,reviewDecision,statusCheckRollup";

/// The layers a run covers, bottom first: for a merge the picked one and those below it, for a rebase the whole stack.
pub fn layers(open: &[Value], number: u64, action: ForgeStackAction) -> Vec<u64> {
    let stack = forge::stack(open, number);
    match action {
        ForgeStackAction::Rebase => stack,
        ForgeStackAction::Merge => stack.iter().position(|layer| *layer == number).map(|at| stack[..=at].to_vec()).unwrap_or_else(|| vec![number]),
    }
}

/// Why layer `number` cannot merge at commit `head`, the one the person confirmed. GitHub works that out anew after each
/// change of the base and says UNKNOWN until then.
fn check(cli: &Cli, dir: &Path, number: &str, head: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let now = loop {
        let now = cli.json(Program::Gh, dir, &["pr", "view", number, "--json", LAYER])?;
        if now["mergeStateStatus"] != "UNKNOWN" || Instant::now() > deadline {
            break now;
        }
        std::thread::sleep(Duration::from_secs(2));
    };
    if now["headRefOid"] != head {
        return Err("new commits were pushed since you confirmed.".to_string());
    }
    forge::blocked_reason(&now).map_or(Ok(()), Err)
}

pub fn run(cli: &Cli, dir: &Path, number: u64, action: ForgeStackAction, method: &str, confirm: Option<&str>) -> Result<ForgeStackOutcome, String> {
    if !["squash", "merge", "rebase"].contains(&method) {
        return Err(format!("No merge method {method}"));
    }
    let open = cli.json(Program::Gh, dir, &["pr", "list", "--state", "open", "--limit", "100", "--json", LAYER])?;
    let open = open.as_array().cloned().unwrap_or_default();
    let order = layers(&open, number, action);
    let of = |n: u64| open.iter().find(|pr| pr["number"].as_u64() == Some(n)).cloned().unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let mut outcome = ForgeStackOutcome {
        layers: order.iter().map(|n| ForgeStackLayer { number: *n, title: text(&of(*n)["title"]), result: "waiting".to_string(), detail: String::new() }).collect(),
        ..ForgeStackOutcome::default()
    };
    if order.len() < 2 && action == ForgeStackAction::Rebase {
        return Err(format!("#{number} is not in a stack: no other open pull request builds on it or under it."));
    }
    let named = order.iter().map(|n| format!("#{n}")).collect::<Vec<_>>().join(", ");
    let heads: Vec<String> = order.iter().map(|n| text(&of(*n)["headRefOid"])).collect();
    let (verb, title, detail) = match action {
        ForgeStackAction::Merge => (
            "merge",
            format!("Merge {} pull request{}?", order.len(), if order.len() == 1 { "" } else { "s" }),
            format!("This merges {named}, bottom first, each by {method}. A blocked layer stops the run. It cannot be undone from Agent."),
        ),
        ForgeStackAction::Rebase => (
            "rebase",
            format!("Rebase {} branches?", order.len()),
            format!("This updates the remote branches of {named}, bottom first. It may rewrite their history and restart their checks. Your local checkout is not touched."),
        ),
    };
    let mut parts = vec!["stack", verb, method];
    let place = dir.to_string_lossy();
    parts.push(&place);
    parts.extend(heads.iter().map(String::as_str));
    if let Some(asked) = ask(confirm, &parts, title, detail) {
        outcome.confirm = asked.confirm;
        return Ok(outcome);
    }
    let _awake = ade_core::awake::hold().map_err(|error| eprintln!("ade: {error}"));
    let stopped = |mut outcome: ForgeStackOutcome, at: usize, why: String| {
        let finished: Vec<String> = outcome.layers.iter().filter(|layer| layer.result != "waiting").map(|layer| format!("#{}", layer.number)).collect();
        let before = match finished.len() {
            0 => format!("Nothing was {verb}d."),
            1 => format!("{} is already {verb}d and stays so.", finished[0]),
            _ => format!("{} are already {verb}d and stay so.", finished.join(", ")),
        };
        let n = order[at];
        outcome.message = format!("Stopped at #{n}: {why} {before} Nothing was force-pushed. Fix #{n}, then run it again.");
        outcome.layers[at].result = "blocked".to_string();
        outcome.layers[at].detail = why;
        Ok(outcome)
    };
    let ids: Vec<String> = order.iter().map(u64::to_string).collect();
    if action == ForgeStackAction::Merge {
        for (at, id) in ids.iter().enumerate() {
            if let Err(why) = check(cli, dir, id, &heads[at]) {
                return stopped(outcome, at, why);
            }
        }
    }
    // The branch the bottom layer merges into: each next layer is pointed at it once the one under it is merged.
    let trunk = text(&of(order[0])["baseRefName"]);
    let merge = |at: usize| {
        if at > 0 {
            // GitHub retargets a layer when the branch under it is deleted; naming the base here covers the case it is kept.
            cli.text(Program::Gh, dir, &["pr", "edit", &ids[at], &format!("--base={trunk}")], WRITE)?;
            check(cli, dir, &ids[at], &heads[at])?;
        }
        cli.text(Program::Gh, dir, &["pr", "merge", &ids[at], &format!("--{method}"), &format!("--match-head-commit={}", heads[at])], WRITE)
    };
    let rebase = |at: usize| {
        cli.text(Program::Gh, dir, &["pr", "update-branch", &ids[at], "--rebase"], WRITE)
            .map_err(|error| if error.to_lowercase().contains("conflict") { format!("it conflicts with {}.", text(&of(order[at])["baseRefName"])) } else { error })
    };
    for at in 0..order.len() {
        let done = match action {
            ForgeStackAction::Merge => merge(at),
            ForgeStackAction::Rebase => rebase(at),
        };
        if let Err(why) = done {
            return stopped(outcome, at, why);
        }
        outcome.layers[at].result = format!("{verb}d");
    }
    outcome.done = true;
    outcome.message = match action {
        ForgeStackAction::Merge => format!("Merged {named}."),
        ForgeStackAction::Rebase => format!("Rebased {named}. Their checks start again."),
    };
    Ok(outcome)
}
