use std::sync::Mutex;
use std::time::{Duration, Instant};

use ade_core::event::Event;
use serde_json::json;

use super::env::test_support::{env, scratch};
use super::http::test_support::{Answer, Receiver, closed_port};
use super::process::test_support::{Fake, family};
use super::trace::SpanRecord;
use super::*;

/// Fast enough for a test to wait on, and a background cadence no test reaches.
const FAST: Cadence = Cadence { watching: Duration::from_millis(20), background: Duration::from_secs(600), watch_for: Duration::from_secs(600) };

/// The diagnostics of an app at PID 100, the app of `process::test_support::family`.
fn diagnostics(root: &Path, fake: &Fake, vars: &[(&str, &str)], layers: &Layers, cadence: Cadence) -> Diagnostics {
    Diagnostics::build(Env { pid: 100, ..env(root, vars) }, fake.probe(), layers, true, cadence)
}

fn family_of_processes() -> Fake {
    let fake = Fake::default();
    fake.set(family());
    fake
}

/// A store over `root` that the machine's own policy file does not decide.
fn store(root: &Path) -> Store {
    let mut store = Store::open(root).unwrap();
    store.policy = ade_core::policy::Policy::default();
    store
}

fn spans(root: &Path) -> Vec<SpanRecord> {
    std::fs::read_to_string(trace::trace_path(root)).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn attribute<'a>(span: &'a SpanRecord, key: &str) -> Option<&'a str> {
    span.attributes.get(key).map(String::as_str)
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "waited 10 s for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_benchmark_records_nothing_and_exports_nothing() {
    let root = scratch("root-bench");
    let receiver = Receiver::start(Answer::Status(200));
    let address = receiver.url("/v1/traces");
    let quiet = Diagnostics::new(Env { pid: 100, ..env(&root, &[("AGENT_OTLP_TRACES_URL", &address)]) }, family_of_processes().probe(), &Layers::default(), false);
    drop(quiet.span("unrecorded"));
    assert!(!quiet.0.otlp.exports());
    assert!(!trace::trace_path(&root).exists());
    // The same start for real: the span is written and the address runs.
    let recording = Diagnostics::new(Env { pid: 100, ..env(&root, &[("AGENT_OTLP_TRACES_URL", &address)]) }, family_of_processes().probe(), &Layers::default(), true);
    drop(recording.span("recorded"));
    assert_eq!(spans(&root).iter().map(|span| span.name.as_str()).collect::<Vec<_>>(), ["recorded"]);
    assert!(recording.0.otlp.exports());
    assert!(receiver.received().is_empty(), "nothing is sent before the exporter runs");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_page_gets_a_sample_every_cadence_only_while_a_window_watches() {
    let root = scratch("root-sampler");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let seen: Arc<Mutex<Vec<ResourceSnapshot>>> = Arc::default();
    let sink = seen.clone();
    diagnostics.start(move |snapshot| sink.lock().unwrap().push(snapshot.clone()));
    let count = || seen.lock().unwrap().len();
    // Nobody watches: the background cadence is far away, so nothing is emitted.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(count(), 0);
    assert!(!diagnostics.watching());

    diagnostics.watch("main", true);
    wait_until("three samples while the page is open", || count() >= 3);
    let sample = seen.lock().unwrap()[0].clone();
    assert_eq!((sample.app_pid, sample.processes.len(), sample.sample_interval_ms), (100, 6, 20));

    // A second window keeps the samples coming when the first leaves; they stop when the last one leaves.
    diagnostics.watch("pop-1", true);
    diagnostics.watch("main", false);
    let before = count();
    wait_until("samples for the second window", || count() > before + 1);
    diagnostics.watch("pop-1", false);
    std::thread::sleep(Duration::from_millis(100));
    let settled = count();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(count(), settled, "no window watches, so no sample is emitted");
    assert_eq!(diagnostics.0.monitor.sample(time::now_ms()).sample_interval_ms, 600_000, "and the next sample says the background cadence");
    // Ends the sampler thread.
    *locked(&diagnostics.0.wake) = None;
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_window_that_stops_saying_it_watches_is_forgotten() {
    let root = scratch("root-watch-expiry");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), CADENCE);
    let said = Instant::now();
    diagnostics.watch("main", true);
    assert!(diagnostics.watching_at(said + Duration::from_secs(40)));
    // A window that closed never says it left: 45 seconds without a word and it no longer counts.
    assert!(!diagnostics.watching_at(said + Duration::from_secs(50)));
    assert!(!diagnostics.watching(), "it was forgotten, not passed over once");
    // Said again, it counts again.
    diagnostics.watch("main", true);
    assert!(diagnostics.watching());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_snapshot_is_the_apps_tree_and_the_metrics_name_its_three_groups() {
    let root = scratch("root-resources");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let snapshot = diagnostics.resources();
    assert_eq!(snapshot.processes.iter().map(|process| process.pid).collect::<Vec<_>>(), [100, 110, 120, 121, 130, 131]);
    assert_eq!(snapshot.sample_interval_ms, 0, "no sampler runs, so the page says it samples on demand");
    let points = diagnostics.metric_points();
    assert_eq!(points.iter().map(|point| (point.group, point.process_count)).collect::<Vec<_>>(), [("backend", 4), ("desktop", 2), ("all", 6)]);
    assert_eq!(points[2].resident_bytes, 6 << 20);
    diagnostics.io("store", "session.append", 10, 20, Duration::from_micros(300));
    diagnostics.io("store", "session.append", 1, 2, Duration::from_micros(100));
    let attributed = diagnostics.0.monitor.sample(time::now_ms()).attribution;
    assert_eq!(
        attributed.iter().map(|row| (row.component.as_str(), row.operation.as_str(), row.read_bytes, row.write_bytes, row.count, row.duration_micros)).collect::<Vec<_>>(),
        [("store", "session.append", 11, 22, 2, 400)]
    );

    // A process list that cannot be read: no metrics are made up.
    let broken = Fake::default();
    *broken.rows.lock().unwrap() = Err("ps: fake failure".into());
    let unavailable = self::diagnostics(&root, &broken, &[], &Layers::default(), FAST);
    assert_eq!(unavailable.resources().health.status, MonitorStatus::Unavailable);
    assert!(unavailable.metric_points().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_signal_leaves_a_span_that_says_who_was_signaled_and_how_it_went() {
    let root = scratch("root-signal");
    let fake = family_of_processes();
    let diagnostics = diagnostics(&root, &fake, &[], &Layers::default(), FAST);
    let sent = diagnostics.signal(121, 1_121, ProcessSignal::Sigint).unwrap();
    assert_eq!((sent.signaled, sent.message.as_str()), (true, "Sent SIGINT to process 121."));
    assert_eq!(*fake.signaled.lock().unwrap(), [(121, ProcessSignal::Sigint)]);
    // The window's own helper, and a PID another process has by now.
    assert_eq!(diagnostics.signal(110, 1_110, ProcessSignal::Sigkill).unwrap_err(), "Process 110 is part of the Agent window and cannot be signaled from here.");
    assert!(diagnostics.signal(121, 7, ProcessSignal::Sigkill).unwrap_err().contains("another process has this PID now"));
    assert_eq!(fake.signaled.lock().unwrap().len(), 1, "a refused signal is not sent");
    let said = |span: &SpanRecord| format!("{} {} {} {}", span.name, attribute(span, "pid").unwrap_or("-"), attribute(span, "signal").unwrap_or("-"), attribute(span, "outcome").unwrap_or("-"));
    assert_eq!(spans(&root).iter().map(said).collect::<Vec<_>>(), ["process.signal 121 SIGINT sent", "process.signal 110 SIGKILL refused", "process.signal 121 SIGKILL refused"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_address_saved_in_the_page_runs_only_after_a_restart() {
    let root = scratch("root-otlp-save");
    let mut store = store(&root);
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::of(&store), FAST);
    let state = diagnostics.save_otlp(&mut store, [Some(" http://127.0.0.1:4318/v1/traces ".into()), None, Some(String::new())]).unwrap();
    let traces = &state.signals[0];
    assert_eq!((traces.signal, traces.saved.as_str(), traces.running.as_deref(), traces.restart_needed), (OtlpSignal::Traces, "http://127.0.0.1:4318/v1/traces", None, true));
    assert_eq!((state.signals[1].saved.as_str(), state.signals[1].restart_needed, state.signals[2].restart_needed), ("", false, false));
    assert_eq!(state.protocol, "http/json");
    assert!(!diagnostics.0.otlp.exports(), "the running app keeps the configuration it started with");
    // An address that carries a password is refused whole: nothing of the call is saved.
    let refused = diagnostics.save_otlp(&mut store, [None, Some("http://127.0.0.1:4318/v1/metrics".into()), Some("https://fake-user:fake-pass@127.0.0.1/v1/logs".into())]).unwrap_err();
    assert!(refused.starts_with("The logs address was not saved: ") && refused.ends_with("Nothing was changed.") && !refused.contains("fake-pass"), "{refused}");
    assert_eq!(diagnostics.otlp_state(&Layers::of(&store)).signals[1].saved, "");
    // The next start reads what was saved.
    let restarted = self::diagnostics(&root, &family_of_processes(), &[], &Layers::of(&store), FAST);
    let state = restarted.otlp_state(&Layers::of(&store));
    assert_eq!((state.signals[0].running.as_deref(), state.signals[0].restart_needed), (Some("http://127.0.0.1:4318/v1/traces"), false));
    assert!(restarted.0.otlp.exports());
    let names: Vec<String> = spans(&root).iter().map(|span| span.name.clone()).collect();
    assert_eq!(names, ["otlp.save", "otlp.save"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_test_button_posts_one_empty_export_and_its_span_holds_no_address() {
    let root = scratch("root-otlp-check");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let receiver = Receiver::start(Answer::Status(204));
    let address = format!("{}?key=fake-query-value-0123456789", receiver.url("/v1/logs"));
    assert!(matches!(diagnostics.check_otlp(OtlpSignal::Logs, Some(&address), otlp::CHECK_TIMEOUT).unwrap(), OtlpCheck::Accepted { .. }));
    let received = receiver.received();
    assert_eq!((received.len(), received[0].method.as_str(), received[0].body.as_str()), (1, "POST", r#"{"resourceLogs":[]}"#));
    let rejecting = Receiver::start(Answer::Status(401));
    assert!(matches!(diagnostics.check_otlp(OtlpSignal::Traces, Some(&rejecting.url("/v1/traces")), otlp::CHECK_TIMEOUT).unwrap(), OtlpCheck::Rejected { status: 401, .. }));
    let nobody = format!("http://127.0.0.1:{}/v1/traces", closed_port());
    assert!(matches!(diagnostics.check_otlp(OtlpSignal::Traces, Some(&nobody), otlp::CHECK_TIMEOUT).unwrap(), OtlpCheck::Unreachable { timed_out: false, .. }));
    assert_eq!(diagnostics.check_otlp(OtlpSignal::Metrics, None, otlp::CHECK_TIMEOUT).unwrap_err(), "No metrics address is set, so there is nothing to test. Enter one first.");
    let said = |span: &SpanRecord| format!("{} {} {}", attribute(span, "signal").unwrap_or("-"), attribute(span, "result").unwrap_or("-"), attribute(span, "status").unwrap_or("-"));
    assert_eq!(spans(&root).iter().map(said).collect::<Vec<_>>(), ["logs accepted -", "traces rejected 401", "traces unreachable -", "metrics refused -"]);
    let file = std::fs::read_to_string(trace::trace_path(&root)).unwrap();
    assert!(!file.contains("127.0.0.1") && !file.contains("fake-query-value"), "the trace file names no address: {file}");
    let _ = std::fs::remove_dir_all(&root);
}

fn records() -> Vec<Record> {
    let events = [
        Event::User { text: "Why does the acme-widgets build fail on feature/secret-launch?".into(), attachments: Vec::new() },
        Event::TurnStart,
        Event::AgentText { text: "The build of /Users/fake-user/work/acme-widgets fails in its lint step.".into() },
    ];
    events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 1_000_000 + seq as u64 * 1000, event }).collect()
}

fn session() -> SessionMeta {
    SessionMeta {
        id: "session-fake-1".into(),
        cwd: "/Users/fake-user/work/acme-widgets".into(),
        project: "/Users/fake-user/work/acme-widgets".into(),
        title: "Build failure".into(),
        ..SessionMeta::default()
    }
}

fn tool_call<'a>(arguments: Value, tools: &'a [String]) -> ToolCall<'a> {
    ToolCall { session: Some("session-fake-1"), id: Some("call-9"), arguments, tools }
}

fn auto() -> Layers {
    Layers { user: json!({ "agent_feedback": "auto" }), ..Default::default() }
}

#[test]
fn a_report_the_user_asked_for_becomes_a_card_that_names_nothing_of_their_work() {
    let root = scratch("root-feedback-card");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let tools = vec!["agent_feedback".to_string(), "agent_thread_read".to_string()];
    let git = remote_names("git@github.com:fake-owner/acme-widgets.git").into_iter().chain(["feature/secret-launch".to_string()]).collect::<Vec<_>>();
    let arguments = json!({
        "kind": "bug",
        "subject": "mcp__agent__agent_thread_read",
        "expected": "The thread of acme-widgets on feature/secret-launch",
        "actual": "An error naming fake-owner/acme-widgets and session-fake-1 in /Users/fake-user/work/acme-widgets",
        "userRequested": true,
    });
    let (meta, records) = (session(), records());
    let outcome = diagnostics.submit_feedback(&Layers::default(), Some((&meta, &records[..])), &git, &tool_call(arguments, &tools)).unwrap();
    let Outcome::AwaitingApproval(card) = &outcome else { panic!("expected a card, got {outcome:?}") };
    assert_eq!((card.thread.as_str(), card.preview.subject.as_str(), card.status), ("session-fake-1", "agent_thread_read", feedback::FeedbackStatus::Pending));
    let shown = serde_json::to_string(card).unwrap();
    for private in ["acme-widgets", "secret-launch", "fake-owner", "fake-user", "/Users/"] {
        assert!(!shown.contains(private), "the card still says {private}: {shown}");
    }
    assert!(shown.contains("session-fake-1"), "the card belongs to its thread, by the thread's id alone");
    assert!(!card.preview.actual.contains("session-fake-1"), "{}", card.preview.actual);
    assert_eq!(outcome.for_agent(), json!({ "status": "awaiting_approval", "note": feedback::AWAITING_APPROVAL_NOTE }));
    assert!(diagnostics.feedback_reports().unwrap().is_empty(), "nothing is saved before the user answers");

    // Save with the conversation: the report holds the scrubbed text of the turn.
    let answered = diagnostics.answer_feedback(&Layers::default(), &card.id, FeedbackAnswer::Save, true).unwrap();
    assert_eq!((answered.request.status, answered.refused), (feedback::FeedbackStatus::Saved, None));
    let reports = diagnostics.feedback_reports().unwrap();
    assert_eq!((reports.len(), reports[0].user_requested, reports[0].trace.as_ref().map(|trace| trace.text_turns)), (1, true, Some(1)));
    let saved = std::fs::read_to_string(feedback::reports_path(&root)).unwrap();
    for private in ["acme-widgets", "secret-launch", "fake-owner", "fake-user", "/Users/"] {
        assert!(!saved.contains(private), "the report file still says {private}");
    }
    assert_eq!(diagnostics.answer_feedback(&Layers::default(), &card.id, FeedbackAnswer::Decline, false).unwrap_err(), "This feedback report was already answered.");
    assert_eq!(diagnostics.feedback_requests(Some("session-fake-1")).unwrap().len(), 1);
    assert!(diagnostics.feedback_requests(Some("another-session")).unwrap().is_empty());

    let outcomes: Vec<(String, Option<String>)> = spans(&root).iter().map(|span| (span.name.clone(), attribute(span, "outcome").map(str::to_string))).collect();
    assert_eq!(outcomes, [("feedback.submit".to_string(), Some("card".to_string())), ("feedback.answer".to_string(), None), ("feedback.answer".to_string(), None)]);
    let traced = std::fs::read_to_string(trace::trace_path(&root)).unwrap();
    assert!(!traced.contains("acme") && !traced.contains("expected"), "a span holds the report's kind and outcome, never its text: {traced}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_report_is_refused_in_a_private_session_when_feedback_is_off_and_when_it_cannot_be_read() {
    let root = scratch("root-feedback-refused");
    let tools = vec!["agent_feedback".to_string()];
    let report = json!({ "kind": "confusing", "subject": "agent_feedback", "expected": "a", "actual": "b" });
    let (meta, records) = (session(), records());
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);

    let private = SessionMeta { private: true, ..session() };
    assert_eq!(diagnostics.submit_feedback(&auto(), Some((&private, &records[..])), &[], &tool_call(report.clone(), &tools)).unwrap_err(), PRIVATE_SESSION);
    // When I ask, and the agent was not asked.
    assert_eq!(
        diagnostics.submit_feedback(&Layers::default(), Some((&meta, &records[..])), &[], &tool_call(report.clone(), &tools)).unwrap_err(),
        "Agent feedback is set to When I ask: save a report only when the user asks for one."
    );
    let unreadable = diagnostics
        .submit_feedback(&auto(), Some((&meta, &records[..])), &[], &tool_call(json!({ "kind": "bug", "subject": "x", "expected": "a", "actual": "b", "conversation": "pasted" }), &tools))
        .unwrap_err();
    assert!(unreadable.starts_with("The report could not be read: ") && unreadable.ends_with("Nothing was saved; send kind, subject, expected and actual."), "{unreadable}");
    assert!(!feedback::reports_path(&root).exists(), "a refused report touches no file");

    // DO_NOT_TRACK wins over the saved mode, and a card that waited is closed without saving.
    let saved = diagnostics.submit_feedback(&auto(), Some((&meta, &records[..])), &[], &tool_call(report.clone(), &tools)).unwrap();
    assert!(matches!(saved, Outcome::Saved(_)));
    let requested = json!({ "kind": "bug", "subject": "agent_feedback", "expected": "a", "actual": "b", "userRequested": true });
    let Outcome::AwaitingApproval(card) = diagnostics.submit_feedback(&auto(), Some((&meta, &records[..])), &[], &tool_call(requested, &tools)).unwrap() else { panic!("expected a card") };
    let opted_out = self::diagnostics(&root, &family_of_processes(), &[("DO_NOT_TRACK", "1"), ("AGENT_TELEMETRY_ENABLED", "true")], &Layers::default(), FAST);
    assert_eq!(
        opted_out.submit_feedback(&auto(), Some((&meta, &records[..])), &[], &tool_call(report, &tools)).unwrap_err(),
        "Agent feedback is off on this machine: DO_NOT_TRACK is set. Nothing was saved."
    );
    let settings = opted_out.feedback_settings(&auto());
    assert_eq!((settings.mode, settings.effective_mode, settings.off_because.as_deref()), (FeedbackMode::Auto, FeedbackMode::Off, Some("DO_NOT_TRACK is set")));
    // A restart with DO_NOT_TRACK cannot retrieve a previous process's unapproved conversation.
    assert!(opted_out.feedback_requests(None).unwrap().is_empty());
    assert!(opted_out.answer_feedback(&auto(), &card.id, FeedbackAnswer::Save, true).is_err());
    // Opting out in the original window still closes its live card without saving it.
    let off = Layers { user: json!({ "agent_feedback": "off" }), ..Default::default() };
    let closed = diagnostics.answer_feedback(&off, &card.id, FeedbackAnswer::Save, true).unwrap();
    assert_eq!((closed.request.status, closed.refused.as_deref()), (feedback::FeedbackStatus::Cancelled, Some("Agent feedback is off, so this report was not saved.")));
    assert_eq!(opted_out.feedback_reports().unwrap().len(), 1, "only the report saved before the opt-out is there");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_feedback_mode_is_saved_in_the_settings_and_a_policy_keeps_it() {
    let root = scratch("root-feedback-mode");
    let mut store = store(&root);
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::of(&store), FAST);
    let initial = diagnostics.feedback_settings(&Layers::of(&store));
    assert_eq!((initial.mode, initial.effective_mode, initial.locked, initial.telemetry.enabled), (FeedbackMode::OnRequest, FeedbackMode::OnRequest, false, true));
    assert_eq!(initial.reports_path, feedback::reports_path(&root).display().to_string());
    let saved = diagnostics.set_feedback_mode(&mut store, FeedbackMode::Auto).unwrap();
    assert_eq!((saved.mode, saved.effective_mode), (FeedbackMode::Auto, FeedbackMode::Auto));
    store.policy.settings = json!({ "agent_feedback": "on-request" });
    let refused = diagnostics.set_feedback_mode(&mut store, FeedbackMode::Off).unwrap_err();
    assert!(refused.starts_with("The mode was not changed: "), "{refused}");
    let held = diagnostics.feedback_settings(&Layers::of(&store));
    assert_eq!((held.mode, held.locked), (FeedbackMode::OnRequest, true), "the policy lowers the saved mode and locks it");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn triage_in_the_window_makes_a_scratch_session_whose_composer_names_the_playbook() {
    let root = scratch("root-triage");
    let store = Mutex::new(store(&root));
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let made = diagnostics.prepare_triage(&store, vec!["agent".into(), "acp".into()]).unwrap();
    assert_eq!(made.prompt, format!("Read the file \"{}\" and follow it. ", made.playbook));
    assert!(Path::new(&made.playbook).starts_with(root.join("triage")) && made.playbook.ends_with("triage-playbook.md") && made.context.ends_with("context.md"));
    let context = std::fs::read_to_string(&made.context).unwrap();
    assert!(
        context.contains("Generated by the Agent app at ")
            && context.contains("- App process: running (pid 100, version 9.9.9); this session runs inside it\n")
            && context.contains("\n## This session runs inside Agent\n"),
        "{context}"
    );
    assert!(context.contains(" trace summary --since 30m\n"), "{context}");
    assert!(std::fs::read_to_string(&made.playbook).unwrap().contains("# Agent triage playbook"));
    let meta = store.lock().unwrap().session(&made.id).unwrap();
    assert_eq!((meta.title.as_str(), meta.draft.as_str(), meta.command.as_slice()), ("Triage Agent", made.prompt.as_str(), ["agent".to_string(), "acp".to_string()].as_slice()));
    assert_eq!((Path::new(&meta.cwd), Path::new(&meta.project)), (root.join("scratch").join(&made.id).as_path(), root.join("scratch").as_path()));
    assert!(Path::new(&meta.cwd).is_dir());
    // A second triage is a session and a folder of its own.
    let again = diagnostics.prepare_triage(&store, vec!["codex".into()]).unwrap();
    assert!(again.id != made.id && again.playbook != made.playbook);
    assert_eq!(spans(&root).iter().map(|span| (span.name.as_str(), span.status.code)).collect::<Vec<_>>(), [("triage.prepare", trace::StatusCode::Ok), ("triage.prepare", trace::StatusCode::Ok)]);

    // The files cannot be written: no session is made, and the error says what to do.
    let blocked = scratch("root-triage-blocked");
    let other = Mutex::new(self::store(&blocked));
    std::fs::write(blocked.join("triage"), "in the way").unwrap();
    let refused = self::diagnostics(&blocked, &family_of_processes(), &[], &Layers::default(), FAST).prepare_triage(&other, vec!["agent".into()]).unwrap_err();
    assert!(refused.starts_with("Triage did not start. Cannot make "), "{refused}");
    assert!(other.lock().unwrap().sessions().is_empty());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&blocked);
}

#[test]
fn the_pages_are_told_where_the_files_are_and_how_to_run_the_commands_in_a_terminal() {
    let root = scratch("root-about");
    let diagnostics = diagnostics(&root, &family_of_processes(), &[], &Layers::default(), FAST);
    let about = diagnostics.about();
    assert_eq!((about.version.as_str(), about.state_dir.as_str()), ("9.9.9", root.display().to_string().as_str()));
    assert_eq!((about.log_path, about.trace_path), (root.join("ade.log").display().to_string(), root.join("traces").join("ade.trace.ndjson").display().to_string()));
    assert!(about.os.starts_with(std::env::consts::OS), "{}", about.os);
    let program = diagnostics.program();
    assert!(program.starts_with('"') && program.ends_with('"'), "{program}");
    assert_eq!((about.triage_command, about.trace_summary_command, about.feedback_list_command), (format!("{program} triage"), format!("{program} trace summary"), format!("{program} feedback list")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn what_names_the_users_work_in_a_session_is_listed_once_and_a_remote_gives_its_names() {
    assert_eq!(remote_names("git@github.com:fake-owner/acme-widgets.git"), ["git@github.com:fake-owner/acme-widgets.git", "fake-owner/acme-widgets", "acme-widgets"]);
    assert_eq!(remote_names(" https://github.com/fake-owner/acme-widgets/ \n"), ["https://github.com/fake-owner/acme-widgets/", "fake-owner/acme-widgets", "acme-widgets"]);
    assert_eq!(remote_names("ssh://git@fake-host:2222/team/fake-owner/acme-widgets.git")[1..], ["fake-owner/acme-widgets", "acme-widgets"]);
    assert_eq!(remote_names("acme-widgets"), ["acme-widgets"]);
    assert!(remote_names("  ").is_empty());
    let meta = SessionMeta { agent_session: "agent-session-fake-2".into(), account: "work".into(), cwd: "/Users/fake-user/.agents/app/worktrees/acme-widgets/s1".into(), ..session() };
    assert_eq!(
        sensitive(&meta, &["feature/secret-launch".to_string(), "acme-widgets".to_string(), String::new()]),
        [
            "/Users/fake-user/.agents/app/worktrees/acme-widgets/s1",
            "/Users/fake-user/work/acme-widgets",
            "acme-widgets",
            "agent-session-fake-2",
            "feature/secret-launch",
            "s1",
            "session-fake-1",
            "work"
        ]
    );
    // A session with no folder and no agent yet names only itself.
    assert_eq!(sensitive(&SessionMeta { id: "session-fake-3".into(), ..SessionMeta::default() }, &[]), ["session-fake-3"]);
}

/// The TypeScript side of the diagnostics commands, as `ipc.rs` writes `bindings.ts`: `UPDATE_BINDINGS=1` rewrites it.
#[test]
fn diagnostics_bindings_match_the_rust_types() {
    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/diagnostics-bindings.ts");
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
        specta::Types::default()
            .register::<DiagnosticsAbout>()
            .register::<LogView>()
            .register::<pressure::HostPressure>()
            .register::<ResourceSnapshot>()
            .register::<ResourceHistory>()
            .register::<SignalResult>()
            .register::<TraceDiagnostics>()
            .register::<OtlpState>()
            .register::<OtlpCheck>()
            .register::<FeedbackSettings>()
            .register::<FeedbackRequest>()
            .register::<FeedbackReport>()
            .register::<FeedbackAnswer>()
            .register::<TriageSession>(),
    );
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types in ade/tauri/src/diagnostics.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    assert!(std::fs::read_to_string(BINDINGS).unwrap_or_default() == bindings, "ade/web/src/diagnostics-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri");
}
