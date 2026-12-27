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
    pub fn new(records: Vec<Record>, served: bool, max_mode: String) -> Self {
        let turn = Turn::of(&records);
        let mut state = Self { turn, max_mode, wake_notes: super::command_wake::Notes::restore(&records), ..Default::default() };
        for record in &records {
            state.next_seq = record.seq + 1;
            state.pick(&record.event);
        }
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
            Event::Started { .. } => self.agent_calls.clear(),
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
        let option = self.options.iter().find(|option| option.id == id).ok_or("This setting is no longer available. Reopen the session to refresh its options.")?;
        if option.category == "mode" && !self.max_mode.is_empty() && !event::mode_within(value, &self.max_mode) {
            return Err(format!("This session is limited to {}. Its permissions have not changed.", self.max_mode));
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
    fn a_call_whose_agents_run_outlives_its_turn_but_not_the_agents_process() {
        let agents = |id: &str, status: &str| Event::Agents { id: id.into(), name: String::new(), task: String::new(), status: status.into(), phases: Vec::new(), agents: Vec::new() };
        let end = Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        let mut state = SessionState::new(records(vec![Event::TurnStart, agents("a", "running"), agents("b", "running"), end, agents("b", "completed")]), false, String::new());
        assert_eq!(state.agent_calls, HashSet::from(["a".to_string()]));
        state.apply(&mut records(vec![Event::Started { private: false, agent_session: String::new(), resumed: true, version: String::new() }]), false);
        assert!(state.agent_calls.is_empty());
    }

    #[test]
    fn what_an_app_told_the_agent_outlives_a_restart_and_a_handoff_and_ends_with_a_clear() {
        let note = |call: &str, text: &str| Event::AppContext { call: call.into(), text: text.into() };
        let handoff = |fresh| Event::Handoff { from: "Codex".into(), to: "Codex".into(), fresh };
        let started = Event::Started { private: false, agent_session: "t".into(), resumed: true, version: String::new() };
        let notes = |events| SessionState::new(records(events), false, String::new()).app_notes.map(Value::Object);
        assert_eq!(notes(vec![started.clone()]), None);
        let told = vec![note("c/1", "first"), note("c2", "gone"), note("c/1", "second"), note("c2", " "), started, handoff(false)];
        assert_eq!(notes(told.clone()), Some(json!({"mcp_app_c_1": "second"})));
        // Taken back, it is an empty set, which replaces the one the agent still has.
        assert_eq!(notes(vec![note("c1", "a"), note("c1", "")]), Some(json!({})));
        assert_eq!(notes([told, vec![handoff(true)]].concat()), None);
    }

    #[test]
    fn an_app_from_before_a_clear_tells_the_new_agent_nothing() {
        let shown = |id: &str, block: Value| Event::ToolUpdate { id: id.into(), status: None, title: None, content: Some(vec![block]), output: None, input: None };
        let app = || json!({"type": "content", "app": {"server": "demo", "tool": "show", "document": "d"}});
        let clear = Event::Handoff { from: "Codex".into(), to: "Codex".into(), fresh: true };
        let restart = Event::Handoff { from: "Codex".into(), to: "Codex".into(), fresh: false };
        let state = SessionState::new(records(vec![shown("old", app()), clear, shown("new", app()), shown("plain", json!({"type": "content"})), restart]), false, String::new());
        assert_eq!(["old", "new", "plain", "unknown"].map(|call| state.app_heard(call).is_ok()), [false, true, false, false]);
    }

    #[test]
    fn unread_requires_the_latest_completed_non_quiet_turn() {
        let end = |reason: &str| Event::TurnEnd { stop_reason: reason.into(), tokens: None };
        let wake = || Event::Woke { kind: "schedule".into(), text: "Check".into(), context: false };
        let mut state = SessionState::new(records(vec![Event::TurnStart, end("end_turn")]), true, String::new());
        assert!(state.latest.readable);
        for (events, allowed) in [
            (vec![Event::TurnStart], false),
            (vec![end("cancelled")], false),
            (vec![Event::TurnStart, end("interrupted")], false),
            (vec![wake(), Event::TurnStart, Event::AgentText { text: " ".into() }], false),
            (vec![end("end_turn")], false),
            (vec![wake(), Event::TurnStart, Event::AgentText { text: "Done".into() }], false),
            (vec![end("end_turn")], true),
            (vec![Event::Replay], false),
            (vec![wake(), Event::TurnStart, end("error")], true),
            (vec![Event::TurnStart, end("end_turn")], true),
        ] {
            state.apply(&mut records(events), false);
            assert_eq!(state.latest.readable, allowed);
            assert_eq!(LatestRun::from_records(state.mirror.as_ref().unwrap()).readable, allowed);
        }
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
    fn permission_confirmation_cannot_follow_a_peer_change_even_to_the_original_mode() {
        let mut state = SessionState::default();
        let mode = |current: &str, revision: Option<&str>| ConfigOption {
            id: "mode".into(),
            category: "mode".into(),
            current: current.into(),
            mode_revision: revision.map(str::to_owned),
            choices: vec![Choice { value: "full-access".into(), ..Default::default() }],
            ..Default::default()
        };
        let shown = mode("ask", Some("one"));
        state.options = vec![shown.clone()];
        assert!(state.select_shown(&shown, "full-access", true).is_ok());
        for actual in [mode("accept-edits", Some("two")), mode("ask", Some("three")), mode("ask", None)] {
            state.apply(&mut records(vec![Event::Config { options: vec![actual] }]), true);
            assert!(state.select_shown(&shown, "full-access", true).unwrap_err().contains("mode changed"));
        }
        assert!(state.select_shown(&mode("accept-edits", None), "full-access", true).is_err());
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

    #[test]
    fn managed_modes_are_checked_against_the_adapters_values_even_without_a_picker() {
        let mut state = SessionState::new(vec![], false, "ask".into());
        assert!(state.check_mode().is_err());
        let choices = ["ask", "full-access"].map(|value| Choice { value: value.to_string(), ..Default::default() }).to_vec();
        let option = ConfigOption { id: "safety".into(), category: "mode".into(), choices, current: "full-access".into(), ..Default::default() };
        state.apply(&mut records(vec![Event::Config { options: vec![option] }]), true);
        assert!(state.select("safety", "full-access", true).is_err());
        assert!(state.select("safety", "unknown", false).is_err());
        assert!(state.check_mode().is_err());
        assert_eq!(state.select("safety", "ask", false).unwrap().choices.len(), 1);
        state.apply(&mut records(vec![Event::Mode { id: "ask".into() }]), true);
        assert!(state.check_mode().is_ok());
    }

    /// Approving a plan names the mode that follows: `bypassPermissions` there would step over the limit.
    #[test]
    fn a_permission_does_not_offer_a_mode_beyond_the_limit() {
        let ids = ["bypassPermissions", "acceptEdits", "default", "allow_once", "reject"];
        for (limit, kept) in [("ask", &ids[2..]), ("accept-edits", &ids[1..]), ("", &ids[..])] {
            let mut state = SessionState::new(vec![], false, limit.into());
            let options = ids.map(|id| PermissionOption { id: id.into(), ..Default::default() }).to_vec();
            let request = json!(1);
            let mut shown = records(vec![Event::TurnStart, Event::Permission { request: request.clone(), title: "Plan".into(), options, tool: Value::Null }]);
            state.apply(&mut shown, true);
            let Event::Permission { options, .. } = &shown[1].event else { panic!() };
            assert_eq!(options.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), kept, "{limit}");
            for id in ids {
                let answer = json!({"outcome": {"outcome": "selected", "optionId": id}});
                assert_eq!(state.start_answer(&request, &answer).is_ok(), kept.contains(&id), "{limit}: {id}");
                state.retry(&request);
            }
        }
    }
}
