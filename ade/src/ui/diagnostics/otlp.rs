//! The OpenTelemetry export form at the end of the Diagnostics page: one address a signal, saved in this device's
//! settings and used from the next start. Nothing is exported until the user types an address here or sets one in the
//! environment, and Test posts one empty export to the address shown. Adapted from T3 Code,
//! apps/web/src/components/settings/TelemetryExportSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright
//! (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use ade_host::diagnostics::{OtlpCheck, OtlpSignal, OtlpSignalState, OtlpSource, OtlpState, otlp_check, otlp_save, otlp_state};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Focusable as _, Role, SharedString, Subscription, Window, div, px};

use super::model::{Dot, EndpointCheck, OTLP_SIGNALS, endpoint_status, is_http_url, running_override};
use super::parts::{Room, empty_rows, mono};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::{Group, Section};

const KEY: &str = "diagnostics/otlp";

fn signal_state(state: &OtlpState, signal: OtlpSignal) -> OtlpSignalState {
    let off = || OtlpSignalState { signal, saved: String::new(), running: None, source: OtlpSource::Off, variable: None, restart_needed: false };
    state.signals.iter().find(|entry| entry.signal == signal).cloned().unwrap_or_else(off)
}

struct Field {
    input: Entity<InputState>,
    /// What was typed, while it differs from what is saved.
    draft: Option<String>,
    check: Option<EndpointCheck>,
}

pub struct TelemetryExport {
    state: Held<OtlpState>,
    fields: Vec<Field>,
    /// The fields hold what is saved, and the addresses in use were tested.
    opened: bool,
    saving: bool,
    message: SharedString,
    failure: SharedString,
    _changes: Vec<Subscription>,
}

