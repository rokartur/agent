//! Interactive operations over the existing session socket (ADR 0006). Clients negotiate `session_controls`
//! alongside `events`. Snapshot updates and replies have no seq: reconnecting reads the current options, never
//! re-runs a command and cannot receive the previous connection's reply.

use super::*;
mod commands;
mod documents;
mod extensions;
mod files;
mod panels;
mod policy;
mod previous;
pub(super) mod privacy;
mod sessions;
mod shell;
mod status;
mod tasks;
mod worker;
mod workspace;
pub(super) use files::write::PreparedWrite;
pub(crate) use files::write::workspace_access;
pub(super) use policy::Limit;
pub(super) use sessions::WindowSessions;
pub(super) use worker::{Choice, Work};

enum Action {
    Reply(Value),
    Worker(Work),
    Background(Box<dyn FnOnce() -> Result<Value, String> + Send>),
    Save(Box<dyn FnOnce() -> Result<Box<PreparedWrite>, String> + Send>),
    /// A thread of its own answers, so the window's next panel need not wait for it.
    Later,
}

use Action::{Reply, Worker};

/// A custom provider, including a local server, can list models without an account.
pub(super) fn usable(model: &Model) -> bool {
    // OpenRouter's list names no accounts; the catalog has it only while an account is set up.
    !model.accounts.is_empty() || model.provider == "openrouter" || !models::PROVIDERS.contains(&model.provider.as_str())
}

