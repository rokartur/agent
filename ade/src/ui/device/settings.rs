//! Settings → Devices, as T3 Code's (`device-settings.tsx`): "Use devices", agent access apart from it, the device
//! sources (this machine and machines over SSH) and the tools' versions. A machine over SSH is saved only after a
//! connection test that passed.

use ade_host::devices::model::{DeviceConfigure, DeviceState, HostConfig, HostKind, HostStatus, HostSummary, HostTest, ToolVersion};
use ade_host::devices::{device_configure, device_host_remove, device_host_save, device_host_test, device_versions};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Focusable as _, Role, SharedString, Subscription, Task, Window, div, px};

use super::model::{Draft, version_rows};
use super::panel::status_badge;
use super::{STATE, state};
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::tip;

struct Page {
    state: Held<DeviceState>,
    error: SharedString,
    editor: Option<Entity<Editor>>,
    versions: Option<Vec<ToolVersion>>,
    checking: bool,
    unchecked: SharedString,
    _changes: Subscription,
}

/// The page of the devices, whole.
pub fn settings_page(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = window.use_keyed_state("device settings", cx, |_, cx| {
        let state = state(cx);
        let changes = query::watch(&state, cx);
        Page { state, error: SharedString::default(), editor: None, versions: None, checking: false, unchecked: SharedString::default(), _changes: changes }
    });
    page.into_any_element()
}

fn small(color: gpui_kit::Hsla) -> Div {
    text(div(), 400, 12., 16.).text_color(color)
}

/// Words a screen reader says at once.
fn said(id: &'static str, role: Role, words: SharedString, line: Div) -> AnyElement {
    line.id(id).role(role).aria_label(words.clone()).child(words).into_any_element()
}

