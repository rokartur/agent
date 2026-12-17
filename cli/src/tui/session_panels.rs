use super::*;

impl App {
    pub(super) fn open_resume(&mut self) {
        let sessions: Vec<SessionInfo> = Session::list(&self.sessions_dir).into_iter().filter(|s| s.id != self.session_id).collect();
        self.panel = Some(Panel::Resume(ResumePanel { all: false, index: 0, sessions }));
    }

    pub(super) fn resume_key(&mut self, code: KeyCode) {
        let cwd = self.cwd.display().to_string();
        let Some(Panel::Resume(resume)) = self.panel.as_mut() else { return };
        if let Some(id) = resume.key(code, &cwd) {
            self.panel = None;
            self.start(Command::Resume(id));
        }
    }

    pub(super) fn resume_panel(&self, resume: &ResumePanel, width: usize) -> Vec<Line> {
        let ResumePanel { all, index, .. } = resume;
        let rows: Vec<list::Row> = resume
            .visible(&self.cwd.display().to_string())
            .into_iter()
            .enumerate()
            .map(|(row, s)| {
                let workspace = Path::new(&s.cwd).file_name().map_or(s.cwd.clone(), |n| n.to_string_lossy().into_owned());
                let turns = if s.turns == 1 { "1 turn".to_string() } else { format!("{} turns", s.turns) };
                let title: String = s.name.clone().unwrap_or_else(|| s.title.clone()).chars().take(40).collect();
                let style = if row == *index { BRIGHT.bold() } else { MUTED };
                list::Row { left: title, right: vec![span(format!("{workspace} · {} · {turns}", age(s.modified)), style)] }
            })
            .collect();
        let view = list::List {
            title: format!("Sessions {}", rows.len()),
            tabs: &["Current workspace", "All workspaces"],
            tab: usize::from(*all),
            search: None,
            rows: &rows,
            selected: *index,
            empty: "No saved sessions.",
            hint: "↑↓ navigate     tab scope     enter resume     esc close",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn open_running(&mut self) {
        let sessions = crate::serve::live(&self.home).into_iter().filter(|peer| peer.session != self.session_id).collect();
        self.panel = Some(Panel::Running { index: 0, sessions, confirm: false });
    }

    /// /back: moves the typing terminal to the session whose StartSession started this one.
    pub(super) fn back_to_starter(&mut self) {
        let Some(started_by) = self.started_by.clone() else { return self.system("back", "No session started this one.") };
        // A remote starter's `device:` prefix matches no local first_session, so it lands in the error below.
        let Some(starter) = crate::serve::live(&self.home).into_iter().find(|peer| peer.first_session == started_by) else {
            return self.system("back", "The session that started this one no longer runs on this computer.");
        };
        self.release_typing_client(|client| client.attach(starter.pid));
    }

    pub(super) fn running_key(&mut self, code: KeyCode) {
        let Some(Panel::Running { index, sessions, confirm }) = self.panel.as_mut() else { return };
        let stopping = std::mem::take(confirm);
        match code {
            KeyCode::Esc => self.panel = None,
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(sessions.len().saturating_sub(1)),
            KeyCode::Enter if !sessions.is_empty() => {
                let pid = sessions[*index].pid;
                self.panel = None;
                self.release_typing_client(|client| client.attach(pid));
            }
            KeyCode::Char('x') if !sessions.is_empty() && stopping => {
                let peer = sessions.remove(*index);
                *index = (*index).min(sessions.len().saturating_sub(1));
                if let Err(e) = crate::serve::stop(&self.home, peer.pid) {
                    self.push(Item::Error(format!("Cannot stop session {}: {e}", peer.session)));
                }
            }
            KeyCode::Char('x') if !sessions.is_empty() => *confirm = true,
            _ => {}
        }
    }

    pub(super) fn running_panel(&self, index: &usize, sessions: &[Peer], confirm: &bool, width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = sessions
            .iter()
            .enumerate()
            .map(|(row, peer)| {
                let name = if peer.title.is_empty() { &peer.session } else { &peer.title };
                let state = if peer.busy { "working" } else { "idle" };
                let style = if row == *index { BRIGHT.bold() } else { MUTED };
                // Cards are files any process of this user writes, so their text could carry escape codes.
                let printable = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
                list::Row { left: printable(name).chars().take(40).collect(), right: vec![span(format!("{} · {state}", printable(&peer.cwd)), style)] }
            })
            .collect();
        let hint = if *confirm { "x again stops it     any other key keeps it" } else { "↑↓ navigate     enter attach     x stop     esc close" };
        let view = list::List { title: format!("Running {}", rows.len()), tabs: &[], tab: 0, search: None, rows: &rows, selected: *index, empty: "No other session is running.", hint };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn open_history(&mut self) {
        let mut entries = history::load(&self.home.join(".agents"));
        entries.reverse();
        self.panel = Some(Panel::History(HistoryPanel { entries, tab: 0, query: Editor::new(), index: 0 }));
    }

    pub(super) fn history_key(&mut self, key: KeyEvent) {
        let Some(Panel::History(history)) = self.panel.as_mut() else { return };
        let Some(prompt) = history.key(key, &self.cwd, &self.session_id) else { return };
        self.panel = None;
        self.editor.set(&prompt);
        // The old selection may reach rows a shorter prompt no longer has.
        self.input_selection = Selection::default();
    }

    pub(super) fn history_panel(&self, history: &HistoryPanel, width: usize) -> Vec<Line> {
        let HistoryPanel { tab, query, index, .. } = history;
        let rows: Vec<list::Row> =
            history.matches(&self.cwd, &self.session_id).iter().map(|prompt| list::Row { left: prompt.split_whitespace().collect::<Vec<_>>().join(" "), right: Vec::new() }).collect();
        let view = list::List {
            title: "History".into(),
            tabs: &history::SCOPES,
            tab: *tab,
            search: Some(query.field(None)),
            rows: &rows,
            selected: *index,
            empty: "No matching prompts.",
            hint: "↑↓ navigate     enter insert     tab scope     esc close",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn rewind_key(&mut self, code: KeyCode) {
        let Some(Panel::Rewind { index, points }) = self.panel.as_mut() else { return };
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(points.len() - 1),
            KeyCode::Enter => {
                let entry = rewind_entry(&self.entries, points, *index);
                let point = points.swap_remove(*index);
                self.panel = None;
                let _ = self.commands.send(Command::Rewind { at: point.at, entry });
                self.restore_draft(point);
            }
            _ => {}
        }
    }

    pub(super) fn rewind_panel(&self, index: &usize, points: &[RewindPoint], width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = points.iter().map(|point| list::Row { left: point.text.lines().next().unwrap_or_default().chars().take(60).collect(), right: Vec::new() }).collect();
        let view = list::List {
            title: "Rewind".into(),
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: *index,
            empty: "",
            hint: "↑↓ navigate     enter rewind here, restoring the files it changed     esc close",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn changes_key(&mut self, code: KeyCode) {
        let Some(Panel::Changes { files, index }) = self.panel.as_mut() else { return };
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(files.len() - 1),
            KeyCode::Enter => {
                let (files, index) = (std::mem::take(files), *index);
                let lines = diff::diff_lines(&files[index]);
                self.panel = Some(Panel::Diff { files, index, scroll: DIFF_TOP, lines });
            }
            _ => {}
        }
    }

    pub(super) fn changes_panel(&self, files: &[FileChange], index: &usize, width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = files.iter().map(|file| list::Row { left: file.path.clone(), right: diff_stat(&file.diff) }).collect();
        let view = list::List { title: "Changes".into(), tabs: &[], tab: 0, search: None, rows: &rows, selected: *index, empty: "", hint: "↑↓ navigate     enter show diff     esc close" };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn worktrees_key(&mut self, code: KeyCode) {
        let Some(Panel::Worktrees(worktrees)) = self.panel.as_mut() else { return };
        match worktrees.key(code) {
            WorktreesKey::Stay => {}
            WorktreesKey::Warn(text) => self.warn("worktree", text),
            WorktreesKey::Close => self.panel = None,
            WorktreesKey::Move(path) => {
                self.panel = None;
                self.start(Command::Worktree(path));
            }
            WorktreesKey::Switch(branch) => {
                self.panel = None;
                match worktree::switch(&self.cwd, &branch) {
                    Ok(()) => {
                        self.system("worktree", format!("Switched to {branch}"));
                        self.git_due = Some(Instant::now());
                    }
                    Err(error) => self.push(Item::Error(error)),
                }
            }
            WorktreesKey::Remove(path) => {
                self.panel = None;
                // Deleting a checkout with node_modules takes seconds, so it runs off the UI thread.
                self.system("worktree", format!("Removing {}", path.display()));
                let (cwd, events) = (self.cwd.clone(), self.events.clone());
                std::thread::spawn(move || {
                    let result = worktree::remove(&cwd, &path);
                    let _ = events.send(Msg::WorktreeRemoved(path, result));
                });
            }
        }
    }

    pub(super) fn worktrees_panel(&self, worktrees: &WorktreesPanel, width: usize) -> Vec<Line> {
        let WorktreesPanel { confirm, index, worktrees, branches, current } = worktrees;
        let home = std::env::var("HOME").unwrap_or_default();
        let mut rows: Vec<list::Row> = worktrees
            .iter()
            .map(|w| {
                let mark = if w.path == *current { "✓ " } else { "  " };
                let path = w.path.display().to_string().replacen(&home, "~", 1);
                list::Row { left: format!("{mark}{}", w.branch), right: vec![span(path, MUTED)] }
            })
            .collect();
        rows.extend(branches.iter().map(|branch| list::Row { left: format!("  {branch}"), right: vec![span("branch, switch here", DIM)] }));
        let view = list::List {
            title: if *confirm { format!("Remove {}? Its ignored files go with it.", worktrees[*index].branch) } else { "Worktrees and branches".into() },
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: *index,
            empty: "",
            hint: if *confirm { "d again removes it, the branch stays     any other key cancels" } else { "↑↓ navigate     enter move session or switch branch     d remove     esc close" },
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn todos_key(&mut self, code: KeyCode) {
        let Some(Panel::Todos { index }) = self.panel.as_mut() else { return };
        let mut todos = self.todos.lock().unwrap();
        let positions: Vec<usize> = (0..todos.tasks.len()).filter(|i| todos.tasks[*i].status != Status::Deleted).collect();
        *index = (*index).min(positions.len().saturating_sub(1));
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(positions.len().saturating_sub(1)),
            KeyCode::Char(' ') if !positions.is_empty() => todos.cycle(positions[*index]),
            KeyCode::Char('d') if !positions.is_empty() => todos.delete(positions[*index]),
            _ => {}
        }
    }

    pub(super) fn todos_panel(&self, index: &usize, width: usize) -> Vec<Line> {
        let todos = self.todos.lock().unwrap();
        let rows: Vec<list::Row> = todos.visible().map(|t| list::Row { left: format!("#{} {}", t.id, t.subject), right: vec![span(t.status.as_str(), todo_style(t.status))] }).collect();
        let view = list::List {
            title: format!("Todos {}", rows.len()),
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: *index,
            empty: "No todos.",
            hint: "↑↓ navigate     space status     d delete     esc close",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn agents_key(&mut self, code: KeyCode) {
        let tabs = self.pill_tabs();
        let Some(Panel::Agents { row }) = self.panel.as_mut() else { return };
        let workflows = footer_workflows(&self.workflows);
        let pills = tabs.len();
        let last = pills + workflows.len();
        let selected = (*row).min(last);
        let workflow = selected.checked_sub(1 + pills).map(|offset| workflows[offset].clone());
        match code {
            KeyCode::Up if selected > 1 => *row = selected - 1,
            KeyCode::Down => *row = (selected + 1).min(last),
            // The pills share one line, so ←/→ walk between them too.
            KeyCode::Left if (2..=pills).contains(&selected) => *row = selected - 1,
            KeyCode::Right if (1..pills).contains(&selected) => *row = selected + 1,
            KeyCode::Char('x') => {
                if let Some(workflow) = workflow {
                    workflow.stop();
                }
            }
            KeyCode::Enter if (1..=pills).contains(&selected) => self.open_tasks(tabs[selected - 1]),
            KeyCode::Enter => self.panel = workflow.map(|workflow| Panel::WorkflowRun { id: workflow.id.clone(), phase: None, index: 0 }),
            KeyCode::Up | KeyCode::Esc => self.panel = None,
            _ => {}
        }
    }

    /// The /tasks tabs whose pill shows under the footer, in pill order.
    pub(super) fn pill_tabs(&self) -> Vec<TaskTab> {
        let shown = [
            (self.terminals.lock().unwrap().running() > 0, TaskTab::Shells),
            (footer_agents(&self.subagents.lock().unwrap()) > 0, TaskTab::Agents),
            (!self.started_sessions.is_empty(), TaskTab::Sessions),
            (!self.crons.lock().unwrap().jobs().is_empty(), TaskTab::Scheduled),
        ];
        shown.into_iter().filter(|(shown, _)| *shown).map(|(_, tab)| tab).collect()
    }

    /// Sorts only on open, so a task that finishes does not move under the cursor while the panel is up.
    pub(super) fn open_tasks(&mut self, tab: TaskTab) {
        self.terminals.lock().unwrap().running_first();
        self.subagents.lock().unwrap().running_first();
        self.panel = Some(Panel::Tasks { tab, index: 0 });
    }

    pub(super) fn tasks_key(&mut self, code: KeyCode) {
        let Some(Panel::Tasks { tab, index }) = self.panel.as_mut() else { return };
        let terminals = self.terminals.lock().unwrap().list.clone();
        let runs = self.subagents.lock().unwrap().list.clone();
        let job_ids: Vec<String> = self.crons.lock().unwrap().jobs().iter().map(|job| job.id.clone()).collect();
        let mut tabs = vec![TaskTab::Shells, TaskTab::Agents];
        if !self.started_sessions.is_empty() || *tab == TaskTab::Sessions {
            tabs.push(TaskTab::Sessions);
        }
        if !job_ids.is_empty() || *tab == TaskTab::Scheduled {
            tabs.push(TaskTab::Scheduled);
        }
        let len = match tab {
            TaskTab::Shells => terminals.len(),
            TaskTab::Agents => runs.len(),
            TaskTab::Sessions => self.started_sessions.len(),
            TaskTab::Scheduled => job_ids.len(),
        };
        let at = tabs.iter().position(|shown| shown == tab).expect("the open tab is listed");
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(len.saturating_sub(1)),
            KeyCode::Tab | KeyCode::Right => (*tab, *index) = (tabs[(at + 1) % tabs.len()], 0),
            KeyCode::BackTab | KeyCode::Left => (*tab, *index) = (tabs[(at + tabs.len() - 1) % tabs.len()], 0),
            _ if *index >= len => {}
            KeyCode::Char('x') => match tab {
                TaskTab::Shells => _ = terminals[*index].stop(),
                TaskTab::Agents => runs[*index].stop(),
                TaskTab::Sessions => {
                    let peer = self.started_sessions.remove(*index);
                    *index = (*index).min(self.started_sessions.len().saturating_sub(1));
                    if let Err(e) = crate::serve::stop(&self.home, peer.pid) {
                        self.push(Item::Error(format!("Cannot stop session {}: {e}", peer.session)));
                    }
                }
                TaskTab::Scheduled => {
                    self.crons.lock().unwrap().cancel(&job_ids[*index]);
                    *index = (*index).min(job_ids.len().saturating_sub(2));
                }
            },
            KeyCode::Enter => match tab {
                TaskTab::Shells => self.panel = Some(Panel::Terminal { index: *index, scroll: 0, loaded: None, lines: Vec::new() }),
                TaskTab::Agents => {
                    let run = runs[*index].clone();
                    self.view_run(Some(run));
                }
                TaskTab::Sessions => {
                    let pid = self.started_sessions[*index].pid;
                    self.panel = None;
                    self.release_typing_client(|client| client.attach(pid));
                }
                TaskTab::Scheduled => {}
            },
            _ => {}
        }
    }

    pub(super) fn usage_key(&mut self, code: KeyCode) {
        let Some(Panel::Usage { tab, .. }) = self.panel.as_mut() else { return };
        if !matches!(code, KeyCode::Tab | KeyCode::BackTab) {
            return;
        }
        let tabs = USAGE_TABS.len();
        *tab = if code == KeyCode::Tab { (*tab + 1) % tabs } else { (*tab + tabs - 1) % tabs };
    }

    pub(super) fn usage_panel(&self, tab: &usize, totals: &Option<usage::Totals>, width: usize) -> Vec<Line> {
        if *tab == 0 {
            let accounts: Vec<AccountView> = self.client.accounts().into_iter().filter(|a| a.oauth && crate::api::accounts::reports_usage(&a.provider)).collect();
            return limits_panel(&accounts, width, crate::process::now_ms());
        }
        let rows = match totals {
            None => Vec::new(),
            Some(usage::Totals { days, .. }) if *tab == 1 => return overview_panel(days, width, crate::process::now_ms()),
            Some(usage::Totals { days, .. }) if *tab == 2 => return daily_panel(days, width, crate::process::now_ms()),
            Some(report) => usage_rows(&report.scopes[tab - 3], &self.client.catalog()),
        };
        let view = list::List {
            title: "Usage".to_string(),
            tabs: &USAGE_TABS,
            tab: *tab,
            search: None,
            rows: &rows,
            selected: rows.len().saturating_sub(1),
            empty: if totals.is_some() { "No usage recorded yet." } else { "Reading the session logs…" },
            hint: "tab scope     $ billed by OpenRouter, else at list prices; subscriptions do not bill     esc close",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn accounts_key(&mut self, key: KeyEvent) {
        let Some(Panel::Accounts { logout, query, index }) = self.panel.as_mut() else { return };
        let code = key.code;
        let accounts = matching_accounts(self.client.accounts(), &query.text());
        let logout = *logout;
        match code {
            KeyCode::Up | KeyCode::Down if !logout && key.modifiers.contains(KeyModifiers::SHIFT) => {
                let Some(account) = accounts.get(*index) else { return };
                if let Err(error) = self.client.move_account(&account.provider, &account.name, code == KeyCode::Up) {
                    return self.push(Item::Error(error));
                }
                let moved = matching_accounts(self.client.accounts(), &query.text());
                *index = moved.iter().position(|a| a.provider == account.provider && a.name == account.name).unwrap_or(*index);
            }
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(accounts.len().saturating_sub(1)),
            KeyCode::Tab if !logout => {
                let events = self.events.clone();
                self.client.check_accounts(move || {
                    let _ = events.send(Msg::UsageFetched);
                });
            }
            KeyCode::Enter => {
                let Some(account) = accounts.get(*index) else { return };
                self.panel = None;
                if !logout {
                    // For this session only, like a resumed session's account: /settings saves only the keys it changes.
                    self.settings.default_accounts.insert(account.provider.clone(), account.name.clone());
                    self.client.configure(&self.settings);
                    let _ = self.commands.send(Command::AccountPicked(Some((account.provider.clone(), account.name.clone()))));
                    self.system(
                        "account",
                        format!(
                            "This session uses {} account {}{}.",
                            account.provider,
                            account.name,
                            if self.settings.switch_at_percent == 0 { String::new() } else { format!(", until it reaches {}%", self.settings.switch_at_percent) }
                        ),
                    );
                    return;
                }
                match self.client.remove(&account.provider, &account.name) {
                    Ok(()) => {
                        self.system("logout", format!("Removed {}.", account.name));
                        self.accounts_changed();
                    }
                    Err(error) => self.push(Item::Error(error)),
                }
            }
            _ => {
                if query.edit_key(key) {
                    *index = 0;
                }
            }
        }
    }

    pub(super) fn accounts_panel(&self, logout: &bool, query: &Editor, index: &usize, width: usize) -> Vec<Line> {
        let accounts = matching_accounts(self.client.accounts(), &query.text());
        let labels = self.plugins.account_labels();
        let (rows, account_rows) = account_rows(&accounts);
        let view = list::List {
            title: if *logout { "Remove account" } else { "Accounts" }.into(),
            tabs: &[],
            tab: 0,
            search: Some(query.field(None)),
            rows: &rows,
            selected: account_rows.get(*index).copied().unwrap_or(0),
            empty: "No matching accounts.",
            hint: if *logout { "↑↓ navigate     enter remove     esc close" } else { "↑↓ navigate     shift+↑↓ failover order     tab check all     enter use     esc close" },
        };
        let mut lines = view.render(width, PANEL_ROWS);
        let Some(account) = accounts.get(*index) else {
            return lines;
        };
        // Between the rows and the blank line above the key hints.
        let at = lines.len() - list::hints(view.hint, width).len() - 1;
        let mut detail = vec![Vec::new()];
        detail.extend(account_detail(account, &labels, width, crate::process::now_ms()));
        lines.splice(at..at, detail);
        lines
    }
}

pub(super) const USAGE_TABS: [&str; 7] = ["Limits", "Overview", "Daily", "Session", "24 hours", "7 days", "All"];

/// Claude Code's /usage: per window a bold title, a 50-cell bar with "N% used", and the local reset time.
pub(super) fn limits_panel(accounts: &[AccountView], width: usize, now_ms: u64) -> Vec<Line> {
    let mut lines = vec![Vec::new(), list::header("Usage", &USAGE_TABS, 0)];
    lines.extend(limits_body(accounts, width, now_ms));
    lines.extend([Vec::new(), vec![span("tab scope     esc close", MUTED)]]);
    lines.iter().map(|line| truncate(line, width)).collect()
}

pub(super) fn limits_body(accounts: &[AccountView], width: usize, now_ms: u64) -> Vec<Line> {
    let mut lines = Vec::new();
    if accounts.is_empty() {
        lines.extend([Vec::new(), vec![span("/usage is only available for subscription plans.", DIM)]]);
    }
    // Claude Code caps the panel at 80 columns and draws the bar 50 wide from 62 up.
    let max_width = width.saturating_sub(2).min(80);
    for account in accounts {
        if accounts.len() > 1 {
            lines.extend([Vec::new(), vec![span(format!("{} ({})", account.name, account.provider), BRIGHT.bold())]]);
        }
        let Some(usage) = &account.usage else {
            let status = match &account.status {
                AccountStatus::Failed(error) => span(format!("Error: {}", error.lines().next().unwrap_or_default()), ERROR),
                // A pool has no usage endpoint: its windows come with its replies.
                _ if account.provider == crate::api::accounts::POOL => span("Shown after the first reply on this account.", DIM),
                _ => span("Loading usage data…", DIM),
            };
            lines.extend([Vec::new(), vec![status]]);
            continue;
        };
        let windows = usage.windows.iter().map(|w| (w.title, w.used, w.resets_at));
        for (title, used, resets_at) in windows {
            let reset = resets_at.map(|at| format!("Resets {}", reset_time(at, now_ms)));
            let label = span(format!("{} used", usage.percent(used.floor())), PLAIN);
            lines.push(Vec::new());
            if max_width >= 62 {
                lines.extend([vec![span(title, PLAIN.bold())], vec![limit_bar(used, 50), span(" ", PLAIN), label]]);
                lines.extend(reset.map(|reset| vec![span(reset, DIM)]));
            } else {
                let mut head = vec![span(title, PLAIN.bold())];
                head.extend(reset.map(|reset| span(format!(" · {reset}"), DIM)));
                lines.extend([head, vec![limit_bar(used, max_width)], vec![label]]);
            }
        }
    }
    lines
}

/// Codex's analytics overview: lifetime and peak tokens, streaks, then a year of tokens per day.
pub(super) fn overview_panel(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    let mut lines = vec![Vec::new(), list::header("Usage", &USAGE_TABS, 1), Vec::new()];
    lines.extend(overview_body(days, width, now_ms));
    lines.extend([Vec::new(), vec![span("tab scope     esc close", MUTED)]]);
    lines.iter().map(|line| truncate(line, width)).collect()
}

pub(super) fn overview_body(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    let mut lines = Vec::new();
    if days.is_empty() {
        lines.push(vec![span("No usage recorded yet.", DIM)]);
    } else {
        lines.extend(overview_stats(days, width, now_ms));
        lines.extend([vec![span("Token activity", BRIGHT.bold())], vec![span("Last 12 months", MUTED)], Vec::new()]);
        lines.extend(heatmap(days, width, now_ms));
    }
    lines
}

pub(super) fn streaks(days: &usage::Days, now_ms: u64) -> (usize, usize) {
    // Ten years of days bounds the longest streak without date arithmetic on YYYYMMDD keys.
    let history = last_days(days, 3650, now_ms);
    let mut longest = 0;
    let mut run = 0;
    for (_, tokens) in &history {
        run = if *tokens > 0 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    // A day without usage yet does not break the streak until it ends.
    let today_empty = history.last().is_some_and(|(_, tokens)| *tokens == 0);
    let current = history.iter().rev().skip(today_empty as usize).take_while(|(_, tokens)| *tokens > 0).count();
    (current, longest)
}
fn overview_stats(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    let (current, longest) = streaks(days, now_ms);
    let stats = [
        (usage::tokens(days.values().sum()), "Lifetime tokens"),
        (usage::tokens(days.values().copied().max().unwrap_or(0)), "Peak tokens"),
        (format!("{current} days"), "Current streak"),
        (format!("{longest} days"), "Longest streak"),
    ];
    let per_row = match width {
        54.. => 4,
        36.. => 2,
        _ => 1,
    };
    let cell = width / per_row;
    let mut lines = Vec::new();
    for row in stats.chunks(per_row) {
        lines.push(row.iter().map(|(value, _)| span(format!("{value:^cell$}"), BRIGHT.bold())).collect());
        lines.push(row.iter().map(|(_, label)| span(format!("{label:^cell$}"), MUTED)).collect());
        lines.push(Vec::new());
    }
    lines
}

pub(super) const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Tokens of the last `count` local days, oldest first, each with that day's noon in unix seconds.
pub(super) fn last_days(days: &usage::Days, count: u64, now_ms: u64) -> Vec<(u64, u64)> {
    const DAY: u64 = 24 * 60 * 60;
    // Noon keeps whole-day steps on the right date across a DST change.
    let now = crate::process::local_time(now_ms / 1000);
    let today_noon = now_ms / 1000 - (now.tm_hour * 3600 + now.tm_min * 60 + now.tm_sec) as u64 + 12 * 3600;
    (0..count)
        .rev()
        .map(|ago| {
            let noon = today_noon - ago * DAY;
            (noon, days.get(&usage::local_day(noon)).copied().unwrap_or(0))
        })
        .collect()
}

/// Codex's token activity grid: up to 52 weeks of tokens per day, Sunday rows on top, shaded by the share of the busiest day.
pub(super) fn heatmap(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    activity(days, width, now_ms, false)
}
pub(super) fn activity_grid(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    activity(days, width, now_ms, true)
}
fn activity(days: &usage::Days, width: usize, now_ms: u64, compact: bool) -> Vec<Line> {
    // Codex blends its accent into a dark background at 14% (empty), 22%, 42%, 68% and 100%.
    const SHADES: [Style; 5] = [Style::rgb(0x242424), Style::rgb(0x383225), Style::rgb(0x6b6047), Style::rgb(0xad9b72), Style::rgb(0xffe4a8)];
    let shades = if compact { [DIM, Style::rgb(0x542a20), Style::rgb(0x884331), Style::rgb(0xb55b40), Style::rgb(0xed805c)] } else { SHADES };
    let stride = if compact { 1 } else { 2 };
    let weeks = width.saturating_sub(4).div_ceil(stride).clamp(1, 52);
    let today = crate::process::local_time(now_ms / 1000).tm_wday as usize;
    let cells = last_days(days, ((weeks - 1) * 7 + today + 1) as u64, now_ms);
    let max = cells.iter().map(|(_, tokens)| *tokens).max().unwrap_or(0);
    let level = |tokens: u64| match tokens {
        0 => 0,
        t if t * 4 > max * 3 => 4,
        t if t * 2 > max => 3,
        t if t * 4 > max => 2,
        _ => 1,
    };
    let mut labels = vec![' '; (weeks - 1) * stride + 1];
    let mut taken_until = 0;
    for week in 0..weeks {
        let sunday = crate::process::local_time(cells[week * 7].0);
        let month = MONTHS[sunday.tm_mon as usize];
        let offset = week * stride;
        if sunday.tm_mday <= 7 && offset >= taken_until && offset + month.len() <= labels.len() {
            labels.splice(offset..offset + month.len(), month.chars());
            taken_until = offset + month.len() + 1;
        }
    }
    let mut lines = vec![vec![span("    ", PLAIN), span(labels.into_iter().collect::<String>(), MUTED)]];
    let names = if compact { ["    ", "Mon ", "    ", "Wed ", "    ", "Fri ", "    "] } else { [" Su ", " Mo ", " Tu ", " We ", " Th ", " Fr ", " Sa "] };
    for (weekday, name) in names.into_iter().enumerate() {
        let mut line = vec![span(name, MUTED)];
        for week in 0..weeks {
            if !compact && week > 0 {
                line.push(span(" ", PLAIN));
            }
            line.push(match cells.get(week * 7 + weekday) {
                Some((_, tokens)) => span(if compact { if *tokens == 0 { "·" } else { "█" } } else { "■" }, shades[level(*tokens)]),
                None => span(" ", PLAIN),
            });
        }
        lines.push(line);
    }
    let mut legend = vec![span("   Less", MUTED)];
    for shade in shades {
        legend.extend([span(" ", PLAIN), span(if compact { "█" } else { "■" }, shade)]);
    }
    legend.push(span(" More", MUTED));
    lines.extend([Vec::new(), legend]);
    lines
}

/// Codex's usage chart: one bar of tokens per day of the last week, its amount above it, the date below.
pub(super) fn daily_panel(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    const ROWS: usize = 10;
    const EIGHTHS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let week = last_days(days, 7, now_ms);
    let date = |noon: u64| {
        let tm = crate::process::local_time(noon);
        (format!("{} {}", MONTHS[tm.tm_mon as usize], tm.tm_mday), tm.tm_year + 1900)
    };
    let (first, _) = date(week[0].0);
    let (last, year) = date(week[6].0);
    let mut lines = vec![Vec::new(), list::header("Usage", &USAGE_TABS, 2), Vec::new()];
    lines.extend([vec![span(format!("{first}-{last}, {year}"), BRIGHT.bold())], vec![span("Total tokens", MUTED)], Vec::new()]);
    let peak = week.iter().map(|(_, tokens)| *tokens).max().unwrap_or(0).max(1);
    let axis = [usage::tokens(peak), usage::tokens(peak / 2)];
    let axis_width = axis[0].len().max(axis[1].len()) + 2;
    let column = (width.saturating_sub(axis_width) / 7).max(1);
    let bar_width = (column * 3 / 5).max(1);
    let eighths: Vec<usize> = week.iter().map(|(_, tokens)| (*tokens as usize * ROWS * 8).div_ceil(peak as usize)).collect();
    // Row ROWS is the label row above a full-height bar; row 0 sits on the baseline.
    for row in (0..=ROWS).rev() {
        let tick = match row {
            r if r == ROWS - 1 => &axis[0],
            r if r == ROWS / 2 - 1 => &axis[1],
            _ => "",
        };
        let mut line = vec![span(format!("{tick:>w$}  ", w = axis_width - 2), MUTED)];
        for (day, height) in eighths.iter().enumerate() {
            let filled = height.saturating_sub(row * 8).min(8);
            if filled > 0 {
                let bar = EIGHTHS[filled].to_string().repeat(bar_width);
                line.push(span(format!("{bar:^column$}"), Style::fg(6)));
            } else if row == height.div_ceil(8) {
                let amount = usage::tokens(week[day].1);
                line.push(span(format!("{amount:^column$}"), DIM));
            } else {
                line.push(span(" ".repeat(column), PLAIN));
            }
        }
        lines.push(line);
    }
    lines.push(vec![span(format!("{:>w$}  ", "0", w = axis_width - 2), MUTED), span("─".repeat(column * 7), DIM)]);
    let mut dates = vec![span(" ".repeat(axis_width), PLAIN)];
    dates.extend(week.iter().map(|(noon, _)| span(format!("{:^column$}", date(*noon).0), MUTED)));
    lines.extend([Vec::new(), dates, Vec::new(), vec![span("tab scope     esc close", MUTED)]]);
    lines.iter().map(|line| truncate(line, width)).collect()
}

/// Full blocks, one eighth-block for the remainder, then blanks on the empty color: Claude Code's dark theme rate-limit bar.
pub(super) fn limit_bar(percent: f64, cells: usize) -> Span {
    const EIGHTHS: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
    let filled = (percent / 100.0).clamp(0.0, 1.0) * cells as f64;
    let full = filled.floor() as usize;
    let mut bar = "█".repeat(full);
    if full < cells {
        bar.push(EIGHTHS[((filled - full as f64) * EIGHTHS.len() as f64) as usize]);
        bar.push_str(&" ".repeat(cells - full - 1));
    }
    span(bar, Style::rgb(0xb1b9f9).on(60))
}

/// Claude Code's reset time: "5pm (Europe/Warsaw)" within a day, "Oct 9, 2:30pm (Europe/Warsaw)" further out.
fn reset_time(resets_at_ms: u64, now_ms: u64) -> String {
    let at = crate::process::local_time(resets_at_ms / 1000);
    let now = crate::process::local_time(now_ms / 1000);
    let label = clock_label(&at, &now, resets_at_ms.saturating_sub(now_ms) > 24 * 60 * 60 * 1000);
    match time_zone() {
        Some(zone) => format!("{label} ({zone})"),
        None => label,
    }
}

pub(super) fn clock_label(at: &libc::tm, now: &libc::tm, far: bool) -> String {
    let hour = if at.tm_hour % 12 == 0 { 12 } else { at.tm_hour % 12 };
    let minute = if at.tm_min == 0 { String::new() } else { format!(":{:02}", at.tm_min) };
    let time = format!("{hour}{minute}{}", if at.tm_hour < 12 { "am" } else { "pm" });
    if !far {
        return time;
    }
    let year = if at.tm_year == now.tm_year { String::new() } else { format!(", {}", at.tm_year + 1900) };
    format!("{} {}{year}, {time}", MONTHS[at.tm_mon as usize], at.tm_mday)
}

/// The IANA name Claude Code prints, from `TZ` or the `/etc/localtime` link.
fn time_zone() -> Option<String> {
    if let Ok(zone) = std::env::var("TZ")
        && !zone.is_empty()
    {
        return Some(zone.trim_start_matches(':').to_string());
    }
    let link = std::fs::read_link("/etc/localtime").ok()?;
    Some(link.to_str()?.split_once("zoneinfo/")?.1.to_string())
}

/// A column header row, one row per model, and a total row.
pub(super) fn usage_rows(totals: &[ModelTotal], catalog: &[Model]) -> Vec<list::Row> {
    if totals.is_empty() {
        return Vec::new();
    }
    let row = |left: &str, cells: [String; 6], style| list::Row {
        left: left.to_string(),
        right: vec![span(format!("{:>8}  {:>8}  {:>8}  {:>10}  {:>11}  {:>9}", cells[0], cells[1], cells[2], cells[3], cells[4], cells[5]), style)],
    };
    let counts = |requests: usize, u: &Usage, cost: Option<f64>| {
        [requests.to_string(), tokens(u.input), tokens(u.output), tokens(u.cache_read), tokens(u.cache_write), cost.map(usage::dollars).unwrap_or_default()]
    };
    let mut rows = vec![row("Model", ["Requests", "Input", "Output", "Cache read", "Cache write", "Cost"].map(String::from), MUTED)];
    let (mut requests, mut sum) = (0, Usage::default());
    for total in totals {
        let used = total.usage();
        rows.push(row(&total.model, counts(total.requests.len(), &used, usage::model_cost(total, catalog)), PLAIN));
        requests += total.requests.len();
        sum.add(used);
    }
    rows.push(row("Total", counts(requests, &sum, usage::total_cost(totals, catalog)), BRIGHT));
    rows
}

/// The `/account` table: subscriptions, then API keys, each under a heading row, with columns shared by both groups.
/// Also returns each account's row index, since headings and the gap between groups cannot be selected.
pub(super) fn account_rows(accounts: &[AccountView]) -> (Vec<list::Row>, Vec<usize>) {
    // Each row's cells, their style, and the style of its Status cell.
    let mut table: Vec<(String, Vec<String>, Style, Style)> = Vec::new();
    let mut account_rows = Vec::new();
    let mut group = None;
    for a in accounts {
        if group != Some(a.oauth) {
            if group.is_some() {
                table.push((String::new(), Vec::new(), MUTED, MUTED));
            }
            group = Some(a.oauth);
            let heading = if a.oauth { ["Provider", "5h", "7d", "Status"].map(String::from).into() } else { vec!["Provider".into()] };
            table.push((format!("  {}", if a.oauth { "Subscription" } else { "API key" }), heading, MUTED, MUTED));
        }
        let mark = if a.current { "✓ " } else { "  " };
        account_rows.push(table.len());
        if !a.oauth {
            table.push((format!("{mark}{}", a.name), vec![a.provider.clone()], PLAIN, PLAIN));
            continue;
        }
        let percent = |share: Option<f64>| a.usage.as_ref().zip(share).map_or("-".to_string(), |(usage, share)| usage.percent(share));
        // The full error, the pin and plugin labels are in the detail under the table.
        let (status, status_style) = match &a.status {
            AccountStatus::Unchecked => (String::new(), MUTED),
            AccountStatus::Checking => ("checking…".to_string(), MUTED),
            AccountStatus::Working => ("ok".to_string(), OK),
            AccountStatus::Limited => ("rate limited".to_string(), WARN),
            AccountStatus::Failed(_) => ("error".to_string(), ERROR),
        };
        let cells = vec![a.provider.clone(), percent(a.usage.as_ref().and_then(|u| u.five_hour)), percent(a.usage.as_ref().map(|u| u.seven_day)), status];
        table.push((format!("{mark}{}", a.name), cells, PLAIN, status_style));
    }
    let columns = table.iter().map(|(_, cells, _, _)| cells.len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns).map(|c| table.iter().filter_map(|(_, cells, _, _)| cells.get(c)).map(|cell| width(cell)).max().unwrap_or(0)).collect();
    let rows = table
        .into_iter()
        .map(|(left, cells, style, status_style)| {
            let mut right = Vec::new();
            for (c, cell) in cells.iter().enumerate() {
                let pad = " ".repeat(widths[c] - width(cell));
                // The 5h and 7d percentages line up on the right.
                let padded = if c == 1 || c == 2 { format!("{pad}{cell}  ") } else { format!("{cell}{pad}  ") };
                right.push(span(padded, if c == 3 { status_style } else { style }));
            }
            list::Row { left, right }
        })
        .collect();
    (rows, account_rows)
}

/// The selected account under the `/account` table: provider, pin and plugin labels, the whole status, a bar per usage window.
pub(super) fn account_detail(a: &AccountView, labels: &[(String, HashMap<String, String>)], width: usize, now_ms: u64) -> Vec<Line> {
    let width = width.saturating_sub(2).min(80);
    let mut about = vec![a.provider.clone()];
    if a.pinned {
        about.push("pinned".into());
    }
    for (plugin, by_account) in labels {
        if let Some(label) = a.account_id.as_ref().and_then(|id| by_account.get(id)) {
            about.push(format!("{plugin} {label}"));
        }
    }
    let mut lines = vec![vec![span("─".repeat(width), DIM)]];
    lines.extend(wrap(&[span(a.name.clone(), BRIGHT.bold()), span(format!("  {}", about.join(" · ")), MUTED)], width, &Vec::new()));
    let status = match &a.status {
        AccountStatus::Failed(error) => Some((error.lines().next().unwrap_or_default().to_string(), ERROR)),
        AccountStatus::Limited => Some(("Rate limited: requests go to other accounts for a while.".to_string(), WARN)),
        AccountStatus::Checking => Some(("Checking usage…".to_string(), MUTED)),
        AccountStatus::Unchecked if a.oauth && a.usage.is_none() => Some(("Usage not checked yet: tab checks all accounts.".to_string(), MUTED)),
        _ => None,
    };
    if let Some((text, style)) = status {
        lines.extend(wrap(&[span(text, style)], width, &Vec::new()));
    }
    for (usage, window) in a.usage.iter().flat_map(|u| u.windows.iter().map(move |w| (u, w))) {
        let reset = window.resets_at.map(|at| format!(" · resets {}", reset_time(at, now_ms))).unwrap_or_default();
        let row = [limit_bar(window.used, 20), span(format!(" {:>4}  ", usage.percent(window.used)), PLAIN), span(window.title, PLAIN), span(reset, MUTED)];
        lines.extend(wrap(&row, width, &Vec::new()));
    }
    lines
}

pub(super) struct ResumePanel {
    pub(super) all: bool,
    pub(super) index: usize,
    pub(super) sessions: Vec<SessionInfo>,
}

impl ResumePanel {
    /// The sessions the open tab lists: those started in `cwd`, or all of them.
    pub(super) fn visible(&self, cwd: &str) -> Vec<&SessionInfo> {
        self.sessions.iter().filter(|s| self.all || s.cwd == cwd).collect()
    }

    /// The id of the session Enter picked.
    pub(super) fn key(&mut self, code: KeyCode, cwd: &str) -> Option<String> {
        let count = self.visible(cwd).len();
        match code {
            KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Down => self.index = (self.index + 1).min(count.saturating_sub(1)),
            KeyCode::Tab | KeyCode::BackTab => (self.all, self.index) = (!self.all, 0),
            KeyCode::Enter => return self.visible(cwd).get(self.index).map(|session| session.id.clone()),
            _ => {}
        }
        None
    }
}

/// /history: saved prompts, newest first, in the `history::SCOPES` tab `tab`. Typing filters, Enter puts the prompt in the editor.
pub(super) struct HistoryPanel {
    pub(super) entries: Vec<history::Entry>,
    pub(super) tab: usize,
    pub(super) query: Editor,
    pub(super) index: usize,
}

impl HistoryPanel {
    /// The prompts the open tab and the query leave, for a session `session` running in `cwd`.
    pub(super) fn matches(&self, cwd: &Path, session: &str) -> Vec<&str> {
        matching_prompts(&self.entries, &self.query.text(), |entry| entry.in_scope(self.tab, cwd, session))
    }

    /// The prompt Enter picked.
    pub(super) fn key(&mut self, key: KeyEvent, cwd: &Path, session: &str) -> Option<String> {
        let count = self.matches(cwd, session).len();
        match key.code {
            KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Down => self.index = (self.index + 1).min(count.saturating_sub(1)),
            KeyCode::Enter => return self.matches(cwd, session).get(self.index).map(|prompt| prompt.to_string()),
            KeyCode::Tab | KeyCode::BackTab => {
                let tabs = history::SCOPES.len();
                self.tab = if key.code == KeyCode::Tab { (self.tab + 1) % tabs } else { (self.tab + tabs - 1) % tabs };
                self.index = 0;
            }
            _ => {
                if self.query.edit_key(key) {
                    self.index = 0;
                }
            }
        }
        None
    }
}

/// `confirm`: d was pressed once, and the next d removes the selected worktree.
pub(super) struct WorktreesPanel {
    pub(super) confirm: bool,
    pub(super) index: usize,
    pub(super) worktrees: Vec<Worktree>,
    /// Listed after the worktrees: local branches no worktree holds, to switch this checkout to.
    pub(super) branches: Vec<String>,
    pub(super) current: PathBuf,
}

#[derive(Debug, PartialEq)]
pub(super) enum WorktreesKey {
    Stay,
    Warn(&'static str),
    /// Enter on the worktree the session already runs in.
    Close,
    Move(PathBuf),
    Remove(PathBuf),
    Switch(String),
}

impl WorktreesPanel {
    pub(super) fn key(&mut self, code: KeyCode) -> WorktreesKey {
        let confirmed = std::mem::take(&mut self.confirm);
        if let Some(branch) = self.index.checked_sub(self.worktrees.len()).map(|n| self.branches[n].clone()) {
            match code {
                KeyCode::Enter => return WorktreesKey::Switch(branch),
                KeyCode::Char('d') => return WorktreesKey::Warn("Only a worktree is removed here; the branch stays."),
                _ => {}
            }
        }
        let selected = self.worktrees.get(self.index).map(|w| w.path.clone()).unwrap_or_default();
        match code {
            KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Down => self.index = (self.index + 1).min(self.worktrees.len() + self.branches.len() - 1),
            KeyCode::Enter if selected == self.current => return WorktreesKey::Close,
            KeyCode::Enter => return WorktreesKey::Move(selected),
            KeyCode::Char('d') if self.index == 0 => return WorktreesKey::Warn("The main worktree cannot be removed."),
            KeyCode::Char('d') if selected == self.current => return WorktreesKey::Warn("This session runs in that worktree; move it first."),
            KeyCode::Char('d') if !confirmed => self.confirm = true,
            KeyCode::Char('d') => return WorktreesKey::Remove(selected),
            _ => {}
        }
        WorktreesKey::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, cwd: &str) -> SessionInfo {
        SessionInfo { id: id.into(), cwd: cwd.into(), name: None, title: String::new(), turns: 1, modified: std::time::SystemTime::UNIX_EPOCH, parent: None }
    }

    #[test]
    fn resume_picks_from_the_list_the_open_tab_shows() {
        let mut resume = ResumePanel { all: false, index: 0, sessions: vec![session("other", "/b"), session("here", "/a"), session("here too", "/a")] };
        assert_eq!(resume.key(KeyCode::Down, "/a"), None);
        assert_eq!(resume.key(KeyCode::Down, "/a"), None);
        assert_eq!(resume.key(KeyCode::Enter, "/a").as_deref(), Some("here too"));
        assert_eq!(resume.key(KeyCode::Tab, "/a"), None);
        assert_eq!(resume.key(KeyCode::Enter, "/a").as_deref(), Some("other"));
    }

    #[test]
    fn history_picks_from_the_prompts_the_tab_and_query_leave() {
        let entry = |prompt: &str, cwd: &str| history::Entry { prompt: prompt.into(), cwd: PathBuf::from(cwd), session: "s".into() };
        let entries = vec![entry("fix the bug", "/b"), entry("fix the test", "/a"), entry("write docs", "/a")];
        let mut history = HistoryPanel { entries, tab: 1, query: Editor::new(), index: 0 };
        for key in "fix".chars() {
            assert_eq!(history.key(KeyEvent::from(KeyCode::Char(key)), Path::new("/a"), "s"), None);
        }
        assert_eq!(history.key(KeyEvent::from(KeyCode::Down), Path::new("/a"), "s"), None);
        assert_eq!(history.key(KeyEvent::from(KeyCode::Enter), Path::new("/a"), "s").as_deref(), Some("fix the test"));
    }

    #[test]
    fn d_refuses_the_main_and_the_current_worktree_and_removes_another_on_the_second_press() {
        let worktree = |path: &str| Worktree { path: PathBuf::from(path), branch: path.into() };
        let mut panel =
            WorktreesPanel { confirm: false, index: 0, worktrees: vec![worktree("/main"), worktree("/here"), worktree("/other")], branches: vec!["feat".into()], current: PathBuf::from("/here") };
        let d = KeyCode::Char('d');
        assert_eq!(panel.key(d), WorktreesKey::Warn("The main worktree cannot be removed."));
        panel.current = PathBuf::from("/main");
        assert_eq!(panel.key(d), WorktreesKey::Warn("The main worktree cannot be removed."));
        panel.current = PathBuf::from("/here");
        panel.key(KeyCode::Down);
        assert_eq!(panel.key(d), WorktreesKey::Warn("This session runs in that worktree; move it first."));
        assert_eq!(panel.key(KeyCode::Enter), WorktreesKey::Close);
        panel.key(KeyCode::Down);
        assert_eq!(panel.key(d), WorktreesKey::Stay);
        assert!(panel.confirm);
        assert_eq!(panel.key(d), WorktreesKey::Remove(PathBuf::from("/other")));
        panel.key(d);
        assert_eq!(panel.key(KeyCode::Up), WorktreesKey::Stay);
        assert!(!panel.confirm, "any other key cancels the pending removal");
        assert_eq!(panel.key(KeyCode::Down), WorktreesKey::Stay);
        assert_eq!(panel.key(KeyCode::Enter), WorktreesKey::Move(PathBuf::from("/other")));
        panel.key(KeyCode::Down);
        assert_eq!(panel.key(d), WorktreesKey::Warn("Only a worktree is removed here; the branch stays."));
        assert_eq!(panel.key(KeyCode::Down), WorktreesKey::Stay, "the branch is the last row");
        assert_eq!(panel.key(KeyCode::Enter), WorktreesKey::Switch("feat".into()));
    }
}