impl TelemetryExport {
    pub fn new(window: &mut Window, cx: &mut Context<TelemetryExport>) -> TelemetryExport {
        let state = query::blocking(KEY, |app| Ok(otlp_state(app.state(), app.state())), cx);
        query::reopened(&state, cx);
        let mut _changes = vec![cx.observe_in(&state, window, |form, _, window, cx| form.arrived(window, cx))];
        let fields = OTLP_SIGNALS.iter().enumerate().map(|(at, (signal, _))| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(format!("http://localhost:4318/v1/{}", signal.name())));
            _changes.push(cx.subscribe_in(&input, window, move |form, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => form.typed(at, input.read(cx).value().to_string(), cx),
                InputEvent::PressEnter { .. } => form.save(window, cx),
                _ => {}
            }));
            Field { input, draft: None, check: None }
        });
        let fields = fields.collect();
        let mut form = TelemetryExport { state, fields, opened: false, saving: false, message: "".into(), failure: "".into(), _changes };
        form.arrived(window, cx);
        form
    }

    fn entry(&self, at: usize, cx: &App) -> Option<OtlpSignalState> {
        self.state.data(cx).map(|state| signal_state(state, OTLP_SIGNALS[at].0))
    }

    fn value(&self, at: usize, cx: &App) -> String {
        self.fields[at].draft.clone().unwrap_or_else(|| self.entry(at, cx).map(|entry| entry.saved).unwrap_or_default())
    }

    /// The address a signal's row stands for: what the environment decided, else what the field holds.
    fn shown(&self, at: usize, cx: &App) -> String {
        match self.entry(at, cx).and_then(|entry| running_override(&entry, cx)) {
            Some(decided) => decided.url,
            None => self.value(at, cx).trim().to_string(),
        }
    }

    fn arrived(&mut self, window: &mut Window, cx: &mut Context<TelemetryExport>) {
        cx.notify();
        if self.state.data(cx).is_none() {
            return;
        }
        self.fill(window, cx);
        // The addresses already in use are tested once when the form opens.
        if !std::mem::replace(&mut self.opened, true) {
            for at in 0..self.fields.len() {
                self.check(at, self.shown(at, cx), cx);
            }
        }
    }

    /// Shows in each field what it stands for.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<TelemetryExport>) {
        for at in 0..self.fields.len() {
            let value = self.value(at, cx);
            let input = self.fields[at].input.clone();
            if input.read(cx).value() != value.as_str() {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
        }
    }

    fn typed(&mut self, at: usize, value: String, cx: &mut Context<TelemetryExport>) {
        // The form writes into its fields too, and that is no change.
        if value == self.value(at, cx) {
            return;
        }
        let saved = self.entry(at, cx).map(|entry| entry.saved).unwrap_or_default();
        self.fields[at].draft = (value.trim() != saved).then_some(value);
        (self.message, self.failure) = ("".into(), "".into());
        cx.notify();
    }

    fn check(&mut self, at: usize, url: String, cx: &mut Context<TelemetryExport>) {
        if !is_http_url(&url) {
            return;
        }
        let attempt = EndpointCheck { url: url.clone(), result: None };
        self.fields[at].check = Some(attempt.clone());
        self.failure = "".into();
        cx.notify();
        // An address the environment set is known here without its credentials, so the app tests the one it runs with.
        let decided = self.entry(at, cx).is_some_and(|entry| running_override(&entry, cx).is_some());
        let (signal, typed) = (OTLP_SIGNALS[at].0, (!decided).then_some(url));
        let answer = host::call(move |app| async move { otlp_check(app.state(), signal, typed).await }, cx);
        cx.spawn(async move |form, cx| {
            let answer = answer.await;
            let _ = form.update(cx, |form, cx| {
                let waits = form.fields[at].check.as_ref() == Some(&attempt);
                match answer {
                    Ok(result) if waits => form.fields[at].check = Some(EndpointCheck { result: Some(result), ..attempt }),
                    Ok(_) => {}
                    Err(error) => {
                        form.failure = error.into();
                        if waits {
                            form.fields[at].check = None;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Which signals have another address in their field than the saved one.
    fn changed(&self, cx: &App) -> Vec<usize> {
        (0..self.fields.len()).filter(|at| self.entry(*at, cx).is_some_and(|entry| self.value(*at, cx).trim() != entry.saved)).collect()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<TelemetryExport>) {
        let changed = self.changed(cx);
        if self.saving || changed.is_empty() || self.state.data(cx).is_none_or(|state| state.locked.is_some()) {
            return;
        }
        let value = |at: usize| self.value(at, cx).trim().to_string();
        let wrong = changed.iter().find(|at| !value(**at).is_empty() && !is_http_url(&value(**at)));
        if let Some(at) = wrong {
            self.fields[*at].input.focus_handle(cx).focus(window, cx);
            (self.message, self.failure) = ("".into(), tr("Enter an HTTP or HTTPS endpoint, or leave empty to disable export.", cx));
            cx.notify();
            return;
        }
        let [traces, metrics, logs] = [0, 1, 2].map(|at| changed.contains(&at).then(|| value(at)));
        (self.saving, self.message, self.failure) = (true, "".into(), "".into());
        cx.notify();
        let saved = host::blocking(move |app| otlp_save(app.state(), app.state(), traces, metrics, logs), cx);
        cx.spawn_in(window, async move |form, cx| {
            let answer = saved.await;
            let _ = form.update_in(cx, |form, window, cx| {
                form.saving = false;
                match answer {
                    Ok(next) => {
                        form.clear();
                        query::set(KEY, next, cx);
                        form.fill(window, cx);
                        form.message = tr("Saved. Restart Agent to apply.", cx);
                    }
                    Err(error) => form.failure = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear(&mut self) {
        self.fields.iter_mut().for_each(|field| field.draft = None);
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<TelemetryExport>) {
        self.clear();
        self.fill(window, cx);
        (self.message, self.failure) = ("".into(), "".into());
        for at in 0..self.fields.len() {
            let saved = self.entry(at, cx).filter(|entry| running_override(entry, cx).is_none()).map(|entry| entry.saved);
            if let Some(saved) = saved.filter(|saved| self.fields[at].check.as_ref().is_none_or(|check| check.url != *saved)) {
                self.check(at, saved, cx);
            }
        }
        cx.notify();
    }

    fn signal(&self, at: usize, locked: bool, cx: &mut Context<TelemetryExport>) -> Option<AnyElement> {
        let (signal, title) = OTLP_SIGNALS[at];
        let entry = self.entry(at, cx)?;
        let decided = running_override(&entry, cx);
        let url = self.shown(at, cx);
        let check = self.fields[at].check.as_ref();
        let (mut label, dot) = endpoint_status(&url, check, cx);
        if let Some(decided) = &decided {
            label = format!("{} · {label}", decided.label).into();
        }
        let mine = check.filter(|check| check.url == url);
        let why = mine.and_then(|check| match &check.result {
            Some(OtlpCheck::Unreachable { message, .. }) => Some(message.clone()),
            _ => None,
        });
        let waiting = mine.is_some_and(|check| check.result.is_none());
        let look = look(cx);
        let (muted, strong) = (look.text_muted, look.foreground);
        let color = match dot {
            Dot::Quiet => fade(muted, 0.4),
            Dot::Waiting => look.warning,
            Dot::Good => look.success,
            Dot::Bad => look.danger,
        };
        let title = tr(title, cx);
        let status = text(div(), 400, 12., 16.).id(("status", at)).role(Role::Status).aria_label(label.clone()).text_color(muted).child(label);
        let status = match why {
            Some(why) => Tooltip::text(why).on(status),
            None => status,
        };
        let input = self.fields[at].input.clone();
        let words = text(div(), 500, 14., 20.).id(("label", at)).text_color(strong).child(title.clone()).on_click(move |_, window, cx| input.focus_handle(cx).focus(window, cx));
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(div().flex().items_center().gap(px(6.)).child(div().size(px(6.)).flex_none().rounded_full().bg(color)).child(words))
            .child(status);
        let of = url.clone();
        let test = Button::new(("test", at))
            .variant(Variant::Secondary)
            .size_of(Size::Sm)
            .label(tr("Test", cx))
            .name(tr_with("Test {signal} endpoint", &[("signal", &signal.name())], cx))
            .disabled(!is_http_url(&url) || waiting)
            .on_click(cx.listener(move |form, _, _, cx| form.check(at, of.clone(), cx)));
        let field = Input::new(&self.fields[at].input, title).disabled(self.saving || locked);
        let variable = decided.and_then(|decided| decided.variable);
        let runs = (entry.restart_needed || variable.is_some()).then(|| {
            let words = match (&entry.running, &variable) {
                (Some(url), Some(_)) => tr_with("Running: {url} from", &[("url", url)], cx),
                (None, Some(_)) => tr("Running: Disabled from", cx),
                (Some(url), None) => tr_with("Running: {url}", &[("url", url)], cx),
                (None, None) => tr("Running: Disabled", cx),
            };
            text(div(), 400, 12., 16.).flex().flex_wrap().gap_x(px(4.)).text_color(muted).child(words).children(variable.map(|variable| mono(div(), cx).child(variable)))
        });
        let block = div()
            .id(("signal", at))
            .data("signal", signal.name())
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(head)
            .child(div().flex().gap(px(8.)).child(div().min_w_0().flex_1().child(field)).child(test))
            .children(runs);
        Some(block.into_any_element())
    }

    fn form(&self, state: &OtlpState, room: Room, cx: &mut Context<TelemetryExport>) -> Div {
        let look = look(cx);
        let (muted, warning, danger) = (look.text_muted, look.warning, look.danger);
        let line = |color, words: SharedString| text(div(), 400, 12., 16.).text_color(color).child(words);
        let locked = state.locked.is_some();
        let mut notes = vec![line(muted, tr("Send traces, metrics, and logs to an OTLP HTTP receiver. Restart Agent to apply. Environment variables override these settings.", cx))];
        notes.extend(state.disabled.clone().map(|why| line(warning, why.into())));
        notes.extend(state.locked.as_ref().map(|path| line(muted, tr_with("{path} sets the export addresses, so they cannot be changed here.", &[("path", path)], cx))));
        notes.extend(state.warnings.iter().map(|each| line(warning, each.clone().into())));
        let signals: Vec<AnyElement> = (0..self.fields.len()).filter_map(|at| self.signal(at, locked, cx)).collect();
        let failure = (!self.failure.is_empty()).then(|| {
            let row = text(div(), 400, 12., 16.).id("failure").role(Role::Alert).aria_label(self.failure.clone()).flex().items_start().gap(px(8.)).text_color(danger);
            row.child(div().mt(px(1.)).flex_none().child(icon("triangle-alert", 14.))).child(div().min_w_0().child(self.failure.clone()))
        });
        let changed = !self.changed(cx).is_empty();
        let discard = Button::new("discard").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Discard", cx)).disabled(!changed || self.saving);
        let save = Button::new("save").variant(Variant::Primary).size_of(Size::Sm).label(tr(if self.saving { "Saving…" } else { "Save" }, cx)).disabled(!changed || locked).loading(self.saving);
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(discard.on_click(cx.listener(|form, _, window, cx| form.discard(window, cx))))
            .child(save.on_click(cx.listener(|form, _, window, cx| form.save(window, cx))));
        let message = line(muted, self.message.clone()).id("message").role(Role::Status).aria_label(self.message.clone());
        let foot = div().flex().items_center().justify_between().gap(px(12.)).child(message).child(buttons);
        div().flex().flex_col().gap(px(16.)).px(px(room.inset)).py(px(16.)).children(notes).children(signals).children(failure).child(foot)
    }
}

impl Render for TelemetryExport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TelemetryExport>) -> impl IntoElement {
        let room = Room::of(window, cx);
        let body = match (self.state.data(cx).cloned(), self.state.error(cx).cloned()) {
            (Some(state), _) => self.form(&state, room, cx).into_any_element(),
            (None, Some(error)) => empty_rows(error.clone(), room, cx).id("export-failed").role(Role::Alert).aria_label(error).text_color(look(cx).danger).into_any_element(),
            (None, None) => empty_rows(tr("Loading export settings...", cx), room, cx).into_any_element(),
        };
        Section::new(tr("OpenTelemetry export", cx)).id("telemetry-export").child(Group::new().child(body))
    }
}
