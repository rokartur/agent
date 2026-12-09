//! The jump palette (mod+j): every session with its live status, narrowed by chips, and a "new worktree" row. The command
//! palette (mod+k): sessions, projects, commands and settings. Each row carries the action it runs, dispatched from the
//! palette's search field, so the window's handlers run it as they run the same key.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::base::Selectable as _;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::keys;
use crate::session::Status;
use crate::store::{SessionMeta, Settings, Store, ToolCalls};
use crate::ui::arc::{self, Variant};
use crate::ui::sidebar::{self, Sidebar};

/// Shows the session `id`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = ade, no_json)]
pub struct OpenSession {
    pub id: SharedString,
}

/// A new session in `project`, placed as mod+n places one.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = ade, no_json)]
pub struct NewSessionIn {
    pub project: SharedString,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = ade, no_json)]
pub struct ChangeSetting(pub Setting);

/// A choice of the settings menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    EnterSends(bool),
    ResumeOnStart(bool),
    ReleaseAfter(u64),
    ToolCalls(ToolCalls),
}

actions!(ade, [JumpPalette, CommandPalette, ShowShortcuts, NewWorktree]);

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Jump,
    Commands,
}

/// A pick, an Escape on an empty query or a click outside: the palette is done.
pub struct Dismissed;

impl EventEmitter<Dismissed> for Palette {}

pub struct Palette {
    pub kind: Kind,
    state: Entity<CommandState>,
    sidebar: Entity<Sidebar>,
    store: Rc<RefCell<Store>>,
    /// The shown session's project when it is a repository: the jump palette offers a new worktree there.
    worktree_project: Option<SharedString>,
    /// The shown project's settings, for the check marks.
    settings: Settings,
    filter: Filter,
    _sidebar: Subscription,
}

/// The jump palette's chips: one status, agent and project at most.
#[derive(Default)]
struct Filter {
    status: Option<Status>,
    agent: Option<String>,
    project: Option<String>,
}

