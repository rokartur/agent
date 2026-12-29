//! The palette in a window: what it finds, what its rows do, and the lists inside it.

use ade_host::projects::ProjectEntry;
use gpui_kit::{TestAppContext, VisualTestContext};

use super::*;
use crate::ui::desktop::stage::{Stage, rows, says, stage, until, wait};
use crate::ui::navigation::tests::session;

/// The palette at `kind`, over the sessions `one` to `three` with `one` in the chat.
fn opened(cx: &mut TestAppContext, kind: Kind) -> (Stage, &mut VisualTestContext) {
    let sessions = [("one", "Fix the login"), ("two", "Write the docs"), ("three", "Ship it")].map(|(id, title)| SessionInfo { title: title.into(), ..session(id) });
    let (stage, cx) = stage(
        cx,
        sessions.to_vec(),
        |app, _| {
            app.manage(ade_host::ipc::Sessions::default());
        },
        |_, _| None,
    );
    cx.update(|window, cx| {
        std::mem::forget(data::projects(cx));
        std::mem::forget(data::sidebar(View::default(), cx));
        open(kind, window, cx);
    });
    cx.run_until_parked();
    (stage, cx)
}

#[gpui_kit::test]
fn the_jump_shows_the_session_it_was_asked_for(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Sessions);
    assert_eq!(rows(cx), ["Fix the login", "Write the docs", "Ship it"]);
    cx.simulate_input("docs");
    assert_eq!(rows(cx), ["Write the docs"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(stage.went(), [Go::Session("two".into())]);
    assert_eq!(cx.update(|window, cx| shown(window, cx)), None);
}

#[gpui_kit::test]
fn a_key_of_the_window_runs_one_of_the_first_rows(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Sessions);
    cx.update(|window, cx| pick(7, window, cx));
    assert_eq!(stage.went(), []);
    cx.update(|window, cx| pick(2, window, cx));
    cx.run_until_parked();
    assert_eq!(stage.went(), [Go::Session("three".into())]);
}

#[gpui_kit::test]
fn the_palette_opens_to_what_can_be_done_and_the_last_sessions(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Commands);
    let all = rows(cx);
    assert_eq!(all[all.len() - 3..], ["Fix the login", "Write the docs", "Ship it"]);
    assert!(says("Recent threads", cx) && !all.iter().any(|label| label == "Quit"));
    cx.simulate_input("docs");
    assert!(rows(cx).iter().any(|label| label == "Write the docs"));
    cx.simulate_keystrokes("end enter");
    assert_eq!(stage.went(), [Go::Session("two".into())]);
}

#[gpui_kit::test]
fn a_command_runs_and_one_that_cannot_says_why_and_stays(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Commands);
    cx.simulate_input("restart agent session");
    assert_eq!(rows(cx).first().map(String::as_str), Some("Restart agent session"));
    assert!(says("Connect an Agent session first.", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(cx.update(|window, cx| shown(window, cx)), Some(Kind::Commands));
    assert_eq!(stage.went(), []);
}

#[gpui_kit::test]
fn an_entry_with_a_list_of_its_own_opens_it_and_backspace_goes_back(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Commands);
    // The host answers for itself first, or its late answer would take the projects away.
    until(cx, |cx| cx.update(|_, cx| data::projects(cx).data(cx).is_some()));
    cx.update(|_, cx| query::set(data::PROJECTS, vec![ProjectEntry { name: "widgets".into(), path: "/work/widgets".into(), pinned: false }], cx));
    cx.simulate_input("widgets");
    assert_eq!(rows(cx).first().map(String::as_str), Some("widgets"));
    cx.simulate_keystrokes("enter");
    assert_eq!(rows(cx), ["Open project", "New session in project", "Project settings"]);
    cx.simulate_keystrokes("backspace");
    assert!(rows(cx).len() > 3);
    cx.simulate_input("widgets");
    cx.simulate_keystrokes("enter");
    assert_eq!(rows(cx).first().map(String::as_str), Some("Open project"));
    // The first row of a list has the highlight from the start.
    cx.simulate_keystrokes("enter");
    assert_eq!(stage.went(), [Go::Project("/work/widgets".into())]);
}

#[gpui_kit::test]
fn escape_in_a_conversation_gives_the_keyboard_to_its_composer(cx: &mut TestAppContext) {
    let (stage, cx) = opened(cx, Kind::Commands);
    cx.simulate_keystrokes("escape");
    wait(cx, 500);
    assert_eq!(stage.went(), [Go::Tab(Tab::Chat)]);
    assert_eq!(cx.update(|window, cx| shown(window, cx)), None);
    // From a page there is no composer to go to.
    stage.shown.update(cx, |shown, _| shown.page = Some(nav::Page::Settings(None)));
    cx.update(|window, cx| open(Kind::Sessions, window, cx));
    cx.simulate_keystrokes("escape");
    assert_eq!(stage.went(), []);
}

#[gpui_kit::test]
fn one_that_closed_leaves_the_keyboard_alone(cx: &mut TestAppContext) {
    let (_stage, cx) = opened(cx, Kind::Files);
    cx.simulate_keystrokes("escape");
    let other = cx.update(|window, cx| {
        let other = cx.focus_handle();
        other.focus(window, cx);
        other
    });
    cx.simulate_keystrokes("ctrl-k");
    assert!(cx.update(|window, _| other.is_focused(window)));
    // The next one has it before its first frame.
    cx.update(|window, cx| open(Kind::Sessions, window, cx));
    cx.simulate_input("docs");
    assert_eq!(rows(cx), ["Write the docs"]);
}

#[gpui_kit::test]
fn asking_for_another_kind_changes_the_one_that_is_open(cx: &mut TestAppContext) {
    let (_stage, cx) = opened(cx, Kind::Commands);
    cx.update(|window, cx| open(Kind::Sessions, window, cx));
    cx.run_until_parked();
    assert_eq!(cx.update(|window, cx| shown(window, cx)), Some(Kind::Sessions));
    assert_eq!(rows(cx).len(), 3);
}

fn row(id: &str, agent: &str) -> Row {
    Row {
        id: id.into(),
        title: id.into(),
        cwd: "/a".into(),
        project: "/a".into(),
        project_label: "a".into(),
        monogram: None,
        ago: "now".into(),
        status: ade_core::sidebar::Status::Idle,
        state: String::new(),
        agent: agent.into(),
        section: ade_core::store::Section::Active,
        archived: false,
        coordinator: false,
        nested: false,
        children: 0,
        version: String::new(),
    }
}

#[test]
fn a_filter_shows_only_where_it_can_narrow_and_keeps_the_chosen_value() {
    let rows = [row("one", "agent"), row("two", "claude")];
    let names = |field, filters: &Filters| chips(field, rows.iter(), filters).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
    assert_eq!(names(Field::Agent, &Filters::new()), ["agent", "claude"]);
    assert_eq!(names(Field::Project, &Filters::new()), Vec::<String>::new());
    let chosen = Filters::from([(Field::Project, ("/gone".to_string(), "gone".to_string()))]);
    assert_eq!(names(Field::Project, &chosen), ["a", "gone"]);
    assert!(!passes(Some(&rows[0]), &chosen) && !passes(None, &chosen) && passes(None, &Filters::new()));
}
