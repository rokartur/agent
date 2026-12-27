//! The MCP servers of this device and of the project, and those other agents have set up.

use std::rc::Rc;

use ade_host::shell::AppHandle;
use ade_host::tool_settings::mcp_switches::provider_mcp_switches;
use ade_host::tool_settings::{
    FoundServer, McpScope, McpServerRow, McpTransport, ToolSettingsView, tool_settings_mcp_approve, tool_settings_mcp_remove, tool_settings_mcp_set_enabled, tool_settings_mcp_sign_out,
};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Role, SharedString, Window, div, px};
use serde::Deserialize;

use super::layout::{Confirm, Row, about, controls, facts, group, iconed, note, prose, section, small, state_badge, target};
use super::mcp_dialog::{self, Mode};
use super::model::{Original, ServerDraft, scope_label, server_state, signs_in, waits};
use super::page::Tools;
use crate::host;
use crate::look::{fade, look, mono_family, radius, text};
use crate::query;
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::providers::mcp_sign_in;
use crate::ui::providers::parts::read;
use crate::ui::settings::folder_name;
use crate::ui::settings::layout::{Work, follow};
use crate::ui::settings::policy::managed_by;

/// The file of `scope` as the host named it.
pub fn path_of(view: &ToolSettingsView, scope: McpScope) -> String {
    view.mcp.files.iter().find(|file| file.scope == scope).map_or_else(|| scope_label(scope).to_string(), |file| file.path.clone())
}

pub fn sections(tools: &Tools, view: &Rc<ToolSettingsView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let (global, local): (Vec<&McpServerRow>, Vec<&McpServerRow>) = view.mcp.servers.iter().partition(|row| row.scope == McpScope::Global);
    let mut rows = Vec::new();
    if global.is_empty() {
        rows.push(note("No MCP servers yet. Add one, or bring one over from another agent below.", false, window, cx).into_any_element());
    }
    for row in global {
        rows.push(server(tools, view, row, window, cx));
    }
    rows.extend(view.mcp.errors.iter().map(|error| note(error.clone(), true, window, cx).into_any_element()));
    let words = format!("Every session on this device gets these, from `{}`.", path_of(view, McpScope::Global));
    let add = add(tools, "add", "Add server", McpScope::Global);
    let rows = group(rows, cx);
    let mut parts = vec![section("tools-mcp", "MCP servers", cx).description(about(prose(words), cx)).action(add).child(rows).into_any_element()];
    if tools.project.is_some() {
        parts.push(of_project(tools, view, local, window, cx));
    }
    parts.push(found(tools, &view.mcp.found, window, cx));
    parts
}

fn add(tools: &Tools, id: &'static str, label: &'static str, scope: McpScope) -> Button {
    let tools = tools.clone();
    iconed(id, "plus", label, Variant::Secondary).on_click(move |_, window, cx| mcp_dialog::open(&tools, Mode::Add { draft: ServerDraft::empty(scope), source: None }, window, cx))
}

fn of_project(tools: &Tools, view: &Rc<ToolSettingsView>, local: Vec<&McpServerRow>, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut rows = Vec::new();
    if local.is_empty() {
        rows.push(note("This project defines no servers of its own.", false, window, cx).into_any_element());
    }
    for row in local {
        rows.push(server(tools, view, row, window, cx));
    }
    let words = format!(
        "From `{}` and `{}`. A server the project's files define runs only after you approve it, and again whenever its entry changes.",
        path_of(view, McpScope::Project),
        path_of(view, McpScope::ProjectAgents)
    );
    let rows = group(rows, cx);
    section("tools-mcp-project", "This project's servers", cx).description(about(prose(words), cx)).action(add(tools, "add", "Add to project", McpScope::ProjectAgents)).child(rows).into_any_element()
}

