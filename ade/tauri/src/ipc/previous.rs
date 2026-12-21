//! A /clear link is a reference to an existing ADE thread. The writable history,
//! the boundary and the old file contents stay with their respective CLI journals.

use super::*;
use ade_core::agents::attach;
use serde::Deserialize;
use std::collections::VecDeque;

const STALE: &str = "The earlier conversation is unavailable or has changed. Open the saved session from /resume instead.";
const MAX_ROWS: usize = 250;
const MAX_CHARS: usize = 128 * 1024;
const MAX_PATCH: usize = 3 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize, specta::Type)]
pub struct PreviousHistory {
    pub rows: Vec<PreviousRow>,
    pub truncated: bool,
    pub changes: Option<PreviousChanges>,
}

#[derive(Debug, Deserialize, Serialize, specta::Type)]
pub struct PreviousChanges {
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Deserialize, Serialize, specta::Type)]
pub struct PreviousRow {
    pub role: PreviousRole,
    pub text: String,
}

#[derive(Debug, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum PreviousRole {
    User,
    Assistant,
}

fn saved(meta: &SessionMeta) -> bool {
    !meta.private && agents::attaches(&meta.command) && !attach::private_command(&meta.command) && !meta.agent_session.is_empty()
}

fn folder(meta: &SessionMeta) -> Option<&str> {
    if attach::host(&meta.command).is_some() { meta.remote_cwd() } else { Some(&meta.cwd) }
}

fn matches_source(previous: &Value, source: &SessionMeta) -> bool {
    saved(source) && previous["session"] == source.agent_session && folder(source).is_some_and(|cwd| previous["cwd"] == cwd)
}

/// Confirmation and opening the new conversation are separate IPC requests.
/// A page-supplied source id alone must never establish this link.
#[derive(Default)]
pub(crate) struct Confirmations(VecDeque<(String, String, String)>);

impl Confirmations {
    pub(super) fn note(&mut self, source: &SessionMeta, reply: &Value) {
        let Some(next) = reply["session"].as_str() else { return };
        if !matches_source(&reply["previous"], source) || next == source.agent_session || reply["cwd"] != reply["previous"]["cwd"] {
            return;
        }
        if self.0.len() >= 32 {
            self.0.pop_front();
        }
        self.0.push_back((source.id.clone(), source.agent_session.clone(), next.to_owned()));
    }

    pub(crate) fn contains(&self, source: &SessionMeta, target: &str) -> bool {
        saved(source) && self.0.iter().any(|(id, session, next)| id == &source.id && session == &source.agent_session && next == target)
    }

    pub(crate) fn opened(&mut self, source: &SessionMeta, target: &str) {
        self.0.retain(|(id, session, next)| id != &source.id || session != &source.agent_session || next != target);
    }
}

pub(super) fn is_confirmation(request: &Value) -> bool {
    request["method"] == "command" && request["text"].as_str().and_then(|line| line.trim().strip_prefix("/clear confirm ")).is_some_and(|ticket| ticket.parse::<u64>().is_ok())
}

pub(crate) fn source(store: &Store, meta: &SessionMeta) -> Option<SessionMeta> {
    if !saved(meta) {
        return None;
    }
    let earlier = store.session(meta.extra.get("previous_ade")?.as_str()?)?;
    (saved(&earlier) && earlier.id != meta.id && earlier.agent_session != meta.agent_session && attach::host(&earlier.command) == attach::host(&meta.command)).then_some(earlier)
}

fn projection(previous: Value, earlier: &SessionMeta) -> Result<PreviousHistory, String> {
    if !matches_source(&previous, earlier) {
        return Err(STALE.into());
    }
    let mut history: PreviousHistory = serde_json::from_value(previous).map_err(|_| STALE)?;
    if history.rows.len() > MAX_ROWS || history.rows.iter().map(|row| row.text.chars().count()).sum::<usize>() > MAX_CHARS {
        return Err(STALE.into());
    }
    for row in &mut history.rows {
        row.text = ade_core::log::redact(&row.text);
    }
    if let Some(changes) = history.changes.as_mut() {
        if changes.text.len() > MAX_PATCH {
            return Err(STALE.into());
        }
        changes.text = ade_core::log::redact(&changes.text);
    }
    Ok(history)
}

/// Only ask the *current* connection about its own saved predecessor. Never run
/// another process or accept a path, a source id or a history cutoff from the page.
#[tauri::command]
pub async fn previous_history(app: AppHandle, id: String) -> Result<PreviousHistory, String> {
    let store = app.state::<Mutex<Store>>();
    let (meta, launch, live) = prepare(&app, &id)?;
    let earlier = source(&store.lock().unwrap(), &meta).ok_or(STALE)?;
    let adapter = agent(&live, &meta, &launch).await?;
    let Agent::Attach(attach) = &*adapter else { return Err(STALE.into()) };
    let mut reply = attach.control(json!({"method":"previous"})).await.map_err(|error| ade_core::log::redact(&error))?;
    let store = store.lock().unwrap();
    let current = store.session(&id).ok_or(STALE)?;
    let source = source(&store, &current).ok_or(STALE)?;
    if live.events.is_closed()
        || current.agent_session != meta.agent_session
        || attach::host(&current.command) != attach::host(&meta.command)
        || source.id != earlier.id
        || source.agent_session != earlier.agent_session
    {
        return Err(STALE.into());
    }
    drop(store);
    projection(reply["previous"].take(), &source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original() -> SessionMeta {
        SessionMeta { id: "first".into(), command: vec!["agent".into(), "serve".into()], cwd: "/project".into(), agent_session: "abc".into(), ..SessionMeta::default() }
    }

    #[test]
    fn only_a_confirmed_saved_fresh_session_can_link_to_the_original() {
        assert!(is_confirmation(&json!({"method":"command","text":"/clear confirm 4343"})));
        assert!(!is_confirmation(&json!({"method":"command","text":"/clone confirm 4343"})));
        let mut source = original();
        let mut links = Confirmations::default();
        let receipt = json!({"session":"next","cwd":"/project","previous":{"session":"abc","cwd":"/project"}});
        links.note(&source, &receipt);
        assert!(links.contains(&source, "next"));
        assert!(!links.contains(&source, "other"));
        source.private = true;
        assert!(!links.contains(&source, "next"));
        source.private = false;
        links.opened(&source, "next");
        assert!(!links.contains(&source, "next"));
        source.agent_session = "another".into();
        links.note(&source, &receipt);
        assert!(!links.contains(&source, "next"));
    }

    #[test]
    fn previous_messages_are_read_only_bounded_and_never_accepted_from_another_source() {
        let source = original();
        let mut prior = json!({"session":"abc","cwd":"/project","truncated":false,"rows":[{"role":"user","text":"old prompt"},{"role":"assistant","text":"old answer"}]});
        assert_eq!(projection(prior.clone(), &source).unwrap().rows.len(), 2);
        prior["rows"][1]["role"] = json!("tool");
        assert!(projection(prior.clone(), &source).is_err());
        prior["rows"] = json!([{"role":"user","text":"x".repeat(MAX_CHARS+1)}]);
        assert!(projection(prior.clone(), &source).is_err());
        prior["rows"] = json!([]);
        prior["session"] = json!("other");
        assert!(projection(prior, &source).is_err());
    }
}
