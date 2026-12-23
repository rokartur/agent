//! What a window draws its tree of agents from: each Agent or Workflow call with the agents it started, sent as they change.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};

use super::subagent::Run;
use super::workflow::{StepStatus, Workflow};

/// The answer's start, enough to read what an agent found; its session holds the rest.
const RESULT_CHARS: usize = 2000;

/// The last state sent for each call and each agent, so a run of 1000 agents sends each change once.
#[derive(Default)]
pub struct Lineage {
    sent: HashMap<String, String>,
}

impl Lineage {
    /// One `tool_call_update` per call of `known` with a change since the last call, holding only the agents that changed.
    pub fn changes(&mut self, runs: &[Arc<Run>], workflows: &[Arc<Workflow>], known: impl Fn(&str) -> bool) -> Vec<Value> {
        let mut updates = Vec::new();
        let mut calls: Vec<(&str, Vec<&Run>)> = Vec::new();
        for run in runs.iter().filter(|run| run.workflow.is_none() && !run.launch.script && known(&run.launch.call)) {
            match calls.iter_mut().find(|(call, _)| *call == run.launch.call) {
                Some((_, own)) => own.push(run),
                None => calls.push((&run.launch.call, vec![run])),
            }
        }
        for (call, own) in calls {
            let states: Vec<_> = own.iter().map(|run| run_state(run)).collect();
            let status = ["running", "failed", "stopped"].into_iter().find(|status| states.contains(status)).unwrap_or("completed");
            let agents = own.iter().zip(&states).filter_map(|(run, state)| self.agent(call, &run.id, &run.label, None, state, Some(run))).collect();
            let task = if let [run] = own.as_slice() { run.id.as_str() } else { "" };
            updates.extend(self.update(call, "", task, status, &[], agents));
        }
        for workflow in workflows.iter().filter(|workflow| known(&workflow.call)) {
            let status = match workflow.status() {
                "paused" => "running",
                "done" => "completed",
                status => status,
            };
            let state = workflow.state.lock().unwrap();
            let phases: Vec<&str> = state.phases.iter().map(|phase| phase.title.as_str()).collect();
            let mut agents = Vec::new();
            for (index, phase) in state.phases.iter().enumerate() {
                for (position, step) in phase.steps.iter().enumerate() {
                    let shown = match step.status {
                        StepStatus::Done | StepStatus::Cached => "completed",
                        // The run's end stops what still runs or waits, with no status of its own.
                        StepStatus::Queued | StepStatus::Running if status != "running" => "stopped",
                        StepStatus::Queued => "queued",
                        StepStatus::Running => "running",
                        StepStatus::Failed if step.run.as_ref().is_some_and(|run| run.state.lock().unwrap().stop_requested) => "stopped",
                        StepStatus::Failed => "failed",
                    };
                    agents.extend(self.agent(&workflow.call, &format!("{index}-{position}"), &step.label, Some(index), shown, step.run.as_deref()));
                }
            }
            updates.extend(self.update(&workflow.call, &workflow.name, &workflow.id, status, &phases, agents));
        }
        updates
    }

    fn agent(&mut self, call: &str, id: &str, label: &str, phase: Option<usize>, status: &str, run: Option<&Run>) -> Option<Value> {
        if !self.changed(format!("{call}/{id}"), status.into()) {
            return None;
        }
        let mut agent = json!({"id": id, "label": label, "phase": phase, "status": status});
        if let Some(run) = run {
            let started = run.started_ms();
            agent["model"] = json!(run.model);
            agent["started"] = json!(started);
            if !matches!(status, "running" | "queued") {
                agent["ended"] = json!(started + run.elapsed().as_millis() as u64);
                agent["steps"] = json!(run.state.lock().unwrap().tool_calls);
                agent["result"] = json!(run.result_text().chars().take(RESULT_CHARS).collect::<String>());
            }
        }
        Some(agent)
    }

    fn update(&mut self, call: &str, name: &str, task: &str, status: &str, phases: &[&str], agents: Vec<Value>) -> Option<Value> {
        if !self.changed(call.into(), format!("{status} {phases:?}")) && agents.is_empty() {
            return None;
        }
        let phases: Vec<Value> = phases.iter().enumerate().map(|(index, title)| json!({"index": index, "title": title})).collect();
        let agents = json!({"name": name, "task": task, "status": status, "phases": phases, "agents": agents});
        Some(json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "_meta": {"agent": {"agents": agents}}}))
    }

    fn changed(&mut self, key: String, state: String) -> bool {
        self.sent.insert(key, state.clone()) != Some(state)
    }
}

fn run_state(run: &Run) -> &'static str {
    match run.status() {
        "done" => "completed",
        status => status,
    }
}

#[cfg(test)]
mod tests {
    use super::super::subagent::scan_run;
    use super::*;

    #[test]
    fn a_call_sends_each_change_of_its_agents_once() {
        let runs = [Arc::new(scan_run())];
        let mut lineage = Lineage::default();
        assert!(lineage.changes(&runs, &[], |_| false).is_empty(), "a call the window never saw");
        let first = lineage.changes(&runs, &[], |call| call == "c1");
        assert_eq!(first[0]["toolCallId"], "c1");
        let shown = &first[0]["_meta"]["agent"]["agents"];
        assert_eq!((&shown["status"], &shown["agents"][0]["id"], &shown["agents"][0]["status"]), (&json!("running"), &json!("sa-1"), &json!("running")));
        assert!(lineage.changes(&runs, &[], |_| true).is_empty());

        runs[0].state.lock().unwrap().result = Some(Ok("x".repeat(RESULT_CHARS + 1)));
        let last = lineage.changes(&runs, &[], |_| true);
        let agent = &last[0]["_meta"]["agent"]["agents"]["agents"][0];
        assert_eq!((agent["status"].as_str(), agent["result"].as_str().map(str::len)), (Some("completed"), Some(RESULT_CHARS)));
        assert!(agent["ended"].as_u64() >= agent["started"].as_u64());
    }
}