/// Descriptions from manifests and project files reach all subscribers, including /help.
pub(super) fn command_description(text: &str) -> String {
    privacy::masked(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The server assigns the client id. Two clients can use the same request number concurrently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Request {
    pub client: u64,
    pub id: u64,
}

impl App {
    pub(super) fn replay_windows(&mut self, messages: &[Value], context_tokens: u64) {
        self.stream.handoff = crate::move_thread::public_state(self.session_path.as_deref().map(Path::new));
        self.stream.reset(&self.session_id, self.session_path.is_none(), messages, self.cwd.clone(), context_tokens);
        if let Some(reason) = self.stream.read_only() {
            self.system("move", reason);
        } else if let Some(limit) = self.stream.thread_limit() {
            self.system("move", format!("This thread is limited to {}. In a trusted window use /move normal to review that limit.", limit.label()));
        }
        self.refresh_controls(None);
    }

    pub(super) fn refresh_controls(&mut self, joining: Option<u64>) {
        self.refresh_workspace_scope();
        if self.catalog_ready && joining.is_none() {
            self.stream.refresh_usage(|| {
                let catalog = self.client.catalog();
                let size = catalog.iter().find(|model| model.id == self.settings.model).map_or(0, |model| self.settings.context_window(model));
                let limits = self.client.model_usage(&self.settings.model).map_or(Value::Null, |usage| usage.rate_limit());
                (size, usage::total_cost(&self.session_usage, &catalog), limits)
            });
        }
        if self.stream.controlling() {
            if self.catalog_ready {
                let events = self.events.clone();
                self.client.refresh_scoped_usage(&self.settings.model, move || {
                    let _ = events.send(Msg::UsageFetched);
                });
            }
            let updates = [self.command_update(), json!({"sessionUpdate": "config_option_update", "configOptions": self.window_options()})];
            self.stream.controls(joining, updates, self.window_sessions.mode_epoch);
            self.stream.plugin_status(joining, || status::snapshot(&self.plugins, &self.client.accounts()));
        }
    }

    fn window_commands(&self, plugins: Vec<(String, String)>) -> Vec<(String, String)> {
        let mut commands = self.commands_without_skills(plugins);
        commands.extend(self.enabled_skills().map(|skill| (format!("skill:{}", skill.name), skill.description.clone())));
        for (_, description) in commands.iter_mut().skip(self.slash_commands.len()) {
            *description = command_description(description);
        }
        commands.push(("exit".into(), "Quit agent".into()));
        let mut seen = HashSet::new();
        commands.retain(|(name, _)| seen.insert(name.clone()));
        commands
    }

    fn command_update(&self) -> Value {
        let mut hints = HashMap::new();
        hints.insert("rename-title".into(), "<name>");
        for template in &self.templates {
            if let Some(hint) = template.argument_hint.as_deref() {
                hints.insert(format!("prompt:{}", template.name), hint);
            }
        }
        for skill in self.enabled_skills() {
            hints.insert(format!("skill:{}", skill.name), skill.argument_hint.as_deref().unwrap_or("what to do"));
        }
        for workflow in &self.saved_workflows {
            hints.entry(workflow.meta.name.clone()).or_insert("input");
        }
        // As in submit, a plugin command can carry credentials and must never be queued as a prompt.
        // Take one snapshot so a plugin stopping cannot change the classification of an offered name.
        let plugins = self.plugins.commands();
        let mut immediate = BUILTIN_COMMANDS.iter().filter(|(_, when, _)| *when == MidTurn::Runs).map(|(name, _, _)| (*name).to_string()).collect::<HashSet<_>>();
        // The terminal runs these mid-turn, but a window's request for them is refused until the turn ends (`ready_for_change`).
        for name in ["changes", "context", "rename-title-ai"] {
            immediate.remove(name);
        }
        immediate.insert("exit".into());
        immediate.extend(plugins.iter().map(|(name, _)| name.clone()));
        let commands = self.window_commands(plugins);
        let waiting = commands.iter().filter_map(|(name, _)| (!immediate.contains(name)).then_some(name)).collect::<Vec<_>>();
        let available = commands
            .iter()
            .map(|(name, description)| {
                let mut item = json!({"name":name, "description":description});
                if let Some(hint) = hints.get(name) {
                    item["input"] = json!({"hint":privacy::masked(hint)});
                    // The terminal menu prepends the template's hint to the description. ACP has a separate field.
                    if name.starts_with("prompt:")
                        && let Some(rest) = description.strip_prefix(*hint)
                    {
                        item["description"] = json!(rest.trim_start());
                    }
                } else if description.starts_with(['[', '<'])
                    && let Some((hint, body)) = description.split_once(": ")
                {
                    item["input"] = json!({"hint":hint});
                    item["description"] = json!(body);
                }
                item
            })
            .collect::<Vec<_>>();
        let transcript = json!({
            "scroll_lines": self.settings.scroll_lines,
            "expand_tools": self.settings.expand_tools,
            "expand_thinking": self.settings.expand_thinking,
            "copy_on_select": self.settings.copy_on_select,
            "inline_diffs": self.settings.inline_diffs,
            "vim": self.settings.editor_mode == "vim",
        });
        json!({"sessionUpdate":"available_commands_update","availableCommands":available,"_meta":{"agent":{"waitCommands":waiting,"transcript":transcript}}})
    }

    fn window_options(&self) -> Vec<Value> {
        let catalog = self.client.catalog();
        let models = matching_models(&catalog, &self.settings, Setting::Model, "", "")
            .into_iter()
            .flatten()
            .filter(|model| usable(model))
            .map(|model| json!({"value": model.id, "name": model.name, "description": model_description(&self.settings, model)}))
            .collect::<Vec<_>>();
        let mut options = Vec::new();
        if self.catalog_ready && !models.is_empty() {
            options.push(select_option("model", "Model", "model", &self.settings.model, models));
        }
        let mut modes: Vec<_> = MODES.into_iter().map(|mode| json!({"value": mode.label().replace(' ', "-"), "name": mode.label(), "description": mode.description()})).collect();
        modes.push(json!({"value":"plan","name":"plan","description":"explore and propose a plan before changing anything"}));
        options.push(select_option("mode", "Mode", "mode", &self.window_mode(), modes));
        if self.catalog_ready
            && let Some(model) = self.model().filter(usable)
        {
            let efforts = Efforts::new(Some(&model), &self.settings.thinking);
            let choice = |level: &&str| {
                let mut choice = json!({"value": level, "name": level});
                if efforts.default == Some(*level) {
                    choice["description"] = json!("Default");
                }
                choice
            };
            options.push(select_option("effort", "Effort", "thought_level", efforts.current, efforts.levels.iter().map(choice).collect()));
            // Codex's list says which tiers a model has. The other routes here list none and accept both.
            let responses =
                self.settings.custom_providers.iter().any(|provider| provider.name == model.provider && provider.name != crate::api::meta::PRESET && provider.api == settings::CustomApi::Responses);
            // A transferred thread keeps to what its sender allowed, and both of these can cost more.
            if self.stream.thread_limit().is_none() {
                let unlisted = model.speeds.is_empty() && (responses || model.id.starts_with("usagefleet/codex/"));
                let has = |speed: &str| speed == "standard" || unlisted || model.speeds.iter().any(|known| known == speed);
                let speeds: Vec<_> = SPEEDS.into_iter().zip(["Standard", "Fast", "Ultrafast"]).filter(|(value, _)| has(value)).collect();
                if speeds.len() > 1 {
                    let current = if has(&self.settings.speed) { self.settings.speed.as_str() } else { "fast" };
                    options.push(select_option("speed", "Speed", "speed", current, speeds.into_iter().map(|(value, name)| json!({"value":value,"name":name})).collect()));
                }
                let names = [("standard", "Standard"), ("daybreak_blue", "Daybreak Blue"), ("daybreak_red", "Daybreak Red")];
                let programs: Vec<_> = names.into_iter().filter(|(value, _)| model.cyber.iter().any(|known| known == value)).collect();
                if programs.len() > 1 {
                    let current = programs.iter().find(|(value, _)| *value == self.settings.cyber_access).unwrap_or(&programs[0]).0;
                    options.push(select_option("cyber_access", "Cyber Access", "other", current, programs.into_iter().map(|(value, name)| json!({"value":value,"name":name})).collect()));
                }
            }
        }
        options
    }

    pub(super) fn window_control(&mut self, request: Request, control: &Value) {
        if self.pending_control == Some(request) || self.window_jobs.get(&request.client).is_some_and(|(id, _)| *id == request.id) {
            self.stream.respond(request, Err("That request id is already in use.".into()));
            return;
        }
        let result = match self.control_action(request, control) {
            Ok(Worker(work)) => {
                if self.commands.send(Command::Window(request, work)).is_ok() {
                    self.pending_control = Some(request);
                    return;
                }
                Err("The agent thread stopped.".into())
            }
            Ok(action @ (Action::Background(_) | Action::Save(_))) => {
                if let std::collections::hash_map::Entry::Vacant(slot) = self.window_jobs.entry(request.client) {
                    slot.insert((request.id, self.session_id.clone()));
                    let events = self.events.clone();
                    std::thread::spawn(move || {
                        let event = match action {
                            Action::Background(job) => Msg::WindowResult(request, job()),
                            Action::Save(job) => Msg::WindowSave(request, job()),
                            _ => unreachable!(),
                        };
                        let _ = events.send(event);
                    });
                    return;
                }
                Err("Another panel is still loading. Try again when it finishes.".into())
            }
            Ok(Action::Later) => return,
            Ok(Reply(reply)) => Ok(reply),
            Err(error) => Err(error),
        };
        self.stream.respond(request, result);
    }

    /// The window asks after its own turn, so no window pays for a guess nobody sees. An empty reply means none.
    fn suggest_to_window(&self, request: Request) {
        let answer = self.entries.iter().rev().find_map(|entry| match &entry.item {
            Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        });
        let suggest = answer.filter(|_| self.settings.prompt_suggestions && self.ready_for_change().is_ok()).and_then(|answer| self.prompt_suggestion(answer));
        let events = self.events.clone();
        std::thread::spawn(move || {
            let reply = suggest.and_then(|suggest| suggest()).map_or_else(|| json!({}), |text| json!({"suggestion": text}));
            let _ = events.send(Msg::WindowResult(request, Ok(reply)));
        });
    }

    fn question_files(&mut self, client: u64, control: &Value) -> Result<Value, String> {
        self.check_window_mode(client)?;
        if !self.stream.watcher(client).is_some_and(|watcher| watcher.question_attachments) {
            return Err("Update both clients to attach files. You can still answer without files.".into());
        }
        let answered = control["method"] == "question_answer";
        let receipt = answered.then(|| crate::process::hash(&json!([control["request"], control["result"], control["attachments"]]).to_string()));
        if receipt.is_some() && self.window_sessions.answered.get(&client) == receipt.as_ref() {
            return Ok(json!({"answered":true}));
        }
        let expired = "This question is no longer waiting for an answer.";
        let request = control["request"].as_str().ok_or(expired)?;
        if self.stream.waiting.as_deref() != Some(request) {
            return Err(expired.into());
        }
        let Some(Panel::Ask(ask)) = &mut self.panel else { return Err(expired.into()) };
        let result = ask.files(client, control)?;
        if let Some(receipt) = receipt {
            self.window_sessions.answered.insert(client, receipt);
            self.limit_turn(client);
            self.panel = None;
            self.stream.resolve();
        }
        Ok(result)
    }

    fn control_action(&mut self, request: Request, control: &Value) -> Result<Action, String> {
        let client = request.client;
        let text = control["text"].as_str().unwrap_or_default();
        if control["method"] == "command" {
            self.check_handoff_input(text, true)?;
            if let Some(rest) = text.trim().strip_prefix("/move")
                && (rest.is_empty() || rest.starts_with(' '))
                && (self.stream.watcher(client).is_some_and(|watcher| watcher.thread_handoff)
                    || control.get("handoff").is_some()
                    || self.stream.read_only().is_some()
                    || self.stream.thread_limit().is_some())
            {
                self.check_window_mode(client)?;
                return self.window_move(client, rest.trim(), &control["handoff"]);
            }
        } else if let Some(error) = self.stream.read_only() {
            return Err(error);
        }
        if control["method"] != "command" || !text.starts_with("/worktree confirm ") && !text.starts_with("/worktree cancel ") {
            self.discard_worktree_removal(client);
        }
        match control["method"].as_str() {
            Some("workspace_paths") => self.workspace_paths(client, text),
            Some("workspace_files") => self.workspace_files(client, control),
            Some("previous") => self.previous_history(client, control),
            Some("question_upload" | "question_remove" | "question_answer") => self.question_files(client, control).map(Reply),
            Some("shell_preview" | "shell_run") => self.window_shell(client, control).map(Reply),
            Some("save_memory") => self.save_window_memory(client, control).map(Reply),
            Some("command") => self.window_command(request, text),
            Some("set_option") => {
                let option = control["option"].as_str().unwrap_or_default();
                if option == "mode" {
                    let revision = self.stream.mode_revision(client, self.window_sessions.mode_epoch);
                    if (revision.is_some() || control.get("expected").is_some() || control.get("modeRevision").is_some())
                        && (revision.is_none() || control["expected"] != self.window_mode() || control["modeRevision"].as_str() != revision.as_deref())
                    {
                        return Err("The session permissions changed. Choose the mode again.".into());
                    }
                }
                self.set_window_option(client, option, control["value"].as_str().unwrap_or_default())
            }
            Some("prompt_suggestion") => {
                self.check_window_mode(client)?;
                self.suggest_to_window(request);
                Ok(Action::Later)
            }
            Some("rewind") => {
                self.check_window_mode(client)?;
                self.ready_for_change()?;
                let nth = control["nth"].as_u64().and_then(|n| n.try_into().ok()).ok_or("Select a prompt to rewind.")?;
                // A server without `scope` refuses a request that only carries it, rather than rewind more than was asked.
                let scope = match (control["scope"].as_str(), control["files"].as_bool()) {
                    (Some("code"), _) => RewindScope::Code,
                    (Some("summary"), _) => RewindScope::Summarize,
                    (None, Some(true)) => RewindScope::Both,
                    (None, Some(false)) => RewindScope::Conversation,
                    _ => return Err("Specify whether to restore files.".into()),
                };
                if scope == RewindScope::Summarize {
                    self.ready_for_prompt()?;
                    // The Stop of an earlier turn must not end this request.
                    self.abort.store(false, Ordering::Relaxed);
                }
                let expected = control.get("expected").map(|text| text.as_str().map(String::from).ok_or("Expected prompt must be text.")).transpose()?;
                Ok(Worker(Work::Rewind { nth, scope, expected }))
            }
            // Ctrl+B and Ctrl+Enter of a terminal.
            Some("background") => {
                self.check_window_mode(client)?;
                if !self.move_to_background() {
                    return Err(format!("{NOTHING_TO_MOVE}."));
                }
                Ok(Reply(json!({"text":MOVING_TO_BACKGROUND})))
            }
            Some("send_now") => {
                self.check_window_mode(client)?;
                self.check_turn()?;
                if !text.trim().is_empty() {
                    self.mid_turn_message(client, "queue", text)?;
                    self.cancel_move_proposal();
                    self.save_history(text);
                }
                self.limit_turn(client);
                self.send_waiting_now();
                Ok(Reply(json!({"text":"Sent to the running turn."})))
            }
            Some("recall_follow_ups") => {
                self.check_window_mode(client)?;
                // Hold the worker lock while reading and removing: a tool may have consumed
                // the steering messages since the user pressed Option+Up.
                let mut steering = self.steering.lock().unwrap();
                let own = |input: &crate::agent::PendingInput| input.2 == Some(client) && input.1.is_empty();
                let mut draft = String::new();
                for input in steering.iter().chain(&self.queued_commands).filter(|input| own(input)) {
                    if !draft.is_empty() {
                        draft.push_str("\n\n");
                    }
                    draft.push_str(&input.0);
                }
                if draft.is_empty() {
                    return Ok(Reply(json!({})));
                }
                steering.retain(|input| !own(input));
                self.queued_commands.retain(|input| !own(input));
                Ok(Reply(json!({"draft":draft})))
            }
            Some(method @ ("steer" | "queue")) => {
                self.check_window_mode(client)?;
                // Old hosts ignore the extra flag and retain the device's default. Explicit
                // Steer and Queue keep their strict semantics, including a rejected late steer.
                let method = match control["followUp"].as_str() {
                    Some("default" | "alternate") => {
                        let queue = (self.settings.mid_turn == "queued") != (control["followUp"] == "alternate");
                        if queue || !self.queued_commands.is_empty() { "queue" } else { "steer" }
                    }
                    _ => method,
                };
                let reply = self.mid_turn_message(client, method, text)?;
                self.cancel_move_proposal();
                self.limit_turn(client);
                self.save_history(text);
                Ok(Reply(reply))
            }
            _ => Err("Unknown session control. Reconnect with a compatible Agent version.".into()),
        }
    }

    fn set_window_option(&self, client: u64, option: &str, value: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        if option == "mode" {
            if let Some(limit) = self.stream.mode_limit(client) {
                limit.check(value)?;
            }
        } else {
            self.check_window_mode(client)?;
        }
        let choices = self.window_options().into_iter().find(|row| row["id"] == option).ok_or("This option is not available.")?;
        if !choices["options"].as_array().into_iter().flatten().any(|item| item["value"] == value) {
            return Err("That value is not available for this option.".into());
        }
        let choice = match option {
            "model" => Choice::Model(value.into()),
            "effort" => Choice::Effort(value.into()),
            "speed" => Choice::Speed(value.into()),
            "cyber_access" => Choice::CyberAccess(value.into()),
            "mode" if value == "plan" => Choice::Plan,
            "mode" => Choice::Mode(Mode::parse(value).ok_or("Unknown permission mode.")?),
            _ => return Err("Unknown option.".into()),
        };
        Ok(Worker(Work::SetOption(choice, Box::new(self.settings.clone()))))
    }

    pub(super) fn window_option_changed(&mut self, choice: Choice) {
        if matches!(choice, Choice::Mode(_) | Choice::Plan) {
            self.window_sessions.clear_permissions();
        }
        match choice {
            Choice::Model(model) | Choice::SaveModel(model) => self.settings.model = model,
            Choice::Speed(speed) => self.settings.speed = speed,
            Choice::CyberAccess(program) => self.settings.cyber_access = program,
            Choice::EffortPanel { model, level, source, ultracode, save, .. } => {
                if let Some(id) = model {
                    self.settings.model = id;
                }
                if save {
                    self.base_effort = (level.clone(), source);
                    if !self.settings.default_thinking.is_empty() {
                        self.settings.default_thinking.clone_from(&level);
                    }
                }
                self.settings.thinking = level;
                self.effort_source = source;
                self.ultracode = ultracode;
            }
            Choice::Effort(level) => {
                self.settings.thinking = level;
                self.effort_source = "session only";
            }
            Choice::Mode(mode) => {
                self.settings.permission_mode = mode;
                self.dismiss_finished_plan();
            }
            Choice::Plan => {}
        }
        self.client.configure(&self.settings);
        self.refresh_controls(None);
    }

    /// Whether a turn runs that a message can join.
    fn check_turn(&self) -> Result<(), String> {
        if self.working.is_none() {
            return Err(TURN_ENDED.into());
        }
        // Agent's `afterRefusal` (ade/web/src/composer-send.ts) knows both texts.
        if !self.accepts_follow_ups {
            return Err("A command is running, not a turn. Send the message when it ends.".into());
        }
        Ok(())
    }

    fn mid_turn_message(&mut self, client: u64, method: &str, text: &str) -> Result<Value, String> {
        self.check_turn()?;
        check_message(text)?;
        if method == "queue" {
            self.queued_commands.push_back((text.to_string(), Vec::new(), Some(client)));
            return Ok(json!({"text":"Queued for the next turn."}));
        }
        if !self.queued_commands.is_empty() {
            return Err("A message is already waiting. Queue this one to keep them in order.".into());
        }
        self.steering.lock().unwrap().push((text.to_string(), Vec::new(), Some(client)));
        Ok(json!({"text":"Sent to the running turn."}))
    }

    /// Old event clients implicitly steer, queue or run local commands. New clients choose those operations
    /// explicitly, so a numbered prompt always gets either a turn start or a private rejection, never both.
    pub(super) fn window_prompt(&mut self, client: u64, id: Option<u64>, blocks: &Value) {
        if let Some(error) = self.stream.read_only() {
            if let Some(id) = id {
                self.stream.respond(Request { client, id }, Err(error));
            } else {
                self.push(Item::Error(error));
            }
            return;
        }
        let text = crate::acp::prompt_text(blocks);
        let images = crate::acp::image_blocks(blocks).map(crate::image::from_base64).collect::<Result<Vec<_>, _>>();
        let Some(id) = id else {
            match images {
                Ok(images) => self.submit_from_window(client, text, images),
                Err(error) => self.push(Item::Error(error)),
            }
            return;
        };
        let result = images.and_then(|images| {
            self.check_window_mode(client)?;
            self.ready_for_prompt()?;
            let display = prompt_display(blocks)?;
            if !display.text.trim().is_empty() || display.attachments.is_empty() {
                check_message(&display.text)?;
            }
            // Prompt context can start with a command. Only the user's explicit command control may
            // invoke the command parser. The attachment blocks never enter the terminal's editor.
            let before = self.entries.len();
            let scroll = self.scroll;
            // Only the visible user message can change styles, never an attached context block.
            self.stop_requested_modes(&display.text);
            let prompt = self.with_note(&display.text).map_or(text.clone(), |note| format!("{text}\n\n{note}"));
            let typed = display.text.clone();
            self.push(Item::User(typed.clone()));
            if !display.attachments.is_empty() {
                self.push(Item::Images(display.names().map(String::from).collect()));
            }
            self.prompted_by = Some(client);
            let display = (display.text != prompt || !display.attachments.is_empty()).then_some(display);
            self.start(Command::Prompt(prompt, images, display));
            self.prompted_by = None;
            self.scroll = scroll;
            if self.working.is_some() {
                self.limit_turn(client);
                self.save_history(&typed);
            } else {
                self.entries.truncate(before);
            }
            self.working.is_some().then_some(()).ok_or("The agent could not start a turn.".into())
        });
        if let Err(error) = result {
            self.stream.respond(Request { client, id }, Err(error));
        }
    }

    fn ready_for_change(&self) -> Result<(), String> {
        if self.working.is_some()
            || self.pending_control.is_some()
            || self.stream.waiting.is_some()
            || !self.queued_commands.is_empty()
            || !self.deferred_commands.is_empty()
            || !self.steering.lock().unwrap().is_empty()
            || !self.follow_ups.lock().unwrap().is_empty()
        {
            return Err("The session is busy. Wait for the turn to finish, steer it or queue your message.".into());
        }
        Ok(())
    }

    fn ready_for_prompt(&self) -> Result<(), String> {
        self.ready_for_change()?;
        if !self.catalog_ready || self.model().filter(usable).is_none() {
            return Err("No model is ready. Wait for the model list to load or choose an available model.".into());
        }
        Ok(())
    }

    fn submit_from_window(&mut self, client: u64, text: String, images: Vec<Value>) {
        let scroll = self.scroll;
        let pasted = std::mem::replace(&mut self.images, images);
        self.prompted_by = Some(client);
        self.submit(text, false);
        self.prompted_by = None;
        self.images = pasted;
        self.scroll = scroll;
    }
}

/// Keep names only, or the place in ADE's store. A window on another machine cannot use the originating computer's paths, and an
/// attachment URI may carry private query parameters. The provider still gets the original ACP blocks.
fn prompt_display(blocks: &Value) -> Result<PromptDisplay, String> {
    let mut parts = Vec::new();
    let mut attachments = Vec::new();
    for block in blocks.as_array().ok_or("Expected a list of prompt blocks.")? {
        match block["type"].as_str() {
            Some("text") => {
                let text = block["text"].as_str().ok_or("Invalid text attachment.")?;
                if block["_meta"]["adeContext"] != true {
                    parts.push(text);
                } else if !parts.is_empty() || !attachments.is_empty() {
                    return Err("Conversation context must precede the message.".into());
                }
            }
            Some(kind @ ("resource" | "resource_link" | "image")) => {
                let source = if kind == "resource" { &block["resource"] } else { block };
                if kind != "image" && source["uri"].as_str().is_none_or(|uri| uri.trim().is_empty()) {
                    return Err("Missing attachment URI.".into());
                }
                if kind == "resource" && !source["text"].is_string() {
                    return Err("Missing attachment text.".into());
                }
                let name = source["name"]
                    .as_str()
                    .or_else(|| source["uri"].as_str().filter(|uri| uri.starts_with("file://")))
                    .and_then(PromptDisplay::filename)
                    .unwrap_or_else(|| format!("{} {}", if kind == "image" { "Image" } else { "Attachment" }, attachments.len() + 1));
                attachments.push(source["uri"].as_str().and_then(PromptDisplay::stored).unwrap_or(name));
            }
            _ => return Err("Unsupported prompt block.".into()),
        }
    }
    Ok(PromptDisplay { text: parts.join("\n\n"), attachments })
}

fn choice(label: impl Into<String>, command: impl Into<String>) -> Value {
    json!({"label":label.into(), "command":command.into()})
}

fn panel(text: impl Into<String>, choices: Vec<Value>) -> Value {
    json!({"text":text.into(),"choices":choices})
}

const TURN_ENDED: &str = "The turn already ended. Send the message as a new prompt.";

fn check_message(text: &str) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Enter a message.".into());
    }
    if text.starts_with('!') || text.strip_prefix('/').and_then(|rest| rest.split(' ').next()).is_some_and(|name| !name.is_empty() && !name.contains('/')) {
        return Err("Use a session command for slash commands, or a terminal to run shell commands.".into());
    }
    Ok(())
}

fn select_option(id: &str, name: &str, category: &str, current: &str, options: Vec<Value>) -> Value {
    json!({"id": id, "name": name, "category": category, "type": "select", "currentValue": current, "options": options})
}

fn lines_text(lines: &[Line]) -> String {
    lines.iter().map(|row| text_in(row, 0, usize::MAX)).collect::<Vec<_>>().join("\n")
}
