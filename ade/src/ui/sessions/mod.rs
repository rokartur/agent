//! The saved sessions of Agent's command line: open one, go on with an earlier one in place of the session in front, or
//! attach to one that runs (`cli-sessions.tsx`).

mod model;
pub mod previous;
pub mod queue;

use std::rc::Rc;

use ade_host::cli_sessions::{self, CliSession};
use ade_host::ipc::{SessionAction, session_action};
use gpui_kit::component::input::{self as kit_input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, Keystroke, MouseButton, Render, Role, ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, base, div, px,
    relative, uniform_list,
};

use self::model::{Branches, Filter, UNTITLED, title};
use crate::host;
use crate::look::{duration, look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::input::Input;
use crate::ui::kit::overlay::{Initial, Reason};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::tabs::Tabs;
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::{self, Go};

/// Everything this dialog asked; a new one asks again.
const KEYS: &str = "cli-sessions/";
const ROW: f32 = 62.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Open,
    Resume,
    Attach,
}

/// Lists them, for `from`, the session in front.
pub fn choose(what: Saved, from: Option<String>, window: &mut Window, cx: &mut App) {
    query::invalidate(KEYS, cx);
    let list = cx.new(|cx| Sessions::new(what, from, window, cx));
    let (shown, asked) = (list.clone(), list.clone());
    let search = list.read(cx).search.focus_handle(cx);
    let dialog = Dialog::new(move |_, _, _| shown.clone())
        .w(px(576.))
        .max_w(relative(0.94))
        .initial_focus(Initial::This(search))
        .on_ask(move |reason, window, cx| asked.update(cx, |list, cx| list.may_close(reason, window, cx)))
        .open(window, cx);
    list.update(cx, |list, _| list.dialog = Some(dialog));
}

/// What runs, during which nothing else can be asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Busy {
    Opening,
    Stopping,
    Changing,
}

/// The newest messages of one session: who said each, and its first line.
struct Preview {
    session: String,
    said: Held<Vec<(String, String)>>,
    _watch: Subscription,
}

struct Sessions {
    dialog: Option<Handle>,
    what: Saved,
    /// The session in front; None when any session may be opened.
    current: Option<String>,
    /// The computer that one runs on, None for this one.
    home: Option<String>,
    host: Option<String>,
    /// Asked for only when the user wants another computer: that contacts them.
    hosts: Option<Held<Vec<(String, bool)>>>,
    list: Held<Vec<CliSession>>,
    /// The branches the attached agent knows. An older one refuses, and the list then only opens sessions.
    branches: Option<Held<Branches>>,
    search: Entity<InputState>,
    active: usize,
    workspace: bool,
    branch_only: bool,
    previewing: bool,
    preview: Option<Preview>,
    /// The session whose stop was asked once.
    armed: Option<(String, u32)>,
    /// The session whose delete was asked once.
    deleting: Option<String>,
    renaming: Option<(String, Entity<InputState>)>,
    busy: Option<Busy>,
    error: Option<SharedString>,
    /// The key that is down, to tell a repeat from a press.
    held: Option<String>,
    focus: FocusHandle,
    row_focus: FocusHandle,
    scroll: UniformListScrollHandle,
    watches: Vec<Subscription>,
    _heard: [Subscription; 2],
}

