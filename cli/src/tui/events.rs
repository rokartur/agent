use super::*;

impl App {
    pub(super) fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Attached(client) => self.add_client(client),
            Msg::Detached(id) => {
                self.clients.retain(|client| client.id != id);
                self.stream.unwatch(id);
                self.invalidate_screens();
            }
            Msg::Watching(watcher, resume) => self.stream.watch(watcher, resume),
            Msg::WindowPrompt(id, blocks) => self.window_prompt(id, &blocks),
            Msg::WindowCancel => {
                if self.working.is_some() {
                    self.abort.store(true, Ordering::Relaxed);
                }
            }
            Msg::WindowAnswer { request, result } => self.window_answer(&request, &result),
            Msg::Moved(environment, moved) => self.moved(environment, moved),
            Msg::Input(id, input) => self.input(id, input),
            Msg::Image { id, paste, image } => {
                self.typing_client = Some(id);
                match paste {
                    // A dropped path is plain text to a panel's field; a question's typed answer takes the image.
                    Some(text) if self.panel.is_some() && !matches!(self.panel, Some(Panel::Ask(_))) => self.paste(&text),
                    _ => self.attach(image),
                }
            }
            Msg::TerminalCopied => match self.pending_copy.take() {
                Some(Copied::Hint(text)) => self.hint = Some((text, Instant::now())),
                Some(Copied::Line(text)) => self.system("copy", text),
                None => {}
            },
            Msg::Redraw(id) => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.invalidate();
                }
            }
            Msg::Edited { id, text, path, unchanged_fast, error } => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.invalidate();
                }
                if let Some(error) = error {
                    self.push(Item::Error(error));
                } else if let Some(text) = text {
                    self.editor.set_from_external(&text);
                    if unchanged_fast {
                        self.hint = Some(("Editor returned immediately unchanged; for GUI editors use e.g. VISUAL=\"code --wait\"".into(), Instant::now()));
                    }
                } else if let Some(path) = path {
                    if path.ends_with("keybindings.json") {
                        let (keymap, warnings) = keybindings::Keymap::load(&self.home);
                        self.keymap = keymap;
                        for warning in warnings {
                            self.system("keybindings", warning);
                        }
                        self.system("keybindings", format!("Reloaded {path}."));
                    } else {
                        let _ = self.commands.send(Command::Apply(Box::new(self.settings.clone())));
                        self.system("editor", format!("Closed {path}; changes apply on the next turn."));
                    }
                }
            }
            Msg::TerminalFailed(error) => self.push(Item::Error(error)),
            Msg::Place(id, place) => self.replace_place(id, place),
            Msg::Background(id, light) => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.light = Some(light);
                }
            }
            Msg::Agent(event) => self.agent_event(event),
            Msg::Done(result) => self.done(result),
            Msg::Suggestion(text) => {
                if self.working.is_none() && self.editor.is_empty() && self.settings.prompt_suggestions {
                    self.editor.set_ghost(Some(text));
                }
            }
            Msg::PullRequests(list) => {
                if self.pull_requests.is_some() {
                    self.pull_requests = Some(list);
                }
            }
            Msg::StatusLine(lines) => self.custom_status_lines = lines,
            Msg::Reload(command) => {
                // Typed or delivered while the update downloaded, they live only in this process.
                let waiting = !self.queued_commands.is_empty() || !self.deferred_commands.is_empty() || !self.steering.lock().unwrap().is_empty() || !self.follow_ups.lock().unwrap().is_empty();
                if waiting {
                    self.push(Item::Error("Not restarted: messages that arrived during /reload would be lost. /reload again once they ran.".into()));
                } else {
                    self.reload = Some(command);
                    self.quit = true;
                }
            }
            Msg::ModelSettled { model, failures } => {
                for failure in failures {
                    self.push(Item::System { source: "models".into(), text: failure, tone: Tone::Error });
                }
                match model {
                    Ok((model, swapped)) => {
                        self.settings.model = model;
                        if let Some(notice) = swapped {
                            self.system("models", notice);
                        }
                    }
                    Err(error) => self.push(Item::Error(error)),
                }
            }
            Msg::Workspace(dirs) => self.extra_dirs = dirs,
            Msg::Resumed { id, path, messages, spent, notice, accounts } => {
                self.working = None;
                self.spent = spent;
                self.entries.truncate(self.header_len);
                self.push_history(&messages);
                let title = self.saved_title(&id).unwrap_or_else(|| id.clone());
                self.set_title(&title);
                self.system("session", format!("Resumed {title}"));
                if let Some(notice) = notice {
                    self.system("session", notice);
                }
                self.session_id = id;
                self.session_path = path;
                self.stream.reset(&self.session_id, &messages, self.cwd.clone(), self.context_window());
                self.context_tokens = 0;
                self.read_session_usage();
                let names = self.client.account_names(&accounts);
                if !names.is_empty() {
                    // For this run only, like --account: /settings saves only the keys it changes.
                    self.settings.default_accounts.extend(names);
                    self.client.configure(&self.settings);
                    let _ = self.commands.send(Command::AccountPicked(None));
                }
            }
            Msg::BtwDelta(text) => {
                if let Some((_, answer)) = self.btw.as_mut().and_then(|btw| btw.turns.last_mut()) {
                    answer.push_str(&text);
                }
            }
            Msg::BtwDone(result) => {
                if let Some(btw) = self.btw.as_mut() {
                    btw.streaming = false;
                    btw.error = result.as_ref().err().cloned();
                }
                if !matches!(self.panel, Some(Panel::Btw)) {
                    let outcome = if result.is_ok() { "answered" } else { "failed" };
                    self.hint = Some((format!("btw {outcome}: /btw to read"), Instant::now()));
                }
            }
            Msg::HandedOff(prompt) => {
                self.entries.truncate(self.header_len);
                self.context_tokens = 0;
                self.push(Item::User(prompt));
            }
            Msg::Cloned { id, path } => {
                self.working = None;
                self.system("session", format!("Cloned {} into {id}", self.session_id));
                self.session_id = id;
                self.session_path = path;
            }
            Msg::LoginFinished { provider, cancel, result } => {
                let Some(Panel::Login(login)) = self.panel.as_mut() else { return };
                if let Err(error) = login.finished(provider, &cancel, result) {
                    self.panel = None;
                    self.push(Item::Error(error));
                }
            }
            Msg::Device { cancel, device } => {
                let Some(Panel::Login(login)) = self.panel.as_mut() else { return };
                let action = login.device(&cancel, device);
                self.login_action(action);
            }
            Msg::UsageFetched | Msg::McpChanged => {}
            Msg::UsageTotals(read) => {
                if let Some(Panel::SettingsInfo(settings_info::Info { totals, .. })) = self.panel.as_mut() {
                    *totals = Some(*read);
                }
            }
            Msg::Git(cwd, git, took) => {
                // git status walks the tree: a slow repo is polled less, so git takes at most ~5% of a core.
                self.git_due = Some(Instant::now() + GIT_REFRESH.max(took * 20));
                if cwd == self.cwd {
                    self.git = git;
                }
            }
            Msg::GitSidebar(cwd, checkouts, took) => {
                if self.git_sidebar.open {
                    self.git_sidebar.due = Some(Instant::now() + GIT_REFRESH.max(took * 20));
                }
                if self.git_sidebar.open && cwd == self.cwd {
                    self.git_sidebar_read(checkouts);
                }
            }
            Msg::GitDiff { checkout, change, lines } => self.git_diff_drawn(checkout, change, lines),
            Msg::WorktreeRemoved(path, result) => match result {
                Ok(()) => {
                    self.git_due = Some(Instant::now());
                    self.system("worktree", format!("Removed {}", path.display()));
                }
                Err(error) => self.push(Item::Error(error)),
            },
            Msg::PluginsChanged => match self.plugins.take_panel() {
                // A plugin closes only its own panel, and never replaces one the user is in.
                Some((plugin, data)) if data.is_null() => {
                    if matches!(&self.panel, Some(Panel::Plugin { plugin: open, .. }) if *open == plugin) {
                        self.panel = None;
                    }
                }
                Some((plugin, data)) if self.panel.is_none() || matches!(&self.panel, Some(Panel::Plugin { plugin: open, .. }) if *open == plugin) => {
                    let index = match &self.panel {
                        Some(Panel::Plugin { plugin: open, index, .. }) if *open == plugin => *index,
                        _ => 0,
                    };
                    let index = index.min(data["rows"].as_array().map_or(0, |rows| rows.len().saturating_sub(1)));
                    self.panel = Some(Panel::Plugin { plugin, data, index });
                }
                _ => {}
            },
            Msg::Transcribed(result) => {
                self.transcribing = None;
                match result {
                    Ok(text) => self.editor.insert(&text),
                    Err(e) => self.push(Item::Error(e)),
                }
            }
            Msg::VoiceDownload { name, received } => self.voice_download_progress(name, received),
            Msg::VoiceDownloaded { name, result } => self.voice_download_done(name, result),
            Msg::RewindPoints(points) if points.is_empty() => self.hint = Some(("Nothing to rewind yet".into(), Instant::now())),
            Msg::RewindPoints(points) => self.replace_panel(Panel::Rewind { index: points.len() - 1, points, option: None }),
            Msg::Changes(Ok(None)) => self.system("changes", "File snapshots are off outside a git repo."),
            Msg::Changes(Ok(Some(files))) if files.is_empty() => self.system("changes", "No files changed in this session."),
            Msg::Changes(Ok(Some(files))) => self.replace_panel(Panel::Changes { files, index: 0 }),
            Msg::Changes(Err(error)) => self.push(Item::Error(error)),
            Msg::ModesFetched(Err(error)) => self.push(Item::Error(error)),
            Msg::ModesFetched(Ok(())) => {}
            Msg::Context { split, instructions, session } => {
                let window = self.context_window();
                self.push(Item::Lines(context_lines(split, &instructions, window, session, self.last_usage)));
            }
            Msg::Retracted(point) => self.take_back(point),
            Msg::Rewound { messages, files, entry, scope } => {
                if scope != RewindScope::Code {
                    match entry {
                        Some(entry) => self.entries.truncate(entry),
                        None => {
                            self.entries.truncate(self.header_len);
                            self.push_history(&messages);
                        }
                    }
                    self.context_tokens = 0;
                    self.stream.reset(&self.session_id, &messages, self.cwd.clone(), self.context_window());
                }
                self.system("rewind", rewind_note(scope, files));
            }
        }
    }

    pub(super) fn start(&mut self, command: Command) {
        self.scroll = 0;
        if self.working.is_some() {
            self.deferred_commands.push_back(command);
            self.hint = Some(("Runs when the turn ends".into(), Instant::now()));
            return;
        }
        let prompt = if let Command::Prompt(text, _) = &command { Some(text.clone()) } else { None };
        if self.commands.send(command).is_err() {
            self.push(Item::Error("The agent thread stopped.".into()));
            // Otherwise the event loop would retry FollowUps on every tick.
            self.steering.lock().unwrap().clear();
            self.follow_ups.lock().unwrap().clear();
            return;
        }
        self.streamed_chars = 0;
        self.shown_output = 0;
        self.working = Some(Instant::now());
        self.stream.turn_start(prompt.as_deref(), self.prompted_by.take());
    }

    /// A window's prompt goes the way a typed one does: a command runs, mid-turn text steers or waits.
    fn window_prompt(&mut self, id: u64, blocks: &Value) {
        let text = crate::acp::prompt_text(blocks);
        for data in crate::acp::image_blocks(blocks) {
            match crate::image::from_base64(data) {
                Ok(image) => self.images.push(image),
                Err(error) => return self.push(Item::Error(error)),
            }
        }
        self.prompted_by = Some(id);
        self.submit(text, false);
        self.prompted_by = None;
    }

    /// The first answer wins: one for a request no longer waiting is dropped.
    fn window_answer(&mut self, request: &str, result: &Value) {
        if self.stream.waiting.as_deref() != Some(request) {
            return;
        }
        match self.panel.take() {
            Some(Panel::Permission { reply, .. }) => _ = reply.send(crate::acp::decision(result)),
            Some(Panel::Ask(ask)) => {
                let content = (result["action"] == "accept").then(|| &result["content"]);
                ask.answer(content);
            }
            panel => self.panel = panel,
        }
        self.stream.resolve();
    }

    pub(super) fn agent_event(&mut self, event: Event) {
        self.stream.event(&event);
        match event {
            Event::Text(delta) => {
                self.streamed_chars += delta.chars().count();
                self.append_assistant(&delta, false);
            }
            Event::Thinking(delta) => {
                self.streamed_chars += delta.chars().count();
                self.append_assistant(&delta, true);
            }
            Event::Notice(text) => {
                let (source, text) = notice_source(&text);
                let tone = notice_tone(text);
                self.push(Item::System { source: source.into(), text: text.into(), tone });
            }
            Event::EditHook { label, failure } => match self.entries.last_mut() {
                Some(Entry { item: Item::EditHooks(runs), cache }) => {
                    runs.push((label, failure));
                    *cache = None;
                }
                _ => self.push(Item::EditHooks(vec![(label, failure)])),
            },
            Event::SubagentDone(run) => self.push(Item::Subagent(run)),
            Event::ToolStart { id, name, input } => {
                let call = Item::Tool { id, name, input, result: None, progress: None, started: Some(Instant::now()), calls: Vec::new() };
                match self.entries.iter_mut().rev().find(|e| makes_call(&e.item, &call)) {
                    Some(script) => {
                        let Item::Tool { calls, .. } = &mut script.item else { return };
                        calls.push(call);
                        script.cache = None;
                    }
                    None => self.push(call),
                }
            }
            Event::ToolProgress { id, text } => {
                let Some(entry) = self.entries.iter_mut().rev().find(|e| has_call(&e.item, &id)) else { return };
                entry.cache = None;
                let Some(Item::Tool { progress, .. }) = call_mut(&mut entry.item, &id) else { return };
                *progress = Some(text);
            }
            Event::ToolEnd { id, output, is_error } => {
                let Some(index) = self.entries.iter().rposition(|e| has_call(&e.item, &id)) else { return };
                let entry = &mut self.entries[index];
                entry.cache = None;
                let own_row = matches!(&entry.item, Item::Tool { id: own, .. } if *own == id);
                let Some(Item::Tool { name, input, result, .. }) = call_mut(&mut entry.item, &id) else { return };
                let edits_todos = own_row && !is_error && edits_todos(name, input);
                *result = Some((output, is_error));
                if edits_todos {
                    self.show_todos(index);
                }
            }
            Event::Steered(text) => self.push(Item::User(text)),
            // Only headless subagents emit it.
            Event::Outbox { .. } => {}
            Event::Push(text) => self.notify("", &text),
            // The typing terminal may have detached, while a cron or wakeup turn still opens a page.
            Event::OpenPage(url) => match self.clients.iter().find(|client| Some(client.id) == self.typing_client).or(self.clients.last()) {
                Some(client) => client.send(json!({"open": url})),
                None => self.pending_page = Some(url),
            },
            // The output tail went to the model; /tasks shows it in full.
            Event::FollowUp { source, text } => match peer_notice(&text).filter(|_| source.starts_with("peer:")) {
                Some(item) => self.push(item),
                None => self.system(&source, follow_up_head(&source, &text)),
            },
            Event::TurnEnd { usage, context_tokens, .. } => {
                self.context_tokens = context_tokens;
                self.last_usage = usage;
                self.prompt_usage.add(usage);
                self.streamed_chars = 0;
                self.read_session_usage();
            }
            Event::Titled(title) => self.set_title(&title),
            Event::SessionStarted { id, path } => {
                self.session_id = id;
                self.session_path = path;
                self.spent = Spent::default();
                self.session_usage = Vec::new();
                self.session_usage_read = Default::default();
                self.set_title(&unnamed_title(&self.cwd));
                self.stream.reset(&self.session_id, &[], self.cwd.clone(), self.context_window());
                self.system("session", "Started a fresh conversation");
            }
            Event::Moved { id, path, cwd } => {
                self.system("session", format!("Session moved from {} to {}", self.cwd.display(), cwd.display()));
                let sequence = cwd_sequence(&cwd);
                for client in &mut self.clients {
                    client.queue(&sequence);
                }
                // Blank until the refresh lands: the old directory's branch must not show for the new one.
                self.git = Git::default();
                self.git_due = Some(Instant::now());
                self.cwd = cwd;
                self.session_id = id;
                self.session_path = path;
            }
            Event::Permission { request, reply, .. } => {
                self.notify("Permission", &format!("{} {}", request.question, request.detail));
                self.open_agent_panel(Panel::Permission { request, reply, index: 0, opened: Instant::now(), note: None });
            }
            Event::Ask { questions, reply } => {
                self.notify("Waiting", &questions.first().map_or(String::new(), |question| question.question.clone()));
                self.open_agent_panel(Panel::Ask(ask::AskPanel::new(questions, reply)));
            }
            Event::Reviewed { allowed: true, reason, .. } => self.push(Item::System { source: "auto allowed".into(), text: reason, tone: Tone::Detail }),
            Event::Reviewed { allowed: false, reason, request } => {
                self.auto_denials.retain(|denied| denied.grant != request.grant);
                self.auto_denials.push(request);
                if self.auto_denials.len() > AUTO_DENIALS {
                    self.auto_denials.remove(0);
                }
                self.warn("auto denied", format!("{reason}\nctrl+x o allow once · ctrl+x y allow for this session · /auto-review"));
            }
            Event::Compacted { summary } => {
                self.context_tokens = 0;
                let lines = summary.lines().count();
                self.system("compact", format!("Compacted context into a {lines}-line summary"));
            }
        }
    }

    /// The agent thread blocks on this panel's reply, so it replaces any open one; a waiting /login loses its tokens.
    fn open_agent_panel(&mut self, panel: Panel) {
        if matches!(self.panel, Some(Panel::Login(_))) {
            self.push(Item::Error("Login cancelled: the agent needs an answer first. Run /login again.".into()));
        }
        self.replace_panel(panel);
    }

    /// A reply opens its panel over any open one; a waiting /login it replaces frees its callback port.
    fn replace_panel(&mut self, panel: Panel) {
        if let Some(Panel::Login(login)) = &self.panel {
            login.cancel();
        }
        self.panel = Some(panel);
    }

    fn append_assistant(&mut self, delta: &str, is_thinking: bool) {
        if !matches!(self.entries.last().map(|e| &e.item), Some(Item::Assistant { .. })) {
            self.push(Item::Assistant { text: String::new(), thinking: String::new() });
        }
        let entry = self.entries.last_mut().unwrap();
        if let Item::Assistant { text, thinking } = &mut entry.item {
            if is_thinking { thinking } else { text }.push_str(delta);
        }
        entry.cache = None;
    }

    fn done(&mut self, result: Result<String, String>) {
        self.outcome = match &result {
            _ if self.abort.load(Ordering::Relaxed) => notify::Status { state: "idle", kind: None, msg: String::new() },
            Ok(answer) => notify::Status { state: "done", kind: None, msg: if answer.trim().is_empty() { "Done".to_string() } else { answer.clone() } },
            Err(error) => notify::Status { state: "error", kind: None, msg: format!("Failed: {error}") },
        };
        match &result {
            // Esc aborted it, so the user is at the keyboard already; an aborted turn often still returns Ok.
            _ if self.abort.load(Ordering::Relaxed) => {}
            Ok(answer) if answer.trim().is_empty() => self.notify("Completed", "Done"),
            Ok(answer) => self.notify("Completed", answer),
            Err(error) => self.notify("Error", &format!("Failed: {error}")),
        }
        if std::mem::take(&mut self.retract) {
            match &result {
                Ok(_) => _ = self.commands.send(Command::Retract),
                // prompt() already dropped a prompt that got no reply; its pasted images went with it.
                Err(_) => {
                    if let Some(Item::User(text)) = self.entries.iter().rev().map(|entry| &entry.item).find(|item| matches!(item, Item::User(_))) {
                        let point = RewindPoint { at: 0, text: text.clone(), images: Vec::new() };
                        self.take_back(point);
                    }
                }
            }
        }
        if self.working.is_some() {
            self.stream.turn_end(self.abort.load(Ordering::Relaxed), result.as_ref().err().map(String::as_str));
        }
        let suggest_answer = match &result {
            Ok(answer) if !self.abort.load(Ordering::Relaxed) && !answer.trim().is_empty() => Some(answer.clone()),
            _ => None,
        };
        if let Err(error) = result {
            self.push(Item::Error(error));
        }
        if let Some(answer) = suggest_answer
            && self.settings.prompt_suggestions
            && self.user_active_for_suggestion
            && self.editor.is_empty()
        {
            self.user_active_for_suggestion = false;
            self.spawn_prompt_suggestion(answer);
        }
        if let Some(started) = self.working.take() {
            let usage = std::mem::take(&mut self.prompt_usage);
            // /clear, /resume and !bash finish without a model call, so there is nothing to report.
            if usage.input + usage.output > 0 {
                let took = started.elapsed();
                let spent = Spent { input: usage.input, output: usage.output, time: took };
                self.spent.add(spent);
                let _ = self.commands.send(Command::SaveSpent(spent));
                self.push(Item::Done { took, usage, total: self.spent.time });
                self.turn_ended = Some(Instant::now());
            }
        }
        if matches!(*self.plan.lock().unwrap(), Plan::Ready(_)) && self.panel.is_none() {
            self.panel = Some(Panel::Plan { index: 0 });
        }
        self.git_due = Some(Instant::now());
        self.refresh_status_line();
    }

    pub(super) fn refresh_status_line(&self) {
        let cmd = if !self.settings.status_line_command.is_empty() {
            self.settings.status_line_command.clone()
        } else if let Some(claude_cmd) = statusline::claude_status_line_command(&self.home) {
            claude_cmd
        } else {
            return;
        };
        let window = self.context_window();
        let used_pct = (self.context_tokens * 100).checked_div(window).unwrap_or(0);
        let cost = usage::total_cost(&self.session_usage, &self.client.catalog()).unwrap_or(0.0);
        let payload = json!({
            "session_id": self.session_id,
            "version": env!("CARGO_PKG_VERSION"),
            "workspace": { "current_dir": self.cwd },
            "model": { "id": self.settings.model, "display_name": self.model().as_ref().map_or(self.settings.model.clone(), models::short_label) },
            "context_window": { "context_window_size": window, "used_tokens": self.context_tokens, "used_percentage": used_pct },
            "cost": { "total_cost_usd": cost },
            "git_branch": self.git.branch.as_deref().unwrap_or_default(),
            "permission_mode": self.settings.permission_mode.label(),
        });
        let cwd = self.cwd.clone();
        let events = self.events.clone();
        std::thread::spawn(move || {
            if let Ok(lines) = statusline::run_command(&cmd, &cwd, &payload, statusline::TIMEOUT) {
                let _ = events.send(Msg::StatusLine(lines));
            }
        });
    }

    fn spawn_prompt_suggestion(&self, answer: String) {
        let model = if !self.settings.small_model.is_empty() {
            self.settings.small_model.clone()
        } else if !self.settings.model.is_empty() {
            self.settings.model.clone()
        } else {
            return;
        };
        let last_user = self
            .entries
            .iter()
            .rev()
            .find_map(|e| match &e.item {
                Item::User(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let prompt = format!("User: {}\n\nAssistant: {}", last_user.chars().take(600).collect::<String>(), answer.chars().take(1200).collect::<String>());
        let client = self.client.clone();
        let events = self.events.clone();
        std::thread::spawn(move || {
            const SYSTEM: &str = "Suggest one short, concrete follow-up prompt (3 to 8 words, no quotes, no punctuation at the end) the user might type next. Reply with only the prompt text.";
            let req = crate::api::plain_request(&model, SYSTEM, &prompt, 48);
            let abort = AtomicBool::new(false);
            if let Ok(reply) = client.send_quiet(&req, &abort) {
                let text = reply
                    .message
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find_map(|b| (b["type"] == "text").then(|| b["text"].as_str()).flatten())
                    .unwrap_or_default()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .trim_matches(['"', '\'', '`'])
                    .to_string();
                if !text.is_empty() && text.chars().count() <= 80 {
                    let _ = events.send(Msg::Suggestion(text));
                }
            }
        });
    }
}

/// A running Code call and one its script made: the agent names a script's calls `{code id}-{n}`.
fn makes_call(script: &Item, call: &Item) -> bool {
    let (Item::Tool { id: script_id, name, result: None, .. }, Item::Tool { id, .. }) = (script, call) else { return false };
    name == "Code" && id.strip_prefix(script_id.as_str()).is_some_and(|n| n.starts_with('-'))
}

fn has_call(item: &Item, id: &str) -> bool {
    let Item::Tool { id: own, calls, .. } = item else { return false };
    own == id || calls.iter().any(|call| has_call(call, id))
}

/// The tool call `id`: `item` itself or one of the calls its script made.
fn call_mut<'a>(item: &'a mut Item, id: &str) -> Option<&'a mut Item> {
    if matches!(item, Item::Tool { id: own, .. } if own == id) {
        return Some(item);
    }
    let Item::Tool { calls, .. } = item else { return None };
    calls.iter_mut().find_map(|call| call_mut(call, id))
}
