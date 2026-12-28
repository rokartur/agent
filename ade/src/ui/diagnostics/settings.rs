//! Diagnostics in Settings: what agents may report about Agent, the way to the detail page, triage, this install's
//! facts, the end of its log, and under them the doctor. The rows follow T3 Code's Maintenance panel,
//! apps/web/src/components/settings/SettingsPanels.tsx and settingsSearch.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_host::diagnostics::feedback::{FeedbackMode, FeedbackSettings};
use ade_host::diagnostics::{DiagnosticsAbout, LogLevel, LogView, diagnostics_logs, feedback_set_mode, feedback_settings};
use ade_host::settings::SettingsView;
use ade_host::shell::AppHandle;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::doctor::Doctor;
use super::model::{FEEDBACK_MODES, feedback_mode_description};
use super::page::OpenLogs;
use super::parts::{mono, refresh_button};
use super::triage;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::label::Label;
use crate::ui::kit::markdown::prose;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::selectable;
use crate::ui::providers::maintenance;
use crate::ui::settings::Place;
use crate::ui::settings::layout::{Combo, Frame, Group, Row, Section, inert, ruled};
use crate::ui::settings::policy;

const FEEDBACK: &str = "diagnostics/feedback-settings";
/// How often the end of the log is read while the page shows it.
const LOG_BEAT: Duration = Duration::from_secs(3);

/// Settings → Diagnostics.
pub struct DiagnosticsSettings {
    place: Place,
    feedback: Held<FeedbackSettings>,
    saving: bool,
    failure: SharedString,
    starting: bool,
    about: Held<DiagnosticsAbout>,
    logs: Held<LogView>,
    /// The mode cap the machine's policy sets, as the settings page already read it.
    view: Held<SettingsView>,
    folder: OpenLogs,
    doctor: Entity<Doctor>,
    _beat: Task<()>,
    _changes: [Subscription; 4],
}

impl DiagnosticsSettings {
    pub fn new(place: Place, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) -> DiagnosticsSettings {
        let feedback = query::blocking(FEEDBACK, |app| Ok(feedback_settings(app.state(), app.state())), cx).fresh_for(query::ALWAYS, cx);
        let logs = query::query("diagnostics/logs", |app: AppHandle| async move { diagnostics_logs(app.state(), None).await }, cx);
        query::reopened(&logs, cx);
        let (about, view) = (triage::about(cx), crate::ui::settings::view(None, cx));
        let _changes = [query::watch(&feedback, cx), query::watch(&logs, cx), query::watch(&about, cx), query::watch(&view, cx)];
        let log = logs.downgrade();
        let _beat = cx.spawn_in(window, async move |_, cx| {
            loop {
                cx.background_executor().timer(LOG_BEAT).await;
                // Nobody reads it in a hidden window.
                if !cx.update(|window, _| window.is_visible()).unwrap_or_default() {
                    continue;
                }
                if log.update(cx, |log, cx| log.refetch(cx)).is_err() {
                    return;
                }
            }
        });
        let doctor = cx.new(Doctor::new);
        DiagnosticsSettings { place, feedback, saving: false, failure: "".into(), starting: false, about, logs, view, folder: OpenLogs::default(), doctor, _beat, _changes }
    }

