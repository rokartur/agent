//! How a local ACP agent signs in: the ways it names itself, with its keys given as references and its browser page
//! opened only once the user agrees (`provider-acp-login.tsx`).

use std::collections::BTreeMap;
use std::rc::Rc;

use ade_host::providers::TerminalCommand;
use ade_host::providers::acp_login::provider_acp_login;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, px};
use serde::Deserialize;
use serde_json::{Value, json};

use super::parts::{Told, failed, field, put, read, reference, ruled, small, start, status, text_in};
use super::secrets;
use crate::host;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::settings::forms::Act;
use crate::ui::settings::layout::Work;

pub type OnTerminal = Rc<dyn Fn(TerminalCommand, &mut Window, &mut App)>;

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Method {
    id: String,
    name: Option<String>,
    /// `agent` opens the browser, `env_var` takes keys, `terminal` runs the agent's own command.
    kind: String,
    #[serde(default)]
    vars: Vec<String>,
    #[serde(default)]
    configured: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Consent {
    provider: String,
    origin: String,
    token: String,
}

/// The command the host answered with inside a value.
pub(super) fn command_of(answer: Value) -> Option<TerminalCommand> {
    #[derive(Deserialize)]
    struct Command {
        command: Vec<String>,
        title: String,
        hint: String,
    }
    serde_json::from_value(answer).ok().map(|Command { command, title, hint }| TerminalCommand { command, title, hint })
}

/// The page the agent asked to open, waiting for an answer.
struct Asked {
    consent: Option<Consent>,
    _asks: Subscription,
}

/// Whether what is typed for `method` can be saved: a reference for each variable, or nothing for one that has one.
fn valid(method: &Method, keys: &BTreeMap<String, String>, locked: bool) -> bool {
    let given = |name: &String| match keys.get(name).map(|key| key.trim()).unwrap_or_default() {
        "" => method.configured.contains(name),
        key => reference(key),
    };
    method.kind != "env_var" || (!locked && !method.vars.is_empty() && method.vars.iter().all(given))
}

pub fn login(id: &str, locked: bool, on_terminal: OnTerminal, refresh: Act, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = id.to_string();
    let asked = window.use_keyed_state("consent", cx, move |_, cx: &mut Context<Asked>| {
        let _asks = host::on("acp-login-consent", cx, move |asked: &mut Asked, consent: Consent, cx| {
            if consent.provider == of {
                asked.consent = Some(consent);
                cx.notify();
            }
        });
        Asked { consent: None, _asks }
    });
    let finding = Work::of("finding", window, cx);
    let methods = window.use_keyed_state("methods", cx, |_, _| None::<Vec<Method>>);
    let chosen = window.use_keyed_state("chosen", cx, |_, _| None::<Method>);
    let told = Told::of(window, cx);
    let answering = Work::of("answering", window, cx);
    let (searching, signing) = (finding.read(cx).busy, told.read(cx).busy);
    let find = {
        let (id, finding, methods, chosen) = (id.to_string(), finding.clone(), methods.clone(), chosen.clone());
        small("find", "Find sign-in methods", Variant::Secondary).disabled(searching || signing).on_click(move |_, window, cx| {
            put(&chosen, None, cx);
            let (id, caller, methods) = (id.clone(), host::caller(window, cx), methods.clone());
            let ask = move |_| async move { read(provider_acp_login(caller, id, json!({"action": "discover"})).await?) };
            Work::run(&finding, |cx| host::call(ask, cx), move |found: Vec<Method>, cx| put(&methods, Some(found), cx), cx);
        })
    };
    let found = methods.read(cx).clone();
    let now = chosen.read(cx).clone();
    let none = found.as_ref().is_some_and(Vec::is_empty).then(|| div().child("No ACP sign-in methods were advertised. Check the agent’s setup instructions."));
    let ways: Vec<_> = found
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(at, method)| {
            let kind = match method.kind.as_str() {
                "terminal" => "Terminal",
                "env_var" => "API key",
                _ => "Browser",
            };
            let label = format!("{} · {kind}", method.name.as_deref().filter(|name| !name.is_empty()).unwrap_or(&method.id));
            let chosen = chosen.clone();
            start(small(("method", at), label, Variant::Secondary).disabled(signing).on_click(move |_, _, cx| put(&chosen, Some(method.clone()), cx)))
        })
        .collect();
    let form = now.filter(|_| !signing).map(|method| {
        let form_id = SharedString::from(method.id.clone());
        window.with_id(form_id, |window| form(id, method, locked, &told, &chosen, &asked, on_terminal, refresh, window, cx))
    });
    let consent = asked.read(cx).consent.clone();
    let waits = (signing && consent.is_none()).then(|| status("Waiting for the ACP agent…"));
    let page = consent.map(|consent| {
        let busy = answering.read(cx).busy;
        let answer = |accept: bool| {
            let (id, token, answering, asked) = (id.to_string(), consent.token.clone(), answering.clone(), asked.clone());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                let (id, caller, asked, request) = (id.clone(), host::caller(window, cx), asked.clone(), json!({"action": "answer", "token": token, "accept": accept}));
                Work::run(&answering, |cx| host::call(move |_| provider_acp_login(caller, id, request), cx), move |_, cx| forget(&asked, cx), cx);
            }
        };
        div().child(crate::look::elements::Asks).flex().flex_col().gap(px(8.)).child(div().child(format!("Open {} in your browser to sign in?", consent.origin))).child(
            div()
                .flex()
                .gap(px(8.))
                .child(small("open", "Open browser", Variant::Primary).disabled(busy).on_click(answer(true)))
                .child(small("decline", "Decline", Variant::Secondary).disabled(busy).on_click(answer(false))),
        )
    });
    let said = Told::said(&told, chosen.read(cx).as_ref().map(|method| method.id.clone()).unwrap_or_default(), cx);
    let problems = [Some(finding.read(cx).error.clone()), said.clone().and_then(Result::err), Some(answering.read(cx).error.clone())];
    let problem = problems.into_iter().flatten().find(|error| !error.is_empty()).map(|error| failed(error, cx));
    let done = matches!(said, Some(Ok(()))).then(|| status("Request complete. Check the refreshed provider status."));
    ruled("ACP sign-in", 12., cx).child(start(find)).children(none).children(ways).children(form).children(waits).children(page).children(problem).children(done).into_any_element()
}

