//! Release idle local agents only when the persisted native id can resume the same conversation.
use super::{Agent, AppHandle, Arc, HashSet, Mutex, SessionMeta, Sessions, Store};
use std::time::Duration;

pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    if let Err(error) = std::thread::Builder::new().name("ade-hibernate".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let mut released = Vec::new();
            let _ = sweep(&mut app.state::<Mutex<Store>>().lock().unwrap(), &app.state::<Sessions>(), None, &mut released);
            // Closing a process may wait for a protocol reply. Hold no store or live-map lock.
            drop(released);
        }
    }) {
        eprintln!("ade: agent hibernation timer could not start: {error}");
    }
}

fn protected(store: &Store, active: &HashSet<String>) -> HashSet<String> {
    let mut held = active.clone();
    for id in active {
        let mut next = id.to_string();
        while let Some(meta) = store.session(&next) {
            let parent = if meta.side { meta.forked_from } else { meta.parent };
            if parent.is_empty() || !held.insert(parent.clone()) {
                break;
            }
            next = parent;
        }
    }
    held
}

fn eligible(meta: &SessionMeta) -> bool {
    !meta.private && !meta.agent_session.is_empty() && !meta.working && meta.remote_host().is_none()
}

/// Manual sleep skips the idle timer and visibility check, never the resume or activity guards.
#[tauri::command]
pub async fn sleep_project(app: AppHandle, path: String) -> Result<usize, String> {
    crate::shell::task::spawn_blocking(move || {
        let mut released = Vec::new();
        sweep(&mut app.state::<Mutex<Store>>().lock().unwrap(), &app.state::<Sessions>(), Some(&path), &mut released)?;
        let count = released.len();
        drop(released);
        Ok(count)
    })
    .await
    .map_err(|_| "Could not put this project to sleep.".to_string())?
}

fn sweep(store: &mut Store, sessions: &Sessions, project: Option<&str>, release: &mut Vec<Arc<Agent>>) -> Result<(), String> {
    let shown = sessions.shown.lock().unwrap();
    let mut all = sessions.live.lock().unwrap();
    if all.is_empty() && project.is_none() {
        return Ok(());
    }
    let mut active = store.running().clone();
    for (id, live) in all.iter() {
        let state = live.state.lock().unwrap();
        if state.turn.open || !state.turn.requests().is_empty() || state.turn.gate().is_some() || !state.agent_calls.is_empty() {
            active.insert(id.clone());
        }
    }
    let held = protected(store, &active);
    if let Some(path) = project {
        if path.is_empty() {
            return Err("Choose a project first.".into());
        }
        // Check the entire project before retiring its first worker, including a child in another checkout.
        for meta in store.sessions().into_iter().filter(|meta| meta.project() == path) {
            if held.contains(&meta.id) || meta.working {
                return Err("Wait for the current turn to finish before putting this project to sleep.".into());
            }
            if let Some(live) = all.get(&meta.id)
                && (live.starting.lock().unwrap().is_some() || live.cancel.lock().unwrap().is_some() || !live.events.is_empty())
            {
                return Err("A session is still busy. Try again when it finishes.".into());
            }
        }
    }
    let mut failure = None;
    all.retain(|id, live| {
        if project.is_some_and(|path| store.session(id).is_none_or(|meta| meta.project() != path)) {
            return true;
        }
        if held.contains(id) || (project.is_none() && shown.values().any(|shown| shown == id)) {
            *live.last_active.lock().unwrap() = std::time::Instant::now();
            return true;
        }
        let elapsed = live.last_active.lock().unwrap().elapsed();
        if (project.is_none() && elapsed < Duration::from_secs(60))
            || Arc::strong_count(live) != 1
            || !live.events.is_empty()
            || live.starting.lock().unwrap().is_some()
            || live.cancel.lock().unwrap().is_some()
        {
            return true;
        }
        let mut slot = live.agent.lock().unwrap();
        let Some(agent) = slot.as_ref() else {
            return true;
        };
        if Arc::strong_count(agent) != 1
            || !match agent.as_ref() {
                Agent::Acp(acp) => acp.can_resume(),
                Agent::Codex(_) => true,
                Agent::Attach(_) | Agent::Terminal(_) => false,
            }
        {
            return true;
        }
        let Some(mut meta) = store.session(id) else {
            return true;
        };
        if !eligible(&meta) || (project.is_none() && elapsed < store.settings(Some(meta.project())).hibernate_after()) {
            return true;
        }
        // Give an opted-in Claude bridge its one-hour cache window before retiring it.
        if project.is_none()
            && elapsed < Duration::from_secs(3600)
            && matches!(agent.as_ref(), Agent::Acp(_))
            && super::agents::known(&meta.command).is_some_and(|known| known.name == "Claude Code")
            && crate::providers::profile::compact_before_expiry(store, &meta.account)
        {
            return true;
        }
        meta.asleep = true;
        if let Err(error) = store.save_session(meta) {
            failure = Some(error);
            return true;
        }
        live.events.close();
        release.push(slot.take().unwrap());
        false
    });
    drop(all);
    drop(shown);
    if project.is_some()
        && let Some(error) = failure
    {
        return Err(error);
    }
    Ok(())
}
