//! The resource monitor of the Diagnostics page: what the app and everything it started use now, what the machine says
//! about its power, how the monitor itself is doing, the last hour in buckets, the process tree, and the bytes the app
//! counts for its own work. Drawn from what `diagnostics_resources` and `diagnostics_resource_history` return; nothing
//! here reads the system itself. Adapted from T3 Code,
//! apps/web/src/components/settings/ResourceTelemetryDiagnostics.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::HashSet;
use std::rc::Rc;

use ade_host::diagnostics::{HistoryBucket, MonitorHealth, MonitorStatus, ProcessCategory, ProcessInfo, ProcessSignal, ResourceAggregate, ResourceHistory, ResourceSnapshot};
use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Hsla, Role, SharedString, Window, div, linear_color_stop, linear_gradient, px, relative};

use super::model::{self, Format, Key, PENDING, Tone};
use super::parts::{Column, Kind, Room, Row, Table, banner, caps, column, cut, last_sample, mono, number, refresh_button, signal_actions, small, tiny, tone_color};
use crate::i18n::{tr, tr_with};
use crate::look::{duration, fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::badge::{Badge, Tone as BadgeTone};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::label::Label;
use crate::ui::kit::markdown::prose;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::selectable::words;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::{Group, Section, glyph_button};

/// What a page shows of a read: the last answer, why the newest read failed, and whether one is under way.
pub struct Read<T> {
    pub data: Option<Rc<T>>,
    pub error: Option<SharedString>,
    pub pending: bool,
}

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;
pub type OnSignal = Rc<dyn Fn(&ProcessInfo, ProcessSignal, &mut Window, &mut App)>;
pub type OnFold = Rc<dyn Fn(Key, &mut App)>;

/// Which of a table's processes are folded and which a signal is on its way to.
pub struct Processes {
    pub list: Vec<ProcessInfo>,
    pub collapsed: HashSet<Key>,
    pub signaling: HashSet<Key>,
    pub fold: OnFold,
    pub signal: OnSignal,
}

fn monitor_badge(id: &'static str, label: Option<SharedString>, status: MonitorStatus, cx: &App) -> Badge {
    let word = model::monitor_status_label(status, cx);
    let tone = match model::monitor_tone(status) {
        Tone::Default => BadgeTone::Success,
        Tone::Warning => BadgeTone::Warning,
        Tone::Danger => BadgeTone::Danger,
    };
    Badge::new(id, label.map_or(word.clone(), |label| format!("{label} {word}").into())).tone(tone).small()
}

pub fn window_selector(id: &'static str, label: &str, windows: &[(u32, u32)], chosen: usize, choose: impl Fn(usize, &mut App) + 'static, cx: &App) -> SegmentedControl {
    let options: Vec<SharedString> = windows.iter().map(|(window, _)| model::history_window(*window, cx)).collect();
    SegmentedControl::new(id, tr(label, cx), options, chosen).on_choose(move |at, _, cx| choose(at, cx))
}

struct IconStat {
    glyph: &'static str,
    label: &'static str,
    value: SharedString,
    detail: Option<SharedString>,
    tone: Tone,
}

fn icon_stat(stat: IconStat, room: Room, cx: &App) -> Div {
    let IconStat { glyph, label, value, detail, tone } = stat;
    let look = look(cx);
    let (muted, over) = (look.text_muted, fade(look.foreground, 0.65));
    let label = tr(label, cx);
    // Its own state colors the icon alone, so the group carries the pointer over the whole block.
    let group: SharedString = format!("stat {label}").into();
    let mark = div()
        .id(group.clone())
        .flex()
        .flex_none()
        .text_color(fade(muted, 0.55))
        .transition_colors(duration::FAST)
        .group_hover(group.clone(), move |style| style.text_color(over))
        .child(icon(glyph, 14.));
    let number = mono(text(div(), 400, 24., 32.), cx).mt(px(10.)).overflow_hidden().whitespace_nowrap().text_color(tone_color(tone, cx));
    div()
        .group(group)
        .min_w_0()
        .px(px(room.inset))
        .py(px(16.))
        .child(tiny(400).flex().items_center().gap(px(8.)).text_color(fade(muted, 0.7)).child(mark).child(caps(label)))
        .child(number.child(Label::new(value).tracking(-0.05).truncate()))
        .children(detail.map(|detail| tiny(400).mt(px(6.)).truncate().text_color(fade(muted, 0.6)).child(detail)))
}

fn metric(label: &str, value: String, cx: &App) -> Div {
    let look = look(cx);
    let value = mono(text(div(), 500, 12., 16.), cx).truncate().text_color(fade(look.foreground, 0.9)).child(value);
    div().min_w_0().child(tiny(400).text_color(fade(look.text_muted, 0.45)).child(caps(tr(label, cx)))).child(value)
}

fn aggregate_card(label: &str, accent: Hsla, of: &ResourceAggregate, format: &Format, room: Room, cx: &App) -> Div {
    let look = look(cx);
    let pill = mono(tiny(400), cx)
        .rounded(radius::MD)
        .bg(fade(look.surface_muted, 0.55))
        .px(px(6.))
        .py(px(2.))
        .text_color(fade(look.text_muted, 0.7))
        .child(Label::new(model::processes(of.process_count, cx)));
    let metrics =
        [("CPU", format.cpu(of.cpu_percent)), ("Memory", format.bytes(of.resident_bytes as f64)), ("Read", format.rate(of.io_read_per_second)), ("Write", format.rate(of.io_write_per_second))];
    div()
        .relative()
        .min_w_0()
        .px(px(room.inset))
        .py(px(16.))
        .child(div().absolute().left(px(20.)).right(px(20.)).top_0().h(px(2.)).rounded_full().opacity(0.75).bg(accent))
        .child(div().flex().items_center().justify_between().gap(px(12.)).child(tiny(400).text_color(fade(look.text_muted, 0.75)).child(caps(tr(label, cx)))).child(pill))
        .child(div().mt(px(14.)).grid().grid_cols(2).gap_x(px(16.)).gap_y(px(10.)).children(metrics.map(|(label, value)| metric(label, value, cx))))
}

/// What the app and everything it started use right now.
pub fn monitor(snapshot: &Read<ResourceSnapshot>, refresh: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let data = snapshot.data.as_deref();
    let all = data.map(|data| &data.groups.all);
    let totals = data.map(|data| model::process_totals(&data.processes));
    let limit = data.and_then(|data| data.host.cpu_speed_limit_percent);
    let throughput = |value: Option<Option<f64>>| match value {
        None => PENDING.into(),
        Some(None) => tr("Unavailable", cx),
        Some(value) => format.rate(value).into(),
    };
    let observed = |bytes: Option<u64>| bytes.map(|bytes| tr_with("{bytes} observed", &[("bytes", &format.bytes(bytes as f64))], cx));
    let numbers = [
        IconStat {
            glyph: "cpu",
            label: "Current CPU",
            value: all.map_or(PENDING.into(), |all| format.cpu(all.cpu_percent).into()),
            detail: totals.as_ref().map(|totals| tr_with("{time} observed CPU time", &[("time", &format.cpu_time(totals.cpu_time_ms as f64 / 1000., cx))], cx)),
            tone: Tone::Default,
        },
        IconStat {
            glyph: "memory-stick",
            label: "Resident memory",
            value: all.map_or(PENDING.into(), |all| format.bytes(all.resident_bytes as f64).into()),
            detail: totals.as_ref().map(|totals| tr_with("{bytes} combined process peaks", &[("bytes", &format.bytes(totals.peak_resident_bytes as f64))], cx)),
            tone: Tone::Default,
        },
        IconStat {
            glyph: "activity",
            label: "Process count",
            value: all.map_or(PENDING.into(), |all| all.process_count.to_string().into()),
            detail: data.map(|data| tr_with("{backend} backend · {desktop} desktop", &[("backend", &data.groups.backend.process_count), ("desktop", &data.groups.desktop.process_count)], cx)),
            tone: Tone::Default,
        },
        IconStat {
            glyph: "hard-drive",
            label: "Read throughput",
            value: throughput(all.map(|all| all.io_read_per_second)),
            detail: observed(totals.as_ref().and_then(|totals| totals.io_read_bytes)),
            tone: Tone::Default,
        },
        IconStat {
            glyph: "database",
            label: "Write throughput",
            value: throughput(all.map(|all| all.io_write_per_second)),
            detail: observed(totals.as_ref().and_then(|totals| totals.io_write_bytes)),
            tone: all.map_or(Tone::Default, |all| model::write_tone(all.io_write_per_second)),
        },
        IconStat {
            glyph: "gauge",
            label: "CPU speed limit",
            value: match (data, limit) {
                (None, _) => PENDING.into(),
                (_, None) => tr("Unknown", cx),
                (_, Some(limit)) => format!("{}%", format.fixed(limit.into(), 0)).into(),
            },
            detail: data.filter(|data| data.host.low_power_mode == Some(true)).map(|_| tr("Low power mode is on", cx)),
            tone: if limit.is_some_and(|limit| limit < 80) { Tone::Warning } else { Tone::Default },
        },
    ];
    let look = look(cx).tokens.clone();
    let live = data.is_some_and(|data| data.sample_interval_ms > 0);
    let pace = data.map_or(tr("Sampling every ...", cx), |data| format.sampling_status(data.sample_interval_ms, cx));
    let from = fade(look.surface_muted, 0.45);
    // The web's gradient has a third color in its middle, which lies on the line between the other two.
    let ground = linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(Hsla { a: 0., ..from }, 1.));
    let intro = div()
        .flex()
        .map(|row| if room.sm { row.items_center().justify_between() } else { row.flex_col() })
        .gap(px(12.))
        .border_b_1()
        .border_color(fade(look.border, 0.6))
        .bg(ground)
        .rounded_t(px(11.))
        .px(px(room.inset))
        .py(px(16.))
        .child(
            div()
                .min_w_0()
                .child(tiny(400).text_color(fade(look.text_muted, 0.7)).child(caps(tr("Agent system footprint", cx))))
                .child(div().mt(px(4.)).max_w(px(576.)).child(prose(tr("Live counters for the app, its agents, its terminals and its window processes.", cx), 12., 19.5, look.text_muted).pretty())),
        )
        .child(
            tiny(400)
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .text_color(fade(look.text_muted, 0.65))
                .child(div().size(px(6.)).rounded_full().bg(if live { look.success } else { fade(look.text_muted, 0.55) }))
                .child(div().min_w_0().child(pace)),
        );
    let columns = if room.lg {
        3
    } else if room.sm {
        2
    } else {
        1
    };
    let line = fade(look.border, 0.55);
    // `divide-x divide-y`: a line under and beside every block but the last one.
    let blocks = numbers.map(|stat| icon_stat(stat, room, cx)).into_iter().enumerate().map(|(at, block)| if at < 5 { block.border_b_1().border_r_1().border_color(line) } else { block });
    let grid = div().grid().grid_cols(columns).children(blocks);
    let error = snapshot.error.clone().map(|error| banner("monitor-failed", error, room, cx).border_t_1());
    let cards = data.map(|data| {
        let edge = fade(look.border, 0.6);
        let cards = [("Backend + agents", look.success, &data.groups.backend), ("Desktop", look.info, &data.groups.desktop), ("All Agent processes", look.warning, &data.groups.all)];
        let cards = cards.map(|(label, accent, of)| aggregate_card(label, fade(accent, 0.8), of, &format, room, cx).border_color(edge));
        let cards = cards.into_iter().enumerate().map(|(at, card)| match (at, room.md) {
            (0, _) => card,
            (_, true) => card.border_l_1(),
            (_, false) => card.border_t_1(),
        });
        div().grid().grid_cols(if room.md { 3 } else { 1 }).border_t_1().border_color(edge).bg(fade(look.surface_muted, 0.1)).rounded_b(px(11.)).children(cards)
    });
    let badge = data.map(|data| monitor_badge("monitor", Some(tr("Monitor", cx)), data.health.status, cx));
    let sampled = last_sample("monitor-sample", data.map(|data| data.read_at), window, cx);
    let refresh = {
        let tip = tr("Refresh telemetry snapshot", cx);
        let button = super::parts::MicroButton {
            tip,
            large: false,
            spinning: snapshot.pending,
            disabled: snapshot.pending,
            ..super::parts::MicroButton::new("refresh-telemetry", "refresh-cw", tr("Refresh resource telemetry", cx))
        };
        button.build(window, cx).on_click(move |_, window, cx| refresh(window, cx))
    };
    Section::new(tr("Resource monitor", cx))
        .icon("activity")
        .action(div().flex().items_center().gap(px(8.)).children(badge).child(sampled).child(refresh))
        .child(Group::new().child(div().flex().flex_col().child(intro).child(grid).children(error).children(cards)))
        .into_any_element()
}

