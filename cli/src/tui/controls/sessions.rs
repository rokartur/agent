use super::*;
use crate::tailnet;

/// A pending confirmation is local to the connection. In particular a command copied out of a
/// different window can neither approve a transfer nor change which file gets imported.
#[derive(Default)]
pub(in crate::tui) struct WindowSessions {
    /// Also invalidate the mode picker on a round trip back to the same displayed permission.
    pub(super) mode_epoch: u64,
    pub(super) shells: HashMap<u64, shell::Review>,
    pub(super) documents: HashMap<u64, (u64, documents::View)>,
    pub(in crate::tui) worktrees: HashMap<u64, (u64, Box<WorktreesPanel>)>,
    pending: HashMap<u64, Confirmation>,
    questions: HashMap<u64, Arc<Mutex<btw::Btw>>>,
    /// Digest only. A retried answer can learn that it won without submitting twice.
    pub(super) answered: HashMap<u64, String>,
    /// One page per client. Button values never contain prompts or point into a moving history file.
    history: HashMap<u64, (u64, Vec<String>)>,
    /// Keep a plugin's row ids on the server. They can be arbitrary JSON, including private values.
    panels: HashMap<u64, (u64, crate::plugins::Panel)>,
    /// Settings authorized for this restart. Recheck them when the update finishes.
    pub(in crate::tui) restart: Option<Restart>,
}

/// Independent session processes can receive the same sequence of actions, including after an exec.
/// The ticket has to fit in a JavaScript integer. Authorization still uses the issuing connection.
pub(super) fn new_ticket() -> u64 {
    u64::from_str_radix(&crate::api::oauth::random_hex(6), 16).expect("six random bytes in hex")
}

#[derive(PartialEq)]
pub(in crate::tui) struct Restart {
    cwd: PathBuf,
    args: Vec<String>,
    channel: String,
    mode: String,
    trusted: bool,
}

struct Confirmation {
    id: u64,
    session: String,
    name: String,
    operation: Pending,
}

pub(super) enum Pending {
    Session(Branch),
    PrivateSession,
    Instruction(Box<documents::Import>),
    Permissions { mode: Mode, plan: Plan },
    Reload(Restart),
    Trust(PathBuf),
    Plugin { name: String, action: String, version: String },
    McpImport(crate::mcp::Import),
    Server { name: String, approval: String },
    StopSession { session: String, pid: u32 },
    StopRemoteSession { host: String, session: String },
    RemoveWorktree(Box<workspace::Removal>),
}

pub(in crate::tui) enum Branch {
    Clear { model: String, effort: String, previous: bool },
    Clone,
    Import(PathBuf),
    Move { host: String, settings: Box<Settings> },
    Handoff(Box<crate::move_thread::Move>),
}

impl WindowSessions {
    pub(super) fn remember_document(&mut self, client: u64, view: documents::View) -> u64 {
        let ticket = new_ticket();
        self.documents.insert(client, (ticket, view));
        ticket
    }

    pub(in crate::tui) fn clear_documents(&mut self) {
        self.documents.clear();
        self.pending.retain(|_, confirmation| !matches!(confirmation.operation, Pending::Instruction(_)));
    }

    pub(in crate::tui) fn clear_permissions(&mut self) {
        self.shells.clear();
        self.mode_epoch = self.mode_epoch.wrapping_add(1);
        self.pending
            .retain(|_, confirmation| !matches!(confirmation.operation, Pending::Permissions { .. } | Pending::RemoveWorktree(_) | Pending::PrivateSession | Pending::Session(Branch::Handoff(_))));
        self.worktrees.clear();
    }

    pub(in crate::tui) fn disconnect(&mut self, client: u64) {
        self.shells.remove(&client);
        self.pending.remove(&client);
        self.answered.remove(&client);
        self.history.remove(&client);
        self.panels.remove(&client);
        self.documents.remove(&client);
        self.worktrees.remove(&client);
        self.close_question(client);
    }

    fn close_question(&mut self, client: u64) {
        if let Some(thread) = self.questions.remove(&client) {
            thread.lock().unwrap().abort.store(true, Ordering::Relaxed);
        }
    }

    pub(in crate::tui) fn reset(&mut self) {
        self.pending.clear();
        self.answered.clear();
        self.clear_permissions();
        self.history.clear();
        self.panels.clear();
        self.documents.clear();
        for (_, thread) in self.questions.drain() {
            thread.lock().unwrap().abort.store(true, Ordering::Relaxed);
        }
    }
}

