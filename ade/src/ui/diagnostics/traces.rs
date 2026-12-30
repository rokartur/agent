//! The lower half of the Diagnostics page: the processes the app started, what they used over a period, and what the
//! app's own trace files say went wrong or ran slow. Drawn from what `diagnostics_resources`,
//! `diagnostics_resource_history` and `diagnostics_traces` return. Adapted from T3 Code,
//! apps/web/src/components/settings/DiagnosticsSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use ade_host::diagnostics::{HistoryBucket, MonitorStatus, ProcessCategory, ResourceHistory, ResourceSnapshot, TraceDiagnostics, TraceErrorKind};
use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Role, SharedString, Window, div, px, relative};

use super::model::{self, Format, PENDING, Tone};
use super::parts::{
    Kind, MicroButton, Room, Row, Table, ago, column, cut, empty_rows, expandable, last_checked, mono, number, problem, problems, refresh_button, signal_actions, small, stat, stats, trace_id_cell,
};
use super::resources::{Act, Processes, Read, figure, figure_in, tall, tree_name, window_selector};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius};
use crate::ui::kit::selectable;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::{Group, Section};

/// The agents, terminals and other processes the app started, with what each runs.
pub fn live(snapshot: &Read<ResourceSnapshot>, processes: Processes, refresh: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let look = look(cx).tokens.clone();
    let data = snapshot.data.as_deref();
    let backend = data.map(|data| &data.groups.backend);
    let numbers = [
        stat("Child Processes", backend.map_or(PENDING.into(), |backend| format.count(backend.process_count)), cx),
        stat("CPU", backend.map_or(PENDING.into(), |backend| format.cpu(backend.cpu_percent)), cx)
            .tip(tr("Total CPU across live child processes of the app. The app itself and its window processes are not included.", cx)),
        stat("Memory", backend.map_or(PENDING.into(), |backend| format.bytes(backend.resident_bytes as f64)), cx)
            .tip(tr("Total resident memory across live child processes of the app. The app itself and its window processes are not included.", cx)),
        stat("App PID", data.map_or(PENDING.into(), |data| data.app_pid.to_string()), cx),
    ];
    let of_monitor = data.filter(|data| data.health.status != MonitorStatus::Ok).and_then(|data| data.health.message.clone());
    let mut failed: Vec<AnyElement> = Vec::new();
    failed.extend(of_monitor.map(|message| problem("monitor-problem", message, Tone::Danger, cx)));
    failed.extend(snapshot.error.clone().map(|error| problem("processes-failed", error, Tone::Danger, cx)));

    let parents = model::parent_pids(&processes.list);
    let mut rows = Vec::new();
    for process in model::visible_processes(processes.list.clone(), &processes.collapsed) {
        let (send, of) = (processes.signal.clone(), process.clone());
        let disabled = !process.signalable || processes.signaling.contains(&model::key(&process));
        rows.push(Row {
            name: model::process_name(&process.name, &process.command).to_string().into(),
            cells: vec![
                // The app itself is not listed, so what it started stands at the edge.
                tree_name(&process, process.depth.saturating_sub(1).min(6), fade(look.success, 0.8), parents.contains(&process.pid), &processes, window, cx),
                figure(format.cpu(process.cpu_percent), cx),
                figure(format.bytes(process.resident_bytes as f64), cx),
                cut(("command", process.pid), process.command.clone(), process.command.clone(), window, cx).text_color(look.text_muted).into_any_element(),
                figure_in(process.pid.to_string(), look.text_muted, cx),
                div().truncate().text_color(look.text_muted).child(model::process_type(&process, cx)).into_any_element(),
                signal_actions(("signals", process.pid), disabled, Rc::new(move |signal, window, cx| send(&of, signal, window, cx)), window, cx),
            ],
        });
    }
    let title = tr("Live Processes", cx);
    let table = Table {
        id: "live-processes",
        name: title.clone(),
        kind: Kind::Dense,
        least: 1040.,
        highest: tall(0.64, 704., window),
        columns: vec![column("Name", 24.), number("CPU", 8.), number("Memory", 10.), column("Command", 33.), number("PID", 8.), column("Type", 11.), number("Kill", 6.).narrow()],
        rows,
        empty: Some(tr(if snapshot.pending && data.is_none() { "Loading live processes..." } else { "No live descendant processes found." }, cx)),
        hover: Some(0.2),
    };
    let checked = last_checked("live-checked", data.map(|data| data.read_at), window, cx);
    let refresh = refresh_button("refresh-processes", "Refresh process diagnostics", snapshot.pending, true, move |window, cx| refresh(window, cx), window, cx);
    let body = div().flex().flex_col().child(stats(numbers, room, window, cx)).children(problems(failed, room, cx)).child(div().border_t_1().border_color(fade(look.border, 0.6)).child(table));
    Section::new(title).action(div().flex().items_center().gap(px(6.)).child(checked).child(refresh)).child(Group::new().child(body)).into_any_element()
}

