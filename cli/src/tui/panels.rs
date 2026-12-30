use super::*;

/// The bottom panel that takes over the keys while it is open.
pub(super) enum Panel {
    Resume(Box<ResumePanel>),
    Memory(Box<memory::MemoryPanel>),
    /// /attach: the other sessions running on this session's computer.
    Running {
        index: usize,
        sessions: Vec<Peer>,
        /// `x` was pressed once on the selected session; a second `x` stops it.
        confirm: bool,
    },
    /// The Config tab. Arrow keys move vertically between Tabs, Search and List.
    Settings {
        row: Setting,
        query: Option<Editor>,
        focus: SettingsFocus,
    },
    SettingChoices {
        row: Setting,
        options: SettingOptions,
        index: usize,
        query: Option<Editor>,
        focus: SettingsFocus,
    },
    SettingsInfo(settings_info::Info),
    Effort {
        level: &'static str,
        ultracode: bool,
        opened: Instant,
    },
    /// Searchable model list for the settings `row` it edits; Enter and Esc return to `back`.
    Models {
        row: Setting,
        query: Editor,
        index: usize,
        back: ModelsBack,
        effort: Option<&'static str>,
        /// The provider tab; empty lists all of them.
        provider: String,
    },
    /// /voice settings' model browser: the whisper.cpp catalog with installed and downloading models; `confirm` arms a delete.
    VoiceModels {
        query: Editor,
        index: usize,
        confirm: bool,
    },
    /// Context window overrides, tab 0 per provider, tab 1 per model filtered by `query`.
    ContextWindows {
        tab: usize,
        query: Editor,
        index: usize,
    },
    /// `headroom_url` or `headroom_token` (by settings `row`) being typed; Enter saves it, Esc goes back to the row.
    Headroom {
        row: Setting,
        input: Editor,
    },
    /// Manual provider order, tab 0 model providers, tab 1 web search providers.
    ProviderOrder {
        tab: usize,
        index: usize,
    },
    /// The settings tab of skill profiles: one row per profile, then a row that makes a new one.
    Profiles {
        index: usize,
        /// The name typed for a new profile, or for the selected one when renaming.
        naming: Option<Editor>,
        /// `d` was pressed once on the selected profile; a second `d` deletes it.
        confirm: bool,
    },
    /// /env: the environments of the terminal that opened it; in a local session also a row that adds one.
    Environments {
        place: Place,
        index: usize,
        /// The Tailscale name typed for a new environment.
        naming: Option<Editor>,
        /// `d` was pressed once on the selected environment; a second `d` removes it from settings.
        confirm: bool,
    },
    /// Every skill, checked when `profile` holds it by name or by its repo.
    ProfileSkills {
        profile: String,
        query: Editor,
        index: usize,
    },
    /// fx's "Permission needed" prompt; the agent thread waits on `reply`.
    Permission {
        request: Request,
        reply: Sender<Decision>,
        index: usize,
        opened: Instant,
        /// Tab's note on the selected answer, or what to do instead with "No, and tell the agent".
        note: Option<Editor>,
    },
    Ask(ask::AskPanel),
    Permissions(PermissionsPanel),
    Todos {
        index: usize,
    },
    Plugins {
        index: usize,
        /// `d` was pressed once on the selected plugin; a second `d` removes it.
        confirm: bool,
    },
    /// Every skill, including the ones `Settings.skill_enabled` leaves out of the prompt.
    Skills {
        query: Editor,
        index: usize,
    },
    McpImport {
        import: crate::mcp::Import,
        index: usize,
    },
    /// `confirm`: space was pressed once on a project server whose entry the panel cuts.
    Mcp {
        index: usize,
        confirm: bool,
    },
    /// The settings a plugin declares in plugin.json; `edit` holds a string being typed.
    PluginSettings {
        plugin: String,
        index: usize,
        edit: Option<Editor>,
    },
    /// A panel a plugin opened with `ui.showPanel`; `data` is its params.
    Plugin {
        plugin: String,
        data: Value,
        index: usize,
    },
    /// The rows under the footer: `row` 0 is main, then the shells, agents and sessions pills while they run, then each workflow.
    Agents {
        row: usize,
    },
    /// /tasks: `index` selects in `tab`.
    Tasks {
        tab: TaskTab,
        index: usize,
    },
    /// /workflows with more than one run.
    Workflows {
        index: usize,
    },
    /// One run's progress view: `phase` None lists its phases, Some lists that phase's agents.
    WorkflowRun {
        id: String,
        phase: Option<usize>,
        index: usize,
    },
    /// `s` in the progress view: Tab picks the personal workflows dir over the project's.
    WorkflowSave {
        id: String,
        personal: bool,
    },
    /// One shell from /tasks, full screen and read-only. `loaded` is the (log size, width) `lines` were built for.
    Terminal {
        index: usize,
        scroll: usize,
        loaded: Option<(u64, usize)>,
        lines: Vec<Line>,
    },
    /// Shows `App::btw`, which outlives the panel so a bare /btw reopens it.
    Btw,
    /// The start-up question for an untrusted project; `files` are what /trust would load.
    Trust {
        root: PathBuf,
        files: Vec<PathBuf>,
        /// Keys wait out `PERMISSION_SETTLE` from here.
        opened: Instant,
    },
    /// The start-up question for instruction files that import `files` from outside the project.
    ExternalImports {
        files: Vec<PathBuf>,
        opened: Instant,
    },
    Worktrees(WorktreesPanel),
    Login(login::Login),
    /// /account pins the chosen account, /logout removes it. Typing filters by name or provider.
    Accounts {
        logout: bool,
        query: Editor,
        index: usize,
    },
    History(HistoryPanel),
    /// Double Esc while idle: the prompts from `agent::rewind_points` to go back to.
    Rewind {
        index: usize,
        points: Vec<RewindPoint>,
        /// The highlighted row of `REWIND_OPTIONS` once Enter picked the prompt at `index`.
        option: Option<usize>,
    },
    /// /changes: files this session changed; Enter opens the diff.
    Changes {
        files: Vec<FileChange>,
        index: usize,
    },
    /// One /changes file's diff filling the screen; Esc goes back to the list.
    Diff {
        files: Vec<FileChange>,
        index: usize,
        scroll: usize,
        /// `files[index]` highlighted, built once: highlighting every frame would cost milliseconds per redraw.
        lines: Vec<Line>,
    },
    /// What to do with the plan from plan_mode_complete, opened when its turn ends or by /plan.
    Plan {
        index: usize,
    },
    /// "Start fresh and implement": the model and thinking level for the new session, then Start.
    PlanFresh {
        index: usize,
    },
    /// Enlarged inline image preview overlay opened by clicking a transcript image thumbnail.
    ImagePreview {
        tag: String,
    },
}