impl App {
    fn restart_target(&self) -> Result<Restart, String> {
        self.check_reload()?;
        if !self.editor.is_empty() || !self.images.is_empty() || !self.clients.is_empty() && self.panel.is_some() {
            return Err("A terminal has an open panel or an unfinished draft. Finish it before restarting.".into());
        }
        if self.recording.is_some() || self.transcribing.is_some() || !self.voice_downloads.is_empty() || !self.window_jobs.is_empty() {
            return Err("A recording, download or window operation is still active. Wait for it before restarting.".into());
        }
        if !self.catalog_ready || self.settings.permission_mode != *self.permission_mode.lock().unwrap() {
            return Err("The session settings are still loading. Try again once they settle.".into());
        }
        let args = crate::tui::worker::reload_args(&self.session_id, &self.settings, &self.cwd, self.trust_for_run.as_deref(), self.started_by.as_deref(), self.delegated, "");
        Ok(Restart { cwd: self.cwd.clone(), args, channel: self.settings.update_channel.clone(), mode: self.window_mode(), trusted: self.settings.trusts(&self.cwd) })
    }

    pub(in crate::tui) fn check_window_restart(&mut self) -> Result<(), String> {
        if let Some(approved) = self.window_sessions.restart.take()
            && self.restart_target()? != approved
        {
            return Err("Session settings changed during the update. Run /reload again.".into());
        }
        Ok(())
    }

    pub(super) fn window_reload(&mut self, client: u64, args: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        if let Some(limit) = self.stream.mode_limit(client) {
            limit.check(&self.base_mode())?;
        }
        if args.is_empty() {
            let target = self.restart_target()?;
            let action = if crate::update::enabled() { "Check for and install a newer release on this host, then restart" } else { "Restart" };
            let title = format!("{action} session {} in {}? Every client will reconnect. Private panels and side chats will close.", self.session_id, self.cwd.display());
            return Ok(Reply(self.confirmation(client, "reload", title, "Restart this session", Pending::Reload(target))));
        }
        let token = args.strip_prefix("confirm ").ok_or("Use /reload to review the restart.")?;
        let Pending::Reload(approved) = self.confirmed(client, "reload", token)? else { return Err("Review the restart again.".into()) };
        if self.restart_target()? != approved {
            return Err("Session settings changed. Review the restart again.".into());
        }
        let before = self.entries.len();
        self.submit_from_window(client, "/reload".into(), Vec::new());
        if self.working.is_none() {
            return self.window_command_result(before);
        }
        self.window_sessions.restart = Some(approved);
        self.limit_turn(client);
        Ok(Reply(json!({"text":"Preparing to restart this session.","started":true,"reloading":true})))
    }