fn forget(asked: &Entity<Asked>, cx: &mut App) {
    asked.update(cx, |asked, cx| {
        asked.consent = None;
        cx.notify();
    });
}

#[allow(clippy::too_many_arguments)]
fn form(
    id: &str,
    method: Method,
    locked: bool,
    told: &Entity<Told>,
    chosen: &Entity<Option<Method>>,
    asked: &Entity<Asked>,
    on_terminal: OnTerminal,
    refresh: Act,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut rows = vec![div().child("Signing in stops local sessions using this command. Their history stays available.").into_any_element()];
    let mut keys = BTreeMap::new();
    if method.kind == "env_var" {
        rows.extend(method.vars.is_empty().then(|| div().child("This method needs settings in the agent’s own application.").into_any_element()));
        for name in &method.vars {
            let draft = field(name, "", "keychain:service or op://vault/item/field", told, window, cx);
            let input = draft.read(cx).input.clone();
            let words = if method.configured.contains(name) { "Configured. Leave blank to remove the reference." } else { "Enter a reference only. Keep the key in Keychain or 1Password." };
            let source = window.with_id(SharedString::from(name.clone()), |window| secrets::source(&input, locked, true, window, cx));
            rows.push(div().child(Input::new(&input, format!("{name} reference")).labelled().description(words).disabled(locked)).children(source).into_any_element());
            keys.insert(name.clone(), text_in(&draft, cx));
        }
    }
    let label = if method.kind == "env_var" { "Save key references" } else { "Continue sign-in" };
    let able = valid(&method, &keys, locked);
    let (id, told, chosen, asked) = (id.to_string(), told.clone(), chosen.clone(), asked.clone());
    let go = small("continue", label, Variant::Primary).disabled(!able).on_click(move |_, window, cx| {
        let request = json!({"action": "start", "confirmed": true, "method": method.id, "kind": method.kind, "credentials": keys});
        let (id, caller, handle) = (id.clone(), host::caller(window, cx), window.window_handle());
        let (chosen, on_terminal, refresh) = (chosen.clone(), on_terminal.clone(), refresh.clone());
        let ended = asked.clone();
        let done = move |answer: Value, cx: &mut App| {
            put(&chosen, None, cx);
            let command = command_of(answer);
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| match command {
                    Some(command) => on_terminal(command, window, cx),
                    None => refresh(window, cx),
                });
            });
        };
        let change = |cx: &mut App| {
            let signed = host::call(move |_| provider_acp_login(caller, id, request), cx);
            // However it ended, the page it asked to open is no question any more.
            cx.spawn(async move |cx| {
                let answer = signed.await;
                cx.update(|cx| forget(&ended, cx));
                answer
            })
        };
        Told::save(&told, change, done, cx);
    });
    rows.push(start(go).into_any_element());
    div().flex().flex_col().gap(px(12.)).children(rows).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_a_reference_or_one_that_is_configured_already() {
        let method: Method = serde_json::from_value(json!({"id": "key", "name": null, "kind": "env_var", "vars": ["A", "B"], "configured": ["B"]})).unwrap();
        let keys = |a: &str, b: &str| BTreeMap::from([("A".to_string(), a.to_string()), ("B".to_string(), b.to_string())]);
        assert!(valid(&method, &keys("keychain:a", ""), false) && valid(&method, &keys("op://v/i/f", "keychain:b"), false));
        assert!(!valid(&method, &keys("", ""), false) && !valid(&method, &keys("sk-plain", ""), false) && !valid(&method, &keys("keychain:a", ""), true));
        assert!(!valid(&Method { vars: Vec::new(), ..method.clone() }, &BTreeMap::new(), false));
        assert!(valid(&Method { kind: "agent".into(), ..method }, &BTreeMap::new(), true));
    }
}
