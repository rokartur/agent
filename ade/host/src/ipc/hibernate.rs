//! Release idle local agents only when the persisted native id can resume the same conversation.
use super::{Agent, AppHandle, Arc, HashSet, Live, Mutex, SessionMeta, Sessions, Store};
use std::time::{Duration, Instant};

/// An idle thread whose session server is asked to stop. Its agent is taken out and `starting` is set, so whoever needs
/// the thread meanwhile waits for the answer as for an agent that starts.
struct Asked {
    id: String,
    session: String,
    live: Arc<Live>,
    agent: Arc<Agent>,
    _done: async_channel::Sender<()>,
}

pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    if let Err(error) = std::thread::Builder::new().name("ade-hibernate".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(10));
            loop {
                let (mut released, mut asked) = (Vec::new(), None);
                let clients = app.state::<crate::client_access::ClientAccess>();
                let _ = sweep(&mut app.state::<Mutex<Store>>().lock().unwrap(), &app.state::<Sessions>(), None, &|id| clients.shows(id), &mut released, &mut asked);
                // Closing a process may wait for a protocol reply. Hold no store or live-map lock.
                drop(released);
                let Some(asked) = asked else { break };
                let answer = if let Agent::Attach(attach) = &*asked.agent { attach.stop_if_idle(&asked.session) } else { Ok(None) };
                settle(&app.state::<Mutex<Store>>(), &app.state::<Sessions>(), asked, answer);
            }
            super::waits::refresh(&app);
        }
    }) {
        eprintln!("ade: agent hibernation timer could not start: {error}");
    }
}

/// The records stay in memory: a mention, a bot or a search reads the thread as before, and opening it starts a server.
fn settle(store: &Mutex<Store>, sessions: &Sessions, asked: Asked, answer: Result<Option<String>, String>) {
    let Asked { id, live, agent, _done, .. } = asked;
    if let Ok(journal) = answer {
        *live.journal.lock().unwrap() = journal;
        let mut store = store.lock().unwrap();
        // The thread may have got another agent meanwhile.
        let current = sessions.live.lock().unwrap().get(&id).is_some_and(|active| Arc::ptr_eq(active, &live));
        if let Some(mut meta) = store.session(&id).filter(|_| current) {
            meta.asleep = true;
            if let Err(error) = store.save_session(meta) {
                eprintln!("ade: cannot show thread {id} as asleep: {error}");
            }
        }
    } else {
        // Asked again after another whole idle time.
        *live.last_active.lock().unwrap() = Instant::now();
        *live.agent.lock().unwrap() = Some(agent);
    }
    *live.starting.lock().unwrap() = None;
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
        sweep(&mut app.state::<Mutex<Store>>().lock().unwrap(), &app.state::<Sessions>(), Some(&path), &|_| false, &mut released, &mut None)?;
        let count = released.len();
        drop(released);
        Ok(count)
    })
    .await
    .map_err(|_| "Could not put this project to sleep.".to_string())?
}

