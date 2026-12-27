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

#[cfg(test)]
mod tests {
    use ade_core::event::Record;
    use serde_json::json;

    use super::super::rows::Thread;
    use super::*;

    fn rows(events: Vec<Value>) -> Vec<Rc<Row>> {
        let records: Vec<Record> = events.into_iter().enumerate().map(|(seq, event)| serde_json::from_value(json!({"seq": seq, "at": (seq + 1) * 1000, "event": event})).unwrap()).collect();
        let mut thread = Thread::default();
        thread.apply(&records);
        thread.rows
    }

    fn call(id: &str, kind: &str, parent: &str) -> Value {
        json!({"type": "tool_call", "id": id, "title": id, "kind": kind, "status": "in_progress", "input": {}, "content": [], "parent": parent})
    }

    fn group(id: &str, status: &str, more: Value) -> Value {
        let mut event = json!({"type": "agents", "id": id, "name": "", "task": "", "status": status, "phases": [], "agents": []});
        event.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        event
    }

    fn member(id: &str, status: &str, phase: Option<u64>) -> Value {
        json!({"id": id, "label": format!("agent {id}"), "status": status, "phase": phase, "steps": 0})
    }

    #[test]
    fn the_pace_is_the_last_ended_turns_and_not_the_running_ones() {
        let tokens = json!({"input": 100, "output": 500, "cached": 800, "total": 1500});
        let mut events = vec![json!({"type": "turn_start"}), json!({"type": "turn_end", "stop_reason": "end_turn", "tokens": tokens})];
        let pace = Some(Pace { seconds: 1., output: 500, cached: 800, read: 1000 });
        assert_eq!(last_pace(&rows(events.clone())), pace);
        events.push(json!({"type": "turn_start"}));
        assert_eq!(last_pace(&rows(events)), pace);
    }

    #[test]
    fn an_agent_that_reports_no_tokens_has_no_pace() {
        assert_eq!(last_pace(&rows(vec![json!({"type": "turn_start"}), json!({"type": "turn_end", "stop_reason": "end_turn", "tokens": null})])), None);
    }

    #[test]
    fn a_subagent_an_older_turn_left_open_stopped_and_one_of_the_turn_that_runs_is_running() {
        let events = vec![
            json!({"type": "turn_start"}),
            call("old", "subagent", ""),
            json!({"type": "turn_end", "stop_reason": "end_turn", "tokens": null}),
            json!({"type": "turn_start"}),
            call("new", "subagent", ""),
            call("step", "read", "new"),
            call("done", "subagent", ""),
            json!({"type": "tool_update", "id": "done", "status": "completed"}),
        ];
        let found = agents(&rows(events));
        let of: Vec<_> = found.iter().map(|agent| (agent.call.as_str(), agent.status, agent.step.as_deref())).collect();
        assert_eq!(of, [("old", Status::Stopped, None), ("new", Status::Running, Some("step")), ("done", Status::Completed, None)]);
    }

    #[test]
    fn a_subagents_own_subagents_are_listed_under_it() {
        let events = vec![json!({"type": "turn_start"}), call("a", "subagent", ""), call("b", "subagent", "a"), call("c", "subagent", "b"), call("read", "read", "c"), call("d", "subagent", "")];
        let found = agents(&rows(events));
        let calls: Vec<Vec<&str>> = found.iter().map(|agent| agent.flat().iter().map(|agent| agent.call.as_str()).collect()).collect();
        assert_eq!(calls, [vec!["a", "b", "c"], vec!["d"]]);
        assert_eq!(found[0].children[0].children[0].step.as_deref(), Some("read"));
        assert_eq!(found[0].path_to("c").unwrap(), ["a", "b", "c"]);
        assert_eq!(found[1].path_to("c"), None);
    }

    #[test]
    fn a_workflow_outlives_its_call_and_turn_and_stops_with_the_agents_process() {
        let phases = json!([{"index": 0, "title": "Find"}, {"index": 1, "title": "Fix"}]);
        let mut events = vec![
            json!({"type": "turn_start"}),
            call("w", "other", ""),
            group("w", "running", json!({"name": "audit", "task": "wf-1", "phases": phases, "agents": [member("0", "running", Some(0))]})),
            json!({"type": "tool_update", "id": "w", "status": "completed"}),
            json!({"type": "turn_end", "stop_reason": "end_turn"}),
            group("w", "running", json!({"agents": [member("0", "completed", Some(0)), member("1", "running", Some(1))]})),
        ];
        let run = agents(&rows(events.clone())).remove(0);
        assert_eq!((run.title.as_str(), run.status, run.stop.as_deref()), ("audit", Status::Running, Some("/workflows stop wf-1")));
        let of: Vec<_> = run.members.iter().map(|member| (member.title.as_str(), member.status, member.phase.as_deref())).collect();
        assert_eq!(of, [("agent 0", Status::Completed, Some("Find")), ("agent 1", Status::Running, Some("Fix"))]);
        assert_eq!(phases_of(&run.members).iter().map(|(phase, of)| (*phase, done_of(of.iter().copied()))).collect::<Vec<_>>(), [("Find", "1/1".to_string()), ("Fix", "0/1".to_string())]);
        events.push(json!({"type": "started", "version": "1", "resumed": true}));
        let ended = agents(&rows(events)).remove(0);
        assert_eq!((ended.status, ended.members[0].status, ended.members[1].status), (Status::Stopped, Status::Completed, Status::Stopped));
    }

    #[test]
    fn a_call_for_one_plain_agent_is_that_agent() {
        let one = group("c", "running", json!({"task": "sa-1", "agents": [member("sa-1", "running", None)]}));
        let run = agents(&rows(vec![json!({"type": "turn_start"}), call("c", "other", ""), one])).remove(0);
        assert_eq!((run.call.as_str(), run.title.as_str(), run.stop.as_deref(), run.members.len()), ("c", "agent sa-1", Some("/tasks stop agent sa-1"), 0));
    }

    #[test]
    fn times_are_whole_seconds_minutes_and_hours() {
        assert_eq!([0, 59_999, 60_000, 3_599_999, 3_600_000, 3_660_000].map(compact_time), ["0s", "59s", "1m", "59m", "1h", "1h 1m"]);
    }
}