    pub(in crate::tui) fn window_plugin_panel(&mut self, request: Request, panel: crate::plugins::Panel) {
        let client = request.client;
        if !self.stream.accepts_panels(client) {
            return;
        }
        let state = &mut self.window_sessions;
        if panel.data.is_null() {
            if state.panels.get(&client).is_none_or(|(_, open)| open.plugin == panel.plugin) {
                state.panels.remove(&client);
                self.stream.plugin_panel(Some(request), Value::Null);
            }
            return;
        }
        let ticket = new_ticket();
        let clean = |v: &Value| privacy::masked(v.as_str().unwrap_or_default());
        let rows: Vec<_> = panel.data["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, row)| json!({"label":clean(&row["left"]),"detail":clean(&row["right"]),"command":format!("/plugins select {ticket} {index}")}))
            .collect();
        let title = privacy::masked(panel.data["title"].as_str().unwrap_or(&panel.plugin));
        self.stream.plugin_panel(Some(request), json!({"plugin":&panel.plugin,"title":title,"hint":clean(&panel.data["hint"]),"rows":rows}));
        state.panels.insert(client, (ticket, panel));
    }

    pub(super) fn select_plugin_panel(&mut self, request: Request, selection: &str) -> Result<Action, String> {
        let client = request.client;
        let expired = "That plugin selection expired. Open the panel again.";
        let (ticket, index) = selection.split_once(' ').ok_or(expired)?;
        let (_, panel) = self.window_sessions.panels.get(&client).filter(|(id, _)| ticket.parse::<u64>().ok() == Some(*id)).ok_or(expired)?;
        let row = panel.data["rows"].get(index.parse::<usize>().map_err(|_| expired)?).ok_or(expired)?;
        let params = json!({"type":"panel_select","panel":panel.data["title"],"id":row["id"]});
        let (plugin, run) = (panel.plugin.clone(), panel.run);
        self.window_sessions.panels.remove(&client);
        self.stream.plugin_panel(Some(request), Value::Null);
        Ok(Worker(Work::PluginSelect { plugin, run, params, request }))
    }

    pub(super) fn remember_import(&mut self, client: u64, id: u64, import: crate::mcp::Import) {
        self.window_sessions.pending.insert(client, Confirmation { id, session: self.session_id.clone(), name: "mcp import".into(), operation: Pending::McpImport(import) });
    }

    pub(super) fn confirmation(&mut self, client: u64, name: &str, title: String, label: &str, operation: Pending) -> Value {
        let state = &mut self.window_sessions;
        let id = new_ticket();
        let mut choices = vec![choice(label, format!("/{name} confirm {id}"))];
        if matches!(operation, Pending::Permissions { .. }) {
            choices.push(choice("Keep the current mode", format!("/{name} cancel {id}")));
        } else if matches!(operation, Pending::RemoveWorktree(_) | Pending::PrivateSession | Pending::Session(Branch::Handoff(_))) {
            choices.push(choice("Cancel", format!("/{name} cancel {id}")));
        }
        state.pending.insert(client, Confirmation { id, session: self.session_id.clone(), name: name.into(), operation });
        panel(title, choices)
    }

    pub(super) fn confirmed(&mut self, client: u64, name: &str, token: &str) -> Result<Pending, String> {
        let id = token.parse::<u64>().map_err(|_| "Invalid confirmation.")?;
        self.window_sessions
            .pending
            .remove(&client)
            .filter(|pending| pending.id == id && pending.session == self.session_id && pending.name == name)
            .map(|confirmation| confirmation.operation)
            .ok_or_else(|| "That confirmation expired. Choose the action again in this window.".to_string())
    }

    pub(super) fn discard_worktree_removal(&mut self, client: u64) {
        if self.window_sessions.pending.get(&client).is_some_and(|p| matches!(p.operation, Pending::RemoveWorktree(_))) {
            self.window_sessions.pending.remove(&client);
        }
    }

    pub(super) fn window_history(&mut self, client: u64, args: &str) -> Result<Value, String> {
        const PAGE: usize = 50;
        if let Some(selected) = args.strip_prefix("insert ") {
            let expired = "That history selection expired. Open /history again.";
            let (ticket, index) = selected.split_once(' ').ok_or(expired)?;
            let draft = self
                .window_sessions
                .history
                .get(&client)
                .filter(|(id, _)| ticket.parse::<u64>().ok() == Some(*id))
                .and_then(|(_, prompts)| prompts.get(index.parse::<usize>().ok()?))
                .ok_or(expired)?;
            return Ok(json!({"text":"Restored the prompt to your draft.", "draft":draft}));
        }
        let (page, filter) = match args.strip_prefix("page ").and_then(|tail| tail.split_once(' ')) {
            Some((page, filter)) => (page.parse::<usize>().map_err(|_| "Choose a page from /history.")?, filter),
            None => (0, args),
        };
        let (first, rest) = filter.split_once(' ').unwrap_or((filter, ""));
        let (tab, query) = history::SCOPES.iter().position(|name| name.eq_ignore_ascii_case(first)).map_or((0, filter), |tab| (tab, rest));
        if !self.history_allowed(query) {
            return Err("Do not search history by a credential.".into());
        }
        let mut entries = history::load(&self.home.join(".agents"));
        entries.reverse();
        let matches = matching_prompts(&entries, query, |entry| entry.in_scope(tab, &self.cwd, &self.session_id) && self.history_allowed(&entry.prompt));
        let offset = page.saturating_mul(PAGE);
        if offset > 0 && offset >= matches.len() {
            return Err("That page is no longer available. Open /history again.".into());
        }
        let mut rows: Vec<_> = history::SCOPES.iter().map(|name| choice(*name, format!("/history {} {query}", name.to_ascii_lowercase()).trim_end())).collect();
        let prompts: Vec<_> = matches.iter().skip(offset).take(PAGE).map(|p| p.to_string()).collect();
        let state = &mut self.window_sessions;
        let next = new_ticket();
        rows.extend(
            prompts
                .iter()
                .enumerate()
                .map(|(index, prompt)| choice(prompt.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>(), format!("/history insert {next} {index}"))),
        );
        state.history.insert(client, (next, prompts));
        let scope = history::SCOPES[tab];
        let command = |page: usize| format!("/history page {page} {} {query}", scope.to_ascii_lowercase()).trim_end().to_owned();
        if page > 0 {
            rows.push(choice("Previous page", command(page - 1)));
        }
        if offset + PAGE < matches.len() {
            rows.push(choice("Next page", command(page + 1)));
        }
        Ok(panel(format!("{scope} · {} matching prompts. Use /history {} <search> to filter.", matches.len(), scope.to_ascii_lowercase()), rows))
    }

    /// What `/resume` offers beside the list `agent connect` gives a window: the branches, the newest messages, a new
    /// name and deleting. The window names a session by its whole id, and never the one it is attached to.
    pub(super) fn window_saved(&mut self, client: u64, args: &str) -> Result<Action, String> {
        let dir = self.sessions_dir.clone();
        let row = |id: &str, branch: &str, messages: Vec<Value>| json!({"session":id,"branch":branch,"messages":messages});
        if args == "--sessions" {
            // The first row is this session, on the branch the terminal's Ctrl+B compares with.
            let own = row(&self.session_id, self.git.branch.as_deref().unwrap_or_default(), Vec::new());
            return Ok(Action::Background(Box::new(move || {
                let saved = Session::list(&dir).into_iter().filter(|saved| own["session"] != saved.id.as_str()).map(|saved| row(&saved.id, &saved.branch, Vec::new())).collect::<Vec<_>>();
                Ok(json!({"text":"","saved_sessions":std::iter::once(own).chain(saved).collect::<Vec<_>>()}))
            })));
        }
        let (action, rest) = args.split_once(' ').ok_or("Choose a session from /resume.")?;
        let (id, name) = rest.split_once(' ').map_or((rest, ""), |(id, name)| (id, name.trim()));
        let path = dir.join(format!("{id}.jsonl"));
        if id == self.session_id || !Session::saved(&dir, id) || Session::info(&path).is_none() {
            return Err("This session is no longer in the list. Refresh it.".into());
        }
        if action == "--preview" {
            let id = id.to_string();
            return Ok(Action::Background(Box::new(move || {
                let messages = Session::preview(&dir, &id, 4).into_iter().map(|(role, text)| json!([role, privacy::masked(&text)])).collect();
                Ok(json!({"text":"","saved_sessions":[row(&id, "", messages)]}))
            })));
        }
        if self.stream.thread_limit().is_some() || self.stream.mode_limit(client).is_some_and(|limit| limit != Limit::FullAccess) {
            return Err("Manage saved sessions on the trusted device.".into());
        }
        match action {
            "--rename" if name.is_empty() => return Err("Enter a name.".into()),
            "--rename" => Session::rename_at(path, name)?,
            "--delete" => Session::delete(&dir, id)?,
            _ => return Err("Choose a session from /resume.".into()),
        }
        Ok(Reply(json!({"text":if action == "--delete" { "Session deleted." } else { "Session renamed." }})))
    }

    pub(super) fn window_session_action(&mut self, client: u64, name: &str, args: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        if self.session_path.is_none() {
            return self.private_session_action(client, name, args);
        }
        if let Some(token) = args.strip_prefix("confirm ") {
            let Pending::Session(operation) = self.confirmed(client, name, token)? else { return Err("Select the session operation again.".into()) };
            return Ok(Worker(Work::Session(operation)));
        }
        let (operation, title, action) = match name {
            "clear" if args.is_empty() => {
                let (model, effort) = self.after_clear();
                let previous = self.stream.watcher(client).is_some_and(|watcher| watcher.previous_history);
                (Branch::Clear { model, effort, previous }, "Start a fresh conversation in another thread?".to_string(), "Start a fresh conversation")
            }
            "clone" if args.is_empty() => (Branch::Clone, "Copy this conversation and its published pages to another thread?".into(), "Clone conversation"),
            "import" if !args.is_empty() => {
                let path = crate::tools::hashline::resolve(&self.cwd, args);
                if path.extension().is_none_or(|ext| ext != "jsonl") || !path.is_file() {
                    return Err("Choose an existing session .jsonl file on the session host.".into());
                }
                let message = format!("Import {} as a separate conversation?", path.display());
                (Branch::Import(path), message, "Import conversation")
            }
            "move" if args.is_empty() => {
                return self.move_targets();
            }
            "move" if args != tailnet::LOCAL && args != tailnet::AUTO && !args.contains(char::is_whitespace) => {
                if self.stream.mode_limit(client).is_some() {
                    return Err("Update the window to move this conversation with its managed permission limit.".into());
                }
                let operation = Branch::Move { host: args.into(), settings: Box::new(self.settings.clone()) };
                let message = format!("Send this conversation, the current Git branch and its uncommitted changes, including untracked files, to {args}?");
                (operation, message, "Transfer a copy")
            }
            "move" => return Err("Select another computer with /move.".into()),
            "import" => return Err("Usage: /import <file.jsonl>".into()),
            _ => return Err("This command takes no arguments.".into()),
        };
        let title = format!("{title} The current session and its attached clients will stay here.");
        Ok(Reply(self.confirmation(client, name, title, action, Pending::Session(operation))))
    }

    fn move_targets(&self) -> Result<Action, String> {
        let settings = self.settings.clone();
        Ok(Action::Background(Box::new(move || {
            let choices =
                tailnet::environments(&settings).into_iter().filter(|name| name != tailnet::LOCAL && name != tailnet::AUTO).map(|name| choice(&name, format!("/move {name}"))).collect::<Vec<_>>();
            let text = if choices.is_empty() { "No other computer is available. Configure one with /env first." } else { "Choose the destination computer." };
            Ok(panel(text, choices))
        })))
    }

    pub(in crate::tui) fn cancel_move_proposal(&mut self) {
        self.stream.finish_proposal(false);
        self.window_sessions.pending.retain(|_, p| !matches!(p.operation, Pending::Session(Branch::Handoff(_))));
    }

    pub(super) fn window_move(&mut self, client: u64, args: &str, options: &Value) -> Result<Action, String> {
        // Reviewing a proposal only prepares a client-bound ticket. Confirmation and
        // recovery always require an idle session, even on the proposing connection.
        let reviewing = self.working.is_some() && self.stream.can_review_move(client) && args != "normal" && !args.starts_with("confirm ") && self.stream.handoff["movePending"].is_null();
        if !reviewing {
            self.ready_for_change()?;
        }
        if self.session_path.is_none() {
            return Err("This session is not saved. A private conversation cannot move between computers.".into());
        }
        let watcher = self.stream.watcher(client).filter(|watcher| watcher.thread_handoff).ok_or("Update the window to move this thread safely.")?;
        // The mode its starter had goes along with a session another one started.
        let limit = watcher.limit.into_iter().chain(self.stream.launch_limit).min().map(|limit| limit.label().to_owned());
        let scratch = crate::move_thread::scratch_folder(&self.home, &self.cwd);
        if !options.is_null()
            && (options.as_object().is_none_or(|fields| fields.keys().any(|key| !matches!(key.as_str(), "project" | "scratch" | "addProject")))
                || options.get("project").is_some_and(|p| !p.is_string() || scratch)
                || options["scratch"] == true && !scratch
                || options["addProject"] == true && scratch
                || ["scratch", "addProject"].iter().any(|key| options.get(*key).is_some_and(|value| !value.is_boolean())))
        {
            return Err("Choose a destination project or No project.".into());
        }
        if let Some((action, token)) = args.split_once(' ')
            && matches!(action, "confirm" | "cancel")
        {
            let Pending::Session(Branch::Handoff(operation)) = self.confirmed(client, "move", token)? else {
                return Err("Review the move again.".into());
            };
            if action == "cancel" {
                return Ok(Reply(json!({"text":"Kept the conversation here."})));
            }
            if operation.limit != limit || operation.cwd != self.cwd || self.handoff_busy() {
                return Err("The session, its permissions or active tasks changed. Review the move again.".into());
            }
            return Ok(Worker(Work::Session(Branch::Handoff(operation))));
        }
        if args.is_empty() {
            return self.move_targets();
        }
        if matches!(args, tailnet::LOCAL | tailnet::AUTO) || !args.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) || args.starts_with('-') || privacy::sensitive(args) {
            return Err("Select another computer with /move.".into());
        }
        let pending = self.stream.handoff["movePending"].as_str();
        if self.handoff_busy() && pending.is_none() {
            return Err("Finish terminal drafts, background tasks and subagents before moving the conversation.".into());
        }
        let normal = args == "normal";
        if normal && (limit.is_some() || self.stream.thread_limit().is_none() || !self.settings.trusts(&self.cwd)) {
            return Err("Only an unrestricted window in this trusted project can make the thread normal.".into());
        }
        let operation = Branch::Handoff(Box::new(crate::move_thread::Move {
            host: args.to_owned(),
            cwd: self.cwd.clone(),
            settings: Box::new(self.settings.clone()),
            options: options.clone(),
            limit,
            trust_for_run: self.trust_for_run.clone(),
        }));
        if pending.is_some() {
            return Ok(Worker(Work::Session(operation)));
        }
        let (question, label) = if normal {
            ("Make this a normal thread? It will be able to use this computer's links and access its other sessions. Its current permission mode will stay the same.".into(), "Make it a normal thread")
        } else {
            let new = options["addProject"] == true;
            let scope = if scratch {
                "the No project folder".into()
            } else if let Some(project) = options["project"].as_str() {
                format!("the checkout and uncommitted changes to {}", privacy::masked(project))
            } else {
                "the Git checkout and uncommitted changes".into()
            };
            (
                format!("Move the conversation and {scope} on {args}? This copy will remain here as read-only. Private credentials and ignored files must stay here."),
                if new { "Add project and move" } else { "Move thread" },
            )
        };
        let question = if reviewing { format!("{question} The move waits for this reply to finish. Sending another message cancels it.") } else { question };
        Ok(Reply(self.confirmation(client, "move", question, label, Pending::Session(operation))))
    }

