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

pub(super) const BACKGROUND: Style = Style::rgb(0xb48cff);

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

/// `gh`'s OPEN, MERGED or CLOSED for the pull request at `url`; None without `gh` or access to it.
fn read_pr_state(url: &str) -> Option<String> {
    let mut gh = crate::process::command("gh");
    gh.args(["pr", "view", url, "--json", "state", "--jq", ".state"]);
    let output = crate::process::output_within(&mut gh, Duration::from_secs(15)).ok()??;
    let state = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !state.is_empty()).then_some(state)
}

/// A session's newest pull request as `#130`, colored by its state once `gh` told it, then how many older ones it links.
fn pull_request_spans(row: &SessionRow, states: &HashMap<String, String>) -> Vec<Span> {
    let Some(url) = row.pull_requests.last() else { return Vec::new() };
    let style = match states.get(url).map(String::as_str) {
        Some("OPEN") => OK,
        Some("MERGED") => BACKGROUND,
        _ => MUTED,
    };
    let number = url.rsplit_once('/').map_or(url.as_str(), |(_, number)| number);
    let mut spans = vec![span(format!("#{number}"), style)];
    if row.pull_requests.len() > 1 {
        spans.push(span(format!("+{}", row.pull_requests.len() - 1), DIM));
    }
    spans
}
/// The sessions sidebar while it shows; `Panel::Sessions` gives it the keys.
#[derive(Default)]
pub(super) struct SessionsSidebar {
    pub(super) filter: usize,
    /// Counts the rows `visible` gives, then `extra_projects`.
    pub(super) index: usize,
    pub(super) rows: Vec<SessionRow>,
    /// Today's sessions unless set.
    pub(super) search: Option<String>,
    /// The folders in the `projects_dir` setting.
    pub(super) projects: Vec<String>,
    /// p's project picker: what is typed, and the cursor in `picker_choices`.
    pub(super) picking: Option<(String, usize)>,
}

/// The folders in `projects_dir` (`~` is `home`) by name, hidden ones left out; none when it is empty or unreadable.
fn project_folders(projects_dir: &str, home: &Path) -> Vec<String> {
    let dir = match projects_dir {
        "" => return Vec::new(),
        "~" => home.to_path_buf(),
        _ => projects_dir.strip_prefix("~/").map_or_else(|| PathBuf::from(projects_dir), |rest| home.join(rest)),
    };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut folders: Vec<String> =
        entries.filter_map(Result::ok).filter(|entry| entry.path().is_dir() && !entry.file_name().to_string_lossy().starts_with('.')).map(|entry| entry.path().display().to_string()).collect();
    folders.sort();
    folders
}

/// The projects listed after the sessions: on the All tab, those without a shown session, matching the search.
fn extra_projects<'a>(projects: &'a [String], filter: usize, search: Option<&str>, shown: &[&SessionRow]) -> Vec<&'a String> {
    if filter != 0 {
        return Vec::new();
    }
    let query = search.map(str::to_lowercase);
    let wanted = |project: &&String| !shown.iter().any(|row| row.cwd == **project) && query.as_ref().is_none_or(|query| project.to_lowercase().contains(query.as_str()));
    projects.iter().filter(wanted).collect()
}

/// p's choices: every session's folder that still exists, newest first, then the other projects, holding `query`.
fn picker_choices(rows: &[SessionRow], projects: &[String], query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let mut folders: Vec<String> = Vec::new();
    for folder in rows.iter().filter(|row| row.depth == 0).map(|row| &row.cwd).chain(projects) {
        if !folders.contains(folder) && folder.to_lowercase().contains(&query) && Path::new(folder).is_dir() {
            folders.push(folder.clone());
        }
    }
    folders
}

/// Every saved session, and each other running one with what its server shows.
pub(super) fn read_sessions(home: &Path, sessions_dir: &Path) -> (Vec<SessionInfo>, Vec<(Peer, Shown)>) {
    let live = crate::serve::live(home).into_iter().map(|peer| {
        let shown = crate::serve::shown(home, peer.pid);
        (peer, shown)
    });
    (Session::list_all(sessions_dir), live.collect())
}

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
    pub(super) prompt: String,
    pub(super) pull_requests: Vec<String>,
    /// Changed today or running: shown without a search.
    pub(super) recent: bool,
}

