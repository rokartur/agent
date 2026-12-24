//! Explicit native ACP history import. The reader never runs during status probes.
use super::{RunPath, catalog, probe};
use ade_core::agents::acp::history::{Listing, manage};
use ade_core::event::{Event, Record};
use ade_core::store::{self, SessionMeta, Store};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::State;

#[derive(Serialize)]
pub struct NativeSession {
    id: String,
    title: String,
    updated: String,
    thread: Option<String>,
    can_delete: bool,
}

fn target(store: &Store, provider: &str, account: &str, cwd: &str) -> Result<SessionMeta, String> {
    if !ade_core::projects::named(store).iter().any(|(_, path)| path == cwd) || !std::path::Path::new(cwd).is_dir() {
        return Err("Choose an existing local project.".into());
    }
    let entry = catalog::view(store)
        .providers
        .into_iter()
        .find(|p| p.id == provider && p.run == RunPath::Acp && p.project_enabled.get(cwd).copied().unwrap_or(p.enabled))
        .ok_or("Choose an enabled ACP provider.")?;
    if !account.is_empty() && (!entry.accounts_supported || !entry.accounts.iter().any(|name| name == account)) {
        return Err("Choose an account of this provider.".into());
    }
    let meta = SessionMeta { cwd: cwd.into(), command: entry.command, account: account.into(), ..SessionMeta::default() };
    let (command, _) = crate::ipc::launch_of(store, &meta);
    if command != entry.runs || catalog::run_path(&command) != RunPath::Acp {
        return Err("The project overrides this agent command. Choose a project using the configured ACP provider.".into());
    }
    Ok(meta)
}

fn imported(store: &Store, source: &SessionMeta) -> HashMap<String, String> {
    store
        .sessions()
        .into_iter()
        .filter(|s| !s.private && !s.archived && !s.agent_session.is_empty() && s.cwd == source.cwd && s.account == source.account && crate::ipc::command_of(s) == source.command)
        .map(|s| (s.agent_session, s.id))
        .collect()
}

// Serialize imports and deletes across settings windows without holding the store across awaits.
static CHANGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct Changing;
impl Drop for Changing {
    fn drop(&mut self) {
        CHANGING.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[tauri::command]
pub async fn provider_sessions(store: State<'_, Mutex<Store>>, provider: String, account: String, cwd: String, selection: Option<String>, remove: Option<bool>) -> Result<Vec<NativeSession>, String> {
    let remove = remove.unwrap_or(false);
    let _changing = if selection.is_some() {
        if CHANGING.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return Err("Another session import or deletion is in progress.".into());
        }
        Some(Changing)
    } else {
        None
    };
    let (mut meta, command, launch) = {
        let store = store.lock().unwrap();
        let meta = target(&store, &provider, &account, &cwd)?;
        if remove && store.sessions().iter().any(|row| Some(&row.agent_session) == selection.as_ref() && crate::ipc::command_of(row) == meta.command && row.account == meta.account) {
            return Err("This session is linked to an ADE thread. Keep its native history to resume it.".into());
        }
        let (command, launch) = crate::ipc::launch_of(&store, &meta);
        (meta, command, launch)
    };
    ade_core::agents::check_consent(&command, &launch, &cwd)?;
    let read = manage(&command, &launch.env, &cwd, selection.as_deref(), remove, launch.negotiate_v2);
    let Listing { sessions: list, events, can_delete } =
        probe::within(Duration::from_secs(60), "The agent took too long to read session history.".into(), read).await.map_err(|message| ade_core::log::redact(&message))?;
    let mut store = store.lock().unwrap();
    let current = target(&store, &provider, &account, &cwd)?;
    let (now, settings) = crate::ipc::launch_of(&store, &current);
    if current.command != meta.command || command != now || settings.env != launch.env {
        return Err("Provider settings changed. List sessions again.".into());
    }
    let mut known = imported(&store, &meta);
    if let Some(id) = selection.filter(|_| !remove) {
        let selected = list.iter().find(|row| row.id == id).ok_or_else(|| format!("Unknown session {id}"))?;
        if let std::collections::hash_map::Entry::Vacant(slot) = known.entry(id.clone()) {
            meta.id = crate::ipc::new_id();
            meta.title = if selected.title.trim().is_empty() { id.clone() } else { selected.title.clone() };
            meta.agent_session = id;
            meta.updated = store::now_ms();
            let (mut log, _) = store.open_session(&meta.id)?;
            let records = records(events, meta.updated);
            log.append(&records)?;
            log.sync()?;
            slot.insert(meta.id.clone());
            store.save_session(meta)?;
        }
    }
    Ok(list.into_iter().map(|row| NativeSession { can_delete, thread: known.remove(&row.id), id: row.id, title: row.title, updated: row.updated }).collect())
}

/// ACP replays message chunks without the live turn boundaries ADE records itself.
fn records(events: Vec<Event>, at: u64) -> Vec<Record> {
    let mut rows = Vec::new();
    let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
    let mut in_turn = false;
    for event in events {
        if matches!(event, Event::User { .. }) {
            if in_turn {
                rows.push(end());
            }
            rows.push(event);
            rows.push(Event::TurnStart);
            in_turn = true;
        } else {
            rows.push(event);
        }
    }
    if in_turn {
        rows.push(end());
    }
    (0..).zip(rows).map(|(seq, event)| Record { seq, at, event }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_has_complete_turns_without_one_turn_per_answer_chunk() {
        let prompt = || Event::User { text: "question".into(), attachments: Vec::new() };
        let chunk = || Event::AgentText { text: "ok".into() };
        let rows = records(vec![prompt(), chunk(), chunk(), prompt(), chunk()], 11);
        assert_eq!(rows.len(), 9);
        assert!(rows.iter().enumerate().all(|(index, row)| row.at == 11 && row.seq == index as u64));
        assert!(matches!(rows[1].event, Event::TurnStart));
        assert!(matches!(rows[4].event, Event::TurnEnd { .. }));
        assert!(matches!(rows[6].event, Event::TurnStart));
        assert!(matches!(rows[8].event, Event::TurnEnd { .. }));
    }
}
