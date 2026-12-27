//! Agents of the ACP Registry: the search that adds one, and the version and the executable of one that is added
//! (`provider-registry.tsx`).

use std::rc::Rc;
use std::time::Duration;

use ade_host::providers::registry::provider_acp_registry;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Window, div, px};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::parts::{Told, failed, line, long_list, put, quiet, read, small, start, status};
use crate::look::{fade, look, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::{Work, follow, press};
use crate::{host, query};

#[derive(Clone, Debug, Deserialize)]
struct Release {
    id: String,
    name: String,
    version: String,
    description: String,
    repository: String,
    license: String,
    verified: bool,
    archive: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Managed {
    version: String,
    executable: String,
    auto: bool,
}

/// What hears that the agent `id` was added.
type Added = Rc<dyn Fn(String, &mut App)>;

fn call<T: DeserializeOwned + Send + 'static>(request: Value, cx: &mut App) -> Task<Result<T, String>> {
    host::call(move |app| async move { read(provider_acp_registry(app, request).await?) }, cx)
}

/// Asks for a change that is confirmed, and reads again all that shows it.
fn change(told: &Entity<Told>, mut request: Value, done: impl FnOnce(Option<String>, &mut App) + 'static, cx: &mut App) {
    request["confirmed"] = json!(true);
    let kept = move |id: Option<String>, cx: &mut App| {
        ["providers", "provider-status", "acp-installation"].iter().for_each(|key| query::invalidate(key, cx));
        done(id, cx);
    };
    Told::save(told, |cx| call(request, cx), kept, cx);
}

/// What installing `entry` means, with its executable; `current` is what is installed now.
fn install(entry: &Release, current: Option<&Managed>, added: Added, window: &mut Window, cx: &mut App) -> AnyElement {
    let told = Told::of(window, cx);
    let draft = Draft::of("executable", current.map(|now| now.executable.as_str()).unwrap_or_default(), "", window, cx);
    let first = current.is_some_and(|now| now.auto);
    let auto = window.use_keyed_state("auto", cx, |_, _| first);
    let (on, executable, busy) = (*auto.read(cx), Draft::text(&draft, cx).trim().to_string(), told.read(cx).busy);
    let own = !executable.is_empty();
    let or = |text: &str, none: &'static str| if text.is_empty() { none.to_string() } else { text.to_string() };
    let source = format!(
        "Third-party code runs with your account permissions. Review the source and license before installing. {} · {}",
        or(&entry.license, "License not listed"),
        or(&entry.repository, "Repository not listed")
    );
    let archive = if entry.verified {
        text(div(), 400, 12., 16.).child(format!("Download with SHA-256 verification · {}", entry.archive.as_deref().unwrap_or_default()))
    } else {
        div().child("No verified binary for this system. Choose your own executable.")
    };
    let updates = (!own && entry.verified).then(|| {
        let words = "Install verified updates when refreshing provider status";
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(div().min_w_0().child(words))
            .child(Switch::new("auto", on).name("Automatic ACP updates").on_change(move |on, _, cx| put(&auto, on, cx)))
    });
    let said = Told::said(&told, executable.clone(), cx).and_then(Result::err).map(|error| failed(error, cx));
    let label = match (busy, own, current.is_some()) {
        (true, ..) => "Saving…",
        (_, true, _) => "Use this executable",
        (.., true) => "Apply version and settings",
        _ => "Install and add provider",
    };
    let request = json!({"action": "install", "id": entry.id, "version": entry.version, "auto": on, "executable": executable});
    let go = Button::new("install").label(label).disabled(busy || (!entry.verified && !own)).on_click(move |_, _, cx| {
        let added = added.clone();
        change(&told, request.clone(), move |id, cx| id.into_iter().for_each(|id| added(id, cx)), cx);
    });
    text(div(), 400, 14., 20.)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(text(div(), 700, 14., 20.).child(format!("{} · {}", entry.name, entry.version)))
        .child(div().child(entry.description.clone()))
        .child(quiet(source, cx))
        .child(archive)
        .child(Input::new(&draft.read(cx).input.clone(), "Executable override").labelled().description("Full path to your existing ACP executable. Agent never removes this file."))
        .children(updates)
        .children(said)
        .child(go)
        .into_any_element()
}

/// The search among the registry's agents, and then the one that was chosen.
pub fn search(added: Added, window: &mut Window, cx: &mut App) -> AnyElement {
    let chosen = window.use_keyed_state("chosen", cx, |_, _| None::<Release>);
    if let Some(entry) = chosen.read(cx).clone() {
        let back = Button::new("back").variant(Variant::Ghost).label("Back to results").on_click(move |_, _, cx| put(&chosen, None, cx));
        let form = window.with_id(SharedString::from(entry.id.clone()), |window| install(&entry, None, added, window, cx));
        return div().flex().flex_col().gap(px(12.)).child(back).child(form).into_any_element();
    }
    let held = query::query("acp-registry", |app| async move { read::<Vec<Release>>(provider_acp_registry(app, json!({"action": "search", "query": ""})).await?) }, cx).fresh_for(Duration::from_secs(60), cx);
    follow(&held, window, cx);
    let term = Draft::of("term", "", "", window, cx);
    let wanted = Draft::text(&term, cx).trim().to_lowercase();
    let found = |entry: &&Release| format!("{} {} {}", entry.id, entry.description, entry.name).to_lowercase().contains(&wanted);
    let rows: Option<Vec<Release>> = held.data(cx).map(|rows| rows.iter().filter(found).cloned().collect());
    let error = held.error(cx).cloned();
    let says = match (&rows, &error) {
        (None, None) => Some("Loading registry…"),
        (Some(rows), _) if rows.is_empty() => Some("No matching agents."),
        _ => None,
    };
    let retry = error.is_some().then(|| {
        let held = held.clone();
        Button::new("retry").variant(Variant::Secondary).label("Retry").on_click(move |_, _, cx| held.update(cx, |held, cx| held.refetch(cx)))
    });
    // Another search starts at the top: its list is another one.
    let list = window.with_id(SharedString::from(wanted.clone()), |window| {
        let rows = rows.unwrap_or_default();
        long_list("results", Role::List, rows.len(), 58., 288., |at, window, cx| result(at, &rows[at], &chosen, window, cx), window, cx).name("Registry agents")
    });
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(Input::new(&term.read(cx).input.clone(), "Search registry agents").labelled())
        .children(error.map(|error| failed(error, cx)))
        .children(retry)
        .children(says.map(status))
        .child(list)
        .into_any_element()
}

fn result(at: usize, entry: &Release, chosen: &Entity<Option<Release>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let name = format!("{} · {}", entry.name, entry.version);
    let about = format!("{} · {}", if entry.verified { "Verified download" } else { "Local executable required" }, entry.description);
    let (border, hover, quiet) = (fade(look(cx).border, 0.4), fade(look(cx).foreground, 0.05), look(cx).text_secondary);
    let (chosen, entry) = (chosen.clone(), entry.clone());
    text(press(("result", at), name.clone(), px(0.), -1., window, cx), 400, 14., 20.)
        .flex()
        .flex_col()
        .items_start()
        .justify_center()
        .gap(px(4.))
        .size_full()
        .px(px(8.))
        .border_b_1()
        .border_color(border)
        .hover(|row| row.bg(hover))
        .child(div().w_full().truncate().child(name))
        .child(text(div(), 400, 12., 16.).w_full().truncate().text_color(quiet).child(about))
        .on_click(move |_, _, cx| put(&chosen, Some(entry.clone()), cx))
        .into_any_element()
}

/// The version of the registry's agent `id`, with its executable and the way to remove it.
pub fn installation(id: &str, locked: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = id.to_string();
    let held = query::query(
        format!("acp-installation/{id}"),
        move |app| {
            let request = json!({"action": "status", "id": of});
            async move { read::<Option<Managed>>(provider_acp_registry(app, request).await?) }
        },
        cx,
    );
    follow(&held, window, cx);
    let now = held.data(cx).and_then(|now| (**now).clone());
    let update = Work::of("update", window, cx);
    let found = window.use_keyed_state("found", cx, |_, _| None::<Release>);
    let removing = window.use_keyed_state("removing", cx, |_, _| false);
    let told = Told::of(window, cx);
    let (off, asked, looking) = (locked || told.read(cx).busy, *removing.read(cx), update.read(cx).busy);
    let problem = held.error(cx).cloned().or_else(|| Some(update.read(cx).error.clone()).filter(|error| !error.is_empty())).or_else(|| Told::said(&told, String::new(), cx).and_then(Result::err));
    let body = match (found.read(cx).clone(), &now) {
        (Some(entry), Some(current)) => {
            let found = found.clone();
            window.with_id("install", |window| install(&entry, Some(current), Rc::new(move |_, cx| put(&found, None, cx)), window, cx))
        }
        _ => {
            let (found, id) = (found.clone(), id.to_string());
            let check = Button::new("check").variant(Variant::Secondary).label("Check version and executable").disabled(off || looking).on_click(move |_, _, cx| {
                let (found, id) = (found.clone(), id.clone());
                let ask = |cx: &mut App| {
                    let list = call::<Vec<Release>>(json!({"action": "search", "query": id}), cx);
                    cx.spawn(async move |_| list.await?.into_iter().find(|entry| entry.id == id).ok_or("This agent is no longer listed.".to_string()))
                };
                Work::run(&update, ask, move |entry, cx| put(&found, Some(entry), cx), cx);
            });
            check.into_any_element()
        }
    };
    let uninstall = {
        let (told, removing, request) = (told.clone(), removing.clone(), json!({"action": "remove", "id": id}));
        Button::new("uninstall")
            .variant(Variant::Danger)
            .label(if asked { "Confirm uninstall" } else { "Uninstall" })
            .disabled(off)
            .on_click(move |_, _, cx| if asked { change(&told, request.clone(), |_, _| {}, cx) } else { put(&removing, true, cx) })
    };
    let cancel = asked.then(|| Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(off).on_click(move |_, _, cx| put(&removing, false, cx)));
    let name = format!("ACP Registry · {id} · {}", now.as_ref().map(|now| now.version.as_str()).unwrap_or_default());
    let runs = now.map(|now| match (now.executable, now.auto) {
        (own, _) if !own.is_empty() => own,
        (_, true) => "Automatic updates enabled".into(),
        _ => "Manual updates".into(),
    });
    text(div(), 400, 14., 20.)
        .id("installation")
        .role(Role::Group)
        .aria_label(name.clone())
        .flex()
        .flex_col()
        .child(div().child(name))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .py(px(12.))
                .children(runs.map(|runs| div().child(runs)))
                .children(problem.map(|error| failed(error, cx)))
                .child(body)
                .children(asked.then(|| div().child("Remove this provider and its managed executables? Your chat history and local executable will remain.")))
                .child(div().flex().gap(px(8.)).child(uninstall).children(cancel)),
        )
        .into_any_element()
}