/// The rows the screen lists: whole trees with a recent row, or with `search` set every tree with a row whose title,
/// prompt, folder or id holds it; then only the rows of activity `FILTERS[filter]`, and with `hide_nested` only the trees' roots.
pub(super) fn visible<'a>(rows: &'a [SessionRow], filter: usize, search: Option<&str>, hide_nested: bool) -> Vec<&'a SessionRow> {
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
            shown.extend(tree.iter().filter(|row| (row.depth == 0 || !hide_nested) && FILTERS[filter].is_none_or(|activity| row.activity == activity)));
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
    let (activity, open) = if info.id == current {
        (Activity::of_live(current_shown, false), Open::Here)
    } else if let Some((peer, shown)) = live.iter().find(|(peer, _)| peer.session == info.id) {
        (Activity::of_live(shown, peer.busy), Open::Attach(peer.pid))
    } else if let Some(run) = run {
        (if run.is_running() { Activity::Working } else { Activity::Inactive }, Open::View(run.clone()))
    } else if info.parent.is_some() {
        // Another session's subagent: no run here to view, so Enter opens the session it belongs to.
        (Activity::Inactive, parent_open.clone())
    } else {
        (Activity::Inactive, Open::Resume(info.id.clone()))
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
        prompt,
        pull_requests: info.pull_requests.clone(),
        recent: info.modified >= today || activity != Activity::Inactive,
    });
    for child in 0..saved.len() {
        if parents[child].as_deref() == Some(info.id.as_str()) {
            push_tree(rows, saved, parents, child, depth + 1, &open, live, current, current_shown, runs, today);
        }
    }
}

impl App {
    /// ←: shows the sidebar with fresh rows and gives it the keys.
    pub(super) fn open_sessions_screen(&mut self) {
        self.show_sessions_sidebar();
        self.panel = Some(Panel::Sessions);
    }

    /// Shows the sidebar on this session's row; a fresh session has no row yet, so on the first.
    pub(super) fn show_sessions_sidebar(&mut self) {
        let (saved, live) = read_sessions(&self.home, &self.sessions_dir);
        let rows = self.session_rows_of(&saved, &live);
        self.request_session_prs(&rows);
        let index = self.current_row(&rows, 0, None);
        let projects = project_folders(&self.settings.projects_dir, &self.home);
        self.sessions = Some(SessionsSidebar { index, rows, projects, ..Default::default() });
    }

    /// Reads the sessions off the UI thread, for `sessions_read`: a working session's file grows each second, and each
    /// change reads it whole.
    pub(super) fn request_sessions_read(&mut self) {
        if std::mem::replace(&mut self.sessions_reading, true) {
            return;
        }
        let (home, dir, events) = (self.home.clone(), self.sessions_dir.clone(), self.events.clone());
        std::thread::spawn(move || {
            let (saved, live) = read_sessions(&home, &dir);
            let _ = events.send(Msg::SessionsRead(saved, live));
        });
    }

    /// New rows for the live states; the cursor keeps its row while the sidebar has the keys, else follows this session.
    pub(super) fn sessions_read(&mut self, saved: &[SessionInfo], live: &[(Peer, Shown)]) {
        self.sessions_reading = false;
        let rows = self.session_rows_of(saved, live);
        let focused = matches!(self.panel, Some(Panel::Sessions));
        let hide_nested = self.settings.hide_nested_sessions;
        let Some(sidebar) = &self.sessions else { return };
        let selected = visible(&sidebar.rows, sidebar.filter, sidebar.search.as_deref(), hide_nested).get(sidebar.index).map(|row| row.id.clone());
        let index = match selected.filter(|_| focused) {
            Some(id) => visible(&rows, sidebar.filter, sidebar.search.as_deref(), hide_nested).iter().position(|row| row.id == id).unwrap_or(sidebar.index),
            None => self.current_row(&rows, sidebar.filter, sidebar.search.as_deref()),
        };
        let projects = project_folders(&self.settings.projects_dir, &self.home);
        let sidebar = self.sessions.as_mut().expect("checked above");
        (sidebar.rows, sidebar.index, sidebar.projects) = (rows, index, projects);
    }

