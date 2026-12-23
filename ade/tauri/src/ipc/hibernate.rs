//! Release idle local agents only when the persisted native id can resume the same conversation.
use super::{Agent, AppHandle, Arc, HashSet, Manager, Mutex, SessionMeta, Sessions, Store};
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
    tauri::async_runtime::spawn_blocking(move || {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_sleep_checks_running_descendants_outside_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let sessions = Sessions::default();
        for (id, cwd, parent) in [("owner", "/repo", ""), ("child", "/other", "owner")] {
            store.save_session(SessionMeta { id: id.into(), cwd: cwd.into(), parent: parent.into(), ..SessionMeta::default() }).unwrap();
        }
        store.set_running("child", true);
        let mut released = Vec::new();
        assert!(sweep(&mut store, &sessions, Some("/repo"), &mut released).is_err());
        sweep(&mut store, &sessions, Some("/unrelated"), &mut released).unwrap();
        assert!(released.is_empty());
        store.set_running("child", false);
        sweep(&mut store, &sessions, Some("/repo"), &mut released).unwrap();
        assert!(released.is_empty());
    }
    #[test]
    fn a_session_whose_agents_still_run_after_its_turn_stays_awake() {
        use ade_core::event::{Event, Record};
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let meta = SessionMeta { id: "owner".into(), cwd: "/repo".into(), agent_session: "native".into(), ..SessionMeta::default() };
        store.save_session(meta.clone()).unwrap();
        let agents = |status: &str| Event::Agents { id: "call".into(), name: "harvest".into(), task: "wf-1".into(), status: status.into(), phases: Vec::new(), agents: Vec::new() };
        let end = Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        let records = |events: Vec<Event>| events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 0, event }).collect::<Vec<_>>();
        let state = super::super::SessionState::new(records(vec![Event::TurnStart, agents("running"), end]), false, String::new());
        assert!(!state.turn.open);
        let sessions = Sessions::default();
        let live = Arc::new(super::super::Live::new(&store.root, &meta, async_channel::unbounded().0, state, super::super::peers::Inbox::new(&meta, &[])));
        sessions.live.lock().unwrap().insert("owner".into(), live.clone());

        let long_ago = std::time::Instant::now().checked_sub(Duration::from_secs(7200)).unwrap();
        let mut released = Vec::new();
        *live.last_active.lock().unwrap() = long_ago;
        assert!(sweep(&mut store, &sessions, Some("/repo"), &mut released).is_err());
        sweep(&mut store, &sessions, None, &mut released).unwrap();
        assert!(live.last_active.lock().unwrap().elapsed() < Duration::from_secs(60), "the wait starts again once the agents end");

        live.state.lock().unwrap().apply(&mut records(vec![agents("completed")]), false);
        *live.last_active.lock().unwrap() = long_ago;
        sweep(&mut store, &sessions, Some("/repo"), &mut released).unwrap();
        sweep(&mut store, &sessions, None, &mut released).unwrap();
        assert!(live.last_active.lock().unwrap().elapsed() >= Duration::from_secs(7200));
    }
    #[test]
    fn held_workers_and_side_threads_protect_their_parents() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let parent = SessionMeta { id: "parent".into(), agent_session: "native".into(), ..SessionMeta::default() };
        let child = SessionMeta { id: "child".into(), parent: "parent".into(), ..SessionMeta::default() };
        let side = SessionMeta { id: "side".into(), side: true, forked_from: "child".into(), ..SessionMeta::default() };
        assert!(eligible(&parent));
        assert!(!eligible(&child));
        assert_eq!(store.settings(None).hibernate_after(), Duration::from_secs(1800));
        for session in [parent, child, side] {
            store.save_session(session).unwrap();
        }
        let held = protected(&store, &HashSet::from(["side".into()]));
        assert_eq!(held, HashSet::from(["parent".into(), "child".into(), "side".into()]));
        assert!(protected(&store, &HashSet::new()).is_empty());
    }
}
