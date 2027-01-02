//! A thread whose agent waits on background work it named is busy between turns too, and shows as Waiting. `Live::hold`
//! is the one place that says so: the sidebar, the bell, the computer's wake and the question on quit all follow it.
//! `refresh` tells the store, whose `busy` is what may not be moved, settled, put to sleep or deleted.
use super::*;
use ade_core::waits::{Hold, Marked, SETTLES_IN};
use std::time::Instant;

const GONE: &str = "This thread has no running agent.";
const UNSUPPORTED: &str = "This agent cannot mark background work to wait on.";
/// The agent's process can name a new command a moment after its model asks to wait on it.
const NAMED_WITHIN: Duration = Duration::from_secs(5);

impl Live {
    pub(super) fn hold(&self) -> Option<Hold> {
        if self.moving.lock().unwrap().is_some() {
            return Some(Hold::Work);
        }
        let runs = self.agent.lock().unwrap().as_deref().is_some_and(|agent| !matches!(agent, Agent::Attach(attach) if attach.closed()));
        if runs { self.waits.lock().unwrap().hold(Instant::now()) } else { None }
    }
}

impl Sessions {
    /// Whether session `id` is on its way to a worktree: a message sent now waits until it is there.
    pub(crate) fn moving(&self, id: &str) -> bool {
        self.live.lock().unwrap().get(id).is_some_and(|live| live.moving.lock().unwrap().is_some())
    }

    /// The sessions whose agent waits on background work while none of their turns, `running`, is open.
    pub(crate) fn awaiting<T: FromIterator<String>>(&self, running: &HashSet<String>) -> T {
        self.live.lock().unwrap().iter().filter(|(id, live)| !running.contains(*id) && live.hold().is_some()).map(|(id, _)| id.clone()).collect()
    }
}

/// Session `id` waits on the background work `ids` of its agent, or no longer does without `waiting`.
pub(crate) fn mark(app: &AppHandle, id: &str, ids: &[String], waiting: bool, needs_user: bool) -> Result<Marked, String> {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned().ok_or(GONE)?;
    let agent = live.agent.lock().unwrap().clone().ok_or(GONE)?;
    if !agent.names_background() {
        return Err(UNSUPPORTED.into());
    }
    let asked = agent.read_background();
    drop(agent);
    let deadline = Instant::now() + NAMED_WITHIN;
    while waiting && Instant::now() < deadline && !ids.iter().all(|id| live.waits.lock().unwrap().knows(id)) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let (marked, over) = {
        let mut waits = live.waits.lock().unwrap();
        let waited = waits.waited();
        (waits.mark(ids, waiting, needs_user, Instant::now()), waited && !waits.waited())
    };
    if marked.matched.is_empty() {
        asked?;
    }
    if over {
        settle(app, id, &live);
    }
    refresh(app);
    crate::sidebar::listed(app);
    Ok(marked)
}

/// The recorder's news of all the background work that runs in session `id`.
pub(super) fn changed(app: &AppHandle, id: &str, live: &Arc<Live>, running: Vec<String>) {
    if live.waits.lock().unwrap().update(running, Instant::now()) {
        settle(app, id, live);
    }
}

/// The user stopped session `id`, or its turn failed: it waits on nothing.
pub(super) fn stop(app: &AppHandle, id: &str) {
    let live = app.state::<Sessions>().live.lock().unwrap().get(id).cloned();
    let Some(live) = live else { return };
    live.waits.lock().unwrap().clear();
    refresh(app);
}

/// Brings the store's count of working sessions up to date, and tells the windows when it changed.
pub(super) fn refresh(app: &AppHandle) {
    let changed = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let awaiting = app.state::<Sessions>().awaiting(&HashSet::new());
        store.set_awaiting(awaiting)
    };
    if changed {
        crate::sidebar::listed(app);
    }
}

/// The last awaited work ended. Unless the agent starts a turn on its own about it, the thread is done now.
fn settle(app: &AppHandle, id: &str, live: &Arc<Live>) {
    let (app, id, live) = (app.clone(), id.to_owned(), Arc::downgrade(live));
    std::thread::spawn(move || {
        std::thread::sleep(SETTLES_IN + Duration::from_millis(50));
        let Some(live) = live.upgrade() else { return };
        if live.hold().is_some() {
            return;
        }
        if let Err(error) = finished(&app, &id, &live) {
            eprintln!("ade: a thread that waited was not marked finished: {}", ade_core::log::redact(&error));
        }
        refresh(&app);
        crate::sidebar::listed(&app);
    });
}

