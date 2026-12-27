//! What OpenCode is reached over: its CLI, a server Agent runs, or one at an address (`opencode-server.tsx`).

use ade_host::providers::TerminalCommand;
use ade_host::providers::opencode::{provider_opencode, provider_opencode_update};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Window, div, px};
use serde::Deserialize;
use serde_json::json;

use super::acp_login::OnTerminal;
use super::parts::{Told, alert, field, muted, put, read, reference, ruled, status, text_in, title};
use super::secrets;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::settings::layout::{Work, follow};
use crate::{host, query};

const KEY: &str = "opencode-connection";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Connection {
    transport: String,
    url: String,
    configured: bool,
    /// None leaves background compaction to OpenCode's own settings.
    background: Option<bool>,
}

/// What is changed beside the fields' own texts.
#[derive(Clone, Default, PartialEq)]
struct Changed {
    transport: Option<String>,
    background: Option<Option<bool>>,
    /// The kept password goes with the next save.
    cleared: bool,
}

const TRANSPORTS: [(&str, &str); 3] = [("acp", "CLI over ACP"), ("managed", "Managed local server"), ("external", "Server URL")];
const COMPACTION: [(&str, &str); 3] = [("default", "Use OpenCode settings"), ("on", "On"), ("off", "Off")];

pub fn server(locked: bool, on_update: OnTerminal, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = query::blocking(KEY, |app| read::<Connection>(provider_opencode(app.state(), app.state(), app.state(), None)?), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx).cloned() {
        return Some(alert(error).into_any_element());
    }
    let kept: Connection = (**held.data(cx)?).clone();
    let told = Told::of(window, cx);
    let install = Work::of("install", window, cx);
    let changed = window.use_keyed_state(ElementId::Name(format!("changed {}", told.read(cx).saves).into()), cx, |_, _| Changed::default());
    let confirm = window.use_keyed_state("confirm", cx, |_, _| false);
    let Changed { transport: chosen, background, cleared } = changed.read(cx).clone();
    let transport = chosen.clone().unwrap_or_else(|| kept.transport.clone());
    let first = if chosen.is_some() { "" } else { kept.url.as_str() };
    let address = field(&format!("url {transport} {}", chosen.is_some()), first, "https://opencode.example.com", &told, window, cx);
    let url = text_in(&address, cx);
    // Another address or transport is another server: its password is not this one's.
    let elsewhere = chosen.is_some() || url != kept.url;
    let configured = kept.configured && !elsewhere;
    let hint = if configured { "Configured · leave unchanged" } else { "keychain:service or op://vault/item/field" };
    let secret = field(&format!("password {transport} {configured}"), "", hint, &told, window, cx);
    let password = text_in(&secret, cx).trim().to_string();
    let background = background.unwrap_or(kept.background);
    let touched = !password.is_empty() || cleared || elsewhere;
    let dirty = touched || background != kept.background;
    let valid = password.is_empty() || reference(&password);
    let (external, over_acp) = (transport == "external", transport == "acp");
    let off = locked || told.read(cx).busy || install.read(cx).busy;

    let edit = {
        let (changed, confirm) = (changed.clone(), confirm.clone());
        move |change: &dyn Fn(&mut Changed), cx: &mut App| {
            put(&confirm, false, cx);
            changed.update(cx, |changed, cx| {
                change(changed);
                cx.notify();
            });
        }
    };
    let choose = |id: &'static str, name: &'static str, options: [(&'static str, &'static str); 3], now: &str| {
        Select::new(id, name, now.to_string()).options(options.map(|(value, label)| Choice::new(value, label))).disabled(off).w_auto().gap(px(4.)).px(px(8.))
    };
    let pick = edit.clone();
    let over = choose("transport", "OpenCode transport", TRANSPORTS, &transport).on_change(move |value, _, cx| pick(&|changed| changed.transport = Some(value.to_string()), cx));
    let mut rows = vec![div().flex().child(over).into_any_element()];
    if !over_acp {
        let input = secret.read(cx).input.clone();
        rows.push(muted("Requires Node.js 22+ and OpenCode 2.0.18+ or 1.14.19+ with limited support. Existing ACP conversations stay on the CLI until a portable restart.", cx).into_any_element());
        rows.extend(external.then(|| Input::new(&address.read(cx).input.clone(), "Server URL").labelled().disabled(off).into_any_element()));
        rows.push(Input::new(&input, "Server password reference").labelled().disabled(off).into_any_element());
        rows.extend(secrets::source(&input, off, true, window, cx));
        if configured && password.is_empty() && !cleared {
            let edit = edit.clone();
            let remove = Button::new("remove password").label("Remove password reference").disabled(off).on_click(move |_, _, cx| edit(&|changed| changed.cleared = true, cx));
            rows.push(div().flex().child(remove).into_any_element());
        }
        rows.extend((!valid).then(|| alert("Use a secret reference. Do not paste the password.").into_any_element()));
        let words = if external {
            "Only this server’s reference is used. Setting a different URL clears it. External servers manage their own compaction policy."
        } else {
            "If no reference is set, the managed server uses the local password or a generated one."
        };
        rows.push(muted(words, cx).into_any_element());
        if !external {
            let now = match background {
                None => "default",
                Some(true) => "on",
                Some(false) => "off",
            };
            let compaction = choose("background", "Background compaction", COMPACTION, now).on_change(move |value, _, cx| {
                let value = (*value != "default").then_some(*value == "on");
                edit(&|changed| changed.background = Some(value), cx);
            });
            rows.push(div().flex().child(compaction).into_any_element());
            rows.push(muted("Background compaction requires OpenCode 2.3.1 or later. Send /compact to compact now.", cx).into_any_element());
        }
    }
    let save = {
        let (told, value) = (told.clone(), json!({"transport": transport, "url": url, "background": background, "password": touched.then_some(&password)}));
        Button::new("save").label("Save connection").disabled(off || !dirty || !valid || (external && url.trim().is_empty())).on_click(move |_, _, cx| {
            let mut value = value.clone();
            // A password that stays is left out rather than sent as none.
            if value["password"].is_null() {
                value.as_object_mut().map(|value| value.remove("password"));
            }
            let change = move |cx: &mut App| host::blocking(move |app| read::<Connection>(provider_opencode(app.state(), app.state(), app.state(), Some(value))?), cx);
            let kept = |connection: Connection, cx: &mut App| {
                query::set(KEY, connection, cx);
                ["providers", "agents-on-path", "provider-status"].iter().for_each(|key| query::invalidate(key, cx));
            };
            Told::save(&told, change, kept, cx);
        })
    };
    let asking = *confirm.read(cx) && !dirty;
    let update = (!dirty && !over_acp).then(|| {
        let confirm = confirm.clone();
        Button::new("update").variant(Variant::Secondary).label(if asking { "Cancel" } else { "Update local service" }).disabled(off).on_click(move |_, _, cx| put(&confirm, !asking, cx))
    });
    rows.push(div().flex().flex_wrap().gap(px(8.)).child(save).children(update).into_any_element());
    if asking {
        let words = "Update the installed npm major version and restart the matching local service? Active service turns and terminals may stop. Remote servers are excluded.";
        rows.push(div().child(words).into_any_element());
        let work = install.clone();
        let go = Button::new("restart").label("Update and restart").disabled(off).on_click(move |_, window, cx| {
            let (confirm, on_update, handle) = (confirm.clone(), on_update.clone(), window.window_handle());
            let started = move |command: TerminalCommand, cx: &mut App| {
                put(&confirm, false, cx);
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| on_update(command, window, cx));
                });
            };
            Work::run(&work, |cx| host::blocking(|app| provider_opencode_update(app.state(), app.state(), true), cx), started, cx);
        });
        rows.push(div().flex().child(go).into_any_element());
    }
    let form = json!([transport, url, password, cleared, format!("{background:?}")]).to_string();
    let said = Told::said(&told, form, cx);
    let failure = said.clone().and_then(Result::err).or_else(|| Some(install.read(cx).error.clone()).filter(|error| !error.is_empty()));
    rows.extend((matches!(said, Some(Ok(()))) && !dirty).then(|| status("Connection saved.").into_any_element()));
    rows.extend(failure.map(|error| alert(error).into_any_element()));
    Some(ruled("OpenCode connection", 12., cx).child(title("OpenCode connection")).child(div().flex().flex_col().gap(px(12.)).children(rows)).into_any_element())
}
