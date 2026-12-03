use super::render::CURSOR;
use super::*;
use crate::serve::{Shown, State};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Activity {
    Working,
    /// A permission prompt or a question waits for the user.
    NeedsYou,
    /// The turn ended while a background shell, subagent or workflow still runs.
    Background,
    Ready,
    Inactive,
}

const BACKGROUND: Style = Style::rgb(0xb48cff);

impl Activity {
    fn label(self) -> &'static str {
        match self {
            Activity::Working => "Working",
            Activity::NeedsYou => "Needs you",
            Activity::Background => "Background",
            Activity::Ready => "Ready",
            Activity::Inactive => "Inactive",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Activity::Working => "●",
            Activity::NeedsYou => "?",
            Activity::Background => "◐",
            Activity::Ready => "◉",
            Activity::Inactive => "○",
        }
    }

    fn style(self) -> Style {
        match self {
            Activity::Working => OK,
            Activity::NeedsYou => WARN,
            Activity::Background => BACKGROUND,
            Activity::Ready => SYSTEM,
            Activity::Inactive => MUTED,
        }
    }

    /// The status column's pill: the activity's color on a dark tint of it.
    fn pill(self) -> Span {
        let bg = match self {
            Activity::Working => 22,
            Activity::NeedsYou => 58,
            Activity::Background => 54,
            Activity::Ready => 17,
            Activity::Inactive => 235,
        };
        span(format!(" {} {} ", self.glyph(), self.label()), self.style().on(bg))
    }

    /// A live session's activity from what its server shows; `busy` covers a server that writes no `Shown`.
    fn of_live(shown: &Shown, busy: bool) -> Activity {
        match shown.state {
            State::Waiting => Activity::NeedsYou,
            State::Working => Activity::Working,
            State::Background => Activity::Background,
            State::Ready if busy => Activity::Working,
            State::Ready => Activity::Ready,
        }
    }
}

/// The sessions screen's filter tabs, in order; None shows all.
const FILTERS: [Option<Activity>; 6] = [None, Some(Activity::Working), Some(Activity::NeedsYou), Some(Activity::Background), Some(Activity::Ready), Some(Activity::Inactive)];

/// What Enter on a row does.
#[derive(Clone)]
pub(super) enum Open {
    Here,
    Attach(u32),
    View(Arc<Run>),
    Resume(String),
}

pub(super) struct SessionRow {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) cwd: String,
    pub(super) activity: Activity,
    pub(super) modified: SystemTime,
    /// 0 for a session, 1 for one it started or its subagent, and so on.
    pub(super) depth: usize,
    pub(super) open: Open,
    pub(super) turns: usize,
    pub(super) prompt: String,
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
    /// What a live session asks or runs in the background; empty otherwise.
    pub(super) detail: String,
    /// The session the user last left, to return to.
    pub(super) left: bool,
    /// Changed today, running, or the one just left: shown without a search.
    pub(super) recent: bool,
}

/// The rows the screen lists: whole trees with a recent row, or with `search` set every tree with a row whose title,
/// prompt, folder or id holds it; then only the rows of activity `FILTERS[filter]`.
pub(super) fn visible<'a>(rows: &'a [SessionRow], filter: usize, search: Option<&str>) -> Vec<&'a SessionRow> {
    let query = search.map(str::to_lowercase);
    let wanted = |row: &&SessionRow| match &query {
        None => row.recent,
        Some(query) => [&row.title, &row.prompt, &row.cwd, &row.id].iter().any(|text| text.to_lowercase().contains(query.as_str())),
    };
    let mut shown = Vec::new();
    let mut start = 0;
    for end in 1..=rows.len() {
        if end < rows.len() && rows[end].depth > 0 {
            continue;
        }
        let tree = &rows[start..end];
        if tree.iter().any(|row| wanted(&row)) {
            shown.extend(tree.iter().filter(|row| FILTERS[filter].is_none_or(|activity| row.activity == activity)));
        }
        start = end;
    }
    shown
}

/// Local midnight, for what "today" lists.
fn start_of_today() -> SystemTime {
    let now = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let seconds = now as libc::time_t;
    // SAFETY: tm is plain data, filled by the call from a valid time_t.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    #[cfg(unix)]
    unsafe {
        libc::localtime_r(&seconds, &mut tm)
    };
    #[cfg(windows)]
    unsafe {
        libc::localtime_s(&mut tm, &seconds)
    };
    let into_day = (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec) as u64;
    std::time::UNIX_EPOCH + Duration::from_secs(now.saturating_sub(into_day))
}

