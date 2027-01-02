//! State reconstructed from the adapter. The window can select an offered value but cannot supply the
//! choice list, raise the policy limit, approve an expired request, or authorize a different request.
use std::collections::{HashMap, HashSet};

use ade_core::agents::codex::apps::{AppNotes, note_app};
use ade_core::event::{self, ConfigOption, Event, Record};
use ade_core::turn::{Effect, Turn};
use serde_json::Value;

/// A scheduled turn can emit tools and thoughts without leaving a reply. Track
/// its visible output across batches, including when a server replays history.
#[derive(Default)]
pub(super) struct LatestRun {
    scheduled_next: bool,
    scheduled: bool,
    replied: bool,
    pub readable: bool,
}

impl LatestRun {
    pub fn from_records(records: &[Record]) -> Self {
        let mut run = Self::default();
        for record in records {
            run.observe(&record.event);
        }
        run
    }

    fn observe(&mut self, event: &Event) {
        match event {
            Event::Replay | Event::Handoff { .. } => *self = Self::default(),
            Event::Woke { kind, context: false, .. } => self.scheduled_next = kind == "schedule",
            Event::TurnStart => {
                self.scheduled = std::mem::take(&mut self.scheduled_next);
                self.replied = false;
                self.readable = false;
            }
            Event::AgentText { text } => self.replied |= !text.trim().is_empty(),
            Event::AgentImage { data, .. } => self.replied |= !data.is_empty(),
            Event::AgentHtml { html, .. } => self.replied |= !html.trim().is_empty(),
            Event::TurnEnd { stop_reason, .. } => {
                self.readable = match stop_reason.as_str() {
                    "cancelled" | "interrupted" => false,
                    "error" => true,
                    _ => !self.scheduled || self.replied,
                };
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub(super) struct SessionState {
    pub turn: Turn,
    pub latest: LatestRun,
    pub wake_notes: super::command_wake::Notes,
    pub window_size: u64,
    pub next_seq: u64,
    pub has_prompt: bool,
    pub config_version: u64,
    /// The agent that runs now has named its options. Until then they are an earlier one's, read from the log.
    pub reported: bool,
    /// For agent serve only. Its history lives on the server. No second conversation file is written.
    pub mirror: Option<Vec<Record>>,
    pub options: Vec<ConfigOption>,
    pub max_mode: String,
    answering: HashSet<String>,
    /// A JSON-RPC id is only unique in one pending batch. Retire parent cards even if an adapter reuses ids.
    pub(super) approval_tokens: HashMap<String, String>,
    pub link_requests: HashMap<(String, u64), u64>,
    /// The calls whose agents still run, past the end of the turn too. They end with the agent's process.
    pub agent_calls: HashSet<String>,
    /// What the thread's MCP Apps tell the agent. It outlives the agent's process and ends with `/clear`.
    pub app_notes: AppNotes,
    /// The calls since the last `/clear` that show an app. One from before it has nothing more to tell the agent.
    app_calls: HashSet<String>,
}

impl SessionState {
    /// What ends the turn and the agents that the app's own end cut off.
    pub fn cut_off(&self) -> Vec<Event> {
        let turn = self.turn.open.then(|| Event::TurnEnd { stop_reason: "aborted".into(), tokens: None });
        let stopped = |id: &String| Event::Agents { id: id.clone(), name: String::new(), task: String::new(), status: "stopped".into(), phases: Vec::new(), agents: Vec::new() };
        turn.into_iter().chain(self.agent_calls.iter().map(stopped)).collect()
    }

    pub fn new(records: Vec<Record>, served: bool, max_mode: String) -> Self {
        let turn = Turn::of(&records);
        let mut state = Self { turn, max_mode, wake_notes: super::command_wake::Notes::restore(&records), ..Default::default() };
        for record in &records {
            state.next_seq = record.seq + 1;
            state.pick(&record.event);
        }
        state.reported = false;
        if served {
            state.mirror = Some(records);
        }
        state
    }

    fn pick(&mut self, event: &Event) {
        self.latest.observe(event);
        match event {
            Event::Replay | Event::Handoff { .. } => {
                if matches!(event, Event::Handoff { fresh: true, .. }) {
                    self.app_notes = None;
                    self.app_calls.clear();
                }
                self.link_requests.clear();
                self.agent_calls.clear();
                self.options.clear();
                self.window_size = 0;
            }
            Event::LinkRequest { kind, number } if *number > 0 && matches!(kind.as_str(), "pr" | "issue") => {
                self.link_requests.insert((kind.clone(), *number), self.next_seq - 1);
            }
            Event::LinkAnswered { kind, number, .. } => {
                self.link_requests.remove(&(kind.clone(), *number));
            }
            Event::Started { .. } => {
                self.agent_calls.clear();
                self.reported = false;
            }
            Event::Agents { id, status, .. } if status == "running" => {
                self.agent_calls.insert(id.clone());
            }
            Event::Agents { id, .. } => {
                self.agent_calls.remove(id);
            }
            Event::ToolUpdate { id, content: Some(content), .. } if content.iter().any(|block| block["app"].is_object()) => {
                self.app_calls.insert(id.clone());
            }
            Event::AppContext { call, text } => {
                note_app(&mut self.app_notes, call, text);
            }
            Event::User { .. } => self.has_prompt = true,
            Event::Usage { size, .. } if *size > 0 => self.window_size = *size,
            Event::Config { options } => {
                self.config_version += 1;
                self.reported = true;
                self.options.clone_from(options);
            }
            Event::Mode { id } => self.options = event::with_mode(&self.options, id),
            _ => {}
        }
    }

    pub fn apply(&mut self, records: &mut [Record], shown: bool) -> Vec<Effect> {
        for record in records.iter_mut() {
            match &mut record.event {
                Event::Replay => {
                    if let Some(history) = &mut self.mirror {
                        history.clear();
                    }
                    self.answering.clear();
                    self.approval_tokens.clear();
                }
                Event::TurnStart | Event::TurnEnd { .. } | Event::Link { up: false } | Event::Handoff { .. } => {
                    self.answering.clear();
                    self.approval_tokens.clear();
                }
                Event::Permission { request, options, .. } => {
                    // Claude Code leaves plan mode through options that name the next mode: one beyond the limit is
                    // not offered, so it cannot be picked.
                    if !self.max_mode.is_empty() {
                        options.retain(|option| !event::mode_within(&option.id, "full-access") || event::mode_within(&option.id, &self.max_mode));
                    }
                    use std::sync::atomic::{AtomicU64, Ordering};
                    static NEXT: AtomicU64 = AtomicU64::new(1);
                    self.approval_tokens.insert(request.to_string(), NEXT.fetch_add(1, Ordering::Relaxed).to_string());
                }
                Event::Answered { request, .. } => {
                    self.answering.remove(&request.to_string());
                    self.approval_tokens.remove(&request.to_string());
                }
                Event::Config { options } if !self.max_mode.is_empty() => {
                    for mode in options.iter_mut().filter(|option| option.category == "mode") {
                        mode.choices.retain(|choice| event::mode_within(&choice.value, &self.max_mode));
                    }
                }
                _ => {}
            }
            self.next_seq = record.seq + 1;
            self.pick(&record.event);
            if let Some(history) = &mut self.mirror {
                history.push(record.clone());
            }
        }
        self.turn.apply(records, shown)
    }

    /// The agent resolves the request, so a failed submission only removes the in-flight reservation.
    pub fn start_answer(&mut self, request: &Value, answer: &Value) -> Result<Option<Value>, String> {
        let open = self
            .turn
            .requests()
            .iter()
            .find(|event| {
                matches!(event,
                    Event::Permission {request:id,..} | Event::Question {request:id,..} if id == request
                )
            })
            .ok_or("This request is no longer open. Check the latest messages.")?;
        let schema = match open {
            Event::Permission { options, .. } => {
                let outcome = &answer["outcome"];
                if outcome["outcome"] != "cancelled" && !(outcome["outcome"] == "selected" && options.iter().any(|option| outcome["optionId"] == option.id)) {
                    return Err("The agent did not offer this permission. Choose one of its current options.".into());
                }
                None
            }
            Event::Question { schema, .. } => {
                match answer["action"].as_str() {
                    Some("accept") if answer["content"].is_object() => {}
                    Some("cancel" | "decline") => {}
                    _ => return Err("The answer did not match the question. Review the fields and try again.".into()),
                }
                Some(schema.clone())
            }
            _ => unreachable!(),
        };
        if !self.answering.insert(request.to_string()) {
            return Err("Waiting for the agent to confirm this answer.".into());
        }
        Ok(schema)
    }

    /// Whether the app of call `call` may still tell the agent something: its page stays in the thread after `/clear`.
    pub fn app_heard(&self, call: &str) -> Result<(), String> {
        if !self.app_calls.contains(call) {
            return Err("The agent started anew after this app was shown and no longer hears it.".into());
        }
        Ok(())
    }

    pub fn retry(&mut self, request: &Value) {
        self.answering.remove(&request.to_string());
    }

    pub fn select_shown(&self, shown: &ConfigOption, value: &str, confirmed: bool) -> Result<ConfigOption, String> {
        let option = self.select(&shown.id, value, confirmed)?;
        if option.category == "mode" && (shown.current != option.current || shown.mode_revision != option.mode_revision || shown.category != option.category) {
            return Err("The permission mode changed. Review it again before allowing full access.".into());
        }
        Ok(option)
    }

    fn select(&self, id: &str, value: &str, confirmed: bool) -> Result<ConfigOption, String> {
        let option = self.options.iter().find(|option| option.id == id).ok_or("This setting is no longer available. Reopen the thread to refresh its options.")?;
        if option.category == "mode" && !self.max_mode.is_empty() && !event::mode_within(value, &self.max_mode) {
            return Err(format!("This thread is limited to {}. Its permissions have not changed.", self.max_mode));
        }
        if !option.choices.iter().any(|choice| choice.value == value) {
            return Err("The agent did not offer this value. Select one of the current options.".into());
        }
        if option.category == "mode" {
            if self.turn.open && !event::mode_within(value, &option.current) {
                return Err("Wait for the current turn to finish before increasing access. Permissions are unchanged.".into());
            }
            if !confirmed && matches!(value.trim().to_ascii_lowercase().as_str(), "full-access" | "bypasspermissions" | "full access" | "full" | "yolo") {
                return Err("Confirm full access in the permissions menu first. The current mode is unchanged.".into());
            }
        }
        Ok(option.clone())
    }

    /// The permission mode of the agent that runs now, once it has named it.
    pub fn running_mode(&self) -> Option<&ConfigOption> {
        self.options.iter().find(|option| option.category == "mode").filter(|_| self.reported)
    }

    /// The mode option and the value that bring the running agent within `limit`. None when it is there already.
    pub fn mode_to_fit(&self, limit: &str) -> Result<Option<(ConfigOption, String)>, String> {
        let mode = self.running_mode().ok_or_else(|| format!("The agent does not say which permission mode it runs in, and the task may run no looser than {limit}. Nothing was sent."))?;
        if event::mode_within(&mode.current, limit) {
            return Ok(None);
        }
        let choices: Vec<&str> = mode.choices.iter().map(|choice| choice.value.as_str()).collect();
        let value = crate::linked_hosts::access::loosest(&choices, limit).ok_or_else(|| format!("The agent offers no permission mode within {limit}, the task's limit. Nothing was sent."))?;
        Ok(Some((mode.clone(), value.to_string())))
    }

    pub fn check_mode(&self) -> Result<(), String> {
        if self.max_mode.is_empty() || self.mirror.is_some() {
            // With a session server the limit is negotiated and checked on the host for each command.
            return Ok(());
        }
        if self.options.iter().any(|option| option.category == "mode" && event::mode_within(&option.current, &self.max_mode)) {
            return Ok(());
        }
        Err(format!("Agent cannot confirm the {} permission limit. Choose an allowed mode or a compatible agent. Your draft is unchanged.", self.max_mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{Choice, PermissionOption};
    use serde_json::json;

    fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 0, event }).collect()
    }

    #[test]
    fn a_tasks_limit_is_held_against_the_agent_that_runs_and_not_the_one_in_the_log() {
        let choice = |value: &str| Choice { value: value.into(), ..Default::default() };
        let config = |current: &str| {
            let choices = ["plan", "default", "acceptEdits", "bypassPermissions"].into_iter().map(choice).collect();
            Event::Config { options: vec![ConfigOption { id: "mode".into(), category: "mode".into(), current: current.into(), choices, ..Default::default() }] }
        };
        let started = || Event::Started { private: false, agent_session: "s".into(), resumed: true, version: String::new() };
        let fit = |state: &SessionState| state.mode_to_fit("accept-edits").map(|change| change.map(|(_, value)| value));
        let mut state = SessionState::new(records(vec![started(), config("plan")]), false, String::new());
        assert!(fit(&state).is_err(), "plan was the mode of an earlier agent");
        state.apply(&mut records(vec![started(), config("bypassPermissions")]), true);
        assert_eq!(fit(&state).unwrap().as_deref(), Some("acceptEdits"));
        state.apply(&mut records(vec![Event::Mode { id: "acceptEdits".into() }]), true);
        assert_eq!(fit(&state).unwrap(), None);
        assert!(state.mode_to_fit("nonsense").is_err(), "a limit no mode is within sends nothing");
        state.apply(&mut records(vec![started()]), true);
        assert!(fit(&state).is_err(), "an agent that started again has not said");
    }

    #[test]
    fn only_a_live_offered_approval_may_be_sent_and_replay_retires_it() {
        let permission = Event::Permission { request: json!("p1"), title: "Write file".into(), tool: Value::Null, options: vec![PermissionOption { id: "once".into(), ..Default::default() }] };
        let mut state = SessionState::new(vec![], true, String::new());
        let reply = |option: &str| json!({"outcome":{"outcome":"selected","optionId":option}});
        state.apply(&mut records(vec![Event::TurnStart, permission]), true);
        assert!(state.start_answer(&json!("p2"), &reply("once")).is_err());
        assert!(state.start_answer(&json!("p1"), &reply("always")).is_err());
        assert!(state.start_answer(&json!("p1"), &reply("once")).is_ok());
        assert!(state.start_answer(&json!("p1"), &reply("once")).is_err());
        state.retry(&json!("p1"));
        assert!(state.start_answer(&json!("p1"), &reply("once")).is_ok());
        state.apply(&mut records(vec![Event::Replay]), true);
        assert!(state.start_answer(&json!("p1"), &reply("once")).is_err());
        assert_eq!(state.mirror.unwrap().len(), 1);
    }

    #[test]
    fn full_access_requires_confirmation_for_the_live_mode_only() {
        let mut state = SessionState::default();
        for value in ["full-access", "bypassPermissions", "yolo", "full", "full access"] {
            let option = |category: &str| ConfigOption {
                id: "safety".into(),
                category: category.into(),
                choices: vec![Choice { value: value.into(), ..Default::default() }],
                current: "ask".into(),
                ..Default::default()
            };
            state.options = vec![option("mode")];
            assert!(state.select("safety", value, false).is_err(), "{value} without confirmation");
            assert!(state.select("safety", value, true).is_ok());
            state.apply(&mut records(vec![Event::TurnStart]), true);
            assert!(state.select("safety", value, true).is_err());
            state = SessionState::default();
            state.options = vec![option("model")];
            assert!(state.select("safety", value, false).is_ok());
        }
    }
}