impl Page {
    fn change(&mut self, work: Task<Result<DeviceState, String>>, cx: &mut Context<Page>) {
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.error = match answer {
                    Ok(state) => {
                        query::set(STATE, state, cx);
                        SharedString::default()
                    }
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn configure(&mut self, change: DeviceConfigure, cx: &mut Context<Page>) {
        let work = host::call(move |app| device_configure(app, change), cx);
        self.change(work, cx);
    }

    fn edit(&mut self, source: Option<HostConfig>, window: &mut Window, cx: &mut Context<Page>) {
        let page = cx.weak_entity();
        let done = move |state: Option<DeviceState>, cx: &mut App| {
            if let Some(state) = state {
                query::set(STATE, state, cx);
            }
            let _ = page.update(cx, |page, cx| {
                page.editor = None;
                cx.notify();
            });
        };
        self.editor = Some(cx.new(|cx| Editor::new(source, done, window, cx)));
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Page>) {
        self.checking = true;
        cx.notify();
        let answer = host::call(device_versions, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match answer {
                    Ok(versions) => (this.versions, this.unchecked) = (Some(versions), SharedString::default()),
                    Err(error) => this.unchecked = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn switches(&self, state: &DeviceState, cx: &mut Context<Page>) -> Div {
        let secondary = look(cx).text_secondary;
        let broken = state.notice.is_some();
        let words = |words: &'static str| text(div(), 400, 14., 20.).text_color(secondary).child(words);
        let switch = |id: &'static str, label: &'static str, on: bool, off: bool, change: fn(bool) -> DeviceConfigure, cx: &Context<Page>| {
            let page = cx.entity();
            div().flex().child(Switch::new(id, on).label(label).disabled(off).on_change(move |on, _, cx| page.update(cx, |page, cx| page.configure(change(on), cx))))
        };
        let using = switch("use", "Use devices", state.enabled, broken, |on| DeviceConfigure { enabled: Some(on), agent_access: None, onboarding_completed: Some(true) }, cx);
        let agents =
            switch("agents", "Agents can use devices", state.agent_access, broken || !state.enabled, |on| DeviceConfigure { enabled: None, agent_access: Some(on), onboarding_completed: None }, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(using)
            .child(words("Shows iOS Simulators, Android Emulators and connected Android phones in a thread's Device panel. While it is off, no device tool runs and nothing is listed."))
            .child(agents)
            .child(words("New agent sessions can open and drive these devices with device_list, device_open, device_screenshot, device_input and device_close. It applies when the agent session next starts, such as in a new thread. Turning devices on does not turn this on, and turning them off turns it off."))
    }

    fn source(&self, host: Option<&HostSummary>, title: &str, detail: String, of: Option<&HostConfig>, cx: &mut Context<Page>) -> AnyElement {
        let look = look(cx);
        let (secondary, danger) = (look.text_secondary, look.danger);
        let button = |id: &'static str, word: &'static str| Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(word).name(format!("{word} {title}"));
        let buttons = of.cloned().map(|source| {
            let id = source.id().to_string();
            let edit = button("edit", "Edit").on_click(cx.listener(move |page, _, window, cx| page.edit(Some(source.clone()), window, cx)));
            let remove = button("remove", "Remove").on_click(cx.listener(move |page, _, _, cx| {
                let id = id.clone();
                let work = host::call(move |app| device_host_remove(app, id), cx);
                page.change(work, cx);
            }));
            [edit, remove]
        });
        let failed = host.filter(|host| host.status == HostStatus::Failed).and_then(|host| host.detail.clone()).filter(|detail| !detail.is_empty());
        let ready = host.filter(|host| host.status == HostStatus::Ready).map(|host| {
            host.platforms.iter().map(|platform| format!("{} {}", platform.platform.name(), if platform.available { "available" } else { "not available" })).collect::<Vec<_>>().join(" · ")
        });
        div()
            .id(SharedString::from(format!("source {}", of.map_or("local", HostConfig::id))))
            .role(Role::ListItem)
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(12.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(text(div(), 400, 14., 20.).flex_1().min_w_0().truncate().child(title.to_string()))
                    .children(host.map(status_badge))
                    .children(buttons.into_iter().flatten()),
            )
            .child(small(secondary).child(detail))
            .children(failed.map(|detail| small(danger).child(detail)))
            .children(ready.map(|platforms| small(secondary).child(platforms)))
            .into_any_element()
    }

    fn sources(&self, state: &DeviceState, cx: &mut Context<Page>) -> Div {
        let border = look(cx).border;
        let add = self.editor.is_none().then(|| {
            Button::new("add")
                .variant(Variant::Secondary)
                .size_of(Size::Sm)
                .label("Add source")
                .disabled(state.notice.is_some())
                .on_click(cx.listener(|page, _, window, cx| page.edit(None, window, cx)))
        });
        let local = state.hosts.iter().find(|host| host.kind == HostKind::Local);
        let mut rows: Vec<AnyElement> =
            local.map(|host| self.source(Some(host), "Local simulators", "Simulators and emulators installed on this environment's machine.".into(), None, cx)).into_iter().collect();
        for source in &state.sources {
            let HostConfig::Ssh { id, label, target, port, .. } = source;
            let host = state.hosts.iter().find(|host| host.id == *id);
            let port = port.map(|port| format!(":{port}")).unwrap_or_default();
            rows.push(self.source(host, label, format!("Machine over SSH · {target}{port}"), Some(source), cx));
        }
        let rows = rows.into_iter().enumerate().map(|(at, row)| div().when(at > 0, |line| line.border_t_1().border_color(border)).child(row));
        let list = div().id("sources").role(Role::List).flex().flex_col().rounded(radius::LG).border_1().border_color(border).children(rows);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().items_center().gap(px(8.)).child(text(div(), 500, 14., 20.).flex_1().child("Device sources")).children(add))
            .child(list)
            .children(self.editor.clone())
    }

    /// "Check versions": each host's Xcode, adb, Android Emulator and iOS input tool.
    fn tools(&self, state: &DeviceState, cx: &mut Context<Page>) -> Div {
        let look = look(cx);
        let (secondary, border, danger) = (look.text_secondary, look.border, look.danger);
        let check = Button::new("check")
            .variant(Variant::Secondary)
            .size_of(Size::Sm)
            .label(if self.checking { "Checking…" } else { "Check versions" })
            .disabled(!state.enabled || self.checking)
            .on_click(cx.listener(|page, _, _, cx| page.check(cx)));
        let tables = self.versions.iter().flat_map(|versions| {
            state.hosts.iter().map(move |host| {
                let rows = version_rows(versions, &host.id);
                let wide = rows.iter().map(|(name, _)| name.chars().count()).max().unwrap_or_default();
                let rows = rows.into_iter().map(|(name, version)| {
                    let words = version.version.clone().unwrap_or_else(|| if version.path.is_some() { "Version unknown" } else { "Not installed" }.into());
                    let value = div().id("version").min_w_0().flex_1().text_color(secondary).child(words);
                    let value = match version.path.clone() {
                        Some(path) => tip(value, path.into()),
                        None => value,
                    };
                    // As wide as the longest name, as a table's column is.
                    let name = div().flex_none().w(px(wide as f32 * 6.2 + 12.)).child(name.to_string());
                    text(div(), 400, 12., 16.).id(SharedString::from(version.tool.clone())).role(Role::Row).flex().border_t_1().border_color(border).py(px(4.)).child(name).child(value)
                });
                let name = format!("Versions on {}", host.label);
                div().id(SharedString::from(name.clone())).role(Role::Table).aria_label(name).child(small(secondary).py(px(4.)).child(host.label.clone())).children(rows.collect::<Vec<_>>())
            })
        });
        let tables: Vec<_> = tables.collect();
        let never = self.versions.is_none() && self.unchecked.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().items_center().gap(px(8.)).child(text(div(), 500, 14., 20.).flex_1().child("Versions")).child(check))
            .children((!self.unchecked.is_empty()).then(|| said("unchecked", Role::Alert, self.unchecked.clone(), small(danger))))
            .children(never.then(|| small(secondary).child("Versions have not been checked.")))
            .children(tables)
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        let look = look(cx);
        let (secondary, danger) = (look.text_secondary, look.danger);
        let line = |color| text(div(), 400, 14., 20.).text_color(color);
        let Some(state) = self.state.data(cx).cloned() else {
            return match self.state.error(cx).cloned() {
                Some(error) => said("failed", Role::Alert, error, line(danger)),
                None => said("reading", Role::Status, "Reading device settings…".into(), line(secondary)),
            };
        };
        let notice = state.notice.clone().map(|notice| Alert::new("notice", alert::Tone::Danger).title("The device settings could not be read").description(notice));
        let error = (!self.error.is_empty()).then(|| said("error", Role::Alert, self.error.clone(), line(danger)));
        let (switches, sources, tools) = (self.switches(&state, cx), self.sources(&state, cx), self.tools(&state, cx));
        div().id("devices").role(Role::Region).aria_label("Devices").flex().flex_col().gap(px(20.)).children(notice).children(error).child(switches).child(sources).child(tools).into_any_element()
    }
}

type Done = Box<dyn Fn(Option<DeviceState>, &mut App)>;

/// "Machine over SSH": a name, a destination and optionally a port and key file; "Test connection" must pass before
/// "Save host" does anything.
struct Editor {
    source: Option<HostConfig>,
    label: Entity<InputState>,
    target: Entity<InputState>,
    port: Entity<InputState>,
    identity: Entity<InputState>,
    test: Option<HostTest>,
    testing: bool,
    error: SharedString,
    done: Done,
    _typed: [Subscription; 4],
}

impl Editor {
    fn new(source: Option<HostConfig>, done: impl Fn(Option<DeviceState>, &mut App) + 'static, window: &mut Window, cx: &mut Context<Editor>) -> Editor {
        let start = source.as_ref().map(|HostConfig::Ssh { label, target, identity_file, port, .. }| Draft {
            label: label.clone(),
            target: target.clone(),
            port: port.map(|port| port.to_string()).unwrap_or_default(),
            identity: identity_file.clone().unwrap_or_default(),
        });
        let start = start.unwrap_or_default();
        let mut line = |value: String, placeholder: &'static str| cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(placeholder));
        let label = line(start.label, "");
        let target = line(start.target, "user@host or SSH alias");
        let port = line(start.port, "SSH config default");
        let identity = line(start.identity, "Optional");
        let typed = [&label, &target, &port, &identity].map(|field| {
            cx.subscribe(field, |this: &mut Editor, _, event: &InputEvent, cx| match event {
                // A changed field needs a new test.
                InputEvent::Change => {
                    this.test = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.run(cx),
                _ => {}
            })
        });
        Editor { source, label, target, port, identity, test: None, testing: false, error: SharedString::default(), done: Box::new(done), _typed: typed }
    }

    fn draft(&self, cx: &App) -> Draft {
        let text = |field: &Entity<InputState>| field.read(cx).value().to_string();
        Draft { label: text(&self.label), target: text(&self.target), port: text(&self.port), identity: text(&self.identity) }
    }

    fn run(&mut self, cx: &mut Context<Editor>) {
        let draft = self.draft(cx);
        if self.testing || draft.problem().is_some() {
            return;
        }
        (self.testing, self.error) = (true, SharedString::default());
        cx.notify();
        let trimmed = |text: &str| text.trim().to_string();
        let config = HostConfig::Ssh {
            id: self.source.as_ref().map(|source| source.id().to_string()).unwrap_or_default(),
            label: trimmed(&draft.label),
            target: trimmed(&draft.target),
            identity_file: Some(trimmed(&draft.identity)).filter(|file| !file.is_empty()),
            port: draft.port.trim().parse().ok(),
        };
        let answer = host::call(move |app| device_host_test(app, config), cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.testing = false;
                match answer {
                    // What was typed meanwhile is another host.
                    Ok(test) if this.draft(cx) == draft => this.test = Some(test),
                    Ok(_) => {}
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Editor>) {
        let Some(ticket) = self.test.as_ref().and_then(|test| test.ticket.clone()) else { return };
        let answer = host::call(move |app| device_host_save(app, ticket), cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(state) => (this.done)(Some(state), cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl gpui_kit::Focusable for Editor {
    fn focus_handle(&self, cx: &App) -> gpui_kit::FocusHandle {
        self.label.focus_handle(cx)
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Editor>) -> impl IntoElement {
        let look = look(cx);
        let (secondary, danger, success, warning, border) = (look.text_secondary, look.danger, look.success, look.warning, look.border);
        let draft = self.draft(cx);
        let problem = draft.problem();
        let checks = self.test.as_ref().map(|test| {
            let checks = test.checks.iter().map(|check| {
                let line = format!("{} {}: {}", if check.ok { "✓" } else { "✗" }, check.name, check.detail);
                small(if check.ok { success } else { danger }).child(line)
            });
            div().id("checks").role(Role::List).aria_label("Connection checks").flex().flex_col().gap(px(4.)).children(checks)
        });
        let failed = self.test.as_ref().filter(|test| !test.ok).and_then(|test| test.error.clone());
        let passed = self.test.as_ref().is_some_and(|test| test.ok);
        let ready = self.test.as_ref().is_some_and(|test| test.ticket.is_some());
        let half = |field: Input| div().min_w_0().flex_1().child(field.labelled());
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(
                Button::new("test")
                    .variant(Variant::Secondary)
                    .size_of(Size::Sm)
                    .label(if self.testing { "Testing connection" } else { "Test connection" })
                    .disabled(problem.is_some() || self.testing)
                    .on_click(cx.listener(|this, _, _, cx| this.run(cx))),
            )
            .child(Button::new("save").variant(Variant::Primary).size_of(Size::Sm).label("Save host").disabled(!ready).on_click(cx.listener(|this, _, _, cx| this.save(cx))))
            .child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").on_click(cx.listener(|this, _, _, cx| (this.done)(None, cx))));
        div()
            .id("source editor")
            .role(Role::Form)
            .aria_label(if self.source.is_some() { "Edit device host" } else { "Add device host" })
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(radius::LG)
            .border_1()
            .border_color(border)
            .p(px(12.))
            .child(text(div(), 500, 14., 20.).child("Machine over SSH"))
            .child(Input::new(&self.label, "Name").labelled())
            .child(Input::new(&self.target, "SSH target").labelled())
            .child(div().flex().gap(px(8.)).child(half(Input::new(&self.port, "Port"))).child(half(Input::new(&self.identity, "Identity file"))))
            .child(
                small(secondary).child("SSH from this computer must log in without a prompt, with your ssh agent or the key file. Nothing is installed there: its Xcode and Android SDK do the work."),
            )
            .children(problem.filter(|_| !draft.target.is_empty()).map(|problem| small(warning).child(problem)))
            .children(checks)
            .children(failed.filter(|error| !error.is_empty()).map(|error| said("failed", Role::Alert, error.into(), small(danger))))
            .children(passed.then(|| said("passed", Role::Status, "Connection checks passed".into(), small(success))))
            .children((!self.error.is_empty()).then(|| said("error", Role::Alert, self.error.clone(), small(danger))))
            .child(buttons)
    }
}