/// The panel the model picker returns to: none for /model, the settings list, or the start-fresh panel.
/// The /tasks tabs, in order, each with its pill under the footer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum TaskTab {
    Shells,
    Agents,
    /// Sessions this one started with StartSession on this computer.
    Sessions,
    /// CronCreate and ScheduleWakeup jobs waiting to fire.
    Scheduled,
}

#[derive(Clone, Copy)]
pub(super) enum ModelsBack {
    Close,
    Settings,
    PlanFresh,
}

impl App {
    /// Keys while a panel is open: Esc and Ctrl+C close it, the rest belongs to the panel.
    pub(super) fn panel_key(&mut self, key: KeyEvent) {
        let ctrl_c = key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
        let key = if ctrl_c { KeyEvent::from(KeyCode::Esc) } else { key };
        if let (KeyCode::PageUp | KeyCode::PageDown, Some(scroll)) = (key.code, self.layout.panel_scroll) {
            // One row stays, so the reader keeps the place.
            let page = scroll.page.saturating_sub(1).max(1) as isize;
            self.scroll_panel(if key.code == KeyCode::PageUp { -page } else { page });
            return;
        }
        let Some(panel) = &self.panel else { return };
        match panel {
            Panel::Memory(_) => self.memory_key(key),
            Panel::Permission { .. } => self.permission_key(key),
            Panel::Plan { .. } => self.plan_key(key.code),
            Panel::PlanFresh { .. } => self.plan_fresh_key(key.code),
            Panel::ImagePreview { tag } => {
                let tag = tag.clone();
                match key.code {
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.panel = None,
                    KeyCode::Char('o') => {
                        if let Some(path) = self.attached_images.get(&tag).and_then(|a| a.path.as_ref())
                            && let Some(uri) = file_links::resolve_to_uri(&path.display().to_string(), &self.cwd, None, None)
                        {
                            self.ask_terminal(json!({"open_file": uri}));
                        }
                    }
                    _ => {}
                }
            }
            Panel::Ask(_) => self.ask_key(key),
            Panel::Login(_) => self.login_key(key),
            Panel::Trust { .. } => self.trust_key(key.code),
            Panel::ExternalImports { .. } => self.external_imports_key(key.code),
            Panel::Btw => self.btw_key(key, ctrl_c),
            Panel::Effort { .. } => self.effort_key(key),
            Panel::Models { .. } => self.models_key(key),
            Panel::VoiceModels { .. } => self.voice_models_key(key),
            Panel::ContextWindows { .. } => self.context_windows_key(key),
            Panel::ProviderOrder { .. } => self.provider_order_key(key),
            Panel::Profiles { .. } => self.profiles_key(key),
            Panel::Running { .. } => self.running_key(key.code),
            Panel::Environments { .. } => self.environments_key(key),
            Panel::ProfileSkills { .. } => self.profile_skills_key(key),
            Panel::Headroom { .. } => self.headroom_key(key),
            Panel::Diff { .. } => self.diff_key(key.code),
            Panel::Terminal { .. } => self.terminal_key(key.code),
            Panel::Workflows { .. } | Panel::WorkflowRun { .. } | Panel::WorkflowSave { .. } => self.workflow_key(key.code),
            Panel::PluginSettings { .. } => self.plugin_settings_key(key),
            Panel::Plugin { .. } => self.plugin_key(key.code),
            Panel::SettingsInfo(_)
            | Panel::Todos { .. }
            | Panel::Skills { .. }
            | Panel::McpImport { .. }
            | Panel::Mcp { .. }
            | Panel::Plugins { .. }
            | Panel::Worktrees(_)
            | Panel::Agents { .. }
            | Panel::Tasks { .. }
            | Panel::Rewind { option: None, .. }
            | Panel::Changes { .. }
            | Panel::History(_)
            | Panel::Accounts { .. }
                if key.code == KeyCode::Esc =>
            {
                self.panel = None
            }
            Panel::Resume(_) => self.resume_key(key),
            Panel::Settings { .. } => self.settings_key(key),
            Panel::SettingChoices { .. } => self.setting_choices_key(key.code),
            Panel::SettingsInfo(_) => self.info_key(key),
            Panel::Todos { .. } => self.todos_key(key.code),
            Panel::Permissions(_) => self.permissions_key(key),
            Panel::Skills { .. } => self.skills_key(key),
            Panel::McpImport { .. } => self.mcp_import_key(key.code),
            Panel::Mcp { .. } => self.mcp_key(key),
            Panel::Plugins { .. } => self.plugins_key(key.code),
            Panel::Worktrees(_) => self.worktrees_key(key.code),
            Panel::Agents { .. } => self.agents_key(key.code),
            Panel::Tasks { .. } => self.tasks_key(key.code),
            Panel::Rewind { .. } => self.rewind_key(key.code),
            Panel::Changes { .. } => self.changes_key(key.code),
            Panel::History(_) => self.history_key(key),
            Panel::Accounts { .. } => self.accounts_key(key),
        }
    }

