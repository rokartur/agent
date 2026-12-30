//! What the commands of the keymap do in the main window (`run` and `tabCommand` in `workspace.tsx`).

use ade_core::layout::Tab;
use gpui_kit::Focusable as _;
use gpui_kit::{Context, Window};

use super::{Workspace, fresh, new_terminal, project_of};
use crate::prefs;
use crate::ui::dock::layout::{Id, Region, Zone, tab_key, terminal};
use crate::ui::dock::selection::{self, Close};
use crate::ui::keys::Command;
use crate::ui::kit::dialog;
use crate::ui::nav::{Forge, OpenFile, Page};
use crate::ui::navigation::is_scratch;
use crate::ui::projects::Intent;
use crate::ui::tabs::{Area, Ask};
use crate::ui::thread::ground::ground;
use crate::ui::{data, environments, files, keys, palette, projects, sessions, settings};

/// Commands about the list of threads or the one in front, which the sidebar runs.
const SIDEBAR: &[&str] = &["ade::NextThread", "ade::PreviousThread", "ade::PinThread", "ade::SettleThread", "ade::RegenerateTitle", "ade::ToggleThreadRead", "ade::UndoThreadChange"];
/// Commands of the conversation in the chat.
const THREAD: &[&str] = &["ade::FindInThread", "ade::PreviousTurn", "ade::NextTurn", "ade::ForkThread", "ade::SideChat"];
/// The same, but nothing is said when there is none.
const QUIET: &[&str] =
    &["thread::ScrollUp", "thread::ScrollDown", "thread::ScrollToTop", "thread::ScrollToBottom", "ade::PickEffort", "ade::IncreaseEffort", "ade::DecreaseEffort", "ade::CiteSelection"];

impl Workspace {
    fn session_command(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.tabs.get("chat").map(|open| open.view.clone()) else { return false };
        view.ask(Ask::Command(command.clone()), window, cx)
    }

