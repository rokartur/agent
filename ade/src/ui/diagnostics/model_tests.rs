//! OPS-08, OPS-09, OPS-12: what the diagnostics pages work out before they draw anything.

use ade_host::diagnostics::{ResourceAggregate, ResourceGroups};
use gpui_kit::TestAppContext;

use super::*;

pub fn process(pid: u32, ppid: u32, depth: u32, name: &str, category: ProcessCategory) -> ProcessInfo {
    ProcessInfo {
        pid,
        start_time_ms: 1000,
        ppid,
        depth,
        name: name.into(),
        command: format!("/opt/{name}/bin/{name} --json"),
        status: "running".into(),
        category,
        cpu_percent: 1.5,
        cpu_time_ms: 2000,
        resident_bytes: 100 << 20,
        peak_resident_bytes: 120 << 20,
        virtual_bytes: 0,
        io_read_bytes: Some(4096),
        io_write_bytes: Some(8192),
        io_read_per_second: Some(0.),
        io_write_per_second: Some(0.),
        signalable: depth > 0 && category != ProcessCategory::Window,
        first_seen_at: 1000,
    }
}

pub fn tree() -> Vec<ProcessInfo> {
    use ProcessCategory::*;
    vec![
        process(100, 1, 0, "Agent", App),
        process(110, 100, 1, "Agent Helper (Renderer)", Window),
        process(200, 100, 1, "codex", Agent),
        process(210, 200, 2, "bash", Child),
        process(220, 210, 3, "cargo", Child),
        process(300, 100, 1, "zsh", Terminal),
    ]
}

pub fn groups() -> ResourceGroups {
    let of = |process_count, megabytes: u64| ResourceAggregate { process_count, cpu_percent: 6., resident_bytes: megabytes << 20, io_read_per_second: Some(1536.), io_write_per_second: Some(0.) };
    ResourceGroups { backend: of(4, 400), desktop: of(2, 200), all: of(6, 600) }
}

fn english() -> Format {
    Format { tag: "en-US".into() }
}

#[test]
fn bytes_pick_their_unit_after_rounding() {
    let bytes = |value: f64| english().bytes(value);
    assert_eq!([0., 1023., 1023.6, 1536., 1_048_576.].map(bytes), ["0 B", "1023 B", "1.00 KB", "1.50 KB", "1.00 MB"]);
    assert_eq!([10. * 1024., 100. * 1024., 1023.6 * 1024., 5. * 1024f64.powi(3), 2048. * 1024f64.powi(4)].map(bytes), ["10.0 KB", "100 KB", "1.00 MB", "5.00 GB", "2048 TB"]);
}

#[test]
fn a_number_the_system_does_not_count_is_a_dash() {
    let format = english();
    assert_eq!([format.bytes_or_absent(None), format.bytes_or_absent(Some(2048)), format.rate(None), format.rate(Some(1536.))], ["-", "2.00 KB", "-", "1.50 KB/s"]);
}

#[test]
fn a_cpu_share_has_one_decimal_rounds_as_the_web_did_and_is_not_grouped() {
    assert_eq!([0., 0.15, 0.25, 12.34, 1234.56].map(|value| english().cpu(value)), ["0.0%", "0.1%", "0.3%", "12.3%", "1234.6%"]);
}

#[test]
fn a_duration_reads_in_milliseconds_under_a_second_and_in_seconds_from_there() {
    assert_eq!([0., 999.4, 1500., 1999.6, 10_000., 12_340.].map(|value| english().duration(value)), ["0 ms", "999 ms", "1.50 s", "2 s", "10 s", "12.3 s"]);
    assert_eq!([999.4, 1500., 2000., 1_999_999.].map(|value| english().duration_micros(value)), ["999 µs", "1.50 ms", "2 ms", "2 s"]);
    assert_eq!(english().duration_seconds(2.25), "2.25");
}

