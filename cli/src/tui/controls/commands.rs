use super::*;

/// Names a grant in a choice without repeating the call, which can hold private values. Never reads as a number.
fn grant_id(grant: &str) -> String {
    format!("call-{}", &crate::process::hash(grant)["sha256:".len()..][..16])
}

impl App {
    /// Only commands that explicitly produce window results run here. In particular a command that
    /// carries credentials can never fall through to a model prompt, terminal input or a session log.
    pub(super) fn window_command(&mut self, request: Request, text: &str) -> Result<Action, String> {
        let client = request.client;
        let command = text.trim().strip_prefix('/').ok_or("Enter a slash command. /help lists available commands.")?;
        let (name, args) = command.split_once(' ').map_or((command, ""), |(name, args)| (name, args.trim()));
        if name == "permissions" {
            return self.window_permissions(client, args);
        }
        self.check_window_mode(client)?;
        match name {
            "help" => Ok(Reply(json!({"text":self.command_help()}))),
            "status" => Ok(Reply(json!({"text": lines_text(&self.status_rows())}))),
            "hooks" => Ok(Reply(json!({"text": privacy::masked(&self.hooks_report())}))),
            "vim" => self.run_mid_turn_command(client, text),
            "sandbox" => self.window_sandbox(client, args),
            "agents" => self.window_agents(client, args).map(Reply),
            "hotkeys" => Ok(Reply(json!({"text": lines_text(&hotkeys_lines(&self.keymap))}))),
            "session" => {
                let info = lines_text(&self.status_rows());
                Ok(Reply(json!({"text":format!("{info}\n{}",self.session_details())})))
            }
            "copy" => {
                let copy = self.answers().next().ok_or("No agent message to copy yet.")?;
                Ok(Reply(json!({"text":"Last agent message", "copy":copy})))
            }
            "copy-session-path" => {
                let path = self.session_path.as_ref().ok_or("This session is not saved, so there is no file to share.")?;
                Ok(Reply(json!({"text":path, "copy":path})))
            }
            "effort" | "thinking" if !args.is_empty() && args != "status" => self.window_effort(client, args),
            "model" if args == "--cycle" || args.starts_with("--pin ") || args.starts_with("--choose ") => self.window_models(client, args),
            "model" | "effort" | "thinking" => self.option_panel(client, name, args),
            "history" => self.window_history(client, args).map(Reply),
            "resume" if args.starts_with("--") => self.window_saved(client, args),
            "worktree" => self.window_worktree(client, args),
            "pwd" => Ok(Reply(json!({"text":privacy::masked(&self.cwd.display().to_string())}))),
            "release-notes" => Ok(Reply(json!({"text":release_notes()}))),
            "auto-review" => self.window_auto_review(client, args),
            "cd" => {
                self.ready_for_change()?;
                if args.is_empty() {
                    return Err("Usage: /cd <path>".into());
                }
                Ok(Worker(Work::Worktree(workspace::Operation::Cd(args.into()))))
            }
            "changes" | "context" | "workspace" | "rename-title" | "rename-title-ai" | "export" => {
                self.ready_for_change()?;
                let work = match name {
                    "changes" => Work::Changes(args.into()),
                    "context" => Work::Context { window: self.context_window(), last: self.last_usage },
                    "workspace" => Work::Workspace(args.into()),
                    "rename-title" if args.is_empty() => return Err("Usage: /rename-title <name>".into()),
                    "rename-title" => Work::Rename(Some(args.into())),
                    "rename-title-ai" => Work::Rename(None),
                    _ => {
                        let out = if args.is_empty() { format!("session-{}.jsonl", self.session_id) } else { args.into() };
                        Work::Export(crate::tools::hashline::resolve(&self.cwd, &out))
                    }
                };
                Ok(Worker(work))
            }
            "git" => {
                let (home, cwd, args, settings) = (self.home.clone(), self.cwd.clone(), args.to_string(), self.settings.clone());
                let trust = self.trust_for_run.as_ref() == Some(&crate::agent::prompt::trust_root(&cwd));
                Ok(Action::Background(Box::new(move || {
                    let fresh = crate::settings::load_in(&home, &cwd, trust)?;
                    git_panel(&cwd, &args, &[&settings, &fresh])
                })))
            }
            "usage" => Ok(self.window_usage()),
            "reload" => self.window_reload(client, args),
            "back" => {
                let parent = self.starter()?;
                if parent.session.is_empty() || !parent.session.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err("The parent has no usable session ID. Choose a running session with /attach.".into());
                }
                Ok(Reply(json!({"text":"Opening the session that started this one.","session":parent.session,"cwd":privacy::masked(&parent.cwd)})))
            }
            "clear" | "clone" | "import" | "move" => self.window_session_action(client, name, args),
            "btw" => self.window_side_question(client, args),
            "account" if args.starts_with("--") => {
                // Reading the accounts again is safe during a turn: each request picks its account anew.
                if args != "--sync" {
                    self.ready_for_change()?;
                }
                if self.stream.thread_limit().is_some() || self.stream.mode_limit(client).is_some_and(|limit| limit != Limit::FullAccess) {
                    return Err("Manage accounts on the trusted device.".into());
                }
                if args == "--refresh" {
                    let api = self.client.clone();
                    return Ok(Action::Background(Box::new(move || {
                        api.refresh_all_usage();
                        Ok(json!({"text":"Account usage refreshed."}))
                    })));
                }
                if args == "--sync" {
                    self.client.reload_device_accounts()?;
                    self.client.configure(&self.settings);
                    self.accounts_changed();
                } else {
                    let (direction, key) = args.split_once(' ').filter(|(direction, _)| matches!(*direction, "--up" | "--down")).ok_or("Select a priority direction.")?;
                    let (provider, name): (String, String) = serde_json::from_str(key).map_err(|_| "Select an account from /account.")?;
                    if !self.client.accounts().iter().any(|a| a.provider == provider && a.name == name) {
                        return Err("The selected account is no longer available.".into());
                    }
                    self.client.move_account(&provider, &name, direction == "--up").map_err(|_| "Could not move the account. Check the saved accounts on this device.")?;
                }
                self.account_panel("").map(Reply)
            }
            "account" => self.account_panel(args).map(Reply),
            "settings" if args.starts_with("--info ") => self.window_info(&args[7..]),
            "settings" | "config" => self.config_panel(args).map(Reply),
            "theme" => self.config_panel("show Theme").map(Reply),
            "plugins" => self.plugin_list(request, args),
            "mcp" => self.mcp_list(client, args).map(Reply),
            "skills" => self.skills_list(args).map(Reply),
            "todos" => self.todo_list(args).map(Reply),
            "tasks" => self.task_list(client, args),
            "workflows" => self.workflow_list(args),
            "memory" if matches!(args.split_whitespace().next(), None | Some("open" | "review" | "confirm")) => self.memory_list(client, args).map(Reply),
            "goal" if args.is_empty() => Ok(Reply(self.goal_panel())),
            "goal" if self.pending_control.is_none() && (matches!(args, "pause" | "done" | "stop" | "clear") || self.working.is_some() && self.accepts_follow_ups) => {
                // Only an explicit window command uses the clear alias. A terminal objective
                // named "clear" remains literal, including when saved and restored.
                let action = if args == "clear" { "stop" } else { args };
                let before = self.entries.len();
                self.goal_command(action);
                let answer = self.window_command_result(before)?;
                // The current turn will pursue a new or resumed objective after it finishes.
                // There is no second turn start to acknowledge here.
                if !matches!(action, "pause" | "done" | "stop") {
                    self.limit_turn(client);
                    self.save_history(text);
                }
                Ok(answer)
            }
            "plan" => self.window_plan(client, args),
            "trust" if !self.can_trust_extensions(client) => Err("Trust this project from an unmanaged terminal.".into()),
            "trust" => {
                self.ready_for_change()?;
                let root = crate::agent::prompt::trust_root(&self.cwd);
                if let Some(token) = args.strip_prefix("confirm ") {
                    if !matches!(self.confirmed(client,name,token)?,sessions::Pending::Trust(path) if path==root) {
                        return Err("The project changed. Review it again.".into());
                    }
                    return self.run_window_command(client, "/trust", false);
                }
                let title = format!("Trust {}? This loads its settings, skills, prompts and edit hooks.", root.display());
                Ok(Reply(self.confirmation(client, name, title, "Trust project", sessions::Pending::Trust(root))))
            }
            "handoff" => {
                if let Some(limit) = self.stream.mode_limit(client) {
                    limit.check(&self.base_mode())?;
                }
                self.run_window_command(client, text, true)
            }
            "init" | "code-review" | "eval-builder" | "goal" | "compact" => self.run_window_command(client, text, true),
            "fast" | "memory" | "code-mode" | "ponytail" | "caveman" | "context-window" | "skill-usage" | "reload-skills" | "untrust" | "rtk" => self.run_window_command(client, text, false),
            // A saved workflow with a reserved name must not dispatch the terminal's /quit, /detach, etc.
            command if command == "exit" || BUILTIN_COMMANDS.iter().any(|(name, _, _)| *name == command) => Err("Use an attached terminal for this operation. The session was left unchanged.".into()),
            command if command.strip_prefix("profile:").is_some_and(|profile| self.settings.skill_profiles.contains_key(profile)) => self.run_window_command(client, text, false),
            command if let Some((name, description)) = self.plugins.commands().into_iter().find(|(name, _)| name == command) => {
                privacy::plugin_input(&name, &description, args)?;
                // The worker is inside the provider stream. Keep this RPC private and independent of
                // steering. UsageFleet needs the account pinned by the worker, even during a turn.
                // A pending permission prompt needs the client's answer before another plugin RPC.
                if self.working.is_some() && self.accepts_follow_ups && self.stream.waiting.is_none() && self.pending_control.is_none() && name != "usagefleet" {
                    let plugins = self.plugins.clone();
                    let args = args.to_owned();
                    let context = Agent::plugin_context_for(&self.client, &self.settings.model, &self.cwd, &self.session_id);
                    let viewer = crate::plugins::Viewer::Window { client, request: request.id };
                    return Ok(Action::Background(Box::new(move || {
                        let outcome = plugins.command(&name, &args, &context, viewer).unwrap_or_else(|| Err(format!("No running plugin offers /{name}.")));
                        worker::plugin_reply(outcome)
                    })));
                }
                self.ready_for_change()?;
                Ok(Worker(Work::Plugin(name, args.to_string(), request)))
            }
            command
                if command.strip_prefix("skill:").is_some_and(|name| self.enabled_skills().any(|skill| skill.name == name))
                    || command.strip_prefix("prompt:").is_some_and(|name| self.templates.iter().any(|template| template.name == name))
                    || self.saved_workflows.iter().any(|workflow| workflow.meta.name == command) =>
            {
                self.run_window_command(client, text, true)
            }
            // Echo only a short command name. Arguments and opaque input must stay private.
            _ if name.len() <= 64 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':')) && privacy::masked(name) == name => {
                if let Some(profile) = name.strip_prefix("profile:").filter(|p| !p.is_empty()) {
                    return Err(format!("No skill profile {profile}. Add it to skill_profiles in ~/.agents/settings.json."));
                }
                Err(format!("Unknown command /{name}. /help lists them."))
            }
            _ => Err("Unknown command. /help lists available commands.".into()),
        }
    }

    fn window_permissions(&mut self, client: u64, args: &str) -> Result<Action, String> {
        if args.is_empty() {
            return self.option_panel(client, "permissions", "");
        }
        if let Some(id) = args.strip_prefix("revoke ") {
            let mut grants = self.grants.lock().unwrap();
            let grant = grants.list().into_iter().find(|grant| grant_id(grant) == id).ok_or("That approval is no longer active. Open /permissions again.")?;
            grants.remove(&grant);
            return Ok(Reply(json!({"text":"Approval removed. The agent asks before that call again."})));
        }
        if let Some((action @ ("confirm" | "cancel"), ticket)) = args.split_once(' ') {
            let sessions::Pending::Permissions { mode, plan } = self.confirmed(client, "permissions", ticket)? else {
                return Err("Review the permission mode again.".into());
            };
            if action == "cancel" {
                return Ok(Reply(json!({"text":"Permission mode unchanged."})));
            }
            if *self.permission_mode.lock().unwrap() != mode || *self.plan.lock().unwrap() != plan {
                return Err("The permission mode or plan changed. Review /permissions again.".into());
            }
            // Check both the current policy and the worker state again at the time of approval.
            return self.set_window_option(client, "mode", "full-access");
        }
        let value = match Mode::parse(args) {
            Some(mode) => mode.label().replace(' ', "-"),
            None if args == "plan" => "plan".into(),
            None => return Err(commands::unknown_mode(&privacy::masked(args))),
        };
        let change = self.set_window_option(client, "mode", &value)?;
        if value != "full-access" {
            return Ok(change);
        }
        let mode = *self.permission_mode.lock().unwrap();
        let plan = self.plan.lock().unwrap().clone();
        let title = "Allow full access for this session? The agent can run every tool without asking, including commands and file changes.".into();
        Ok(Reply(self.confirmation(client, "permissions", title, "Allow full access", sessions::Pending::Permissions { mode, plan })))
    }

    /// The denials the terminal lists, with a choice per grant. A choice names the call itself: another denial
    /// renumbers the list, and a click must not allow a different call than the one shown.
    fn window_auto_review(&mut self, client: u64, args: &str) -> Result<Action, String> {
        if self.auto_denials.is_empty() {
            return Ok(Reply(json!({"text":"The auto-mode reviewer has denied no calls in this session."})));
        }
        if args.is_empty() {
            let mut rows = Vec::new();
            for request in self.auto_denials.iter().rev() {
                let (call, id) = (privacy::masked(&request.brief()), grant_id(&request.grant));
                rows.push(choice(format!("Allow once · {}: {call}", request.kind.label()), format!("/auto-review {id} once")));
                rows.push(choice(format!("Allow for this session · {}: {call}", request.kind.label()), format!("/auto-review {id} session")));
            }
            return Ok(Reply(panel(format!("Denied by the auto-mode reviewer: {}", self.auto_denials.len()), rows)));
        }
        let (call, scope) = args.split_once(' ').map_or((args, ""), |(call, scope)| (call, scope.trim()));
        let count = self.auto_denials.len();
        let index = match call.parse::<usize>() {
            Ok(n) => count.checked_sub(n).filter(|index| *index < count),
            Err(_) => self.auto_denials.iter().position(|request| grant_id(&request.grant) == call),
        };
        let Some(index) = index.filter(|_| matches!(scope, "" | "once" | "session")) else {
            return Err(format!("Usage: /auto-review <1-{count}> [once|session]"));
        };
        // A denial comes in the middle of a turn, so the request to retry steers the running turn, as in the terminal.
        let steers = self.working.is_some() && self.accepts_follow_ups;
        if !steers {
            self.ready_for_prompt()?;
        }
        let before = self.entries.len();
        self.limit_turn(client);
        self.submit_from_window(client, format!("/auto-review {} {scope}", count - index), Vec::new());
        if steers {
            return Ok(Reply(json!({"text":"Allowed. The agent was asked to retry the call."})));
        }
        if self.working.is_none() {
            return self.window_command_result(before);
        }
        Ok(Reply(json!({"text":"Started a turn.", "started":true})))
    }

    fn window_effort(&self, client: u64, args: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        if !self.catalog_ready || self.model().filter(usable).is_none() {
            return Err("No choices are available yet. Wait for the model list to load or add an account.".into());
        }
        let efforts = self.efforts();
        let (level, save, ultracode) = match args.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["auto"] => {
                let (level, source) = self.automatic_effort();
                let level = Efforts::new(self.model().as_ref(), &level).current;
                return Ok(Worker(Work::SetOption(
                    Choice::EffortPanel { model: None, save_model: false, level: level.into(), source, ultracode: self.ultracode, save: false },
                    Box::new(self.settings.clone()),
                )));
            }
            ["--cycle"] if !efforts.levels.is_empty() => (step(&efforts.levels, &efforts.current, true), true, self.ultracode),
            [level] => (*level, false, self.ultracode),
            [level, scope @ ("save" | "session"), toggle @ ("on" | "off")] => (*level, *scope == "save", *toggle == "on"),
            _ => return Err("Choose an effort level or use /effort auto.".into()),
        };
        if !efforts.levels.contains(&level) {
            return Err(format!("Unknown thinking level {}. Levels: {}", privacy::masked(level), efforts.levels.join(", ")));
        }
        let save = save
            && level != "max"
            && (args != "--cycle" || self.settings.default_thinking.is_empty())
            && self.stream.thread_limit().is_none()
            && self.stream.mode_limit(client).is_none_or(|limit| limit == Limit::FullAccess);
        let source = if save { "saved setting" } else { "session only" };
        Ok(Worker(Work::SetOption(Choice::EffortPanel { model: None, save_model: false, level: level.into(), source, ultracode, save }, Box::new(self.settings.clone()))))
    }

    fn window_models(&mut self, client: u64, args: &str) -> Result<Action, String> {
        self.ready_for_change()?;
        let catalog = self.client.catalog();
        let models = matching_models(&catalog, &self.settings, Setting::Model, "", "").into_iter().flatten().filter(|model| usable(model)).collect::<Vec<_>>();
        let can_save = self.stream.thread_limit().is_none() && self.stream.mode_limit(client).is_none_or(|limit| limit == Limit::FullAccess);
        if args == "--cycle" {
            let mut ids = Vec::new();
            for key in &self.settings.pinned_models {
                if let Some(model) = models.iter().find(|m| model_key(m) == *key)
                    && !ids.contains(&model.id)
                {
                    ids.push(model.id.clone());
                }
            }
            if ids.is_empty() {
                return Ok(Reply(json!({"text":format!("{PIN_MODELS_HINT}.")})));
            }
            return self.set_window_option(client, "model", &step(&ids, &self.settings.model, true));
        }
        let (level, id) = if let Some(id) = args.strip_prefix("--pin ") {
            (None, id)
        } else {
            let (level, id) = args.strip_prefix("--choose ").and_then(|v| v.split_once(' ')).ok_or("Choose a model and effort.")?;
            (Some(level), id)
        };
        let model = models.into_iter().find(|m| self.catalog_ready && m.id == id).ok_or("The selected model is no longer available.")?;
        if let Some(level) = level {
            if !Efforts::new(Some(model), level).levels.contains(&level) {
                return Err("That effort is unavailable for the selected model.".into());
            }
            let save = can_save && level != "max" && self.settings.default_thinking.is_empty();
            let source = if save { "saved setting" } else { "session only" };
            return Ok(Worker(Work::SetOption(
                Choice::EffortPanel { model: Some(id.into()), save_model: can_save && self.settings.default_model.is_empty(), level: level.into(), source, ultracode: self.ultracode, save },
                Box::new(self.settings.clone()),
            )));
        }
        if !can_save {
            return Err("This session cannot edit pinned models.".into());
        }
        let key = model_key(model);
        let mut next = self.settings.clone();
        if let Some(at) = next.pinned_models.iter().position(|k| k == &key) {
            next.pinned_models.remove(at);
        } else {
            next.pinned_models.push(key);
        }
        settings::save_change(&self.home, &self.settings, &next)?;
        self.settings.pinned_models = next.pinned_models;
        self.option_panel(client, "model", "")
    }

    fn option_panel(&self, client: u64, name: &str, args: &str) -> Result<Action, String> {
        let (option, command) = match name {
            "permissions" => ("mode", "permissions"),
            "model" => ("model", "model set"),
            _ => ("effort", "effort"),
        };
        let option_row = self.window_options().into_iter().find(|row| row["id"] == option).ok_or("No choices are available yet. Wait for the model list to load or add an account.")?;
        let current = option_row["currentValue"].as_str().unwrap_or_default();
        let values = option_row["options"].as_array().expect("a select option");
        if option == "effort" && args == "status" {
            return Ok(Reply(json!({"text":format!("{current} ({})", self.effort_source)})));
        }
        if option == "model"
            && let Some(id) = args.strip_prefix("set ")
        {
            // The generic set_option and Option+Shift+P are session-local. A confirmed /model pick also
            // sets the next session's model, subject to the same limits as the effort picker.
            let mut action = self.set_window_option(client, option, id)?;
            if self.settings.default_model.is_empty()
                && self.stream.thread_limit().is_none()
                && self.stream.mode_limit(client).is_none_or(|limit| limit == Limit::FullAccess)
                && let Worker(Work::SetOption(choice, _)) = &mut action
            {
                *choice = Choice::SaveModel(id.into());
            }
            return Ok(action);
        }
        // Even a full model id is a search. Only an explicit /model set commits it.
        if !args.is_empty() && option != "model" {
            return self.set_window_option(client, option, args);
        }
        let choices = values
            .iter()
            .filter_map(|row| {
                let id = row["value"].as_str()?;
                if option == "mode" && self.stream.mode_limit(client).is_some_and(|limit| !limit.allows(id)) {
                    return None;
                }
                let mark = if id == current { "✓ " } else { "" };
                let detail = row["description"].as_str().map_or_else(String::new, |description| format!(" · {description}"));
                let label = format!("{mark}{}{detail}", row["name"].as_str().unwrap_or(id));
                if option == "model" && !args.is_empty() && list::search_rank(&format!("{id} {label}"), args).is_none() {
                    return None;
                }
                Some(choice(label, format!("/{command} {id}")))
            })
            .chain(
                (option == "mode")
                    .then(|| self.grants.lock().unwrap().list())
                    .into_iter()
                    .flatten()
                    .map(|grant| choice(format!("Remove session approval · {}", privacy::masked(&grant)), format!("/permissions revoke {}", grant_id(&grant)))),
            )
            .collect::<Vec<_>>();
        let text = if choices.is_empty() { "No matching models.".into() } else { format!("{}: {current}", option_row["name"].as_str().unwrap_or(name)) };
        let text = if option == "effort" { format!("{text} · Ultracode: {}", if self.ultracode { "on" } else { "off" }) } else { text };
        let mut reply = panel(text, choices);
        if option == "model" {
            let catalog = self.client.catalog();
            let options = matching_models(&catalog, &self.settings, Setting::Model, "", "")
                .into_iter()
                .flatten()
                .filter(|model| usable(model))
                .map(|model| {
                    let efforts = Efforts::new(Some(model), &self.settings.thinking);
                    json!({"id":model.id,"provider":model.provider,"levels":efforts.levels,"current":efforts.current,"pinned":self.settings.pinned_models.contains(&model_key(model))})
                })
                .collect::<Vec<_>>();
            reply["model_options"] = json!(options);
        }
        Ok(Reply(reply))
    }

    /// Reuse the terminal's parser for commands with no interactive terminal state. Their system
    /// messages are returned as text, expansions and model runs keep the normal turn stream.
    fn run_window_command(&mut self, client: u64, text: &str, model: bool) -> Result<Action, String> {
        if model {
            self.ready_for_prompt()?;
        } else {
            self.ready_for_change()?;
        }
        let before = self.entries.len();
        self.submit_from_window(client, text.trim().to_owned(), Vec::new());
        if self.working.is_some() {
            self.limit_turn(client);
            self.save_history(text);
            return Ok(Reply(json!({"text":"Started a turn.", "started":true})));
        }
        self.window_command_result(before)
    }

    /// A settings command the terminal also runs during a turn.
    fn run_mid_turn_command(&mut self, client: u64, text: &str) -> Result<Action, String> {
        if self.pending_control.is_some() {
            return Err("The session is busy. Try the command again in a moment.".into());
        }
        let before = self.entries.len();
        self.submit_from_window(client, text.trim().to_owned(), Vec::new());
        self.window_command_result(before)
    }

    /// The terminal's sandbox report, with a choice per mode. A window with a managed permission limit may read it only.
    fn window_sandbox(&mut self, client: u64, args: &str) -> Result<Action, String> {
        let limited = !self.can_trust_extensions(client);
        if !args.is_empty() {
            if limited {
                return Err("Change the sandbox from an unmanaged terminal.".into());
            }
            return self.run_mid_turn_command(client, &format!("/sandbox {args}"));
        }
        let config = &self.settings.sandbox;
        let text = privacy::masked(&crate::tools::sandbox::status_report(config, &self.cwd));
        let modes = crate::tools::sandbox::MODES.into_iter().filter(|mode| *mode != config.mode.label()).map(|mode| choice(format!("Set to {mode}"), format!("/sandbox {mode}")));
        let network = if config.network { choice("Block the network", "/sandbox network off") } else { choice("Allow the network", "/sandbox network on") };
        Ok(Reply(panel(text, if limited { Vec::new() } else { modes.chain([network]).collect() })))
    }

    pub(super) fn window_command_result(&self, before: usize) -> Result<Action, String> {
        let mut lines = Vec::new();
        for entry in self.entries.iter().skip(before) {
            match &entry.item {
                Item::Error(error) | Item::System { text: error, tone: Tone::Error, .. } => return Err(error.clone()),
                Item::System { text, .. } => lines.push(text.clone()),
                Item::Lines(rows) => lines.push(lines_text(rows)),
                _ => {}
            }
        }
        if lines.is_empty() {
            return Err("The operation could not be completed.".into());
        }
        Ok(Reply(json!({"text":lines.join("\n")})))
    }

    pub(super) fn dismiss_finished_plan(&mut self) {
        if matches!(self.panel, Some(Panel::Plan { .. } | Panel::PlanFresh { .. })) && !matches!(*self.plan.lock().unwrap(), Plan::Ready(_)) {
            self.panel = None;
        }
    }

    fn window_plan(&mut self, client: u64, args: &str) -> Result<Action, String> {
        let plan = self.plan.lock().unwrap().clone();
        if let Plan::Ready(text) = &plan
            && args.is_empty()
        {
            return Ok(Reply(panel(
                text,
                vec![
                    choice("Start fresh and implement", "/plan implement"),
                    choice("Implement in this session", "/plan implement-here"),
                    choice("Export to a file", "/plan export"),
                    choice("Keep planning", "/plan continue"),
                    choice("Exit plan mode", "/plan exit"),
                ],
            )));
        }
        if let Some(limit) = self.stream.mode_limit(client)
            && (matches!(args, "exit" | "implement" | "implement-here") || args.starts_with("export") || (args.is_empty() && plan == Plan::Drafting))
        {
            limit.check(&self.base_mode())?;
        }
        if args == "implement-here" {
            let Plan::Ready(text) = plan else { return Err("There is no finished plan yet.".into()) };
            self.ready_for_prompt()?;
            if !self.allow_plan_exit() {
                return Err("This session cannot leave plan mode.".into());
            }
            self.set_plan(Plan::Off);
            self.dismiss_finished_plan();
            self.submit_from_window(client, format!("Implement this plan:\n\n{text}"), Vec::new());
            if self.working.is_none() {
                self.set_plan(Plan::Ready(text));
                return Err("The agent could not start a turn.".into());
            }
            self.limit_turn(client);
            return Ok(Reply(json!({"text":"Implementing the plan in this session.","started":true})));
        }
        if args == "implement" || args == "continue" || args == "export" || args.starts_with("export ") {
            if !matches!(plan, Plan::Ready(_)) {
                return Err("There is no finished plan yet.".into());
            }
            if args == "implement" {
                self.ready_for_prompt()?;
                let open = self.panel.take();
                self.prompted_by = Some(client);
                self.start_fresh_plan();
                self.prompted_by = None;
                self.panel = open.filter(|panel| !matches!(panel, Panel::Plan { .. } | Panel::PlanFresh { .. }));
                if self.working.is_none() {
                    return Err("The agent could not start a turn.".into());
                }
                self.limit_turn(client);
                return Ok(Reply(json!({"text":"Implementing the plan in a fresh session.","started":true})));
            }
            if args == "continue" {
                self.ready_for_change()?;
                self.set_plan(Plan::Drafting);
                self.dismiss_finished_plan();
                return Ok(Reply(json!({"text":"Still planning. Say what to change."})));
            }
        }
        let run = !args.is_empty() && args != "exit" && args != "export" && !args.starts_with("export ");
        let result = self.run_window_command(client, &format!("/plan {args}"), run);
        self.dismiss_finished_plan();
        result
    }
}