    fn choose(&mut self, mode: FeedbackMode, cx: &mut Context<DiagnosticsSettings>) {
        // No second choice while the first is being saved.
        if self.saving {
            return;
        }
        (self.saving, self.failure) = (true, "".into());
        cx.notify();
        let saved = host::blocking(move |app| feedback_set_mode(app.state(), app.state(), mode), cx);
        cx.spawn(async move |page, cx| {
            let answer = saved.await;
            let _ = page.update(cx, |page, cx| {
                page.saving = false;
                match answer {
                    Ok(next) => query::set(FEEDBACK, next, cx),
                    Err(error) => page.failure = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn triage(&mut self, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) {
        self.starting = true;
        cx.notify();
        let place = self.place.clone();
        // The session shows in the window, so the page that started it steps aside first.
        let started = triage::start(move |window, cx| place.close(window, cx), window, cx);
        cx.spawn(async move |page, cx| {
            started.await;
            let _ = page.update(cx, |page, cx| {
                page.starting = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// What agents may report about Agent, as a setting of this machine.
    fn feedback(&self, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) -> Option<AnyElement> {
        let (danger, warning) = (look(cx).danger, look(cx).warning);
        let failed = |error: SharedString| div().id("feedback-failed").role(Role::Alert).aria_label(error.clone()).text_color(danger).child(error);
        let title = tr("Agent feedback", cx);
        let row = Row::new(title.clone()).id("agent-feedback");
        let Some(settings) = self.feedback.data(cx).cloned() else {
            return self.feedback.error(cx).cloned().map(|error| row.status(Some(failed(error))).into_any_element());
        };
        let page = cx.weak_entity();
        let choose = move |value: &SharedString, _: &mut Window, cx: &mut App| {
            if let Some((mode, _)) = FEEDBACK_MODES.iter().find(|(_, name)| *name == value.as_ref()) {
                let _ = page.update(cx, |page, cx| page.choose(*mode, cx));
            }
        };
        let choices = FEEDBACK_MODES.map(|(_, name)| Choice::new(name, tr(name, cx)));
        let chosen = FEEDBACK_MODES.iter().find(|(mode, _)| *mode == settings.mode).map_or("", |(_, name)| *name);
        let select = Combo(Select::new("feedback-mode", title.clone(), chosen).options(choices).on_change(choose));
        let control = if settings.locked {
            inert("feedback-locked", tr("The machine's policy sets this, so it cannot be changed here.", cx), title, select, window, cx).into_any_element()
        } else {
            select.into_any_element()
        };
        let off = settings.off_because.as_ref().filter(|_| settings.mode != FeedbackMode::Off);
        let off = off.map(|reason| div().text_color(warning).child(policy::linked("feedback-off", tr_with("Off on this machine: {reason}.", &[("reason", reason)], cx), cx)));
        let error = (!self.failure.is_empty()).then(|| failed(self.failure.clone()));
        let path = Label::new(tr_with("Saved reports: {path}", &[("path", &settings.reports_path)], cx)).anywhere(true);
        let row = row.description(tr(feedback_mode_description(settings.mode), cx)).managed(settings.locked).status(Some(div().children(error).children(off).child(path)));
        Some(row.control(control).into_any_element())
    }

    fn install(&self, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) -> AnyElement {
        let section = Section::new(tr("This install", cx)).id("install");
        let Some(about) = self.about.data(cx).cloned() else {
            return section.child(Group::new().child(waiting(self.about.error(cx).cloned(), "Reading this install…", cx))).into_any_element();
        };
        let policy = self.view.data(cx).map(|view| view.diagnostics.policy.clone());
        let facts =
            [("Version", Some(about.version.clone())), ("System", Some(about.os.clone())), ("Policy", policy), ("Log", Some(about.log_path.clone())), ("Traces", Some(about.trace_path.clone()))];
        let facts = facts.into_iter().filter_map(|(label, value)| Some((label, value?)));
        let commands = [("Triage", about.triage_command.clone()), ("Traces", about.trace_summary_command.clone()), ("Feedback", about.feedback_list_command.clone())];
        let facts = facts.map(|(label, value)| fact(label, value, false, window, cx)).collect::<Vec<_>>();
        let commands = commands.into_iter().map(|(label, value)| fact(label, value, true, window, cx)).collect::<Vec<_>>();
        let terminal = div().id("from-a-terminal").role(Role::Group).aria_label(tr("From a terminal", cx)).child(ruled(commands, cx));
        section.child(Group::new().children(facts)).child(Group::new().child(terminal)).into_any_element()
    }

    /// The end of the app's log. The app takes the secrets out of it before the page gets it.
    fn log(&self, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) -> AnyElement {
        let frame = Frame::of(window, cx);
        let view = self.logs.data(cx).cloned();
        let (muted, danger, warning) = (look(cx).text_muted, look(cx).danger, look(cx).warning);
        let open = Button::new("open-logs")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .label(tr("Open logs folder", cx))
            .disabled(self.folder.opening || view.is_none())
            .on_click(cx.listener(|page, _, _, cx| OpenLogs::open(page, |page| &mut page.folder, cx)));
        let logs = self.logs.clone();
        // A read of every three seconds shows nothing: the arrows turn for the first one alone.
        let refresh = refresh_button("refresh-log", "Refresh the log", view.is_none() && self.logs.read(cx).loading, true, move |_, cx| logs.update(cx, |logs, cx| logs.refetch(cx)), window, cx);
        let small = |color| text(div(), 400, 12., 16.).text_color(color);
        let unopened = self.folder.error.clone().map(|error| small(danger).id("open-failed").role(Role::Alert).aria_label(error.clone()).child(error));
        let body = match view.as_ref() {
            None => waiting(self.logs.error(cx).cloned(), "Reading the log…", cx),
            Some(view) if view.error.is_some() => waiting(view.error.clone().map(Into::into), "", cx),
            Some(view) => {
                let lines = view.lines.iter().map(|line| {
                    let words = line.at.as_ref().map_or_else(|| line.text.clone(), |at| format!("{at} {}", line.text));
                    let line_of = div().w_full().child(selectable::words(words, "\n"));
                    match line.level {
                        LogLevel::Error => line_of.text_color(danger),
                        LogLevel::Warning => line_of.text_color(warning),
                        _ => line_of,
                    }
                });
                let empty = view.lines.is_empty().then(|| tr("The log is empty.", cx));
                let lines = mono(text(div(), 400, 12., 18.), cx).flex().flex_col().px(px(frame.inset)).py(px(12.)).text_color(muted).children(lines).children(empty);
                ScrollArea::plain("log", ScrollbarAxis::Vertical).name(tr("Last lines of the log", cx)).focusable().max_h(px(320.)).child(selectable::selectable("log-text", lines)).into_any_element()
            }
        };
        let cut = view.as_ref().filter(|view| view.truncated || view.rotated).map(|view| {
            let last = view.truncated.then(|| tr_with("Showing the last {count} lines of {path}.", &[("count", &view.lines.len()), ("path", &view.path)], cx));
            let older = view.rotated.then(|| tr("Older lines are in the file beside it that ends in .1.", cx));
            small(muted).child(last.into_iter().chain(older).collect::<Vec<_>>().join(" "))
        });
        let action = div().flex().items_center().gap(px(6.)).child(open).child(refresh);
        Section::new(tr("Recent log", cx)).id("recent-log").action(action).children(unopened).child(Group::new().child(body)).children(cut).into_any_element()
    }
}

/// `label` beside `value`, a line of a list of facts.
fn fact(label: &str, value: String, command: bool, window: &Window, cx: &mut App) -> AnyElement {
    let frame = Frame::of(window, cx);
    let value: Div = if command { mono(text(div(), 400, 12., 20.), cx).child(value) } else { div().child(prose(value, 14., 20., look(cx).foreground)) };
    let label = div().w(px(96.)).flex_none().text_color(look(cx).text_muted).child(tr(label, cx));
    text(div(), 400, 14., 20.).flex().gap(px(12.)).px(px(frame.inset)).py(px(10.)).child(label).child(value.min_w_0().flex_1()).into_any_element()
}

fn waiting(error: Option<SharedString>, words: &str, cx: &App) -> AnyElement {
    let look = look(cx);
    let (role, color, words) = match error {
        Some(error) => (Role::Alert, look.danger, error),
        None => (Role::Status, look.text_muted, tr(words, cx)),
    };
    text(div(), 400, 12., 16.).id("waiting").role(role).aria_label(words.clone()).px(px(16.)).py(px(12.)).text_color(color).child(words).into_any_element()
}

impl Render for DiagnosticsSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<DiagnosticsSettings>) -> impl IntoElement {
        let feedback = self.feedback(window, cx);
        let place = self.place.clone();
        let view = Button::new("open diagnostics")
            .size_of(Size::Sm)
            .variant(Variant::Secondary)
            .label(tr("View diagnostics", cx))
            .on_click(move |_, window, cx| place.open("diagnostics-details", window, cx));
        let details = Row::new(tr("Diagnostics", cx)).id("view-diagnostics").description(tr("Inspect processes, resource use, and logs on this machine.", cx)).control(view);
        let start =
            Button::new("start-triage").size_of(Size::Sm).variant(Variant::Primary).label(tr("Triage", cx)).loading(self.starting).on_click(cx.listener(|page, _, window, cx| page.triage(window, cx)));
        let words = tr("Starts a session that reads Agent's log and works out what went wrong. You describe the problem and pick the agent first: nothing is sent before you do.", cx);
        let triage = Row::new(tr("Triage Agent", cx)).id("triage").description(words).control(start);
        let rows = Group::new().children(feedback).child(details).child(triage);
        let head = Section::new(tr("Diagnostics", cx)).id("diagnostics-section").hidden().child(rows);
        let (install, log) = (self.install(window, cx), self.log(window, cx));
        div().flex().flex_col().gap(px(32.)).child(head).child(install).child(log).children(maintenance::checks(window, cx)).child(self.doctor.clone())
    }
}

/// The page under Settings → Diagnostics, for as long as it shows.
pub fn settings_page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    let place = place.clone();
    window.use_keyed_state("diagnostics-settings", cx, |window, cx| DiagnosticsSettings::new(place, window, cx)).into_any_element()
}