    fn settings(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Settings(Some(at.into())), window, cx);
    }

    pub fn run(&mut self, command: &Command, window: &mut Window, cx: &mut Context<Self>) {
        let id = command.as_ref();
        if let Some(action) = id.strip_prefix("script.").and_then(|id| id.strip_suffix(".run")) {
            return self.run_script(action, window, cx);
        }
        if let Some(index) = id.strip_prefix("ade::JumpThread").and_then(|index| index.parse::<usize>().ok()) {
            if palette::shown(window, cx).is_some() {
                palette::pick(index - 1, window, cx);
            } else {
                self.sidebar.update(cx, |sidebar, cx| sidebar.run(command, window, cx));
            }
            return;
        }
        if self.desktop.update(cx, |desktop, cx| desktop.run(command, window, cx)) {
            return;
        }
        if SIDEBAR.contains(&id) {
            self.sidebar.update(cx, |sidebar, cx| sidebar.run(command, window, cx));
            return;
        }
        if THREAD.contains(&id) {
            if !self.session_command(command, window, cx) {
                self.problem("Open a conversation first.", window, cx);
            }
            return;
        }
        if QUIET.contains(&id) || id == "ade::PickModel" || id.starts_with("modelPicker.") {
            self.session_command(command, window, cx);
            return;
        }
        let chat = self.chat().cloned();
        match id {
            "ade::RecentThreadNext" => self.step_threads(1, window, cx),
            "ade::RecentThreadPrevious" => self.step_threads(-1, window, cx),
            "ade::FocusNextPane" => self.step_area(true, window, cx),
            "ade::FocusPreviousPane" => self.step_area(false, window, cx),
            "ade::Quit" => self.quit.update(cx, |quit, cx| quit.leave(cx)),
            "ade::ToggleBroadcast" => prefs::change(cx, |prefs| prefs.broadcast_mode = !prefs.broadcast_mode),
            "ade::NewSession" => self.start_thread(false, window, cx),
            "ade::NewScratchSession" => self.start_in(String::new(), None, window, cx),
            "ade::NewLocalSession" => match chat.filter(|chat| !is_scratch(&chat.project)) {
                None => self.start_in(String::new(), None, window, cx),
                Some(chat) if chat.remote_host.is_some() => self.problem("Open a local checkout first.", window, cx),
                Some(chat) if chat.branch.is_some() || chat.project != chat.cwd => {
                    self.new_session(data::Start::Beside { session: chat.id, branch: chat.branch.unwrap_or_default() }, None, window, cx);
                }
                Some(chat) => self.start_in(chat.cwd, Some(Vec::new()), window, cx),
            },
            "ade::ChooseWorkspace" => self.pick_workspace(Intent::Choose, window, cx),
            "ade::CycleWorkspace" => self.pick_workspace(Intent::Cycle, window, cx),
            "ade::PreviousWorktree" => self.pick_workspace(Intent::Previous, window, cx),
            "ade::BaseBranch" => self.pick_workspace(Intent::Base, window, cx),
            "ade::AddProject" => {
                self.drawer = false;
                palette::close(window, cx);
                projects::add(window, cx);
            }
            "ade::ScheduledTasks" | "ade::ShowSchedules" => self.settings("Scheduled tasks", window, cx),
            "ade::ShowHistory" => self.settings("/settings/projects#import-projects", window, cx),
            "ade::Appearance" => self.settings("Appearance", window, cx),
            "ade::Tools" => self.settings("Tools", window, cx),
            "ade::Providers" => self.settings("Providers", window, cx),
            "ade::Environments" => self.settings("Environments", window, cx),
            "ade::OpenSettings" => self.open_page(Page::Settings(None), window, cx),
            "ade::OpenWorkflows" => self.open_page(Page::Workflows, window, cx),
            "ade::ShowUsage" => self.open_page(Page::Usage, window, cx),
            "ade::ShowPullRequests" => self.open_page(Page::Forge(Forge::PullRequests, None), window, cx),
            "ade::ShowIssues" => self.open_page(Page::Forge(Forge::Issues, None), window, cx),
            "ade::ShowActivity" => self.open_page(Page::Activity, window, cx),
            "ade::ShowProjects" => self.open_page(Page::Projects, window, cx),
            "ade::OpenCliSession" => sessions::choose(sessions::Saved::Open, chat.map(|chat| chat.id), window, cx),
            "ade::CommandPalette" if palette::shown(window, cx) == Some(palette::Kind::Commands) => palette::close(window, cx),
            "ade::CommandPalette" => palette::open(palette::Kind::Commands, window, cx),
            "ade::JumpPalette" => palette::open(palette::Kind::Sessions, window, cx),
            "ade::QuickOpen" => palette::open(palette::Kind::Files, window, cx),
            "ade::SearchFiles" => palette::open(palette::Kind::Search, window, cx),
            "ade::SearchSessions" => palette::open(palette::Kind::Found, window, cx),
            "ade::ShowShortcuts" => keys::sheet(window, cx),
            "ade::MaximizePanel" => self.maximize(cx),
            "ade::PopOutTab" => {
                if let Some(chat) = chat.filter(|chat| Self::thread_windows(cx) || self.window_of(&chat.id).is_some()) {
                    self.toggle_window(chat.id, window, cx);
                }
            }
            "ade::ThreadDetails" => self.toggle_details(cx),
            "ade::NewPanelTab" => {
                if chat.is_some() {
                    if !self.is_open(Region::Right) {
                        self.toggle_dock(Region::Right, cx);
                    }
                    self.open_panel_menu(window, cx);
                }
            }
            "ade::CycleHost" => environments::pick(project_of(chat.as_ref()), Some(chat.and_then(|chat| chat.remote_host).unwrap_or_else(|| "local".into())), None, window, cx),
            "ade::EnvironmentPicker" => environments::pick(project_of(chat.as_ref()), None, None, window, cx),
            "ade::Handoff" => match chat {
                Some(chat) => environments::hand_off(chat.id, window, cx),
                None => self.problem("Open a conversation before continuing on another machine.", window, cx),
            },
            "ade::ToggleSidebar" => self.toggle_sidebar(window, cx),
            "ade::GoBack" => self.step_history(-1, window, cx),
            "ade::GoForward" => self.step_history(1, window, cx),
            "ade::OpenBrowser" => self.toggle_browser(window, cx),
            "ade::TogglePanel" => self.toggle_dock(Region::Right, cx),
            "ade::ShowFiles" => self.edit(|panes| panes.show(Tab::Files), cx),
            "ade::OpenFavoriteEditor" => self.open_editor(window, cx),
            "ade::ReviewChanges" => {
                let shown = self
                    .panes
                    .as_ref()
                    .and_then(|panes| panes.group_of("diff"))
                    .filter(|(region, group)| matches!(region, Region::Right | Region::Bottom) && self.is_open(*region) && group.shown() == Some(&Tab::Diff));
                match shown.map(|(region, _)| region) {
                    Some(region) => self.toggle_dock(region, cx),
                    None => self.edit(|panes| panes.show(Tab::Diff), cx),
                }
            }
            "terminal::FloatTerminal" => self.float_terminal(window, cx),
            "terminal::ToggleTerminal" => self.toggle_dock(Region::Bottom, cx),
            _ => self.tab_command(id, window, cx),
        }
    }

    fn run_script(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat().map(|chat| chat.id.clone()) else { return };
        let Some((_, held)) = &self.scripts else { return };
        let there = held.data(cx).is_some_and(|view| view.actions.iter().any(|action| action.id == id && !action.run_on_settle && !action.run_on_worktree_create));
        if there { projects::run(chat, id.into(), window, cx) } else { self.problem("This project has no manual action for that shortcut.", window, cx) }
    }

    /// Whether a turn runs in the chat. The conversation knows before the sidebar has read its row again.
    fn turn_runs(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.chat().map(|chat| chat.id.clone()) else { return false };
        let ground = ground(&id, false, window, cx).read(cx);
        let conversation = ground.conversation.read(cx);
        if conversation.loaded(cx) { ground.busy || conversation.working() } else { self.working(cx) }
    }

    fn pick_workspace(&mut self, intent: Intent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(intent, Intent::Base) && self.turn_runs(window, cx) {
            return self.problem("Wait for the current turn to finish before changing branches.", window, cx);
        }
        match self.chat().filter(|chat| data::is_local_project(chat)).map(|chat| chat.id.clone()) {
            Some(id) => projects::pick_workspace(id, intent, window, cx),
            None => self.problem("Open a local project first to choose a worktree.", window, cx),
        }
    }

    /// Shows the browser, or closes the dock it shows in.
    fn toggle_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .panes
            .as_ref()
            .and_then(|panes| panes.group_of("browser"))
            .filter(|(region, group)| *region != Region::Center && self.is_open(*region) && matches!(group.shown(), Some(Tab::Browser { .. })));
        match shown.map(|(region, _)| region) {
            Some(region) => {
                self.maximized &= region != Region::Right;
                self.edit(|panes| panes.open_dock(region, false), cx);
            }
            None => self.go(super::Go::Browser { url: None, remember: false }, window, cx),
        }
    }

    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = &self.panes else { return };
        let tab = self.focused_group(window, cx).and_then(|id| panes.group(id)).and_then(|group| group.shown()).cloned();
        let owner = match &tab {
            Some(tab) => self.place(tab),
            None => self.chat(),
        };
        let Some(owner) = owner.map(|owner| owner.id.clone()) else { return self.problem("Open a workspace before choosing an editor.", window, cx) };
        let file = match tab {
            Some(Tab::File { path, line, column, preview, .. }) => Some(OpenFile { path, line, column, preview }),
            Some(Tab::Files) => self.file.clone().filter(|(of, _)| *of == owner).map(|(_, file)| file),
            _ => None,
        };
        let opened = files::open_in_editor(&owner, file.as_ref(), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let said = match opened.await {
                Ok(true) => return,
                Ok(false) => "No compatible editor is installed for this workspace.".into(),
                Err(error) => error,
            };
            let _ = this.update_in(cx, |workspace, window, cx| workspace.problem(said, window, cx));
        })
        .detach();
    }

    /// The terminal in front, or a new one, goes to a window of its own.
    fn float_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = &self.panes else { return };
        let is_terminal = |tab: &&Tab| matches!(tab, Tab::Terminal { .. });
        let chat = self.chat_id();
        let focused = self.focused_group(window, cx).and_then(|id| panes.group(id)).and_then(|group| group.shown()).filter(is_terminal);
        let front = focused.or_else(|| panes.shown_groups().into_iter().filter_map(|group| group.shown()).find(|tab| is_terminal(tab) && self.place(tab).map(|session| &session.id) == chat.as_ref()));
        let tab = front.cloned().unwrap_or_else(|| terminal(&new_terminal(chat.as_deref())));
        self.maximized = false;
        self.edit(|panes| panes.show(tab.clone()), cx);
        self.sync(window, cx);
        self.detach(tab, window, cx);
    }

    /// The group the keyboard is in, else the chat's.
    pub fn focused_group(&self, window: &Window, cx: &gpui_kit::App) -> Option<Id> {
        let panes = self.panes.as_ref()?;
        let inside = self.tabs.iter().find(|(_, open)| open.ground.contains_focused(window, cx)).map(|(key, _)| key.clone());
        let on_tab = || self.chips.borrow().iter().find(|(_, chip)| chip.is_focused(window)).map(|(key, _)| key.clone());
        let group = |key: String| panes.group_of(&key).map(|(_, group)| group.id);
        inside.or_else(on_tab).and_then(group).or_else(|| group("chat".into()))
    }

    fn tab_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = self.panes.clone() else { return };
        let shown = panes.shown_groups();
        let at = self.focused_group(window, cx);
        let Some(group) = shown.iter().find(|group| Some(group.id) == at).or(shown.first()).copied() else { return };
        let front = group.shown().cloned();
        let (next, focus) = match id {
            "terminal::Previous" | "terminal::Next" => (panes.step_terminal(group.id, if id == "terminal::Next" { 1 } else { -1 }), None),
            "terminal::NewTerminal" | "terminal::Split" | "terminal::SplitVertical" => {
                let Some(current @ Tab::Terminal { .. }) = &front else { return self.new_terminal(None, Region::Bottom, cx) };
                let owner = self.place(current).map(|session| session.id.clone()).or_else(|| self.chat_id()).unwrap_or_else(|| "shell".into());
                let tab = terminal(&format!("{owner}-{}", fresh()));
                let key = tab_key(&tab);
                let next = panes.insert_beside(&tab_key(current), tab);
                let next = match id {
                    "terminal::Split" => next.split(&key, Zone::Right),
                    "terminal::SplitVertical" => next.split(&key, Zone::Bottom),
                    _ => next,
                };
                (next, Some(key))
            }
            "ade::NextTab" => (panes.step(group.id, 1), None),
            "ade::PreviousTab" => (panes.step(group.id, -1), None),
            "ade::PreviousRecentTab" => {
                let current = front.as_ref().map(tab_key);
                let Some(key) = self.recent.iter().find(|key| Some(*key) != current.as_ref()).cloned() else { return };
                let Some(tab) = panes.all_tabs().into_iter().find(|tab| tab_key(tab) == key).cloned() else { return };
                (panes.show(tab), Some(key))
            }
            "ade::CloseTab" | "ade::CloseOtherTabs" => {
                let close = if id == "ade::CloseTab" { Close::One } else { Close::Others };
                let tabs = front.map(|tab| selection::targets(group, &tab, self.selection.as_ref(), close));
                return self.request_close(tabs.unwrap_or_default(), window, cx);
            }
            "ade::ReopenClosedTab" => return self.reopen(window, cx),
            "ade::SplitRight" | "ade::SplitDown" => {
                let Some(key) = front.as_ref().map(tab_key) else { return };
                (panes.split(&key, if id == "ade::SplitRight" { Zone::Right } else { Zone::Bottom }), Some(key))
            }
            _ => return,
        };
        self.selection = None;
        let landed = focus.or_else(|| next.group(group.id).and_then(|group| group.shown()).map(tab_key));
        self.change(next, cx);
        if let Some(key) = landed {
            self.visited(&key, cx);
            self.focus_tab(&key, cx);
        }
    }

    /// F6: the sidebar, the conversation, its composer, then the other panes, or the two parts of the settings in
    /// their modal. An area gives the keyboard back to what had it there last.
    fn step_area(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if dialog::any_open(window, cx) {
            return;
        }
        self.remember_focus(window, cx);
        // The sidebar, when it shows, is the first stop.
        let list = usize::from(self.sidebar_shown(window, cx) && self.open_modal().is_none());
        let mut stops: Vec<Area> = Vec::new();
        if list == 1 {
            stops.push(Area { within: self.sidebar.read(cx).focus_handle(cx), first: None });
        }
        let mut titled = None;
        if let Some(page) = self.open_modal().map(|modal| &modal.page).or(self.page.as_ref()) {
            match page.view.clone().downcast::<settings::SettingsPage>() {
                Ok(settings) => stops.extend(settings.read(cx).areas(cx)),
                Err(_) => stops.push(Area { within: page.focus.clone(), first: Some(page.focus.clone()) }),
            }
        } else if let Some(panes) = &self.panes {
            let mut keys: Vec<String> = panes.shown_groups().iter().filter_map(|group| group.shown()).map(tab_key).collect();
            keys.sort_by_key(|key| key != "chat");
            for key in keys {
                let Some(open) = self.tabs.get(&key).filter(|open| open.is_shown()) else { continue };
                if self.chip(&key, cx).is_focused(window) {
                    titled = Some(stops.len());
                }
                let areas = open.view.areas(cx);
                let whole = areas.is_empty().then(|| Area { within: open.ground.clone(), first: Some(open.view.focus(cx)) });
                stops.extend(areas.into_iter().chain(whole));
            }
        }
        if stops.is_empty() {
            return;
        }
        let holds = |area: &Area| area.within.contains_focused(window, cx) || area.first.as_ref().is_some_and(|first| first.contains_focused(window, cx));
        let to = match (stops.iter().position(holds).or(titled), forward) {
            (Some(from), true) => (from + 1) % stops.len(),
            (Some(from), false) => (from + stops.len() - 1) % stops.len(),
            (None, true) => 0,
            (None, false) => stops.len() - 1,
        };
        let Area { within, first } = &stops[to];
        let last = self.focused.iter().filter_map(|last| last.upgrade()).find(|last| within.contains(last, window) && (last != within || first.as_ref() == Some(within)));
        match last.as_ref().or(first.as_ref()) {
            Some(handle) => handle.focus(window, cx),
            None if to < list => self.sidebar.update(cx, |sidebar, cx| sidebar.take_keyboard(window, cx)),
            None => {
                within.focus(window, cx);
                window.focus_next(cx);
                if !within.contains_focused(window, cx) {
                    within.focus(window, cx);
                }
            }
        }
    }

    /// Notes what has the keyboard before a press may move it, for the way back to its area with F6.
    pub fn remember_focus(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(now) = window.focused(cx).map(|now| now.downgrade()) else { return };
        if self.focused.first() != Some(&now) {
            self.focused.retain(|last| *last != now && last.upgrade().is_some());
            self.focused.insert(0, now);
        }
    }
}