    fn current_row(&self, rows: &[SessionRow], filter: usize, search: Option<&str>) -> usize {
        let shown = visible(rows, filter, search, self.settings.hide_nested_sessions);
        shown.iter().position(|row| row.id == self.session_id).unwrap_or(0)
    }

    fn session_rows_of(&self, saved: &[SessionInfo], live: &[(Peer, Shown)]) -> Vec<SessionRow> {
        let runs = self.subagents.lock().unwrap().list.clone();
        session_rows(saved, live, &self.session_id, &self.shown, &runs)
    }

    /// Asks `gh` off the UI thread for the state of each recent session's newest pull request; older sessions would cost a request each.
    fn request_session_prs(&self, rows: &[SessionRow]) {
        if self.clients.is_empty() {
            return;
        }
        let mut urls: Vec<String> = Vec::new();
        for url in rows.iter().filter(|row| row.recent).filter_map(|row| row.pull_requests.last()) {
            if !urls.contains(url) {
                urls.push(url.clone());
            }
        }
        let events = self.events.clone();
        std::thread::spawn(move || {
            let prs = std::thread::scope(|scope| {
                let reads: Vec<_> = urls.iter().map(|url| scope.spawn(|| read_pr_state(url))).collect();
                urls.iter().cloned().zip(reads.into_iter().map(|read| read.join().expect("read_pr_state does not panic"))).collect()
            });
            let _ = events.send(Msg::SessionPrs(prs));
        });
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
        if code == KeyCode::Char('h') && self.sessions.as_ref().is_some_and(|sidebar| sidebar.search.is_none()) {
            self.toggle_nested_sessions();
            return;
        }
        let SessionsSidebar { filter, index, rows, search, projects, picking } = self.sessions.as_mut().expect("Panel::Sessions opens with the sidebar");
        if picking.is_some() {
            return self.picker_key(code);
        }
        let shown = visible(rows, *filter, search.as_deref(), self.settings.hide_nested_sessions);
        let extra = extra_projects(projects, *filter, search.as_deref(), &shown);
        let count = shown.len() + extra.len();
        let selected = shown.get(*index).map(|row| row.open.clone());
        let folder = shown.get(*index).map(|row| &row.cwd).or_else(|| extra.get(index.wrapping_sub(shown.len())).copied()).cloned();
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
            KeyCode::Char('n') => self.new_session_in(folder.map_or_else(|| self.cwd.clone(), PathBuf::from)),
            KeyCode::Char('p') => {
                let choices = picker_choices(rows, projects, "");
                *picking = Some((String::new(), choices.iter().position(|choice| Some(choice) == folder.as_ref()).unwrap_or(0)));
            }
            KeyCode::Enter if selected.is_none() => {
                if let Some(folder) = folder {
                    self.move_session_to(PathBuf::from(folder));
                }
            }
            KeyCode::Enter => {
                let Some(open) = selected else { return };
                self.panel = None;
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

    /// The project picker p opened: typing filters it, Enter moves this session to the folder under the cursor.
    fn picker_key(&mut self, code: KeyCode) {
        let sidebar = self.sessions.as_mut().expect("sessions_key checks the sidebar");
        let (query, index) = sidebar.picking.as_mut().expect("sessions_key checks the picker");
        let choices = picker_choices(&sidebar.rows, &sidebar.projects, query);
        match code {
            KeyCode::Esc => sidebar.picking = None,
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(choices.len().saturating_sub(1)),
            KeyCode::Backspace => (_, *index) = (query.pop(), 0),
            KeyCode::Char(c) => (*query, *index) = (format!("{query}{c}"), 0),
            KeyCode::Enter => {
                let folder = choices.get(*index).map(PathBuf::from);
                sidebar.picking = None;
                if let Some(folder) = folder {
                    self.move_session_to(folder);
                }
            }
            _ => {}
        }
    }

    /// Moves this session, its conversation with it, to `folder`: started in ~, it goes to the project picked; the sidebar
    /// stays and gives the keys to it.
    fn move_session_to(&mut self, folder: PathBuf) {
        self.panel = None;
        if folder != self.cwd {
            self.start(Command::Worktree(folder));
        }
    }

    /// Starts a new session in `folder`; the sidebar stays and gives the keys to it.
    fn new_session_in(&mut self, folder: PathBuf) {
        self.panel = None;
        self.submit("/clear".into(), false);
        // Deferred behind Clear while it runs, so the fresh session is the one that moves.
        if folder != self.cwd {
            self.start(Command::Worktree(folder));
        }
    }

    /// h: hides or shows subagents and started sessions; the cursor stays on its row, or moves to the session it belongs to.
    fn toggle_nested_sessions(&mut self) {
        let SessionsSidebar { filter, index, rows, search, .. } = self.sessions.as_ref().expect("sessions_key checks the sidebar");
        let shown = visible(rows, *filter, search.as_deref(), self.settings.hide_nested_sessions);
        let selected = shown.get(*index).map(|row| row.id.clone());
        let position = rows.iter().position(|row| Some(&row.id) == selected.as_ref());
        let root = position.and_then(|position| rows[..=position].iter().rev().find(|row| row.depth == 0)).map(|row| row.id.clone());
        self.update_settings(|settings| settings.hide_nested_sessions = !settings.hide_nested_sessions);
        let SessionsSidebar { filter, index, rows, search, .. } = self.sessions.as_mut().expect("update_settings keeps the sidebar");
        let shown = visible(rows, *filter, search.as_deref(), self.settings.hide_nested_sessions);
        *index = [selected, root].iter().flatten().find_map(|id| shown.iter().position(|row| row.id == *id)).unwrap_or(0);
    }

    /// The sessions sidebar with this session drawn beside it. A terminal too narrow for both gives the sidebar its whole
    /// width while it has the keys, and the session its whole width otherwise; so does `sessions_sidebar` off.
    pub(super) fn sessions_frame(&mut self, width: usize, height: usize) -> (Vec<Line>, (u16, u16)) {
        let focused = matches!(self.panel, Some(Panel::Sessions));
        let fits = width >= SIDEBAR_WIDTH + 1 + MIN_MAIN;
        self.sessions_columns = 0;
        if !focused && (!fits || !self.settings.sessions_sidebar) {
            return self.main_frame(width, height);
        }
        let side = if fits { SIDEBAR_WIDTH } else { width };
        let mut lines = self.sessions_view(side, height, focused);
        let side_cursor = take_cursor(&mut lines).unwrap_or((0, height.saturating_sub(1)));
        let side_cursor = (side_cursor.0 as u16, side_cursor.1 as u16);
        if side == width {
            return (lines, side_cursor);
        }
        // Panel::Sessions has no view of its own: the session draws as with no panel open.
        let focus = self.panel.take_if(|panel| matches!(panel, Panel::Sessions));
        let (main, main_cursor) = self.main_frame(width - side - 1, height);
        if focus.is_some() {
            self.panel = focus;
        }
        self.sessions_columns = side + 1;
        for (line, main) in lines.iter_mut().zip(main) {
            *line = truncate(line, side);
            line.push(span(" ".repeat(side - line_width(line)), PLAIN));
            line.push(span("│", if focused { SYSTEM } else { DIM }));
            line.extend(main);
        }
        (lines, if focused { side_cursor } else { (main_cursor.0 + self.sessions_columns as u16, main_cursor.1) })
    }

    /// The sidebar `width` wide: filter tabs with counts, then the session tree by folder with status and age, the selected
    /// row on a band, dimmer while the session has the keys.
    fn sessions_view(&self, width: usize, height: usize, focused: bool) -> Vec<Line> {
        let SessionsSidebar { filter, index, rows, search, projects, picking } = self.sessions.as_ref().expect("frame checks the sidebar");
        let home = self.home.display().to_string();
        if let Some((query, index)) = picking {
            return picker_view(&picker_choices(rows, projects, query), query, *index, &home, width, height);
        }
        let mut tabs = Vec::new();
        for (tab, wanted) in FILTERS.iter().enumerate() {
            let count = visible(rows, tab, search.as_deref(), self.settings.hide_nested_sessions).len();
            tabs.push(match wanted {
                _ if tab == *filter => span(format!(" {} {count} ", wanted.map_or("All", Activity::label)), ACTIVE_TAB),
                Some(activity) => span(format!(" {} {count} ", activity.glyph()), activity.style()),
                None => span(format!(" All {count} "), MUTED),
            });
        }
        let mut heading = match search {
            Some(query) => vec![span("Sessions", BRIGHT.bold()), span("  / ", DIM), span(format!("{query}{CURSOR}"), BRIGHT)],
            None => vec![span("Sessions", BRIGHT.bold()), span("  today", MUTED)],
        };
        if self.settings.hide_nested_sessions {
            heading.push(span("  subagents hidden", DIM));
        }
        let mut lines = vec![heading, truncate(&tabs, width), vec![span("─".repeat(width), DIM)]];
        let mut body = Vec::new();
        let mut selected_end = 0;
        let mut folder = None;
        let shown = visible(rows, *filter, search.as_deref(), self.settings.hide_nested_sessions);
        for (position, row) in shown.iter().enumerate() {
            if row.depth == 0 && folder != Some(&row.cwd) {
                folder = Some(&row.cwd);
                let count = shown.iter().filter(|other| other.depth == 0 && other.cwd == row.cwd).count();
                body.push(truncate(&vec![span(tilde(&row.cwd, &home), MUTED), span(format!("  {count}"), DIM)], width));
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
            let updated = match row.modified.elapsed().map_or(0, |since| since.as_secs()) {
                0..60 => "now".to_string(),
                _ => age(row.modified),
            };
            let title = vec![
                span(if selected && focused { "›" } else { " " }, BRIGHT.bold()),
                span(format!(" {branch}"), DIM),
                span(format!("{} ", row.activity.glyph()), row.activity.style()),
                // `project｜topic` names: the folder heading above already says the project.
                span(row.title.split_once('｜').map_or(row.title.as_str(), |(_, topic)| topic), style),
            ];
            let mut right = pull_request_spans(row, &self.session_prs);
            right.push(span(format!(" {updated}"), if selected { style } else { DIM }));
            let mut line = truncate(&title, width.saturating_sub(line_width(&right) + 1));
            line.push(span(" ".repeat(width.saturating_sub(line_width(&line) + line_width(&right))), PLAIN));
            line.extend(right);
            if selected {
                line.push(span(" ".repeat(width.saturating_sub(line_width(&line))), PLAIN));
                for part in line.iter_mut() {
                    part.style.bg.get_or_insert(if focused { SELECTED_BG } else { UNFOCUSED_BG });
                }
            }
            body.push(line);
            if selected {
                selected_end = body.len();
            }
        }
        let extra = extra_projects(projects, *filter, search.as_deref(), &shown);
        if !extra.is_empty() {
            body.push(vec![span("Projects", MUTED)]);
        }
        for (position, project) in extra.into_iter().enumerate() {
            let selected = shown.len() + position == *index;
            let mut line = vec![span(if selected && focused { "›" } else { " " }, BRIGHT.bold()), span(format!("  {}", tilde(project, &home)), if selected { BRIGHT.bold() } else { MUTED })];
            if selected {
                line = truncate(&line, width.saturating_sub(12));
                line.push(span(format!("{:>w$}", "enter: move", w = width.saturating_sub(line_width(&line))), DIM));
                for part in line.iter_mut() {
                    part.style.bg.get_or_insert(if focused { SELECTED_BG } else { UNFOCUSED_BG });
                }
                selected_end = body.len() + 1;
            }
            body.push(truncate(&line, width));
        }
        if body.is_empty() {
            body.push(vec![span(if search.is_some() { "  No sessions match." } else { "  None today. / searches all." }, MUTED)]);
        }
        let room = height.saturating_sub(lines.len() + 1);
        let first = selected_end.saturating_sub(room);
        lines.extend(body.into_iter().skip(first).take(room));
        lines.resize(height.saturating_sub(1), Vec::new());
        let keys = match search {
            Some(_) => "type to search · enter open · esc today",
            None if focused => "n new · p move · / find · tab · h subs · esc",
            None => "← at the prompt's start: sessions",
        };
        lines.push(truncate(&vec![span(keys, MUTED)], width));
        lines
    }
}

const SELECTED_BG: u8 = 24;
const UNFOCUSED_BG: u8 = 236;
/// Columns of the sessions sidebar, and the fewest left for the session beside it.
const SIDEBAR_WIDTH: usize = 46;
const MIN_MAIN: usize = 50;

/// p's project picker in place of the session list: what is typed, then the folders holding it, `index` on a band.
fn picker_view(choices: &[String], query: &str, index: usize, home: &str, width: usize, height: usize) -> Vec<Line> {
    let mut lines = vec![vec![span("Move session to", BRIGHT.bold()), span("  ", PLAIN), span(format!("{query}{CURSOR}"), BRIGHT)], vec![span("─".repeat(width), DIM)]];
    let room = height.saturating_sub(lines.len() + 1);
    let first = (index + 1).saturating_sub(room);
    for (position, folder) in choices.iter().enumerate().skip(first).take(room) {
        let selected = position == index;
        let mut line = truncate(&vec![span(if selected { "› " } else { "  " }, BRIGHT.bold()), span(tilde(folder, home), if selected { BRIGHT.bold() } else { PLAIN })], width);
        if selected {
            line.push(span(" ".repeat(width.saturating_sub(line_width(&line))), PLAIN));
            for part in line.iter_mut() {
                part.style.bg.get_or_insert(SELECTED_BG);
            }
        }
        lines.push(line);
    }
    if choices.is_empty() {
        lines.push(vec![span("  No folder holds that.", MUTED)]);
    }
    lines.resize(height.saturating_sub(1), Vec::new());
    lines.push(truncate(&vec![span("type to filter · enter move · esc back", MUTED)], width));
    lines
}

/// `folder` with a leading `home` written `~`; `/private/tmp/h` under home `/tmp/h` stays whole.
fn tilde(folder: &str, home: &str) -> String {
    match folder.strip_prefix(home) {
        Some(rest) if rest.is_empty() || rest.starts_with(std::path::is_separator) => format!("~{rest}"),
        _ => folder.to_string(),
    }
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
            pull_requests: Vec::new(),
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
        let ids = |search: Option<&str>| visible(&rows, 0, search, false).iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids(None), ["fresh", "running", "today-sub"], "older days stay out unless running");
        assert_eq!(ids(Some("")), ["fresh", "old", "old-sub", "running", "today-sub", "older"], "an empty search lists every session");
        assert_eq!(ids(Some("THREE")), ["older"], "a search matches the folder");
        assert_eq!(visible(&rows, 1, None, false).iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["running"], "the Working tab inside today");
    }

    #[test]
    fn only_a_leading_home_folder_becomes_a_tilde() {
        assert_eq!([tilde("/tmp/h/code", "/tmp/h"), tilde("/tmp/h", "/tmp/h"), tilde("/private/tmp/h", "/tmp/h"), tilde("/tmp/hx", "/tmp/h")], ["~/code", "~", "/private/tmp/h", "/tmp/hx"]);
    }

    #[test]
    fn the_projects_folder_lists_its_folders_by_name_without_hidden_ones() {
        let home = std::env::temp_dir().join(format!("agent-projects-{}", std::process::id()));
        for folder in ["code/web", "code/api", "code/.cache"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        std::fs::write(home.join("code/notes.md"), "").unwrap();
        let listed = project_folders("~/code", &home);
        let absolute = project_folders(&home.join("code").display().to_string(), &home);
        std::fs::remove_dir_all(&home).unwrap();
        let code = home.join("code");
        assert_eq!(listed, [code.join("api").display().to_string(), code.join("web").display().to_string()]);
        assert_eq!(absolute, listed);
        assert!(project_folders("", &home).is_empty());
    }

    #[test]
    fn a_live_session_waiting_on_the_user_or_on_a_background_task_shows_it() {
        let saved = [info("ci", "/one", None), info("asks", "/one", None), info("here", "/one", None)];
        let shown = |state| Shown { state, ..Shown::default() };
        let live = [(peer("ci", false, "").0, shown(State::Background)), (peer("asks", true, "").0, shown(State::Waiting))];
        let rows = session_rows(&saved, &live, "here", &shown(State::Ready), &[]);
        assert_eq!(rows.iter().map(|row| row.activity).collect::<Vec<_>>(), [Activity::Background, Activity::NeedsYou, Activity::Ready]);
    }
}