    fn handoff_busy(&self) -> bool {
        !self.editor.is_empty()
            || !self.images.is_empty()
            || !self.clients.is_empty() && self.panel.is_some()
            || self.subagents.lock().unwrap().running() > 0
            || self.workflows.lock().unwrap().iter().any(|run| run.is_running())
            || self.terminals.lock().unwrap().running() > 0
            || self.recording.is_some()
            || self.transcribing.is_some()
    }

    /// There is no file to open in another process. Keep the same in-memory semantics as
    /// the terminal and make the scope of the switch explicit to the initiating window.
    fn private_session_action(&mut self, client: u64, name: &str, args: &str) -> Result<Action, String> {
        let (question, label) = match name {
            "clone" => ("Continue this unsaved conversation under a new ID? All attached clients will switch to the copy. The original cannot be reopened.", "Continue in a private copy"),
            "clear" => ("Clear this unsaved conversation for all attached clients? The current messages cannot be recovered.", "Clear the private conversation"),
            _ => return Err("This session is not saved. Keep it open and start another conversation separately to avoid saving its contents.".into()),
        };
        if let Some(token) = args.strip_prefix("cancel ") {
            self.confirmed(client, name, token)?;
            return Ok(Reply(json!({"text":"Kept the current private conversation."})));
        }
        if name == "clear" {
            for limit in [self.stream.mode_limit(client), self.turn_limit].into_iter().flatten() {
                limit.check(&self.base_mode())?;
            }
        }
        if let Some(token) = args.strip_prefix("confirm ") {
            let Pending::PrivateSession = self.confirmed(client, name, token)? else { return Err("Choose the session operation again.".into()) };
            return Ok(Worker(Work::PrivateSession { session: self.session_id.clone(), clear: name == "clear" }));
        }
        if !args.is_empty() {
            return Err("This command takes no arguments.".into());
        }
        Ok(Reply(self.confirmation(client, name, question.into(), label, Pending::PrivateSession)))
    }

