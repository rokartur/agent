//! Threads of Copilot against core's `fake_server.py`.

use super::*;
use ade_core::workspace::test_support::wait_for;

struct Lab {
    root: tempfile::TempDir,
    app: AppHandle,
}

impl Lab {
    fn new(options: Value) -> Lab {
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("server.py"), include_str!("../../../core/src/agents/copilot/fake_server.py")).unwrap();
        let command = ["env".into(), format!("FAKE={options}"), format!("FAKE_LOG={}", path("calls")), "python3".into(), path("server.py"), "--headless".into(), "--stdio".into()];
        let mut store = Store::open(root.path()).unwrap();
        store.save_session(SessionMeta { id: "s".into(), cwd: root.path().to_string_lossy().into_owned(), command: command.to_vec(), ..Default::default() }).unwrap();
        let (app, _requests) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        app.manage(crate::browser::Browsers::default());
        app.manage(crate::diagnostics::init(&app, root.path(), false));
        Lab { root, app }
    }

    fn send(&self, text: &str) -> String {
        let reason = crate::shell::task::block_on(send_prompt(self.app.clone(), "s".into(), text.into(), Vec::new())).unwrap();
        // The state follows the recorder's thread, which the prompt does not wait for.
        wait_for("the recorder", || !self.live().ends.waiting());
        reason
    }

    fn live(&self) -> Arc<Live> {
        self.app.state::<Sessions>().live.lock().unwrap()["s"].clone()
    }

    fn mode(&self) -> ConfigOption {
        self.live().state.lock().unwrap().options.iter().find(|option| option.category == "mode").cloned().unwrap()
    }

    fn pick_mode(&self, mode: &str) {
        wait_for("the end of the turn", || !self.live().state.lock().unwrap().turn.open);
        crate::shell::task::block_on(set_option(self.app.clone(), "s".into(), self.mode(), mode.into(), Some(true))).unwrap();
        wait_for("the mode", || self.mode().current == mode);
    }

    /// As after a restart of the app: only what the disk has is left.
    fn reopen(&self) {
        let named = || !self.app.state::<Mutex<Store>>().lock().unwrap().session("s").unwrap().agent_session.is_empty();
        wait_for("the recorder", || named() && self.live().events.is_empty() && !self.live().ends.waiting());
        self.app.state::<Sessions>().forget("s");
    }

    /// The messages, starts and ends in the log.
    fn turns(&self) -> Vec<String> {
        let log = self.app.state::<Mutex<Store>>().lock().unwrap().session_log("s");
        let told = |event| match event {
            Event::User { .. } => Some("user".into()),
            Event::TurnStart => Some("start".into()),
            Event::TurnEnd { stop_reason, .. } => Some(stop_reason),
            _ => None,
        };
        store::try_read_records(&log).unwrap().into_iter().filter_map(|record| told(record.event)).collect()
    }

    fn calls(&self, method: &str) -> Vec<Value> {
        let log = std::fs::read_to_string(self.root.path().join("calls")).unwrap();
        log.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).filter(|call| call["method"] == method).map(|call| call["params"].clone()).collect()
    }
}

#[test]
fn a_reopened_thread_of_copilots_keeps_its_access() {
    let lab = Lab::new(json!({}));
    lab.send("hello");
    lab.pick_mode("full-access");
    lab.reopen();
    lab.send("again");
    assert_eq!(lab.calls("session.resume").len(), 1);
    assert_eq!(lab.calls("session.permissions.setMode").pop().unwrap()["mode"], "allow-all");
    assert_eq!(lab.mode().current, "full-access");
}

#[test]
fn a_thread_opens_on_the_mode_its_company_leaves_it() {
    let lab = Lab::new(json!({}));
    lab.send("hello");
    lab.pick_mode("full-access");
    lab.reopen();
    {
        let mut store = lab.app.state::<Mutex<Store>>().inner().lock().unwrap();
        let mut meta = store.session("s").unwrap();
        meta.command[1] = format!("FAKE={}", json!({"forbids": ["allow-all"]}));
        store.save_session(meta).unwrap();
    }
    assert_eq!(lab.send("again"), "end_turn");
    assert_eq!(lab.mode().current, "ask");
}

#[test]
fn copilots_own_work_follows_the_turn_of_the_prompt_and_stops_with_the_thread() {
    let lab = Lab::new(json!({}));
    assert_eq!(lab.send("wakes"), "end_turn");
    let live = lab.live();
    let running = || lab.app.state::<Mutex<Store>>().lock().unwrap().running().contains("s");
    wait_for("the turn of its own", || running() && live.events.is_empty() && live.agent.lock().unwrap().as_ref().is_some_and(|agent| agent.works_alone()));
    cancel_turn(lab.app.clone(), "s".into(), None).unwrap();
    wait_for("its end", || !running() && !live.state.lock().unwrap().turn.open);
    assert!(!live.ends.waiting());
    assert_eq!(lab.turns(), ["user", "start", "end_turn", "start", "cancelled"]);
    assert_eq!(lab.calls("session.abort").len(), 1);
}

#[test]
fn a_request_of_copilots_own_turn_is_taken_back_by_a_stop() {
    let lab = Lab::new(json!({}));
    lab.send("asks-later");
    let live = lab.live();
    wait_for("the request", || !live.state.lock().unwrap().turn.requests().is_empty());
    cancel_turn(lab.app.clone(), "s".into(), None).unwrap();
    wait_for("its end", || lab.turns().len() == 5);
    assert_eq!(lab.turns()[4], "cancelled");
    wait_for("the answer", || lab.calls("session.permissions.handlePendingPermissionRequest").iter().any(|call| call["result"]["kind"] == "user-not-available"));
}
