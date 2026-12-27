//! Settings → Labs: what is still being built. The Beta rows wait behind a warning this device accepts once; a link to
//! a row behind it is kept and shown after "I understand". Workflows stays in front of it, since its switch was here
//! before the warning.
//! Adapted from T3 Code, apps/web/src/components/settings/LabsSettingsPanel.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use ade_host::providers::profile::provider_background_compaction;
use ade_host::tool_settings::gateway::mcp_gateway;
use ade_host::worktrees::fast_worktree_checkout;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Task, Window, div, px};
use serde_json::{Value, json};

use super::device::{Toggle, toggle};
use super::layout::{Group, Row, Section, anchor, block, note, problem};
use super::{Place, others, sidebar};
use crate::i18n::tr;
use crate::look::elements::Asks;
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::switch::Switch;
use crate::{host, prefs};

/// What stands above the rows that wait behind the warning.
pub(super) const ABOVE: [&str; 2] = ["workflows", "agent-rtk"];

pub(super) fn rows(place: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let workflows = others::workflow_labs(place, window, cx);
    let workflows = Section::new(tr("Workflows", cx)).id("workflows").child(Group::new().child(block().child(workflows)));
    let accepted = prefs::get(cx).labs_warning_accepted;
    let content = Section::new(tr("Beta", cx)).id("beta").child(Group::new().children(beta(window, cx)));
    // The rows behind the warning fade and blur, take no input and are not told to a screen reader.
    let content = div().id("rows").data("class", "settings-labs-content").when(!accepted, |content| content.data("inert", "").opacity(0.4)).child(content);
    let shield = (!accepted).then(|| div().id("shield").absolute().inset(px(-12.)).occlude().backdrop_blur(px(4.), 1.));
    let warning = (!accepted).then(|| div().absolute().inset_0().flex().items_start().justify_center().px(px(16.)).py(px(24.)).child(warning(place.clone(), window, cx)));
    let beta = div().relative().flex().flex_col().child(content).children(shield).children(warning);
    vec![workflows.into_any_element(), others::agent_defaults("labs", false, place, window, cx), beta.into_any_element()]
}

fn beta(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let own = sidebar::labs(cx);
    let own = sidebar::listed(own, cx);
    let mut rows = vec![anchor(own, "sidebar-labs", window, cx).into_any_element(), fast_checkout(window, cx)];
    rows.extend(compaction(window, cx));
    rows.extend(gateway(window, cx));
    let own = [
        Toggle {
            id: "proactive-panels",
            title: "Open the Subagents panel automatically",
            description: "Show the timeline when a subagent starts in the current chat.",
            name: None,
            reset: None,
            on: |prefs| &mut prefs.proactive_panels_enabled,
        },
        Toggle {
            id: "broadcast-mode",
            title: "Broadcast mode",
            description: "Hide detected emails, IP addresses and API keys on screen. Some details may still be visible. Sent and copied text stays unchanged.",
            name: None,
            reset: None,
            on: |prefs| &mut prefs.broadcast_mode,
        },
        Toggle {
            id: "thread-popout-windows",
            title: "Thread pop-out windows",
            description: "Open a thread in its own window, from its title or right-click menu.",
            name: None,
            reset: None,
            on: |prefs| &mut prefs.thread_popout_windows_enabled,
        },
    ];
    rows.extend(own.into_iter().map(|row| toggle(row, false, window, cx)));
    rows
}

fn warning(place: Place, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let (muted, mark) = (look.text_muted, look.warning);
    let focus = window.use_keyed_state("understand focus", cx, |window, cx| {
        let focus = cx.focus_handle();
        // The warning is the page until it is answered.
        focus.focus(window, cx);
        focus
    });
    let focus = focus.read(cx).clone();
    let shadow = crate::look::floating();
    let line = |words: &str, cx: &App| text(div(), 400, 14., 21.).text_color(muted).child(tr(words, cx));
    let first = "Everything in Labs is still being built. Features here can change, break, or go away in any update, and some act on your threads and machines.";
    let leave = Button::new("leave").variant(Variant::Secondary).label(tr("Go back", cx)).on_click(move |_, window, cx| place.open(super::sections::GENERAL, window, cx));
    let accept = Button::new("accept").label(tr("I understand", cx)).track_focus(&focus).on_click(|_, _, cx| prefs::change(cx, |prefs| prefs.labs_warning_accepted = true));
    div()
        .id("labs warning")
        .role(Role::Dialog)
        .aria_label(tr("Labs features are not stable", cx))
        .child(Asks)
        .occlude()
        .flex()
        .w_full()
        .max_w(px(448.))
        .flex_col()
        .gap(px(12.))
        .rounded(px(16.))
        .border_1()
        .border_color(crate::look::look(cx).border)
        .bg(crate::look::look(cx).surface_raised)
        .p(px(24.))
        .shadow(shadow)
        .child(div().flex().size(px(40.)).items_center().justify_center().rounded(radius::XL).bg(fade(mark, 0.14)).text_color(mark).child(icon("flask-conical", 20.)))
        .child(text(div(), 600, 16., 24.).child(tr("Labs features are not stable", cx)))
        .child(div().child(line(first, cx)).child(line("Turn on only what you want to try. You can turn any of them off here later.", cx)))
        .child(div().flex().flex_wrap().justify_end().gap(px(8.)).pt(px(8.)).child(leave).child(accept))
        .into_any_element()
}

/// A setting the host reads and writes with one command that answers how it is now.
struct Switched {
    now: Option<Value>,
    error: SharedString,
    busy: bool,
}