impl Sessions {
    fn new(what: Saved, from: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Sessions {
        let source = if what == Saved::Open { None } else { from.and_then(|id| data::session(&id, cx)) };
        let home = source.as_ref().and_then(|source| model::host(&source.command));
        let current = source.map(|source| source.id);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search title, folder or ID"));
        let heard = cx.subscribe(&search, |list: &mut Sessions, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                list.armed = None;
                list.restart(cx);
            }
            cx.notify();
        });
        // The field and the dialog have keys of their own for some of these, so they are taken before both.
        let (this, of) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == of && this.update(cx, |list, cx| list.key(&event.keystroke, window, cx)).unwrap_or_default() {
                cx.stop_propagation();
            }
        });
        let list = Self::ask(&home, &current, cx);
        let mut sessions = Sessions {
            dialog: None,
            what,
            host: home.clone(),
            home,
            hosts: None,
            list,
            branches: None,
            current,
            search,
            active: 0,
            workspace: true,
            branch_only: false,
            previewing: false,
            preview: None,
            armed: None,
            deleting: None,
            renaming: None,
            busy: None,
            error: None,
            held: None,
            focus: cx.focus_handle(),
            row_focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            watches: Vec::new(),
            _heard: [heard, keys],
        };
        sessions.follow(cx);
        sessions
    }

    fn ask(host: &Option<String>, current: &Option<String>, cx: &mut App) -> Held<Vec<CliSession>> {
        let (on, source) = (host.clone(), current.clone());
        let key = format!("{KEYS}{}/list", host.as_deref().unwrap_or_default());
        query::query(
            key,
            move |app| {
                let (on, source) = (on.clone(), source.clone());
                async move { cli_sessions::cli_sessions(app.state(), on, source).await }
            },
            cx,
        )
    }

    /// Reads the list of `host`, and the branches when the attached agent runs there.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.list = Self::ask(&self.host, &self.current, cx);
        self.preview = None;
        self.branches = self.current.clone().filter(|_| self.what == Saved::Resume && self.host == self.home).map(|id| {
            let key = format!("{KEYS}{id}/branches");
            let ask = move |app| {
                let id = id.clone();
                async move {
                    let rows = session_action(app, id, SessionAction::Command, "/resume --sessions".into()).await?.saved_sessions.ok_or("The agent did not return its sessions.")?;
                    Ok(Branches { own: rows.first().map(|row| row.branch.clone()).unwrap_or_default(), of: rows.into_iter().map(|row| (row.session, row.branch)).collect() })
                }
            };
            query::query(key, ask, cx)
        });
        self.watches = [query::watch(&self.list, cx)]
            .into_iter()
            .chain(self.branches.as_ref().map(|branches| query::watch(branches, cx)))
            .chain(self.hosts.as_ref().map(|hosts| query::watch(hosts, cx)))
            .collect();
    }

    /// What the attached agent answered, and with it the right to preview, rename and delete.
    fn managed(&self, cx: &App) -> Option<Rc<Branches>> {
        self.branches.as_ref()?.data(cx).cloned()
    }

    fn own_branch(&self, cx: &App) -> Option<String> {
        self.managed(cx).map(|branches| branches.own.clone()).filter(|branch| !branch.is_empty())
    }

    fn rows(&self, cx: &App) -> Vec<usize> {
        let Some(list) = self.list.data(cx) else { return Vec::new() };
        let branches = self.managed(cx);
        let words = self.search.read(cx).value();
        model::shown(list, self.what, &Filter { words: &words, workspace: self.workspace, branches: branches.as_deref(), branch: self.branch_only })
    }

    /// The session id, the title and the process of the active row.
    fn chosen(&self, cx: &App) -> Option<(String, String, Option<u32>)> {
        let row = &self.list.data(cx)?[*self.rows(cx).get(self.active)?];
        Some((row.session.clone(), title(row).to_string(), row.pid))
    }

    fn loading(&self, cx: &App) -> bool {
        self.list.read(cx).loading
    }

    /// Back to the first row, with nothing half asked.
    fn restart(&mut self, cx: &mut Context<Self>) {
        (self.active, self.deleting) = (0, None);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn activate(&mut self, at: usize, cx: &mut Context<Self>) {
        if at != self.active {
            (self.active, self.armed, self.deleting, self.renaming) = (at, None, None, None);
            cx.notify();
        }
    }

    fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        self.activate(at.min(self.rows(cx).len().saturating_sub(1)), cx);
        self.scroll.scroll_to_item(self.active, ScrollStrategy::Nearest);
    }

    fn switch_scope(&mut self, cx: &mut Context<Self>) {
        self.workspace = !self.workspace;
        self.restart(cx);
    }

    /// Escape takes back the last step first, as in the terminal.
    fn may_close(&mut self, reason: Reason, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy.is_some() {
            return false;
        }
        let back = reason == Reason::Escape && (self.deleting.take().is_some() || self.renaming.take().is_some() || std::mem::take(&mut self.previewing));
        if back {
            self.search.focus_handle(cx).focus(window, cx);
            cx.notify();
        }
        !back
    }

    /// Runs `work`, during which the dialog stays as it is; its error is shown.
    fn run(&mut self, busy: Busy, window: &mut Window, cx: &mut Context<Self>, work: impl AsyncFnOnce(gpui_kit::WeakEntity<Self>, &mut gpui_kit::AsyncWindowContext) -> Result<(), String> + 'static) {
        (self.busy, self.error) = (Some(busy), None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = work(this.clone(), cx).await;
            let _ = this.update(cx, |list, cx| {
                (list.busy, list.error) = (None, done.err().map(Into::into));
                cx.notify();
            });
        })
        .detach();
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(list), Some(&row)) = (self.list.data(cx), self.rows(cx).get(at)) else { return };
        let (host, session) = (self.host.clone(), list[row].session.clone());
        let opened = host::call(move |app| async move { cli_sessions::open_cli_session(app.state(), app.state(), host, session, None).await }, cx);
        self.run(Busy::Opening, window, cx, async move |this, cx| {
            let id = opened.await?;
            let _ = this.update_in(cx, |list, window, cx| {
                for key in [data::SIDEBAR, data::SESSIONS, data::ACTIVITY] {
                    query::invalidate(key, cx);
                }
                let dialog = list.dialog.clone();
                window.defer(cx, move |window, cx| {
                    if let Some(dialog) = dialog {
                        dialog.close(window, cx);
                    }
                    nav::go(Go::Session(id), window, cx);
                });
            });
            Ok(())
        });
    }

    /// The first time asks, the second stops the session `at`.
    fn ask_to_stop(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.what != Saved::Attach || self.busy.is_some() || self.loading(cx) {
            return;
        }
        let (Some(source), Some(list), Some(&row)) = (self.current.clone(), self.list.data(cx).cloned(), self.rows(cx).get(at)) else { return };
        let Some(pid) = list[row].pid.filter(|_| list[row].running) else { return };
        let target = (list[row].session.clone(), pid);
        cx.notify();
        if self.armed.as_ref() != Some(&target) {
            self.armed = Some(target);
            return;
        }
        self.armed = None;
        let (host, session) = (self.host.clone(), target.0.clone());
        let stopped = {
            let (source, host, session) = (source.clone(), host.clone(), session.clone());
            host::call(move |app| async move { cli_sessions::stop_cli_session(app.state(), source, host, session, pid).await }, cx)
        };
        self.run(Busy::Stopping, window, cx, async move |this, cx| {
            stopped.await?;
            let _ = this.update(cx, |list, cx| list.restart(cx));
            let timer = cx.background_executor().clone();
            let refresh = async || {
                let (host, source) = (host.clone(), source.clone());
                let read = this.update(cx, |_, cx| host::call(move |app| async move { cli_sessions::cli_sessions(app.state(), host, Some(source)).await }, cx));
                // Nothing to wait for once the dialog is gone.
                let Ok(read) = read else { return Ok(Rc::default()) };
                let rows = Rc::new(read.await?);
                let _ = this.update(cx, |list, cx| {
                    let rows = rows.clone();
                    list.list.update(cx, |query, cx| {
                        query.data = Some(rows);
                        cx.notify();
                    });
                });
                Ok(rows)
            };
            model::wait_for_stopped(&session, pid, async |pause| timer.timer(pause).await, refresh).await
        });
    }

    /// Has the attached agent rename or delete a session, then reads both lists again.
    fn change(&mut self, command: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current.clone() else { return };
        let changed = host::call(move |app| session_action(app, id, SessionAction::Command, format!("/resume {command}")), cx);
        self.run(Busy::Changing, window, cx, async move |this, cx| {
            changed.await?;
            let _ = this.update(cx, |list, cx| list.reread(cx));
            Ok(())
        });
    }

    fn reread(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |query, cx| query.refetch(cx));
        if let Some(branches) = &self.branches {
            branches.update(cx, |query, cx| query.refetch(cx));
        }
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, title, _)) = self.chosen(cx) else { return };
        let name = if title == UNTITLED { String::new() } else { title };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(name));
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.renaming = Some((session, field));
        cx.notify();
    }

    fn renamed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, field)) = self.renaming.take() else { return };
        self.search.focus_handle(cx).focus(window, cx);
        cx.notify();
        let name = field.read(cx).value().trim().to_string();
        if !name.is_empty() {
            self.change(format!("--rename {session} {name}"), window, cx);
        }
    }

    /// The first time asks, the second deletes the active session.
    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, ..)) = self.chosen(cx) else { return };
        cx.notify();
        if self.deleting.as_ref() != Some(&session) {
            self.deleting = Some(session);
            return;
        }
        self.deleting = None;
        self.active = self.active.min(self.rows(cx).len().saturating_sub(2));
        self.change(format!("--delete {session}"), window, cx);
    }

    fn set_host(&mut self, host: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace = host == self.home;
        self.host = host;
        (self.armed, self.error, self.previewing, self.renaming) = (None, None, false, None);
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.follow(cx);
        self.restart(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        (self.error, self.armed) = (None, None);
        self.select(0, cx);
        self.reread(cx);
        if let Some(hosts) = &self.hosts {
            hosts.update(cx, |query, cx| query.refetch(cx));
        }
        cx.notify();
    }

    /// A key anywhere in the dialog. True when it was one of the list's, which nothing else may then use.
    fn key(&mut self, press: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.focus.contains_focused(window, cx) || self.busy.is_some() {
            return false;
        }
        let repeats = self.held.replace(press.key.clone()).as_ref() == Some(&press.key);
        let (key, on) = (press.key.as_str(), press.modifiers);
        let searching = self.search.focus_handle(cx).is_focused(window);
        if self.armed.is_some() && key != "x" {
            self.armed = None;
            cx.notify();
        }
        if self.renaming.is_some() {
            return false;
        }
        if self.managed(cx).is_some() && !on.alt && !on.platform && !on.shift {
            if self.deleting.is_some() && key != "escape" {
                // Only a clear yes deletes; any other key keeps the session and does nothing else.
                if key != "enter" && key != "d" {
                    self.deleting = None;
                    cx.notify();
                } else if !repeats {
                    self.remove(window, cx);
                }
                return true;
            }
            let typed = !self.search.read(cx).value().is_empty();
            let preview = key == "space" && !on.control && searching && !typed;
            // Outside macOS Ctrl+A selects the typed search, as in every other field.
            let known = on.control && matches!(key, "a" | "b" | "p" | "r" | "d") && (key != "a" || !typed || cfg!(target_os = "macos"));
            if preview || known {
                match key {
                    _ if repeats => {}
                    "a" => self.switch_scope(cx),
                    "b" if self.own_branch(cx).is_none() => {}
                    "b" => {
                        self.branch_only = !self.branch_only;
                        self.restart(cx);
                    }
                    "r" => self.rename(window, cx),
                    "d" => self.remove(window, cx),
                    _ => {
                        self.previewing = !self.previewing;
                        cx.notify();
                    }
                }
                return true;
            }
        }
        if self.what == Saved::Resume && key == "tab" && searching && self.host == self.home && !on.alt && !on.control && !on.platform {
            if !repeats {
                self.switch_scope(cx);
            }
            return true;
        }
        if on.modified() || self.rows(cx).is_empty() {
            return false;
        }
        if key == "enter" && searching {
            if !repeats {
                self.pick(self.active, window, cx);
            }
            return true;
        }
        if !searching && !self.row_focus.is_focused(window) {
            return false;
        }
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        let page = ((height / ROW) as usize).max(1);
        let to = match key {
            "down" => self.active + 1,
            "up" => self.active.saturating_sub(1),
            "pagedown" => self.active + page,
            "pageup" => self.active.saturating_sub(page),
            _ => return false,
        };
        self.select(to, cx);
        true
    }

    fn status(&self, rows: usize, cx: &App) -> String {
        let chosen = self.chosen(cx);
        let is = |session: &String| chosen.as_ref().is_some_and(|(id, ..)| id == session);
        match self.busy {
            Some(Busy::Stopping) => "Stopping session…",
            _ if self.deleting.as_ref().is_some_and(is) => "Press d or Enter to delete it. Any other key keeps it.",
            _ if self.armed.is_some() => "Pressing x again stops it. Any other key keeps it running.",
            Some(Busy::Opening) => "Opening session…",
            _ if self.loading(cx) => "Reading sessions…",
            _ if self.list.error(cx).is_some() => "",
            _ if rows == 1 => "1 session",
            _ if rows > 1 => return format!("{rows} sessions"),
            _ if !self.search.read(cx).value().is_empty() => "No matching sessions.",
            _ if self.what == Saved::Resume => "No saved sessions.",
            _ if self.what == Saved::Attach => "No other session is running.",
            _ => "No sessions on this computer.",
        }
        .into()
    }

    /// The computer to look on, and Refresh.
    fn hosts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy.is_some();
        let this = cx.weak_entity();
        let from = match &self.hosts {
            None => {
                let label = self.host.clone().unwrap_or_else(|| "Choose a remote host".into());
                let discover = cx.listener(|list: &mut Sessions, _, _, cx| {
                    let hosts = query::query("cli-hosts", |_| cli_sessions::cli_hosts(), cx);
                    list.watches.push(query::watch(&hosts, cx));
                    list.hosts = Some(hosts);
                    cx.notify();
                });
                Button::new("discover").size_of(Size::Sm).variant(Variant::Secondary).label(label).disabled(busy).on_click(discover).into_any_element()
            }
            Some(hosts) => {
                let known = hosts.data(cx).cloned().unwrap_or_default();
                let missing = self.host.clone().filter(|host| !known.iter().any(|(name, _)| name == host));
                let options = [Choice::new("", "This computer")]
                    .into_iter()
                    .chain(missing.map(|host| Choice::new(host.clone(), host)))
                    .chain(known.iter().map(|(name, online)| Choice::new(name.clone(), format!("{name}{}", if *online { "" } else { " (offline)" }))));
                let select = Select::new("host", "Session host", self.host.clone().unwrap_or_default()).options(options).disabled(busy).on_change(move |host, window, cx| {
                    let _ = this.update(cx, |list, cx| list.set_host(Some(host.to_string()).filter(|host| !host.is_empty()), window, cx));
                });
                div().flex_1().min_w_0().child(select).into_any_element()
            }
        };
        let refresh = Button::new("refresh").size_of(Size::Sm).variant(Variant::Ghost).label("Refresh").disabled(busy || self.loading(cx)).on_click(cx.listener(|list, _, _, cx| list.refresh(cx)));
        div().flex().items_center().gap(px(8.)).child(from).child(refresh)
    }

    // shortcut: draws `@rokartur/ui/search-field` itself; use the kit's `search_field` once it is ported.
    fn field(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focused = self.search.focus_handle(cx).is_focused(window);
        let filled = !self.search.read(cx).value().is_empty();
        let look = look(cx);
        let (strong, muted, foreground, over) = (look.foreground, look.text_muted, look.foreground, look.surface_muted);
        let inside = kit_input::Input::new(&self.search)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .disabled(matches!(self.busy, Some(Busy::Opening | Busy::Stopping)))
            .aria_label("Search CLI sessions")
            .p_0()
            .text_size(px(14.))
            .line_height(px(20.));
        let clear = filled.then(|| {
            base::Button::new("clear")
                .accessibility_label("Clear search")
                .flex()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(radius::CONTROL)
                .text_color(muted)
                .hover(move |clear| clear.bg(over).text_color(foreground))
                .on_click(cx.listener(|list, _, window, cx| {
                    list.search.update(cx, |search, cx| {
                        search.set_value("", window, cx);
                        search.focus(window, cx);
                    });
                    list.restart(cx);
                }))
                .child(icon("close", 16.))
        });
        let search = self.search.clone();
        div()
            .id("search")
            .role(Role::Search)
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(32.))
            .px(px(10.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(if focused { strong } else { look.border_strong })
            .bg(look.surface)
            .transition_colors(duration::STANDARD)
            .hover(move |field| field.border_color(strong))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| search.update(cx, |search, cx| search.focus(window, cx)))
            .child(div().flex_none().text_color(if focused || filled { foreground } else { muted }).child(icon("search", 18.)))
            .child(div().flex_1().min_w_0().child(inside))
            .child(div().flex_none().size(px(24.)).children(clear))
    }

    fn row(&self, at: usize, rows: &[usize], window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = self.list.data(cx)?.clone();
        let row = list.get(*rows.get(at)?)?;
        let branches = self.managed(cx);
        let (active, busy) = (at == self.active, self.busy.is_some());
        let look = look(cx);
        let (quiet, over) = (look.text_secondary, look.surface_muted);
        let mut state = Vec::new();
        if !row.private {
            state.extend(row.updated.map(|at| model::age(at, ade_core::store::now_ms())));
            state.extend(row.turns.map(|turns| format!("{turns} {}", if turns == 1 { "turn" } else { "turns" })));
        }
        state.push(match (row.running, row.busy) {
            (true, true) => "Running · working".into(),
            (true, false) => "Running".into(),
            _ => "Saved".into(),
        });
        let on = branches.as_ref().and_then(|branches| branches.of.get(&row.session)).filter(|branch| !branch.is_empty());
        let place = [Some(&row.session), Some(&row.cwd), on].into_iter().flatten().map(String::as_str).collect::<Vec<_>>().join(" · ");
        let ring = (active && focus_visible(&self.row_focus, window)).then(|| focus_ring(radius::MD, 0., -2., cx));
        let open = base::Button::new("open")
            .when(active, |open| open.track_focus(&self.row_focus))
            .tab_stop(active)
            .accessibility_label(format!("{} {}", title(row), state.join(" · ")))
            .aria_selected(active)
            .disabled(busy)
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(8.))
            .py(px(4.))
            .rounded(radius::MD)
            .when(active, |open| open.bg(over))
            .hover(move |open| open.bg(over))
            .on_click(cx.listener(move |list, _, window, cx| list.pick(at, window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(29.))
                    .child(text(div(), 500, 14., 20.).flex_1().min_w_0().truncate().child(title(row).to_string()))
                    .child(text(div(), 400, 12., 16.).flex_none().text_color(quiet).child(state.join(" · "))),
            )
            .child(div().flex().items_center().h(px(25.)).child(text(div(), 400, 12., 16.).min_w_0().truncate().text_color(quiet).child(place)))
            .children(ring);
        let tools = (branches.is_some() && active).then(|| self.tools(title(row), busy, cx));
        let stop = (self.what == Saved::Attach && self.current.is_some()).then_some(row.pid).flatten().map(|pid| {
            let armed = self.armed.as_ref().is_some_and(|(session, server)| *session == row.session && *server == pid);
            let does = if armed { "Confirm stop" } else { "Stop" };
            let ask = cx.listener(move |list: &mut Sessions, _, window, cx| {
                list.activate(at, cx);
                list.ask_to_stop(at, window, cx);
            });
            Button::new("stop").size_of(Size::Sm).variant(Variant::Ghost).label(does).name(format!("{does} {}", title(row))).disabled(busy || self.loading(cx)).on_click(ask)
        });
        let line = div()
            .id(SharedString::from(row.session.clone()))
            .role(Role::ListItem)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(rows.len())
            .flex()
            .items_center()
            .gap(px(4.))
            .w_full()
            .h(px(ROW))
            .on_mouse_move(cx.listener(move |list, _, _, cx| list.activate(at, cx)))
            .on_key_down(cx.listener(move |list, event: &gpui_kit::KeyDownEvent, window, cx| {
                if event.keystroke.key == "x" && !event.keystroke.modifiers.modified() && !event.is_held {
                    list.activate(at, cx);
                    list.ask_to_stop(at, window, cx);
                }
            }));
        Some(line.child(open).children(tools).children(stop).into_any_element())
    }

    /// What the attached agent can do with the active session `name`.
    fn tools(&self, name: &str, busy: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tool = |id: &'static str, does: &str| Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).name(format!("{does} {name}")).tooltip(does.to_string()).disabled(busy);
        let square = |tool: Button, glyph: &str| tool.size(px(28.)).p_0().icon(glyph, 16.);
        let delete = if self.deleting.is_some() { tool("delete", "Confirm delete").child("Confirm delete") } else { square(tool("delete", "Delete"), "delete") };
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(square(tool("preview", "Preview"), "eye").on_click(cx.listener(|list, _, _, cx| {
                list.previewing = !list.previewing;
                cx.notify();
            })))
            .child(square(tool("rename", "Rename"), "pencil").on_click(cx.listener(|list, _, window, cx| list.rename(window, cx))))
            .child(delete.on_click(cx.listener(|list, _, window, cx| list.remove(window, cx))))
    }

    fn preview(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.previewing || self.managed(cx).is_none() {
            return None;
        }
        let (session, ..) = self.chosen(cx)?;
        if self.preview.as_ref().is_none_or(|preview| preview.session != session) {
            let (id, of) = (self.current.clone()?, session.clone());
            let key = format!("{KEYS}{id}/preview/{session}");
            let ask = move |app| {
                let answer = session_action(app, id.clone(), SessionAction::Command, format!("/resume --preview {of}"));
                async move { Ok(answer.await?.saved_sessions.and_then(|rows| rows.into_iter().next()).map(|row| row.messages).unwrap_or_default()) }
            };
            let said = query::query(key, ask, cx);
            self.preview = Some(Preview { session, _watch: query::watch(&said, cx), said });
        }
        let said = &self.preview.as_ref()?.said;
        let look = look(cx);
        let quiet = look.text_secondary;
        let lines: Vec<AnyElement> = match (said.error(cx), said.data(cx)) {
            (Some(error), _) => vec![alert(error.clone(), cx)],
            (None, Some(lines)) if lines.is_empty() => vec![div().text_color(quiet).child("No messages to show.").into_any_element()],
            (None, Some(lines)) => (lines.iter())
                .map(|(role, line)| {
                    let who = if role == "user" { "You: " } else { "Agent: " };
                    let said = gpui_kit::StyledText::new(format!("{who}{line}")).with_highlights([(0..who.len(), quiet.into())]);
                    div().child(said).into_any_element()
                })
                .collect(),
            (None, None) => Vec::new(),
        };
        let shown = text(div(), 400, 12., 16.).id("preview-text").role(Role::Region).aria_label("Session preview").flex().flex_col().gap(px(4.)).max_h(px(160.)).overflow_y_scroll();
        Some(shown.rounded(radius::MD).border_1().border_color(look.border).p(px(8.)).children(lines))
    }

    fn rename_form(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, field) = self.renaming.as_ref()?;
        let empty = field.read(cx).value().trim().is_empty();
        let submit = cx.listener(|list: &mut Sessions, _: &gpui_kit::KeyDownEvent, window, cx| list.renamed(window, cx));
        let form = div().id("rename-form").flex().items_end().gap(px(8.)).on_key_down(move |event, window, cx| {
            if event.keystroke.key == "enter" && !event.is_held {
                cx.stop_propagation();
                submit(event, window, cx);
            }
        });
        let rename = Button::new("rename-it").size_of(Size::Sm).label("Rename").disabled(empty).on_click(cx.listener(|list, _, window, cx| list.renamed(window, cx)));
        Some(form.child(div().flex_1().min_w_0().child(Input::new(field, "Session name").labelled())).child(rename))
    }

    fn results(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows: Rc<[usize]> = self.rows(cx).into();
        self.active = self.active.min(rows.len().saturating_sub(1));
        let this = cx.weak_entity();
        let branch = self.own_branch(cx).map(|branch| {
            Checkbox::new("branch", self.branch_only).label(format!("Only {branch}")).disabled(self.busy.is_some()).on_change(move |only, _, cx| {
                let _ = this.update(cx, |list, cx| {
                    list.branch_only = only;
                    list.restart(cx);
                });
            })
        });
        let error = self.error.clone().or_else(|| self.list.error(cx).cloned()).map(|error| alert(error, cx));
        let status = text(div(), 400, 12., 16.).id("status").role(Role::Status).min_h(px(16.)).text_color(look(cx).text_secondary).child(self.status(rows.len(), cx));
        let height = (rows.len() as f32 * ROW).min(f32::from(window.viewport_size().height) * 0.42);
        let count = rows.len();
        let list =
            uniform_list("rows", count, cx.processor(move |list: &mut Sessions, range: std::ops::Range<usize>, window, cx| range.filter_map(|at| list.row(at, &rows, window, cx)).collect::<Vec<_>>()))
                .track_scroll(&self.scroll)
                .w_full()
                .h(px(height));
        let list = div().id("available").role(Role::List).aria_label("Available sessions").child(list);
        div().flex().flex_col().gap(px(12.)).children(branch).children(error).child(status).child(list).children(self.preview(cx)).children(self.rename_form(cx))
    }
}

