//! An open device's Tools drawer, as T3 Code's (`device-tools.tsx`): appearance, text size, accessibility, network,
//! orientation, location, permissions, links, the app in front and push notifications. A section the device cannot take
//! is not shown: the host says which it takes, and refuses the rest.

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::devices::device_action;
use ade_host::devices::model::{Appearance, Decision, DeviceAction, DeviceDetail, DeviceSummary, Orientation, Permission, Platform, Toggle};
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Global, Role, SharedString, Subscription, Task, Window, div, px};

use super::model::{LOCATIONS, ORIENTATIONS, TEXT_SIZES, parse_location, permissions, rotated, valid_app_id, valid_url};
use super::{detail_key, tool};
use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::label::Label;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::Textarea;

/// The orientation each device was last turned to here; a device starts upright.
#[derive(Default)]
struct Orientations(HashMap<String, Orientation>);

impl Global for Orientations {}

fn act(of: &str, device: &str, action: DeviceAction, cx: &mut App) -> Task<Result<DeviceDetail, String>> {
    let (of, device) = (of.to_string(), device.to_string());
    let turned = if let DeviceAction::SetOrientation { value } = action { Some((detail_key(&of, &device), value)) } else { None };
    let answer = host::call(move |app| device_action(app, of, device, action), cx);
    cx.spawn(async move |cx| {
        let detail = answer.await?;
        if let Some((key, value)) = turned {
            cx.update(|cx| cx.default_global::<Orientations>().0.insert(key, value));
        }
        Ok(detail)
    })
}

/// Turns a device a quarter on.
pub fn rotate(of: &str, device: &str, cx: &mut App) -> Task<Result<DeviceDetail, String>> {
    let value = rotated(cx.default_global::<Orientations>().0.get(&detail_key(of, device)).copied());
    act(of, device, DeviceAction::SetOrientation { value }, cx)
}

/// The text fields of the drawer.
struct Fields {
    latitude: Entity<InputState>,
    longitude: Entity<InputState>,
    allowed: Entity<InputState>,
    link: Entity<InputState>,
    app: Entity<InputState>,
    pushed: Entity<InputState>,
    payload: Entity<TextareaState>,
}

pub struct Tools {
    device: DeviceSummary,
    detail: Held<DeviceDetail>,
    fields: Fields,
    permission: Permission,
    /// The app in front when the fields' placeholders were written.
    front: String,
    error: SharedString,
    pending: bool,
    close: Rc<dyn Fn(&mut App)>,
    _changes: Vec<Subscription>,
}

const EXAMPLE: &str = "com.example.app";

impl Tools {
    pub fn new(device: DeviceSummary, detail: Held<DeviceDetail>, close: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut Context<Tools>) -> Tools {
        let mut line = |placeholder: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let (latitude, longitude, link) = (line(""), line(""), line("https://… or myapp://"));
        let (allowed, app, pushed) = (line(EXAMPLE), line(EXAMPLE), line(EXAMPLE));
        let payload = cx.new(|cx| TextareaState::new(window, cx).placeholder("Alert text, or a payload such as {\"aps\":{\"alert\":\"Hi\"}}"));
        let mut changes: Vec<_> = [&latitude, &longitude, &link, &allowed, &app, &pushed].map(|field| cx.observe(field, |_, _, cx| cx.notify())).into();
        changes.push(cx.observe(&payload, |_, _, cx| cx.notify()));
        changes.push(query::watch(&detail, cx));
        let fields = Fields { latitude, longitude, allowed, link, app, pushed, payload };
        Tools { device, detail, fields, permission: Permission::Camera, front: String::new(), error: SharedString::default(), pending: false, close: Rc::new(close), _changes: changes }
    }

    /// Runs one action at a time; the device's answer replaces what the drawer shows.
    fn act(&mut self, action: DeviceAction, cx: &mut Context<Tools>) {
        if self.pending {
            return;
        }
        self.pending = true;
        let key = detail_key(&self.device.host, &self.device.id);
        let answer = act(&self.device.host, &self.device.id, action, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                this.error = match answer {
                    Ok(detail) => {
                        query::set(&key, detail, cx);
                        SharedString::default()
                    }
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The app typed in `field`, or the one in front.
    fn app(&self, field: &Entity<InputState>, cx: &App) -> String {
        let typed = field.read(cx).value().trim().to_string();
        if typed.is_empty() { self.front.clone() } else { typed }
    }

    fn switch(&self, id: &'static str, label: &'static str, on: bool, setting: Toggle, cx: &mut Context<Tools>) -> AnyElement {
        let tools = cx.entity();
        div().flex().child(Switch::new(id, on).label(label).on_change(move |value, _, cx| tools.update(cx, |this, cx| this.act(DeviceAction::SetToggle { setting, value }, cx)))).into_any_element()
    }

    fn button(&self, id: &'static str, label: &'static str, quiet: bool, action: Option<DeviceAction>, cx: &mut Context<Tools>) -> Button {
        Button::new(id).variant(if quiet { Variant::Ghost } else { Variant::Primary }).size_of(Size::Sm).label(label).disabled(action.is_none()).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(action) = action.clone() {
                this.act(action, cx);
            }
        }))
    }

