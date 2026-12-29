//! The scripts of a project: the question before one runs, those a session starts with, their menu, and what stands under
//! a session's composer (`project-action.tsx`, `ProjectActionsMenu` and `OtherRepositories` of `worktrees.tsx`,
//! `workspaceControls` of `workspace.tsx`).

use std::collections::VecDeque;
use std::time::Duration;

use ade_core::workspace::plan::Action;
use ade_host::window::SessionInfo;
use gpui_kit::base;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, SharedString, Window, div, px, relative};
use url::Url;

use super::Intent;
use super::picker::branch_menu;
use super::raw::{alert, footer, list, mono, pre, row, small, small_button, status};
use super::script_form::visible_script;
use super::worktrees::{by_hand, primary_action};
use crate::host;
use crate::i18n::tr;
use crate::look::{duration, fade, look, page, radius, text};
use crate::query::{self, Held};
use crate::ui::browser::ServersStatus;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::native_check::NativeCheck;
use crate::ui::kit::overlay::Popup;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::tooltip::{Keys, Tooltip, tip};
use crate::ui::nav::{Go, go, shown};
use crate::ui::terminal::{self, Prepared};
use crate::ui::{data, environments};

/// The address a script's preview opens at, when it is a page without a name and password in it.
fn preview_url(raw: Option<&str>) -> Option<String> {
    let url = Url::parse(raw?).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none()).then(|| url.to_string())
}

/// Asks before the first of `actions` runs, then before the next; closing the question drops the rest.
pub fn ask(session: SessionInfo, mut actions: VecDeque<Action>, window: &mut Window, cx: &mut App) {
    let Some(action) = actions.pop_front() else { return };
    let title = SharedString::from(format!("Run {}?", action.name));
    let about = SharedString::from(format!("From {} in {}", action.source, session.project));
    let url = preview_url(action.preview_url.as_deref());
    let question = cx.new(|_| Question { preview: action.auto_open_preview, session, action, url, rest: actions, busy: false, problem: None, handle: None });
    let (view, asked, name) = (question.clone(), question.clone(), title.clone());
    let handle = Dialog::new(move |handle, _, _| div().child(Header::new(handle).title(title.clone()).description(about.clone())).child(body().child(view.clone())))
        .name(name)
        .w(px(576.))
        .max_w(relative(0.94))
        .on_ask(move |_, _, cx| !asked.read(cx).busy)
        .open(window, cx);
    question.update(cx, |question, _| question.handle = Some(handle));
}

struct Question {
    session: SessionInfo,
    action: Action,
    url: Option<String>,
    /// Whether the preview opens once it runs.
    preview: bool,
    rest: VecDeque<Action>,
    busy: bool,
    problem: Option<SharedString>,
    handle: Option<Handle>,
}

impl Question {
    fn run(&mut self, window: &mut Window, cx: &mut Context<Question>) {
        if self.busy {
            return;
        }
        (self.busy, self.problem) = (true, None);
        cx.notify();
        let (id, cwd, action) = (self.session.id.clone(), self.session.cwd.clone(), self.action.clone());
        let command = host::call(move |app| ade_host::worktrees::worktree_action_command(app, id, cwd, action), cx);
        cx.spawn_in(window, async move |this, cx| {
            let command = command.await;
            let _ = this.update_in(cx, |question, window, cx| question.checked(command, window, cx));
        })
        .detach();
    }