    fn permission_key(&mut self, key: KeyEvent) {
        let Some(Panel::Permission { index, opened, note, .. }) = self.panel.as_mut() else { return };
        if let Some(input) = note {
            match key.code {
                KeyCode::Esc => *note = None,
                KeyCode::Enter => {
                    let (choice, text) = (*index, input.text());
                    self.answer_permission(choice, text);
                }
                _ => _ = input.edit_key(key),
            }
            return;
        }
        if key.code == KeyCode::Char('4') {
            *index = 3;
        }
        if matches!(key.code, KeyCode::Char('4') | KeyCode::Tab) || (key.code == KeyCode::Enter && *index == 3) {
            *note = Some(Editor::document(""));
            return;
        }
        // An Enter or digit typed for the prompt just before the panel opened must not approve the call.
        let settling = opened.elapsed() < PERMISSION_SETTLE;
        let choice = match key.code {
            KeyCode::Up => {
                *index = index.saturating_sub(1);
                return;
            }
            KeyCode::Down => {
                *index = (*index + 1).min(3);
                return;
            }
            KeyCode::Char('3' | 'n') | KeyCode::Esc => 2,
            _ if settling => return,
            KeyCode::Char('1' | 'y') => 0,
            KeyCode::Char('2' | 'a') => 1,
            KeyCode::Enter => *index,
            _ => return,
        };
        self.answer_permission(choice, String::new());
    }

