use super::*;

impl App {
    pub(super) fn open_resume(&mut self) {
        let sessions: Vec<SessionInfo> = Session::list(&self.sessions_dir).into_iter().filter(|s| s.id != self.session_id).collect();
        self.panel = Some(Panel::Resume(Box::new(ResumePanel::new(sessions, self.git.branch.clone()))));
    }

    pub(super) fn resume_key(&mut self, key: KeyEvent) {
        let cwd = self.cwd.display().to_string();
        let sessions_dir = self.sessions_dir.clone();
        let Some(Panel::Resume(resume)) = self.panel.as_mut() else { return };
        match resume.key(key, &cwd, &sessions_dir) {
            ResumeAction::None => {}
            ResumeAction::Close => self.panel = None,
            ResumeAction::Resume(id) => {
                self.panel = None;
                self.start(Command::Resume(id));
            }
        }
    }

    pub(super) fn resume_panel(&self, resume: &ResumePanel, width: usize) -> Vec<Line> {
        let visible = resume.visible(&self.cwd.display().to_string());
        let rows: Vec<list::Row> = visible
            .iter()
            .enumerate()
            .map(|(row, s)| {
                let workspace = Path::new(&s.cwd).file_name().map_or(s.cwd.clone(), |n| n.to_string_lossy().into_owned());
                let turns = if s.turns == 1 { "1 turn".to_string() } else { format!("{} turns", s.turns) };
                let title: String = s.name.clone().unwrap_or_else(|| s.title.clone()).chars().take(40).collect();
                let style = if row == resume.index { BRIGHT.bold() } else { MUTED };
                let mut meta = vec![workspace];
                if !s.branch.is_empty() {
                    meta.push(s.branch.clone());
                }
                if !s.model.is_empty() {
                    let short = s.model.rsplit('/').next().unwrap_or(&s.model);
                    meta.push(short.to_string());
                }
                meta.push(age(s.modified));
                meta.push(turns);
                list::Row { left: title, right: vec![span(meta.join(" · "), style)] }
            })
            .collect();
        let branch_tag = if resume.branch_only
            && let Some(branch) = &resume.current_branch
        {
            format!(" · branch:{branch}")
        } else {
            String::new()
        };
        let hint = if resume.renaming.is_some() {
            "enter save name     esc cancel"
        } else if resume.confirm_delete.is_some() {
            "d or enter again deletes     esc keeps it"
        } else {
            "↑↓ move  type search  tab scope  ctrl+p preview  ctrl+r rename  ctrl+d delete  ctrl+b branch  enter resume"
        };
        let search = if let Some((_, editor)) = &resume.renaming { Some(format!("Rename: {}", editor.field(None))) } else { Some(resume.query.field(None)) };
        let view = list::List {
            title: format!("Sessions {}{branch_tag}", rows.len()),
            tabs: &["Current workspace", "All workspaces"],
            tab: usize::from(resume.all),
            search,
            rows: &rows,
            selected: resume.index,
            empty: "No matching sessions.",
            hint,
        };
        let mut lines = view.render(width, PANEL_ROWS);
        if let Some(error) = &resume.error {
            lines.extend(wrap(&[span(format!("  {error}"), ERROR)], width, &vec![span("  ", PLAIN)]));
        }
        if let Some((preview_id, messages)) = &resume.preview
            && visible.get(resume.index).is_some_and(|s| &s.id == preview_id)
        {
            lines.push(vec![span("  Preview:", MUTED.bold())]);
            if messages.is_empty() {
                lines.push(vec![span("  (no messages)", DIM)]);
            } else {
                for (role, text) in messages {
                    let label = if role == "user" { "you" } else { "agent" };
                    let style = if role == "user" { BRIGHT } else { MUTED };
                    lines.push(truncate(&vec![span(format!("  {label}: "), DIM), span(text, style)], width));
                }
            }
        }
        lines
    }

    pub(super) fn open_running(&mut self) {
        let sessions = crate::serve::live(&self.home).into_iter().filter(|peer| peer.session != self.session_id).collect();
        self.panel = Some(Panel::Running { index: 0, sessions, confirm: false });
    }