fn detail(label: &str, value: impl Into<SharedString>, warns: bool, cx: &App) -> Div {
    let look = look(cx);
    let value = mono(small(400), cx).min_w_0().truncate().text_color(if warns { look.warning } else { fade(look.foreground, 0.85) }).child(value.into());
    line(div(), cx).items_center().py(px(10.)).child(small(400).flex_none().text_color(fade(look.text_muted, 0.75)).child(tr(label, cx))).child(value)
}

/// A row of a panel, with a line over it.
fn line(row: Div, cx: &App) -> Div {
    row.flex().justify_between().gap(px(16.)).border_t_1().border_color(fade(look(cx).border, 0.5))
}

fn health_source(health: &MonitorHealth, cx: &App) -> Div {
    let look = look(cx);
    let said = health.message.clone().map_or_else(|| tr("No reported errors", cx), Into::into);
    line(div(), cx)
        .items_start()
        .py(px(12.))
        .child(div().min_w_0().child(text(div(), 500, 14., 20.).child(tr("Process monitor", cx))).child(text(div(), 400, 11., 16.).mt(px(4.)).text_color(fade(look.text_muted, 0.65)).child(said)))
        .child(monitor_badge("health", None, health.status, cx))
}

fn panel_title(glyph: &str, label: &str, cx: &App) -> Div {
    let look = look(cx);
    let mark = div().flex().size(px(24.)).flex_none().items_center().justify_center().rounded(radius::MD).bg(fade(look.surface_muted, 0.6)).child(icon(glyph, 14.));
    tiny(400).mb(px(12.)).flex().items_center().gap(px(8.)).text_color(fade(look.text_muted, 0.7)).child(mark).child(caps(tr(label, cx)))
}

