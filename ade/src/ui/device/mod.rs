//! The panel of a phone or simulator, in the right panel or floating over the chat (`device-*.ts*`). The host lists,
//! starts, streams and drives the devices (`ade_host::devices`); nothing runs there until "Use devices" is on.

mod model;
mod panel;
mod screen;
mod settings;
mod tools;

use std::collections::HashMap;
use std::time::Duration;

use ade_host::devices::model::{DeviceDetail, DeviceState};
use ade_host::devices::{self as host_devices, EVENT};
use gpui_kit::prelude::*;
use gpui_kit::{App, Global, SharedString, Subscription, Window, px};

pub use self::panel::Device;
pub use self::settings::settings_page;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::press;

const STATE: &str = "devices";

/// The settings, hosts, devices and open devices, read again whenever the host says they changed.
fn state(cx: &mut App) -> Held<DeviceState> {
    query::refresh_on(EVENT, STATE, cx);
    query::query(STATE, host_devices::device_state, cx)
}

fn detail_key(host: &str, device: &str) -> String {
    format!("device-detail {host}/{device}")
}

/// What a device reports of itself: its settings, the app in front and what it takes.
fn detail(host: &str, device: &str, cx: &mut App) -> Held<DeviceDetail> {
    let (of, id) = (host.to_string(), device.to_string());
    query::query(detail_key(host, device), move |app| host_devices::device_detail(app, of.clone(), id.clone()), cx).fresh_for(Duration::from_secs(5), cx)
}

/// A device the user opens starts docked. A new one of the agent's floats over its own chat until the user docks or
/// dismisses it (`device-presentation.ts`).
struct Placements {
    state: Held<DeviceState>,
    /// By chat: when the device it is about was opened, and whether it floats.
    chosen: HashMap<String, (Option<u64>, bool)>,
    _changes: Subscription,
}

impl Global for Placements {}

fn placements(cx: &mut App) -> &mut Placements {
    if !cx.has_global::<Placements>() {
        let state = state(cx);
        let changes = cx.observe(&*state, |_, cx| cx.refresh_windows());
        cx.set_global(Placements { state, chosen: HashMap::new(), _changes: changes });
    }
    cx.global_mut::<Placements>()
}

/// When the last opened device of `session` was opened, and whether an agent opened it.
fn latest(session: &str, cx: &mut App) -> Option<(u64, bool)> {
    let held = placements(cx).state.clone();
    let state = held.data(cx)?;
    model::thread_sessions(state, session).last().map(|device| (device.opened_at, device.by_agent))
}

fn placed(latest: Option<(u64, bool)>, chosen: Option<(Option<u64>, bool)>) -> bool {
    latest.is_some_and(|(opened, by_agent)| chosen.filter(|(of, _)| *of == Some(opened)).map_or(by_agent, |(_, floating)| floating))
}

/// Whether the device of a session floats over its chat: one an agent opened does until the user docks or closes it.
pub fn floats(session: &str, cx: &mut App) -> bool {
    let latest = latest(session, cx);
    placed(latest, placements(cx).chosen.get(session).copied())
}

/// The user floats it, or docks or closes it.
pub fn float(session: &str, floating: bool, cx: &mut App) {
    let opened = latest(session, cx).map(|(opened, _)| opened);
    placements(cx).chosen.insert(session.into(), (opened, floating));
    cx.refresh_windows();
}

/// A button of 28 by 36 px with an icon; `pressed` says whether what it turns on is on.
fn tool(id: &'static str, name: impl Into<SharedString>, glyph: &str, pressed: Option<bool>, disabled: bool, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let name = name.into();
    let button = press(id, name.clone(), radius::MD, 0., window, cx);
    let look = look(cx);
    let (over, strong) = (look.surface_muted, look.foreground);
    let button = button
        .flex_none()
        // As high as a line of text around it, with the icon on its baseline.
        .px(px(6.))
        .pt(px(8.))
        .pb(px(12.))
        .text_color(look.text_secondary)
        .disabled(disabled)
        .when(disabled, |button| button.opacity(0.4))
        .when(!disabled, |button| button.hover(move |style| style.bg(over).text_color(strong)))
        .when(pressed == Some(true), |button| button.bg(over).text_color(strong))
        .when_some(pressed, |button, pressed| button.aria_toggled(pressed.into()))
        .child(icon(glyph, 16.));
    Tooltip::text(name).on(button)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_of_an_agent_floats_until_the_user_docks_it_and_a_new_one_floats_again() {
        assert!(!placed(None, None) && !placed(None, Some((None, true))));
        assert!(placed(Some((5, true)), None) && !placed(Some((5, false)), None));
        assert!(!placed(Some((5, true)), Some((Some(5), false))));
        assert!(placed(Some((5, false)), Some((Some(5), true))));
        assert!(placed(Some((6, true)), Some((Some(5), false))));
    }
}