    /// A click on an option of the open question or permission.
    pub(super) fn click_choice(&mut self, choice: usize) {
        match self.panel.as_mut() {
            Some(Panel::Ask(ask)) => {
                let tab = ask.tab();
                let outcome = ask.click(choice);
                self.ask_outcome(tab, outcome);
            }
            Some(Panel::Permission { index, opened, note, .. }) => {
                *index = choice;
                let text = note.as_ref().map(Editor::text).unwrap_or_default();
                if choice == 3 && text.trim().is_empty() {
                    *note = Some(Editor::document(""));
                } else if choice >= 2 || opened.elapsed() >= PERMISSION_SETTLE {
                    self.answer_permission(choice, text);
                }
            }
            _ => {}
        }
    }

    /// A note on Yes reaches the model as steering after the call's result; a No with a note keeps the turn going.
    fn answer_permission(&mut self, choice: usize, note: String) {
        let Some(Panel::Permission { request, reply, .. }) = self.panel.take() else { unreachable!() };
        let decision = self.permission_decision(choice, &note);
        if matches!(decision, Decision::Deny | Decision::Redirect(_)) {
            self.warn("permissions", format!("Denied {}", request.brief()));
        }
        let _ = reply.send(decision);
    }

    /// The answer to a permission as the panel's rows count them, from the terminal or a window.
    pub(super) fn permission_decision(&mut self, choice: usize, note: &str) -> Decision {
        let note = note.trim();
        if choice < 2 && !note.is_empty() {
            self.steering.lock().unwrap().push((format!("Note on the tool call I approved: {note}"), Vec::new(), None));
        }
        match choice {
            0 => Decision::Allow,
            1 => Decision::AllowAlways,
            2 if note.is_empty() => Decision::Deny,
            _ if note.is_empty() => Decision::Redirect("The user denied this tool call. Do something else instead.".into()),
            _ => Decision::Redirect(format!("The user denied this tool call and said what to do instead: {note}")),
        }
    }

