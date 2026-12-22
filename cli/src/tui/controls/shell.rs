//! Shell escapes are local composer submissions. They are never slash commands, follow-ups,
//! prompt text or plugin actions. A preview is private to the connection and expires on a turn.
use super::*;
use crate::agent::permissions::{self, Verdict};

pub(super) struct Review {
    ticket: u64,
    created: Instant,
    cwd: PathBuf,
    session: String,
    command: String,
    keep: bool,
}

const EXPIRED: &str = "The session changed or the confirmation expired. Review the command again.";
const TRUST: &str = "Review project trust before running a local command.";
const REFUSED: &str = "This command is unavailable under the current session permissions.";

impl App {
    pub(super) fn window_shell(&mut self, client: u64, control: &Value) -> Result<Value, String> {
        let pending = self.window_sessions.shells.remove(&client);
        if !self.stream.watcher(client).is_some_and(|watcher| watcher.local_shell) || self.stream.mode_limit(client).is_some() || self.turn_limit.is_some() || *self.plan.lock().unwrap() != Plan::Off {
            return Err(REFUSED.into());
        }
        self.ready_for_change()?;
        let preview = control["method"] == "shell_preview";
        let review = if preview {
            let text = control["text"].as_str().filter(|s| s.starts_with('!')).ok_or(REFUSED)?;
            let command = text.trim_start_matches('!').trim();
            if command.is_empty()
                || command.len() > 16384
                || command.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n') || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                || privacy::sensitive(command)
            {
                return Err("Enter a non-empty command without credentials or hidden control characters.".into());
            }
            Review { ticket: sessions::new_ticket(), created: Instant::now(), cwd: self.cwd.clone(), session: self.session_id.clone(), command: command.into(), keep: !text.starts_with("!!") }
        } else {
            pending
                .filter(|review| control["ticket"] == review.ticket && review.session == self.session_id && review.cwd == self.cwd && review.created.elapsed() < Duration::from_secs(120))
                .ok_or(EXPIRED)?
        };
        let trusted = self.trust_for_run.as_ref() == Some(&crate::agent::prompt::trust_root(&self.cwd));
        let fresh = settings::load_in(&self.home, &self.cwd, trusted).map_err(|_| TRUST)?;
        if let Some(reason) = crate::tools::guard::bash(&review.command, &self.cwd) {
            return Err(reason);
        }
        let tool = crate::process::Shell::active().tool();
        let subjects = std::slice::from_ref(&review.command);
        for settings in [&self.settings, &fresh] {
            if !trusted && !settings.trusts(&self.cwd) {
                return Err(TRUST.into());
            }
            if matches!(permissions::verdict(&settings.permissions, tool, subjects, &self.cwd), Some(Verdict::Deny(_)))
                || settings.before_tool.iter().any(|hook| permissions::rule_matches(&hook.matches, tool, subjects, &self.cwd, false))
            {
                return Err(REFUSED.into());
            }
        }
        if preview {
            let result = json!({"ticket":review.ticket, "cwd":review.cwd, "command":review.command, "keep":review.keep});
            self.window_sessions.shells.insert(client, review);
            return Ok(result);
        }
        self.start(Command::Bash { command: review.command, keep: review.keep });
        if self.working.is_none() {
            return Err("The session could not start the command.".into());
        }
        Ok(json!({"started":true}))
    }
}