type Ask = fn(Option<Value>, &App) -> Task<Result<Value, String>>;

fn ask(switched: &Entity<Switched>, change: Option<Value>, ask: Ask, cx: &mut App) {
    let answer = ask(change, cx);
    switched.update(cx, |switched, cx| {
        (switched.busy, switched.error) = (true, SharedString::default());
        cx.notify();
        cx.spawn(async move |switched, cx| {
            let answer = answer.await;
            let _ = switched.update(cx, |switched, cx| {
                switched.busy = false;
                match answer {
                    Ok(now) => switched.now = Some(now),
                    Err(error) => switched.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    });
}

fn switched(id: &'static str, command: Ask, window: &mut Window, cx: &mut App) -> Entity<Switched> {
    window.use_keyed_state(id, cx, |_, cx| {
        let entity = cx.entity();
        cx.defer(move |cx| ask(&entity, None, command, cx));
        Switched { now: None, error: SharedString::default(), busy: false }
    })
}

impl Switched {
    fn flag(&self, key: &str) -> bool {
        self.now.as_ref().is_some_and(|now| now[key] == true)
    }

    fn fixed(&self) -> bool {
        self.now.is_none() || self.flag("locked") || self.busy
    }
}

fn checkout(change: Option<Value>, cx: &App) -> Task<Result<Value, String>> {
    host::call(move |app| fast_worktree_checkout(app, change.and_then(|change| change.as_bool())), cx)
}

fn fast_checkout(window: &mut Window, cx: &mut App) -> AnyElement {
    // Only macOS has what it needs; elsewhere the row says so with a switch that stays off.
    let state = if cfg!(target_os = "macos") {
        switched("fast checkout", checkout, window, cx)
    } else {
        window.use_keyed_state("fast checkout", cx, |_, _| Switched { now: None, error: SharedString::default(), busy: false })
    };
    let title = tr("Fast worktree checkout", cx);
    let words = "On macOS with Git 2.42 or later, reuse an APFS copy of committed files. Sparse checkouts, filters and other volumes use regular Git. Turning this off clears cached files.";
    let now = state.read(cx);
    // On the web the error stands in the same line, right behind the words.
    let words = format!("{}{}", tr(words, cx), now.error);
    let (on, fixed, managed) = (now.flag("enabled"), now.fixed(), now.flag("locked"));
    let switch = Switch::new("switch", on).name(title.clone()).disabled(fixed).on_change(move |on, _, cx| ask(&state, Some(on.into()), checkout, cx));
    Row::new(title).id("fast-worktree-checkout").managed(managed).description(words).control(switch).into_any_element()
}

fn background(change: Option<Value>, cx: &App) -> Task<Result<Value, String>> {
    host::blocking(move |app| provider_background_compaction(app.state(), change.and_then(|change| change.as_bool())), cx)
}

fn compaction(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let state = switched("background compaction", background, window, cx);
    let title = tr("Background compaction", cx);
    let words = "Allow Claude to prepare a summary before the context fills up. This uses tokens even when the summary is unused. Applies on reconnect unless idle compaction is off or Claude settings disable summaries.";
    let now = state.read(cx);
    let (on, fixed, managed, error) = (now.flag("enabled"), now.fixed(), now.flag("locked"), now.error.clone());
    let switch = Switch::new("switch", on).name(title.clone()).disabled(fixed).on_change(move |on, _, cx| ask(&state, Some(on.into()), background, cx));
    let row = Row::new(title).id("background-compaction-beta").managed(managed).description(tr(words, cx)).control(switch);
    std::iter::once(row.into_any_element()).chain((!error.is_empty()).then(|| problem(error, cx).into_any_element())).collect()
}

fn shared(change: Option<Value>, cx: &App) -> Task<Result<Value, String>> {
    host::blocking(move |app| mcp_gateway(app.state(), change), cx)
}

fn gateway(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let state = switched("mcp gateway", shared, window, cx);
    let words = "Let new local agents in trusted projects use selected tools through Agent CLI. Sign in under Tools, then choose the servers below. Restart an existing agent to add tools. Turning this off keeps your choices and blocks further calls.";
    let now = state.read(cx);
    let (on, fixed, managed, error) = (now.flag("enabled"), now.fixed(), now.flag("locked"), now.error.clone());
    let servers = now.now.as_ref().and_then(|now| now["servers"].as_array().cloned()).unwrap_or_default();
    let turn = state.clone();
    let switch = Switch::new("switch", on).name("MCP gateway").disabled(fixed).on_change(move |on, _, cx| ask(&turn, Some(json!({"enabled": on})), shared, cx));
    let mut rows = vec![Row::new("MCP gateway").id("mcp-gateway-beta").managed(managed).description(words).control(switch).into_any_element()];
    if on && servers.is_empty() {
        rows.push(note("No signed-in global HTTP servers without custom headers are available.", window, cx).py(px(12.)).into_any_element());
    }
    for server in servers.iter().filter(|_| on) {
        let text = |key: &str| server[key].as_str().unwrap_or_default().to_string();
        let (name, url, state) = (text("name"), text("url"), state.clone());
        let row = Row::new(name.clone()).id(format!("mcp-gateway-server-{name}")).description(url.clone());
        let switch = Switch::new("switch", server["shared"] == true).name(format!("Share {name} through the MCP gateway")).disabled(fixed);
        rows.push(row.control(switch.on_change(move |on, _, cx| ask(&state, Some(json!({"name": name, "url": url, "enabled": on})), shared, cx))).into_any_element());
    }
    rows.extend((!error.is_empty()).then(|| problem(error, cx).into_any_element()));
    rows
}
