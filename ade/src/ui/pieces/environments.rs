use ade_host::environments::{EnvironmentsView, Facts, HostKind, HostView, Listener, LocalView, Route, Service, TailnetDevice};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::answered;
use crate::ui::environments::EnvironmentsSettings;
use crate::ui::environments::model::now_ms;
use crate::ui::environments::model::tests::{host, local, view};

fn device(name: &str, refused: &str) -> TailnetDevice {
    TailnetDevice { name: name.into(), os: "macOS".into(), online: true, admitted: refused.is_empty(), refused: refused.into(), desktop: true }
}

fn environments() -> EnvironmentsView {
    let studio = HostView { label: "Studio".into(), is_default: true, listener: Listener::Up { sessions: 3, busy: 1 }, weight: 100, ..host("studio") };
    let mini = HostView { online: false, often_offline: true, ..host("mini") };
    let found = HostView { saved: false, discovered: true, listener: Listener::Down { reason: "Connection refused".into() }, ..host("orchard") };
    let facts = Facts { os: "Linux".into(), arch: "x86_64".into(), agent: "agent 0.1.140".into(), checked: now_ms() - 60_000, ..Facts::default() };
    let build =
        HostView { id: "ssh:build".into(), name: None, label: "Build box".into(), kind: HostKind::Ssh, route: Some(Route::Ssh { target: "build".into() }), facts: Some(facts), ..host("build") };
    EnvironmentsView {
        checked: Some(now_ms() - 5 * 60_000),
        local: LocalView { service: Service::Running { pid: 7 }, listening: true, ..local() },
        default_environment: "studio".into(),
        balancing: true,
        devices: vec![device("studio", ""), device("ci", "a tagged device")],
        ..view(vec![studio, mini, found, build])
    }
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let hold = |cx: &mut App| crate::query::query("environments", |_| async { Ok(environments()) }, cx);
    answered(hold, |_, cx| cx.new(|cx| EnvironmentsSettings::unasked(Some("/w/app".into()), cx)), window, cx)
}
