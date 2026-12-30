//! A thread's Device panel, as T3 Code's (`device-panel.tsx`): every host's simulators, emulators and phones, and an
//! open device's live screen with Home, Back, Recents, rotate, screenshot and power, taps, swipes and typing, and the
//! Tools drawer. A screen streams only while this panel shows it; closing the panel or its device leaves it running.

use ade_host::devices::model::{DeviceButton, DeviceConfigure, DeviceDetail, DeviceInput, DeviceSession, DeviceState, DeviceSummary, HostStatus, HostSummary};
use ade_host::devices::{device_close, device_configure, device_input, device_open, device_refresh, device_screenshot, device_shutdown};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, px};

use super::model::{booting, host_status, incomplete_note, sections, session_device, thread_sessions};
use super::screen::Screen;
use super::tools::{self, Tools};
use super::{STATE, detail, detail_key, state, tool};
use crate::host;
use crate::look::{look, radius, shadow, text};
use crate::query::{self, Held};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::badge::{self, Badge};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::label::Label;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{Go, go};
use crate::ui::tabs::TabContent;

pub struct Device {
    thread: String,
    floating: bool,
    /// It has a tab or floats over a chat, so it can be docked, floated and closed; a bot's cannot.
    placed: bool,
    active: bool,
    state: Held<DeviceState>,
    error: SharedString,
    /// The open device picked from several.
    picked: Option<String>,
    /// "Allow agent control" of the first run.
    agents: bool,
    /// What the listing was asked for last: whether it showed, and whether the devices were listed.
    asked: Option<(bool, bool, bool)>,
    open: Option<Open>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _changes: Subscription,
}

/// The device whose screen shows.
struct Open {
    key: String,
    host: String,
    id: String,
    detail: Held<DeviceDetail>,
    screen: Entity<Screen>,
    tools: Option<Entity<Tools>>,
    saving: bool,
    saved: SharedString,
    /// The inputs on their way: one is sent only once the last is done, so typed text reaches the device before the
    /// Enter after it.
    inputs: async_channel::Sender<DeviceInput>,
    _sending: Task<()>,
    _detail: Subscription,
}

fn key_of(session: &DeviceSession) -> String {
    format!("{}/{}", session.host, session.device)
}

/// A device's own summary, or what is known of one the lists lost.
fn summary(state: &DeviceState, session: &DeviceSession) -> DeviceSummary {
    session_device(state, session).cloned().unwrap_or_else(|| DeviceSummary {
        host: session.host.clone(),
        id: session.device.clone(),
        platform: session.platform,
        name: session.device.clone(),
        version: String::new(),
        booted: true,
        physical: false,
    })
}

impl Device {
    pub fn new(thread: String, floating: bool, window: &mut Window, cx: &mut Context<Device>) -> Device {
        let state = state(cx);
        let changes = query::watch_in(&state, window, cx, |this, window, cx| this.follow(window, cx));
        let placed = !thread.starts_with("bot-");
        let mut device = Device {
            thread,
            floating,
            placed,
            active: true,
            state,
            error: SharedString::default(),
            picked: None,
            agents: false,
            asked: None,
            open: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _changes: changes,
        };
        device.follow(window, cx);
        device
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Device>) {
        cx.notify();
        let Some(state) = self.state.data(cx).cloned() else { return };
        // Devices that are on are listed once the panel first shows, then on Refresh and when a device starts or stops.
        let asks = (self.active, state.enabled, state.listed_at.is_some());
        if self.asked != Some(asks) {
            self.asked = Some(asks);
            let busy = state.hosts.iter().any(|host| host.status == HostStatus::Starting);
            if asks == (true, true, false) && !busy {
                self.refresh(None, window, cx);
            }
        }
        let sessions = thread_sessions(&state, &self.thread);
        let session = sessions.iter().find(|session| Some(key_of(session)) == self.picked).or(sessions.last()).filter(|_| state.enabled);
        let Some(session) = session else {
            self.open = None;
            return;
        };
        if self.open.as_ref().is_none_or(|open| open.key != key_of(session)) {
            self.open = Some(self.opened(session, summary(&state, session), window, cx));
        }
        self.tell(window, cx);
    }

