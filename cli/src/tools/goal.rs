use serde_json::{Value, json};

/// A minimal pi-goal-x goal: the agent keeps prompting itself until the model reports it complete
/// with verification evidence, reports it impossible, or the user stops/completes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub objective: String,
    pub status: Status,
    pub token_budget: Option<u64>,
    pub tokens_used: u64,
    pub evidence: Option<String>,
    pub decision_source: Option<DecisionSource>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Active,
    Paused,
    Complete,
    Impossible,
}

/// Who recorded the terminal decision (`complete` or `impossible`) on the goal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecisionSource {
    ActingModel,
    User,
}

#[derive(Debug, PartialEq)]
pub enum AfterTurn {
    Continue(String),
    Paused(String),
    /// Still active, but the next prompt waits for running background work to report back.
    Waiting(String),
    Idle,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Paused => "paused",
            Status::Complete => "complete",
            Status::Impossible => "impossible",
        }
    }
}

impl DecisionSource {
    pub fn as_str(self) -> &'static str {
        match self {
            DecisionSource::ActingModel => "acting_model",
            DecisionSource::User => "user",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DecisionSource::ActingModel => "acting model (self-reported)",
            DecisionSource::User => "user (/goal)",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "acting_model" => Some(DecisionSource::ActingModel),
            "user" => Some(DecisionSource::User),
            _ => None,
        }
    }
}

impl Goal {
    pub fn new(objective: &str, token_budget: Option<u64>) -> Goal {
        Goal { objective: objective.to_string(), status: Status::Active, token_budget, tokens_used: 0, evidence: None, decision_source: None }
    }

    pub fn prompt(&self) -> String {
        format!(
            "Continue working toward the goal: {} Call Goal(action: \"complete\", evidence: \"...\") with verification evidence when done criteria are met, or Goal(action: \"impossible\", evidence: \"...\") if the goal cannot be satisfied.",
            self.objective
        )
    }