    fn checked(&mut self, command: Result<Vec<String>, String>, window: &mut Window, cx: &mut Context<Question>) {
        self.busy = false;
        cx.notify();
        let command = match command {
            Ok(command) => command,
            Err(error) => {
                // The script may have changed since it was read.
                self.problem = Some(error.into());
                return query::invalidate(&format!("{}{}", data::ACTIONS, self.session.project), cx);
            }
        };
        let owner = self.session.id.clone();
        let id = format!("{owner}-{}", ade_host::ipc::new_id());
        let url = self.url.clone().filter(|_| self.preview);
        let started = url.map(|url| -> terminal::Started {
            Box::new(move |window, cx| {
                // The user may look at another session by the time the program runs.
                if shown(window, cx).read(cx).session.as_ref() == Some(&owner) {
                    go(Go::Browser { url: Some(url), remember: false }, window, cx);
                }
            })
        });
        let stop_on_settle = self.action.stop_on_settle.then(|| self.action.id.clone());
        terminal::prepare(id.clone(), Prepared { cwd: self.session.cwd.clone(), command, stop_on_settle, started }, cx);
        go(Go::AddTerminal(id), window, cx);
        if let Some(handle) = self.handle.take() {
            handle.close(window, cx);
        }
        let (session, rest) = (self.session.clone(), std::mem::take(&mut self.rest));
        window.defer(cx, move |window, cx| ask(session, rest, window, cx));
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Question>) -> impl IntoElement {
        let border = look(cx).border;
        let script = pre("command", "Command", visible_script(&self.action.command), 288., cx).rounded(radius::MD).border_1().border_color(border).p(px(12.));
        let preview = self.url.as_ref().map(|url| {
            let label = format!("Open preview at {url}");
            let change = cx.processor(|question: &mut Question, on: bool, _, cx| {
                question.preview = on;
                cx.notify();
            });
            NativeCheck::new("preview", label.clone(), self.preview, change).label(label)
        });
        let cancel = small_button("cancel", "Cancel", Variant::Ghost).disabled(self.busy).on_click(cx.listener(|question, _, window, cx| {
            if let Some(handle) = question.handle.clone() {
                handle.close(window, cx);
            }
        }));
        let run = small_button("run", if self.busy { "Checking script…" } else { "Run in terminal" }, Variant::Primary)
            .disabled(self.busy)
            .on_click(cx.listener(|question, _, window, cx| question.run(window, cx)));
        small(div())
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(super::raw::with_path("Review the command first. It will run with your permissions in ", &self.session.cwd, ".", cx))
            .child(script)
            .children(preview)
            .children(self.problem.clone().map(|problem| alert("problem", problem, cx)))
            .child(footer().child(cancel).child(run))
    }
}

/// How a button under the composer looks: `.composer-meta button`.
fn meta<E: Styled>(button: E, cx: &App) -> E {
    page::text(button, 400, 12., 16.).px(page::px(7.)).rounded(page::px(6.)).text_color(fade(look(cx).foreground, 0.7))
}

/// One without a frame of its own.
fn bare(id: &'static str, name: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> base::Button {
    let muted = look(cx).surface_muted;
    let button = row(id, name, false, false, window, cx).w_auto().flex_none().items_center().justify_center().gap(page::px(4.)).h(page::px(24.)).py_0();
    meta(button, cx).hover(move |style| style.bg(muted)).transition_colors(duration::FAST)
}

/// The branch, the computer and the scripts of a session, under its composer.
pub fn controls(session: &SessionInfo, window: &mut Window, cx: &mut App) -> AnyElement {
    if !data::is_local_project(session) {
        return gpui_kit::Empty.into_any_element();
    }
    let branch = SharedString::from(session.branch.clone().unwrap_or_default());
    let shown = if branch.is_empty() { "Local".into() } else { branch.clone() };
    let (id, project) = (session.id.clone(), session.project.clone());
    let choose = bare("choose-workspace", format!("Choose workspace, {shown}"), window, cx)
        .flex_shrink_1()
        .min_w_0()
        .child(icon("folder", 12.))
        .child(div().min_w_0().truncate().child(shown))
        .on_click(move |_, window, cx| super::pick_workspace(id.clone(), Intent::Choose, window, cx));
    let elsewhere = bare("choose-host", "Choose host", window, cx).child(icon("globe", 12.)).on_click(move |_, window, cx| environments::pick(project.clone(), None, None, window, cx));
    let elsewhere = Tooltip::text("Start a session on another environment").keys(Keys::Command("ade::EnvironmentPicker".into())).on(elsewhere);
    let others = has_layout(session).then(|| {
        let (id, project) = (session.id.clone(), session.project.clone());
        bare("other-repositories", "Other repositories…", window, cx).child("Other repositories…").on_click(move |_, window, cx| other_repositories(id.clone(), project.clone(), window, cx))
    });
    let of = session.id.clone();
    let servers = window.use_keyed_state(ElementId::from(SharedString::from(format!("servers-{of}"))), cx, |window, cx| ServersStatus::new(of, window, cx));
    div()
        .flex()
        .min_w_0()
        .mr_auto()
        .items_center()
        .gap(px(4.))
        .child(branch_menu(branch, choose))
        .child(elsewhere)
        .child(servers)
        .children(others)
        .children(menu(session, window, cx))
        .into_any_element()
}

/// Whether the session works in a folder over several repositories, to which another can be added.
pub fn has_layout(session: &SessionInfo) -> bool {
    data::is_local_project(session) && session.cwd != session.project && session.branch.is_none()
}