    fn opened(&self, session: &DeviceSession, device: DeviceSummary, window: &mut Window, cx: &mut Context<Device>) -> Open {
        let detail = detail(&session.host, &session.device, cx);
        let changes = query::watch_in(&detail, window, cx, |this: &mut Device, window, cx| this.tell(window, cx));
        let (inputs, sent) = async_channel::unbounded::<DeviceInput>();
        let (of, id) = (session.host.clone(), session.device.clone());
        let sending = cx.spawn(async move |this, cx| {
            while let Ok(input) = sent.recv().await {
                let (of, id) = (of.clone(), id.clone());
                let answer = cx.update(|cx| host::call(move |app| device_input(app, of, id, input), cx)).await;
                let kept = this.update(cx, |this, cx| {
                    this.error = answer.err().unwrap_or_default().into();
                    cx.notify();
                });
                if kept.is_err() {
                    break;
                }
            }
        });
        let send = inputs.clone();
        let send = move |input| {
            let _ = send.try_send(input);
        };
        let screen = cx.new(|cx| Screen::new(session.thread.clone(), device, send, window, cx));
        Open {
            key: key_of(session),
            host: session.host.clone(),
            id: session.device.clone(),
            detail,
            screen,
            tools: None,
            saving: false,
            saved: SharedString::default(),
            inputs,
            _sending: sending,
            _detail: changes,
        }
    }

    /// Says to the screen what the device takes, and whether it shows.
    fn tell(&mut self, window: &mut Window, cx: &mut Context<Device>) {
        cx.notify();
        let Some(open) = &self.open else { return };
        let input = open.detail.data(cx).map(|detail| detail.input.clone());
        let active = self.active;
        open.screen.update(cx, |screen, cx| {
            screen.touch = input.as_ref().is_some_and(|input| input.touch);
            screen.text = input.as_ref().is_some_and(|input| input.text);
            screen.reason = input.and_then(|input| input.reason).map(Into::into);
            screen.show(active, window, cx);
            cx.notify();
        });
    }