#[gpui_kit::test]
fn cpu_time_never_reads_60_seconds_or_60_minutes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let shown = [1.5, 12., 12.34, 59.97, 150., 3600., 5400.].map(|seconds| english().cpu_time(seconds, cx).to_string());
        assert_eq!(shown, ["1.50s", "12s", "12.3s", "1m", "2.50m", "1h", "1.50h"]);
        assert_eq!([5, 60].map(|minutes| history_window(minutes * MINUTE, cx).to_string()), ["5m", "1h"]);
        let paces = [0, 500, 1000, 1500, 2000].map(|pace| english().sampling_status(pace, cx).to_string());
        assert_eq!(paces, ["Sampling on demand", "Sampling every 500 ms", "Sampling every 1 second", "Sampling every 1.5 seconds", "Sampling every 2 seconds"]);
        assert_eq!([processes(1, cx), processes(7, cx)], ["1 process", "7 processes"]);
        let german = Format { tag: "de".into() };
        assert_eq!(
            [german.bytes(1536.), german.cpu(12.34), german.duration(12_340.), german.duration_micros(1500.), german.cpu_time(150., cx).into()],
            ["1,50 KB", "12,3%", "12,3 s", "1,50 ms", "2,50m"]
        );
    });
    assert_eq!(english().count(12_345u32), "12,345");
}

#[test]
fn a_process_is_named_by_its_name_or_else_by_the_program_its_command_starts_with() {
    assert_eq!(process_name("codex", "/opt/codex/bin/codex --json"), "codex");
    assert_eq!([process_name(" ", "/usr/bin/node server.js"), process_name("", "\"/usr/local/bin/agent\" serve"), process_name("", "")], ["node", "agent", ""]);
}

#[test]
fn a_long_name_is_cut_at_39_characters_and_never_inside_one() {
    assert_eq!(short_process_name(&"a".repeat(42), "x"), "a".repeat(42));
    assert_eq!(short_process_name(&"a".repeat(43), "x"), format!("{}...", "a".repeat(39)));
    assert_eq!(short_process_name(&format!("{}🇵🇱{}", "a".repeat(38), "b".repeat(10)), "x"), format!("{}...", "a".repeat(38)));
    assert_eq!(shorten_trace_id("0123456789abcdef0123456789abcdef"), "0123456789abcdef0123456789abcdef");
    assert_eq!(shorten_trace_id("0123456789abcdef0123456789abcdef-extra"), "0123456789abcdef01...cdef-extra");
}

#[gpui_kit::test]
fn a_collapsed_row_hides_everything_it_started_and_nothing_else(cx: &mut TestAppContext) {
    let pids = |collapsed: &[u32]| visible_processes(tree(), &collapsed.iter().map(|pid| (*pid, 1000)).collect()).iter().map(|process| process.pid).collect::<Vec<_>>();
    assert_eq!(pids(&[]), [100, 110, 200, 210, 220, 300]);
    assert_eq!(pids(&[200]), [100, 110, 200, 300]);
    assert_eq!(pids(&[210]), [100, 110, 200, 210, 300]);
    assert_eq!(pids(&[100]), [100]);
    assert_eq!(visible_processes(tree(), &HashSet::from([(200, 999)])).len(), 6);
    assert_eq!(parent_pids(&tree()), HashSet::from([100, 200, 210]));
    assert_eq!(backend_processes(&tree()).iter().map(|process| process.pid).collect::<Vec<_>>(), [200, 210, 220, 300]);
    cx.update(|cx| assert_eq!([2, 3, 5].map(|at| process_type(&tree()[at], cx)), ["Agent", "Subprocess", "Process"]));
}

#[test]
fn the_totals_add_what_is_counted_and_stay_empty_where_nothing_is() {
    let whole = Totals { cpu_time_ms: 12_000, peak_resident_bytes: 6 * (120 << 20), io_read_bytes: Some(6 * 4096), io_write_bytes: Some(6 * 8192) };
    assert_eq!(process_totals(&tree()), whole);
    let mut uncounted = tree();
    uncounted.iter_mut().for_each(|process| (process.io_read_bytes, process.io_write_bytes) = (None, None));
    assert_eq!(process_totals(&uncounted).io_read_bytes, None);
    assert_eq!(process_totals(&[tree().remove(0), uncounted.remove(1)]).io_write_bytes, Some(8192));
}

