//! Which skills Claude Code, Codex and OpenCode may use in new sessions, by exact name (`provider-skills.tsx`).

use std::collections::{BTreeMap, BTreeSet};

use ade_host::shell::AppHandle;
use ade_host::tool_settings::provider_skills::provider_skills;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div};
use serde::Deserialize;
use serde_json::{Value, json};

use super::layout::{Row, about, controls, group, note, section as titled, small};
use super::page::Tools;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::providers::parts::{alert, read, typed};
use crate::ui::settings::forms::Draft;
use crate::ui::settings::layout::{Work, follow};
use crate::ui::settings::policy::managed_by;
use crate::{host, query};

const KEY: &str = "provider-skills";

#[derive(Clone, Deserialize)]
struct Rules {
    environment: BTreeSet<String>,
    project: BTreeMap<String, bool>,
    locked: bool,
}

fn rules(app: AppHandle, project: Option<String>, change: Option<Value>) -> Result<Rules, String> {
    let rules = provider_skills(app.state(), project, change.map(read).transpose()?)?;
    read(serde_json::to_value(rules).map_err(|error| error.to_string())?)
}

/// `names` are the skills the search leaves.
pub fn section(tools: &Tools, names: &[String], window: &mut Window, cx: &mut App) -> AnyElement {
    if tools.scope.as_ref().is_some_and(|scope| scope.remote_host.as_ref().is_some_and(|host| !host.is_empty())) {
        return note("Manage agent skills on the host that runs this session.", false, window, cx).into_any_element();
    }
    let path = tools.project.clone();
    let key = format!("{KEY}/{}", path.as_deref().unwrap_or_default());
    let of = path.clone();
    let held = query::blocking(key.clone(), move |app| rules(app, of.clone(), None), cx);
    follow(&held, window, cx);
    let work = Work::of("provider skills", window, cx);
    let draft = Draft::of("exact skill name", "", "", window, cx);
    let search = typed(&draft, cx);
    let data = held.data(cx).cloned();
    let locked = data.as_ref().is_some_and(|data| data.locked);
    let busy = work.read(cx).busy || data.is_none() || locked;
    let supported = |command: &str| ["codex", "opencode", "claude-agent-acp"].contains(&command);

    let edit = |name: &str, here: bool, disabled: Option<bool>| {
        let (work, key, path, draft, name) = (work.clone(), key.clone(), path.clone(), draft.clone(), name.to_string());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            let (key, path, of, name) = (key.clone(), path.clone(), draft.clone(), name.clone());
            let change = json!({ "name": name, "here": here, "disabled": disabled });
            let window = window.window_handle();
            let done = move |next: Rules, cx: &mut App| {
                query::set(&key, next, cx);
                query::invalidate(KEY, cx);
                if typed(&of, cx) == name {
                    cx.defer(move |cx| drop(window.update(cx, |_, window, cx| Draft::clear(&of, window, cx))));
                }
            };
            Work::run(&work, move |cx| host::blocking(move |app| rules(app, path, Some(change)), cx), done, cx);
        }
    };

    let mut rows = Vec::new();
    if tools.scope.as_ref().is_some_and(|scope| !scope.command.first().is_some_and(|command| supported(command))) {
        rows.push(note("The current agent does not support hiding individual skills through these controls.", false, window, cx).into_any_element());
    }
    if locked && let Some(by) = managed_by(window, cx) {
        rows.push(note(by, false, window, cx).into_any_element());
    }
    rows.extend(held.error(cx).is_some().then(|| alert("Could not load agent skill access.").into_any_element()));
    let error = work.read(cx).error.clone();
    rows.extend((!error.is_empty()).then(|| div().id("refused").child(alert(error)).into_any_element()));

    let known: BTreeSet<&String> = names.iter().chain(data.iter().flat_map(|data| data.environment.iter().chain(data.project.keys()))).collect();
    let hide = small("hide", format!("Hide {}", if path.is_some() { "in project" } else { "on device" }), Variant::Primary);
    let hide = hide.disabled(busy || search.is_empty() || known.contains(&search)).on_click(edit(&search, path.is_some(), Some(true)));
    let input = Input::new(&draft.read(cx).input.clone(), "Exact skill name").labelled();
    rows.push(Row::new("exact", "Skill name").control(hide).child(input).into_any_element());
    if let Some(data) = &data {
        for name in known.into_iter().filter(|name| name.contains(&search)) {
            let global = data.environment.contains(name);
            let own = data.project.get(name).copied();
            let hidden = own.unwrap_or(global);
            let does = |hidden: bool| if hidden { "Show" } else { "Hide" };
            let mut buttons = vec![small("device", format!("{} on device", does(global)), Variant::Ghost).disabled(busy).on_click(edit(name, false, Some(!global))).into_any_element()];
            if path.is_some() {
                buttons.push(small("project", format!("{} in project", does(hidden)), Variant::Ghost).disabled(busy).on_click(edit(name, true, Some(!hidden))).into_any_element());
                buttons.extend(own.map(|_| small("default", "Use device default", Variant::Ghost).disabled(busy).on_click(edit(name, true, None)).into_any_element()));
            }
            let words = if hidden { "Hidden from supported agents" } else { "Available to supported agents" };
            let row = Row::new(SharedString::from(format!("access {name}")), name.clone()).label(format!("Agent skill {name}"));
            rows.push(row.description(words).control(controls(buttons)).into_any_element());
        }
    }
    let words = "Hide skills by exact name in new Claude Code, Codex and OpenCode sessions. A project can override the device default.";
    let rows = group(rows, cx);
    titled("tools-provider-skills", "Agent skill access", cx).description(about(words, cx)).child(rows).into_any_element()
}
