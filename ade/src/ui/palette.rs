//! The jump palette (mod+j): every session with its live status, narrowed by chips, and a "new worktree" row. The command
//! palette (mod+k): sessions, projects, commands and settings. Each row carries the action it runs, dispatched from the
//! palette's search field, so the window's handlers run it as they run the same key.

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::Selectable as _;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::keys;
use crate::session::Status;
use crate::store::{SessionMeta, Settings, Store, ToolCalls};
use crate::ui::files::OpenFile;
use crate::ui::sidebar::{self, Sidebar};
use crate::ui::{self, Variant};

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

actions!(ade, [JumpPalette, CommandPalette, ShowShortcuts, NewWorktree, QuickOpen, SearchFiles, SearchSessions]);

/// A content search lists this many lines at most.
const FOUND_LIMIT: usize = 200;
/// Quick open lists this many files at most.
const FILES_SHOWN: usize = 50;
/// Typing pauses this long before `git grep` runs.
const SEARCH_DELAY: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Jump,
    Commands,
    /// Quick open: the folder's files by a fuzzy match of their path.
    Files,
    /// The lines of the folder's files that hold the query.
    Search,
    /// The sessions whose prompts or replies hold the query, closed ones too.
    Sessions,
}

/// A line `git grep` found: its file, 1-based line number and text. A session search's `path` is the session id.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub line: u32,
    pub text: String,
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
    /// The folder quick open and search read.
    cwd: PathBuf,
    files: Vec<String>,
    found: Result<Vec<Found>, String>,
    _search: Option<Task<()>>,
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
        Palette { kind, state, sidebar, store, worktree_project, settings, filter: Filter::default(), cwd: PathBuf::new(), files: Vec::new(), found: Ok(Vec::new()), _search: None, _sidebar: observed }
    }

    /// Quick open and search read `cwd`: quick open lists its files now, off the UI thread.
    pub fn read_folder(&mut self, cwd: PathBuf, cx: &mut Context<Palette>) {
        self.cwd = cwd.clone();
        if self.kind != Kind::Files {
            return;
        }
        let listed = cx.background_spawn(async move { crate::ui::files::list(&cwd) });
        self._search = Some(cx.spawn(async move |this, cx| {
            let files = listed.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.files = files;
                cx.notify();
            });
        }));
    }

    /// Runs `git grep`, or the session scan, for `query` once typing pauses; a newer query drops the older search.
    fn search(&mut self, query: String, cx: &mut Context<Palette>) {
        if !matches!(self.kind, Kind::Search | Kind::Sessions) {
            cx.notify();
            return;
        }
        let cwd = self.cwd.clone();
        let sessions = (self.kind == Kind::Sessions).then(|| self.store.borrow().root.clone());
        self._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let found = match sessions {
                _ if query.trim().is_empty() => Ok(Vec::new()),
                Some(root) => Ok(cx.background_spawn(async move { crate::store::search_sessions(&root, &query) }).await.into_iter().map(|(id, text)| Found { path: id, line: 0, text }).collect()),
                None => cx.background_spawn(async move { grep(&cwd, &query) }).await,
            };
            let _ = this.update(cx, |this, cx| {
                this.found = found;
                cx.notify();
            });
        }));
    }

    fn file_items(&self, query: &str) -> Vec<CommandItem> {
        let mut ranked: Vec<(i64, &String)> = self.files.iter().filter_map(|path| Some((fuzzy(query, path)?, path))).collect();
        ranked.sort_by(|(a, a_path), (b, b_path)| b.cmp(a).then(a_path.cmp(b_path)));
        ranked
            .into_iter()
            .take(FILES_SHOWN)
            .map(|(_, path)| {
                let (folder, name) = path.rsplit_once('/').map_or(("", path.as_str()), |(folder, name)| (folder, name));
                let (folder, name) = (SharedString::from(folder.to_string()), SharedString::from(name.to_string()));
                CommandItem::new().label(path.clone()).action(Box::new(OpenFile { path: path.clone().into(), line: 0 })).child(move |_, cx| {
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(div().flex_none().child(name.clone()))
                        .child(div().flex_1().min_w_0().truncate().text_xs().text_color(cx.theme().muted_foreground).child(folder.clone()))
                })
            })
            .collect()
    }

    /// Newest first, as the jump palette lists them.
    fn session_hit_items(&self, query: &str) -> Vec<CommandItem> {
        let Ok(found) = &self.found else { return Vec::new() };
        let sessions = self.store.borrow().sessions();
        let hits = sessions.into_iter().filter_map(|meta| Some((found.iter().find(|hit| hit.path == meta.id)?, meta)));
        hits.take(FOUND_LIMIT)
            .map(|(hit, meta)| {
                let title = sidebar::title(&meta);
                let text = hit.text.clone();
                let ranges = matches(&text, query);
                CommandItem::new().label(title.clone()).action(Box::new(OpenSession { id: meta.id.into() })).child(move |_, cx| {
                    let theme = cx.theme();
                    let highlight = HighlightStyle { background_color: Some(theme.warning.opacity(0.3)), ..Default::default() };
                    let line = StyledText::new(text.clone()).with_highlights(ranges.iter().map(|range| (range.clone(), highlight)));
                    v_flex().w_full().min_w_0().child(div().truncate().text_xs().text_color(theme.muted_foreground).child(title.clone())).child(div().truncate().text_sm().child(line))
                })
            })
            .collect()
    }

    fn found_items(&self, query: &str) -> Vec<CommandItem> {
        let Ok(found) = &self.found else { return Vec::new() };
        found
            .iter()
            .map(|found| {
                let place = SharedString::from(format!("{}:{}", found.path, found.line));
                let text = found.text.trim().to_string();
                let ranges = matches(&text, query);
                CommandItem::new().label(place.clone()).action(Box::new(OpenFile { path: found.path.clone().into(), line: found.line.saturating_sub(1) })).child(move |_, cx| {
                    let theme = cx.theme();
                    let highlight = HighlightStyle { background_color: Some(theme.warning.opacity(0.3)), ..Default::default() };
                    let line = StyledText::new(text.clone()).with_highlights(ranges.iter().map(|range| (range.clone(), highlight)));
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .child(div().truncate().text_xs().text_color(theme.muted_foreground).child(place.clone()))
                        .child(div().truncate().font_family(theme.mono_font_family.clone()).text_sm().child(line))
                })
            })
            .collect()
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
        let (id, placeholder) = match self.kind {
            Kind::Jump => ("jump-palette", "Jump to a session"),
            Kind::Commands => ("command-palette", "Type a command or search"),
            Kind::Files => ("files-palette", "Open a file by name"),
            Kind::Search => ("search-palette", "Search the folder's files"),
            Kind::Sessions => ("sessions-palette", "Search every session's prompts and replies"),
        };
        let empty: SharedString = match &self.found {
            Err(error) if self.kind == Kind::Search => error.clone().into(),
            _ => "Nothing matches.".into(),
        };
        let command = Command::new(&self.state)
            .large()
            .bordered(false)
            .max_h(px(420.))
            .placeholder(placeholder)
            .empty(move |_, _, cx| div().p_4().text_sm().text_color(cx.theme().muted_foreground).child(empty.clone()))
            .on_confirm(move |_, _, cx| dismiss(cx))
            .on_cancel(move |_, cx| on_cancel(cx));
        let command = match self.kind {
            Kind::Jump | Kind::Commands => self.command_groups(rows).into_iter().fold(command, Command::group),
            Kind::Files | Kind::Search | Kind::Sessions => {
                let query = self.state.read(cx).query(cx).to_string();
                let items = match self.kind {
                    Kind::Files => self.file_items(&query),
                    Kind::Sessions => self.session_hit_items(&query),
                    _ => self.found_items(&query),
                };
                let palette = cx.entity().downgrade();
                command
                    .filterable(false)
                    .on_query(move |query, _, cx| {
                        let query = query.to_string();
                        let _ = palette.update(cx, |palette, cx| palette.search(query, cx));
                    })
                    .items(items)
            }
        };
        let theme = cx.theme();
        v_flex()
            .id(id)
            .test_support()
            .w(px(560.))
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow(ui::floating_shadow(cx))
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

/// A score when each character of `query` (spaces left out) comes in order in `path`, case aside: higher for runs, for
/// word starts and for the file name, lower for a longer path. None when one is missing.
fn fuzzy(query: &str, path: &str) -> Option<i64> {
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    let mut score = -(path.len() as i64) / 8;
    let mut chars = path.char_indices().peekable();
    let (mut previous, mut last) = (None::<char>, None::<usize>);
    for wanted in query.chars().filter(|char| !char.is_whitespace()) {
        loop {
            let (ix, char) = chars.next()?;
            let before = previous.replace(char);
            if !char.eq_ignore_ascii_case(&wanted) {
                continue;
            }
            score += 1;
            if last.is_some_and(|last| last + 1 == ix) {
                score += 6;
            }
            if before.is_none_or(|before| matches!(before, '/' | '_' | '-' | '.' | ' ')) {
                score += 4;
            }
            if ix >= name {
                score += 2;
            }
            last = Some(ix);
            break;
        }
    }
    Some(score)
}

/// The byte ranges of `text` that hold `query`, case aside.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.trim();
    if query.is_empty() || !query.is_ascii() {
        return Vec::new();
    }
    let lower = text.to_ascii_lowercase();
    let query = query.to_ascii_lowercase();
    lower.match_indices(&query).map(|(start, found)| start..start + found.len()).collect()
}