    fn plan_key(&mut self, code: KeyCode) {
        let Some(Panel::Plan { index }) = self.panel.as_mut() else { return };
        let choice = match code {
            KeyCode::Up => {
                *index = index.saturating_sub(1);
                return;
            }
            KeyCode::Down => {
                *index = (*index + 1).min(PLAN_OPTIONS.len() - 1);
                return;
            }
            KeyCode::Char(digit @ '1'..='3') => digit as usize - '1' as usize,
            KeyCode::Esc => 2,
            KeyCode::Enter => *index,
            _ => return,
        };
        self.plan_action(choice);
    }

    fn plan_fresh_key(&mut self, code: KeyCode) {
        let Some(Panel::PlanFresh { index }) = self.panel.as_mut() else { return };
        match (code, *index) {
            (KeyCode::Up, _) => *index = index.saturating_sub(1),
            (KeyCode::Down, _) => *index = (*index + 1).min(PLAN_FRESH_ROWS.len() - 1),
            (KeyCode::Esc, _) => self.panel = Some(Panel::Plan { index: 0 }),
            (KeyCode::Enter, 0) => self.open_models(Setting::Model, "", ModelsBack::PlanFresh),
            (KeyCode::Enter | KeyCode::Right | KeyCode::Left, 1) => self.change_setting(Setting::Thinking, code != KeyCode::Left),
            (KeyCode::Enter, _) => self.start_fresh_plan(),
            _ => {}
        }
    }

    fn ask_key(&mut self, key: KeyEvent) {
        let Some(Panel::Ask(ask)) = self.panel.as_mut() else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if key.code == KeyCode::Char('v') && (ctrl || (cfg!(windows) && alt && !ctrl)) {
            self.ask_terminal(json!({"paste_image": true}));
            return;
        }
        if key.code == KeyCode::Char('g')
            && ctrl
            && !alt
            && let Some(text) = ask.typing()
        {
            self.editing_answer = true;
            self.ask_terminal(json!({"edit": {"text": text}}));
            return;
        }
        let hidden = self.panel_scroll.is_some() && self.layout.panel_scroll.is_some_and(|scroll| scroll.focus_hidden);
        if hidden && (key.code == KeyCode::Enter || key.code == KeyCode::Char(' ') && ask.typing().is_none()) {
            // Shows the focused option first, so nobody picks one they have not seen.
            self.panel_scroll = None;
            return;
        }
        let tab = ask.tab();
        let outcome = ask.key(key);
        self.ask_outcome(tab, outcome);
    }

    fn ask_outcome(&mut self, tab: usize, outcome: ask::Outcome) {
        match outcome {
            // A new tab is read from its top; within one, the view follows the focus.
            ask::Outcome::Open => self.panel_scroll = matches!(&self.panel, Some(Panel::Ask(ask)) if ask.tab() != tab).then_some(0),
            ask::Outcome::Answered => self.panel = None,
            ask::Outcome::Declined { typed, images } => {
                self.panel = None;
                self.keep_typed(&typed, images);
            }
        }
    }

    fn login_key(&mut self, key: KeyEvent) {
        let Some(Panel::Login(login)) = self.panel.as_mut() else { return };
        if key.code == KeyCode::Enter && login.ask_overwrite(&self.client.accounts()) {
            return;
        }
        let action = login.key(key);
        self.login_action(action);
    }

    fn trust_key(&mut self, code: KeyCode) {
        let Some(Panel::Trust { opened, .. }) = self.panel else { return };
        // A key typed before the question appeared must not answer it; it stays up, so even a decline waits.
        if opened.elapsed() < PERMISSION_SETTLE {
            return;
        }
        self.panel = None;
        match code {
            KeyCode::Char('y') | KeyCode::Enter => self.set_trust(true),
            _ => self.warn("trust", "Project files stay unloaded for now. /trust loads them."),
        }
        self.offer_external_imports();
    }

    fn external_imports_key(&mut self, code: KeyCode) {
        let Some(Panel::ExternalImports { opened, .. }) = self.panel else { return };
        if opened.elapsed() < PERMISSION_SETTLE {
            return;
        }
        match code {
            KeyCode::Char('y') | KeyCode::Enter => self.set_external_imports(true),
            KeyCode::Char('n') | KeyCode::Esc => self.set_external_imports(false),
            _ => return,
        }
        self.panel = None;
    }

