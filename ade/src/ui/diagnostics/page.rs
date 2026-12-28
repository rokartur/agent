//! The Diagnostics detail page: what the app's own processes use, what its trace file holds, and where the user has it
//! export telemetry. This file reads, signals and refreshes; the sections it lays out are plain views of what it hands
//! them. Adapted from T3 Code, apps/web/src/components/settings/DiagnosticsSettings.tsx and
//! ResourceTelemetryDiagnostics.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT
//! license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use ade_host::diagnostics::{self as host_diagnostics, ProcessInfo, ProcessSignal, ResourceHistory, ResourceSnapshot, TraceDiagnostics};
use ade_host::shell::{self, AppHandle};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, ScrollHandle, SharedString, Subscription, Task, Window, div, px};

use super::model::{self, DEFAULT_WINDOW, HISTORY_WINDOWS, Key, TIMELINE_WINDOWS};
use super::otlp::TelemetryExport;
use super::parts::{COLUMN, Room};
use super::resources::{self, Act, Processes, Read};
use super::traces;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::selectable;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::settings::layout;

const RESOURCES: &str = "diagnostics/resources";
const HISTORY: &str = "diagnostics/history/";
/// How often a page that shows the monitor says so. The app forgets a window that has been silent for 45 s.
const WATCH_BEAT: Duration = Duration::from_secs(15);

fn read<T: 'static>(held: &Held<T>, cx: &App) -> Read<T> {
    Read { data: held.data(cx).cloned(), error: held.error(cx).cloned(), pending: held.read(cx).loading }
}

/// Whether anything of the window can be seen: a page in a hidden one asks for nothing by itself.
type Seen = Rc<Cell<bool>>;

/// What the app's processes did over a window, read again at the pace of its buckets.
struct Period {
    windows: &'static [(u32, u32)],
    at: usize,
    held: Held<ResourceHistory>,
    /// The last answer of any window, shown until the chosen one has its own.
    shown: Option<Rc<ResourceHistory>>,
    _answer: Subscription,
    _again: Task<()>,
}

impl Period {
    fn new(windows: &'static [(u32, u32)], at: usize, shown: Option<Rc<ResourceHistory>>, seen: &Seen, cx: &mut Context<DiagnosticsPage>) -> Period {
        let (window, bucket) = windows[at];
        let ask = move |app: AppHandle| async move { host_diagnostics::diagnostics_resource_history(app.state(), window, bucket).await };
        let held = query::query(format!("{HISTORY}{window}/{bucket}"), ask, cx);
        query::reopened(&held, cx);
        let again = held.downgrade();
        let (pace, seen) = (Duration::from_millis(bucket.min(30_000).into()), seen.clone());
        let _again = cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(pace).await;
                if !seen.get() {
                    continue;
                }
                if again.update(cx, |query, cx| query.refetch(cx)).is_err() {
                    return;
                }
            }
        });
        Period { windows, at, _answer: query::watch(&held, cx), held, shown, _again }
    }

    fn read(&mut self, cx: &App) -> Read<ResourceHistory> {
        if let Some(data) = self.held.data(cx) {
            self.shown = Some(data.clone());
        }
        Read { data: self.shown.clone(), ..read(&self.held, cx) }
    }

    fn choose(&mut self, at: usize, seen: &Seen, cx: &mut Context<DiagnosticsPage>) {
        *self = Period::new(self.windows, at, self.shown.take(), seen, cx);
        cx.notify();
    }
}

pub struct DiagnosticsPage {
    seen: Seen,
    snapshot: Held<ResourceSnapshot>,
    timeline: Period,
    history: Period,
    traces: Held<TraceDiagnostics>,
    /// The processes a signal is on its way to, or waits for an answer.
    signaling: HashSet<Key>,
    folded: [HashSet<Key>; 2],
    retrying: bool,
    logs: OpenLogs,
    /// Made once the tables over it have their height, so a link to it lands on it, and kept from then on: what the
    /// user typed in it stays.
    export: Option<Entity<TelemetryExport>>,
    scroll: ScrollHandle,
    _beat: Task<()>,
    _watched: Vec<Subscription>,
}