fn server(tools: &Tools, view: &ToolSettingsView, row: &McpServerRow, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = server_state(row);
    let (signs, waiting) = (signs_in(row), waits(row));
    let kind = match row.transport {
        McpTransport::Http => "HTTP",
        McpTransport::Stdio => "Command",
        McpTransport::Unsupported => "Unsupported",
    };
    let mut place = format!("In `{}`", scope_label(row.scope));
    match row.origins.len() {
        0 | 1 => {}
        2 => place.push_str(" · also in 1 other file"),
        count => place.push_str(&format!(" · also in {} other files", count - 1)),
    }
    if row.transport == McpTransport::Http && !signs && !row.signed_in && row.error.is_none() {
        place.push_str(" · If it asks for a login, sign in from the Agent CLI's /mcp.");
    }
    let mut buttons = Vec::new();
    if let (true, Some(project)) = (waiting, &tools.project) {
        let (tools, project, row) = (tools.clone(), project.clone(), row.clone());
        buttons.push(small("review", "Review…", Variant::Primary).on_click(move |_, window, cx| approve(&tools, &project, &row, window, cx)).into_any_element());
    }
    if signs && !row.signed_in {
        buttons.push(window.with_id(SharedString::from(format!("sign in {}", row.target)), |window| mcp_sign_in(&row.name, &row.target, window, cx)));
    }
    if row.signed_in {
        let (tools, name) = (tools.clone(), row.name.clone());
        buttons.push(small("sign out", "Sign out", Variant::Ghost).on_click(move |_, window, cx| sign_out(&tools, &name, window, cx)).into_any_element());
    }
    if let (Some(project), false, false) = (&tools.project, waiting, row.disabled) {
        let (tools, project, name, on) = (tools.clone(), project.clone(), row.name.clone(), row.project_off);
        let (label, tip) = if on { ("Use here", "Let this project use it") } else { ("Off here", "Keep it off in this project alone") };
        let switch = small("here", label, Variant::Ghost).tooltip(tip).on_click(move |_, _, cx| {
            let (project, name) = (project.clone(), name.clone());
            tools.run("Switching the server for this project", move |_| tool_settings_mcp_set_enabled(Some(project), name, on, true), cx);
        });
        buttons.push(switch.into_any_element());
    }
    if row.error.is_none() {
        let (tools, row) = (tools.clone(), row.clone());
        let edit = small("edit", "Edit", Variant::Ghost).on_click(move |_, window, cx| {
            let original = Original { scope: row.scope, name: row.name.clone(), spec: row.spec.clone() };
            mcp_dialog::open(&tools, Mode::Edit(original), window, cx);
        });
        buttons.push(edit.into_any_element());
    }
    let (of, name, scope, path) = (tools.clone(), row.name.clone(), row.scope, path_of(view, row.scope));
    buttons.push(small("remove", "Remove", Variant::Ghost).on_click(move |_, window, cx| remove(&of, scope, &name, &path, window, cx)).into_any_element());
    let (of, name) = (tools.clone(), row.name.clone());
    let switch = Switch::new("on", !row.disabled).name(format!("{} on for every project", row.name)).disabled(row.error.is_some()).on_change(move |on, _, cx| {
        let (project, name) = (of.project.clone(), name.clone());
        let what = if on { "Turning the server on" } else { "Turning the server off" };
        of.run(what, move |_| tool_settings_mcp_set_enabled(project, name, on, false), cx);
    });
    buttons.push(switch.into_any_element());
    Row::new(SharedString::from(format!("server {}", row.name)), row.name.clone())
        .label(format!("MCP server {}", row.name))
        .badge(Some(state_badge("state", state.label, state.tone)))
        .badge(Some(state_badge("kind", kind, Tone::Neutral)))
        .description(state.detail)
        .status(Some(facts([target("target", row.target.clone(), cx).into_any_element(), div().child(prose(place)).into_any_element()])))
        .control(controls(buttons))
        .into_any_element()
}