/// What the machine says about its power, and how the monitor that reads all this is doing.
pub fn host(snapshot: &Read<ResourceSnapshot>, retrying: bool, retry: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let data = snapshot.data.as_deref();
    let look = look(cx).tokens.clone();
    let state = match data.filter(|data| model::has_host_signal(&data.host)) {
        Some(ResourceSnapshot { host, .. }) => {
            let low = match host.low_power_mode {
                None => "Unknown",
                Some(true) => "Enabled",
                Some(false) => "Disabled",
            };
            let limit = host.cpu_speed_limit_percent;
            div().child(detail("Power source", model::power_source_label(host.power_source.as_deref(), cx), false, cx)).child(detail("Low power mode", tr(low, cx), false, cx)).child(detail(
                "CPU speed limit",
                limit.map_or(tr("Unknown", cx), |limit| format!("{}%", format.fixed(limit.into(), 0)).into()),
                limit.is_some_and(|limit| limit < 80),
                cx,
            ))
        }
        None => {
            let title = if data.is_some() { "Host power signals unavailable" } else { "Waiting for host state." };
            let about = data.map(|_| {
                let words = tr("This system does not report its power source or CPU speed limit. Process telemetry remains fully active.", cx);
                small(400).mt(px(6.)).max_w(px(384.)).text_color(fade(look.text_muted, 0.7)).child(words)
            });
            div()
                .rounded(radius::XL)
                .border_1()
                .border_dashed()
                .border_color(fade(look.border, 0.7))
                .bg(fade(look.surface_muted, 0.2))
                .px(px(16.))
                .py(px(20.))
                .child(text(div(), 500, 14., 20.).child(tr(title, cx)))
                .children(about)
        }
    };
    let health = match data.map(|data| &data.health) {
        Some(health) => div()
            .child(health_source(health, cx))
            .child(detail("Collection time", format.duration_micros(f64::from(health.collection_ms) * 1000.), false, cx))
            .child(detail("Process scan", tr_with("{retained}/{scanned} retained", &[("retained", &health.retained), ("scanned", &health.scanned)], cx), false, cx))
            .child(detail("Inaccessible", health.inaccessible.to_string(), health.inaccessible > 0, cx))
            .child(detail("I/O counters", tr(if health.io_supported { "Per process" } else { "Unavailable" }, cx), false, cx))
            .child(detail("Restarts", health.restarts.to_string(), false, cx)),
        None => text(div(), 400, 12., 16.).py(px(16.)).text_color(look.text_muted).child(tr("Waiting for collector health.", cx)),
    };
    let panel = |title: Div, body: Div| div().min_w_0().px(px(room.inset)).py(px(16.)).child(title).child(body);
    let second = panel(panel_title("gauge", "Collection health", cx), health).border_color(fade(look.border, 0.6));
    let second = if room.md { second.border_l_1() } else { second.border_t_1() };
    let panels = div().grid().grid_cols(if room.md { 2 } else { 1 }).child(panel(panel_title("battery", "Host state", cx), state)).child(second);
    let section = Section::new(tr("Host & collection", cx)).icon("gauge");
    let offered = model::shows_monitor_retry(data.map(|data| data.health.status), snapshot.error.is_some());
    let section = if offered {
        section.action(Button::new("retry-monitor").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Retry monitor", cx)).loading(retrying).on_click(move |_, window, cx| retry(window, cx)))
    } else {
        section
    };
    section.child(Group::new().child(panels)).into_any_element()
}

fn chart(buckets: &[HistoryBucket], room: Room, cx: &App) -> Div {
    let format = Format::of(cx);
    let look = look(cx);
    let cpu = model::cpu_scale(buckets, |bucket| bucket.cpu_percent_average);
    let io = buckets.iter().map(|bucket| (bucket.io_read_bytes + bucket.io_write_bytes) as f64).fold(1., f64::max);
    let key = [("CPU average", fade(look.foreground, 0.7)), ("I/O reads", fade(look.info, 0.7)), ("I/O writes", fade(look.warning, 0.8))];
    let key = key.map(|(label, color)| div().flex().items_center().gap(px(6.)).child(div().h(px(6.)).w(px(12.)).rounded_full().bg(color)).child(tr(label, cx)));
    let bar = |height: f64, color: Hsla| div().flex_1().min_w_0().h(relative(height.min(100.) as f32 / 100.)).rounded_t(radius::SM).bg(color);
    let bars = buckets.iter().map(|bucket| {
        let lines: Vec<SharedString> = vec![
            tr_with("CPU avg {percent}", &[("percent", &format.cpu(bucket.cpu_percent_average))], cx),
            tr_with("CPU peak {percent}", &[("percent", &format.cpu(bucket.cpu_percent_peak))], cx),
            tr_with("Read {bytes}", &[("bytes", &format.bytes(bucket.io_read_bytes as f64))], cx),
            tr_with("Write {bytes}", &[("bytes", &format.bytes(bucket.io_write_bytes as f64))], cx),
        ];
        let name = lines.join(", ");
        let tip = Tooltip::rich(move |_, _| div().flex().flex_col().gap(px(2.)).children(lines.clone())).side(Placement::Bottom);
        let bars = div()
            .id(("bucket", bucket.start_at as usize))
            .role(Role::Image)
            .aria_label(name)
            .relative()
            .flex()
            .h_full()
            .min_w(px(4.))
            .flex_1()
            .items_end()
            .gap(px(1.))
            .child(bar(model::bar_height(bucket.cpu_percent_average, cpu, 2.), fade(look.foreground, 0.65)))
            .child(bar(model::bar_height(bucket.io_read_bytes as f64, io, 1.), fade(look.info, 0.7)))
            .child(bar(model::bar_height(bucket.io_write_bytes as f64, io, 1.), fade(look.warning, 0.8)));
        tip.on(bars)
    });
    let plot = div()
        .flex()
        .h(px(128.))
        .items_end()
        .gap(px(4.))
        .overflow_hidden()
        .rounded(radius::LG)
        .border_1()
        .border_color(fade(look.border, 0.4))
        .bg(fade(look.surface_muted, 0.08))
        .px(px(8.))
        .pt(px(12.))
        .pb(px(8.));
    div()
        .px(px(room.inset))
        .py(px(16.))
        .child(tiny(400).mb(px(12.)).flex().flex_wrap().items_center().gap_x(px(16.)).gap_y(px(4.)).text_color(fade(look.text_muted, 0.65)).children(key))
        .child(plot.children(bars))
}

/// A number of a table, in the code font.
pub fn figure(value: impl Into<SharedString>, cx: &App) -> AnyElement {
    figure_in(value, look(cx).foreground, cx)
}

pub fn figure_in(value: impl Into<SharedString>, color: Hsla, cx: &App) -> AnyElement {
    mono(div(), cx).whitespace_nowrap().text_color(color).child(words(value, "")).into_any_element()
}

/// The chosen period in buckets, and what each process did in it.
pub fn timeline(history: &Read<ResourceHistory>, chosen: usize, choose: impl Fn(usize, &mut App) + 'static, refresh: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let look = look(cx).tokens.clone();
    let data = history.data.as_deref();
    let mut rows = Vec::new();
    for (at, process) in data.iter().flat_map(|data| &data.processes).enumerate() {
        let (name, command) = (&process.name, &process.command);
        let (shown, whole) = (if name.is_empty() { command } else { name }, if command.is_empty() { name } else { command });
        rows.push(Row {
            name: shown.clone().into(),
            cells: vec![
                cut(("timeline-name", at), shown.clone(), whole.clone(), window, cx).font_weight(gpui_kit::FontWeight::MEDIUM).into_any_element(),
                small(400).truncate().text_color(look.text_muted).child(model::category_label(process.category, cx)).into_any_element(),
                figure(format.cpu_time(process.cpu_time_ms as f64 / 1000., cx), cx),
                figure(format.cpu(process.cpu_percent_peak), cx),
                figure(format.bytes(process.resident_bytes_peak as f64), cx),
                figure_in(format.bytes(process.io_read_bytes as f64), look.info, cx),
                figure_in(format.bytes(process.io_write_bytes as f64), look.warning, cx),
                figure_in(process.samples.to_string(), look.text_muted, cx),
                figure_in(process.pid.to_string(), look.text_muted, cx),
            ],
        });
    }
    let table = Table {
        id: "timeline-processes",
        name: tr("Processes in this period", cx),
        kind: Kind::Fine,
        least: 1020.,
        highest: Some(448.),
        columns: vec![
            column("Process", 24.),
            column("Category", 11.),
            number("CPU Time", 10.),
            number("Peak CPU", 10.),
            number("Peak Mem", 11.),
            number("Read", 11.),
            number("Write", 11.),
            number("Samples", 7.),
            number("PID", 5.),
        ],
        rows,
        empty: data.map(|_| tr("No retained process samples in this window.", cx)),
        hover: Some(0.2),
    };
    let error = history.error.clone().map(|error| banner("timeline-failed", error, room, cx).border_b_1());
    let selector = window_selector("timeline-period", "Resource history period", &model::TIMELINE_WINDOWS, chosen, choose, cx);
    let refresh = refresh_button("refresh-timeline", "Refresh resource timeline", history.pending, false, move |window, cx| refresh(window, cx), window, cx);
    let buckets = data.map_or(&[][..], |data| &data.buckets);
    let body = div().flex().flex_col().children(error).child(chart(buckets, room, cx)).child(div().border_t_1().border_color(fade(look.border, 0.6)).child(table));
    Section::new(tr("Resource timeline", cx)).icon("hard-drive").action(div().flex().items_center().gap(px(8.)).child(selector).child(refresh)).child(Group::new().child(body)).into_any_element()
}

/// A process under what started it: `depth` steps in, with a button that folds what it started.
pub fn tree_name(process: &ProcessInfo, depth: u32, dot: Hsla, folds: bool, of: &Processes, window: &mut Window, cx: &mut App) -> AnyElement {
    let key = model::key(process);
    let name: SharedString = model::process_name(&process.name, &process.command).to_string().into();
    let fold = if folds {
        let shut = of.collapsed.contains(&key);
        let label = tr_with(if shut { "Expand {name}" } else { "Collapse {name}" }, &[("name", &name)], cx);
        let fold = of.fold.clone();
        glyph_button(("fold", process.pid), if shut { "chevron-right" } else { "chevron-down" }, 14., label, window, cx).aria_expanded(!shut).on_click(move |_, _, cx| fold(key, cx)).into_any_element()
    } else {
        div().size(px(20.)).flex_none().into_any_element()
    };
    let whole = if process.command.is_empty() { process.name.clone() } else { process.command.clone() };
    let words = cut(("name", process.pid), name, whole, window, cx).font_weight(gpui_kit::FontWeight::MEDIUM);
    div().flex().w_full().min_w_0().items_center().gap(px(8.)).pl(px(depth as f32 * 10.)).child(fold).child(div().size(px(6.)).flex_none().rounded_full().bg(dot)).child(words).into_any_element()
}

/// The highest a table of processes is, in a window of this height.
pub fn tall(share: f32, most: f32, window: &Window) -> Option<f32> {
    Some((f32::from(window.viewport_size().height) * share).min(most))
}

/// The app and everything it started, each under what started it.
pub fn tree(snapshot: Option<&ResourceSnapshot>, processes: Processes, window: &mut Window, cx: &mut App) -> AnyElement {
    let format = Format::of(cx);
    let look = look(cx).tokens.clone();
    let parents = model::parent_pids(&processes.list);
    let mut rows = Vec::new();
    for process in model::visible_processes(processes.list.clone(), &processes.collapsed) {
        let dot = match process.category {
            ProcessCategory::App => look.tone_violet,
            ProcessCategory::Window => look.info,
            _ => look.success,
        };
        let kill = if process.signalable {
            let (send, of) = (processes.signal.clone(), process.clone());
            signal_actions(("signals", process.pid), processes.signaling.contains(&model::key(&process)), Rc::new(move |signal, window, cx| send(&of, signal, window, cx)), window, cx)
        } else {
            tiny(400).text_color(fade(look.text_muted, 0.35)).child("-").into_any_element()
        };
        rows.push(Row {
            name: model::process_name(&process.name, &process.command).to_string().into(),
            cells: vec![
                tree_name(&process, process.depth.min(7), dot, parents.contains(&process.pid), &processes, window, cx),
                small(400).truncate().text_color(look.text_muted).child(model::category_label(process.category, cx)).into_any_element(),
                figure(format.cpu(process.cpu_percent), cx),
                figure(format.cpu_time(process.cpu_time_ms as f64 / 1000., cx), cx),
                figure(format.bytes(process.resident_bytes as f64), cx),
                figure_in(format.rate(process.io_read_per_second), look.info, cx),
                figure_in(format.rate(process.io_write_per_second), look.warning, cx),
                figure_in(format.bytes_or_absent(process.io_read_bytes), look.text_muted, cx),
                figure_in(format.bytes_or_absent(process.io_write_bytes), look.text_muted, cx),
                figure_in(process.pid.to_string(), look.text_muted, cx),
                kill,
            ],
        });
    }
    let columns: Vec<Column> = vec![
        column("Process", 20.),
        column("Category", 10.),
        number("CPU", 7.),
        number("CPU Time", 8.),
        number("Memory", 9.),
        number("Read/s", 9.),
        number("Write/s", 9.),
        number("Read Total", 10.),
        number("Write Total", 8.),
        number("PID", 6.),
        number("Kill", 4.).narrow(),
    ];
    let title = tr("Live process tree", cx);
    let table = Table {
        id: "process-tree",
        name: title.clone(),
        kind: Kind::Fine,
        least: 1320.,
        highest: tall(0.68, 768., window),
        columns,
        rows,
        empty: Some(tr("Waiting for the native process monitor.", cx)),
        hover: Some(0.2),
    };
    let section = Section::new(title).icon("cpu");
    let section = if snapshot.is_some() {
        section.action(tiny(400).flex().gap(px(4.)).text_color(fade(look.text_muted, 0.55)).child(tr("Identity:", cx)).child(mono(div(), cx).child(tr("PID + start time", cx))))
    } else {
        section
    };
    section.child(Group::new().child(table)).into_any_element()
}

/// The bytes the app counts where its own code reads and writes, by what the work was for.
pub fn attribution(snapshot: Option<&ResourceSnapshot>, window: &mut Window, cx: &mut App) -> AnyElement {
    let (room, format) = (Room::of(window, cx), Format::of(cx));
    let look = look(cx).tokens.clone();
    let cell = |words: &str, color: Hsla| div().truncate().text_color(color).child(words.to_string());
    let rows = snapshot.iter().flat_map(|snapshot| &snapshot.attribution).map(|entry| Row {
        name: format!("{}, {}", entry.component, entry.operation).into(),
        cells: vec![
            cell(&entry.component, look.foreground).font_weight(gpui_kit::FontWeight::MEDIUM).into_any_element(),
            cell(&entry.operation, look.text_muted).into_any_element(),
            figure_in(format.bytes(entry.read_bytes as f64), look.info, cx),
            figure_in(format.bytes(entry.write_bytes as f64), look.warning, cx),
            figure(entry.count.to_string(), cx),
            figure_in(format!("{}s", format.duration_seconds(entry.duration_micros as f64 / 1_000_000.)), look.text_muted, cx),
        ],
    });
    let title = tr("Instrumented application I/O", cx);
    let table = Table {
        id: "attribution",
        name: title.clone(),
        kind: Kind::Fine,
        least: 720.,
        highest: None,
        columns: vec![column("Component", 22.), column("Operation", 28.), number("Logical Read", 14.), number("Logical Write", 14.), number("Count", 10.), number("Time", 12.)],
        rows: rows.collect(),
        empty: snapshot.map(|_| tr("No instrumented application I/O has been recorded yet.", cx)),
        hover: Some(0.2),
    };
    let about = tr(
        "Native counters identify which process is reading or writing. These application-level counters identify known Agent operations so process spikes can be correlated with specific persistence and logging paths.",
        cx,
    );
    let about = small(400).bg(fade(look.surface_muted, 0.15)).rounded_t(px(11.)).px(px(room.inset)).py(px(12.)).text_color(look.text_muted).child(about);
    let body = div().flex().flex_col().child(about).child(div().border_t_1().border_color(fade(look.border, 0.6)).child(table));
    let note = tiny(400).text_color(fade(look.text_muted, 0.55)).child(tr("Logical bytes by operation", cx));
    Section::new(title).icon("database").action(note).child(Group::new().child(body)).into_any_element()
}