    /// Marks the goal complete from the acting model; rejects unsupported claims with empty evidence.
    pub fn complete_by_model(&mut self, evidence: Option<&str>) -> Result<(), String> {
        let trimmed = evidence.map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| {
            "Completion requires non-empty `evidence` (commands, checks, or outputs proving the done criteria are met). Use action \"impossible\" if the goal cannot be satisfied.".to_string()
        })?;
        self.status = Status::Complete;
        self.evidence = Some(trimmed.to_string());
        self.decision_source = Some(DecisionSource::ActingModel);
        Ok(())
    }

    /// Marks the goal impossible from the acting model; requires a non-empty explanation.
    pub fn mark_impossible_by_model(&mut self, evidence: Option<&str>) -> Result<(), String> {
        let trimmed = evidence.map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| "Marking a goal impossible requires non-empty `evidence` explaining the blocking condition.".to_string())?;
        self.status = Status::Impossible;
        self.evidence = Some(trimmed.to_string());
        self.decision_source = Some(DecisionSource::ActingModel);
        Ok(())
    }

    /// Marks the goal complete via user command (`/goal done`).
    pub fn complete_by_user(&mut self) {
        // The reason it was impossible is no evidence that it is done.
        let unproven = self.evidence.is_none() || self.status == Status::Impossible;
        self.status = Status::Complete;
        self.decision_source = Some(DecisionSource::User);
        if unproven {
            self.evidence = Some("Marked done by user via /goal done.".into());
        }
    }

    /// Whether it was reported complete or impossible.
    pub fn finished(&self) -> bool {
        matches!(self.status, Status::Complete | Status::Impossible)
    }

    /// Works on the goal again. Evidence of an earlier end no longer holds.
    pub fn reopen(&mut self) {
        self.status = Status::Active;
        self.evidence = None;
        self.decision_source = None;
    }

    /// What follows a finished turn; Esc and a spent budget pause the goal.
    /// While background work runs, re-prompting would only make the model poll it every turn.
    pub fn after_turn(&mut self, aborted: bool, background_running: bool) -> AfterTurn {
        if self.status != Status::Active {
            return AfterTurn::Idle;
        }
        if aborted {
            self.status = Status::Paused;
            return AfterTurn::Paused("Goal paused. Resume with /goal resume.".into());
        }
        if let Some(budget) = self.token_budget.filter(|budget| self.tokens_used >= *budget) {
            self.status = Status::Paused;
            return AfterTurn::Paused(format!("Goal paused: its token budget of {budget} is used up ({} tokens).", self.tokens_used));
        }
        if background_running {
            return AfterTurn::Waiting("Goal waits for background work and continues when it reports back. /goal resume continues now.".into());
        }
        AfterTurn::Continue(self.prompt())
    }

    pub fn summary(&self) -> String {
        let budget = self.token_budget.map_or(String::new(), |budget| format!(" of {budget}"));
        let mut text = format!("Goal ({}): {}\nTokens used: {}{budget}", self.status.as_str(), self.objective, self.tokens_used);
        if let Some(source) = self.decision_source {
            text.push_str(&format!("\nDecision source: {}", source.label()));
        }
        match (&self.evidence, self.status) {
            (Some(evidence), _) => text.push_str(&format!("\nEvidence: {evidence}")),
            (None, Status::Complete) => text.push_str("\nEvidence: unverified (none recorded)"),
            (None, Status::Impossible) => text.push_str("\nEvidence: none recorded"),
            (None, _) => {}
        }
        text
    }

    pub fn entry(goal: Option<&Goal>) -> Value {
        let goal = goal.map(|g| {
            json!({
                "objective": g.objective,
                "status": g.status.as_str(),
                "token_budget": g.token_budget,
                "tokens_used": g.tokens_used,
                "evidence": g.evidence,
                "decision_source": g.decision_source.map(DecisionSource::as_str),
            })
        });
        json!({"type": "goal", "goal": goal})
    }

    pub fn from_entry(entry: &Value) -> Option<Goal> {
        // A `Value`, not its `Map`: indexing a Map panics on a key an older session lacks.
        let goal = entry.get("goal").filter(|goal| goal.is_object())?;
        let status = match goal["status"].as_str() {
            Some("paused") => Status::Paused,
            Some("complete") => Status::Complete,
            Some("impossible") => Status::Impossible,
            _ => Status::Active,
        };
        Some(Goal {
            objective: goal["objective"].as_str().unwrap_or_default().to_string(),
            status,
            token_budget: goal["token_budget"].as_u64(),
            tokens_used: goal["tokens_used"].as_u64().unwrap_or_default(),
            evidence: goal["evidence"].as_str().map(String::from),
            decision_source: goal["decision_source"].as_str().and_then(DecisionSource::from_str),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_until_paused_by_esc_or_budget() {
        let mut goal = Goal::new("ship it.", Some(100));
        assert!(matches!(goal.after_turn(false, false), AfterTurn::Continue(ref p) if p.contains("ship it.") && p.contains("evidence")));
        assert!(matches!(goal.after_turn(false, true), AfterTurn::Waiting(_)));
        assert_eq!(goal.status, Status::Active);
        assert_eq!(goal.after_turn(true, true), AfterTurn::Paused("Goal paused. Resume with /goal resume.".into()));
        assert_eq!(goal.after_turn(false, false), AfterTurn::Idle);
        goal.status = Status::Active;
        goal.tokens_used = 120;
        assert_eq!(goal.after_turn(false, true), AfterTurn::Paused("Goal paused: its token budget of 100 is used up (120 tokens).".into()));
        assert_eq!(Goal::from_entry(&Goal::entry(Some(&goal))), Some(goal));
        assert_eq!(Goal::from_entry(&Goal::entry(None)), None);
        assert_eq!(Goal::from_entry(&json!({"type": "goal", "goal": {"objective": "old", "status": "paused"}})).unwrap().evidence, None);
    }

    #[test]
    fn completion_requires_evidence_and_preserves_decision_source_across_resume() {
        let mut goal = Goal::new("pass cargo test", None);
        // Unsupported completion claim (empty or missing evidence) is rejected and leaves goal active.
        assert!(goal.complete_by_model(None).is_err());
        assert!(goal.complete_by_model(Some("   ")).is_err());
        assert_eq!(goal.status, Status::Active);

        // Supported completion records evidence and decision source, and survives journal roundtrip.
        goal.complete_by_model(Some("cargo test --locked passed (42/42)")).unwrap();
        assert_eq!(goal.status, Status::Complete);
        assert_eq!(goal.decision_source, Some(DecisionSource::ActingModel));
        assert_eq!(goal.after_turn(false, false), AfterTurn::Idle);
        let summary = goal.summary();
        assert!(summary.contains("Decision source: acting model (self-reported)"));
        assert!(summary.contains("Evidence: cargo test --locked passed (42/42)"));
        let resumed = Goal::from_entry(&Goal::entry(Some(&goal))).unwrap();
        assert_eq!(resumed, goal);
        assert!(resumed.summary().contains("Decision source: acting model (self-reported)"));

        // Impossible goals require an explanation and stop re-prompting.
        let mut blocked = Goal::new("deploy to prod", None);
        assert!(blocked.mark_impossible_by_model(Some("")).is_err());
        blocked.mark_impossible_by_model(Some("missing production credentials in environment")).unwrap();
        assert_eq!(blocked.status, Status::Impossible);
        assert_eq!(blocked.after_turn(false, false), AfterTurn::Idle);
        let resumed_blocked = Goal::from_entry(&Goal::entry(Some(&blocked))).unwrap();
        assert_eq!(resumed_blocked.status, Status::Impossible);
        assert!(resumed_blocked.summary().contains("Goal (impossible): deploy to prod"));
        assert!(resumed_blocked.summary().contains("missing production credentials"));
        // The user's decision does not turn the reason into evidence of completion.
        blocked.complete_by_user();
        assert_eq!((blocked.status, blocked.evidence.as_deref()), (Status::Complete, Some("Marked done by user via /goal done.")));

        // Legacy completed goal without recorded evidence surfaces as unverified.
        let legacy = Goal::from_entry(&json!({"type": "goal", "goal": {"objective": "old", "status": "complete"}})).unwrap();
        assert!(legacy.summary().contains("Evidence: unverified"));
    }
}