    pub(super) fn window_side_question(&mut self, client: u64, args: &str) -> Result<Action, String> {
        if args == "cancel" {
            self.window_sessions.close_question(client);
            return Ok(Reply(json!({"text":"Closed the side conversation."})));
        }
        if args.is_empty() || args == "insert" {
            let Some(thread) = self.window_sessions.questions.get(&client) else {
                return Ok(Reply(json!({"text":"Ask a private side question using /btw <question>."})));
            };
            let thread = thread.lock().unwrap();
            if args == "insert" {
                let answer = thread.turns.last().map(|(_, answer)| answer).filter(|answer| !answer.is_empty()).ok_or("There is no answer to insert yet.")?;
                return Ok(Reply(json!({"text":"Inserted the answer in your draft.", "draft":answer})));
            }
            return Ok(Reply(side_panel(&thread)));
        }
        if self.window_jobs.contains_key(&client) {
            return Err("Wait for the current request to finish or use /btw cancel.".into());
        }
        let model = self.model().filter(usable).ok_or("No model is ready for side questions.")?;
        let (thread, question) = match args.strip_prefix("follow ") {
            Some(question) => (self.window_sessions.questions.get(&client).cloned().ok_or("Ask a first question with /btw <question>.")?, question),
            None => {
                let thread = Arc::new(Mutex::new(btw::Btw::new(self.btw_context())));
                self.window_sessions.questions.insert(client, thread.clone());
                (thread, args)
            }
        };
        let (request, abort) = {
            let mut state = thread.lock().unwrap();
            state.turns.push((question.into(), String::new()));
            state.streaming = true;
            (state.request(&model.id, model.max_tokens, &self.settings.thinking), state.abort.clone())
        };
        let api = self.client.clone();
        Ok(Action::Background(Box::new(move || {
            let result = api.send(&request, &abort, &mut |_| {});
            let mut state = thread.lock().unwrap();
            state.streaming = false;
            if abort.load(Ordering::Relaxed) {
                return Err("Side conversation cancelled.".into());
            }
            let answer = agent::text_of(&result?.message);
            if let Some((_, last)) = state.turns.last_mut() {
                *last = answer;
            }
            Ok(side_panel(&state))
        })))
    }
}

