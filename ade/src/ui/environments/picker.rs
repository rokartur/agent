//! The `/env` window: where the next session starts (`environment-picker.tsx`). It lists this computer and those of the
//! tailnet as the last refresh left them, asks again once, and starts a session with the command the host builds for the
//! picked one.

use std::collections::HashMap;

use ade_host::environments::{self as host_side, EnvironmentsView};
use gpui_kit::base;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, KeyDownEvent, Role, SharedString, Subscription, Task, Window, div, px};

use super::data::{environments, place, refresh, show};
use super::model::{AUTO, LOCAL, host_status, startable};
use super::parts::{environment_icon, footer, note, problem, sm, status, wide, xs};
use crate::host;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::data::{Start, start};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::{Go, Page, go};

const TITLE: &str = "Start a session on";
/// The row that opens the form for another computer.
const ADD: &str = "add environment";

/// Opens the picker for a new session in `project`. With `cycle` the computer after it has the focus once the list is
/// fresh. `current` is where the session it was asked from runs: it cannot be picked, and a saved computer can be
/// forgotten there.
pub fn open(project: String, cycle: Option<String>, current: Option<String>, window: &mut Window, cx: &mut App) {
    let list = current.is_some();
    let view = cx.new(|cx| Picker::new(project, cycle, current, cx));
    let (inside, asked) = (view.clone(), view.clone());
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        div().child(Header::new(dialog).title(TITLE).description("Sessions reach your other computers over your tailnet.")).child(body().child(inside.clone()))
    };
    let mut dialog = wide(Dialog::new(content), 32., window).name(TITLE).on_ask(move |reason, window, cx| asked.update(cx, |view, cx| view.may_close(reason, window, cx)));
    if list {
        let first = view.update(cx, |view, cx| {
            let first = view.rows(cx).into_iter().find(|row| !row.disabled).map_or(LOCAL.into(), |row| row.id);
            view.focus_of(&first, cx)
        });
        dialog = dialog.initial_focus(Initial::This(first));
    }
    let dialog = dialog.open(window, cx);
    view.update(cx, |view, cx| {
        view.dialog = Some(dialog);
        view.ask(window, cx);
    });
}

