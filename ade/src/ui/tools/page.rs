//! Settings → Tools, on the Agent CLI's own files: the MCP servers sessions get, servers found in other agents'
//! configs, skills with their profiles, plugins, hooks, language servers and Code mode. The host reads and writes every
//! file; the page holds no secret it did not get typed. Contract: `plans/ade-t3-evidence/tool-settings.md`.

use std::rc::Rc;

use ade_host::ipc::codex_visual_approvals;
use ade_host::shell::AppHandle;
use ade_host::tool_settings::{ExternalImports, ProjectInfo, ToolSettingsView, tool_settings_set_external_imports, tool_settings_set_trust, tool_settings_view};
use ade_host::window::SessionInfo;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, ScrollHandle, SharedString, Task, Window, div, px};

use super::layout::{Confirm, Row, about, controls, files, group, iconed, note, prose, section, small, state_badge};
use super::{extras, mcp, skills};
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::kit::alert::{self, Alert};
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::Variant;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::skeleton::Skeleton;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::providers;
use crate::ui::settings::layout::{COLUMN, Frame, Work, follow, scrolls};
use crate::ui::settings::{Place, folder_name};
use crate::query::{self, Held};
use crate::host;

const KEY: &str = "tool-settings";

/// What the sections share: whose files they show, the last answer, and what went wrong with the last change.
#[derive(Clone)]
pub struct Tools {
    pub project: Option<String>,
    /// The thread the settings were opened from.
    pub scope: Option<SessionInfo>,
    held: Held<ToolSettingsView>,
    failure: Entity<SharedString>,
}

impl Tools {
    /// The files as they were read last, for a dialog that stays open over changes.
    pub fn view(&self, cx: &App) -> Option<Rc<ToolSettingsView>> {
        self.held.data(cx).cloned()
    }

    /// Runs one change, says what went wrong, and reads the files again either way. Answers whether it worked; `done`
    /// gets what the change came to.
    pub fn act<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
        &self, what: impl Into<String>, change: impl FnOnce(AppHandle) -> F + Send + 'static, done: impl FnOnce(T, &mut App) + 'static, cx: &mut App,
    ) -> Task<bool> {
        self.say("", cx);
        let (answer, tools, what) = (host::call(change, cx), self.clone(), what.into());
        cx.spawn(async move |cx| {
            let answer = answer.await;
            cx.update(|cx| {
                let worked = match answer {
                    Ok(answer) => {
                        done(answer, cx);
                        true
                    }
                    Err(error) => {
                        tools.say(format!("{what} failed. {}", said(&error)), cx);
                        false
                    }
                };
                [KEY, "settings"].iter().for_each(|key| query::invalidate(key, cx));
                worked
            })
        })
    }

    /// The same for a control that waits for nothing.
    pub fn run<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(&self, what: impl Into<String>, change: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut App) {
        self.act(what, change, |_, _| {}, cx).detach();
    }

    fn say(&self, failure: impl Into<SharedString>, cx: &mut App) {
        self.failure.update(cx, |said, cx| {
            *said = failure.into();
            cx.notify();
        });
    }
}

fn said(error: &str) -> &str {
    if error.trim().is_empty() { "It failed without saying why." } else { error }
}

pub fn settings_page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    let project = place.project.clone();
    let of = project.clone();
    let held = query::query(
        format!("{KEY}/{}", project.as_deref().unwrap_or_default()),
        move |_| {
            let project = of.clone();
            async move { tool_settings_view(project).await }
        },
        cx,
    );
    follow(&held, window, cx);
    let failure = window.use_keyed_state("tools failure", cx, |_, _| SharedString::default());
    let tools = Tools { project: project.clone(), scope: place.session.clone(), held: held.clone(), failure: failure.clone() };
    let scroll = window.use_keyed_state("tools scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
    scrolls(&scroll, window, cx);

    let mut parts = vec![header(place, &held, cx)];
    let failed = failure.read(cx).clone();
    if !failed.is_empty() {
        let hide = tools.clone();
        parts.push(Alert::new("failure", alert::Tone::Danger).title("Nothing was changed").description(failed).on_dismiss("Dismiss", move |_, cx| hide.say("", cx)).into_any_element());
    }
    match (held.data(cx).cloned(), held.error(cx).cloned()) {
        (Some(view), _) => parts.extend(loaded(&tools, &view, window, cx)),
        (None, Some(error)) => {
            let again = small("again", "Try again", Variant::Secondary).on_click(|_, _, cx| query::invalidate(KEY, cx));
            parts.push(Alert::new("unread", alert::Tone::Danger).title("Could not read the Agent's files").description(said(&error).to_string()).child(again).into_any_element());
        }
        (None, None) => parts.push(loading()),
    }

    let gutter = px(Frame::of(window, cx).gutter);
    let column = text(div(), 400, 14., 20.).flex().flex_col().gap(px(32.)).w_full().max_w(px(COLUMN)).mx_auto().pt(px(24.)).pb(px(48.)).px(gutter).children(parts);
    let page = ScrollArea::plain("scroll", ScrollbarAxis::Vertical).track_scroll(&scroll).flex_1().child(column);
    div().id("tools").role(Role::Region).aria_label("Tools").flex().flex_col().flex_1().min_h_0().min_w_0().child(page).into_any_element()
}