/// The first script of the project, and the others behind it.
fn menu(session: &SessionInfo, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let project = session.project.clone();
    let held = window.use_keyed_state(ElementId::from(SharedString::from(format!("actions-{project}"))), cx, |_, cx| {
        let held = data::actions(&project, cx);
        let watching = query::watch(&held, cx);
        (held, watching)
    });
    let actions: Vec<Action> = held.read(cx).0.data(cx)?.actions.iter().filter(|action| by_hand(action)).cloned().collect();
    let primary = primary_action(&actions)?.clone();
    let run = {
        let session = session.clone();
        move |action: Action, window: &mut Window, cx: &mut App| ask(session.clone(), VecDeque::from([action]), window, cx)
    };
    let many = actions.len() > 1;
    let (first, name, command) = (run.clone(), primary.name.clone(), primary.command.clone());
    let first = meta(small_button("run-primary", name, Variant::Ghost), cx)
        .tooltip(command)
        .tip_keys(Keys::Command(format!("script.{}.run", primary.id).into()))
        .on_click(move |_, window, cx| first(primary.clone(), window, cx));
    let (color, muted) = (fade(look(cx).foreground, 0.7), look(cx).surface_muted);
    let more = Popover::new("more-actions")
        .trigger(move |trigger| {
            let more = Button::new("more-actions-button").size_of(Size::Sm).variant(Variant::Ghost).name("More actions").track_focus(&trigger.focus).child("…");
            page::text(more, 400, 12., 16.).px(page::px(7.)).rounded(page::px(6.)).text_color(color).hovered(move |style| style.bg(muted).text_color(color))
        })
        .content(move |popup, window, cx| {
            let rows: Vec<_> = actions
                .into_iter()
                .enumerate()
                .map(|(at, action)| {
                    let (run, popup) = (run.clone(), popup.clone());
                    row(("action", at), action.name.clone(), false, false, window, cx)
                        .flex_col()
                        .child(action.name.clone())
                        .child(mono(text(div(), 400, 12., 16.), cx).truncate().text_color(look(cx).text_secondary).child(action.command.clone()))
                        .on_click(move |_, window, cx| {
                            Popup::close(&popup, window, cx);
                            run(action.clone(), window, cx);
                        })
                })
                .collect();
            list("Actions", div().flex().flex_col().w(px(240.)).gap(px(2.)), rows)
        });
    Some(div().id("project-actions").role(gpui_kit::Role::Group).aria_label("Project actions").flex().items_center().gap(px(4.)).child(first).children(many.then_some(more)).into_any_element())
}

/// How a row of the card of thread details looks: `.thread-action`.
fn detail(button: base::Button, cx: &App) -> base::Button {
    let hover = if look(cx).dark { gpui_kit::hsla(0., 0., 1., 0.08) } else { gpui_kit::hsla(0., 0., 0., 0.035) };
    text(button, 500, 13., 18.).items_center().justify_start().gap(px(10.)).h(px(32.)).px(px(10.)).py_0().rounded(px(8.)).hover(move |style| style.bg(hover))
}

/// Where the session works and on which computer, as a row of the card of thread details (`workspaceRow`).
pub fn details_row(session: &SessionInfo, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !data::is_local_project(session) {
        return None;
    }
    let muted = look(cx).text_muted;
    let (id, project) = (session.id.clone(), session.project.clone());
    let place = if session.cwd == session.project { "Local checkout" } else { "Worktree" };
    let choose = row("details-workspace", format!("Choose workspace, {}", session.branch.as_deref().unwrap_or("Local")), false, false, window, cx);
    // Its colors change at once, only a press moves.
    let choose = detail(choose, cx)
        .transition_eased(Duration::ZERO)
        .press_pace(gpui_kit::PressPace::Even(Duration::from_millis(150)))
        .active(|style| style.scale(0.97))
        .flex_1()
        .min_w_0()
        .child(icon("folder", 16.).flex_none().text_color(muted))
        .child(div().min_w_0().truncate().child(tr(place, cx)))
        .on_click(move |_, window, cx| super::pick_workspace(id.clone(), Intent::Choose, window, cx));
    let elsewhere = row("details-host", "Choose host", false, false, window, cx);
    let elsewhere = detail(elsewhere, cx)
        .flex_none()
        .justify_center()
        .w(px(38.))
        .opacity(0.)
        .group_hover("thread-location", |style| style.opacity(1.))
        .focus(|style| style.opacity(1.))
        .child(icon("globe", 16.).flex_none().text_color(muted))
        .on_click(move |_, window, cx| environments::pick(project.clone(), None, None, window, cx));
    let line = div().group("thread-location").flex().items_center().h(px(32.));
    Some(
        line.child(tip(choose, session.cwd.clone().into()))
            .child(Tooltip::text("Start a session on another environment").keys(Keys::Command("ade::EnvironmentPicker".into())).on(elsewhere))
            .into_any_element(),
    )
}

