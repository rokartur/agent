//! An ACP terminal belongs to the adapter which created it. Only a command
//! still running when that adapter finishes its turn can wake this chat.
use super::*;
use ade_core::wake::{Reaction, WATCH_LIMIT_MS};
use std::collections::VecDeque;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Notes {
    last: u64,
    pending: VecDeque<(u64, String)>,
}

impl Notes {
    // Rebuild only locally recorded notes. The CLI owns its own follow-ups.
    pub(super) fn restore(records: &[Record]) -> Self {
        let mut notes = Self::default();
        let start = records.iter().rposition(|r| matches!(r.event, Event::User { .. } | Event::Replay | Event::Handoff { .. })).map_or(0, |i| i + 1);
        for r in &records[start..] {
            if let Event::Woke { kind, text, context: true } = &r.event
                && !kind.starts_with("cli:")
            {
                notes.push(text.clone());
            }
        }
        notes
    }
    fn push(&mut self, mut text: String) {
        const LIMIT: usize = 64 << 10;
        text.truncate(event::floor_char_boundary(&text, text.len().min(LIMIT)));
        self.last += 1;
        self.pending.push_back((self.last, text));
        while self.pending.len() > 64 || self.pending.iter().map(|(_, text)| text.len()).sum::<usize>() > LIMIT {
            self.pending.pop_front();
        }
    }
    pub(super) fn prepend(&self, blocks: &mut Vec<Value>) -> u64 {
        if !self.pending.is_empty() {
            let notes = self.pending.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join("\n");
            blocks.insert(0, json!({"type":"text","text":format!("Since your last turn:\n{notes}")}));
        }
        self.last
    }
    pub(super) fn delivered(&mut self, through: u64) {
        self.pending.retain(|(n, _)| *n > through);
    }
}

pub(crate) fn wake_up(app: &AppHandle, store: &Store, id: &str, kind: &str, text: String, reaction: Reaction) -> Result<(), String> {
    if reaction == Reaction::Ignore {
        return Ok(());
    }
    let meta = store.session(id).ok_or("The session is no longer available.")?;
    peers::require_target(&meta)?;
    if transfer::stored(&meta).is_some() {
        return Err("The session has moved.".into());
    }
    let live = live(app, store, id)?;
    let context = reaction == Reaction::Context;
    live.events.try_send(Event::Woke { kind: kind.into(), text: text.clone(), context }).map_err(|_| "Session closed")?;
    if context {
        // Publish to the next prompt before releasing the store lock, even if
        // the recorder has not yet drained the event above.
        live.state.lock().unwrap().wake_notes.push(text);
        Ok(())
    } else {
        // Never expand thread mentions, slash or shell actions from PTY output.
        peers::enqueue(app, id, &live, text)
    }
}

pub(super) fn watch_commands(app: &AppHandle, store: &Store, id: &str, live: &Arc<Live>) {
    let Some(meta) = store.session(id) else {
        return;
    };
    if peers::require_target(&meta).is_err() || meta.side || transfer::stored(&meta).is_some() {
        return;
    }
    let agent = live.agent.lock().unwrap().clone();
    let Some(Agent::Acp(acp)) = agent.as_deref() else {
        return;
    };
    let app = app.clone();
    let started = Instant::now();
    let owner = Arc::downgrade(live);
    let id = id.to_owned();
    acp.watch_commands(move |terminal, code| {
        if started.elapsed() >= Duration::from_millis(WATCH_LIMIT_MS) {
            return;
        }
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let Some(current) = store.session(&id) else {
            return;
        };
        if current.cwd != meta.cwd
            || current.project() != meta.project()
            || current.command != meta.command
            || current.account != meta.account
            || current.agent_session != meta.agent_session
            || current.side
            || current.private
            || current.archived
            || current.remote_host().is_some()
            || transfer::stored(&current).is_some()
        {
            return;
        }
        if let Some(active) = app.state::<Sessions>().live.lock().unwrap().get(&id) {
            if !owner.ptr_eq(&Arc::downgrade(active)) || active.state.lock().unwrap().turn.open {
                return;
            }
        } else if !current.asleep {
            return;
        }
        let reaction = store.settings(Some(current.project())).wake.command;
        if reaction == Reaction::Ignore {
            return;
        }
        let command = terminal.name.split_once(": ").map_or(terminal.name.as_str(), |(_, s)| s);
        let text = format!("The background command `{command}` exited with code {code}. Its last lines:\n{}", terminal.command_tail());
        if let Err(error) = wake_up(&app, &store, &id, "command", text, reaction)
            && let Some(live) = owner.upgrade()
        {
            let _ = live.events.try_send(Event::Notice { text: format!("Could not deliver the command result: {error}") });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_notes_are_not_repeated_and_late_results_wait_for_the_next_prompt() {
        let note = |kind: &str, text: &str| Event::Woke { kind: kind.into(), text: text.into(), context: true };
        let records = [
            note("command", "old"),
            Event::User { text: "sent".into(), attachments: vec![] },
            note("checks", "CI"),
            note("command", "done"),
            note("cli:follow", "duplicate"),
            Event::Woke { kind: "schedule".into(), text: "react".into(), context: false },
        ]
        .into_iter()
        .enumerate()
        .map(|(i, event)| Record { seq: i as u64, at: 1, event })
        .collect::<Vec<_>>();
        let mut notes = Notes::restore(&records);
        let mut prompt = vec![json!({"type":"text","text":"ask"})];
        let through = notes.prepend(&mut prompt);
        assert_eq!(prompt[0]["text"], "Since your last turn:\nCI\ndone");
        assert_eq!(prompt[1]["text"], "ask");
        notes.push("arrived later".into());
        notes.delivered(through);
        let mut next = vec![];
        let last = notes.prepend(&mut next);
        assert_eq!(next[0]["text"], "Since your last turn:\narrived later");
        notes.delivered(last);
        notes.prepend(&mut next);
        assert_eq!(next.len(), 1);
    }
}
