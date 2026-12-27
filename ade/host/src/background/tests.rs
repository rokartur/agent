//! The glue over a real store in a temporary directory: no window and no agent. The one system tool these reach is
//! the hold `ade_core::awake` takes on the computer's wake, as the store's own tests do; `pmset` and `ioreg` have
//! their fakes in `power`.

use ade_core::event::{Event, Record};
use serde_json::json;

use super::*;

fn home() -> (tempfile::TempDir, Store) {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(home.path()).unwrap();
    (home, store)
}

fn now(store: &Store) -> BackgroundState {
    state(store, resume::Report::default())
}

/// A session of the local agent whose index record says a turn runs, with `events` as its log.
fn working(store: &mut Store, home: &std::path::Path, id: &str, events: Vec<Event>) -> SessionMeta {
    let meta = SessionMeta {
        id: id.into(),
        cwd: home.to_string_lossy().into_owned(),
        command: vec!["agent".into(), "acp".into()],
        agent_session: format!("agent-{id}"),
        title: format!("Title of {id}"),
        updated: 1,
        working: true,
        ..SessionMeta::default()
    };
    store.save_session(meta.clone()).unwrap();
    if !events.is_empty() {
        let records: Vec<Record> = events.into_iter().zip(0u64..).map(|(event, seq)| Record { seq, at: seq, event }).collect();
        store.open_session(id).unwrap().0.append(&records).unwrap();
    }
    meta
}

fn user(text: &str) -> Event {
    Event::User { text: text.into(), attachments: Vec::new() }
}

fn end(reason: &str) -> Event {
    Event::TurnEnd { stop_reason: reason.into(), tokens: None }
}

#[test]
fn the_profile_is_one_key_of_settings_json_and_custom_comes_back_after_a_profile() {
    let (home, mut store) = home();
    let file = || serde_json::from_str::<Value>(&std::fs::read_to_string(home.path().join("settings.json")).unwrap_or_else(|_| "{}".into())).unwrap();
    let view = now(&store).activity;
    assert_eq!((view.profile, view.has_custom, view.locked, view.presets.len()), (Profile::Balanced, false, false, 3));
    // Choosing what is chosen writes nothing.
    save_activity(&mut store, |stored| activity::choose(stored, Profile::Balanced)).unwrap();
    assert_eq!(file().get(activity::KEY), None);

    let mine = Values { git_fetch_seconds: 45, health_check_seconds: 120, power_check_seconds: 20, pause_when_locked: false, pause_on_low_power: true, pause_on_battery: true };
    save_activity(&mut store, |_| activity::customize(mine)).unwrap();
    assert_eq!(file()[activity::KEY], json!({"profile": "custom", "custom": mine}));
    save_activity(&mut store, |stored| activity::choose(stored, Profile::Performance)).unwrap();
    assert_eq!(file()[activity::KEY], json!({"profile": "performance", "custom": mine}));
    // Another start of the window reads the same choice, and Custom is the user's values again.
    drop(store);
    let mut store = Store::open(home.path()).unwrap();
    let view = now(&store).activity;
    assert_eq!((view.profile, view.values, view.custom, view.has_custom), (Profile::Performance, activity::preset(Profile::Performance), mine, true));
    save_activity(&mut store, |stored| activity::choose(stored, Profile::Custom)).unwrap();
    assert_eq!(now(&store).activity.values, mine);
    // Only a reset removes them, and the key with them.
    save_activity(&mut store, |_| activity::Stored::default()).unwrap();
    assert_eq!(file().get(activity::KEY), None);
    assert!(!now(&store).activity.has_custom);

    // `policy.json` wins and cannot be changed here; the refusal says what was kept.
    store.policy.settings = json!({"background_activity": {"profile": "battery-saver"}});
    let view = now(&store).activity;
    assert_eq!((view.profile, view.locked), (Profile::BatterySaver, true));
    let refused = save_activity(&mut store, |stored| activity::choose(stored, Profile::Performance)).unwrap_err();
    assert!(refused.contains("policy.json") && refused.ends_with("The setting is unchanged."), "{refused}");
    assert_eq!(file().get(activity::KEY), None);
}

#[test]
fn keep_awake_follows_the_switch_at_once() {
    let (_home, mut store) = home();
    // No turn runs: the switch only saves.
    switch(&mut store, |settings| settings.keep_awake = false).unwrap();
    let awake = now(&store).awake;
    assert_eq!((awake.enabled, awake.held, awake.running, awake.locked), (false, false, 0, false));
    // A turn runs with the switch off: nothing is held.
    store.set_running("s", true);
    assert!(!now(&store).awake.held);
    // On takes the hold at once and off lets go of it at once, not at the turn's end.
    switch(&mut store, |settings| settings.keep_awake = true).unwrap();
    let awake = now(&store).awake;
    assert_eq!((awake.enabled, awake.held, awake.running), (true, true, 1));
    switch(&mut store, |settings| settings.keep_awake = false).unwrap();
    assert!(!now(&store).awake.held, "the switch lets the computer sleep while the turn still runs");
    switch(&mut store, |settings| settings.keep_awake = true).unwrap();
    assert!(now(&store).awake.held);
    store.set_running("s", false);
    let awake = now(&store).awake;
    assert_eq!((awake.enabled, awake.held, awake.running), (true, false, 0), "the last turn's end lets go of it");

    // `policy.json` locks the switch; the refusal says what was kept, and the other switch still saves.
    store.policy.settings = json!({"keep_awake": false});
    let awake = now(&store).awake;
    assert_eq!((awake.enabled, awake.locked), (false, true));
    let refused = switch(&mut store, |settings| settings.keep_awake = true).unwrap_err();
    assert!(refused.contains("policy.json") && refused.ends_with("The setting is unchanged."), "{refused}");
    assert!(!now(&store).resume.enabled, "resuming is off unless the user turns it on");
    switch(&mut store, |settings| settings.resume_on_start = true).unwrap();
    let resume = now(&store).resume;
    assert_eq!((resume.enabled, resume.locked, resume.limit), (true, false, 3));
}