#[gpui_kit::test]
fn a_retry_is_offered_when_the_monitor_reads_nothing_or_only_part(cx: &mut TestAppContext) {
    use MonitorStatus::*;
    let offered = [(Some(Ok), false), (Some(Ok), true), (None, false), (None, true), (Some(Degraded), false), (Some(Unavailable), false)].map(|(status, failed)| shows_monitor_retry(status, failed));
    assert_eq!(offered, [false, false, false, true, true, true]);
    let silent = HostState::default();
    assert!(!has_host_signal(&silent));
    assert!(has_host_signal(&HostState { low_power_mode: Some(false), ..silent.clone() }) && has_host_signal(&HostState { cpu_speed_limit_percent: Some(100), ..silent }));
    cx.update(|cx| {
        let sources = [Some("battery"), Some("ac"), Some("ups"), Some("solar"), None].map(|source| power_source_label(source, cx));
        assert_eq!(sources, ["Battery", "External power", "UPS", "Unknown", "Unknown"]);
    });
    assert!(is_stale_signal("Process 210 is not a live descendant of the Agent app. It might already have exited."));
    assert!(!is_stale_signal("Could not send SIGINT to process 210: Operation not permitted"));
}

#[test]
fn writing_a_megabyte_a_second_warns_and_ten_alarms() {
    let megabyte = f64::from(1 << 20);
    assert_eq!([None, Some(megabyte - 1.), Some(megabyte), Some(10. * megabyte)].map(write_tone), [Tone::Default, Tone::Default, Tone::Warning, Tone::Danger]);
    assert_eq!([bar_height(0., 100., 2.), bar_height(1., 1000., 2.), bar_height(50., 100., 2.), bar_height(5., 0., 1.)], [0., 2., 50., 500.]);
    let bucket = HistoryBucket { cpu_percent_average: 240., ..HistoryBucket::default() };
    assert_eq!([cpu_scale(&[], |of| of.cpu_percent_average), cpu_scale(&[HistoryBucket::default(), bucket], |of| of.cpu_percent_average)], [1., 240.]);
}

#[gpui_kit::test]
fn the_time_since_a_read_changes_when_its_unit_turns_over(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let label = |elapsed| relative_time(elapsed, cx);
        assert_eq!(label(59_999), RelativeTime { value: "just now".into(), ago: false, label: "just now".into() });
        assert_eq!(label(5 * MINUTE_MS), RelativeTime { value: "5m".into(), ago: true, label: "5m ago".into() });
        assert_eq!([label(3 * HOUR_MS).label, label(2 * DAY_MS).label], ["3h ago", "2d ago"]);
        assert_eq!(around_value("Checked {time} ago", "time", cx), ("Checked ".into(), " ago".into()));
        assert_eq!(around_value("Updated {time}", "time", cx), ("Updated ".into(), String::new()));
    });
    let at = 1_000_000;
    let left = |passed: u64| next_relative_change(at, at + passed) - at - passed;
    assert_eq!([left(1000), left(61_000), left(HOUR_MS + 5), left(3 * DAY_MS)], [59_000, 59_000, HOUR_MS - 5, DAY_MS]);
    // A clock that went back.
    assert_eq!(next_relative_change(at, at - 5), at + MINUTE_MS);
}

#[test]
fn only_http_and_https_are_addresses() {
    assert!(is_http_url("http://localhost:4318/v1/traces") && is_http_url("HTTPS://collector.example/v1/traces"));
    assert!(!["http://", "ftp://collector.example", "localhost:4318", ""].into_iter().any(is_http_url));
}