fn side_panel(thread: &btw::Btw) -> Value {
    let mut lines = thread.turns.iter().map(|(question, answer)| format!("{question}\n{answer}")).collect::<Vec<_>>();
    if thread.streaming {
        lines.push("Answering…".into());
    }
    lines.push("Continue with /btw follow <question>.".into());
    let mut choices = vec![choice("Close side conversation", "/btw cancel")];
    if !thread.streaming {
        choices.push(choice("Insert last answer in draft", "/btw insert"));
    }
    panel(lines.join("\n\n"), choices)
}

impl Branch {
    /// The caller opens the returned session id. Never replace the worker's active session or redirect
    /// another attached terminal, even for an operation called /move.
    pub(super) fn create(self, agent: &Agent) -> Result<Value, String> {
        let cwd = &agent.cwd;
        let dir = &agent.sessions_dir;
        let source = || agent.session.path.as_deref().ok_or("Only saved sessions can be copied.");
        let config = |model: &str, effort: &str| json!({"type":"config","mode":agent.permission_mode.lock().unwrap().label(),"model":model,"effort":effort,"window_target":true});
        let (id, description) = match self {
            Self::Handoff(operation) => return operation.run(agent),
            Self::Clear { model, effort, previous } => {
                let session = Session::start(dir, true, cwd, &model)?;
                session.append(&config(&model, &effort))?;
                if previous {
                    let link = previous::link(agent, &session)?;
                    return Ok(json!({"text":"Started a fresh conversation.","session":session.id,"cwd":cwd,"previous":link}));
                }
                (session.id, "Started a fresh conversation.")
            }
            Self::Clone => {
                let session = Session::copy(dir, source()?, cwd, &agent.model)?;
                session.append(&config(&agent.model, &agent.effort))?;
                (session.id, "Cloned the conversation.")
            }
            Self::Import(path) => {
                let id = Session::import(dir, &path)?;
                let target = dir.join(format!("{id}.jsonl"));
                Session::history(&target).inspect_err(|_| {
                    let _ = std::fs::remove_file(&target);
                })?;
                (id, "Imported the conversation.")
            }
            Self::Move { host, settings } => {
                tailnet::check(&settings, &host)?;
                // Use a fresh id for the receiving host so a second transfer cannot overwrite the first.
                let staging = dir.join(format!(".transfer-{}-{}", std::process::id(), crate::process::now_ms()));
                std::fs::create_dir(&staging).map_err(|error| format!("Cannot prepare the transfer: {error}"))?;
                let sent = (|| {
                    let copy = Session::copy(&staging, source()?, cwd, &agent.model)?;
                    copy.append(&config(&agent.model, &agent.effort))?;
                    let path = copy.path.as_deref().ok_or("Cannot create a saved copy of the session.")?;
                    tailnet::move_thread(&settings, &host, cwd, path, &copy.id)?;
                    Ok(json!({"text":format!("Transferred the conversation to {host}."),"session":copy.id,"cwd":cwd,"host":host}))
                })();
                let _ = std::fs::remove_dir_all(&staging);
                return sent;
            }
        };
        Ok(json!({"text":description,"session":id,"cwd":cwd}))
    }
}