impl Palette {
    pub fn new(kind: Kind, sidebar: Entity<Sidebar>, store: Rc<RefCell<Store>>, worktree_project: Option<SharedString>, settings: Settings, window: &mut Window, cx: &mut Context<Palette>) -> Palette {
        let state = cx.new(|cx| CommandState::new(window, cx));
        // The sidebar notifies when a session's status changes, so the rows follow it while the palette is open.
        let observed = cx.observe(&sidebar, |_, _, cx| cx.notify());
        Palette { kind, state, sidebar, store, worktree_project, settings, filter: Filter::default(), _sidebar: observed }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.state.update(cx, |state, cx| state.focus(window, cx));
    }

    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.state.focus_handle(cx).contains_focused(window, cx)
    }

    fn set_filter(&mut self, change: impl FnOnce(&mut Filter), window: &mut Window, cx: &mut Context<Palette>) {
        change(&mut self.filter);
        self.focus(window, cx);
        cx.notify();
    }

    /// None when no category has two values to choose between.
    fn chips(&self, rows: &[Row], cx: &mut Context<Palette>) -> Option<Div> {
        let mut statuses: Vec<Status> = rows.iter().map(|row| row.status).collect();
        statuses.sort();
        statuses.dedup();
        let mut agents: Vec<String> = rows.iter().map(|row| row.agent.clone()).collect();
        agents.sort();
        agents.dedup();
        let mut projects: Vec<String> = rows.iter().map(|row| row.project.clone()).collect();
        projects.sort();
        projects.dedup();
        let mut chips = Vec::new();
        // A category with one value narrows nothing; a chosen one stays so it can be cleared.
        if statuses.len() > 1 || self.filter.status.is_some() {
            for status in statuses {
                let chosen = self.filter.status == Some(status);
                chips.push(
                    chip(format!("chip-status-{}", status.label()), status.label(), chosen)
                        .on_click(cx.listener(move |this, _, window, cx| this.set_filter(move |filter| filter.status = (!chosen).then_some(status), window, cx))),
                );
            }
        }
        if agents.len() > 1 || self.filter.agent.is_some() {
            for agent in agents {
                let chosen = self.filter.agent.as_ref() == Some(&agent);
                chips.push(chip(format!("chip-agent-{agent}"), &agent, chosen).on_click(cx.listener(move |this, _, window, cx| {
                    let agent = agent.clone();
                    this.set_filter(move |filter| filter.agent = (!chosen).then_some(agent), window, cx)
                })));
            }
        }
        if projects.len() > 1 || self.filter.project.is_some() {
            for project in projects {
                let chosen = self.filter.project.as_ref() == Some(&project);
                chips.push(chip(format!("chip-project-{project}"), &project, chosen).on_click(cx.listener(move |this, _, window, cx| {
                    let project = project.clone();
                    this.set_filter(move |filter| filter.project = (!chosen).then_some(project), window, cx)
                })));
            }
        }
        (!chips.is_empty()).then(|| h_flex().flex_wrap().gap_1().px_2().pt_2().children(chips))
    }

    fn command_groups(&self, rows: Vec<Row>) -> Vec<CommandGroup> {
        let sessions = CommandGroup::new().label("Sessions").items(rows.into_iter().map(session_item));
        if self.kind == Kind::Jump {
            let create = self
                .worktree_project
                .as_ref()
                .map(|project| CommandGroup::new().item(CommandItem::new().label(format!("New worktree in {project}")).icon(IconName::Plus).action(Box::new(NewWorktree))));
            return std::iter::once(sessions).chain(create).collect();
        }
        let projects = crate::ui::projects::named(&self.store.borrow())
            .into_iter()
            .map(|(name, path)| CommandItem::new().label(format!("New session in {name}")).keywords([path.clone()]).action(Box::new(NewSessionIn { project: path.into() })));
        let commands = keys::COMMANDS.iter().filter(|command| command.context.is_none()).map(|command| CommandItem::new().label(command.title).action((command.action)()));
        let settings = setting_choices(&self.settings).into_iter().map(|(label, checked, setting)| CommandItem::new().label(label).checked(checked).action(Box::new(ChangeSetting(setting))));
        vec![sessions, CommandGroup::new().label("Projects").items(projects), CommandGroup::new().label("Commands").items(commands), CommandGroup::new().label("Settings").items(settings)]
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Palette>) -> impl IntoElement {
        let root = self.store.borrow().root.clone();
        let all: Vec<Row> = self.sidebar.read(cx).rows().into_iter().map(|(meta, status)| Row::new(meta, status, &root)).collect();
        let jump = self.kind == Kind::Jump;
        let chips = if jump { self.chips(&all, cx) } else { None };
        let filter = &self.filter;
        let rows: Vec<Row> = all
            .into_iter()
            .filter(|row| {
                !jump
                    || (filter.status.is_none_or(|status| status == row.status)
                        && filter.agent.as_ref().is_none_or(|agent| *agent == row.agent)
                        && filter.project.as_ref().is_none_or(|project| *project == row.project))
            })
            .collect();
        let palette = cx.entity().downgrade();
        let dismiss = move |cx: &mut App| {
            let _ = palette.update(cx, |_, cx| cx.emit(Dismissed));
        };
        let on_cancel = dismiss.clone();
        let placeholder = if jump { "Jump to a session" } else { "Type a command or search" };
        let command = Command::new(&self.state)
            .large()
            .bordered(false)
            .max_h(px(420.))
            .placeholder(placeholder)
            .empty(|_, _, cx| div().p_4().text_sm().text_color(cx.theme().muted_foreground).child("Nothing matches."))
            .on_confirm(move |_, _, cx| dismiss(cx))
            .on_cancel(move |_, cx| on_cancel(cx));
        let command = self.command_groups(rows).into_iter().fold(command, Command::group);
        let theme = cx.theme();
        v_flex()
            .id(if jump { "jump-palette" } else { "command-palette" })
            .test_support()
            .w(px(560.))
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow(arc::floating_shadow(cx))
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Dismissed)))
            .children(chips)
            .child(command)
    }
}