/// Every saved session as a tree: grouped by folder, newest first, each followed by the sessions it started and its subagents.
/// `saved` is `Session::list_all`, newest first; `runs` are this session's subagents.
/// `live` pairs each other running session with what its server shows; `current_shown` is this session's.
pub(super) fn session_rows(saved: &[SessionInfo], live: &[(Peer, Shown)], current: &str, current_shown: &Shown, runs: &[Arc<Run>]) -> Vec<SessionRow> {
    let parent_of = |info: &SessionInfo| -> Option<String> {
        if info.parent.is_some() {
            return info.parent.clone();
        }
        let (peer, _) = live.iter().find(|(peer, _)| peer.session == info.id).filter(|(peer, _)| !peer.started_by.is_empty())?;
        live.iter().find(|(starter, _)| starter.first_session == peer.started_by).map(|(starter, _)| starter.session.clone())
    };
    let parents: Vec<Option<String>> = saved.iter().map(|info| parent_of(info).filter(|parent| saved.iter().any(|s| s.id == *parent))).collect();
    let mut folders: Vec<&str> = Vec::new();
    for (info, parent) in saved.iter().zip(&parents) {
        if parent.is_none() && !folders.contains(&info.cwd.as_str()) {
            folders.push(&info.cwd);
        }
    }
    let today = start_of_today();
    let mut rows = Vec::new();
    for folder in folders {
        for (index, info) in saved.iter().enumerate() {
            if parents[index].is_none() && info.cwd == folder {
                push_tree(&mut rows, saved, &parents, index, 0, &Open::Here, live, current, current_shown, runs, today);
            }
        }
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn push_tree(
    rows: &mut Vec<SessionRow>,
    saved: &[SessionInfo],
    parents: &[Option<String>],
    index: usize,
    depth: usize,
    parent_open: &Open,
    live: &[(Peer, Shown)],
    current: &str,
    current_shown: &Shown,
    runs: &[Arc<Run>],
    today: SystemTime,
) {
    let info = &saved[index];
    let run = runs.iter().find(|run| run.state.lock().unwrap().session.as_deref().is_some_and(|path| Path::new(path).file_stem().is_some_and(|stem| *stem == *info.id)));
    let (activity, open, shown) = if info.id == current {
        (Activity::of_live(current_shown, false), Open::Here, Some(current_shown))
    } else if let Some((peer, shown)) = live.iter().find(|(peer, _)| peer.session == info.id) {
        (Activity::of_live(shown, peer.busy), Open::Attach(peer.pid), Some(shown))
    } else if let Some(run) = run {
        (if run.is_running() { Activity::Working } else { Activity::Inactive }, Open::View(run.clone()), None)
    } else if info.parent.is_some() {
        // Another session's subagent: no run here to view, so Enter opens the session it belongs to.
        (Activity::Inactive, parent_open.clone(), None)
    } else {
        (Activity::Inactive, Open::Resume(info.id.clone()), None)
    };
    // Session files are written by any process of this user, so their text could carry escape codes.
    let printable = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
    let title = printable(info.name.as_deref().unwrap_or(&info.title));
    let prompt = info.prompt.split('\n').map(printable).collect::<Vec<_>>().join("\n");
    rows.push(SessionRow {
        id: info.id.clone(),
        title,
        cwd: printable(&info.cwd),
        activity,
        modified: info.modified,
        depth,
        open: open.clone(),
        turns: info.turns,
        prompt,
        model: info.model.as_deref().map(printable),
        effort: info.effort.as_deref().map(printable),
        left: false,
        recent: info.modified >= today || activity != Activity::Inactive,
        detail: shown.filter(|_| matches!(activity, Activity::NeedsYou | Activity::Background)).map_or_else(String::new, |shown| printable(&shown.detail)),
    });
    for child in 0..saved.len() {
        if parents[child].as_deref() == Some(info.id.as_str()) {
            push_tree(rows, saved, parents, child, depth + 1, &open, live, current, current_shown, runs, today);
        }
    }
}

impl App {
    pub(super) fn open_sessions_screen(&mut self) {
        let saved = Session::list_all(&self.sessions_dir);
        let live: Vec<_> = crate::serve::live(&self.home)
            .into_iter()
            .map(|peer| {
                let shown = crate::serve::shown(&self.home, peer.pid);
                (peer, shown)
            })
            .collect();
        let runs = self.subagents.lock().unwrap().list.clone();
        let mut rows = session_rows(&saved, &live, &self.session_id, &self.shown, &runs);
        let left = std::fs::read_to_string(self.sessions_dir.join(LEFT_FILE)).unwrap_or_default();
        for row in rows.iter_mut().filter(|row| row.id == left.trim() && row.id != self.session_id) {
            row.left = true;
            row.recent = true;
        }
        let shown = visible(&rows, 0, None);
        // A fresh session has no row yet, so the cursor starts on the one just left.
        let index = shown.iter().position(|row| row.id == self.session_id).or_else(|| shown.iter().position(|row| row.left)).unwrap_or(0);
        self.panel = Some(Panel::Sessions { filter: 0, index, rows, search: None });
    }

    /// Saves this session as the one the user left, for the sessions screen to mark; an empty session is not worth returning to.
    pub(super) fn remember_left(&self) {
        if self.talked() {
            let _ = std::fs::write(self.sessions_dir.join(LEFT_FILE), &self.session_id);
        }
    }

    /// What this session's row shows on every sessions screen, written when it changes.
    pub(super) fn publish_shown(&mut self) {
        let (state, detail) = match &self.panel {
            // Not request.detail: the command can carry a token, and Shown travels to the other computers.
            Some(Panel::Permission { request, .. }) => (State::Waiting, request.question.to_string()),
            Some(Panel::Ask(ask)) => (State::Waiting, ask.first_question().to_string()),
            _ if self.working.is_some() => (State::Working, String::new()),
            _ => match self.background_task() {
                Some(task) => (State::Background, task),
                None => (State::Ready, String::new()),
            },
        };
        let last = &self.shown;
        let seen = self.clients.iter().any(|client| client.focused != Some(false));
        let unseen = match (last.state, state) {
            (State::Working | State::Waiting, State::Ready | State::Background) => !seen,
            _ => last.unseen && !seen,
        };
        let now_ms = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let since = if state == last.state && last.since > 0 { last.since } else { now_ms };
        let shown = Shown { state, detail, unseen, added: self.git.added, removed: self.git.removed, since };
        if shown != *last {
            crate::serve::write_shown(&self.home, &shown);
            self.shown = shown;
        }
    }
    pub(super) fn sessions_key(&mut self, code: KeyCode) {
        let Some(Panel::Sessions { filter, index, rows, search }) = self.panel.as_mut() else { unreachable!("panel_key checks the panel") };
        let shown = visible(rows, *filter, search.as_deref());
        let count = shown.len();
        let selected = shown.get(*index).map(|row| (PathBuf::from(&row.cwd), row.open.clone()));
        // While searching, keys type the query and Esc goes back to today.
        let next_search = match (code, search.as_deref()) {
            (KeyCode::Char('/'), None) => Some(Some(String::new())),
            (KeyCode::Char(c), Some(query)) => Some(Some(format!("{query}{c}"))),
            (KeyCode::Backspace, Some(query)) => {
                let mut query = query.to_string();
                query.pop();
                Some(Some(query))
            }
            (KeyCode::Esc, Some(_)) => Some(None),
            _ => None,
        };
        if let Some(next) = next_search {
            (*search, *index) = (next, 0);
            return;
        }
        match code {
            KeyCode::Esc | KeyCode::Right => self.panel = None,
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(count.saturating_sub(1)),
            KeyCode::Tab => (*filter, *index) = ((*filter + 1) % FILTERS.len(), 0),
            KeyCode::BackTab => (*filter, *index) = ((*filter + FILTERS.len() - 1) % FILTERS.len(), 0),
            KeyCode::Char('n') => {
                let folder = selected.map(|(folder, _)| folder);
                self.panel = None;
                self.remember_left();
                self.submit("/clear".into(), false);
                // Deferred behind Clear while it runs, so the fresh session is the one that moves.
                if let Some(folder) = folder.filter(|folder| *folder != self.cwd) {
                    self.start(Command::Worktree(folder));
                }
            }
            KeyCode::Enter => {
                let Some((_, open)) = selected else { return };
                self.panel = None;
                if !matches!(open, Open::Here) {
                    self.remember_left();
                }
                match open {
                    Open::Here => {}
                    Open::Attach(pid) => self.release_typing_client(|client| client.attach(pid)),
                    Open::View(run) => self.view_run(Some(run)),
                    Open::Resume(id) => self.start(Command::Resume(id)),
                }
            }
            _ => {}
        }
    }

    /// The sessions screen: filter tabs with counts, then the session tree by folder with status and age, the selected row on a band.
    pub(super) fn sessions_view(&self, width: usize, height: usize) -> Vec<Line> {
        let Some(Panel::Sessions { filter, index, rows, search }) = &self.panel else { unreachable!("frame checks the panel") };
        let mut tabs = Vec::new();
        for (tab, wanted) in FILTERS.iter().enumerate() {
            let count = visible(rows, tab, search.as_deref()).len();
            let label = match wanted {
                Some(activity) => format!("{} {} {count}", activity.glyph(), activity.label()),
                None => format!("All {count}"),
            };
            tabs.push(match wanted {
                _ if tab == *filter => span(format!(" {label} "), ACTIVE_TAB),
                Some(activity) => span(format!(" {label} "), activity.style()),
                None => span(format!(" {label} "), MUTED),
            });
            tabs.push(span("  ", PLAIN));
        }
        let heading = match search {
            Some(query) => vec![span("Sessions", BRIGHT.bold()), span("  / ", DIM), span(format!("{query}{CURSOR}"), BRIGHT)],
            None => vec![span("Sessions", BRIGHT.bold()), span("  today", MUTED)],
        };
        let mut lines = vec![heading, overlay_right(&tabs, vec![span("tab", BRIGHT.bold()), span(" filter", MUTED)], width), vec![span("─".repeat(width), DIM)]];
        // The details pane opens right of the list from 100 columns: " │ " and 40% of the width.
        let list_width = if width >= 100 { width * 3 / 5 } else { width };
        let (status_width, age_width) = (15, 9);
        let title_width = list_width.saturating_sub(status_width + age_width + 4);
        lines.push(vec![span(format!("    {:<title_width$}{:<status_width$}{:>age_width$}", "Session", "Status", "Updated"), MUTED)]);
        let mut body = Vec::new();
        let mut selected_end = 0;
        let mut selected_row = None;
        let mut folder = None;
        let home = self.home.display().to_string();
        let shown = visible(rows, *filter, search.as_deref());
        for (position, row) in shown.iter().enumerate() {
            if row.depth == 0 && folder != Some(&row.cwd) {
                folder = Some(&row.cwd);
                let count = shown.iter().filter(|other| other.depth == 0 && other.cwd == row.cwd).count();
                body.push(vec![span(row.cwd.replacen(&home, "~", 1), MUTED), span(format!("  {count}"), DIM)]);
            }
            let branch = if row.depth == 0 { String::new() } else { format!("{}└ ", "  ".repeat(row.depth - 1)) };
            let selected = position == *index;
            let style = if selected {
                BRIGHT.bold()
            } else if row.activity == Activity::Inactive {
                MUTED
            } else {
                PLAIN
            };
            let lead = vec![
                span(if selected { "› " } else { "  " }, if selected { BRIGHT.bold() } else { PLAIN }),
                if row.left { span(format!("↩ {branch}"), WARN) } else { span(format!("  {branch}"), DIM) },
                span(format!("{} ", row.activity.glyph()), row.activity.style()),
            ];
            let mut title = lead.clone();
            title.push(span(&row.title, style));
            let title = truncate(&title, title_width + 4 - 1);
            let mut line = title.clone();
            line.push(span(" ".repeat((title_width + 4).saturating_sub(line_width(&title))), PLAIN));
            let updated = match row.modified.elapsed().map_or(0, |since| since.as_secs()) {
                0..60 => "now".to_string(),
                _ => format!("{} ago", age(row.modified)),
            };
            let pill = row.activity.pill();
            let pad = status_width.saturating_sub(pill.text.chars().count());
            line.extend([pill, span(format!("{:pad$}{updated:>age_width$}", ""), style)]);
            let mut row_lines = vec![line];
            if let Some(description) = description(row) {
                let indent = 6 + branch.chars().count();
                let description_style = if row.detail.is_empty() { DIM } else { row.activity.style() };
                row_lines.push(truncate(&vec![span(" ".repeat(indent), PLAIN), span(description, description_style)], list_width));
            }
            for line in row_lines.iter_mut().filter(|_| selected) {
                line.push(span(" ".repeat(list_width.saturating_sub(line_width(line))), PLAIN));
                for part in line.iter_mut() {
                    part.style.bg.get_or_insert(SELECTED_BG);
                }
            }
            body.extend(row_lines);
            if selected {
                selected_end = body.len();
                selected_row = Some(row);
            }
        }
        if body.is_empty() {
            body.push(vec![span(if search.is_some() { "  No sessions match." } else { "  No sessions today. / searches all of them." }, MUTED)]);
        }
        let room = height.saturating_sub(lines.len() + 2);
        let first = selected_end.saturating_sub(room);
        lines.extend(body.into_iter().skip(first).take(room));
        lines.resize(height.saturating_sub(1), Vec::new());
        if let (true, Some(row)) = (list_width < width, selected_row) {
            let details = session_details(row, width - list_width - 3, &home);
            for (line, detail) in lines[3..].iter_mut().zip(details.into_iter().chain(std::iter::repeat_with(Vec::new))) {
                *line = truncate(line, list_width);
                line.push(span(" ".repeat(list_width - line_width(line)), PLAIN));
                line.push(span(" │ ", DIM));
                line.extend(detail);
            }
        }
        lines.push(vec![span(
            if search.is_some() {
                "type a title, prompt or folder     enter open     tab filter     esc today"
            } else {
                "↑↓ move     enter open     n new     / search all     tab filter     esc back"
            },
            MUTED,
        )]);
        lines
    }
}

const SELECTED_BG: u8 = 24;

/// In the sessions dir: the id of the session the user last left.
const LEFT_FILE: &str = "left";

/// The line under a session: what it asks or runs in the background, else its first prompt unless the title already
/// is that prompt. A prompt opening with `<skill name=...>` markup says nothing about the task, so it gets none.
fn description(row: &SessionRow) -> Option<&str> {
    if !row.detail.is_empty() {
        return Some(&row.detail);
    }
    let first = row.prompt.lines().next().unwrap_or_default().trim();
    (!first.is_empty() && !first.starts_with('<') && first != row.title.trim()).then_some(first)
}

/// The details pane for `row`, `width` wide: title, status, model, folder, id and first prompt, each wrapped.
fn session_details(row: &SessionRow, width: usize, home: &str) -> Vec<Line> {
    let mut lines = vec![vec![span("Session details", BRIGHT.bold())], Vec::new()];
    lines.extend(wrap(&[span(&row.title, BRIGHT.bold())], width, &Vec::new()));
    let glyph = if row.activity == Activity::Working { span("● ", OK) } else { span("○ ", MUTED) };
    lines.push(vec![glyph, span(row.activity.label(), PLAIN)]);
    lines.push(Vec::new());
    let unknown = "unknown".to_string();
    for (label, value) in [("Model", row.model.as_ref().unwrap_or(&unknown)), ("Reasoning", row.effort.as_ref().unwrap_or(&unknown)), ("Turns", &row.turns.to_string()), ("Id", &row.id)] {
        lines.extend(wrap(&[span(format!("{label}: "), MUTED), span(value, PLAIN)], width, &Vec::new()));
    }
    lines.extend([Vec::new(), vec![span("Project", MUTED)]]);
    lines.extend(wrap(&[span(row.cwd.replacen(home, "~", 1), PLAIN)], width, &Vec::new()));
    lines.extend([Vec::new(), vec![span("Prompt", MUTED)]]);
    lines.extend(wrap(&[span(&row.prompt, PLAIN)], width, &Vec::new()));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: &str, cwd: &str, parent: Option<&str>) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            cwd: cwd.into(),
            name: None,
            title: id.into(),
            turns: 1,
            modified: SystemTime::UNIX_EPOCH,
            parent: parent.map(String::from),
            prompt: String::new(),
            model: None,
            effort: None,
        }
    }

    fn peer(session: &str, busy: bool, started_by: &str) -> (Peer, Shown) {
        let peer =
            Peer { pid: 7, session: session.into(), title: String::new(), cwd: String::new(), busy, started_by: started_by.into(), first_session: format!("first-{session}"), socket: PathBuf::new() };
        (peer, Shown::default())
    }

    #[test]
    fn sessions_nest_their_subagents_and_the_sessions_they_started_under_them_by_folder() {
        let saved = [info("a", "/one", None), info("b", "/two", None), info("a-sub", "/one", Some("a")), info("started", "/two", None), info("c", "/one", None)];
        let live = [peer("a", true, ""), peer("started", false, "first-a")];
        let rows = session_rows(&saved, &live, "c", &Shown::default(), &[]);
        let tree: Vec<(&str, usize, Activity)> = rows.iter().map(|row| (row.id.as_str(), row.depth, row.activity)).collect();
        assert_eq!(tree, [("a", 0, Activity::Working), ("a-sub", 1, Activity::Inactive), ("started", 1, Activity::Ready), ("c", 0, Activity::Ready), ("b", 0, Activity::Inactive)]);
        assert!(matches!(rows[1].open, Open::Attach(7)), "another session's subagent opens that session");
        assert!(matches!(rows[3].open, Open::Here));
        assert!(matches!(&rows[4].open, Open::Resume(id) if id == "b"));
    }

    #[test]
    fn the_screen_lists_todays_and_running_trees_and_a_search_reaches_every_session_by_folder() {
        let today = |id: &str, cwd: &str, parent: Option<&str>| SessionInfo { modified: SystemTime::now(), ..info(id, cwd, parent) };
        let saved = [
            today("fresh", "/one", None),
            info("old", "/one", None),
            info("old-sub", "/one", Some("old")),
            info("running", "/two", None),
            info("older", "/three", None),
            today("today-sub", "/two", Some("running")),
        ];
        let rows = session_rows(&saved, &[peer("running", true, "")], "", &Shown::default(), &[]);
        let ids = |search: Option<&str>| visible(&rows, 0, search).iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids(None), ["fresh", "running", "today-sub"], "older days stay out unless running");
        assert_eq!(ids(Some("")), ["fresh", "old", "old-sub", "running", "today-sub", "older"], "an empty search lists every session");
        assert_eq!(ids(Some("THREE")), ["older"], "a search matches the folder");
        assert_eq!(visible(&rows, 1, None).iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["running"], "the Working tab inside today");
    }

    #[test]
    fn a_named_session_shows_its_first_prompt_line_under_the_title() {
        let saved = [
            SessionInfo { name: Some("agent | Fix login".into()), prompt: "the login form drops the cookie\nmore".into(), ..info("named", "/one", None) },
            SessionInfo { title: "plain prompt".into(), prompt: "plain prompt".into(), ..info("unnamed", "/one", None) },
            SessionInfo { name: Some("agent | Audit".into()), prompt: "<skill name=\"security-audit\">\nbody".into(), ..info("skill", "/one", None) },
        ];
        let rows = session_rows(&saved, &[], "", &Shown::default(), &[]);
        assert_eq!(rows.iter().map(description).collect::<Vec<_>>(), [Some("the login form drops the cookie"), None, None]);
    }

    #[test]
    fn a_live_session_waiting_on_the_user_or_on_a_background_task_says_what_for() {
        let saved = [info("ci", "/one", None), info("asks", "/one", None), info("here", "/one", None)];
        let shown = |state, detail: &str| Shown { state, detail: detail.into(), ..Shown::default() };
        let live = [(peer("ci", false, "").0, shown(State::Background, "gh pr checks 42 --watch\x1b[2J")), (peer("asks", true, "").0, shown(State::Waiting, "Allow Bash? rm -rf build"))];
        let rows = session_rows(&saved, &live, "here", &shown(State::Ready, "stale"), &[]);
        let seen: Vec<(Activity, Option<&str>)> = rows.iter().map(|row| (row.activity, description(row))).collect();
        assert_eq!(seen, [(Activity::Background, Some("gh pr checks 42 --watch[2J")), (Activity::NeedsYou, Some("Allow Bash? rm -rf build")), (Activity::Ready, None)]);
    }

    #[test]
    fn details_show_the_model_and_wrap_the_whole_prompt() {
        let saved = [SessionInfo { prompt: "fix the login\nthen the long logout bug".into(), model: Some("gpt-5".into()), ..info("a", "/home/me/web", None) }];
        let rows = session_rows(&saved, &[], "other", &Shown::default(), &[]);
        let details: Vec<String> = session_details(&rows[0], 20, "/home/me").iter().map(|line| line.iter().map(|part| part.text.as_str()).collect::<String>().trim_end().to_string()).collect();
        assert!(details.contains(&"Model: gpt-5".to_string()) && details.contains(&"Reasoning: unknown".to_string()), "{details:?}");
        assert!(details.contains(&"~/web".to_string()));
        assert!(details.ends_with(&["fix the login".to_string(), "then the long logout".to_string(), "bug".to_string()]), "{details:?}");
    }
}