fn alert(error: SharedString, cx: &App) -> AnyElement {
    div().id("error").role(Role::Alert).text_color(look(cx).danger).child(error).into_any_element()
}

impl Render for Sessions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div().into_any_element() };
        let hosts_error = self.hosts.as_ref().and_then(|hosts| hosts.error(cx).cloned()).map(|error| alert(error, cx));
        let none = self.hosts.as_ref().is_some_and(|hosts| hosts.data(cx).is_some_and(|hosts| hosts.is_empty()));
        let none = none.then(|| text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child("No remote hosts configured. Add a host with /env in Agent CLI."));
        let results = self.results(window, cx);
        let results = if self.what == Saved::Resume {
            let (busy, this) = (self.busy.is_some(), cx.weak_entity());
            Tabs::new("scope", "Session scope", if self.workspace { 0 } else { 1 })
                .tab("Current workspace", busy || self.host != self.home)
                .tab("All workspaces", busy)
                .idle(look(cx).text_secondary)
                .content(results)
                .on_choose(move |tab, _, cx| {
                    let _ = this.update(cx, |list, cx| {
                        list.workspace = tab == 0;
                        list.restart(cx);
                    });
                })
                .into_any_element()
        } else {
            results.into_any_element()
        };
        let content = div()
            .track_focus(&self.focus)
            .on_key_up(cx.listener(|list, _, _, _| list.held = None))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.hosts(cx))
            .children(hosts_error)
            .children(none)
            .child(self.field(window, cx))
            .child(results);
        div().child(Header::new(&dialog).title("Agent CLI sessions")).child(dialog::body().child(content)).into_any_element()
    }
}