#[gpui_kit::test]
fn an_address_row_says_what_the_receiver_answered(cx: &mut TestAppContext) {
    let url = "http://localhost:4318/v1/traces";
    let check = |result| EndpointCheck { url: url.into(), result };
    cx.update(|cx| {
        let status = |url: &str, check: Option<EndpointCheck>| endpoint_status(url, check.as_ref(), cx);
        assert_eq!(status("", None), ("Off".into(), Dot::Quiet));
        assert_eq!(status(url, None), ("Not checked".into(), Dot::Quiet));
        assert_eq!(status(url, Some(EndpointCheck { url: "http://other:4318".into(), result: None })).0, "Not checked");
        assert_eq!(status(url, Some(check(None))), ("Checking…".into(), Dot::Waiting));
        assert_eq!(status(url, Some(check(Some(OtlpCheck::Accepted { latency_ms: 13 })))), ("Connected · 13 ms".into(), Dot::Good));
        assert_eq!(status(url, Some(check(Some(OtlpCheck::Rejected { status: 401, latency_ms: 3 })))), ("Rejected · HTTP 401".into(), Dot::Bad));
        let unreachable = |timed_out| Some(check(Some(OtlpCheck::Unreachable { timed_out, message: "Connection refused.".into() })));
        assert_eq!([status(url, unreachable(true)).0, status(url, unreachable(false)).0], ["Timed out", "Unreachable"]);

        let off = OtlpSignalState { signal: OtlpSignal::Traces, saved: String::new(), running: None, source: OtlpSource::Off, variable: None, restart_needed: false };
        let url = "http://otel:4318/v1/traces".to_string();
        let running = Some(url.clone());
        assert_eq!(running_override(&off, cx), None);
        assert_eq!(running_override(&OtlpSignalState { source: OtlpSource::Settings, running: running.clone(), ..off.clone() }, cx), None);
        let set = running_override(&OtlpSignalState { source: OtlpSource::Environment, running, variable: Some("AGENT_OTLP_TRACES_URL".into()), ..off.clone() }, cx);
        assert_eq!(set, Some(Override { url, label: "Set by environment".into(), variable: Some("AGENT_OTLP_TRACES_URL".into()) }));
        assert_eq!(running_override(&OtlpSignalState { source: OtlpSource::Policy, ..off }, cx), Some(Override { url: String::new(), label: "Set by policy".into(), variable: None }));
    });
}

fn entry(turn: u32, kind: TraceEntryKind) -> TraceEntry {
    TraceEntry { turn, kind, tool: None, outcome: None, duration_ms: None, length: None, text: None }
}

fn outline() -> FeedbackTrace {
    use TraceEntryKind::*;
    let entries = vec![
        TraceEntry { length: Some(1), ..entry(1, User) },
        TraceEntry { tool: Some("agent_preview".into()), outcome: Some(TraceOutcome::Error), duration_ms: Some(2340), ..entry(1, Tool) },
        TraceEntry { length: Some(120), ..entry(1, Assistant) },
        TraceEntry { length: Some(48), ..entry(2, User) },
        TraceEntry { tool: Some("agent_preview".into()), outcome: Some(TraceOutcome::Unfinished), ..entry(2, Tool) },
        TraceEntry { duration_ms: Some(12_600), ..entry(2, Tool) },
    ];
    FeedbackTrace { turns: 2, text_turns: 0, truncated: false, entries }
}

fn conversation() -> FeedbackTrace {
    let mut trace = FeedbackTrace { text_turns: 1, truncated: true, ..outline() };
    trace.entries[3].text = Some("The preview stays blank.\nAgain.".into());
    trace
}

pub fn request() -> FeedbackRequest {
    FeedbackRequest {
        id: "feedback-1".into(),
        thread: "session-fake-1".into(),
        turn: 7,
        created_at: "2026-12-20T17:05:11Z".into(),
        status: FeedbackStatus::Pending,
        preview: FeedbackPreview {
            kind: FeedbackKind::Bug,
            subject: "agent_preview".into(),
            expected: "The preview opens the page.".into(),
            actual: "The tool answered with a timeout.".into(),
            workaround: String::new(),
            trace: Some(outline()),
        },
        conversation_trace: Some(conversation()),
        answered_at: None,
    }
}

