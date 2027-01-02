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
    ["task_started", "task_progress", "task_updated", "task_notification", "background_tasks_changed"].map(|subtype| json!({"type": "system", "subtype": subtype})).into()
}

#[derive(Default)]
pub(super) struct Tasks {
    shown: HashMap<String, Task>,
    /// Everything that runs, commands and monitors too, in the order it started.
    running: Vec<String>,
}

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
    /// The ids of what runs in the background, when `message` changed them.
    pub fn running(&mut self, message: &Value) -> Option<Vec<String>> {
        let before = self.running.clone();
        let id = message["task_id"].as_str();
        match (message["subtype"].as_str()?, id) {
            ("background_tasks_changed", _) => self.running = message["tasks"].as_array()?.iter().filter_map(|task| task["task_id"].as_str()).map(str::to_owned).collect(),
            ("task_started", Some(id)) if !self.running.iter().any(|running| running == id) => self.running.push(id.to_owned()),
            (_, Some(id)) if status_of(message) != "running" => self.running.retain(|running| running != id),
            _ => {}
        }
        (self.running != before).then(|| self.running.clone())
    }

    /// Whether the agent's exit ends something that ran.
    pub fn any_running(&self) -> bool {
        !self.running.is_empty()
    }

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
            self.shown.insert(id.into(), task);
            return event;
        }
        let task = self.shown.get_mut(id)?;
        if task.ended || message["run_id"].as_str().is_some_and(|run| !task.run.is_empty() && run != task.run) {
            return None;
        }
        let moved = message["patch"]["is_backgrounded"] == true && !std::mem::replace(&mut task.background, true);
        let status = status_of(message);
        task.ended = status != "running";
        let phases = task.phases.len();
        let agents = task.progress(&message["workflow_progress"]);
        let changed = moved || task.ended || task.phases.len() != phases || !agents.is_empty();
        (task.background && changed).then(|| task.event(status, agents))
    }
}

fn status_of(message: &Value) -> &str {
    match message["status"].as_str().or(message["patch"]["status"].as_str()) {
        Some(status @ ("completed" | "failed" | "stopped")) => status,
        Some("killed") => "stopped",
        _ => "running",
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

    #[test]
    fn what_runs_in_the_background_follows_starts_ends_and_the_whole_list() {
        let mut tasks = Tasks::default();
        let mut after = |message: Value| tasks.running(&message);
        let ids = |ids: &[&str]| Some(ids.iter().map(|id| id.to_string()).collect::<Vec<_>>());
        assert_eq!(after(json!({"subtype": "task_started", "task_id": "b1", "task_type": "local_bash"})), ids(&["b1"]));
        assert_eq!(after(json!({"subtype": "task_started", "task_id": "m1", "task_type": "monitor"})), ids(&["b1", "m1"]));
        assert_eq!(after(json!({"subtype": "task_progress", "task_id": "m1"})), None);
        assert_eq!(after(json!({"subtype": "task_updated", "task_id": "b1", "patch": {"status": "killed"}})), ids(&["m1"]));
        assert_eq!(after(json!({"subtype": "task_notification", "task_id": "m1", "status": "completed"})), ids(&[]));
        assert_eq!(after(json!({"subtype": "background_tasks_changed", "tasks": [{"task_id": "b2"}, {"task_id": "b3"}]})), ids(&["b2", "b3"]));
        assert_eq!(after(json!({"subtype": "background_tasks_changed", "tasks": [{"task_id": "b3"}]})), ids(&["b3"]));
        assert_eq!(after(json!({"subtype": "task_started", "task_id": "b3", "task_type": "local_bash"})), None, "already listed");
        assert!(tasks.any_running());
    }
}
