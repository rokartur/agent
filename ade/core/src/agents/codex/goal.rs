//! Native Codex goals. Never turn a control into a normal prompt if the server doesn't implement goals.
use super::{Codex, Turn, Value, json, rpc};
use crate::event::Tokens;

const NO_GOAL: &str = "No goal is set.";
const UNAVAILABLE: &str = "This Codex server does not support goals. Update Codex or enable goals in its settings.";

fn validate(objective: &str) -> Result<(), String> {
    if objective.is_empty() || objective.chars().count() > 4000 {
        return Err("A Codex goal needs between 1 and 4,000 characters.".into());
    }
    Ok(())
}

impl Codex {
    pub(super) async fn read_goal(&self) -> Result<Value, String> {
        let result = rpc::result(self.rpc.request("thread/goal/get", json!({"threadId":self.thread})))
            .await
            .map_err(|error| if error.contains("-32601") || error.to_lowercase().contains("method not found") || error.contains("goals feature is disabled") { UNAVAILABLE.into() } else { error })?;
        let goal = result.get("goal").ok_or(UNAVAILABLE)?;
        if !goal.is_null() && (!goal["objective"].is_string() || !goal["status"].is_string()) {
            return Err("Codex returned an invalid goal.".into());
        }
        Ok(goal.clone())
    }

    async fn clear_goal(&self) -> Result<bool, String> {
        let response = rpc::result(self.rpc.request("thread/goal/clear", json!({"threadId":self.thread}))).await?;
        response["cleared"].as_bool().ok_or_else(|| "Codex did not confirm clearing the goal.".into())
    }

    pub(super) async fn goal_status(&self, status: &str) -> Result<(), String> {
        let response = rpc::result(self.rpc.request("thread/goal/set", json!({"threadId":self.thread,"status":status}))).await?;
        if response["goal"]["status"] != status {
            return Err(format!("Codex did not confirm goal status {status}."));
        }
        Ok(())
    }

    /// Check support and input before any interruption. Only pause/clear mutate an existing goal.
    pub async fn goal_control(&self, action: &str, objective: &str) -> Result<String, String> {
        if action == "check_set" {
            validate(objective)?;
        }
        let current = self.read_goal().await?;
        if current.is_null() && !matches!(action, "check_set" | "status") {
            return Err(NO_GOAL.into());
        }
        match action {
            "status" if current.is_null() => Ok(NO_GOAL.into()),
            "status" => Ok(format!("Goal ({}): {}", super::text(&current["status"]), super::text(&current["objective"]))),
            "check_set" | "check_resume" => Ok(String::new()),
            "pause" => {
                self.goal_status("paused").await?;
                Ok("Goal paused.".into())
            }
            "clear" => {
                if self.clear_goal().await? {
                    Ok("Goal cleared.".into())
                } else {
                    Err(NO_GOAL.into())
                }
            }
            _ => Err("Unknown goal action.".into()),
        }
    }

    /// A paused goal must not start an autonomous turn before ADE's turn/start.
    pub async fn goal_prompt(&self, blocks: Vec<Value>, objective: Option<&str>) -> Result<(String, Option<Tokens>), String> {
        *self.turn.lock().unwrap() = Turn::Starting { stop: false };
        if let Err(error) = self.prepare_goal(objective).await {
            *self.turn.lock().unwrap() = Turn::Idle;
            return Err(error);
        }
        self.run_turn(blocks, true).await
    }

    async fn prepare_goal(&self, objective: Option<&str>) -> Result<(), String> {
        if let Some(value) = objective {
            validate(value)?;
        }
        let current = self.read_goal().await?;
        if matches!(*self.turn.lock().unwrap(), Turn::Starting { stop: true }) {
            return Ok(());
        }
        if let Some(value) = objective {
            if !current.is_null() && !self.clear_goal().await? {
                return Err("The previous goal changed. Check /goal and try again.".into());
            }
            let response = rpc::result(self.rpc.request("thread/goal/set", json!({"threadId":self.thread,"objective":value,"status":"paused"}))).await?;
            if response["goal"]["status"] != "paused" || response["goal"]["objective"] != value {
                return Err("Codex did not confirm the paused goal. Check /goal before continuing.".into());
            }
        } else {
            if current.is_null() {
                return Err(NO_GOAL.into());
            }
            if current["status"] != "paused" {
                self.goal_status("paused").await?;
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn validates_goal_length_before_changing_a_goal() {
        assert!(super::validate("").is_err());
        assert!(super::validate(&"🌱".repeat(4000)).is_ok());
        assert!(super::validate(&"x".repeat(4001)).is_err());
    }
}
