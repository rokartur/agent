//! The sessions sidebar: the sessions this computer runs and saved, and the ones running on the user's other
//! computers, by computer and folder, left of the session. Picking one moves the terminal there like /attach.

use super::render::CURSOR;
use super::*;
use crate::serve::{Listed, Shown, State};
use crate::tailnet::LOCAL;

/// Saved sessions a folder shows before its "+N older" row.
const RECENT: usize = 3;
/// The session keeps this many columns; a narrower terminal hides the sidebar.
const MIN_MAIN: usize = 80;
/// Remote listings ask every computer over the tailnet, and the saved list stats every session file.
pub(super) const SLOW_REFRESH: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Sidebar {
    pub open: bool,
    pub focused: bool,
    pub index: usize,
    /// Set by `/` or Ctrl+G; matches every session, not only a folder's recent ones.
    pub search: Option<String>,
    /// The new name typed for the selected session.
    pub rename: Option<String>,
    pub confirm_stop: bool,
    /// Folders, as (environment, cwd), whose older saved sessions show.
    pub expanded: HashSet<(String, String)>,
    pub local: Vec<(Peer, Shown)>,
    pub remote: Vec<Listed>,
    /// Saved sessions no server runs, with their computer.
    pub saved: Vec<(String, SessionInfo)>,
    /// When the remote and saved lists were last asked for; None until the sidebar first shows.
    pub slow_read: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    Computer(String),
    Folder { environment: String, cwd: String },
    Session(SessionRow),
    Older { environment: String, cwd: String, count: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct SessionRow {
    pub environment: String,
    pub id: String,
    pub title: String,
    pub cwd: String,
    /// The server's pid on this computer, for a local running session.
    pub pid: Option<u32>,
    /// None for a saved session no server runs.
    pub shown: Option<Shown>,
    pub reachable: bool,
    /// Ms since the epoch: when its state last changed, or when it was last saved.
    pub at: u64,
}

/// The sidebar's rows: computers (only with more than one), their folders by latest activity, and in each folder its
/// running sessions and then its newest saved ones. A search keeps only the sessions it matches, all of them.
pub(super) fn rows(local: &[(Peer, Shown)], remote: &[Listed], saved: &[(String, SessionInfo)], expanded: &HashSet<(String, String)>, search: Option<&str>) -> Vec<Row> {
    let name_of = |id: &str| saved.iter().find(|(environment, info)| environment == LOCAL && info.id == id).map(|(_, info)| info.name.clone().unwrap_or_else(|| info.title.clone()));
    let mut items = Vec::new();
    for (peer, shown) in local {
        let title = name_of(&peer.session).filter(|name| !name.is_empty()).unwrap_or_else(|| peer.title.clone());
        items.push(SessionRow { environment: LOCAL.into(), id: peer.session.clone(), title, cwd: peer.cwd.clone(), pid: Some(peer.pid), shown: Some(shown.clone()), reachable: true, at: shown.since });
    }
    for listed in remote {
        items.push(SessionRow {
            environment: listed.environment.clone(),
            id: listed.session.clone(),
            title: listed.title.clone(),
            cwd: listed.cwd.clone(),
            pid: None,
            shown: Some(listed.shown.clone()),
            reachable: listed.reachable,
            at: listed.shown.since,
        });
    }
    for (environment, info) in saved {
        if environment == LOCAL && local.iter().any(|(peer, _)| peer.session == info.id) {
            continue;
        }
        let at = info.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let title = info.name.clone().unwrap_or_else(|| info.title.clone());
        items.push(SessionRow { environment: environment.clone(), id: info.id.clone(), title, cwd: info.cwd.clone(), pid: None, shown: None, reachable: true, at });
    }
    if let Some(query) = search {
        let query = query.to_lowercase();
        items.retain(|item| item.title.to_lowercase().contains(&query) || item.cwd.to_lowercase().contains(&query) || item.id.starts_with(&query));
    }
    // Running first, then newest; the folder order follows its first item.
    items.sort_by_key(|item| (item.shown.is_none(), std::cmp::Reverse(item.at)));
    let mut computers: Vec<String> = Vec::new();
    let mut folders: Vec<(String, String)> = Vec::new();
    for item in &items {
        if !computers.contains(&item.environment) {
            computers.push(item.environment.clone());
        }
        let folder = (item.environment.clone(), item.cwd.clone());
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    computers.sort_by_key(|name| name != LOCAL);
    let mut rows = Vec::new();
    for computer in &computers {
        if computers.len() > 1 {
            rows.push(Row::Computer(computer.clone()));
        }
        for folder in folders.iter().filter(|(environment, _)| environment == computer) {
            rows.push(Row::Folder { environment: folder.0.clone(), cwd: folder.1.clone() });
            let mut older = 0;
            let mut recent = 0;
            for item in items.iter().filter(|item| item.environment == folder.0 && item.cwd == folder.1) {
                if item.shown.is_none() && search.is_none() && !expanded.contains(folder) {
                    if recent == RECENT {
                        older += 1;
                        continue;
                    }
                    recent += 1;
                }
                rows.push(Row::Session(item.clone()));
            }
            if older > 0 {
                rows.push(Row::Older { environment: folder.0.clone(), cwd: folder.1.clone(), count: older });
            }
        }
    }
    rows
}

/// "5m", "3h", "2d": how long ago `at`, in ms since the epoch, was.
fn ago(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at) / 1000;
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// Session titles come from cards and files any process of this user writes, so they could carry escape codes.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

impl App {
    /// Columns the sidebar takes from a frame `width` wide, its separator included; 0 when it does not show.
    pub(super) fn sidebar_columns(&self, width: usize) -> usize {
        let columns = self.settings.sidebar_width + 1;
        if self.sidebar.open && width >= columns + MIN_MAIN { columns } else { 0 }
    }

    pub(super) fn sidebar_rows(&self) -> Vec<Row> {
        let sidebar = &self.sidebar;
        rows(&sidebar.local, &sidebar.remote, &sidebar.saved, &sidebar.expanded, sidebar.search.as_deref())
    }

    /// Rereads the local servers and their shown files; every `SLOW_REFRESH` also the remote and saved lists, off
    /// this thread.
    pub(super) fn refresh_sidebar(&mut self, live: &[Peer]) {
        self.sidebar.local = live.iter().map(|peer| (peer.clone(), crate::serve::shown(&self.home, peer.pid))).collect();
        // `live` leaves out this process's own card.
        let here = Peer {
            pid: std::process::id(),
            session: self.session_id.clone(),
            title: String::new(),
            cwd: self.cwd.display().to_string(),
            busy: self.working.is_some(),
            started_by: String::new(),
            first_session: self.first_session.clone(),
            socket: PathBuf::new(),
        };
        self.sidebar.local.push((here, self.shown.clone()));
        if self.sidebar.slow_read.is_some_and(|read| read.elapsed() < SLOW_REFRESH) {
            return;
        }
        self.sidebar.slow_read = Some(Instant::now());
        let (home, settings, dir, events) = (self.home.clone(), self.settings.clone(), self.sessions_dir.clone(), self.events.clone());
        std::thread::spawn(move || {
            let mut saved: Vec<(String, SessionInfo)> = Session::list(&dir).into_iter().map(|info| (LOCAL.to_string(), info)).collect();
            saved.extend(crate::tailnet::saved_listing(&settings));
            let (remote, _) = crate::tailnet::listing(&home, &settings);
            let _ = events.send(Msg::Sidebar { remote, saved });
        });
    }

    pub(super) fn sidebar_view(&self, width: usize, height: usize) -> Vec<Line> {
        let rows = self.sidebar_rows();
        let sidebar = &self.sidebar;
        let mut top: Vec<Line> = vec![vec![span(" Sessions", if sidebar.focused { BRIGHT.bold() } else { MUTED.bold() })]];
        if let Some(query) = &sidebar.search {
            top.push(vec![span(" / ", DIM), span(format!("{query}{CURSOR}"), BRIGHT)]);
        }
        let hint = if sidebar.confirm_stop {
            " x again stops it"
        } else if sidebar.rename.is_some() {
            " enter rename · esc cancel"
        } else if sidebar.focused {
            " n new  r rename  x stop  / find"
        } else {
            ""
        };
        let visible = height.saturating_sub(top.len() + 1).max(1);
        let index = sidebar.index.min(rows.len().saturating_sub(1));
        let offset = (index + 1).saturating_sub(visible);
        let now = now_ms();
        let mut lines = top;
        for (n, row) in rows.iter().enumerate().skip(offset).take(visible) {
            let selected = sidebar.focused && n == index;
            let mut line = self.sidebar_row(row, selected, width, now);
            if selected {
                for piece in &mut line {
                    piece.style = piece.style.on(238);
                }
            }
            lines.push(line);
        }
        lines.resize(height.saturating_sub(1), Vec::new());
        lines.push(vec![span(hint, DIM)]);
        lines.into_iter().map(|line| truncate(&line, width)).collect()
    }

    fn sidebar_row(&self, row: &Row, selected: bool, width: usize, now: u64) -> Line {
        let fill = |left: Line, right: Line| {
            let gap = width.saturating_sub(line_width(&left) + line_width(&right));
            let mut line = truncate(&left, width.saturating_sub(line_width(&right) + 1));
            line.push(span(" ".repeat(gap.max(1)), PLAIN));
            line.extend(right);
            line
        };
        match row {
            Row::Computer(name) => vec![span(format!(" {}", if name == LOCAL { "This computer".to_string() } else { printable(name) }), MUTED.bold())],
            Row::Folder { cwd, .. } => {
                let name = Path::new(cwd).file_name().map_or_else(|| cwd.clone(), |name| name.to_string_lossy().into_owned());
                fill(vec![span(format!(" {}", printable(&name)), NOTICE_TEXT.bold())], vec![span("+ ", DIM)])
            }
            Row::Older { count, .. } => vec![span(format!("   +{count} older"), DIM)],
            Row::Session(item) => {
                let current = item.environment == LOCAL && item.id == self.session_id;
                let (glyph, style) = match item.shown {
                    None => (" ", DIM),
                    Some(_) if !item.reachable => ("○", DIM),
                    Some(Shown { state: State::Waiting, .. }) => ("?", WARN),
                    Some(Shown { state: State::Working, .. }) => ("●", WARN),
                    Some(Shown { state: State::Background, .. }) => ("◐", WARN),
                    Some(Shown { unseen: true, .. }) => ("●", SYSTEM),
                    Some(_) => ("●", OK),
                };
                let title = if item.title.is_empty() { item.id.clone() } else { printable(&item.title) };
                let title = match (&self.sidebar.rename, selected) {
                    (Some(name), true) => format!("{name}{CURSOR}"),
                    _ => title,
                };
                let title_style = if current {
                    BRIGHT.bold()
                } else if item.shown.is_some() {
                    BRIGHT
                } else {
                    MUTED
                };
                let mut right = Vec::new();
                if let Some(shown) = item.shown.as_ref().filter(|shown| shown.added + shown.removed > 0) {
                    right.push(span(format!("+{}", shown.added), OK));
                    right.push(span(format!(" -{} ", shown.removed), ERROR));
                }
                right.push(span(ago(item.at, now), DIM));
                fill(vec![span(if current { " ▌" } else { "  " }, SYSTEM), span(glyph, style), span(" ", PLAIN), span(title, title_style)], right)
            }
        }
    }

    /// Keys the sidebar takes in any state; true when it took `key`.
    pub(super) fn sidebar_global_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('b') if ctrl => {
                if !self.sidebar.open {
                    self.sidebar.open = true;
                    self.sidebar.focused = true;
                } else {
                    self.sidebar.focused = !self.sidebar.focused;
                }
                self.select_current_session();
            }
            KeyCode::Char('g') if ctrl => {
                self.sidebar.open = true;
                self.sidebar.focused = true;
                self.sidebar.search = Some(String::new());
                self.select_first_match();
            }
            KeyCode::Up | KeyCode::Down if ctrl => {
                let sessions: Vec<SessionRow> = self.sidebar_rows().into_iter().filter_map(|row| if let Row::Session(item) = row { Some(item) } else { None }).collect();
                let Some(here) = sessions.iter().position(|item| item.environment == LOCAL && item.id == self.session_id) else { return true };
                let next = if key.code == KeyCode::Up { here.checked_sub(1) } else { Some(here + 1) };
                if let Some(item) = next.and_then(|next| sessions.get(next)) {
                    self.open_sidebar_item(item.clone());
                }
            }
            KeyCode::Char(digit @ '1'..='9') if alt => {
                let n = digit as usize - '1' as usize;
                let item = self.sidebar_rows().into_iter().filter_map(|row| if let Row::Session(item) = row { Some(item) } else { None }).nth(n);
                if let Some(item) = item {
                    self.open_sidebar_item(item);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn sidebar_key(&mut self, key: KeyEvent) {
        let rows = self.sidebar_rows();
        let selected = rows.get(self.sidebar.index).cloned();
        let stopping = std::mem::take(&mut self.sidebar.confirm_stop);
        if let Some(name) = &mut self.sidebar.rename {
            match key.code {
                KeyCode::Char(c) => name.push(c),
                KeyCode::Backspace => _ = name.pop(),
                KeyCode::Enter => {
                    let name = self.sidebar.rename.take().expect("matched above");
                    if let Some(Row::Session(item)) = selected {
                        self.rename_sidebar_item(&item, name.trim());
                    }
                }
                KeyCode::Esc => self.sidebar.rename = None,
                _ => {}
            }
            return;
        }
        if let Some(query) = &mut self.sidebar.search {
            match key.code {
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    query.push(c);
                    self.select_first_match();
                    return;
                }
                KeyCode::Backspace => {
                    query.pop();
                    self.select_first_match();
                    return;
                }
                KeyCode::Esc => {
                    self.sidebar.search = None;
                    return;
                }
                _ => {}
            }
        }
        let last = rows.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => self.sidebar.focused = false,
            KeyCode::Up => self.sidebar.index = self.sidebar.index.min(last).saturating_sub(1),
            KeyCode::Down => self.sidebar.index = (self.sidebar.index + 1).min(last),
            KeyCode::Enter => {
                if let Some(row) = selected {
                    self.pick_sidebar_row(row);
                }
            }
            KeyCode::Char('n') => {
                if let Some(Row::Folder { environment, cwd } | Row::Older { environment, cwd, .. }) = selected {
                    self.new_sidebar_session(&environment, &cwd);
                } else if let Some(Row::Session(item)) = selected {
                    self.new_sidebar_session(&item.environment, &item.cwd);
                }
            }
            KeyCode::Char('r') => {
                if let Some(Row::Session(item)) = selected {
                    self.sidebar.rename = Some(item.title);
                }
            }
            KeyCode::Char('x') => match selected {
                Some(Row::Session(SessionRow { pid: Some(pid), id, .. })) if stopping => {
                    if let Err(error) = crate::serve::stop(&self.home, pid) {
                        self.push(Item::Error(format!("Cannot stop session {id}: {error}")));
                    }
                }
                Some(Row::Session(SessionRow { environment, id, shown: Some(_), pid: None, .. })) if stopping => {
                    let settings = self.settings.clone();
                    self.in_background(move || crate::tailnet::end(&settings, &environment, &id).map(|()| None));
                }
                Some(Row::Session(SessionRow { shown: Some(_), .. })) => self.sidebar.confirm_stop = true,
                _ => {}
            },
            KeyCode::Char('/') => {
                self.sidebar.search = Some(String::new());
                self.select_first_match();
            }
            KeyCode::Char('h') => {
                self.sidebar.open = false;
                self.sidebar.focused = false;
            }
            _ => {}
        }
    }

    /// A click in the sidebar, `column` and `row` within it: picks the row, or on a folder's "+" starts a session there.
    pub(super) fn sidebar_mouse(&mut self, mouse: MouseEvent) {
        let rows = self.sidebar_rows();
        let top = 1 + usize::from(self.sidebar.search.is_some());
        let visible = self.size.1.saturating_sub(top + 1).max(1);
        match mouse.kind {
            MouseEventKind::ScrollUp => self.sidebar.index = self.sidebar.index.saturating_sub(1),
            MouseEventKind::ScrollDown => self.sidebar.index = (self.sidebar.index + 1).min(rows.len().saturating_sub(1)),
            MouseEventKind::Down(MouseButton::Left) => {
                let offset = (self.sidebar.index.min(rows.len().saturating_sub(1)) + 1).saturating_sub(visible);
                let Some(n) = usize::from(mouse.row).checked_sub(top).map(|row| row + offset) else { return };
                let Some(row) = rows.get(n).cloned() else { return };
                self.sidebar.index = n;
                let on_plus = usize::from(mouse.column) + 3 >= self.settings.sidebar_width;
                match row {
                    Row::Folder { environment, cwd } if on_plus => self.new_sidebar_session(&environment, &cwd),
                    row => self.pick_sidebar_row(row),
                }
            }
            _ => {}
        }
    }

    /// A search selects its first session, so Enter opens it.
    fn select_first_match(&mut self) {
        self.sidebar.index = self.sidebar_rows().iter().position(|row| matches!(row, Row::Session(_))).unwrap_or(0);
    }

    fn select_current_session(&mut self) {
        let here = self.sidebar_rows().iter().position(|row| matches!(row, Row::Session(item) if item.environment == LOCAL && item.id == self.session_id));
        if let Some(here) = here {
            self.sidebar.index = here;
        }
    }

    fn pick_sidebar_row(&mut self, row: Row) {
        match row {
            Row::Session(item) => self.open_sidebar_item(item),
            Row::Older { environment, cwd, .. } => _ = self.sidebar.expanded.insert((environment, cwd)),
            Row::Computer(_) | Row::Folder { .. } => {}
        }
    }

    /// Moves the typing terminal to `item`: a running server here by its pid, a saved session in a server started for
    /// it, a session on another computer through the terminal, which reaches it over the tailnet.
    fn open_sidebar_item(&mut self, item: SessionRow) {
        self.sidebar.search = None;
        if item.environment == LOCAL && item.id == self.session_id {
            self.sidebar.focused = false;
            return;
        }
        match (item.environment == LOCAL, item.pid, item.shown) {
            (true, Some(pid), _) => self.release_typing_client(|client| client.attach(pid)),
            (true, None, _) => self.start_here(vec!["--resume".into(), item.id], item.cwd),
            (false, _, Some(_)) => self.release_typing_client(|client| client.goto(&item.environment, &Target::Session(item.id))),
            (false, _, None) => self.release_typing_client(|client| client.goto(&item.environment, &Target::Resume { id: item.id, cwd: item.cwd })),
        }
    }

    /// Starts a server here off this thread, which can take a second, and attaches the typing terminal once it listens.
    fn start_here(&mut self, args: Vec<String>, cwd: String) {
        self.hint = Some((format!("Starting a session in {cwd}..."), Instant::now()));
        let home = self.home.clone();
        self.in_background(move || crate::serve::start_detached(&home, &args, Path::new(&cwd)).map(Some).map_err(|error| format!("Cannot start a session in {cwd}: {error}")));
    }

    /// Runs `work` on another thread; a pid it returns gets the typing terminal, an error shows in the transcript.
    fn in_background(&self, work: impl FnOnce() -> Result<Option<u32>, String> + Send + 'static) {
        let events = self.events.clone();
        std::thread::spawn(move || {
            let _ = events.send(Msg::SidebarDone(work()));
        });
    }

    pub(super) fn sidebar_done(&mut self, result: Result<Option<u32>, String>) {
        match result {
            Ok(Some(pid)) => self.release_typing_client(|client| client.attach(pid)),
            Ok(None) => {}
            Err(error) => self.push(Item::Error(error)),
        }
    }

    fn new_sidebar_session(&mut self, environment: &str, cwd: &str) {
        self.sidebar.search = None;
        if environment != LOCAL {
            return self.release_typing_client(|client| client.goto(environment, &Target::New(cwd.to_string())));
        }
        self.start_here(Vec::new(), cwd.to_string());
    }

    fn rename_sidebar_item(&mut self, item: &SessionRow, name: &str) {
        if name.is_empty() {
            return;
        }
        if item.environment != LOCAL {
            let (settings, environment, id, name) = (self.settings.clone(), item.environment.clone(), item.id.clone(), name.to_string());
            self.in_background(move || crate::tailnet::rename(&settings, &environment, &id, &name).map(|()| None));
        } else if item.id == self.session_id {
            let _ = self.commands.send(Command::Rename(name.to_string()));
        } else if let Err(error) = Session::rename_at(self.sessions_dir.join(format!("{}.jsonl", item.id)), name) {
            return self.push(Item::Error(error));
        }
        if let Some((_, info)) = self.sidebar.saved.iter_mut().find(|(environment, info)| *environment == item.environment && info.id == item.id) {
            info.name = Some(name.to_string());
        }
    }

    /// What this session's row shows in every sidebar, written when it changes.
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
        let since = if state == last.state && last.since > 0 { last.since } else { now_ms() };
        let shown = Shown { state, detail, unseen, added: self.git.added, removed: self.git.removed, since };
        if shown != *last {
            crate::serve::write_shown(&self.home, &shown);
            self.shown = shown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(id: &str, cwd: &str, age: u64) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            cwd: cwd.into(),
            name: None,
            title: format!("title {id}"),
            turns: 1,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age),
            parent: None,
            prompt: String::new(),
            model: None,
            effort: None,
        }
    }

    fn running(id: &str, cwd: &str) -> (Peer, Shown) {
        let peer = Peer { pid: 7, session: id.into(), title: format!("live {id}"), cwd: cwd.into(), busy: true, started_by: String::new(), first_session: String::new(), socket: PathBuf::new() };
        (peer, Shown { state: State::Working, since: 2_000_000_000, ..Default::default() })
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Computer(name) => format!("# {name}"),
                Row::Folder { cwd, .. } => format!("> {cwd}"),
                Row::Session(item) => item.id.clone(),
                Row::Older { count, .. } => format!("+{count}"),
            })
            .collect()
    }

    #[test]
    fn a_folder_lists_its_running_sessions_then_three_saved_and_hides_the_older() {
        let saved: Vec<(String, SessionInfo)> = ["a1", "a2", "a3", "a4", "a5"]
            .iter()
            .enumerate()
            .map(|(age, id)| saved(id, "/a", age as u64))
            .chain([saved("b1", "/b", 9), saved("live", "/a", 0)])
            .map(|info| (LOCAL.to_string(), info))
            .collect();
        let local = [running("live", "/a")];
        let shown = rows(&local, &[], &saved, &HashSet::new(), None);
        assert_eq!(names(&shown), ["> /a", "live", "a1", "a2", "a3", "+2", "> /b", "b1"]);
        let Row::Session(live) = &shown[1] else { panic!() };
        assert_eq!(live.title, "title live", "the saved name wins over the card's title");

        let expanded = HashSet::from([(LOCAL.to_string(), "/a".to_string())]);
        assert_eq!(names(&rows(&local, &[], &saved, &expanded, None)).len(), 9);
        assert_eq!(names(&rows(&local, &[], &saved, &HashSet::new(), Some("A5"))), ["> /a", "a5"], "a search reaches the older ones");
    }

    #[test]
    fn sessions_on_other_computers_group_under_their_computer_after_this_one() {
        let remote =
            Listed { environment: "studio".into(), session: "r1".into(), title: "remote".into(), cwd: "/a".into(), busy: false, reachable: true, started_by: String::new(), shown: Shown::default() };
        let saved = [("studio".to_string(), saved("r2", "/b", 0)), (LOCAL.to_string(), saved("l2", "/a", 0))];
        let rows = rows(&[running("l1", "/a")], &[remote], &saved, &HashSet::new(), None);
        assert_eq!(names(&rows), ["# local", "> /a", "l1", "l2", "# studio", "> /a", "r1", "> /b", "r2"]);
        let Row::Session(r2) = &rows[8] else { panic!() };
        assert_eq!((r2.environment.as_str(), r2.shown.clone()), ("studio", None), "a saved session there resumes there");
    }

    #[test]
    fn ago_reads_minutes_hours_and_days() {
        assert_eq!([ago(0, 30_000), ago(0, 120_000), ago(0, 7_200_000), ago(0, 172_800_000)], ["now", "2m", "2h", "2d"]);
    }
}
