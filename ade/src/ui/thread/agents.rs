//! The subagents of a transcript, as the panel of subagents and the card of thread details list them, and how fast its
//! last turn was (`thread-details-source.ts`, and the counting of `side-chat-list.tsx`).

use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::Value;

use super::rows::{Body, Call, Row, calls_of};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub seconds: f64,
    pub output: u64,
    pub cached: u64,
    /// New input, cache reads and cache writes.
    pub read: u64,
}

/// The last ended turn that reported its tokens.
pub fn last_pace(rows: &[Rc<Row>]) -> Option<Pace> {
    rows.iter().rev().find_map(|row| {
        let footer = row.footer()?;
        let ended = footer.ended.as_ref()?;
        let tokens = ended.tokens.as_ref()?;
        let elapsed = footer.timing.map_or_else(|| ended.at.saturating_sub(footer.started), |timing| timing.elapsed);
        let read = tokens.total.saturating_sub(tokens.output).max(tokens.input + tokens.cached);
        Some(Pace { seconds: elapsed as f64 / 1000., output: tokens.output, cached: tokens.cached, read })
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Queued,
    Running,
    Completed,
    Failed,
    #[default]
    Stopped,
}

impl Status {
    fn of(text: &str) -> Status {
        match text {
            "queued" => Status::Queued,
            "running" => Status::Running,
            "completed" => Status::Completed,
            "failed" => Status::Failed,
            _ => Status::Stopped,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Stopped => "stopped",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "Queued",
            Status::Running => "Running",
            Status::Completed => "Completed",
            Status::Failed => "Failed",
            Status::Stopped => "Stopped",
        }
    }
}

/// A subagent the agent started itself, as its call says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub call: String,
    pub title: String,
    pub status: Status,
    pub started: Option<u64>,
    pub ended: Option<u64>,
    pub model: Option<String>,
    /// What it does now, or its last step.
    pub step: Option<String>,
    pub steps: u64,
    /// The start of its answer.
    pub result: Option<String>,
    /// The title of its phase in a workflow.
    pub phase: Option<String>,
    /// The command `agent` stops it by.
    pub stop: Option<String>,
    /// The agents of a workflow, or of a call that started several.
    pub members: Vec<Agent>,
    /// The subagents it started itself.
    pub children: Vec<Agent>,
}

impl Agent {
    /// It and the ones under it.
    pub fn flat(&self) -> Vec<&Agent> {
        std::iter::once(self).chain(self.children.iter().flat_map(Agent::flat)).collect()
    }

    /// It or one it started runs.
    pub fn active(&self) -> bool {
        self.status == Status::Running || self.children.iter().any(Agent::active)
    }

    /// The calls down to `call`, None when it is not under this one. A member's call is `<call>/<agent>`.
    pub fn path_to(&self, call: &str) -> Option<Vec<String>> {
        if self.call == call {
            return Some(vec![self.call.clone()]);
        }
        let under = self.members.iter().chain(&self.children).find_map(|agent| agent.path_to(call))?;
        Some(std::iter::once(self.call.clone()).chain(under).collect())
    }
}

/// The subagents of a transcript in its order, each under the one that started it. One left open by a turn that ended
/// was stopped with it, unless it reports on its own.
pub fn agents(rows: &[Rc<Row>]) -> Vec<Agent> {
    let open = rows.iter().rev().find_map(|row| row.footer()).filter(|footer| footer.ended.is_none()).map_or(usize::MAX, |footer| footer.start);
    let mut found: Vec<(Agent, Option<usize>)> = Vec::new();
    let mut by_call: BTreeMap<String, usize> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        for call in calls_of(row) {
            let steps = match &row.body {
                Body::Subagent { call: own, steps } if own.id == call.id => steps.as_slice(),
                _ if call.group.is_some() => &[],
                _ => continue,
            };
            let parent = call.parent.as_ref().and_then(|parent| by_call.get(parent)).copied();
            by_call.insert(call.id.clone(), found.len());
            found.push((agent_of(call, steps, index >= open), parent));
        }
    }
    // A child comes after its parent, so that from the last to the first each is whole when it is put in its place.
    let mut roots = Vec::new();
    while let Some((agent, parent)) = found.pop() {
        match parent {
            Some(parent) => found[parent].0.children.insert(0, agent),
            None => roots.push(agent),
        }
    }
    roots.reverse();
    roots
}

fn agent_of(call: &Call, steps: &[Rc<Call>], open: bool) -> Agent {
    let some = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
    let named = |text: &str| some(text).unwrap_or_else(|| "Subagent".into());
    let status = match call.status.as_str() {
        "completed" | "failed" => Status::of(&call.status),
        _ if open => Status::Running,
        _ => Status::Stopped,
    };
    let mut agent = Agent {
        call: call.id.clone(),
        title: named(&call.title),
        status,
        started: call.started,
        ended: call.ended,
        model: call.input.get("model").and_then(Value::as_str).map(str::to_string),
        step: steps.last().map(|step| step.title.clone()),
        steps: steps.len() as u64,
        ..Agent::default()
    };
    let Some(group) = &call.group else { return agent };
    if !group.name.is_empty() {
        agent.title = group.name.clone();
    }
    agent.status = Status::of(&group.status);
    agent.ended = group.ended;
    if !group.task.is_empty() {
        agent.stop = Some(format!("{} {}", if group.name.is_empty() { "/tasks stop agent" } else { "/workflows stop" }, group.task));
    }
    let mut members: Vec<Agent> = group
        .agents
        .iter()
        .map(|member| {
            let left = matches!(member.status.as_str(), "running" | "queued") && group.status != "running";
            Agent {
                call: format!("{}/{}", call.id, member.id),
                title: named(&member.label),
                status: if left { Status::Stopped } else { Status::of(&member.status) },
                started: member.started,
                ended: member.ended,
                model: some(&member.model),
                steps: member.steps,
                result: some(&member.result),
                phase: group.phases.iter().find(|phase| Some(phase.index) == member.phase).map(|phase| phase.title.clone()),
                ..Agent::default()
            }
        })
        .collect();
    // A call for one plain agent is that agent.
    if group.name.is_empty() && members.len() == 1 {
        return Agent { call: agent.call, stop: agent.stop, ..members.remove(0) };
    }
    agent.members = members;
    agent
}

/// Members by phase, in the order the phases first come.
pub fn phases_of(members: &[Agent]) -> Vec<(&str, Vec<&Agent>)> {
    let mut phases: Vec<(&str, Vec<&Agent>)> = Vec::new();
    for member in members {
        let phase = member.phase.as_deref().unwrap_or_default();
        match phases.iter_mut().find(|(title, _)| *title == phase) {
            Some((_, of)) => of.push(member),
            None => phases.push((phase, vec![member])),
        }
    }
    phases
}

/// "2/5": how many of them completed.
pub fn done_of<'a>(members: impl IntoIterator<Item = &'a Agent>) -> String {
    let (mut done, mut all) = (0, 0);
    for member in members {
        all += 1;
        done += usize::from(member.status == Status::Completed);
    }
    format!("{done}/{all}")
}

/// Whole seconds under a minute, whole minutes under an hour.
pub fn compact_time(ms: u64) -> String {
    let (hours, minutes) = (ms / 3_600_000, ms % 3_600_000 / 60_000);
    match ms {
        0..60_000 => format!("{}s", ms / 1000),
        60_000..3_600_000 => format!("{minutes}m"),
        _ if minutes == 0 => format!("{hours}h"),
        _ => format!("{hours}h {minutes}m"),
    }
}