fn history_chart(buckets: &[HistoryBucket], room: Room, cx: &App) -> Div {
    let format = Format::of(cx);
    let look = look(cx);
    let most = model::cpu_scale(buckets, |bucket| bucket.cpu_percent_peak);
    let bars = buckets.iter().map(|bucket| {
        let (average, peak) = (format.cpu(bucket.cpu_percent_average), format.cpu(bucket.cpu_percent_peak));
        let values: [(&str, &dyn std::fmt::Display); 2] = [("average", &average), ("peak", &peak)];
        let bar = |value: f64, share: f32| div().absolute().left_0().right_0().bottom_0().rounded_t(radius::SM).bg(fade(look.foreground, share)).h(relative((value / most).max(0.02) as f32));
        let bars = div()
            .id(("bucket", bucket.start_at as usize))
            .role(Role::Image)
            .aria_label(tr_with("Average CPU {average}, peak CPU {peak}", &values, cx))
            .relative()
            .h_full()
            .min_w(px(4.))
            .flex_1()
            .child(bar(bucket.cpu_percent_peak, 0.15))
            .child(bar(bucket.cpu_percent_average, 0.6));
        Tooltip::text(tr_with("Avg {average}, peak {peak}", &values, cx)).side(Placement::Bottom).on(bars)
    });
    let plot = div().flex().h(px(112.)).items_end().gap(px(4.)).overflow_hidden().rounded(radius::SM).bg(fade(look.surface_muted, 0.1)).p(px(8.)).children(bars);
    div().border_t_1().border_color(fade(look.border, 0.6)).px(px(room.inset)).py(px(12.)).child(plot)
}