/// "Other repositories…" as a row of that card, for a session over several of them (`repositoriesRow`).
pub fn repositories_row(session: &SessionInfo, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (id, project) = (session.id.clone(), session.project.clone());
    has_layout(session).then(|| {
        let button = row("details-repositories", "Other repositories…", false, false, window, cx);
        detail(button, cx).child("Other repositories…").on_click(move |_, window, cx| other_repositories(id.clone(), project.clone(), window, cx)).into_any_element()
    })
}

/// Adds a checkout to the folder of a conversation, without another conversation.
struct Others {
    session: String,
    project: String,
    options: Held<Vec<String>>,
    adding: bool,
    error: Option<SharedString>,
    added: Option<String>,
    handle: Option<Handle>,
    _watching: gpui_kit::Subscription,
}

pub fn other_repositories(session: String, project: String, window: &mut Window, cx: &mut App) {
    let others = cx.new(|cx| {
        let key = format!("other-repositories/{session}/{project}");
        query::invalidate(&key, cx);
        let (id, of) = (session.clone(), project.clone());
        let options = query::query(key, move |app| ade_host::worktrees::finish::worktree_add_repository(app, id.clone(), of.clone(), None), cx);
        let watching = query::watch(&options, cx);
        Others { session, project, options, adding: false, error: None, added: None, handle: None, _watching: watching }
    });
    let (view, asked) = (others.clone(), others.clone());
    let handle = Dialog::new(move |handle, _, _| {
        let header = Header::new(handle).title("Other repositories").description("Add a checkout to this conversation without running setup scripts or copying local files.");
        div().child(header).child(body().child(view.clone()))
    })
    .name("Other repositories")
    .fades()
    .on_ask(move |_, _, cx| !asked.read(cx).adding)
    .open(window, cx);
    others.update(cx, |others, _| others.handle = Some(handle));
}

impl Others {
    fn add(&mut self, path: String, cx: &mut Context<Others>) {
        (self.adding, self.error, self.added) = (true, None, None);
        cx.notify();
        let (session, project, asked) = (self.session.clone(), self.project.clone(), path.clone());
        let work = host::call(move |app| ade_host::worktrees::finish::worktree_add_repository(app, session, project, Some(asked)), cx);
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |others, cx| {
                others.adding = false;
                match result {
                    Ok(remaining) => {
                        query::set(&format!("other-repositories/{}/{}", others.session, others.project), remaining, cx);
                        for area in [data::SESSIONS, data::SIDEBAR, "worktree-options", "worktree-inventory", "session-files", "review"] {
                            query::invalidate(area, cx);
                        }
                        others.added = Some(path);
                    }
                    Err(error) => others.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Others {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Others>) -> impl IntoElement {
        let options = self.options.data(cx).cloned();
        let loading = self.options.read(cx).loading;
        let failure = |id: &'static str, error: SharedString| div().id(id).role(gpui_kit::Role::Alert).child(error);
        let rows: Vec<_> = options
            .iter()
            .flat_map(|paths| paths.iter())
            .enumerate()
            .map(|(at, path)| {
                let of = path.clone();
                let add = small_button(("add", at), "Add", Variant::Secondary)
                    .name(format!("Add {path}"))
                    .disabled(self.adding || loading)
                    .on_click(cx.listener(move |others, _, _, cx| others.add(of.clone(), cx)));
                div().flex().items_center().justify_between().gap(px(8.)).py(px(4.)).child(div().min_w_0().child(path.clone())).child(add)
            })
            .collect();
        let done = small_button("done", "Done", Variant::Secondary).disabled(self.adding).on_click(cx.listener(|others, _, window, cx| {
            if let Some(handle) = others.handle.clone() {
                handle.close(window, cx);
            }
        }));
        small(div())
            .children((options.is_none() && loading).then(|| status("reading", "Reading repositories…")))
            .children(self.options.error(cx).cloned().map(|error| failure("unread", error)))
            .children(rows)
            .children(options.filter(|paths| paths.is_empty()).map(|_| div().child("No other repositories available.")))
            .children(self.error.clone().map(|error| failure("not-added", error)))
            .children(self.added.as_ref().map(|path| status("added", format!("Added {path}."))))
            .child(div().flex().child(done))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_is_a_page_without_credentials() {
        assert_eq!(preview_url(Some("http://localhost:3000")).as_deref(), Some("http://localhost:3000/"));
        assert_eq!(preview_url(Some("https://user:secret@example.com")), None);
        assert_eq!(preview_url(Some("file:///etc/hosts")), None);
        assert_eq!(preview_url(Some("not a url")), None);
        assert_eq!(preview_url(None), None);
    }
}