    /// The starter's process can have switched conversations since it ran StartSession.
    pub(super) fn starter(&self) -> Result<Peer, &'static str> {
        let started_by = self.started_by.as_deref().ok_or("No session started this one.")?;
        // A remote starter's `device:` prefix matches no local first_session, so it lands in the error below.
        crate::serve::live(&self.home).into_iter().find(|peer| peer.first_session == started_by).ok_or("The session that started this one no longer runs on this computer.")
    }

    /// /back: moves the typing terminal to the session whose StartSession started this one.
    pub(super) fn back_to_starter(&mut self) {
        match self.starter() {
            Ok(starter) => self.release_typing_client(|client| client.attach(starter.pid)),
            Err(error) => self.system("back", error),
        }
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
        // The list puts 4 columns on each side of a row; one row wider than that would stack them all in two lines.
        let room = width.saturating_sub(8);
        let rows: Vec<list::Row> = history
            .matches(&self.cwd, &self.session_id)
            .iter()
            .map(|prompt| {
                let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
                list::Row { left: render::truncate(&vec![span(prompt, PLAIN)], room).into_iter().map(|cut| cut.text).collect(), right: Vec::new() }
            })
            .collect();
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
        let Some(Panel::Rewind { index, points, option }) = self.panel.as_mut() else { return };
        let Some(selected) = option else {
            match code {
                KeyCode::Up => *index = index.saturating_sub(1),
                KeyCode::Down => *index = (*index + 1).min(points.len() - 1),
                KeyCode::Enter => *option = Some(0),
                _ => {}
            }
            return;
        };
        match code {
            KeyCode::Up => *selected = selected.saturating_sub(1),
            KeyCode::Down => *selected = (*selected + 1).min(REWIND_OPTIONS.len() - 1),
            KeyCode::Esc => *option = None,
            KeyCode::Enter => {
                let Some(scope) = REWIND_OPTIONS[*selected].0 else {
                    self.panel = None;
                    return;
                };
                let entry = rewind_entry(&self.entries, points, *index);
                let point = points.swap_remove(*index);
                self.panel = None;
                if scope == RewindScope::Summarize {
                    self.system("rewind", "Summarizing...");
                    // The Esc of an earlier turn must not end this request.
                    self.abort.store(false, Ordering::Relaxed);
                }
                let _ = self.commands.send(Command::Rewind { at: point.at, entry, scope });
                if matches!(scope, RewindScope::Both | RewindScope::Conversation) {
                    self.restore_draft(point);
                }
            }
            _ => {}
        }
    }

    pub(super) fn rewind_panel(&self, index: &usize, points: &[RewindPoint], option: Option<usize>, width: usize) -> Vec<Line> {
        let first_line = |point: &RewindPoint| point.text.lines().next().unwrap_or_default().chars().take(60).collect::<String>();
        let (title, rows, selected, hint): (String, Vec<list::Row>, usize, &str) = match option {
            None => {
                let rows = points.iter().map(|point| list::Row { left: first_line(point), right: Vec::new() }).collect();
                ("Rewind".to_string(), rows, *index, "↑↓ navigate     enter pick this prompt     esc close")
            }
            Some(option) => {
                let rows = REWIND_OPTIONS.iter().map(|(_, label)| list::Row { left: label.to_string(), right: Vec::new() }).collect();
                (format!("Rewind to: {}", first_line(&points[*index])), rows, option, "↑↓ navigate     enter choose     esc back")
            }
        };
        let view = list::List { title, tabs: &[], tab: 0, search: None, rows: &rows, selected, empty: "", hint };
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

    /// Both clients can edit during a turn. Save under the same lock as the tool, before confirming
    /// the change, so a failed write or a switch to another session cannot lose the previous list.
    pub(super) fn edit_todo(&mut self, id: u64, delete: bool) -> Result<(), String> {
        if self.pending_control.is_some() || self.working.is_some() && !self.accepts_follow_ups {
            return Err("The session is changing. Reopen /todos when it is ready.".into());
        }
        let mut current = self.todos.lock().unwrap();
        let index = current.tasks.iter().position(|task| task.id == id && task.status != Status::Deleted).ok_or("That todo is no longer available.")?;
        let mut edited = current.clone();
        if delete {
            edited.delete(index);
        } else {
            edited.cycle(index);
        }
        if self.session_path.is_some() {
            Session::save_todos_at(self.sessions_dir.join(format!("{}.jsonl", self.session_id)), &edited)?;
        }
        *current = edited;
        self.stream.todos_changed(&current);
        Ok(())
    }

    pub(super) fn todos_key(&mut self, code: KeyCode) {
        let Some(Panel::Todos { index }) = self.panel.as_mut() else { return };
        let ids: Vec<_> = self.todos.lock().unwrap().visible().map(|task| task.id).collect();
        *index = (*index).min(ids.len().saturating_sub(1));
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(ids.len().saturating_sub(1)),
            KeyCode::Char(' ' | 'd') if !ids.is_empty() => {
                let id = ids[*index];
                if let Err(error) = self.edit_todo(id, code == KeyCode::Char('d')) {
                    self.push(Item::Error(error));
                }
            }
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

pub(super) fn limits_body(accounts: &[AccountView], width: usize, now_ms: u64) -> Vec<Line> {
    let mut lines = Vec::new();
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
        let windows = usage.windows.iter().map(|w| (&*w.title, w.used, w.resets_at));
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
pub(super) fn activity_grid(days: &usage::Days, width: usize, now_ms: u64) -> Vec<Line> {
    let [_, low, mid, high, top] = ui_block::HEAT.map(Style::fg);
    let shades = [DIM, low, mid, high, top];
    let weeks = width.saturating_sub(4).clamp(1, 52);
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
    let mut labels = vec![' '; weeks];
    let mut taken_until = 0;
    for week in 0..weeks {
        let sunday = crate::process::local_time(cells[week * 7].0);
        let month = MONTHS[sunday.tm_mon as usize];
        let offset = week;
        if sunday.tm_mday <= 7 && offset >= taken_until && offset + month.len() <= labels.len() {
            labels.splice(offset..offset + month.len(), month.chars());
            taken_until = offset + month.len() + 1;
        }
    }
    let mut lines = vec![vec![span("    ", PLAIN), span(labels.into_iter().collect::<String>(), MUTED)]];
    let names = ["    ", "Mon ", "    ", "Wed ", "    ", "Fri ", "    "];
    for (weekday, name) in names.into_iter().enumerate() {
        let mut line = vec![span(name, MUTED)];
        for week in 0..weeks {
            line.push(match cells.get(week * 7 + weekday) {
                Some((_, tokens)) => span(if *tokens == 0 { "·" } else { "█" }, shades[level(*tokens)]),
                None => span(" ", PLAIN),
            });
        }
        lines.push(line);
    }
    let mut legend = vec![span("   Less", MUTED)];
    for shade in shades {
        legend.extend([span(" ", PLAIN), span("█", shade)]);
    }
    legend.push(span(" More", MUTED));
    lines.extend([Vec::new(), legend]);
    lines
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
    zone_name(std::env::var("TZ").ok().as_deref(), Path::new("/etc/localtime"))
}

fn zone_name(zone: Option<&str>, localtime: &Path) -> Option<String> {
    if let Some(zone) = zone.filter(|value| !value.is_empty()) {
        return Some(zone.trim_start_matches(':').to_string());
    }
    let link = std::fs::read_link(localtime).ok()?;
    Some(link.to_str()?.split_once("zoneinfo/")?.1.to_string())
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
        let row = [limit_bar(window.used, 20), span(format!(" {:>4}  ", usage.percent(window.used)), PLAIN), span(window.title.clone(), PLAIN), span(reset, MUTED)];
        lines.extend(wrap(&row, width, &Vec::new()));
    }
    lines
}

pub(super) enum ResumeAction {
    None,
    Close,
    Resume(String),
}

pub(super) struct ResumePanel {
    pub(super) all: bool,
    pub(super) branch_only: bool,
    pub(super) current_branch: Option<String>,
    pub(super) query: Editor,
    pub(super) index: usize,
    pub(super) sessions: Vec<SessionInfo>,
    pub(super) preview: Option<(String, Vec<(String, String)>)>,
    pub(super) renaming: Option<(String, Editor)>,
    pub(super) confirm_delete: Option<String>,
    pub(super) error: Option<String>,
}

impl ResumePanel {
    pub(super) fn new(sessions: Vec<SessionInfo>, current_branch: Option<String>) -> Self {
        Self { all: false, branch_only: false, current_branch, query: Editor::new(), index: 0, sessions, preview: None, renaming: None, confirm_delete: None, error: None }
    }

    /// The sessions matching scope, optional branch filter, and case-insensitive search query.
    pub(super) fn visible(&self, cwd: &str) -> Vec<&SessionInfo> {
        let needle = self.query.text().trim().to_lowercase();
        let terms: Vec<&str> = needle.split_whitespace().collect();
        self.sessions
            .iter()
            .filter(|s| self.all || s.cwd == cwd)
            .filter(|s| !self.branch_only || self.current_branch.as_deref().is_none_or(|b| s.branch == b))
            .filter(|s| {
                if terms.is_empty() {
                    return true;
                }
                let hay = format!("{} {} {} {} {}", s.name.as_deref().unwrap_or_default(), s.title, s.id, s.branch, s.model).to_lowercase();
                terms.iter().all(|t| hay.contains(t))
            })
            .collect()
    }

    fn selected_id(&self, cwd: &str) -> Option<String> {
        self.visible(cwd).get(self.index).map(|s| s.id.clone())
    }

    fn refresh_preview(&mut self, cwd: &str, sessions_dir: &Path) {
        if self.preview.is_some() {
            self.preview = self.selected_id(cwd).map(|id| {
                let messages = Session::preview(sessions_dir, &id, 4);
                (id, messages)
            });
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent, cwd: &str, sessions_dir: &Path) -> ResumeAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        self.error = None;

        // Active rename input captures keys.
        if let Some((id, editor)) = &mut self.renaming {
            match key.code {
                KeyCode::Esc => self.renaming = None,
                KeyCode::Enter => {
                    let id = id.clone();
                    let name = editor.text().trim().to_string();
                    self.renaming = None;
                    if !name.is_empty() {
                        match Session::rename_at(sessions_dir.join(format!("{id}.jsonl")), &name) {
                            Ok(()) => {
                                if let Some(session) = self.sessions.iter_mut().find(|s| s.id == id) {
                                    session.name = Some(name);
                                }
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                _ => {
                    editor.edit_key(key);
                }
            }
            return ResumeAction::None;
        }

        // Delete confirmation step.
        if let Some(pending) = self.confirm_delete.take() {
            let confirmed = matches!(key.code, KeyCode::Enter | KeyCode::Char('d')) || (ctrl && key.code == KeyCode::Char('d'));
            if confirmed {
                match Session::delete(sessions_dir, &pending) {
                    Ok(()) => {
                        self.sessions.retain(|s| s.id != pending);
                        let count = self.visible(cwd).len();
                        self.index = self.index.min(count.saturating_sub(1));
                        self.refresh_preview(cwd, sessions_dir);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            return ResumeAction::None;
        }

        let count = self.visible(cwd).len();
        let empty_query = self.query.is_empty();
        match key.code {
            KeyCode::Esc if self.preview.is_some() => self.preview = None,
            KeyCode::Esc => return ResumeAction::Close,
            KeyCode::Up => {
                self.index = self.index.saturating_sub(1);
                self.refresh_preview(cwd, sessions_dir);
            }
            KeyCode::Down => {
                self.index = (self.index + 1).min(count.saturating_sub(1));
                self.refresh_preview(cwd, sessions_dir);
            }
            KeyCode::Tab | KeyCode::BackTab => {
                (self.all, self.index) = (!self.all, 0);
                self.refresh_preview(cwd, sessions_dir);
            }
            KeyCode::Char('a') if ctrl => {
                (self.all, self.index) = (!self.all, 0);
                self.refresh_preview(cwd, sessions_dir);
            }
            KeyCode::Char('b') if ctrl => {
                if self.current_branch.is_some() {
                    (self.branch_only, self.index) = (!self.branch_only, 0);
                    self.refresh_preview(cwd, sessions_dir);
                }
            }
            KeyCode::Char('p') if ctrl => {
                if self.preview.is_some() {
                    self.preview = None;
                } else if let Some(id) = self.selected_id(cwd) {
                    self.preview = Some((id.clone(), Session::preview(sessions_dir, &id, 4)));
                }
            }
            KeyCode::Char(' ') if empty_query => {
                if self.preview.is_some() {
                    self.preview = None;
                } else if let Some(id) = self.selected_id(cwd) {
                    self.preview = Some((id.clone(), Session::preview(sessions_dir, &id, 4)));
                }
            }
            KeyCode::Char('r') if ctrl => {
                if let Some(session) = self.visible(cwd).get(self.index) {
                    let initial = session.name.clone().unwrap_or_else(|| session.title.clone());
                    self.renaming = Some((session.id.clone(), Editor::from_text(&initial)));
                }
            }
            KeyCode::Char('d') if ctrl => {
                if let Some(id) = self.selected_id(cwd) {
                    self.confirm_delete = Some(id);
                }
            }
            KeyCode::Enter => {
                if let Some(id) = self.selected_id(cwd) {
                    return ResumeAction::Resume(id);
                }
            }
            _ => {
                if self.query.edit_key(key) {
                    self.index = 0;
                    self.refresh_preview(cwd, sessions_dir);
                }
            }
        }
        ResumeAction::None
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
#[derive(PartialEq)]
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
    pub(super) fn read(cwd: &Path) -> Result<Self, String> {
        let (worktrees, current) = worktree::list(cwd)?;
        let branches = worktree::free_branches(cwd, &worktrees)?;
        Ok(Self { confirm: false, index: 0, worktrees, branches, current })
    }

    pub(super) fn remove_warning(&self) -> Option<&'static str> {
        match self.worktrees.get(self.index) {
            None => Some("Only a worktree is removed here; the branch stays."),
            Some(_) if self.index == 0 => Some("The main worktree cannot be removed."),
            Some(tree) if tree.path == self.current => Some("This session runs in that worktree; move it first."),
            _ => None,
        }
    }

    pub(super) fn key(&mut self, code: KeyCode) -> WorktreesKey {
        let confirmed = std::mem::take(&mut self.confirm);
        if code == KeyCode::Char('d')
            && let Some(message) = self.remove_warning()
        {
            return WorktreesKey::Warn(message);
        }
        if code == KeyCode::Enter
            && let Some(branch) = self.index.checked_sub(self.worktrees.len()).and_then(|n| self.branches.get(n))
        {
            return WorktreesKey::Switch(branch.clone());
        }
        let selected = self.worktrees.get(self.index).map(|w| w.path.clone()).unwrap_or_default();
        match code {
            KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Down => self.index = (self.index + 1).min(self.worktrees.len() + self.branches.len() - 1),
            KeyCode::Enter if selected == self.current => return WorktreesKey::Close,
            KeyCode::Enter => return WorktreesKey::Move(selected),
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

    #[cfg(target_os = "linux")]
    #[test]
    fn environment_selects_the_clipboard_reset_zone_and_effort_colors() {
        use std::{fs, os::unix::fs::PermissionsExt};
        if let Ok(helper) = std::env::var("AGENT_TEST_CLIPBOARD_PROGRAM") {
            let home = std::env::current_dir().unwrap();
            assert!(reset_time(1_800_000_000_000, 1_799_999_999_000).ends_with("(Europe/Warsaw)"));
            let app = crate::tui::tests::test_app(&home);
            let panel = app.effort_panel("max", true, Instant::now(), 80);
            assert!(panel.iter().flatten().all(|span| span.style.fg == render::Color::Default && span.style.bg.is_none()));
            crate::image::from_clipboard().unwrap();
            assert_eq!(fs::read_to_string("selected").unwrap(), helper);
            return;
        }
        let home = std::env::temp_dir().join(format!("agent-clipboard-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let link = home.join("localtime");
        std::os::unix::fs::symlink("/usr/share/zoneinfo/America/New_York", &link).unwrap();
        assert_eq!(zone_name(None, &link).as_deref(), Some("America/New_York"));
        assert_eq!(zone_name(Some(""), &link).as_deref(), Some("America/New_York"));
        assert_eq!(zone_name(Some(":Europe/Warsaw"), &link).as_deref(), Some("Europe/Warsaw"));
        fs::write(home.join("pixel"), crate::image::tests::PIXEL).unwrap();
        for (helper, args) in [("wl-paste", "--type image/png"), ("xclip", "-selection clipboard -target image/png -out")] {
            let path = home.join(helper);
            fs::write(&path, format!("#!/bin/sh\n[ \"$*\" = \"{args}\" ] || exit 1\nprintf %s {helper} > selected\n/bin/cat pixel\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        for helper in ["wl-paste", "xclip"] {
            let mut child = crate::process::command(std::env::current_exe().unwrap());
            child
                .current_dir(&home)
                .env_clear()
                .env("HOME", &home)
                .env("PATH", &home)
                .env("TZ", ":Europe/Warsaw")
                .env("NO_COLOR", "1")
                .env("AGENT_TEST_CLIPBOARD_PROGRAM", helper)
                .args(["--exact", "tui::session_panels::tests::environment_selects_the_clipboard_reset_zone_and_effort_colors"]);
            if helper == "wl-paste" {
                child.env("WAYLAND_DISPLAY", "wayland-test");
            }
            let output = child.output().unwrap();
            assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{output:?}");
        }
        fs::remove_dir_all(home).unwrap();
    }

    fn session(id: &str, cwd: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            cwd: cwd.into(),
            name: None,
            title: String::new(),
            model: "anthropic/claude-opus".into(),
            branch: "main".into(),
            turns: 1,
            modified: std::time::SystemTime::UNIX_EPOCH,
            parent: None,
        }
    }

    #[test]
    fn resume_picks_from_the_list_the_open_tab_shows() {
        let dir = std::env::temp_dir();
        let mut resume = ResumePanel::new(vec![session("other", "/b"), session("here", "/a"), session("here too", "/a")], Some("main".into()));
        assert!(matches!(resume.key(KeyCode::Down.into(), "/a", &dir), ResumeAction::None));
        assert!(matches!(resume.key(KeyCode::Down.into(), "/a", &dir), ResumeAction::None));
        assert!(matches!(resume.key(KeyCode::Enter.into(), "/a", &dir), ResumeAction::Resume(id) if id == "here too"));
        assert!(matches!(resume.key(KeyCode::Tab.into(), "/a", &dir), ResumeAction::None));
        assert!(matches!(resume.key(KeyCode::Enter.into(), "/a", &dir), ResumeAction::Resume(id) if id == "other"));
    }

    #[test]
    fn resume_filters_by_query_diacritics_and_branch_and_refuses_deleting_open_session() {
        let dir = std::env::temp_dir().join(format!("agent-resume-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = Session::start(&dir, true, Path::new("/a"), "anthropic/claude").unwrap();
        open.append(&json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": "Zażółć gęślą"}]}})).unwrap();
        let closed = Session::start(&dir, true, Path::new("/a"), "anthropic/claude").unwrap();
        let closed_id = closed.id.clone();
        closed.append(&json!({"type": "message", "message": {"role": "user", "content": [{"type": "text", "text": "Fix auth"}]}})).unwrap();
        drop(closed);

        let mut s1 = session(&open.id, "/a");
        s1.title = "Zażółć gęślą".into();
        s1.branch = "feat".into();
        let mut s2 = session(&closed_id, "/a");
        s2.title = "Fix auth".into();
        s2.branch = "main".into();

        let mut resume = ResumePanel::new(vec![s1, s2], Some("feat".into()));
        // Case-insensitive search including Polish diacritics
        for ch in "zażółć".chars() {
            resume.key(KeyCode::Char(ch).into(), "/a", &dir);
        }
        assert_eq!(resume.visible("/a").len(), 1);
        assert_eq!(resume.visible("/a")[0].id, open.id);
        // Clear search and test branch filter (Ctrl+B)
        resume.query.set("");
        resume.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL), "/a", &dir);
        assert_eq!(resume.visible("/a").len(), 1);
        assert_eq!(resume.visible("/a")[0].id, open.id);
        // Preview (Ctrl+P)
        resume.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL), "/a", &dir);
        assert!(resume.preview.as_ref().is_some_and(|(_, msgs)| msgs.iter().any(|(_, t)| t.contains("Zażółć"))));
        // Deleting open session is refused
        assert!(Session::delete(&dir, &open.id).is_err());
        // Deleting closed session succeeds
        assert!(Session::delete(&dir, &closed_id).is_ok());
        drop(open);
        let _ = std::fs::remove_dir_all(&dir);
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