fn remove(tools: &Tools, scope: McpScope, name: &str, path: &str, window: &mut Window, cx: &mut App) {
    let ask = Confirm {
        title: format!("Remove {name}?").into(),
        description: Some(format!("Its entry is deleted from {path}. Running sessions keep it until they reload.").into()),
        label: "Remove".into(),
        danger: true,
        more: None,
    };
    let (tools, name) = (tools.clone(), name.to_string());
    let act = move |_: &mut Window, cx: &mut App| {
        let (project, name) = (tools.project.clone(), name.clone());
        tools.act("Removing the server", move |_| tool_settings_mcp_remove(project, scope, name), |_, _| {}, cx)
    };
    ask.open(act, window, cx);
}

fn sign_out(tools: &Tools, name: &str, window: &mut Window, cx: &mut App) {
    let ask = Confirm {
        title: format!("Sign out of {name}?").into(),
        description: Some("The stored login is deleted from ~/.agents/mcp-auth.json on this device. Nothing is sent to the server. Sign in again from the Agent CLI's /mcp.".into()),
        label: "Sign out".into(),
        danger: true,
        more: None,
    };
    let (tools, name) = (tools.clone(), name.to_string());
    let act = move |_: &mut Window, cx: &mut App| {
        let (project, name) = (tools.project.clone(), name.clone());
        tools.act("Signing out", move |_| tool_settings_mcp_sign_out(project, name), |_, _| {}, cx)
    };
    ask.open(act, window, cx);
}

fn approve(tools: &Tools, project: &str, row: &McpServerRow, window: &mut Window, cx: &mut App) {
    let Some(approval) = row.approval.clone() else { return };
    let entry: SharedString = approval.entry.into();
    let more = move |_: &mut Window, cx: &mut App| {
        let ground = fade(look(cx).foreground, 0.04);
        let lines = div().flex().flex_col().children(entry.lines().map(|line| div().child(SharedString::from(line.to_string()))));
        let code = text(div(), 400, 12., 18.).font_family(mono_family(cx)).whitespace_nowrap().px(px(10.)).py(px(8.)).child(lines);
        let scroll = ScrollArea::plain("entry", ScrollbarAxis::Both).name("The entry to approve").focusable().max_h(px(256.)).mt(px(8.)).rounded(radius::MD).bg(ground);
        scroll.child(code).into_any_element()
    };
    let ask = Confirm {
        title: format!("Approve {}?", row.name).into(),
        description: Some("Sessions in this project will run exactly this entry. If the project's files change it, it waits for your approval again.".into()),
        label: "Approve".into(),
        danger: false,
        more: Some(Box::new(more)),
    };
    let (tools, project, name, key) = (tools.clone(), project.to_string(), row.name.clone(), approval.key);
    let act = move |_: &mut Window, cx: &mut App| {
        let (project, name, key) = (project.clone(), name.clone(), key.clone());
        tools.act("Approving the server", move |_| tool_settings_mcp_approve(project, name, key), |_, _| {}, cx)
    };
    ask.open(act, window, cx);
}

const SWITCHES: &str = "provider-mcp-switches";

/// The servers of Claude Code and Codex turned off by name for new sessions.
#[derive(Clone, Default, Deserialize)]
struct Switches {
    disabled: Vec<String>,
    locked: bool,
}

fn switches(app: AppHandle, change: Option<(String, bool)>) -> Result<Switches, String> {
    let (name, disabled) = change.unzip();
    read(provider_mcp_switches(app.state(), name, disabled)?)
}

/// Whether the switches reach the agents that have the server.
fn supported(server: &FoundServer) -> bool {
    server.agents.iter().any(|agent| agent == "Claude" || agent == "Codex")
}