    /// A list of choices named `label`, with nothing chosen for None.
    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        value: Option<T>,
        options: &[(T, &'static str)],
        chosen: impl Fn(&mut Tools, T, &mut Window, &mut Context<Tools>) + 'static,
        cx: &mut Context<Tools>,
    ) -> AnyElement {
        let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
        let at = value.and_then(|value| values.iter().position(|of| *of == value)).map(|at| at.to_string()).unwrap_or_default();
        let choices: Vec<Choice> = options.iter().enumerate().map(|(at, (_, name))| Choice::new(at.to_string(), *name)).collect();
        let (tools, chosen) = (cx.entity(), Rc::new(chosen));
        let select = Select::new(id, label, at).placeholder(label).options(choices).on_change(move |at, window, cx| {
            if let Some(value) = at.parse::<usize>().ok().and_then(|at| values.get(at)).copied() {
                tools.update(cx, |this, cx| chosen(this, value, window, cx));
            }
        });
        select.w_full().into_any_element()
    }
}

fn section(title: &'static str, last: bool, children: Vec<AnyElement>, cx: &App) -> AnyElement {
    let look = look(cx);
    let head = text(div(), 500, 12., 16.).text_color(look.text_secondary).child(Label::new(title.to_uppercase()).tracking(0.025));
    let section = div().id(title).role(Role::Region).aria_label(title).flex().flex_none().flex_col().gap(px(8.)).py(px(12.)).child(head).children(children);
    section.when(!last, |section| section.border_b_1().border_color(look.border)).into_any_element()
}

fn row(children: Vec<AnyElement>) -> AnyElement {
    div().flex().gap(px(8.)).children(children).into_any_element()
}

impl Render for Tools {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Tools>) -> impl IntoElement {
        let Some(detail) = self.detail.data(cx).cloned() else { return div() };
        let front = detail.foreground_app.as_ref().map(|app| app.id.clone()).unwrap_or_default();
        if self.front != front {
            let shown: SharedString = if front.is_empty() { EXAMPLE.into() } else { front.clone().into() };
            for field in [&self.fields.allowed, &self.fields.app, &self.fields.pushed] {
                field.update(cx, |field, cx| field.set_placeholder(shown.clone(), window, cx));
            }
            self.front = front;
        }
        let takes = |key: &str| detail.supports.iter().any(|supported| supported == key);
        let settings = &detail.settings;
        let ios = self.device.platform == Platform::Ios;
        let look = look(cx);
        let (secondary, danger, border) = (look.text_secondary, look.danger, look.border);
        let quiet = |words: String| text(div(), 400, 12., 16.).truncate().text_color(secondary).child(words).into_any_element();
        let mut sections: Vec<(&'static str, Vec<AnyElement>)> = Vec::new();
        if takes("set_appearance") {
            // Neither is chosen until the device says which it has.
            let chosen = settings.appearance.map_or(usize::MAX, |appearance| usize::from(appearance == Appearance::Dark));
            let tools = cx.entity();
            let control = SegmentedControl::new("appearance", "Appearance", ["Light", "Dark"], chosen).on_choose(move |at, _, cx| {
                let value = if at == 1 { Appearance::Dark } else { Appearance::Light };
                tools.update(cx, |this, cx| this.act(DeviceAction::SetAppearance { value }, cx));
            });
            sections.push(("Appearance", vec![div().flex().child(control).into_any_element()]));
        }
        if takes("set_text_size") {
            let choice = self.choice("text size", "Device text size", settings.text_size, &TEXT_SIZES, |this, value, _, cx| this.act(DeviceAction::SetTextSize { value }, cx), cx);
            sections.push(("Text size", vec![choice]));
        }
        let mut accessibility = Vec::new();
        if takes("set_toggle:reduce_motion") {
            accessibility.push(self.switch("reduce motion", "Reduce Motion", settings.reduce_motion == Some(true), Toggle::ReduceMotion, cx));
        }
        if takes("set_toggle:increase_contrast") {
            accessibility.push(self.switch("increase contrast", "Increase Contrast", settings.increase_contrast == Some(true), Toggle::IncreaseContrast, cx));
        }
        if !accessibility.is_empty() {
            sections.push(("Accessibility", accessibility));
        }
        if takes("set_toggle:network_enabled") {
            sections.push(("Network", vec![self.switch("network", "Wi-Fi and mobile data", settings.network_enabled != Some(false), Toggle::NetworkEnabled, cx)]));
        }
        if takes("set_orientation") {
            let choice = self.choice("orientation", "Rotate to…", None, &ORIENTATIONS, |this, value, _, cx| this.act(DeviceAction::SetOrientation { value }, cx), cx);
            sections.push(("Orientation", vec![choice]));
        }
        if takes("set_location") {
            let places: Vec<(usize, &'static str)> = LOCATIONS.iter().enumerate().map(|(at, (name, ..))| (at, *name)).collect();
            let preset = |this: &mut Tools, at: usize, window: &mut Window, cx: &mut Context<Tools>| {
                let (_, latitude, longitude) = LOCATIONS[at];
                this.fields.latitude.update(cx, |field, cx| field.set_value(latitude.to_string(), window, cx));
                this.fields.longitude.update(cx, |field, cx| field.set_value(longitude.to_string(), window, cx));
                this.act(DeviceAction::SetLocation { latitude, longitude }, cx);
            };
            let choice = self.choice("location", "Location preset", None, &places, preset, cx);
            let (latitude, longitude) = (self.fields.latitude.clone(), self.fields.longitude.clone());
            let parsed = parse_location(&latitude.read(cx).value(), &longitude.read(cx).value());
            let fields = [Input::new(&latitude, "Latitude"), Input::new(&longitude, "Longitude")].map(|field| div().min_w_0().flex_1().child(field.labelled()).into_any_element());
            let mut buttons = vec![self.button("set location", "Set", false, parsed.map(|(latitude, longitude)| DeviceAction::SetLocation { latitude, longitude }), cx).into_any_element()];
            if takes("clear_location") {
                buttons.push(self.button("clear location", "Clear", true, Some(DeviceAction::ClearLocation), cx).into_any_element());
            }
            sections.push(("Location", vec![choice, row(fields.into()), row(buttons)]));
        }
        if takes("set_permission") {
            let target = self.app(&self.fields.allowed, cx);
            let field = Input::new(&self.fields.allowed, if ios { "Bundle ID" } else { "Package name" }).labelled().into_any_element();
            let choice = self.choice(
                "permission",
                "Permission",
                Some(self.permission),
                &permissions(self.device.platform),
                |this, permission, _, cx| {
                    this.permission = permission;
                    cx.notify();
                },
                cx,
            );
            let permission = self.permission;
            let decisions = [("grant", "Grant", Decision::Grant), ("revoke", "Revoke", Decision::Revoke), ("reset", "Reset", Decision::Reset)];
            let buttons = decisions.map(|(id, label, decision)| {
                self.button(id, label, true, valid_app_id(&target).then(|| DeviceAction::SetPermission { app_id: target.clone(), permission, decision }), cx).into_any_element()
            });
            let mut parts = vec![field, choice, row(buttons.into())];
            if target.is_empty() {
                parts.push(quiet("Open an app first.".into()));
            }
            sections.push(("Permissions", parts));
        }
        if takes("open_url") {
            let url = self.fields.link.read(cx).value().trim().to_string();
            let open = self.button("open link", "Open", false, valid_url(&url).then_some(DeviceAction::OpenUrl { url }), cx);
            sections.push(("Open link", vec![Input::new(&self.fields.link, "Link").into_any_element(), row(vec![open.into_any_element()])]));
        }
        if takes("launch_app") || takes("terminate_app") {
            let target = self.app(&self.fields.app, cx);
            let good = valid_app_id(&target);
            let launch = self.button("relaunch", "Relaunch", false, good.then(|| DeviceAction::LaunchApp { app_id: target.clone() }), cx).into_any_element();
            let terminate = self.button("terminate", "Terminate", true, good.then_some(DeviceAction::TerminateApp { app_id: target }), cx).into_any_element();
            let mut parts = vec![Input::new(&self.fields.app, "App ID").labelled().into_any_element(), row(vec![launch, terminate])];
            if !self.front.is_empty() {
                parts.insert(0, quiet(format!("In front: {}", self.front)));
            }
            sections.push(("App", parts));
        }
        if takes("send_push") {
            let app_id = self.app(&self.fields.pushed, cx);
            let payload = self.fields.payload.read(cx).value().to_string();
            let ready = valid_app_id(&app_id) && !payload.trim().is_empty();
            let send = self.button("send push", "Send", false, ready.then_some(DeviceAction::SendPush { app_id, payload }), cx).into_any_element();
            let parts =
                vec![Input::new(&self.fields.pushed, "Bundle ID").labelled().into_any_element(), Textarea::new(&self.fields.payload, "Alert text").labelled().into_any_element(), row(vec![send])];
            sections.push(("Push notification", parts));
        }
        let close = self.close.clone();
        let close = tool("close tools", "Close tools", "close", None, false, window, cx).px(px(4.)).pt(px(6.)).pb(px(10.)).on_click(move |_, _, cx| close(cx));
        let last = sections.len().saturating_sub(1);
        let sections: Vec<_> = sections.into_iter().enumerate().map(|(at, (title, parts))| section(title, at == last, parts, cx)).collect();
        let error = (!self.error.is_empty()).then(|| text(div(), 400, 12., 16.).id("problem").role(Role::Alert).aria_label(self.error.clone()).text_color(danger).child(self.error.clone()));
        let drawer = div()
            .id("device-tools")
            .role(Role::Complementary)
            .aria_label("Device tools")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .p(px(12.))
            .border_l_1()
            .border_color(border)
            .child(div().flex().flex_none().items_center().gap(px(8.)).pb(px(4.)).child(text(div(), 500, 14., 20.).flex_1().child("Tools")).child(close))
            .children(error)
            .children(sections);
        div().size_full().child(drawer)
    }
}