/// CPU and memory of the app's processes over the chosen period.
pub fn history(history: &Read<ResourceHistory>, chosen: usize, choose: impl Fn(usize, &mut App) + 'static, refresh: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let look = look(cx).tokens.clone();
    let data = history.data.as_deref();
    let interval = data.map_or(PENDING.into(), |data| if data.sample_interval_ms == 0 { tr("On demand", cx) } else { format.duration(data.sample_interval_ms.into()).into() });
    let numbers = [
        stat("CPU Time", data.map_or(PENDING.into(), |data| format.cpu_time(data.cpu_time_ms as f64 / 1000., cx)), cx).tip(tr(
            "Approximate active CPU time for the Agent app and everything it started during the selected window. It grows only while sampled processes use CPU and older samples leave as the window moves.",
            cx,
        )),
        stat("Samples", data.map_or(PENDING.into(), |data| format.count(data.sample_count)), cx).tip(tr(
            "In-memory process samples retained by the app. The app samples often while Diagnostics is open and rarely otherwise, and this resets when the app restarts.",
            cx,
        )),
        stat("Interval", interval, cx),
        stat("Processes", data.map_or(PENDING.into(), |data| format.count(data.processes.len() as u32)), cx),
    ];
    let failed = history.error.clone().map(|error| problem("history-failed", error, Tone::Danger, cx)).into_iter().collect();
    let mut rows = Vec::new();
    for (at, process) in data.iter().flat_map(|data| &data.processes).enumerate() {
        let name: SharedString = model::short_process_name(&process.name, &process.command).into();
        let root = process.category == ProcessCategory::App;
        let label = tr_with(if root { "Root process {name}" } else { "Child process {name}" }, &[("name", &name)], cx);
        let dot = div().size(px(6.)).flex_none().rounded_full().bg(if root { fade(look.warning, 0.9) } else { fade(look.success, 0.8) });
        let words = cut(("history-name", at), name, process.command.clone(), window, cx).font_weight(FontWeight::MEDIUM);
        // The room of the button a tree has there.
        let cell = div().flex().w_full().min_w_0().items_center().gap(px(8.)).pl(px(if root { 28. } else { 38. })).child(dot).child(words);
        rows.push(Row {
            name: label,
            cells: vec![
                cell.into_any_element(),
                figure(format.cpu_time(process.cpu_time_ms as f64 / 1000., cx), cx),
                figure(if process.alive { format.cpu(process.cpu_percent_current) } else { "-".into() }, cx),
                figure(format.cpu(process.cpu_percent_average), cx),
                figure(format.cpu(process.cpu_percent_peak), cx),
                figure(format.bytes(process.resident_bytes_peak as f64), cx),
                cut(("history-command", at), process.command.clone(), process.command.clone(), window, cx).text_color(look.text_muted).into_any_element(),
                figure_in(process.pid.to_string(), look.text_muted, cx),
            ],
        });
    }
    let title = tr("Resource History", cx);
    let table = Table {
        id: "history-processes",
        name: title.clone(),
        kind: Kind::Dense,
        least: 980.,
        highest: tall(0.64, 704., window),
        columns: vec![
            column("Process", 24.),
            number("CPU Time", 10.),
            number("Current", 10.),
            number("Average", 10.),
            number("Peak", 10.),
            number("Max Mem", 10.),
            column("Command", 16.),
            number("PID", 10.),
        ],
        rows,
        empty: Some(tr(if history.pending && data.is_none() { "Collecting process resource samples..." } else { "No process resource samples found for this window." }, cx)),
        hover: Some(0.2),
    };
    let selector = window_selector("history-period", "Process history period", &model::HISTORY_WINDOWS, chosen, choose, cx);
    let checked = last_checked("history-checked", data.map(|data| data.read_at), window, cx);
    let refresh = refresh_button("refresh-history", "Refresh resource history", history.pending, true, move |window, cx| refresh(window, cx), window, cx);
    let body = div()
        .flex()
        .flex_col()
        .child(stats(numbers, room, window, cx))
        .children(problems(failed, room, cx))
        .child(history_chart(data.map_or(&[][..], |data| &data.buckets), room, cx))
        .child(div().border_t_1().border_color(fade(look.border, 0.6)).child(table));
    Section::new(title).action(div().flex().items_center().gap(px(6.)).child(selector).child(checked).child(refresh)).child(Group::new().child(body)).into_any_element()
}