    pub(super) fn dialog(&self, panel: &Panel, width: usize, height: usize) -> Dialog {
        match panel {
            Panel::Permission { request, index, note, .. } => permission_lines(request, *index, note.as_ref(), width),
            Panel::Ask(ask) => ask.render(width, !self.writing_past_question(), &self.keymap.keys_label(keybindings::Action::ChatStashDraft), &self.editor_name()),
            _ => Dialog { lines: self.render_panel(panel, width, height), ..Dialog::default() },
        }
    }

    /// Scrolls the open dialog by `rows`; negative goes up.
    pub(super) fn scroll_panel(&mut self, rows: isize) {
        if let Some(scroll) = self.layout.panel_scroll {
            self.panel_scroll = Some(self.panel_scroll.unwrap_or(scroll.offset).saturating_add_signed(rows).min(scroll.max));
        }
    }

    pub(super) fn render_panel(&self, panel: &Panel, width: usize, height: usize) -> Vec<Line> {
        match panel {
            Panel::Memory(memory) => memory.render(self.settings.memory_mode, &self.home, &self.cwd, width, height),
            Panel::Resume(resume) => self.resume_panel(resume, width),
            Panel::Running { index, sessions, confirm } => self.running_panel(index, sessions, confirm, width),
            Panel::Settings { row, query, focus } => self.settings_panel(*row, query.as_ref(), *focus, width, height),
            Panel::SettingChoices { row, index, options, .. } => options.render(*row, *index, width, height),
            Panel::SettingsInfo(info) => self.settings_info(info, width, height),
            Panel::Effort { level, ultracode, opened } => self.effort_panel(level, *ultracode, *opened, width),
            Panel::Models { row, query, index, effort, provider, .. } => self.models_panel(row, query, index, *effort, provider, width),
            Panel::VoiceModels { query, index, confirm } => self.voice_models_panel(query, index, confirm, width),
            Panel::ContextWindows { tab, query, index } => self.context_windows_panel(tab, query, index, width),
            Panel::Headroom { row, input } => self.headroom_panel(row, input, width),
            Panel::ProviderOrder { tab, index } => self.provider_order_panel(tab, index, width),
            Panel::Profiles { index, naming, confirm } => self.profiles_panel(index, naming, confirm, width),
            Panel::Environments { place, index, naming, confirm } => self.environments_panel(place, index, naming, confirm, width),
            Panel::ProfileSkills { profile, query, index } => self.profile_skills_panel(profile, query, index, width),
            Panel::Permission { .. } | Panel::Ask(_) => self.dialog(panel, width, height).lines,
            Panel::Todos { index } => self.todos_panel(index, width),
            Panel::Permissions(panel) => self.permissions_panel(panel, width),
            Panel::Plugins { index, confirm } => self.plugins_panel(index, confirm, width),
            Panel::Skills { query, index } => self.skills_panel(query, index, width),
            Panel::McpImport { import, index } => self.mcp_import_panel(import, *index, width),
            Panel::Mcp { index, confirm } => self.mcp_panel(index, confirm, width),
            Panel::PluginSettings { plugin, index, edit } => self.plugin_settings_panel(plugin, index, edit, width),
            Panel::Plugin { plugin, data, index } => self.plugin_panel(plugin, data, index, width),
            Panel::Agents { .. } => Vec::new(),
            Panel::Tasks { tab, index } => tasks_panel(
                &self.terminals.lock().unwrap().list,
                &self.subagents.lock().unwrap().list,
                &self.started_sessions,
                self.crons.lock().unwrap().jobs(),
                &self.client.catalog(),
                *tab,
                *index,
                width,
            ),
            Panel::Workflows { .. } | Panel::WorkflowRun { .. } | Panel::WorkflowSave { .. } => self.workflow_panel(width),
            Panel::Terminal { .. } | Panel::Diff { .. } => unreachable!("frame draws the full-screen view instead of a panel"),
            Panel::Btw => self.btw.as_ref().expect("the btw panel opens with a thread").render(width),
            Panel::Trust { root, files, .. } => self.trust_panel(root, files, width),
            Panel::ExternalImports { files, .. } => self.external_imports_panel(files, width),
            Panel::Worktrees(worktrees) => self.worktrees_panel(worktrees, width),
            Panel::Login(login) => login.render(width, PANEL_ROWS),
            Panel::Accounts { logout, query, index } => self.accounts_panel(logout, query, index, width),
            Panel::History(history) => self.history_panel(history, width),
            Panel::Rewind { index, points, option } => self.rewind_panel(index, points, *option, width),
            Panel::Changes { files, index } => self.changes_panel(files, index, width),
            Panel::Plan { index } => plan_lines(*index, width),
            Panel::PlanFresh { index } => self.plan_fresh_panel(index, width),
            Panel::ImagePreview { tag } => self.image_preview_panel(tag, width, height),
        }
    }