/// A store with one session of each kind a start meets, all but `idle` marked as working by their index record.
fn cut_off(resume: bool) -> (tempfile::TempDir, Store) {
    let (home, mut store) = home();
    if resume {
        switch(&mut store, |settings| settings.resume_on_start = true).unwrap();
    }
    let permission = Event::Permission { request: json!(7), title: "Run rm -rf build".into(), options: Vec::new(), tool: Value::Null };
    working(&mut store, home.path(), "cut", vec![user("fix the build"), Event::TurnStart, Event::AgentText { text: "On it.".into() }]);
    working(&mut store, home.path(), "asks", vec![user("clean"), Event::TurnStart, permission]);
    working(&mut store, home.path(), "done", vec![user("hi"), Event::TurnStart, end("end_turn")]);
    let old = working(&mut store, home.path(), "old", vec![user("old"), Event::TurnStart]);
    store.save_session(SessionMeta { archived: true, ..old }).unwrap();
    let served = working(&mut store, home.path(), "served", Vec::new());
    store.save_session(SessionMeta { command: vec!["agent".into(), "serve".into()], ..served }).unwrap();
    let far = working(&mut store, home.path(), "far", Vec::new());
    store.save_session(SessionMeta { command: ["agent", "serve", "--on", "box"].map(String::from).into(), ..far }).unwrap();
    let idle = working(&mut store, home.path(), "idle", vec![user("later"), Event::TurnStart]);
    store.save_session(SessionMeta { working: false, ..idle }).unwrap();
    (home, store)
}

fn reasons(report: &resume::Report) -> Vec<(String, resume::Skip)> {
    let mut reasons: Vec<_> = report.skipped.iter().map(|skipped| (skipped.session.clone(), skipped.reason)).collect();
    reasons.sort_by(|a, b| a.0.cmp(&b.0));
    reasons
}

fn flag(store: &Store, id: &str) -> bool {
    store.session(id).unwrap().working
}

#[test]
fn a_start_resumes_nothing_unless_asked_and_settles_what_a_quit_cut_off() {
    // Off, as it is unless the user turns it on: nothing resumes, and nothing local reads as working after the start.
    let (_home, mut store) = cut_off(false);
    let (resumed, running, report) = plan(&mut store);
    assert!(resumed.is_empty() && report.resumed.is_empty());
    assert_eq!(running, ["served"], "the app attaches to what runs on this computer, and reaches for no other one");
    assert_eq!(
        reasons(&report),
        [("asks".to_string(), resume::Skip::Disabled), ("cut".to_string(), resume::Skip::Disabled), ("done".to_string(), resume::Skip::Disabled), ("old".to_string(), resume::Skip::Archived)]
    );
    assert!(!flag(&store, "cut") && !flag(&store, "asks") && !flag(&store, "done") && !flag(&store, "old") && !flag(&store, "idle"));
    assert!(flag(&store, "served") && flag(&store, "far"), "a session server's session is the server's to mark");
    // Planned again, nothing is left to decide: each session is judged once.
    let (resumed, _, report) = plan(&mut store);
    assert!(resumed.is_empty() && report.skipped.is_empty());
}

#[test]
fn a_start_resumes_only_the_cut_off_turn_and_at_most_once() {
    // On: only the turn a quit cut off resumes; the one that waits on a person, the finished and the archived do not.
    let (_home, mut store) = cut_off(true);
    let (resumed, _, report) = plan(&mut store);
    assert_eq!(resumed, ["cut"]);
    assert_eq!(report.resumed, [resume::Entry { session: "cut".into(), title: "Title of cut".into() }]);
    assert_eq!(reasons(&report), [("asks".to_string(), resume::Skip::Approval), ("done".to_string(), resume::Skip::Finished), ("old".to_string(), resume::Skip::Archived)]);
    assert!(flag(&store, "cut"), "its turn is about to run");
    assert!(!flag(&store, "asks") && !flag(&store, "done") && !flag(&store, "old") && !flag(&store, "idle") && flag(&store, "served"));

    // The window's start plans once, however often it is asked to: a page that loads again sends no second prompt.
    let background = Background::default();
    assert!(background.begin());
    assert!(!background.begin());
}

#[test]
fn three_recoveries_cut_off_in_the_store_stop_the_fourth() {
    let (home, mut store) = home();
    switch(&mut store, |settings| settings.resume_on_start = true).unwrap();
    let mut events = vec![user("fix the build"), Event::TurnStart];
    for _ in 0..resume::LIMIT {
        events.extend([end("aborted"), user(resume::PROMPT), Event::TurnStart]);
    }
    working(&mut store, home.path(), "loops", events);
    let (resumed, _, report) = plan(&mut store);
    assert!(resumed.is_empty());
    assert_eq!(report.skipped, [resume::Skipped { session: "loops".into(), title: "Title of loops".into(), reason: resume::Skip::CrashLoop }]);
    assert!(!store.session("loops").unwrap().working);
}