/// The names of a list of spans while it is read and while it is empty.
type Words = [&'static str; 2];

/// What the app's trace files hold: how many spans, which failed, which ran long, and what they logged.
pub fn traces(traces: &Read<TraceDiagnostics>, opening: bool, open_error: Option<SharedString>, open: Act, refresh: Act, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let look = look(cx).tokens.clone();
    let data = traces.data.as_deref();
    let loading = traces.pending && data.is_none();
    let count = |of: fn(&TraceDiagnostics) -> u32| data.map_or(PENDING.into(), |data| format.count(of(data)));
    let warns = |of: fn(&TraceDiagnostics) -> u32, tone: Tone| if data.is_some_and(|data| of(data) > 0) { tone } else { Tone::Default };
    let slow = match data {
        Some(data) => tr_with("Spans with a duration of {duration} or longer.", &[("duration", &format.duration(data.slow_span_threshold_ms.into()))], cx),
        None => tr("Spans at or above the configured slow-span threshold.", cx),
    };
    let numbers = [
        stat("Spans", count(|data| data.record_count), cx),
        stat("Failures", count(|data| data.failure_count), cx).tone(warns(|data| data.failure_count, Tone::Danger)),
        stat("Slow Spans", count(|data| data.slow_span_count), cx).tip(slow).tone(warns(|data| data.slow_span_count, Tone::Warning)),
        stat("Parse Errors", count(|data| data.parse_error_count), cx).tone(warns(|data| data.parse_error_count, Tone::Warning)),
    ];
    let mut failed: Vec<AnyElement> = Vec::new();
    failed.extend(open_error.map(|error| problem("open-logs-failed", error, Tone::Danger, cx)));
    if let Some((data, error)) = data.and_then(|data| Some((data, data.error.as_ref()?))) {
        failed.push(if error.kind == TraceErrorKind::TraceFileNotFound {
            div().id("nothing-recorded").role(Role::Status).child(error.message.clone()).into_any_element()
        } else if data.partial_failure {
            problem("trace-partial", tr_with("Some trace files could not be read, so diagnostics may be incomplete. {message}", &[("message", &error.message)], cx), Tone::Warning, cx)
        } else {
            problem("trace-unread", error.message.clone(), Tone::Danger, cx)
        });
    }
    failed.extend(traces.error.clone().map(|error| problem("traces-failed", error, Tone::Danger, cx)));

    let checked = last_checked("traces-checked", data.map(|data| data.read_at), window, cx);
    let folder = MicroButton { disabled: opening, ..MicroButton::new("open-logs", "folder-open", tr("Open logs folder", cx)) };
    let folder = folder.build(window, cx).on_click(move |_, window, cx| open(window, cx));
    let refresh = refresh_button("refresh-traces", "Refresh trace diagnostics", traces.pending, true, move |window, cx| refresh(window, cx), window, cx);
    let body = div().flex().flex_col().child(stats(numbers, room, window, cx)).children(problems(failed, room, cx));
    let action = div().flex().items_center().gap(px(6.)).child(checked).child(folder).child(refresh);
    let mut sections = vec![Section::new(tr("Trace Diagnostics", cx)).action(action).child(Group::new().child(body)).into_any_element()];

    let muted = look.text_muted;
    let name = |words: &str| div().w_full().font_weight(FontWeight::MEDIUM).child(selectable::words(words.to_string(), "")).into_any_element();
    let list = |title: &'static str, [waiting, none]: Words, table: Option<Table>, cx: &App| {
        let body = match table {
            Some(table) => table.into_any_element(),
            None => empty_rows(tr(if loading { waiting } else { none }, cx), room, cx).into_any_element(),
        };
        Section::new(tr(title, cx)).child(Group::new().child(body)).into_any_element()
    };
    let open_table = |id: &'static str, title: &'static str, least: f32, columns: Vec<super::parts::Column>, rows: Vec<Row>, cx: &App| {
        let table = Table { id, name: tr(title, cx), kind: Kind::Open, least, highest: None, columns, rows, empty: None, hover: None };
        (!table.rows.is_empty()).then_some(table)
    };

    let mut rows = Vec::new();
    for (at, failure) in data.iter().flat_map(|data| &data.latest_failures).enumerate() {
        rows.push(Row {
            name: failure.name.clone().into(),
            cells: vec![
                name(&failure.name),
                expandable(("failure", at), failure.cause.clone().into(), 3, "Show full error", window, cx),
                figure(format.duration(failure.duration_ms), cx),
                figure_in(ago(("failure-ended", at), failure.ended_at, window, cx), muted, cx),
            ],
        });
    }
    // The web's columns took what their texts needed; the cause has at most 360 px.
    let columns = vec![column("Span", 32.), column("Cause", 44.), column("Duration", 12.), column("Ended", 12.)];
    let table = open_table("latest-failures", "Latest Failures", 640., columns, rows, cx);
    sections.push(list("Latest Failures", ["Loading failures...", "No failed spans found."], table, cx));

    let mut rows = Vec::new();
    for (at, failure) in data.iter().flat_map(|data| &data.common_failures).enumerate() {
        rows.push(Row {
            name: failure.name.clone().into(),
            cells: vec![
                name(&failure.name),
                figure(format.count(failure.count), cx),
                expandable(("group", at), failure.cause.clone().into(), 3, "Show full error", window, cx),
                figure_in(ago(("group-seen", at), failure.last_seen_at, window, cx), muted, cx),
            ],
        });
    }
    let columns = vec![column("Span", 32.), column("Count", 12.), column("Cause", 44.), column("Last Seen", 12.)];
    let table = open_table("common-failures", "Most Common Failures", 760., columns, rows, cx);
    sections.push(list("Most Common Failures", ["Loading failure groups...", "No repeated failures found."], table, cx));

    let mut rows = Vec::new();
    for (at, span) in data.iter().flat_map(|data| &data.slowest_spans).enumerate() {
        rows.push(Row {
            name: span.name.clone().into(),
            cells: vec![
                name(&span.name),
                figure(format.duration(span.duration_ms), cx),
                figure_in(ago(("slow-ended", at), span.ended_at, window, cx), muted, cx),
                trace_id_cell(("slow-trace", at), span.trace_id.clone(), window, cx),
            ],
        });
    }
    let columns = vec![column("Span", 44.), column("Duration", 14.), column("Ended", 12.), column("Trace", 30.)];
    let table = open_table("slowest-spans", "Slowest Spans", 900., columns, rows, cx);
    sections.push(list("Slowest Spans", ["Loading slow spans...", "No spans found."], table, cx));

    let mut rows = Vec::new();
    for (at, event) in data.iter().flat_map(|data| &data.latest_logs).enumerate() {
        let level = mono(small(500), cx)
            .flex_none()
            .rounded(px(4.))
            .bg(look.surface_muted)
            .px(px(6.))
            .py(px(2.))
            .text_color(fade(look.foreground, 0.8))
            .child(selectable::words(event.level.to_uppercase(), ""));
        rows.push(Row {
            name: event.message.clone().into(),
            cells: vec![
                figure_in(ago(("log-time", at), event.at, window, cx), muted, cx),
                div().flex().child(level).into_any_element(),
                div().truncate().font_weight(FontWeight::MEDIUM).child(selectable::words(event.span.clone(), "")).into_any_element(),
                expandable(("log", at), event.message.clone().into(), 2, "Show full message", window, cx),
                trace_id_cell(("log-trace", at), event.trace_id.clone(), window, cx),
            ],
        });
    }
    let columns = vec![column("Time", 11.), column("Level", 9.), column("Span", 24.), column("Message", 26.), column("Trace", 30.)];
    let table = open_table("span-logs", "Span Logs", 920., columns, rows, cx).map(|table| Table { hover: Some(0.15), ..table });
    sections.push(list("Span Logs", ["Loading recent logs...", "No warnings or errors found."], table, cx));

    let rows = data.iter().flat_map(|data| &data.top_spans).map(|span| Row {
        name: span.name.clone().into(),
        cells: vec![
            name(&span.name),
            figure(format.count(span.count), cx),
            figure(format.count(span.failure_count), cx),
            figure(format.duration(span.average_ms), cx),
            figure(format.duration(span.max_ms), cx),
        ],
    });
    let rows = rows.collect();
    let columns = vec![column("Span", 48.), column("Count", 13.), column("Failures", 13.), column("Average", 13.), column("Max", 13.)];
    let table = open_table("top-spans", "Top Span Names", 760., columns, rows, cx);
    sections.push(list("Top Span Names", ["Loading span names...", "No spans found."], table, cx));
    sections
}