    fn image_preview_panel(&self, tag: &str, width: usize, height: usize) -> Vec<Line> {
        let asset = self.attached_images.get(tag);
        let dims = asset.and_then(|a| a.dimensions).map(|(w, h)| format!(" ({w}×{h})")).unwrap_or_default();
        let title = format!("Image preview · {tag}{dims}");
        let mut lines = vec![vec![span("─".repeat(width), DIM)], vec![span(format!("  {title}"), BRIGHT.bold())]];
        let preview_rows = (height / 2).clamp(4, 14);
        for _ in 0..preview_rows {
            lines.push(Vec::new());
        }
        let hint = if asset.and_then(|a| a.path.as_ref()).is_some() { "  o open in OS viewer     esc close" } else { "  esc close" };
        lines.push(vec![span(hint, DIM)]);
        lines
    }

    fn plan_fresh_panel(&self, index: &usize, width: usize) -> Vec<Line> {
        let model = vec![span(self.model().map_or(LOADING_MODELS.into(), |m| format!("{} · {}", m.provider, m.id)), BRIGHT.bold())];
        let efforts = self.efforts();
        let effort = choices(efforts.levels.into_iter().map(String::from), efforts.current);
        let rights = [model, effort, Vec::new()];
        let rows: Vec<list::Row> = PLAN_FRESH_ROWS.iter().zip(rights).map(|(left, right)| list::Row { left: left.to_string(), right }).collect();
        let view = list::List {
            title: PLAN_OPTIONS[0].into(),
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: *index,
            empty: "",
            hint: "↑↓ navigate     enter pick model / start     ←→ change effort     esc back",
        };
        view.render(width, PANEL_ROWS)
    }

    fn trust_panel(&self, root: &Path, files: &[PathBuf], width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = files.iter().map(|file| list::Row { left: file.strip_prefix(root).unwrap_or(file).display().to_string(), right: Vec::new() }).collect();
        let view = list::List {
            title: "Trust this project? Its files can instruct the model and run commands.".into(),
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: 0,
            empty: "",
            hint: "y or enter trust     any other key not now",
        };
        view.render(width, PANEL_ROWS)
    }

    fn external_imports_panel(&self, files: &[PathBuf], width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = files.iter().map(|file| list::Row { left: file.display().to_string(), right: Vec::new() }).collect();
        let view = list::List {
            title: format!("Import files from outside the project ({})? The model reads them.", files.len()),
            tabs: &[],
            tab: 0,
            search: None,
            rows: &rows,
            selected: 0,
            empty: "",
            hint: "y or enter import     n or esc never for this project",
        };
        view.render(width, PANEL_ROWS)
    }
}