fn header(place: &Place, held: &Held<ToolSettingsView>, cx: &App) -> AnyElement {
    let whose = place.project.as_ref().map_or("This device".to_string(), |project| format!("This device and {}", folder_name(project)));
    let line = text(div(), 400, 12., 16.).id("whose").truncate().text_color(look(cx).text_secondary).child(whose);
    let line = match place.project.clone() {
        Some(project) => Tooltip::text(project).break_all().on(line),
        None => line,
    };
    let close = place.clone();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(8.))
        .child(div().flex_1().min_w_0().child(text(div(), 500, 16., 24.).id("title").role(Role::Heading).aria_level(1).aria_label("Tools").truncate().child("Tools")).child(line))
        .child(iconed("refresh", "refresh-cw", "Refresh", Variant::Ghost).loading(held.read(cx).loading).tooltip("Read the files again").on_click(|_, _, cx| query::invalidate(KEY, cx)))
        .child(small("done", "Done", Variant::Secondary).tooltip("Done (Esc)").on_click(move |_, window, cx| close.close(window, cx)))
        .into_any_element()
}

fn loading() -> AnyElement {
    let part = |at: usize| {
        let title = Skeleton::new(("title", at)).h(px(20.)).w(px(160.)).rounded(radius::SM);
        let body = Skeleton::new(("body", at)).h(px(112.)).w_full().rounded(radius::XL);
        div().flex().flex_col().gap(px(12.)).child(title).child(body)
    };
    div().id("loading").role(Role::Status).aria_label("Reading the Agent's files").flex().flex_col().gap(px(32.)).children((0..3).map(part)).into_any_element()
}

fn loaded(tools: &Tools, view: &Rc<ToolSettingsView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut parts = Vec::new();
    if let Some(error) = &view.settings_error {
        let words = format!("{error} Changes that write it are refused until it is fixed, so nothing in it is lost.");
        parts.push(Alert::new("unreadable", alert::Tone::Warning).title("settings.json can't be read").description(words).into_any_element());
    }
    if let (Some(info), Some(project)) = (&view.project, &tools.project) {
        parts.push(trust(tools, project, info, view.plugins.cli, cx));
    }
    parts.extend(providers::agent_defaults("tools", false, window, cx));
    if let Some(project) = &tools.project {
        parts.push(codex_visual(project, window, cx));
    }
    parts.extend(mcp::sections(tools, view, window, cx));
    parts.extend(skills::sections(tools, view, window, cx));
    parts.extend(extras::sections(tools, view, window, cx));
    parts
}

fn trust(tools: &Tools, project: &str, info: &ProjectInfo, cli: bool, cx: &App) -> AnyElement {
    let folder = folder_name(&info.path);
    let (label, tone, words) = if info.trusted {
        ("Trusted", Tone::Success, "Sessions here load the project's skills, MCP servers and settings.")
    } else {
        ("Not trusted", Tone::Warning, "Sessions here skip the project's own skills and settings until you trust it. Its MCP servers still each need your approval.")
    };
    let (of, path) = (tools.clone(), project.to_string());
    let button = if info.trusted {
        small("untrust", "Stop trusting", Variant::Ghost).on_click(move |_, _, cx| {
            let path = path.clone();
            of.run("Untrusting the project", |_| tool_settings_set_trust(path, false), cx);
        })
    } else {
        let (root, waiting) = (folder_name(&info.trust_root), info.untrusted_files.clone());
        small("trust", "Trust project…", Variant::Secondary).on_click(move |_, window, cx| {
            let (of, path, waiting) = (of.clone(), path.clone(), waiting.clone());
            let ask = Confirm {
                title: format!("Trust {root}?").into(),
                description: Some("Its files can then add skills, hooks and settings to every session started in it, as the Agent CLI does after /trust.".into()),
                label: "Trust project".into(),
                danger: false,
                more: (!waiting.is_empty()).then(|| -> Box<dyn Fn(&mut Window, &mut App) -> AnyElement> { Box::new(move |_, cx| files(&waiting, cx).into_any_element()) }),
            };
            let act = move |_: &mut Window, cx: &mut App| {
                let path = path.clone();
                of.act("Trusting the project", |_| tool_settings_set_trust(path, true), |_, _| {}, cx)
            };
            ask.open(act, window, cx);
        })
    };
    let secondary = look(cx).text_secondary;
    let waiting = (!info.trusted && !info.untrusted_files.is_empty())
        .then(|| text(div(), 400, 12., 16.).pt(px(12.)).text_color(secondary).child("Not loaded yet:").child(files(&info.untrusted_files, cx).mt(px(4.))));
    let row = Row::new("trust", folder.clone()).label(format!("Trust {folder}")).badge(Some(state_badge("state", label, tone))).description(words).control(button).children(waiting);
    // The Plugins section already says that the CLI is missing.
    let error = info.external_imports.error.clone().filter(|_| cli);
    let rows = std::iter::once(row.into_any_element()).chain(external_imports(tools, project, &info.external_imports, error, cx));
    let words = format!("Trust covers `{}`, the folder the Agent CLI records in `trusted_projects`.", info.trust_root);
    let rows = group(rows.collect(), cx);
    section("tools-trust", "This project", cx).description(about(prose(words), cx)).child(rows).into_any_element()
}

