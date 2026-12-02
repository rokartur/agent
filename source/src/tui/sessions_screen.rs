use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Activity {
    Working,
    Ready,
    Inactive,
}

impl Activity {
    fn label(self) -> &'static str {
        match self {
            Activity::Working => "Working",
            Activity::Ready => "Ready",
            Activity::Inactive => "Inactive",
        }
    }
}

/// The sessions screen's filter tabs, in order; None shows all.
const FILTERS: [Option<Activity>; 4] = [None, Some(Activity::Working), Some(Activity::Ready), Some(Activity::Inactive)];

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
}

/// Every saved session as a tree: grouped by folder, newest first, each followed by the sessions it started and its subagents.
/// `saved` is `Session::list_all`, newest first; `runs` are this session's subagents.
pub(super) fn session_rows(saved: &[SessionInfo], live: &[Peer], current: &str, current_busy: bool, runs: &[Arc<Run>]) -> Vec<SessionRow> {
    let parent_of = |info: &SessionInfo| -> Option<String> {
        if info.parent.is_some() {
            return info.parent.clone();
        }
        let peer = live.iter().find(|peer| peer.session == info.id).filter(|peer| !peer.started_by.is_empty())?;
        live.iter().find(|starter| starter.first_session == peer.started_by).map(|starter| starter.session.clone())
    };
    let parents: Vec<Option<String>> = saved.iter().map(|info| parent_of(info).filter(|parent| saved.iter().any(|s| s.id == *parent))).collect();
    let mut folders: Vec<&str> = Vec::new();
    for (info, parent) in saved.iter().zip(&parents) {
        if parent.is_none() && !folders.contains(&info.cwd.as_str()) {
            folders.push(&info.cwd);
        }
    }
    let mut rows = Vec::new();
    for folder in folders {
        for (index, info) in saved.iter().enumerate() {
            if parents[index].is_none() && info.cwd == folder {
                push_tree(&mut rows, saved, &parents, index, 0, &Open::Here, live, current, current_busy, runs);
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
    live: &[Peer],
    current: &str,
    current_busy: bool,
    runs: &[Arc<Run>],
) {
    let info = &saved[index];
    let run = runs.iter().find(|run| run.state.lock().unwrap().session.as_deref().is_some_and(|path| Path::new(path).file_stem().is_some_and(|stem| *stem == *info.id)));
    let (activity, open) = if info.id == current {
        (if current_busy { Activity::Working } else { Activity::Ready }, Open::Here)
    } else if let Some(peer) = live.iter().find(|peer| peer.session == info.id) {
        (if peer.busy { Activity::Working } else { Activity::Ready }, Open::Attach(peer.pid))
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
        turns: info.turns,
        prompt,
        model: info.model.as_deref().map(printable),
        effort: info.effort.as_deref().map(printable),
    });
    for child in 0..saved.len() {
        if parents[child].as_deref() == Some(info.id.as_str()) {
            push_tree(rows, saved, parents, child, depth + 1, &open, live, current, current_busy, runs);
        }
    }
}

impl App {
    pub(super) fn open_sessions_screen(&mut self) {
        let saved = Session::list_all(&self.sessions_dir);
        let live = crate::serve::live(&self.home);
        let runs = self.subagents.lock().unwrap().list.clone();
        let rows = session_rows(&saved, &live, &self.session_id, self.working.is_some(), &runs);
        let index = rows.iter().position(|row| row.id == self.session_id).unwrap_or(0);
        self.panel = Some(Panel::Sessions { filter: 0, index, rows });
    }

    pub(super) fn sessions_key(&mut self, code: KeyCode) {
        let Some(Panel::Sessions { filter, index, rows }) = self.panel.as_mut() else { unreachable!("panel_key checks the panel") };
        let shown = rows.iter().filter(|row| FILTERS[*filter].is_none_or(|wanted| row.activity == wanted)).count();
        match code {
            KeyCode::Esc | KeyCode::Right => self.panel = None,
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(shown.saturating_sub(1)),
            KeyCode::Tab => (*filter, *index) = ((*filter + 1) % FILTERS.len(), 0),
            KeyCode::BackTab => (*filter, *index) = ((*filter + FILTERS.len() - 1) % FILTERS.len(), 0),
            KeyCode::Char('n') => {
                self.panel = None;
                self.submit("/clear".into(), false);
            }
            KeyCode::Enter if shown > 0 => {
                let open = rows.iter().filter(|row| FILTERS[*filter].is_none_or(|wanted| row.activity == wanted)).nth(*index).expect("index stays below shown").open.clone();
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

    /// The sessions screen: filter tabs with counts, then the session tree by folder with status and age, the selected row on a band.
    pub(super) fn sessions_view(&self, width: usize, height: usize) -> Vec<Line> {
        let Some(Panel::Sessions { filter, index, rows }) = &self.panel else { unreachable!("frame checks the panel") };
        let mut tabs = Vec::new();
        for (tab, wanted) in FILTERS.iter().enumerate() {
            let count = rows.iter().filter(|row| wanted.is_none_or(|wanted| row.activity == wanted)).count();
            let label = format!("{} {count}", wanted.map_or("All", Activity::label));
            tabs.push(if tab == *filter { span(format!(" {label} "), ACTIVE_TAB) } else { span(format!(" {label} "), MUTED) });
            tabs.push(span("  ", PLAIN));
        }
        let mut lines = vec![vec![span("Sessions", BRIGHT.bold())], overlay_right(&tabs, vec![span("tab", BRIGHT.bold()), span(" filter", MUTED)], width), vec![span("─".repeat(width), DIM)]];
        // The details pane opens right of the list from 100 columns: " │ " and 40% of the width.
        let list_width = if width >= 100 { width * 3 / 5 } else { width };
        let (status_width, age_width) = (10, 9);
        let title_width = list_width.saturating_sub(status_width + age_width + 4);
        lines.push(vec![span(format!("    {:<title_width$}{:<status_width$}{:>age_width$}", "Session", "Status", "Updated"), MUTED)]);
        let mut body = Vec::new();
        let mut selected_line = 0;
        let mut selected_row = None;
        let mut folder = None;
        let home = self.home.display().to_string();
        let shown = rows.iter().filter(|row| FILTERS[*filter].is_none_or(|wanted| row.activity == wanted));
        for (position, row) in shown.enumerate() {
            if row.depth == 0 && folder != Some(&row.cwd) {
                folder = Some(&row.cwd);
                let count = rows.iter().filter(|other| other.depth == 0 && other.cwd == row.cwd).count();
                body.push(vec![span(row.cwd.replacen(&home, "~", 1), MUTED), span(format!("  {count}"), DIM)]);
            }
            let (glyph, glyph_style) = match row.activity {
                Activity::Working => ("● ", OK),
                Activity::Ready => ("○ ", BRIGHT),
                Activity::Inactive => ("○ ", DIM),
            };
            let branch = if row.depth == 0 { String::new() } else { format!("{}└ ", "  ".repeat(row.depth - 1)) };
            let selected = position == *index;
            let style = if selected {
                BRIGHT.bold()
            } else if row.activity == Activity::Inactive {
                MUTED
            } else {
                PLAIN
            };
            let lead = vec![span(if selected { "› " } else { "  " }, if selected { BRIGHT.bold() } else { PLAIN }), span(format!("  {branch}"), DIM), span(glyph, glyph_style)];
            let mut title = lead.clone();
            title.push(span(&row.title, style));
            let title = truncate(&title, title_width + 4 - 1);
            let mut line = title.clone();
            line.push(span(" ".repeat((title_width + 4).saturating_sub(line_width(&title))), PLAIN));
            let updated = match row.modified.elapsed().map_or(0, |since| since.as_secs()) {
                0..60 => "now".to_string(),
                _ => format!("{} ago", age(row.modified)),
            };
            line.push(span(format!("{:<status_width$}{updated:>age_width$}", row.activity.label()), style));
            if selected {
                selected_line = body.len();
                selected_row = Some(row);
                line.push(span(" ".repeat(list_width.saturating_sub(line_width(&line))), PLAIN));
                for part in &mut line {
                    part.style.bg = Some(SELECTED_BG);
                }
            }
            body.push(line);
        }
        if body.is_empty() {
            body.push(vec![span("  No sessions.", MUTED)]);
        }
        let room = height.saturating_sub(lines.len() + 2);
        let first = (selected_line + 1).saturating_sub(room);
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
        lines.push(vec![span("↑↓ move     enter open     n new     tab filter     esc back", MUTED)]);
        lines
    }
}

const SELECTED_BG: u8 = 24;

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

    fn peer(session: &str, busy: bool, started_by: &str) -> Peer {
        Peer { pid: 7, session: session.into(), title: String::new(), cwd: String::new(), busy, started_by: started_by.into(), first_session: format!("first-{session}"), socket: PathBuf::new() }
    }

    #[test]
    fn sessions_nest_their_subagents_and_the_sessions_they_started_under_them_by_folder() {
        let saved = [info("a", "/one", None), info("b", "/two", None), info("a-sub", "/one", Some("a")), info("started", "/two", None), info("c", "/one", None)];
        let live = [peer("a", true, ""), peer("started", false, "first-a")];
        let rows = session_rows(&saved, &live, "c", false, &[]);
        let tree: Vec<(&str, usize, Activity)> = rows.iter().map(|row| (row.id.as_str(), row.depth, row.activity)).collect();
        assert_eq!(tree, [("a", 0, Activity::Working), ("a-sub", 1, Activity::Inactive), ("started", 1, Activity::Ready), ("c", 0, Activity::Ready), ("b", 0, Activity::Inactive)]);
        assert!(matches!(rows[1].open, Open::Attach(7)), "another session's subagent opens that session");
        assert!(matches!(rows[3].open, Open::Here));
        assert!(matches!(&rows[4].open, Open::Resume(id) if id == "b"));
    }

    #[test]
    fn details_show_the_model_and_wrap_the_whole_prompt() {
        let saved = [SessionInfo { prompt: "fix the login\nthen the long logout bug".into(), model: Some("gpt-5".into()), ..info("a", "/home/me/web", None) }];
        let rows = session_rows(&saved, &[], "other", false, &[]);
        let details: Vec<String> = session_details(&rows[0], 20, "/home/me").iter().map(|line| line.iter().map(|part| part.text.as_str()).collect::<String>().trim_end().to_string()).collect();
        assert!(details.contains(&"Model: gpt-5".to_string()) && details.contains(&"Reasoning: unknown".to_string()), "{details:?}");
        assert!(details.contains(&"~/web".to_string()));
        assert!(details.ends_with(&["fix the login".to_string(), "then the long logout".to_string(), "bug".to_string()]), "{details:?}");
    }
}