/// The reply came while the user looked, but the work ended after they left.
fn finished(app: &AppHandle, id: &str, live: &Arc<Live>) -> Result<(), String> {
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let sessions = app.state::<Sessions>();
    let current = sessions.live.lock().unwrap().get(id).is_some_and(|active| Arc::ptr_eq(active, live));
    if !current || store.running().contains(id) || sessions.is_shown(id) {
        return Ok(());
    }
    let state = live.state.lock().unwrap();
    let Some(mut meta) = store.session(id).filter(|meta| !meta.unread && !state.turn.open && state.latest.readable) else { return Ok(()) };
    drop(state);
    meta.unread = true;
    store.save_session(meta)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const AGENT: &str = r#"read -r line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}'
read -r line; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}'
cat > /dev/null"#;

    #[test]
    fn a_thread_between_turns_waits_while_its_agent_does_and_not_for_a_dev_server() {
        let (root, meta) = (tempfile::tempdir().unwrap(), SessionMeta { id: "s".into(), ..Default::default() });
        let (sessions, _) = Sessions::with_a_turn_in_the_recorders_hand(root.path(), &meta);
        let live = sessions.live.lock().unwrap()["s"].clone();
        let (events, _received) = async_channel::unbounded();
        let command = ["sh", "-c", AGENT].map(String::from);
        let agent = crate::shell::task::block_on(agents::start(&command, &agents::Launch::default(), ".", "", events)).unwrap();
        *live.agent.lock().unwrap() = Some(Arc::new(agent));
        let none = HashSet::new();
        let shown = || (sessions.statuses(&none).get("s").copied(), sessions.awaiting::<Vec<String>>(&none).len());
        let mark = |id: &str, waiting, needs_user| live.waits.lock().unwrap().mark(&[id.to_owned()], waiting, needs_user, Instant::now());

        live.waits.lock().unwrap().update(["server", "build"].map(String::from), Instant::now());
        assert_eq!(shown(), (None, 0), "nobody waits on the dev server");
        mark("build", true, false);
        assert_eq!(shown(), (Some(Status::Waiting), 1));
        assert!(sessions.awaiting::<Vec<String>>(&HashSet::from(["s".to_owned()])).is_empty(), "its own turn is what works");
        mark("build", true, true);
        assert_eq!(shown(), (Some(Status::NeedsYou), 1));
        let ended = Instant::now().checked_sub(SETTLES_IN).unwrap();
        assert!(live.waits.lock().unwrap().update(["server".to_owned()], ended));
        assert_eq!(shown(), (None, 0), "the build ended");
        mark("server", true, false);
        *live.agent.lock().unwrap() = None;
        assert_eq!(shown(), (None, 0), "an agent that is gone waits on nothing");
    }

    /// Answers every request but a prompt, which ends only when it is cancelled.
    const PROMPTED: &str = r#"n=0
say() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$1" "$2"; }
while read -r line; do
  case "$line" in
    *'"session/cancel"'*) say "$n" '{"stopReason":"cancelled"}' ;;
    *'"initialize"'*) n=$((n+1)); say "$n" '{"protocolVersion":1,"agentCapabilities":{}}' ;;
    *'"id"'*) n=$((n+1)); case "$line" in *'"session/prompt"'*) ;; *) say "$n" '{"sessionId":"s"}' ;; esac ;;
  esac
done"#;

    #[test]
    fn a_turn_replaced_by_the_next_message_leaves_what_the_thread_waits_on() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path()).unwrap();
        let command = ["sh", "-c", PROMPTED].map(String::from).to_vec();
        store.save_session(SessionMeta { id: "s".into(), cwd: root.path().to_string_lossy().into_owned(), command, ..Default::default() }).unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        app.manage(crate::browser::Browsers::default());
        app.manage(crate::diagnostics::init(&app, root.path(), false));
        let live = || app.state::<Sessions>().live.lock().unwrap().get("s").cloned();
        for (replace, left) in [(true, true), (false, false)] {
            let turn = crate::shell::task::spawn(send_prompt(app.clone(), "s".into(), "Build it".into(), Vec::new()));
            ade_core::workspace::test_support::wait_for("the turn", || live().is_some_and(|live| live.state.lock().unwrap().turn.open));
            let live = live().unwrap();
            live.waits.lock().unwrap().update(["build".to_owned()], Instant::now());
            live.waits.lock().unwrap().mark(&["build".to_owned()], true, false, Instant::now());
            cancel_turn(app.clone(), "s".into(), Some(replace)).unwrap();
            assert_eq!(crate::shell::task::block_on(turn).unwrap().unwrap(), "cancelled");
            ade_core::workspace::test_support::wait_for("the end of the turn", || !live.state.lock().unwrap().turn.open && live.events.is_empty());
            // The recorder looks at the waits after it saved the end.
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(live.hold().is_some(), left, "replaced: {replace}");
        }
    }
}