fn sweep(store: &mut Store, sessions: &Sessions, project: Option<&str>, on_device: &dyn Fn(&str) -> bool, release: &mut Vec<Arc<Agent>>, ask: &mut Option<Asked>) -> Result<(), String> {
    let shown = sessions.shown.lock().unwrap();
    let mut all = sessions.live.lock().unwrap();
    if all.is_empty() && project.is_none() {
        return Ok(());
    }
    let mut active = store.busy();
    for (id, live) in all.iter() {
        let state = live.state.lock().unwrap();
        let background = matches!(live.agent.lock().unwrap().as_deref(), Some(Agent::Attach(attach)) if attach.waiting_on_background());
        if background || state.turn.open || !state.turn.requests().is_empty() || state.turn.gate().is_some() || !state.agent_calls.is_empty() {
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
                return Err("A thread is still busy. Try again when it finishes.".into());
            }
        }
    }
    let mut failure = None;
    all.retain(|id, live| {
        if project.is_some_and(|path| store.session(id).is_none_or(|meta| meta.project() != path)) {
            return true;
        }
        if held.contains(id) || (project.is_none() && (shown.values().any(|shown| shown == id) || on_device(id))) {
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
                Agent::Codex(_) | Agent::Copilot(_) => true,
                // Its server answers for the rest.
                Agent::Attach(attach) => project.is_none() && ask.is_none() && !attach.closed(),
                Agent::Terminal(_) => false,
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
        if matches!(agent.as_ref(), Agent::Attach(_)) {
            // A mode, model or effort in the command would come back over what was picked since.
            let plain = super::launch_of(store, &meta).0.len() == 2;
            if plain && !active.contains(&meta.parent) {
                let (done, waiting) = async_channel::bounded(1);
                *live.starting.lock().unwrap() = Some(waiting);
                *ask = Some(Asked { id: id.clone(), session: meta.agent_session, live: live.clone(), agent: slot.take().unwrap(), _done: done });
            }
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

#[cfg(all(test, unix))]
mod tests {
    use super::super::{SessionState, peers};
    use super::*;
    use ade_core::agents::attach::Attach;

    fn meta(id: &str) -> SessionMeta {
        SessionMeta { id: id.into(), command: vec!["agent".into(), "serve".into()], cwd: "/tmp".into(), agent_session: format!("cli-{id}"), ..SessionMeta::default() }
    }

    /// Threads that have been idle for longer than the setting's minute.
    fn idle(root: &std::path::Path, metas: &[SessionMeta]) -> (Mutex<Store>, Sessions) {
        let mut store = Store::open(root).unwrap();
        store.change_settings(None, |settings| settings.hibernate_minutes = 1).unwrap();
        let sessions = Sessions::default();
        for meta in metas {
            store.save_session(meta.clone()).unwrap();
            let (events, received) = async_channel::unbounded();
            std::mem::forget(received);
            let live = Live::new(root, meta, events, SessionState::new(Vec::new(), true, String::new()), peers::Inbox::new(meta, &[]));
            *live.agent.lock().unwrap() = Some(Arc::new(Agent::Attach(Attach::unanswered(&meta.agent_session))));
            *live.last_active.lock().unwrap() = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
            sessions.live.lock().unwrap().insert(meta.id.clone(), Arc::new(live));
        }
        (Mutex::new(store), sessions)
    }

    fn next(store: &Mutex<Store>, sessions: &Sessions) -> Option<Asked> {
        let mut asked = None;
        sweep(&mut store.lock().unwrap(), sessions, None, &|id| id == "on a phone", &mut Vec::new(), &mut asked).unwrap();
        asked
    }

    #[test]
    fn an_idle_attached_thread_sleeps_once_its_server_stopped_and_stays_attached_when_it_refused() {
        let root = tempfile::tempdir().unwrap();
        let (store, sessions) = idle(root.path(), &[meta("a")]);
        let live = sessions.live.lock().unwrap()["a"].clone();
        assert!(next(&store, &sessions).is_none(), "somebody else holds the thread");
        let weak = Arc::downgrade(&live);
        drop(live);
        let asked = next(&store, &sessions).unwrap();
        assert_eq!(asked.session, "cli-a");
        // A prompt sent now finds no agent and waits for the answer.
        let live = weak.upgrade().unwrap();
        let waiting = live.starting.lock().unwrap().clone().unwrap();
        assert!(live.agent.lock().unwrap().is_none() && !waiting.is_closed());
        drop(live);

        settle(&store, &sessions, asked, Err("refused".into()));
        assert!(waiting.is_closed() && sessions.has_live_agent("a") && !store.lock().unwrap().session("a").unwrap().asleep);
        assert!(next(&store, &sessions).is_none(), "a refusal is not asked again at once");

        *weak.upgrade().unwrap().last_active.lock().unwrap() = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
        let asked = next(&store, &sessions).unwrap();
        settle(&store, &sessions, asked, Ok(Some("sha256:a".into())));
        assert!(!sessions.has_live_agent("a") && store.lock().unwrap().session("a").unwrap().asleep);
        let live = weak.upgrade().unwrap();
        assert!(live.starting.lock().unwrap().is_none(), "the next prompt starts a server");
        assert_eq!(live.journal.lock().unwrap().as_deref(), Some("sha256:a"));
    }

    #[test]
    fn a_thread_that_got_another_agent_during_the_question_is_not_shown_as_asleep() {
        let root = tempfile::tempdir().unwrap();
        let (store, sessions) = idle(root.path(), &[meta("a")]);
        let asked = next(&store, &sessions).unwrap();
        sessions.live.lock().unwrap().clear();
        settle(&store, &sessions, asked, Ok(None));
        assert!(!store.lock().unwrap().session("a").unwrap().asleep);
    }

    #[test]
    fn threads_that_are_shown_private_remote_or_related_to_work_are_not_asked() {
        let on_host = vec!["agent".into(), "serve".into(), "--on".into(), "studio".into()];
        let root = tempfile::tempdir().unwrap();
        let metas = [
            meta("shown"),
            meta("on a phone"),
            SessionMeta { private: true, ..meta("private") },
            SessionMeta { command: on_host, ..meta("remote") },
            SessionMeta { command: ["agent", "serve", "--full-access"].map(String::from).into(), ..meta("flags") },
            SessionMeta { agent_session: String::new(), ..meta("unsaved") },
            SessionMeta { parent: "above".into(), ..meta("busy") },
            meta("above"),
            SessionMeta { parent: "busy".into(), ..meta("below") },
        ];
        let work: [fn(&mut Store); 2] = [|store| store.set_running("busy", true), |store| _ = store.set_awaiting(["busy".to_owned()].into())];
        for (n, works) in work.into_iter().enumerate() {
            let (store, sessions) = idle(&root.path().join(n.to_string()), &metas);
            sessions.shown.lock().unwrap().insert(("main".into(), "view".into()), "shown".into());
            works(&mut store.lock().unwrap());
            assert!(next(&store, &sessions).is_none());
        }
    }

    #[test]
    fn many_idle_threads_are_asked_one_at_a_time() {
        let root = tempfile::tempdir().unwrap();
        let metas: Vec<_> = (0..20).map(|n| meta(&n.to_string())).collect();
        let (store, sessions) = idle(root.path(), &metas);
        let mut asked = 0;
        while let Some(one) = next(&store, &sessions) {
            assert_eq!(sessions.live.lock().unwrap().values().filter(|live| live.starting.lock().unwrap().is_some()).count(), 1);
            settle(&store, &sessions, one, if asked % 2 == 0 { Ok(None) } else { Err("refused".into()) });
            asked += 1;
        }
        assert_eq!(asked, 20);
    }
}