/// The lines of the folder's tracked and untracked files that hold `query`, case aside, `FOUND_LIMIT` at most.
pub fn grep(cwd: &Path, query: &str) -> Result<Vec<Found>, String> {
    let output = crate::workspace::git_raw(cwd, &["grep", "-n", "-z", "-I", "-i", "--untracked", "--fixed-strings", "--max-count=20", "-e", query.trim(), "--"])?;
    // 1: nothing found.
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines().take(FOUND_LIMIT) {
        let mut fields = line.splitn(3, '\0');
        let (Some(path), Some(number), Some(text)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let Ok(number) = number.parse() else { continue };
        found.push(Found { path: path.to_string(), line: number, text: text.to_string() });
    }
    Ok(found)
}

fn chip(id: String, label: &str, chosen: bool) -> gpui_kit::component::button::Button {
    ui::button(SharedString::from(id), Variant::Ghost, label.to_string()).xsmall().selected(chosen)
}

/// The settings menu's choices as (label, chosen, choice).
fn setting_choices(settings: &Settings) -> Vec<(String, bool, Setting)> {
    let mut choices = vec![
        ("Enter sends, Shift-Enter adds a line".to_string(), settings.enter_sends, Setting::EnterSends(true)),
        (format!("{}Enter sends, Enter adds a line", crate::keys::MOD), !settings.enter_sends, Setting::EnterSends(false)),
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

#[cfg(test)]
mod tests {
    use super::{Found, fuzzy, grep, matches};

    #[test]
    fn quick_open_ranks_the_file_name_and_runs_first() {
        let paths = ["src/domain/rules.rs", "src/main.rs", "docs/maintenance.md", "Cargo.toml"];
        let mut ranked: Vec<(i64, &str)> = paths.iter().filter_map(|path| Some((fuzzy("mainrs", path)?, *path))).collect();
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        assert_eq!(ranked.first().map(|(_, path)| *path), Some("src/main.rs"), "{ranked:?}");
        assert!(fuzzy("mainrs", "Cargo.toml").is_none());
        assert!(fuzzy("CARGO", "Cargo.toml").is_some(), "case counted");
        assert!(fuzzy("src main", "src/main.rs").is_some(), "a space counted");
    }

    #[test]
    fn a_search_lists_each_line_with_its_file_and_number() {
        let repo = crate::workspace::test_support::repo("m11-grep");
        std::fs::write(repo.join("notes.txt"), "alpha\nthe Needle here\n").unwrap();
        let found = grep(&repo, "needle").unwrap();
        assert_eq!(found, [Found { path: "notes.txt".into(), line: 2, text: "the Needle here".into() }]);
        assert_eq!(grep(&repo, "absent").unwrap(), []);
        assert_eq!(matches("the Needle and needle", "needle"), [4..10, 15..21]);
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }
}