/// A session as the palette lists it.
struct Row {
    meta: SessionMeta,
    status: Status,
    agent: String,
    project: String,
}

impl Row {
    fn new(meta: SessionMeta, status: Status, root: &Path) -> Row {
        let agent = sidebar::agent_of(&meta).to_string();
        let project = crate::ui::projects::label_of(meta.project(), root);
        Row { meta, status, agent, project }
    }
}

fn session_item(row: Row) -> CommandItem {
    let title = sidebar::title(&row.meta);
    let (status, detail) = (row.status, format!("{} / {}", row.project, row.agent));
    CommandItem::new().label(title.clone()).keywords([status.label().to_string(), row.agent, row.project]).action(Box::new(OpenSession { id: row.meta.id.into() })).child(move |_, cx| {
        let muted = cx.theme().muted_foreground;
        h_flex()
            .w_full()
            .gap_2()
            .child(sidebar::glyph(status, cx))
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .child(div().flex_none().text_xs().text_color(muted).child(status.label()))
            .child(div().flex_none().max_w(px(180.)).truncate().text_xs().text_color(muted).child(detail.clone()))
    })
}

fn chip(id: String, label: &str, chosen: bool) -> gpui_kit::component::button::Button {
    arc::button(SharedString::from(id), Variant::Ghost, label.to_string()).xsmall().selected(chosen)
}

/// The settings menu's choices as (label, chosen, choice).
fn setting_choices(settings: &Settings) -> Vec<(String, bool, Setting)> {
    let mut choices = vec![
        ("Enter sends, shift-enter adds a line".to_string(), settings.enter_sends, Setting::EnterSends(true)),
        ("cmd-enter sends, Enter adds a line".to_string(), !settings.enter_sends, Setting::EnterSends(false)),
        ("Resume interrupted sessions on start".to_string(), settings.resume_on_start, Setting::ResumeOnStart(!settings.resume_on_start)),
    ];
    for (label, minutes) in [("5 minutes", 5), ("30 minutes", 30), ("2 hours", 120), ("24 hours", 1440)] {
        choices.push((format!("Release an idle agent after {label}"), settings.hibernate_minutes == minutes, Setting::ReleaseAfter(minutes)));
    }
    for (label, choice) in [("Show all", ToolCalls::All), ("Hide successful", ToolCalls::Failed), ("Hide all", ToolCalls::None), ("Zen: messages only", ToolCalls::Zen)] {
        choices.push((format!("Tool calls: {label}"), settings.tool_calls == choice, Setting::ToolCalls(choice)));
    }
    choices
}

/// The shortcut sheet: every command by where it works, with its key under `overrides`.
pub fn open_shortcuts(overrides: keys::Overrides, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog: Dialog, _, cx| {
        let os = cx.platform_info().os;
        let theme = cx.theme();
        let mut contexts: Vec<Option<&str>> = Vec::new();
        for command in keys::COMMANDS {
            if !contexts.contains(&command.context) {
                contexts.push(command.context);
            }
        }
        let mut sheet = v_flex().id("shortcuts").test_support().gap_3().max_h(px(480.)).overflow_y_scroll();
        for context in contexts {
            let rows = keys::COMMANDS.iter().filter(|command| command.context == context).map(|command| {
                let strokes = keys::key(command, &overrides).map(|key| key.split_whitespace().filter_map(|stroke| Keystroke::parse_with_os(stroke, os).ok()).map(Kbd::new).collect::<Vec<_>>());
                h_flex().id(SharedString::from(format!("shortcut-{}", command.id()))).test_support().justify_between().gap_4().text_sm().child(command.title).child(match strokes {
                    Some(strokes) => h_flex().gap_1().children(strokes).into_any_element(),
                    None => div().text_color(theme.muted_foreground).child("None").into_any_element(),
                })
            });
            let heading = div().text_xs().font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(context.unwrap_or("Window"));
            sheet = sheet.child(v_flex().gap_1().child(heading).children(rows));
        }
        dialog.title("Keyboard shortcuts").w(px(520.)).child(sheet)
    });
}
