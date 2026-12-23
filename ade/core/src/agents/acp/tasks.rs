//! Claude Code's workflows and background agents. The bridge ends their call at launch and forwards the rest only as raw
//! SDK messages, asked for with `emitRawSDKMessages`.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::text;
use crate::event::{AgentPhase, AgentRun, Event};

/// The method the bridge sends a raw message with.
pub(super) const METHOD: &str = "_claude/sdkMessage";

/// The messages `Tasks` reads.
pub(super) fn wanted() -> Value {
    ["task_started", "task_progress", "task_updated", "task_notification"].map(|subtype| json!({"type": "system", "subtype": subtype})).into()
}

#[derive(Default)]
pub(super) struct Tasks(HashMap<String, Task>);

struct Task {
    call: String,
    run: String,
    name: String,
    /// The call no longer waits for it, so only its messages tell its state.
    background: bool,
    ended: bool,
    phases: Vec<AgentPhase>,
    /// The attempt and the stage last sent of each agent: a late frame can repeat an earlier one.
    sent: HashMap<u64, (u64, u8)>,
}

impl Tasks {
    /// The change `message` brings to a workflow or a background agent.
    pub fn event(&mut self, message: &Value) -> Option<Event> {
        let id = message["task_id"].as_str()?;
        let subtype = message["subtype"].as_str()?;
        if subtype == "task_started" {
            let workflow = message["task_type"] == "local_workflow";
            let call = text(&message["tool_use_id"]);
            if call.is_empty() || !(workflow || message["task_type"] == "local_agent") {
                return None;
            }
            let background = workflow || message["is_backgrounded"] == true;
            let task = Task { call, run: text(&message["run_id"]), name: text(&message["workflow_name"]), background, ended: false, phases: Vec::new(), sent: HashMap::new() };
            let event = background.then(|| task.event("running", Vec::new()));
            self.0.insert(id.into(), task);
            return event;
        }
        let task = self.0.get_mut(id)?;
        if task.ended || message["run_id"].as_str().is_some_and(|run| !task.run.is_empty() && run != task.run) {
            return None;
        }
        let moved = message["patch"]["is_backgrounded"] == true && !std::mem::replace(&mut task.background, true);
        let status = match (subtype, message["status"].as_str().or(message["patch"]["status"].as_str())) {
            (_, Some(status @ ("completed" | "failed" | "stopped"))) => status,
            (_, Some("killed")) => "stopped",
            _ => "running",
        };
        task.ended = status != "running";
        let phases = task.phases.len();
        let agents = task.progress(&message["workflow_progress"]);
        let changed = moved || task.ended || task.phases.len() != phases || !agents.is_empty();
        (task.background && changed).then(|| task.event(status, agents))
    }
}

impl Task {
    fn event(&self, status: &str, agents: Vec<AgentRun>) -> Event {
        Event::Agents { id: self.call.clone(), name: self.name.clone(), task: String::new(), status: status.into(), phases: self.phases.clone(), agents }
    }