fn found(tools: &Tools, servers: &[FoundServer], window: &mut Window, cx: &mut App) -> AnyElement {
    let held = query::blocking(SWITCHES, |app| switches(app, None), cx);
    follow(&held, window, cx);
    let work = Work::of("mcp switches", window, cx);
    let rules = held.data(cx).cloned();
    let error = held.error(cx).cloned().or_else(|| Some(work.read(cx).error.clone()).filter(|error| !error.is_empty()));
    let off = rules.as_ref().is_none_or(|rules| rules.locked) || work.read(cx).busy;
    let disabled = rules.as_ref().map(|rules| rules.disabled.clone()).unwrap_or_default();
    let known = rules.is_some();
    let control = |name: &str| {
        let (work, of) = (work.clone(), name.to_string());
        let switch = Switch::new("new sessions", known && !disabled.iter().any(|off| off == name)).name(format!("{name} in new Claude and Codex sessions")).disabled(off);
        let switch = switch.on_change(move |on, _, cx| {
            let of = of.clone();
            Work::run(&work, move |cx| host::blocking(move |app| switches(app, Some((of, !on))), cx), |next, cx| query::set(SWITCHES, next, cx), cx);
        });
        switch.into_any_element()
    };
    let missing: Vec<&String> = disabled.iter().filter(|name| !servers.iter().any(|server| server.name == **name && supported(server))).collect();
    let mut rows = Vec::new();
    if !missing.is_empty() || servers.iter().any(supported) {
        let words = "Switches apply by name to agent-defined servers in new Claude Code and Codex sessions on this device. They do not change the original files or enable servers disabled there.";
        rows.push(note(words, false, window, cx).into_any_element());
    }
    if rules.is_some_and(|rules| rules.locked)
        && let Some(by) = managed_by(window, cx)
    {
        rows.push(note(by, false, window, cx).into_any_element());
    }
    rows.extend(error.map(|error| div().id("error").role(Role::Alert).aria_label(error.clone()).child(error).into_any_element()));
    for name in missing {
        let row = Row::new(SharedString::from(format!("disabled {name}")), name.clone()).label(format!("Disabled server {name}"));
        rows.push(row.description("Disabled on this device. No matching configuration was found.").control(control(name)).into_any_element());
    }
    if servers.is_empty() {
        rows.push(note("None of those agents has MCP servers set up here.", false, window, cx).into_any_element());
    }
    for server in servers {
        let mut words = server.agents.join(", ");
        if let Some(project) = &server.project {
            words.push_str(&format!(" · project {}", folder_name(project)));
        }
        if let Some(why) = &server.unsupported {
            words.push_str(&format!(" · {why}"));
        }
        let listed = |label: &str, names: &[String]| (!names.is_empty()).then(|| div().child(format!("{label}: {}", names.join(", "))).into_any_element());
        let lines = [Some(target("target", server.target.clone(), cx).into_any_element()), listed("To enter", &server.values_to_enter), listed("Not carried over", &server.dropped)];
        let bring = server.unsupported.is_none().then(|| {
            let (tools, server) = (tools.clone(), server.clone());
            let (label, variant) = if server.added { ("Add again…", Variant::Ghost) } else { ("Add…", Variant::Secondary) };
            let button = small("add", label, variant).on_click(move |_, window, cx| {
                let scope = if server.project.is_some() && tools.project.is_some() { McpScope::ProjectAgents } else { McpScope::Global };
                let mode = Mode::Add { draft: ServerDraft::from_found(&server, scope), source: Some(server.agents.join(", ")) };
                mcp_dialog::open(&tools, mode, window, cx);
            });
            button.into_any_element()
        });
        let buttons = supported(server).then(|| control(&server.name)).into_iter().chain(bring);
        let id = SharedString::from(format!("found {}\0{}\0{}", server.name, server.project.as_deref().unwrap_or_default(), server.target));
        let row = Row::new(id, server.name.clone())
            .label(format!("Found server {}", server.name))
            .badge(server.added.then(|| state_badge("added", "Added", Tone::Success)))
            .badge(server.unsupported.is_some().then(|| state_badge("unsupported", "Not supported", Tone::Danger)))
            .badge(server.disabled.then(|| state_badge("off there", "Off there", Tone::Neutral)))
            .description(words)
            .status(Some(facts(lines.into_iter().flatten())))
            .control(controls(buttons));
        rows.push(row.into_any_element());
    }
    let words = "Servers set up in Claude Code, Codex, Cursor, Kiro, Antigravity and fx on this device. Adding one copies its entry; values written into the other file are left for you to enter.";
    let rows = group(rows, cx);
    section("tools-found", "Found in your agents", cx).description(about(words, cx)).child(rows).into_any_element()
}
