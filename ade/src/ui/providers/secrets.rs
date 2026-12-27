//! Secrets kept in 1Password: the page that connects it, and the line under a secret's field that turns it into a
//! reference and checks it (`secret-provider.tsx`). Both are there only where the host offers secret providers.

use ade_host::secret_provider::secret_provider;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Toggled, Window, div, px, rgb};
use serde::Deserialize;
use serde_json::{Value, json};

use super::parts::{Told, alert, put, quiet, read, small, status, title};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::{Work, anchor, follow, press};
use crate::ui::settings::policy;

const KEY: &str = "secret-provider";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Settings {
    enabled: bool,
    locked: bool,
    mode: String,
}

fn settings(cx: &mut App) -> Held<Settings> {
    query::query(KEY, |app| async move { read(secret_provider(app, json!({"action": "read"})).await?) }, cx)
}

/// Whether the settings have the page at all.
pub fn offered(window: &mut Window, cx: &mut App) -> bool {
    let held = settings(cx);
    follow(&held, window, cx);
    held.data(cx).is_some_and(|settings| settings.enabled)
}

fn ask(request: Value, cx: &App) -> Task<Result<Value, String>> {
    host::call(move |app| secret_provider(app, request), cx)
}

const OPTIONS: [(&str, &str, &str); 3] = [
    ("desktop", "1Password CLI", "Unlock the desktop app and enable CLI integration."),
    ("service", "Service Account", "Set OP_SERVICE_ACCOUNT_TOKEN in the environment that starts Agent."),
    ("connect", "1Password Connect", "Set OP_CONNECT_HOST and OP_CONNECT_TOKEN in the environment that starts Agent."),
];

/// What reads a secret through the provider, or shows that it could.
const READERS: [&str; 6] = ["text-generators", "providers", "provider-status", "grok-connection", "opencode-connection", "forge-settings"];

pub fn settings_page(window: &mut Window, cx: &mut App) -> AnyElement {
    let held = settings(cx);
    follow(&held, window, cx);
    let Some(now) = held.data(cx).map(|now| (**now).clone()).filter(|now| now.enabled) else { return div().into_any_element() };
    let about = "Install the 1Password CLI on this device. All three connections use op. Agent saves the connection type and references. Keep service tokens outside Agent.";
    let body = if now.locked { policy::managed_by(window, cx).into_iter().collect() } else { connection(&now, window, cx) };
    let page = div().flex().flex_col().gap(px(12.)).child(title("1Password")).child(quiet(about, cx)).children(body);
    anchor(page, "secret-providers", window, cx).into_any_element()
}

fn connection(now: &Settings, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let first = if now.mode.is_empty() { "desktop" } else { &now.mode }.to_string();
    let chosen = window.use_keyed_state("connection", cx, |_, _| first);
    let confirm = window.use_keyed_state("remove", cx, |_, _| false);
    let told = Told::of(window, cx);
    let busy = told.read(cx).busy;
    let selected = chosen.read(cx).clone();
    let update = {
        let (told, confirm) = (told.clone(), confirm.clone());
        move |request: Value, cx: &mut App| {
            let confirm = confirm.clone();
            let kept = move |settings: Settings, cx: &mut App| {
                query::set(KEY, settings, cx);
                put(&confirm, false, cx);
                READERS.iter().for_each(|key| query::invalidate(key, cx));
            };
            let change = |cx: &mut App| {
                let asked = ask(request, cx);
                cx.background_executor().spawn(async move { read(asked.await?) })
            };
            Told::save(&told, change, kept, cx);
        }
    };
    let radios: Vec<_> = OPTIONS
        .iter()
        .map(|(id, label, about)| {
            let (chosen, confirm) = (chosen.clone(), confirm.clone());
            radio(id, label, about, selected == *id, busy, window, cx).when(!busy, |line| {
                line.on_click(move |_, _, cx| {
                    put(&chosen, id.to_string(), cx);
                    put(&confirm, false, cx);
                })
            })
        })
        .collect();
    let save = {
        let (update, mode) = (update.clone(), selected.clone());
        let label = if now.mode.is_empty() { "Add 1Password" } else { "Save connection" };
        small("save", label, Variant::Primary).disabled(busy || now.mode == selected).on_click(move |_, _, cx| update(json!({"action": "save", "mode": mode}), cx))
    };
    let remove = (!now.mode.is_empty()).then(|| {
        let confirm = confirm.clone();
        small("remove", "Remove 1Password", Variant::Ghost).disabled(busy).on_click(move |_, _, cx| put(&confirm, true, cx))
    });
    let question = confirm.read(cx).then(|| {
        let confirm = confirm.clone();
        let words = "Clear 1Password references from device agent variables, accounts, text generators, source control and issue trackers? Vault items, project overrides and existing sessions stay unchanged.";
        let go = small("clear", "Remove and clear references", Variant::Primary).disabled(busy).on_click(move |_, _, cx| update(json!({"action": "remove"}), cx));
        let back = small("cancel", "Cancel", Variant::Ghost).disabled(busy).on_click(move |_, _, cx| put(&confirm, false, cx));
        div().flex().flex_col().gap(px(8.)).child(alert(words)).child(div().flex().gap(px(4.)).child(go).child(back))
    });
    let form = div().flex().flex_col().gap(px(8.)).child(title("Connection on this device")).children(radios).child(div().flex().gap(px(8.)).child(save).children(remove)).children(question);
    let form = anchor(form, "secret-providers-add", window, cx).into_any_element();
    let active = OPTIONS.iter().find(|(id, ..)| *id == now.mode).map(|(id, label, _)| {
        window.with_id(*id, |window| {
            let draft = Draft::of("reference", "", "op://vault/item/field", window, cx);
            let (input, value) = (draft.read(cx).input.clone(), Draft::text(&draft, cx));
            let check = window.with_id(SharedString::from(value.clone()), |window| verify(&value, &now.mode, window, cx));
            div().flex().flex_col().gap(px(8.)).child(status(format!("Active connection · {label}"))).child(Input::new(&input, "1Password reference").labelled()).child(check).into_any_element()
        })
    });
    let error = Told::said(&told, String::new(), cx).and_then(Result::err).map(|error| alert(error).into_any_element());
    [Some(form), active, error].into_iter().flatten().collect()
}

