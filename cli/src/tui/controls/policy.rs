use super::*;

/// Permission order used by ADE's managed max_mode. Only canonical wire values are accepted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::tui) enum Limit {
    Plan,
    Ask,
    AcceptEdits,
    Auto,
    FullAccess,
}

impl Limit {
    pub(in crate::tui) fn label(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::Auto => "auto",
            Self::FullAccess => "full-access",
        }
    }

    pub(in crate::tui) fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "plan" => Self::Plan,
            "ask" => Self::Ask,
            "accept-edits" => Self::AcceptEdits,
            "auto" => Self::Auto,
            "full-access" => Self::FullAccess,
            _ => return None,
        })
    }

    pub(in crate::tui) fn allows(self, mode: &str) -> bool {
        Self::parse(mode).is_some_and(|rank| rank <= self)
    }

    pub(in crate::tui) fn check(self, mode: &str) -> Result<(), String> {
        if self.allows(mode) { Ok(()) } else { Err("The session mode exceeds this window's managed limit. Choose an allowed mode first.".into()) }
    }
}

impl App {
    /// The transfer restriction belongs to the session. A second window or a
    /// terminal cannot use a local command to make an unrestricted copy of it.
    pub(in crate::tui) fn check_handoff_input(&self, text: &str, window: bool) -> Result<(), String> {
        let text = text.trim();
        let name = text.split_whitespace().next().unwrap_or_default();
        if matches!(name, "/quit" | "/exit" | "/detach" | "/help" | "/hotkeys" | "/session" | "/copy" | "/copy-session-path" | "/usage" | "/git" | "/changes" | "/context") {
            return Ok(());
        }
        if let Some(reason) = self.stream.read_only() {
            if name == "/move" && window && self.stream.handoff["movePending"].is_string() {
                return Ok(());
            }
            return Err(reason);
        }
        if self.stream.thread_limit().is_none() {
            return Ok(());
        }
        if name == "/move" && window && (text == "/move normal" || text.starts_with("/move confirm ") || text.starts_with("/move cancel ")) {
            return Ok(());
        }
        if text.starts_with('!')
            || name.starts_with('/')
                && !name[1..].contains('/')
                && !matches!(name, "/model" | "/effort" | "/thinking" | "/permissions" | "/plan" | "/compact" | "/todos" | "/goal" | "/btw" | "/trust" | "/untrust" | "/history")
        {
            return Err("This moved thread has limited access. Review /move normal in an unrestricted window on its trusted host first.".into());
        }
        Ok(())
    }

    pub(in crate::tui) fn window_mode(&self) -> String {
        if *self.plan.lock().unwrap() != Plan::Off {
            return "plan".into();
        }
        self.base_mode()
    }

    pub(super) fn base_mode(&self) -> String {
        self.permission_mode.lock().unwrap().label().replace(' ', "-")
    }

    /// A terminal command can precede a managed message in the queue. Leaving plan mode or loading
    /// a different session would run that message under the underlying permission mode.
    pub(in crate::tui) fn allow_plan_exit(&mut self) -> bool {
        if let Some(limit) = self.turn_limit.into_iter().chain(self.stream.permission_limit()).min()
            && let Err(error) = limit.check(&self.base_mode())
        {
            self.push(Item::Error(error));
            return false;
        }
        true
    }

    pub(in crate::tui) fn check_window_mode(&self, client: u64) -> Result<(), String> {
        if let Some(limit) = self.stream.mode_limit(client) {
            limit.check(&self.window_mode())?;
        }
        Ok(())
    }

    /// Include messages delivered in a later turn. A terminal cannot widen permissions while a managed
    /// window's prompt, steering message or queued follow-up is still running.
    pub(in crate::tui) fn limit_turn(&mut self, client: u64) {
        if let Some(limit) = self.stream.mode_limit(client) {
            self.turn_limit = Some(self.turn_limit.map_or(limit, |current| current.min(limit)));
        }
    }

    pub(in crate::tui) fn release_turn_limit(&mut self) {
        if self.turn_limit.is_some()
            && self.working.is_none()
            && self.queued_commands.is_empty()
            && self.deferred_commands.is_empty()
            && self.steering.lock().unwrap().is_empty()
            && self.follow_ups.lock().unwrap().is_empty()
        {
            self.turn_limit = None;
        }
    }
}