/// What the CLI asks at start, once per project: may its AGENTS.md or CLAUDE.md import files from outside it.
fn external_imports(tools: &Tools, project: &str, imports: &ExternalImports, error: Option<String>, cx: &App) -> Option<AnyElement> {
    let allowed = imports.allowed;
    if imports.files.is_empty() && allowed.is_none() && error.is_none() {
        return None;
    }
    let (label, words) = match allowed {
        Some(true) => ("Imported", "New sessions here read the files that AGENTS.md or CLAUDE.md imports with @path. The model gets their text."),
        Some(false) => ("Not imported", "AGENTS.md or CLAUDE.md imports files with @path. Sessions here leave them out unless you allow it."),
        None => ("Not answered", "AGENTS.md or CLAUDE.md imports files with @path. Sessions here leave them out unless you allow it."),
    };
    let answer = |id: &'static str, label: &'static str, variant, allow: bool| {
        let (tools, project) = (tools.clone(), project.to_string());
        let button = small(id, tr(label, cx), variant).on_click(move |_, _, cx| {
            let project = project.clone();
            tools.run("Saving the answer", move |_| tool_settings_set_external_imports(project, allow), cx);
        });
        button.into_any_element()
    };
    let buttons = [(allowed != Some(false)).then(|| answer("refuse", "Don't import", Variant::Ghost, false)), (allowed != Some(true)).then(|| answer("allow", "Import files", Variant::Secondary, true))];
    let (danger, secondary) = (look(cx).danger, look(cx).text_secondary);
    let error = error.map(|error| text(div(), 400, 12., 16.).id("error").role(Role::Alert).aria_label(error.clone()).pt(px(12.)).text_color(danger).child(error).into_any_element());
    let list = (!imports.files.is_empty()).then(|| files(&imports.files, cx).pt(px(12.)).text_color(secondary).into_any_element());
    let tone = if allowed == Some(true) { Tone::Success } else { Tone::Warning };
    let row = Row::new("external imports", tr("Files from outside the project", cx)).badge(Some(state_badge("state", tr(label, cx), tone)));
    Some(row.description(tr(words, cx)).control(controls(buttons.into_iter().flatten())).children(error).children(list).into_any_element())
}

/// Where Codex may display HTML in a chat of the project without asking (`settings-codex-visual.tsx`).
fn codex_visual(project: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let (key, of) = (format!("{KEY}/{project}/codex-visual"), project.to_string());
    let held = query::blocking(key.clone(), move |app| codex_visual_approvals(app.state(), of.clone(), None), cx);
    follow(&held, window, cx);
    let work = Work::of("codex visual", window, cx);
    let busy = work.read(cx).busy;
    let error = Some(work.read(cx).error.clone()).filter(|error| !error.is_empty()).or_else(|| held.error(cx).cloned());
    let mut rows = Vec::new();
    rows.extend(error.map(|error| note(error, true, window, cx).into_any_element()));
    let accounts = held.data(cx).cloned();
    if accounts.as_ref().is_some_and(|accounts| accounts.is_empty()) {
        rows.push(note(tr("No saved HTML approvals for this project.", cx), false, window, cx).into_any_element());
    }
    for account in accounts.iter().flat_map(|accounts| accounts.iter()).cloned() {
        let (work, key, project, name) = (work.clone(), key.clone(), project.to_string(), account.clone());
        let revoke = small("revoke", tr("Revoke approval", cx), Variant::Primary).disabled(busy).on_click(move |_, _, cx| {
            let (key, project, name) = (key.clone(), project.clone(), name.clone());
            let change = move |cx: &mut App| host::blocking(move |app| codex_visual_approvals(app.state(), project, Some(name)), cx);
            Work::run(&work, change, move |left, cx| query::set(&key, left, cx), cx);
        });
        let whose = if account.is_empty() { tr("Default Codex account", cx) } else { account.clone().into() };
        rows.push(Row::new(SharedString::from(format!("approval {account}")), tr("Display HTML in chat", cx)).description(whose).control(revoke).into_any_element());
    }
    let words = tr("Revoking approval makes Codex ask again the next time it displays HTML in this project.", cx);
    let rows = group(rows, cx);
    section("tools-codex-visual", "Codex project approvals", cx).description(about(words, cx)).child(rows).into_any_element()
}