/// A native radio with its label and what it means.
fn radio(id: &'static str, label: &'static str, about: &'static str, chosen: bool, disabled: bool, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let look = look(cx);
    let secondary = look.text_secondary;
    // The web's radio is the browser's own, in the browser's colors.
    let (accent, border, ground) = if look.dark { (0x99c8ff, 0x858585, 0x3b3b3b) } else { (0x0075ff, 0x767676, 0xffffff) };
    let dot = div()
        .flex_none()
        .size(px(13.))
        .rounded_full()
        .border_1()
        .border_color(rgb(if chosen { accent } else { border }))
        .bg(rgb(ground))
        .flex()
        .items_center()
        .justify_center()
        .when(chosen, |dot| dot.child(div().size(px(7.5)).rounded_full().bg(rgb(accent))));
    text(press(id, label, radius::SM, 1., window, cx), 400, 14., 20.)
        .role(Role::RadioButton)
        .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
        .w_full()
        .items_start()
        .justify_start()
        .gap(px(8.))
        .when(disabled, |line| line.opacity(0.5))
        .child(dot)
        .child(div().min_w_0().child(label).child(text(div(), 400, 12., 16.).text_color(secondary).child(about)))
}

/// Reads `value` through op once to see that it is there; nothing of the secret comes back.
fn verify(value: &str, mode: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let work = Work::of("verify", window, cx);
    let passed = window.use_keyed_state("passed", cx, |_, _| false);
    let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
    let perform = |action: &'static str| {
        let (work, passed, value) = (work.clone(), passed.clone(), value.to_string());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            put(&passed, false, cx);
            let (passed, checks) = (passed.clone(), action == "check");
            let request = if checks { json!({"action": action, "reference": value}) } else { json!({"action": action}) };
            Work::run(&work, |cx| ask(request, cx), move |_, cx| put(&passed, checks, cx), cx);
        }
    };
    let check = small("check", if busy { "Checking…" } else { "Check reference" }, Variant::Secondary).disabled(busy || !value.starts_with("op://")).on_click(perform("check"));
    let unlock = (!error.is_empty() && mode == "desktop").then(|| small("unlock", "Open 1Password to unlock", Variant::Ghost).disabled(busy).on_click(perform("unlock")));
    text(div(), 400, 12., 16.)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(check)
        .children(passed.read(cx).then(|| div().id("verified").role(Role::Status).child(tr("Reference verified", cx))))
        .children((!error.is_empty()).then(|| div().id("refused").role(Role::Alert).child(error)))
        .children(unlock)
        .into_any_element()
}

/// The line under a secret's field: turns what stands in it into a reference of 1Password and back, and checks it. None
/// where 1Password is not connected. `references` is for a field that takes nothing else.
pub fn source(input: &Entity<InputState>, disabled: bool, references: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = settings(cx);
    follow(&held, window, cx);
    let mode = held.data(cx).filter(|now| now.enabled && !now.locked && !now.mode.is_empty())?.mode.clone();
    let value = input.read(cx).value().to_string();
    let from = value.starts_with("op://");
    let label = match (from, references) {
        (false, _) => "Use 1Password",
        (true, true) => "Use Keychain",
        (true, false) => "Use value",
    };
    let field = input.clone();
    let turn = small("secret source", label, Variant::Ghost).disabled(disabled).on_click(move |_, window, cx| {
        field.update(cx, |field, cx| field.set_value(if from { "" } else { "op://" }, window, cx));
        window.refresh();
    });
    let check = (from && !disabled).then(|| window.with_id(SharedString::from(value.clone()), |window| verify(&value, &mode, window, cx)));
    Some(div().flex().flex_wrap().items_center().gap(px(8.)).pt(px(4.)).child(turn).children(check).into_any_element())
}
