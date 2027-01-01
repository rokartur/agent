use super::*;

impl App {
    pub(super) fn handle(&mut self, msg: Msg) {
        // Checked before every message, so a panel or `!` that came and went while the clipboard was read cancels too.
        if self.silent_paste.is_some_and(|(_, draft)| draft != self.editor.drafts || !self.takes_silent_paste()) {
            self.silent_paste = None;
        }
        match msg {
            Msg::Attached(client) => self.add_client(client),
            Msg::StopSession(request) => {
                let idle = request.idle;
                // Before the queue is looked at, so that no message is taken after it.
                self.stopping.store(true, Ordering::SeqCst);
                let stops = request.confirm(&self.session_id, |client| {
                    let alone = self.clients.is_empty() && self.stream.can_stop_alone(client);
                    if alone && idle { self.sleep() } else { alone.then_some(Value::Null) }
                });
                self.stopping.store(stops, Ordering::SeqCst);
                if stops {
                    self.abort.store(true, Ordering::Relaxed);
                    self.quit = true;
                    crate::process::hang_up_children();
                }
            }
            Msg::Detached(id) => {
                self.clients.retain(|client| client.id != id);
                self.stream.unwatch(id);
                if self.tools_client == Some(id) {
                    self.lend_tools(None, &json!([]));
                }
                if let Some(Panel::Ask(ask)) = &mut self.panel {
                    ask.disconnect(id);
                }
                self.window_sessions.disconnect(id);
                self.invalidate_screens();
            }
            Msg::Watching(mut watcher, resume) => {
                let id = watcher.id;
                if let Some(tools) = watcher.tools.take() {
                    self.lend_tools(Some(id), &tools);
                }
                self.refresh_workspace_scope();
                self.stream.watch(watcher, resume);
                self.refresh_controls(Some(id));
            }
            Msg::WindowControl(request, control) => self.window_control(request, &control),
            Msg::WindowOption(choice) => self.window_option_changed(choice),
            Msg::WindowCleared(id) => {
                self.entries.truncate(self.header_len);
                self.context_tokens = 0;
                self.scroll = 0;
                self.extra_dirs.clear();
                self.reset_effort();
                self.agent_event(Event::SessionStarted { id, path: None });
            }
            Msg::WindowWorktrees { client, ticket, listing } => {
                if self.stream.watcher(client).is_some() {
                    self.window_sessions.worktrees.insert(client, (ticket, listing));
                }
            }
            Msg::CheckoutChanged => self.git_due = Some(Instant::now()),
            Msg::WindowTransfer(state) => {
                self.window_sessions.clear_permissions();
                self.stream.transfer_changed(state);
                self.refresh_controls(None);
                if let Some(reason) = self.stream.read_only() {
                    self.system("move", reason);
                }
            }
            Msg::WindowSave(request, result) => {
                let active = self.window_jobs.remove(&request.client).is_some_and(|(id, session)| id == request.id && session == self.session_id);
                let reply = if active { result.and_then(|save| save.commit(self, request.client)) } else { Err("The session changed. Reopen this file.".into()) };
                self.stream.respond(request, reply);
            }
            Msg::WindowResult(request, result) => {
                if self.pending_control == Some(request) {
                    self.pending_control = None;
                }
                if self.window_jobs.get(&request.client).is_some_and(|(id, _)| *id == request.id)
                    && let Some((_, session)) = self.window_jobs.remove(&request.client)
                    && session != self.session_id
                {
                    self.stream.respond(request, Err("The session changed. Open this panel again.".into()));
                    return;
                }
                let result = result.and_then(|result| {
                    if let Some(files) = result.get("workspace_files") {
                        self.check_file_request(request.client, files["cwd"].as_str())?;
                    }
                    if result.get("previous").is_some() {
                        self.check_window_mode(request.client)?;
                    }
                    Ok(result)
                });
                self.stream.respond(request, result);
            }
            Msg::WindowPrompt { client, id, blocks } => self.window_prompt(client, id, &blocks),
            Msg::WindowCancel => {
                // "Summarize from here" waits for the model in a control, without a turn.
                if self.working.is_some() || self.pending_control.is_some() {
                    self.abort.store(true, Ordering::Relaxed);
                    // A worker waiting for a form cannot poll abort. A missing selection declines it.
                    if let Some(request) = self.stream.waiting.clone() {
                        self.window_answer(&request, &Value::Null);
                    }
                }
            }
            Msg::WindowAnswer { client, request, result } => {
                if self.check_window_mode(client).is_ok() {
                    // A note is the window's own message to the running turn, like steering.
                    if self.stream.waiting.as_ref() == Some(&request) && !result["_meta"]["agent"]["note"].is_null() {
                        self.limit_turn(client);
                    }
                    self.window_answer(&request, &result);
                }
            }
            Msg::Moved(environment, moved) => self.moved(environment, moved),
            Msg::Input(id, input) => {
                self.input(id, input);
                // The worker can ask again in this very batch, before the next draw.
                if self.stream.waiting.is_some() && !matches!(self.panel, Some(Panel::Permission { .. } | Panel::Ask(_))) {
                    self.stream.resolve();
                }
            }
            Msg::Image { id, paste, image } => {
                self.typing_client = Some(id);
                match paste {
                    // A dropped path is plain text to a panel's field; a question's typed answer takes the image.
                    Some(text) if self.panel.is_some() && !matches!(self.panel, Some(Panel::Ask(_))) => self.paste(&text),
                    _ => self.attach(image),
                }
            }
            Msg::SilentImage(number, image) => {
                // A miss stays quiet: the user pressed the terminal's paste key, not ours.
                if self.silent_paste.take_if(|(waiting, _)| *waiting == number).is_some() && image.is_ok() {
                    self.attach(image);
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
            Msg::CaughtUp => {}
            Msg::Edited { id, text, path, unchanged_fast, error } => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.invalidate();
                }
                let for_answer = std::mem::take(&mut self.editing_answer);
                if let Some(error) = error {
                    self.push(Item::Error(error));
                } else if let Some(text) = text.as_ref().filter(|_| for_answer) {
                    match &mut self.panel {
                        Some(Panel::Ask(ask)) => {
                            self.panel_scroll = None;
                            ask.set_typed(text.trim_end());
                        }
                        // Answered elsewhere meanwhile: the prompt may hold a draft, so the text joins it.
                        _ => self.editor.insert(text.trim_end()),
                    }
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
                        self.system("editor", format!("Closed {path}; changes apply from the next request to the model."));
                    }
                }
            }
            Msg::TerminalFailed(error) if self.git_sidebar.focused => self.hint = Some((error, Instant::now())),
            Msg::TerminalFailed(error) => self.push(Item::Error(error)),
            Msg::Place(id, place) => self.replace_place(id, place),
            Msg::Background(id, light) => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.light = Some(light);
                }
            }
            Msg::Agent(event) => self.agent_event(event),
            Msg::Done(result) => {
                self.window_sessions.restart = None;
                self.done(result);
            }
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
                if let Err(error) = self.check_window_restart() {
                    self.done(Err(error));
                } else if waiting {
                    self.done(Err("Not restarted: messages that arrived during /reload would be lost. /reload again once they ran.".into()));
                } else {
                    self.reload = Some(command);
                    self.quit = true;
                }
            }
            Msg::ModelsListed(listing) => _ = self.commands.send(Command::ModelsListed(listing, Box::new(self.settings.clone()))),
            Msg::ModelSettled { model, failures, restored_effort } => {
                self.catalog_ready = true;
                if let Some(level) = restored_effort {
                    self.settings.thinking = level;
                    self.effort_source = "session only";
                }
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
                self.refresh_controls(None);
            }
            Msg::Workspace(dirs) => self.extra_dirs = dirs,
            Msg::Resumed { id, path, messages, context_tokens, spent, notice, accounts } => {
                self.window_sessions.reset();
                self.silent_paste = None;
                self.working = None;
                self.spent = spent;
                self.entries.truncate(self.header_len);
                self.push_history(&messages);
                let title = self.saved_title(&id).unwrap_or_else(|| id.clone());
                self.set_title(&title);
                self.system("session", format!("Resumed {title}"));
                if let Some(notice) = notice {
                    self.warn("session", notice);
                }
                self.session_id = id;
                self.session_path = path;
                self.context_tokens = 0;
                self.read_session_usage();
                let names = self.client.account_names(&accounts);
                if !names.is_empty() {
                    // For this run only, like --account: /settings saves only the keys it changes.
                    self.settings.default_accounts.extend(names);
                    self.client.configure(&self.settings);
                    let _ = self.commands.send(Command::AccountPicked(None));
                }
                self.replay_windows(&messages, context_tokens);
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
            Msg::FreshPrompt(prompt) => {
                self.accepts_follow_ups = true;
                self.stream.fresh_prompt(&prompt);
            }
            Msg::HandedOff(prompt) => {
                self.entries.truncate(self.header_len);
                self.context_tokens = 0;
                self.push(Item::User(prompt));
            }
            Msg::Cloned { id, path } => {
                self.window_sessions.reset();
                self.system("session", format!("Cloned {} into {id}", self.session_id));
                self.session_id = id;
                self.session_path = path;
                self.stream.fork(&self.session_id);
                self.refresh_controls(None);
                if self.working.take().is_some() {
                    self.stream.turn_end(false, None, false, None);
                }
                self.release_turn_limit();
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
            Msg::UsageFetched => self.refresh_controls(None),
            Msg::McpChanged => {}
            Msg::UsageTotals(read) => {
                if let Some(Panel::SettingsInfo(settings_info::Info { totals, .. })) = self.panel.as_mut() {
                    *totals = Some(*read);
                }
            }
            Msg::Git(cwd, git, took) => {
                // git status walks the tree: a slow repo is polled less, so git takes at most ~5% of a core.
                self.git_due = Some(Instant::now() + GIT_REFRESH_UNSEEN.max(took * 20));
                self.git_seen_due = Some(Instant::now() + GIT_REFRESH.max(took * 20));
                if cwd == self.cwd {
                    let switched = self.git.branch != git.branch;
                    self.git = git;
                    // The status line command ran at the turn's end, with the branch from before this read.
                    if switched && self.turn_ended.is_some() {
                        self.refresh_status_line();
                    }
                }
            }
            Msg::GitSidebar(cwd, checkouts, took) => {
                if self.git_sidebar.open {
                    self.git_sidebar.due = Some(Instant::now() + GIT_REFRESH_UNSEEN.max(took * 20));
                    self.git_sidebar.seen_due = Some(Instant::now() + GIT_REFRESH.max(took * 20));
                }
                if self.git_sidebar.open && cwd == self.cwd {
                    self.git_sidebar_read(checkouts);
                }
            }
            Msg::GitDiff { checkout, change, lines, codes } => self.git_diff_drawn(checkout, change, lines, codes),
            Msg::WorktreeRemoved(path, result) => match result {
                Ok(()) => {
                    self.git_due = Some(Instant::now());
                    self.system("worktree", format!("Removed {}", path.display()));
                }
                Err(error) => self.push(Item::Error(error)),
            },
            Msg::PluginReply(notice) => self.system("plugin", notice),
            Msg::PluginUpdated(name) => self.restart_plugin(&name),
            Msg::PluginsChanged => {
                self.refresh_controls(None);
                let Some(panel) = self.plugins.take_panel() else { return };
                if let crate::plugins::Viewer::Window { client, request } = panel.viewer {
                    self.window_plugin_panel(controls::Request { client, id: request }, panel);
                    return;
                }
                let crate::plugins::Panel { plugin, data, viewer, .. } = panel;
                if viewer == crate::plugins::Viewer::Unknown && !data.is_null() {
                    self.stream.plugin_panel(None, json!({"plugin":&plugin,"title":"A plugin opened a panel in the terminal.","hint":"","rows":[]}));
                }
                // A plugin closes only its own panel, and never replaces one the user is in.
                let owns_panel = matches!(&self.panel, Some(Panel::Plugin { plugin: open, .. }) if *open == plugin);
                if data.is_null() {
                    if owns_panel {
                        self.panel = None;
                    }
                } else if self.panel.is_none() || owns_panel {
                    let index = match &self.panel {
                        Some(Panel::Plugin { index, .. }) => *index,
                        _ => 0,
                    };
                    let index = index.min(data["rows"].as_array().map_or(0, |rows| rows.len().saturating_sub(1)));
                    self.panel = Some(Panel::Plugin { plugin, data, index });
                }
            }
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
            Msg::TitleSuggested { session, title } if session == self.session_id => match title {
                Ok(title) => self.rename(&title),
                Err(error) => self.push(Item::Error(error)),
            },
            Msg::TitleSuggested { .. } => {}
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
            Msg::Retracted(point) => {
                self.retracting = false;
                if let Some(point) = point {
                    self.take_back(point);
                }
            }
            Msg::Rewound { messages, context_tokens, note, entry, scope } => {
                if scope != RewindScope::Code {
                    self.window_sessions.reset();
                    match entry {
                        Some(entry) => self.entries.truncate(entry),
                        None => {
                            self.entries.truncate(self.header_len);
                            self.push_history(&messages);
                        }
                    }
                    self.context_tokens = 0;
                    self.replay_windows(&messages, context_tokens);
                }
                self.system("rewind", note);
            }
        }
    }

    pub(super) fn start(&mut self, command: Command) {
        if let Some(reason) = self.stream.read_only() {
            self.deferred_commands.clear();
            self.follow_ups.lock().unwrap().clear();
            return self.push(Item::Error(reason));
        }
        if self.stream.thread_limit().is_some()
            && matches!(command, Command::Clear | Command::Fresh(_) | Command::Handoff(_) | Command::Import(_) | Command::Resume(_) | Command::Bash { .. } | Command::Worktree(_) | Command::Clone)
        {
            return self.push(Item::Error("This operation needs a normal thread. Review /move normal in a trusted window first.".into()));
        }
        if matches!(&command, Command::Clear | Command::Fresh(_) | Command::Handoff(_) | Command::Import(_) | Command::Resume(_)) && !self.allow_plan_exit() {
            return;
        }
        self.scroll = 0;
        if self.working.is_some() || self.pending_control.is_some() {
            self.deferred_commands.push_back(command);
            self.hint = Some(("Runs when the turn ends".into(), Instant::now()));
            return;
        }
        self.accepts_follow_ups = matches!(&command, Command::Prompt(..) | Command::FollowUps);
        let (prompt, attachments) = match &command {
            Command::Prompt(_, _, Some(display)) => (Some(display.text.clone()), display.attachments.clone()),
            Command::Prompt(text, _, None) => (Some(text.clone()), Vec::new()),
            _ => (None, Vec::new()),
        };
        // Only a dispatched operation owns the flag. Queuing another must not undo the current Stop.
        self.abort.store(false, Ordering::Relaxed);
        self.window_sessions.clear_permissions();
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
        self.stream.turn_start(prompt.as_deref(), self.prompted_by.take(), &attachments);
    }

    /// The first answer wins: one for a request no longer waiting is dropped.
    fn window_answer(&mut self, request: &str, result: &Value) {
        if self.stream.waiting.as_deref() != Some(request) {
            return;
        }
        match self.panel.take() {
            Some(Panel::Permission { reply, .. }) => {
                // Old clients sent only optionId. An explicit cancellation always takes precedence over a stale option.
                let choice = match result["outcome"].get("outcome") {
                    Some(outcome) if outcome != "selected" => None,
                    _ => ["allow_once", "allow_always", "reject_once", crate::acp::REJECT_WITH_NOTE].iter().position(|id| result["outcome"]["optionId"] == **id),
                };
                let note = result["_meta"]["agent"]["note"].as_str().unwrap_or_default();
                let decision = choice.map_or(Decision::Deny, |choice| self.permission_decision(choice, note));
                let _ = reply.send(decision);
            }
            Some(Panel::Ask(ask)) => {
                let content = (result["action"] == "accept").then(|| &result["content"]);
                ask.answer(content);
            }
            panel => self.panel = panel,
        }
        self.stream.resolve();
    }

    pub(super) fn agent_event(&mut self, event: Event) {
        // Stop can arrive while a request is still in the worker's outbox. Decline it before it
        // opens a terminal panel or reaches a window as a new, unanswered question.
        if self.abort.load(Ordering::Relaxed) {
            match &event {
                Event::Permission { reply, .. } => {
                    let _ = reply.send(Decision::Deny);
                    return;
                }
                Event::Ask { reply, .. } => {
                    let _ = reply.send((Vec::new(), Vec::new()));
                    return;
                }
                _ => {}
            }
        }
        let usage = matches!(event, Event::TurnEnd { .. } | Event::Compacted { .. }).then(|| {
            self.read_session_usage();
            (self.context_window(), usage::total_cost(&self.session_usage, &self.client.catalog()))
        });
        self.stream.event(&event, usage);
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
            Event::ToolEnd { id, output, is_error, .. } => {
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
            Event::RequestHandoff => {
                if self.working.is_some() && self.session_path.is_some() && !self.abort.load(Ordering::Relaxed) {
                    self.stream.offer_move();
                }
            }
            Event::Steered(text) => {
                self.cancel_move_proposal();
                self.push(Item::User(text));
            }
            // Only headless subagents emit it.
            Event::Outbox { .. } => {}
            Event::Push(text) => {
                if self.settings.notifications {
                    self.stream.notify_window(&text);
                }
                self.notify("", &text);
            }
            Event::OpenPage(url) if self.stream.open_page(&url) => {}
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
            }
            Event::Titled(title) => self.set_title(&title),
            Event::SessionStarted { id, path } => {
                self.window_sessions.reset();
                // Asked for in the conversation before this one, which may have been private.
                self.silent_paste = None;
                self.session_id = id;
                self.session_path = path;
                self.spent = Spent::default();
                self.session_usage = Vec::new();
                self.session_usage_read = Default::default();
                self.set_title(&unnamed_title(&self.cwd));
                self.replay_windows(&[], 0);
                self.system("session", "Started a fresh conversation");
            }
            Event::Moved { id, path, cwd } => {
                self.window_sessions.reset();
                self.system("session", format!("Session moved from {} to {}", self.cwd.display(), cwd.display()));
                let sequence = cwd_sequence(&cwd);
                for client in &mut self.clients {
                    client.queue(&sequence);
                }
                // Blank until the refresh lands: the old directory's branch must not show for the new one.
                self.git = Git::default();
                self.git_due = Some(Instant::now());
                self.cwd = cwd;
                self.rename_place(&id);
                self.session_id = id;
                self.session_path = path;
                self.stream.fork(&self.session_id);
                self.load_skills_and_prompts();
            }
            Event::Permission { request, reply, .. } => {
                self.notify("Permission", &format!("{} {}", request.question, request.brief()));
                self.open_agent_panel(Panel::Permission { request, reply, index: 0, opened: Instant::now(), note: None });
            }
            Event::Ask { questions, files, reply } => {
                self.notify("Waiting", &questions.first().map_or(String::new(), |question| question.question.clone()));
                let mut ask = ask::AskPanel::new(questions, reply);
                if let Some(files) = files {
                    ask.accept_files(files);
                }
                self.open_agent_panel(Panel::Ask(ask));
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
        if let Some(Panel::Login(login)) = &self.panel {
            login.cancel();
            self.push(Item::Error("Login cancelled: the agent needs an answer first. Run /login again.".into()));
        }
        self.panel_scroll = Some(0);
        self.panel = Some(panel);
    }

    /// A reply opens its panel over any open one; a waiting /login it replaces frees its callback port.
    fn replace_panel(&mut self, panel: Panel) {
        // Dropping a question would decline it and stop the turn.
        if matches!(self.panel, Some(Panel::Ask(_))) {
            self.hint = Some((ANSWER_FIRST.into(), Instant::now()));
            return;
        }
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
                Ok(_) => self.retracting = self.commands.send(Command::Retract).is_ok(),
                // prompt() already dropped a prompt that got no reply; its pasted images went with it.
                Err(_) => {
                    if let Some(Item::User(text)) = self.entries.iter().rev().map(|entry| &entry.item).find(|item| matches!(item, Item::User(_))) {
                        let point = RewindPoint { at: 0, text: text.clone(), images: Vec::new() };
                        self.take_back(point);
                    }
                }
            }
        }
        if let Some(started) = self.working {
            let cancelled = self.abort.load(Ordering::Relaxed);
            let background = !cancelled && result.is_ok() && self.background_task().is_some();
            let usage = self.prompt_usage;
            let stats = (usage.input + usage.output > 0).then(|| {
                let took = started.elapsed();
                (usage, took, self.spent.time + took)
            });
            if cancelled
                || result.is_err()
                || background
                || !self.queued_commands.is_empty()
                || !self.deferred_commands.is_empty()
                || !self.steering.lock().unwrap().is_empty()
                || !self.follow_ups.lock().unwrap().is_empty()
            {
                self.cancel_move_proposal();
            } else {
                self.stream.finish_proposal(true);
            }
            self.stream.turn_end(cancelled, result.as_ref().err().map(String::as_str), background, stats);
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
        self.refresh_controls(None);
        self.release_turn_limit();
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
        let Some(suggest) = self.prompt_suggestion(answer) else { return };
        let events = self.events.clone();
        std::thread::spawn(move || {
            if let Some(text) = suggest() {
                let _ = events.send(Msg::Suggestion(text));
            }
        });
    }

    /// Asks the small model for the next prompt after `answer`; None without a model.
    pub(super) fn prompt_suggestion(&self, answer: String) -> Option<impl FnOnce() -> Option<String> + Send + 'static> {
        let model = [&self.settings.small_model, &self.settings.model].into_iter().find(|model| !model.is_empty())?.clone();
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
        Some(move || {
            const SYSTEM: &str = "Suggest one short, concrete follow-up prompt (3 to 8 words, no quotes, no punctuation at the end) the user might type next. Reply with only the prompt text.";
            let req = crate::api::plain_request(&model, SYSTEM, &prompt, 48);
            let reply = client.send_quiet(&req, &AtomicBool::new(false)).ok()?;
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
            (!text.is_empty() && text.chars().count() <= 80).then_some(text)
        })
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