/// Shows the folder of the logs, and says why it could not.
#[derive(Default)]
pub struct OpenLogs {
    pub opening: bool,
    pub error: Option<SharedString>,
}

impl OpenLogs {
    pub fn open<V: 'static>(view: &mut V, of: fn(&mut V) -> &mut OpenLogs, cx: &mut Context<V>) {
        if of(view).opening {
            return;
        }
        *of(view) = OpenLogs { opening: true, error: None };
        cx.notify();
        let opened = host::blocking(|app| host_diagnostics::diagnostics_open_logs(app.state()), cx);
        cx.spawn(async move |view, cx| {
            let answer = opened.await;
            let _ = view.update(cx, |view, cx| {
                let error = answer.err().map(|error| if error.is_empty() { tr("Unable to open logs folder.", cx) } else { error.into() });
                *of(view) = OpenLogs { opening: false, error };
                cx.notify();
            });
        })
        .detach();
    }
}

fn watch(caller: &shell::Window, app: &AppHandle, watching: bool) {
    host_diagnostics::diagnostics_watch(caller.clone(), app.state(), watching);
}

impl DiagnosticsPage {
    pub fn new(window: &mut Window, cx: &mut Context<DiagnosticsPage>) -> DiagnosticsPage {
        // While the page shows them it says so, the app samples every two seconds and sends each sample as an event.
        let (caller, app) = (host::caller(window, cx), host::app(cx));
        // Said before the first read, which then tells the pace of a page in view.
        let seen: Seen = Rc::new(Cell::new(window.is_visible()));
        if seen.get() {
            watch(&caller, &app, true);
        }
        let (last, back) = ((caller.clone(), app.clone()), (caller.clone(), app.clone()));
        let snapshot = query::query(RESOURCES, |app: AppHandle| async move { host_diagnostics::diagnostics_resources(app.state()).await }, cx).fresh_for(query::ALWAYS, cx);
        let traces = query::query("diagnostics/traces", |app: AppHandle| async move { host_diagnostics::diagnostics_traces(app.state()).await }, cx).fresh_for(query::ALWAYS, cx);
        let _watched = vec![
            query::watch(&snapshot, cx),
            query::watch(&traces, cx),
            host::on(host_diagnostics::RESOURCES_EVENT, cx, |_: &mut DiagnosticsPage, sample: ResourceSnapshot, cx| query::set(RESOURCES, sample, cx)),
            cx.on_release(move |_, _| watch(&last.0, &last.1, false)),
            // A hidden window stops saying that it shows them, and the app falls back to its slow pace.
            cx.observe_window_visibility(window, move |page: &mut DiagnosticsPage, visibility, _, cx| {
                if !page.seen.replace(visibility.is_visible()) && visibility.is_visible() {
                    watch(&back.0, &back.1, true);
                    for period in [&page.timeline, &page.history] {
                        query::reopened(&period.held, cx);
                    }
                }
            }),
        ];
        let shown = seen.clone();
        let _beat = cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(WATCH_BEAT).await;
                if shown.get() {
                    watch(&caller, &app, true);
                }
            }
        });
        DiagnosticsPage {
            seen: seen.clone(),
            snapshot,
            timeline: Period::new(&TIMELINE_WINDOWS, DEFAULT_WINDOW, None, &seen, cx),
            history: Period::new(&HISTORY_WINDOWS, DEFAULT_WINDOW, None, &seen, cx),
            traces,
            signaling: HashSet::new(),
            folded: Default::default(),
            retrying: false,
            logs: OpenLogs::default(),
            export: None,
            scroll: ScrollHandle::new(),
            _beat,
            _watched,
        }
    }

    fn signal(&mut self, process: &ProcessInfo, signal: ProcessSignal, window: &mut Window, cx: &mut Context<DiagnosticsPage>) {
        // Two clicks can land before the page draws again.
        if !self.signaling.insert(model::key(process)) {
            return;
        }
        cx.notify();
        if signal == ProcessSignal::Sigkill { self.confirm(process.clone(), window, cx) } else { self.send(process.clone(), signal, window, cx) }
    }

    fn confirm(&mut self, process: ProcessInfo, window: &mut Window, cx: &mut Context<DiagnosticsPage>) {
        let title = tr_with("Send SIGKILL to process {pid}?", &[("pid", &process.pid)], cx);
        let page = cx.weak_entity();
        // The buttons and a press beside the dialog all close it: what was decided is known by then.
        let kill = Rc::new(Cell::new(false));
        let (name, decided) = (title.clone(), kill.clone());
        let content = move |dialog: &dialog::Handle, _: &mut Window, cx: &mut App| {
            let (cancel, sent, kill) = (dialog.clone(), dialog.clone(), kill.clone());
            let buttons =
                div().flex().justify_end().gap(px(8.)).child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(move |_, window, cx| cancel.close(window, cx))).child(
                    Button::new("kill").variant(Variant::Danger).label(tr("Send SIGKILL", cx)).on_click(move |_, window, cx| {
                        kill.set(true);
                        sent.close(window, cx);
                    }),
                );
            div().child(Header::new(dialog).title(title.clone()).description(tr("This cannot be handled by the process.", cx))).child(dialog::body().child(buttons))
        };
        let closed = move |window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                if decided.get() {
                    page.send(process.clone(), ProcessSignal::Sigkill, window, cx);
                } else {
                    page.signaling.remove(&model::key(&process));
                    cx.notify();
                }
            });
        };
        let wide = (f32::from(window.viewport_size().width) * 0.96).min(480.);
        Dialog::new(content).name(name).w(px(wide)).on_close(closed).open(window, cx);
    }

    /// The app signals a process only while its PID still belongs to the start time the row showed, so one that exited
    /// while the user was deciding is never signaled by mistake.
    fn send(&mut self, process: ProcessInfo, signal: ProcessSignal, window: &mut Window, cx: &mut Context<DiagnosticsPage>) {
        let (pid, start) = model::key(&process);
        let sent = host::call(move |app| async move { host_diagnostics::diagnostics_signal(app.state(), pid, start, signal).await }, cx);
        cx.spawn_in(window, async move |page, cx| {
            let answer = sent.await;
            let _ = page.update_in(cx, |page, window, cx| {
                if let Err(message) = answer {
                    let toast = if model::is_stale_signal(&message) {
                        Toast::info(tr("Process already exited", cx)).description(tr("The process is not a child of the Agent app. It might already have exited.", cx))
                    } else {
                        let name: [(&str, &dyn std::fmt::Display); 1] = [("signal", &signal.name())];
                        let said = if message.is_empty() { tr_with("Failed to send {signal}.", &name, cx) } else { message.into() };
                        Toast::error(tr_with("Could not send {signal}", &name, cx)).description(said)
                    };
                    toast_stack::show(toast, window, cx);
                }
                page.signaling.remove(&(pid, start));
                query::invalidate(RESOURCES, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<DiagnosticsPage>) {
        if self.retrying {
            return;
        }
        self.retrying = true;
        cx.notify();
        let again = host::call(|app| async move { host_diagnostics::diagnostics_resource_retry(app.state()).await }, cx);
        cx.spawn_in(window, async move |page, cx| {
            let answer = again.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.retrying = false;
                match answer {
                    Ok(next) => {
                        query::set(RESOURCES, next, cx);
                        // The history starts over with the monitor, in every period, not only the one on screen.
                        query::invalidate(HISTORY, cx);
                    }
                    Err(error) => {
                        let said = if error.is_empty() { tr("The resource monitor retry failed.", cx) } else { error.into() };
                        toast_stack::show(Toast::error(tr("Could not restart resource monitor", cx)).description(said), window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn processes(&self, list: Vec<ProcessInfo>, table: usize, cx: &mut Context<DiagnosticsPage>) -> Processes {
        let (folds, signals) = (cx.weak_entity(), cx.weak_entity());
        Processes {
            list,
            collapsed: self.folded[table].clone(),
            signaling: self.signaling.clone(),
            fold: Rc::new(move |key, cx| {
                let _ = folds.update(cx, |page, cx| {
                    if !page.folded[table].remove(&key) {
                        page.folded[table].insert(key);
                    }
                    cx.notify();
                });
            }),
            signal: Rc::new(move |process, signal, window, cx| {
                let _ = signals.update(cx, |page, cx| page.signal(process, signal, window, cx));
            }),
        }
    }
}

fn refetch<T: Send + 'static>(held: &Held<T>) -> Act {
    let held = held.clone();
    Rc::new(move |_, cx| held.update(cx, |query, cx| query.refetch(cx)))
}

impl Render for DiagnosticsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DiagnosticsPage>) -> impl IntoElement {
        let room = Room::of(window, cx);
        layout::scrolls(&self.scroll, window, cx);
        let (snapshot, traced) = (read(&self.snapshot, cx), read(&self.traces, cx));
        let (timeline, history) = (self.timeline.read(cx), self.history.read(cx));
        let settled = |data: bool, error: &Option<SharedString>| data || error.is_some();
        if self.export.is_none()
            && settled(snapshot.data.is_some(), &snapshot.error)
            && settled(timeline.data.is_some(), &timeline.error)
            && settled(history.data.is_some(), &history.error)
            && settled(traced.data.is_some(), &traced.error)
        {
            self.export = Some(cx.new(|cx| TelemetryExport::new(window, cx)));
        }
        let data = snapshot.data.clone();
        let list = data.as_ref().map(|data| data.processes.clone()).unwrap_or_default();
        let backend = model::backend_processes(&list);
        let (page, all, own) = (cx.weak_entity(), self.processes(list, 0, cx), self.processes(backend, 1, cx));
        let retry: Act = {
            let page = page.clone();
            Rc::new(move |window, cx| drop(page.update(cx, |page, cx| page.retry(window, cx))))
        };
        let open: Act = {
            let page = page.clone();
            Rc::new(move |_, cx| drop(page.update(cx, |page, cx| OpenLogs::open(page, |page| &mut page.logs, cx))))
        };
        let of_timeline = page.clone();
        let choose_timeline = move |at: usize, cx: &mut App| drop(of_timeline.update(cx, |page, cx| page.timeline.choose(at, &page.seen, cx)));
        let choose_history = move |at: usize, cx: &mut App| drop(page.update(cx, |page, cx| page.history.choose(at, &page.seen, cx)));

        let mut sections: Vec<AnyElement> = vec![
            resources::monitor(&snapshot, refetch(&self.snapshot), window, cx),
            resources::host(&snapshot, self.retrying, retry, window, cx),
            resources::timeline(&timeline, self.timeline.at, choose_timeline, refetch(&self.timeline.held), window, cx),
            resources::tree(data.as_deref(), all, window, cx),
            resources::attribution(data.as_deref(), window, cx),
            traces::live(&snapshot, own, refetch(&self.snapshot), window, cx),
            traces::history(&history, self.history.at, choose_history, refetch(&self.history.held), window, cx),
        ];
        sections.extend(traces::traces(&traced, self.logs.opening, self.logs.error.clone(), open, refetch(&self.traces), window, cx));
        sections.extend(self.export.clone().map(IntoElement::into_any_element));
        let column = div().flex().flex_col().gap(px(40.)).w_full().max_w(px(COLUMN)).mx_auto().px(px(room.gutter)).pt(px(24.)).pb(px(48.)).children(sections);
        ScrollArea::plain("diagnostics", ScrollbarAxis::Vertical).track_scroll(&self.scroll).flex_1().min_h_0().child(selectable("diagnostics-text", column))
    }
}