#[test]
fn a_card_waits_where_it_was_asked_and_shows_exactly_what_save_keeps() {
    assert_eq!([FeedbackDisplay::of(FeedbackStatus::Pending, true), FeedbackDisplay::of(FeedbackStatus::Pending, false)], [FeedbackDisplay::Pending, FeedbackDisplay::PendingElsewhere]);
    let ended = [FeedbackStatus::Saved, FeedbackStatus::Declined, FeedbackStatus::Cancelled].map(|status| FeedbackDisplay::of(status, true).label());
    assert_eq!(ended, ["Saved", "Not saved", "Closed without saving"]);
    let request = request();
    assert_eq!(feedback_card_preview(&request, false), request.preview);
    assert_eq!(feedback_card_preview(&request, true).trace, Some(conversation()));
    assert_eq!(feedback_card_preview(&FeedbackRequest { conversation_trace: None, ..request.clone() }, true), request.preview);
}

#[gpui_kit::test]
fn a_report_reads_as_its_fields_and_the_outline_of_its_turns(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let preview = request().preview;
        let labels = |preview: &FeedbackPreview| feedback_fields(preview, cx).into_iter().map(|(label, _)| label.to_string()).collect::<Vec<_>>();
        assert_eq!(labels(&preview), ["Kind", "About", "Expected", "Happened"]);
        assert_eq!(labels(&FeedbackPreview { workaround: "Used curl.".into(), ..preview.clone() })[4], "Did instead");

        let lines: Vec<String> = feedback_trace_lines(&outline(), cx).into_iter().map(|(line, _)| line.into()).collect();
        let expected = [
            "Turn 1 · You · 1 character",
            "Turn 1 · agent_preview · error · 2.3 s",
            "Turn 1 · Agent · 120 characters",
            "Turn 2 · You · 48 characters",
            "Turn 2 · agent_preview · unfinished",
            "Turn 2 · tool · 13 s",
        ];
        assert_eq!(lines, expected);

        assert_eq!(feedback_trace_summary(&outline(), cx), "Outline of 2 recent turns, no message text");
        assert_eq!(feedback_trace_summary(&conversation(), cx), "Outline of 2 recent turns, message text of the last turn, shortened to fit");
        let older = FeedbackTrace { truncated: false, turns: 5, ..conversation() };
        assert_eq!(feedback_trace_summary(&older, cx), "Outline of 5 recent turns, message text of the last 4 turns");
        assert_eq!(feedback_trace_summary(&FeedbackTrace { turns: 1, entries: Vec::new(), ..outline() }, cx), "Outline of 1 recent turn, no message text");
        assert_eq!(feedback_conversation_hint(&older, cx), "Adds the text of your messages and the agent's replies in the last 4 turns.");

        let copied = feedback_report_text(&FeedbackPreview { trace: Some(conversation()), ..preview.clone() }, cx);
        let copied: Vec<&str> = copied.split('\n').collect();
        assert_eq!(
            copied[..6],
            [
                "Kind: Bug",
                "About: agent_preview",
                "Expected: The preview opens the page.",
                "Happened: The tool answered with a timeout.",
                "",
                "Outline of 2 recent turns, message text of the last turn, shortened to fit"
            ]
        );
        assert_eq!(copied[9..12], ["Turn 2 · You · 48 characters", "    The preview stays blank.", "    Again."]);
        assert_eq!(feedback_report_text(&FeedbackPreview { trace: None, ..preview }, cx).lines().count(), 4);
    });
}

#[test]
fn a_composer_holds_a_triage_prompt_while_it_names_the_playbook() {
    assert!(is_triage_prompt("Read the file \"/Users/fake-user/.agents/app/triage/2026-12-20T17-05-11Z/triage-playbook.md\" and follow it. The sidebar is empty."));
    assert!(!is_triage_prompt("Read the file and follow it."));
}