    /// The agents of a `workflow_progress` that went further than what was sent.
    fn progress(&mut self, entries: &Value) -> Vec<AgentRun> {
        let mut agents = Vec::new();
        for entry in entries.as_array().into_iter().flatten() {
            let Some(index) = entry["index"].as_u64() else { continue };
            if entry["type"] == "workflow_phase" {
                if !self.phases.iter().any(|phase| phase.index == index) {
                    self.phases.push(AgentPhase { index, title: text(&entry["title"]) });
                }
                continue;
            }
            if entry["type"] != "workflow_agent" {
                continue;
            }
            // Claude says `start` once it schedules an agent; only `startedAt` says it runs.
            let (stage, status) = match entry["state"].as_str() {
                Some("done") => (2, "completed"),
                Some("error") if entry["endedWithRun"] == "stopped" => (2, "stopped"),
                Some("error") => (2, "failed"),
                Some("queued") => (0, "queued"),
                Some("start") if entry["startedAt"].is_null() => (0, "queued"),
                _ => (1, "running"),
            };
            let reached = (entry["attempt"].as_u64().unwrap_or(1), stage);
            if self.sent.get(&index).is_some_and(|sent| *sent >= reached) {
                continue;
            }
            self.sent.insert(index, reached);
            agents.push(AgentRun {
                id: index.to_string(),
                label: text(&entry["label"]),
                phase: entry["phaseIndex"].as_u64(),
                status: status.into(),
                model: text(&entry["model"]),
                started: entry["startedAt"].as_u64(),
                ended: entry["lastProgressAt"].as_u64().filter(|_| stage == 2),
                steps: entry["toolCalls"].as_u64().unwrap_or_default(),
                result: text(&entry["resultPreview"]),
            });
        }
        agents
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(event: Option<Event>) -> Option<(String, Vec<(String, String)>)> {
        let Event::Agents { status, agents, .. } = event? else { panic!("another event") };
        Some((status, agents.into_iter().map(|agent| (agent.label, agent.status)).collect()))
    }

    fn agents(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(label, status)| (label.to_string(), status.to_string())).collect()
    }

    #[test]
    fn a_workflow_reports_each_step_of_its_agents_once_and_ignores_late_frames() {
        let mut tasks = Tasks::default();
        let started = json!({"subtype":"task_started","task_id":"w","run_id":"r2","tool_use_id":"c","task_type":"local_workflow","workflow_name":"audit"});
        assert_eq!(shown(tasks.event(&started)), Some(("running".into(), vec![])));
        let frame = |agent: Value| json!({"subtype":"task_progress","task_id":"w","run_id":"r2","workflow_progress":[{"type":"workflow_phase","index":1,"title":"Find"}, agent]});
        let agent = |state: &str, attempt: u64, at: Value| json!({"type":"workflow_agent","index":1,"label":"find","phaseIndex":1,"state":state,"attempt":attempt,"startedAt":at});
        let running = |status: &str| Some(("running".to_string(), agents(&[("find", status)])));
        assert_eq!(shown(tasks.event(&frame(agent("start", 1, Value::Null)))), running("queued"));
        assert_eq!(shown(tasks.event(&frame(agent("start", 1, json!(5))))), running("running"));
        assert_eq!(shown(tasks.event(&frame(agent("progress", 1, json!(5))))), None);
        assert_eq!(shown(tasks.event(&frame(agent("error", 1, json!(5))))), running("failed"));
        assert_eq!(shown(tasks.event(&frame(agent("start", 1, json!(5))))), None, "a late frame");
        assert_eq!(shown(tasks.event(&frame(agent("start", 2, json!(9))))), running("running"));
        let end = |run: &str| json!({"subtype":"task_notification","task_id":"w","run_id":run,"status":"completed"});
        assert_eq!(shown(tasks.event(&end("r1"))), None, "an earlier run");
        assert_eq!(shown(tasks.event(&end("r2"))), Some(("completed".into(), vec![])));
        assert_eq!(shown(tasks.event(&end("r2"))), None);
    }

    #[test]
    fn an_agent_counts_from_when_it_moves_to_the_background_and_a_shell_never() {
        let mut tasks = Tasks::default();
        let start = |id: &str, kind: &str| json!({"subtype":"task_started","task_id":id,"tool_use_id":id,"task_type":kind,"is_backgrounded":false});
        assert!(tasks.event(&start("a", "local_agent")).is_none());
        assert!(tasks.event(&start("b", "local_bash")).is_none());
        assert!(tasks.event(&json!({"subtype":"task_updated","task_id":"b","patch":{"is_backgrounded":true}})).is_none());
        let moved = json!({"subtype":"task_updated","task_id":"a","patch":{"is_backgrounded":true}});
        assert_eq!(shown(tasks.event(&moved)), Some(("running".into(), vec![])));
        assert_eq!(shown(tasks.event(&json!({"subtype":"task_updated","task_id":"a","patch":{"status":"killed"}}))), Some(("stopped".into(), vec![])));
    }
}