/// Re-read the checkout list before a diff: a stale selection or an arbitrary path is never a read request.
/// The Read rules hold here as in the file preview: a diff shows the file's text.
fn git_panel(cwd: &Path, args: &str, settings: &[&Settings]) -> Result<Value, String> {
    let mut checkouts = git_sidebar::read_checkouts(cwd);
    let readable = |checkout: &Path, name: &str| settings.iter().all(|settings| files::allowed(settings, checkout, name));
    let safe = |name: &str| !name.contains(char::is_control) && privacy::masked(name) == name;
    if !args.is_empty() {
        let selected = args.strip_prefix("diff ").ok_or("Select a file from /git.")?;
        let (directory, path): (PathBuf, String) = serde_json::from_str(selected).map_err(|_| "Select a file from /git.")?;
        if !safe(&directory.to_string_lossy()) || !safe(&path) {
            return Err("This file name contains private information. Open it in your editor.".into());
        }
        let file =
            checkouts.iter().find(|checkout| checkout.path == directory).and_then(|checkout| checkout.files.iter().find(|file| file.path == path)).ok_or("That file is no longer listed in /git.")?;
        if !readable(&directory, &path) {
            return Err(files::DENIED.into());
        }
        let change = git_sidebar::file_diff(&directory, file);
        let text = if change.diff.is_empty() { format!("No text diff available for {}.", change.path) } else { privacy::masked(&change.diff) };
        return Ok(panel(text, vec![choice("Back to repositories", "/git")]));
    }
    for checkout in &mut checkouts {
        checkout.files.retain(|file| readable(&checkout.path, &file.path));
    }
    let mut lines = Vec::new();
    let mut choices = Vec::new();
    let mut groups = Vec::new();
    for checkout in checkouts {
        let kind = if checkout.linked { "worktree" } else { "repository" };
        let directory = checkout.path.to_string_lossy();
        let path = if safe(&directory) { &*directory } else { "[private path]" };
        let repo = privacy::masked(&checkout.repo);
        let branch = privacy::masked(&checkout.branch);
        let mut files = Vec::new();
        lines.push(format!("{repo} · {branch} · {kind}\n{path}"));
        if checkout.files.is_empty() {
            lines.push("  Clean".into());
        }
        for file in checkout.files {
            let counts = file.lines.map_or_else(String::new, |(add, remove)| format!("  +{add} −{remove}"));
            let name = if safe(&file.path) { &file.path } else { "[private path]" };
            lines.push(format!("  {}  {name}{counts}", file.status));
            let command = (path == directory && name == file.path).then(|| format!("/git diff {}", json!([checkout.path, file.path])));
            if let Some(command) = &command {
                choices.push(choice(format!("{repo} · {branch} · {name}"), command));
            }
            files.push(json!({"path":name,"status":file.status,"added":file.lines.map(|n| n.0),"removed":file.lines.map(|n| n.1),"command":command}));
        }
        groups.push(json!({"repo":repo,"branch":branch,"path":path,"linked":checkout.linked,"files":files}));
    }
    if lines.is_empty() {
        lines.push("No Git repositories found in this workspace.".into());
    }
    let mut result = panel(lines.join("\n"), choices);
    result["git"] = json!({"checkouts":groups});
    Ok(result)
}