    /// Waits for `work` and shows its error over the panel.
    fn run<T: 'static>(
        &mut self,
        work: Task<Result<T, String>>,
        done: impl FnOnce(&mut Device, Option<T>, &mut Window, &mut Context<Device>) + 'static,
        window: &mut Window,
        cx: &mut Context<Device>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let answer = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let (answer, error) = match answer {
                    Ok(answer) => (Some(answer), String::new()),
                    Err(error) => (None, error),
                };
                this.error = error.into();
                done(this, answer, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs what changes the devices. Its own answer may be older than an event heard meanwhile, so the state is asked for
    /// again.
    fn change(&mut self, work: Task<Result<DeviceState, String>>, window: &mut Window, cx: &mut Context<Device>) {
        self.run(
            work,
            |_, state, _, cx| {
                if state.is_some() {
                    query::invalidate(STATE, cx);
                }
            },
            window,
            cx,
        );
    }

    fn refresh(&mut self, of: Option<String>, window: &mut Window, cx: &mut Context<Device>) {
        let work = host::call(move |app| device_refresh(app, of), cx);
        self.change(work, window, cx);
    }

    fn stop(&mut self, device: &DeviceSummary, window: &mut Window, cx: &mut Context<Device>) {
        let (of, id) = (device.host.clone(), device.id.clone());
        let work = host::call(move |app| device_shutdown(app, of, id), cx);
        self.change(work, window, cx);
    }

    /// Closes the open device; it keeps running unless `shutdown`.
    fn close(&mut self, shutdown: bool, window: &mut Window, cx: &mut Context<Device>) {
        let Some(open) = &self.open else { return };
        let (thread, of, id) = (self.thread.clone(), open.host.clone(), open.id.clone());
        let work = host::call(move |app| device_close(app, thread, Some(of), Some(id), Some(shutdown)), cx);
        self.change(work, window, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Device>) {
        let Some(open) = &mut self.open else { return };
        open.saving = true;
        cx.notify();
        let key = open.key.clone();
        let (of, id) = (open.host.clone(), open.id.clone());
        let work = host::call(move |app| device_screenshot(app, of, id), cx);
        let done = move |this: &mut Device, shot: Option<ade_host::devices::model::Screenshot>, _: &mut Window, _: &mut Context<Device>| {
            let Some(open) = this.open.as_mut().filter(|open| open.key == key) else { return };
            open.saving = false;
            if let Some(path) = shot.and_then(|shot| shot.path) {
                open.saved = format!("Saved to {path}").into();
            }
        };
        self.run(work, done, window, cx);
    }

    fn rotate(&mut self, window: &mut Window, cx: &mut Context<Device>) {
        let Some(open) = &self.open else { return };
        let key = detail_key(&open.host, &open.id);
        let work = tools::rotate(&open.host, &open.id, cx);
        let done = move |_: &mut Device, detail: Option<DeviceDetail>, _: &mut Window, cx: &mut Context<Device>| {
            if let Some(detail) = detail {
                query::set(&key, detail, cx);
            }
        };
        self.run(work, done, window, cx);
    }

    fn has(&self, button: DeviceButton, cx: &App) -> bool {
        self.open.as_ref().and_then(|open| open.detail.data(cx)).is_some_and(|detail| detail.input.buttons.contains(&button))
    }

    fn button(&self, button: DeviceButton) {
        if let Some(open) = &self.open {
            let _ = open.inputs.try_send(DeviceInput::Button { button });
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Device>) {
        let keys = &event.keystroke;
        let main = if cfg!(target_os = "macos") { keys.modifiers.platform && !keys.modifiers.control } else { keys.modifiers.control && !keys.modifiers.platform };
        if !main || keys.modifiers.alt || !self.active {
            return;
        }
        match (keys.key.as_str(), keys.modifiers.shift, self.open.is_some()) {
            ("r", true, false) if self.state.data(cx).is_some_and(|state| state.enabled) => self.refresh(None, window, cx),
            ("s", false, true) => self.save(window, cx),
            ("h", true, true) => {
                if self.has(DeviceButton::Home, cx) {
                    self.button(DeviceButton::Home);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    /// The first run: what turning devices on means.
    fn setup(&self, disabled: bool, cx: &mut Context<Device>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let point = |words: &'static str| div().flex().gap(px(8.)).pl(px(4.)).child(div().flex_none().w(px(8.)).text_center().child("•")).child(div().min_w_0().flex_1().child(words));
        let points = [
            "iOS Simulators: Xcode's simctl lists, starts and shows them.",
            "Android Emulators and phones: adb and the Android Emulator of the Android SDK.",
            "Taps and typing on iOS Simulators go through AXe or idb when one is installed. Nothing is installed for you.",
            "Nothing runs until you turn this on, and a phone is never powered off from here.",
        ];
        let start = cx.listener(|this, _, window, cx| {
            let change = DeviceConfigure { enabled: Some(true), agent_access: Some(this.agents), onboarding_completed: Some(true) };
            let work = host::call(move |app| device_configure(app, change), cx);
            this.change(work, window, cx);
        });
        let agents = cx.entity();
        let agents = Switch::new("agents", self.agents).label("Allow agent control").on_change(move |on, _, cx| {
            agents.update(cx, |this, cx| {
                this.agents = on;
                cx.notify();
            })
        });
        text(div(), 400, 14., 20.)
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(text(div(), 500, 16., 24.).id("setup-title").role(Role::Heading).aria_level(2).aria_label("Set up devices").child("Set up devices"))
            .child(div().text_color(secondary).child("Review what runs on this environment before using simulators and emulators."))
            .child(div().flex().flex_col().gap(px(4.)).text_color(secondary).children(points.map(point)))
            .child(div().flex().child(agents))
            .child(div().text_color(secondary).child("Leave this off to keep manual device controls without giving agents access."))
            .child(div().flex().child(Button::new("use").variant(Variant::Primary).label("Use devices").disabled(disabled).on_click(start)))
            .into_any_element()
    }

    fn list(&mut self, state: &DeviceState, window: &mut Window, cx: &mut Context<Device>) -> AnyElement {
        let refreshing = state.hosts.iter().any(|host| host.status == HostStatus::Starting);
        let running: Vec<DeviceSummary> = state.devices.iter().filter(|device| device.booted && !device.physical).cloned().collect();
        let refresh = tool("refresh", "Refresh devices", "refresh-cw", None, refreshing, window, cx).on_click(cx.listener(|this, _, window, cx| this.refresh(None, window, cx)));
        let all = (running.len() > 1).then(|| {
            Button::new("stop all").variant(Variant::Ghost).size_of(Size::Sm).label("Stop all devices").on_click(cx.listener(move |this, _, window, cx| {
                for device in &running {
                    this.stop(device, window, cx);
                }
            }))
        });
        let close = self.placed.then(|| self.close_panel(window, cx));
        let (border, secondary) = (look(cx).border, look(cx).text_secondary);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(border)
            .px(px(12.))
            .py(px(8.))
            .child(text(div(), 500, 14., 20.).flex_1().child("Devices"))
            .child(refresh)
            .children(all)
            .children(close);
        let quiet = |words: &'static str| text(div(), 400, 14., 20.).id(words).role(Role::Status).text_color(secondary).child(words);
        let finding = (refreshing && state.devices.is_empty()).then(|| quiet("Finding devices…"));
        let none = (!refreshing && state.listed_at.is_some() && state.devices.is_empty()).then(|| quiet("No simulators or emulators were found on this environment."));
        let hosts: Vec<_> = state
            .hosts
            .iter()
            .filter_map(|host| {
                let devices: Vec<_> = state.devices.iter().filter(|device| device.host == host.id).collect();
                if host.status == HostStatus::Idle && devices.is_empty() {
                    return None;
                }
                let head = self.host(host, cx);
                let groups: Vec<_> = sections(&devices)
                    .into_iter()
                    .map(|(title, devices)| {
                        let rows: Vec<_> = devices.into_iter().map(|device| self.row(device, booting(state, device), window, cx)).collect();
                        let list = div().id(title).role(Role::List).flex().flex_col().children(rows);
                        div().flex().flex_col().gap(px(4.)).child(text(div(), 400, 12., 16.).text_color(secondary).child(title)).child(list)
                    })
                    .collect();
                Some(div().id(SharedString::from(format!("host {}", host.id))).role(Role::Region).aria_label(host.label.clone()).flex().flex_col().gap(px(8.)).child(head).children(groups))
            })
            .collect();
        let body = div().flex().flex_col().gap(px(16.)).p(px(12.)).children(finding).children(hosts).children(none);
        let body = ScrollArea::plain("devices", ScrollbarAxis::Vertical).track_scroll(&self.scroll).flex_1().child(body);
        div().flex().flex_col().flex_1().min_h_0().child(header).child(body).into_any_element()
    }

    /// A host's name and state, and what of it is missing.
    fn host(&self, host: &HostSummary, cx: &mut Context<Device>) -> Div {
        let look = look(cx);
        let (secondary, danger, warning) = (look.text_secondary, look.danger, look.warning);
        let small = || text(div(), 400, 12., 16.);
        let failed = host.status == HostStatus::Failed;
        let ready = host.status == HostStatus::Ready;
        let id = host.id.clone();
        let retry = failed.then(|| {
            Button::new("retry")
                .variant(Variant::Ghost)
                .size_of(Size::Sm)
                .label("Retry")
                .name(format!("Retry device discovery on {}", host.label))
                .on_click(cx.listener(move |this, _, window, cx| this.refresh(Some(id.clone()), window, cx)))
        });
        let name = text(div(), 500, 12., 16.).flex_1().min_w_0().overflow_hidden().text_color(secondary).child(Label::new(host.label.to_uppercase()).tracking(0.025));
        let notes = [incomplete_note(host), host.detail.clone().filter(|detail| !detail.is_empty())].into_iter().flatten().flat_map(|note| note.lines().map(str::to_string).collect::<Vec<_>>());
        let missing = host.platforms.iter().filter(|platform| ready && !platform.available).map(|platform| {
            let reason = platform.reason.as_ref().map(|reason| format!(": {reason}")).unwrap_or_default();
            small().text_color(secondary).child(format!("{} unavailable{reason}", platform.platform.name()))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().items_center().gap(px(8.)).child(name).child(status_badge(host)).children(retry))
            .children(host.detail.clone().filter(|detail| failed && !detail.is_empty()).map(|detail| small().text_color(danger).child(detail)))
            .when(ready, |head| head.child(div().children(notes.map(|note| small().text_color(warning).child(note)))))
            .children(missing)
    }

    fn row(&self, device: &DeviceSummary, starting: bool, window: &mut Window, cx: &mut Context<Device>) -> AnyElement {
        let (secondary, muted) = (look(cx).text_secondary, look(cx).surface_muted);
        let version = (!device.version.is_empty()).then(|| text(div(), 400, 12., 16.).flex_none().text_color(secondary).child(device.version.clone()));
        let name = div().flex().min_w_0().flex_1().items_baseline().gap(px(8.)).overflow_hidden().child(text(div(), 400, 14., 20.).truncate().child(device.name.clone())).children(version);
        let row = div()
            .id(SharedString::from(format!("device {}", device.id)))
            .role(Role::ListItem)
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(radius::MD)
            .px(px(8.))
            .py(px(4.))
            .hover(move |style| style.bg(muted));
        if starting {
            return row.child(name).child(text(div(), 400, 12., 16.).id("starting").role(Role::Status).text_color(secondary).child("Starting device…")).into_any_element();
        }
        let of = device.clone();
        let stop = (device.booted && !device.physical)
            .then(|| tool("stop", format!("Stop {}", device.name), "square", None, false, window, cx).on_click(cx.listener(move |this, _, window, cx| this.stop(&of, window, cx))));
        let word = if device.booted { "Open" } else { "Start" };
        let (of, id) = (device.host.clone(), device.id.clone());
        let open = Button::new("open").variant(if device.booted { Variant::Secondary } else { Variant::Ghost }).size_of(Size::Sm).label(word).name(format!("{word} {}", device.name)).on_click(
            cx.listener(move |this, _, window, cx| {
                let (thread, of, id) = (this.thread.clone(), of.clone(), id.clone());
                let work = host::call(move |app| device_open(app, thread, of, id, Some(true)), cx);
                this.run(work, |_, _, _, _| {}, window, cx);
            }),
        );
        row.child(name).children(stop).child(open).into_any_element()
    }

    fn close_panel(&self, window: &mut Window, cx: &mut Context<Device>) -> gpui_kit::base::Button {
        let (thread, floating) = (self.thread.clone(), self.floating);
        tool("close", "Close device panel", "close", None, false, window, cx).on_click(move |_, window, cx| {
            if floating {
                super::float(&thread, false, cx);
            } else {
                go(Go::CloseTab(ade_core::layout::Tab::Device { name: None }), window, cx);
            }
        })
    }

    fn device(&mut self, state: &DeviceState, window: &mut Window, cx: &mut Context<Device>) -> AnyElement {
        let Some(open) = &self.open else { return div().into_any_element() };
        let sessions = thread_sessions(state, &self.thread);
        let Some(session) = sessions.iter().find(|session| key_of(session) == open.key) else { return div().into_any_element() };
        let device = summary(state, session);
        let detail = open.detail.data(cx).cloned();
        let input = detail.as_ref().map(|detail| detail.input.clone());
        let (saving, saved, drawer, screen) = (open.saving, open.saved.clone(), open.tools.clone(), open.screen.clone());
        let (secondary, border) = (look(cx).text_secondary, look(cx).border);

        let name: AnyElement = if sessions.len() > 1 {
            let choices = sessions.iter().map(|session| Choice::new(key_of(session), session_device(state, session).map_or_else(|| session.device.clone(), |device| device.name.clone())));
            let (panel, choices): (_, Vec<_>) = (cx.entity(), choices.collect());
            Select::new("device", format!("Device: {}", device.name), open.key.clone())
                .options(choices)
                .on_change(move |key, window, cx| {
                    let key = key.to_string();
                    panel.update(cx, |this, cx| {
                        this.picked = Some(key);
                        this.follow(window, cx);
                    })
                })
                .w_auto()
                .gap(px(4.))
                .px(px(8.))
                .into_any_element()
        } else {
            let label = (state.hosts.len() > 1).then(|| state.hosts.iter().find(|host| host.id == device.host).map(|host| host.label.clone())).flatten();
            let more = [Some(device.platform.name().to_string()), Some(device.version.clone()), label].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
            let words = div()
                .id("name")
                .flex()
                .items_baseline()
                .gap(px(8.))
                .overflow_hidden()
                .child(text(div(), 500, 14., 20.).flex_none().max_w_full().truncate().child(device.name.clone()))
                .child(text(div(), 400, 12., 16.).min_w_0().truncate().text_color(secondary).child(more));
            tip(words, device.name.clone().into()).into_any_element()
        };
        let mut buttons = Vec::new();
        for (button, name, glyph) in [(DeviceButton::Home, "Home", "layout-dashboard"), (DeviceButton::Back, "Back", "chevron-left"), (DeviceButton::Recents, "Recent apps", "square")] {
            if self.has(button, cx) {
                buttons.push(tool(name, name, glyph, None, false, window, cx).on_click(cx.listener(move |this, _, _, _| this.button(button))));
            }
        }
        if input.as_ref().is_some_and(|input| input.rotate) {
            buttons.push(tool("rotate", "Rotate device", "rotate-cw", None, false, window, cx).on_click(cx.listener(|this, _, window, cx| this.rotate(window, cx))));
        }
        buttons.push(tool("save", if saving { "Saving…" } else { "Save screenshot" }, "camera", None, saving, window, cx).on_click(cx.listener(|this, _, window, cx| this.save(window, cx))));
        if detail.as_ref().is_some_and(|detail| !detail.supports.is_empty()) {
            let shown = drawer.is_some();
            let of = device.clone();
            buttons.push(tool("tools", "Tools", "settings-2", Some(shown), false, window, cx).on_click(cx.listener(move |this, _, window, cx| {
                let panel = cx.weak_entity();
                let Some(open) = &mut this.open else { return };
                open.tools = match open.tools {
                    Some(_) => None,
                    None => {
                        let (of, detail) = (of.clone(), open.detail.clone());
                        let close = move |cx: &mut App| {
                            let _ = panel.update(cx, |this, cx| {
                                if let Some(open) = &mut this.open {
                                    open.tools = None;
                                }
                                cx.notify();
                            });
                        };
                        Some(cx.new(|cx| Tools::new(of, detail, close, window, cx)))
                    }
                };
                cx.notify();
            })));
        }
        if self.placed {
            let floating = self.floating;
            let words = if floating { "Dock device panel" } else { "Float device over chat" };
            buttons.push(tool("float", words, "window-restore", Some(floating), false, window, cx).on_click(move |_, window, cx| go(Go::FloatDevice(!floating), window, cx)));
        }
        if !device.physical && input.as_ref().is_none_or(|input| input.power_off) {
            buttons.push(tool("power", "Power off device", "circle-x", None, false, window, cx).on_click(cx.listener(|this, _, window, cx| this.close(true, window, cx))));
        }
        if self.placed {
            buttons.push(self.close_panel(window, cx));
        }
        let back = tool("back to all", "All devices", "arrow-left", None, false, window, cx).on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx)));
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .border_b_1()
            .border_color(border)
            .px(px(8.))
            .py(px(6.))
            .child(back)
            .child(div().flex().min_w_0().flex_1().px(px(4.)).child(name))
            .children(buttons);
        let saved =
            (!saved.is_empty()).then(|| text(div(), 400, 12., 16.).id("saved").role(Role::Status).aria_label(saved.clone()).flex_none().px(px(12.)).pt(px(8.)).text_color(secondary).child(saved));
        let drawer = drawer.map(|drawer| {
            let background = look(cx).background;
            let drawer = div().flex().flex_none().w(px(256.)).child(drawer);
            if self.floating { drawer.absolute().top(px(48.)).right_0().bottom_0().bg(background).occlude() } else { drawer }
        });
        div().flex().flex_col().flex_1().min_h_0().child(header).children(saved).child(div().flex().flex_1().min_h_0().child(screen).children(drawer)).into_any_element()
    }
}

/// What a host is doing, in the color of it.
pub(super) fn status_badge(host: &HostSummary) -> Badge {
    let tone = match host.status {
        HostStatus::Failed => badge::Tone::Danger,
        HostStatus::Ready => badge::Tone::Success,
        _ => badge::Tone::Neutral,
    };
    Badge::new(SharedString::from(format!("status {}", host.id)), host_status(host)).tone(tone).small()
}

impl TabContent for Device {
    fn show(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Device>) {
        if self.active != shown {
            self.active = shown;
            self.follow(window, cx);
        }
    }
}

impl Focusable for Device {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Device {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Device>) -> impl IntoElement {
        #[cfg(feature = "driver")]
        crate::e2e::fails("device");
        let (state, failure) = (self.state.data(cx).cloned(), self.state.error(cx).cloned());
        let secondary = look(cx).text_secondary;
        let body = match (&state, failure) {
            (Some(state), _) => {
                let notice =
                    state.notice.clone().map(|notice| div().flex_none().p(px(12.)).child(Alert::new("notice", alert::Tone::Danger).title("Device settings could not be read").description(notice)));
                let error = (!self.error.is_empty()).then(|| {
                    let panel = cx.weak_entity();
                    let alert = Alert::new("error", alert::Tone::Danger).title("Device error").description(self.error.clone()).on_dismiss("Dismiss device error", move |_, cx| {
                        let _ = panel.update(cx, |this, cx| {
                            this.error = SharedString::default();
                            cx.notify();
                        });
                    });
                    div().flex_none().p(px(12.)).pb_0().child(alert)
                });
                let content = if !state.enabled {
                    self.setup(state.notice.is_some(), cx)
                } else if self.open.is_some() {
                    self.device(state, window, cx)
                } else {
                    self.list(state, window, cx)
                };
                div().flex().flex_col().flex_1().min_h_0().children(notice).children(error).child(content)
            }
            (None, Some(error)) => div().p(px(12.)).child(Alert::new("failed", alert::Tone::Danger).title("Device support could not start.").description(error)),
            (None, None) => div().child(text(div(), 400, 14., 20.).id("reading").role(Role::Status).p(px(16.)).text_color(secondary).child("Reading devices…")),
        };
        let look = look(cx);
        let panel = div()
            .id("device-panel")
            .data("testid", "device")
            .role(Role::Region)
            .aria_label("Device")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(look.background)
            .text_color(look.foreground)
            .child(body);
        if !self.floating {
            return panel.into_any_element();
        }
        let card = panel.occlude().max_w(px(384.)).max_h(px(704.)).overflow_hidden().border_1().border_color(look.border).rounded(px(16.)).shadow(vec![shadow(0.65, 24., 64., -24.)]);
        div().absolute().inset(px(16.)).flex().items_end().justify_end().child(card).into_any_element()
    }
}