struct Row {
    id: String,
    label: SharedString,
    /// None for the one that adds a computer.
    icon: Option<(String, &'static str)>,
    /// Takes neither a click nor the focus.
    disabled: bool,
    /// Takes the focus, but no click.
    inert: bool,
    /// Kept in the list on this device, so it can be forgotten.
    saved: bool,
    is_default: bool,
    note: SharedString,
    tip: SharedString,
}

struct Picker {
    project: String,
    cycle: Option<String>,
    current: Option<String>,
    dialog: Option<Handle>,
    environments: Held<EnvironmentsView>,
    /// The other computers are being asked.
    asking: bool,
    /// The id being picked, saved or forgotten.
    busy: Option<String>,
    error: SharedString,
    /// The name being typed for another computer.
    form: Option<(Entity<InputState>, Subscription)>,
    /// The computer a second D forgets.
    armed: Option<String>,
    rows: HashMap<String, FocusHandle>,
    _watch: Subscription,
}

impl Picker {
    fn new(project: String, cycle: Option<String>, current: Option<String>, cx: &mut Context<Picker>) -> Picker {
        let environments = environments(cx);
        let watch = query::watch(&environments, cx);
        Picker { project, cycle, current, dialog: None, environments, asking: true, busy: None, error: SharedString::default(), form: None, armed: None, rows: HashMap::new(), _watch: watch }
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Picker>) {
        let asked = host::call(refresh, cx);
        cx.spawn_in(window, async move |this, cx| {
            let asked = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = false;
                match asked {
                    Ok(view) => show(view, cx),
                    Err(error) => this.error = error.into(),
                }
                if let Some(from) = this.cycle.take() {
                    this.focus_after(&from, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn focus_of(&mut self, id: &str, cx: &mut App) -> FocusHandle {
        self.rows.entry(id.into()).or_insert_with(|| cx.focus_handle()).clone()
    }

    /// The computer after `from` that can be picked, around the end of the list.
    fn focus_after(&mut self, from: &str, window: &mut Window, cx: &mut Context<Picker>) {
        let hosts: Vec<String> = self.rows(cx).into_iter().filter(|row| !row.disabled && ![AUTO, ADD].contains(&row.id.as_str())).map(|row| row.id).collect();
        if hosts.is_empty() {
            return;
        }
        let at = hosts.iter().position(|id| id == from).map_or(0, |at| at + 1);
        self.focus_of(&hosts[at % hosts.len()], cx).focus(window, cx);
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let view = self.environments.data(cx);
        let failed = self.environments.error(cx).is_some();
        let (busy, current) = (self.busy.as_deref(), self.current.as_deref());
        let here = view.is_some_and(|view| view.remote_only);
        let mut rows = vec![Row {
            id: LOCAL.into(),
            label: "This computer".into(),
            icon: Some((String::new(), "laptop")),
            disabled: busy.is_some() || here,
            inert: current == Some(LOCAL),
            saved: false,
            is_default: !here && view.is_some_and(|view| view.default_environment == LOCAL),
            note: if current == Some(LOCAL) { "This session".into() } else { SharedString::default() },
            tip: SharedString::default(),
        }];
        let Some(view) = view else { return rows };
        rows.extend(startable(view).into_iter().map(|host| {
            let state = host_status(host, view.checked.is_some());
            let away = self.asking || failed || !host.online;
            let is_current = current == Some(host.id.as_str());
            Row {
                id: host.id.clone(),
                label: host.label.clone().into(),
                icon: Some((host.icon.clone(), "desktop")),
                disabled: busy.is_some() || current.is_none() && away,
                inert: away || is_current,
                saved: host.saved,
                is_default: host.is_default,
                note: match () {
                    () if is_current => "This session".into(),
                    () if busy == Some(host.id.as_str()) => "Working…".into(),
                    () => state.label.into(),
                },
                tip: state.detail.into(),
            }
        }));
        let plain = |id: &str, label: &'static str| Row {
            id: id.into(),
            label: label.into(),
            icon: None,
            disabled: busy.is_some(),
            inert: false,
            saved: false,
            is_default: false,
            note: SharedString::default(),
            tip: SharedString::default(),
        };
        if view.balancing || view.default_environment == AUTO {
            let note = if busy == Some(AUTO) { "Asking…" } else { "Load balancing" };
            rows.push(Row { icon: Some(("cloud".into(), "cloud")), note: note.into(), ..plain(AUTO, "Least busy computer") });
        }
        if current == Some(LOCAL) {
            rows.push(Row { disabled: busy.is_some() || self.asking, ..plain(ADD, "Add environment") });
        }
        rows
    }

    fn may_close(&mut self, reason: Reason, window: &mut Window, cx: &mut Context<Picker>) -> bool {
        if self.busy.is_some() {
            return false;
        }
        if self.form.is_some() && reason == Reason::Escape {
            self.form = None;
            self.error = SharedString::default();
            self.focus_of(LOCAL, cx).focus(window, cx);
            cx.notify();
            return false;
        }
        true
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(dialog) = &self.dialog {
            dialog.close(window, cx);
        }
    }

    fn chosen(&mut self, id: &str, window: &mut Window, cx: &mut Context<Picker>) {
        if id == ADD {
            return self.write(window, cx);
        }
        self.busy = Some(id.into());
        self.error = SharedString::default();
        cx.notify();
        let (id, project) = (id.to_string(), self.project.clone());
        let started: Task<Result<Option<String>, String>> = {
            let cwd = project.clone();
            let command = host::call(move |app| place(app, id, cwd), cx);
            cx.spawn(async move |_, cx| {
                let command = command.await?;
                cx.update(|cx| start(Start::In { project, command: Some(command) }, cx)).await
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = None;
                match started {
                    Ok(Some(session)) => {
                        this.close(window, cx);
                        go(Go::Session(session), window, cx);
                    }
                    Ok(None) => this.error = "Another session is opening. The project is saved. Try opening it again.".into(),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the field for the name of another computer.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Picker>) {
        let name = cx.new(|cx| InputState::new(window, cx));
        let enter = cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        name.update(cx, |name, cx| name.focus(window, cx));
        self.error = SharedString::default();
        self.form = Some((name, enter));
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Picker>) {
        let name = self.form.as_ref().map(|(name, _)| name.read(cx).value().trim().to_string()).unwrap_or_default();
        if !name.is_empty() {
            self.keep(name, false, window, cx);
        }
    }

    /// Keeps a computer in the list on this device, or forgets it.
    fn keep(&mut self, id: String, forget: bool, window: &mut Window, cx: &mut Context<Picker>) {
        if self.busy.is_some() || self.asking {
            return;
        }
        (self.armed, self.busy, self.error) = (None, Some(id.clone()), SharedString::default());
        cx.notify();
        let name = id.clone();
        let kept = host::blocking(
            move |app| {
                if forget { host_side::environment_forget(app.state(), app.state(), name, Some(true)) } else { host_side::environment_save(app.state(), app.state(), name) }
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = None;
                match kept {
                    Ok(view) => {
                        show(view, cx);
                        this.form = None;
                        this.focus_of(if forget { LOCAL } else { &id }, cx).focus(window, cx);
                    }
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Picker>) {
        let key = event.keystroke.key.as_str();
        if key != "d" && self.armed.take().is_some() {
            cx.notify();
        }
        if self.busy.is_some() || event.keystroke.modifiers.modified() {
            return;
        }
        let rows = self.rows(cx);
        let enabled: Vec<&Row> = rows.iter().filter(|row| !row.disabled).collect();
        let at = enabled.iter().position(|row| self.rows.get(&row.id).is_some_and(|focus| focus.is_focused(window)));
        match key {
            "down" | "up" => {
                cx.stop_propagation();
                let next = if key == "down" { at.map_or(0, |at| at + 1) } else { at.map_or(usize::MAX, |at| at.wrapping_sub(1)) };
                if let Some(row) = enabled.get(next) {
                    self.focus_of(&row.id, cx).focus(window, cx);
                }
            }
            "d" if self.current.is_some() && !self.asking && !event.is_held => {
                let Some(row) = at.map(|at| enabled[at]).filter(|row| row.saved) else { return };
                cx.stop_propagation();
                if self.armed.as_ref() == Some(&row.id) {
                    self.keep(row.id.clone(), true, window, cx);
                } else {
                    self.armed = Some(row.id.clone());
                    cx.notify();
                }
            }
            // A held Enter does not go on to pick what the focus went to.
            "enter" if event.is_held => cx.stop_propagation(),
            _ => {}
        }
    }

    fn row(&mut self, index: usize, row: Row, window: &mut Window, cx: &mut Context<Picker>) -> impl IntoElement + use<> {
        let focus = self.focus_of(&row.id, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let hover = look(cx).surface_muted;
        let id = row.id.clone();
        let button = base::Button::new(("row", index))
            .track_focus(&focus)
            .accessibility_label(row.label.clone())
            .disabled(row.disabled)
            .aria_disabled(row.disabled || row.inert)
            .relative()
            .flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .rounded(radius::MD)
            .px(px(8.))
            .py(px(6.))
            .min_h(px(32.))
            .when(row.disabled, |button| button.opacity(0.6))
            .when(!row.disabled, |button| button.hover(move |style| style.bg(hover)))
            .children(row.icon.map(|(name, fallback)| environment_icon(&name, fallback, 16.)))
            .child(div().flex_1().min_w_0().truncate().child(row.label))
            .when(row.is_default, |button| button.child(Badge::new("default", "Default").small()))
            .when(!row.note.is_empty(), |button| button.child(xs().flex_none().text_color(look(cx).text_secondary).child(row.note)))
            .children(ring)
            .when(!row.inert, |button| button.on_click(cx.listener(move |this, _, window, cx| this.chosen(&id, window, cx))));
        if row.tip.is_empty() { button } else { Tooltip::text(row.tip).on(button) }
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Picker>) -> impl IntoElement {
        let armed = self.armed.clone().filter(|id| self.rows.get(id).is_some_and(|focus| focus.is_focused(window)));
        let writing = self.form.as_ref().map(|(name, _)| {
            let empty = name.read(cx).value().trim().is_empty();
            let field = sm().flex_1().child(Input::new(name, "Tailscale name").labelled().disabled(self.busy.is_some()));
            let save = Button::new("save").label("Save").disabled(self.busy.is_some() || empty).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
            div().flex().items_end().gap(px(8.)).child(field).child(save)
        });
        let list = if writing.is_none() {
            let rows: Vec<_> = self.rows(cx).into_iter().enumerate().map(|(index, row)| self.row(index, row, window, cx).into_any_element()).collect();
            Some(
                sm().id("environments")
                    .role(Role::List)
                    .aria_label("Environments")
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .on_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
                    .children(rows),
            )
        } else {
            None
        };
        let manage = Button::new("manage").variant(Variant::Ghost).label("Manage environments").on_click(cx.listener(|this, _, window, cx| {
            this.close(window, cx);
            go(Go::Page(Page::Settings(Some("Environments".into()))), window, cx);
        }));
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        div()
            .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx).mb(px(8.))))
            .children(writing)
            .children(list)
            .children(armed.map(|id| status("armed", sm().mt(px(8.)).child(format!("Press D again to forget {id}. Any other key keeps it.")))))
            .child(footer().mt(px(12.)).when(self.asking, |row| row.child(status("asking", note("Asking your computers…", cx).mr_auto()))).child(manage).child(cancel))
    }
}
