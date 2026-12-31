use super::*;

impl Agent {
    /// Runs the edit hooks for the files this prompt changed and returns their failures.
    /// The commands come from a repo file, so each one passes the same permission check as bash.
    pub(super) fn run_edit_hooks(&mut self, files: Vec<PathBuf>, emit: &mut dyn FnMut(Event)) -> Vec<String> {
        if files.is_empty() {
            return Vec::new();
        }
        let (hooks, mut failures, skipped) = edit_hooks::hooks(&files, &self.trusted_projects);
        for invalid_config in &failures {
            emit(Event::Notice(invalid_config.clone()));
        }
        if skipped > 0 {
            emit(Event::Notice(format!("[edit-hooks] {skipped} skipped: their project is not trusted, /trust in it runs them")));
        }
        for hook in hooks {
            if self.abort.load(Ordering::Relaxed) {
                break;
            }
            let input = json!({"command": hook.command, "timeout": 120_000});
            // The directory is part of what gets approved, so a grant does not also cover the command in cwd.
            let approved = json!({"command": format!("cd {} && {}", edit_hooks::shell_quote(&hook.dir.display().to_string()), hook.command), "timeout": 120_000});
            if let Some(refusal) = self.check_permission(None, "Bash", &approved, &[], emit) {
                emit(Event::Notice(format!("[edit-hooks] {} skipped: {refusal}", hook.label)));
                continue;
            }
            let (output, is_error) = tools::run("Bash", &input, &hook.dir, &mut self.anchors, &self.rtk, &self.abort);
            if is_error {
                failures.push(edit_hooks::failure(&hook.label, &output));
            }
            emit(Event::EditHook { label: hook.label, failure: is_error.then_some(output) });
        }
        failures
    }

    /// The refusal of the first before_tool hook that matches and fails. Fail closed: a hook that crashes or times out refuses.
    fn before_tool_refusal(&mut self, tool: &str, input: &Value, subjects: &[String]) -> Option<String> {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let cwd = crate::process::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        for hook in self.before_tool.clone() {
            if !permissions::rule_matches(&hook.matches, tool, subjects, &cwd, false) {
                continue;
            }
            // In the agent's folder, not the temp dir: there another user could plant a link under a name this predictable.
            let call = self.home.join(format!(".agents/before-tool-{}-{}.json", std::process::id(), CALLS.fetch_add(1, Ordering::Relaxed)));
            let refused = |reason: &str| Some(format!("Blocked by the before_tool hook \"{}\":\n{}", hook.command, reason.chars().take(4000).collect::<String>()));
            if hook.command.contains("{call}")
                && let Err(e) = crate::api::accounts::write_private(&call, &json!({"tool": tool, "input": input, "cwd": self.cwd}).to_string())
            {
                return refused(&e);
            }
            let command = hook.command.replace("{call}", &edit_hooks::shell_quote(&call.display().to_string()));
            // Straight to the Bash tool: through check_permission the hook would run itself.
            let (output, is_error) = tools::run("Bash", &json!({"command": command, "timeout": 10_000}), &self.cwd, &mut self.anchors, &self.rtk, &self.abort);
            let _ = std::fs::remove_file(&call);
            if is_error {
                return refused(&output);
            }
        }
        None
    }

    /// One tool call, from the model's reply or from a Code script: its events, the run, the LSP report after an edit.
    /// Returns the result's content, the text in it, and whether the call failed. `bad_input` is the error of an input that was not valid JSON.
    pub(super) fn run_call(&mut self, id: &str, name: &str, input: &Value, bad_input: Option<&str>, emit: &mut dyn FnMut(Event)) -> Result<(Value, String, bool), String> {
        let targets = edit_hooks::edited_files(name, input, &self.cwd, &self.anchors);
        let started = self.start_call(id, name, input, &targets, emit);
        let (mut output, is_error, extra_blocks) = if let Some(error) = bad_input {
            (format!("{error} The call did not run; send it again with valid JSON."), true, Vec::new())
        } else if let Some(error) = tools::undeclared_params(&self.tools, name, input) {
            (format!("{error} The call did not run; send it again with only the parameters its schema lists."), true, Vec::new())
        } else if let Some(path) = self.requested_image(name, input) {
            let (output, is_error, blocks) = match crate::image::block(&path) {
                Ok(block) => (format!("[{} is attached as an image.]", path.display()), false, vec![block]),
                Err(error) => (error, true, Vec::new()),
            };
            self.post_tool_hooks(&self.hook_config(), name, input, &output, is_error);
            (output, is_error, blocks)
        } else {
            let (output, is_error) = self.run_tool_with_checkpoint(id, name, input, &targets, emit)?;
            (output, is_error, std::mem::take(&mut self.result_blocks))
        };
        // A script parses what its calls return, so what their hooks say waits for the result of the script itself.
        if !self.in_script {
            output = self.with_hook_context(output);
        }
        if !is_error {
            for file in &targets {
                match self.lsp.after_edit(file, &self.cwd, &self.abort) {
                    Ok(Some(report)) => output = format!("{output}\n\n{report}"),
                    Ok(None) => {}
                    Err(notice) => emit(Event::Notice(notice)),
                }
            }
            self.edited.extend(targets);
        }
        let content = if extra_blocks.is_empty() {
            json!(output)
        } else {
            let mut blocks = vec![json!({"type": "text", "text": output})];
            blocks.extend(extra_blocks);
            json!(blocks)
        };
        // Video puts its transcript in text blocks between the frames; the UI and plugins read it too.
        let output = crate::acp::result_text(&content);
        self.end_call(id, name, started, &output, is_error, emit)?;
        Ok((content, output, is_error))
    }

    /// A call's row and its plugin event; returns when the call started.
    pub(super) fn start_call(&mut self, id: &str, name: &str, input: &Value, targets: &[PathBuf], emit: &mut dyn FnMut(Event)) -> Instant {
        self.anchors.wrote = None;
        let mut shown = input.clone();
        // Anchors mean nothing to the user, show the file they resolve to.
        if let Some(file) = targets.first() {
            shown["file_path"] = file.strip_prefix(&self.cwd).unwrap_or(file).display().to_string().into();
        }
        // Ctrl+B pressed as the call before this one ended was for that one.
        self.background_request.store(false, Ordering::Relaxed);
        emit(Event::ToolStart { id: id.into(), name: name.into(), input: shown });
        self.plugins.event(json!({"type": "tool_call", "name": name, "input": input, "context": self.plugin_context()}));
        Instant::now()
    }

    pub(super) fn end_call(&mut self, id: &str, name: &str, started: Instant, output: &str, is_error: bool, emit: &mut dyn FnMut(Event)) -> Result<(), String> {
        self.tool_calls += 1;
        // Includes the LSP check after an edit: the whole wait before the next tool.
        let mut timing = json!({"type": "tool_time", "timestamp": crate::process::now_ms(), "id": id, "name": name, "ms": started.elapsed().as_millis() as u64});
        let wrote = self.anchors.wrote.take().filter(|_| !is_error && matches!(name, "Write" | "Edit" | "ReplaceLines" | "InsertLines" | "NotebookEdit"));
        if let Some(mark) = &wrote {
            timing["wrote"] = mark.clone();
        }
        self.record(timing)?;
        // A script's Bash returns up to 64 MiB to the script; the row, Zed and plugins get the tail a direct call shows.
        let output = if self.in_script && name == "Bash" { tools::shown_tail(output.to_string()) } else { output.to_string() };
        self.plugins.event(json!({"type": "tool_result", "name": name, "output": output, "isError": is_error, "context": self.plugin_context()}));
        emit(Event::ToolEnd { id: id.into(), output, is_error, wrote });
        Ok(())
    }

    /// Runs one tool call after the permission check; agent-level tools are handled in `agent_tools`, file and shell tools in `tools`.
    pub(super) fn run_tool(&mut self, id: &str, name: &str, input: &Value, targets: &[PathBuf], emit: &mut dyn FnMut(Event)) -> (String, bool) {
        if let Some(reason) = self.stopped(name, input) {
            return (reason, true);
        }
        if let Some(read) = self.runs_as_read(name, input) {
            let (output, is_error) = self.run_tool(id, "Read", &read, &[], emit);
            return (format!("Ran as read, so these anchors are what edits use.\n{output}"), is_error);
        }
        let hooks = self.hook_config();
        if let Some(reason) = self.refusal(&hooks, id, name, input, targets, emit) {
            return (reason, true);
        }
        let sandbox = match self.sandbox_for(id, name, input, emit) {
            Ok(sandbox) => sandbox,
            Err(reason) => return (reason, true),
        };
        // After the permission check: starting a language server runs the repo's build scripts.
        // Files outside the project get no baseline, so after_edit skips them too: no server starts for /tmp or node_modules elsewhere.
        for file in targets.iter().filter(|file| file.starts_with(&self.cwd) || self.extra_dirs.iter().any(|dir| file.starts_with(dir))) {
            if let Err(notice) = self.lsp.before_edit(file, &self.abort) {
                emit(Event::Notice(notice));
            }
        }
        // Here and not in `start_with_sandbox`: that one holds the terminals lock, which every frame of the TUI takes.
        #[cfg(unix)]
        if name == "Bash"
            && let Err(reason) = tools::shell_snapshot::wait(&self.abort)
        {
            return (reason, true);
        }
        let result = match name {
            "Todo" => self.todo(input),
            "EnterPlanMode" => self.enter_plan(emit),
            "ExitPlanMode" => self.complete_plan(input),
            "Skill" => self.skill(input),
            "EnterWorktree" => self.enter_worktree(input, emit),
            "ExitWorktree" => self.exit_worktree(input, emit),
            "Goal" => self.goal_tool(input, emit),
            "Bash" if input["run_in_background"] == true => {
                // A script's call ids are its own, not the API's, so its terminals report as text.
                let call = (!self.in_script && self.client.async_tools(&self.model)).then_some(id);
                self.terminals.lock().unwrap().start_with_sandbox(input, &self.cwd, call, &self.follow_ups, Some((&sandbox, &self.home)))
            }
            "TaskOutput" => self.task_output(input),
            "TaskStop" => self.task_stop(input),
            "SendMessage" => self.send_message(input, emit),
            "ListAgents" => self.list_agents(),
            "StartSession" => self.start_session(input),
            "delegate_task" => self.launch_session(input, true),
            "Agent" => self.subagent(id, input, emit),
            "Workflow" => self.workflow(id, input),
            "Code" => self.code(id, input, emit),
            "WaitForAgents" => self.bg_wait(input),
            "CronCreate" if self.interactive => tools::cron::create(&self.crons, input, &self.follow_ups),
            "ScheduleWakeup" if self.interactive => tools::cron::wakeup(&self.crons, input, &self.follow_ups),
            "CronCreate" | "ScheduleWakeup" => Err("Scheduling needs the interactive UI; this process ends with its prompt.".into()),
            "CronDelete" => self.crons.lock().unwrap().delete(input),
            "CronList" => Ok(self.crons.lock().unwrap().list()),
            "RequestHandoff" if self.interactive && self.session.path.is_some() && self.started_by.is_none() && !self.in_script && input.as_object().is_some_and(|fields| fields.is_empty()) => {
                emit(Event::RequestHandoff);
                Ok("A move was suggested. Only the user in a supported window can choose and confirm a destination. Finish your reply without assuming a move.".into())
            }
            "RequestHandoff" => Err("RequestHandoff takes no arguments and requires a saved interactive conversation.".into()),
            "PushNotification" => self.push_notification(input, emit),
            "WebSearch" => self.search_web(id, input, emit),
            "WebFetch" | "GetSearchContent" => self.web.run(name, input),
            "LSP" => self.lsp.query(input, &self.cwd, &self.abort),
            "AskUserQuestion" => self.ask_user(input, emit),
            "Video" => self.video(id, input, emit),
            "ImageGenerate" => self.generate_image(input),
            "Page" => self.page(id, input, emit),
            // A private session has no id a widget could link to, and leaves nothing behind.
            "WidgetSet" | "WidgetList" | "WidgetDelete" => tools::widgets::run(name, input, &self.home, self.session.path.is_some().then_some(self.session.id.as_str())),
            _ => {
                let plan = *self.plan.lock().unwrap() != Plan::Off;
                let (output, is_error) = self
                    .plugins
                    .tool(name, input, &self.plugin_context(), &self.abort)
                    .or_else(|| self.mcp.tool_with_progress(name, input, plan, &self.abort, &mut |text| emit(Event::ToolProgress { id: id.into(), text })))
                    .unwrap_or_else(|| self.run_file_tool(id, name, input, &sandbox, emit));
                if is_error { Err(output) } else { Ok(output) }
            }
        };
        let (output, is_error) = match result {
            Ok(text) => (text, false),
            Err(text) => (text, true),
        };
        // These two moved the session: the hooks of its new directory run, and only if that one is trusted.
        let hooks = if matches!(name, "EnterWorktree" | "ExitWorktree") { self.hook_config() } else { hooks };
        self.post_tool_hooks(&hooks, name, input, &output, is_error);
        (output, is_error)
    }

    /// The Read input that runs in place of a Bash call which only prints files; None when the call goes on as it is.
    pub(super) fn runs_as_read(&self, name: &str, input: &Value) -> Option<Value> {
        let replaced = name == "Bash"
            && crate::process::Shell::active() == crate::process::Shell::Bash
            && !self.in_script
            // Read runs outside the sandbox, so it would open a path that asks.
            && !(self.sandbox.enabled() && !self.sandbox.ask.is_empty());
        if replaced { guard::file_read(input["command"].as_str().unwrap_or_default()) } else { None }
    }

    /// Runs the PostToolUse hooks of a call that ran, failed or not; what they say to the model waits in `hook_context`.
    pub(super) fn post_tool_hooks(&mut self, hooks: &hooks::HookConfig, name: &str, input: &Value, output: &str, is_error: bool) {
        // Esc during a call cancels its hooks too, as in Claude Code.
        if !hooks.has_active("PostToolUse") || self.abort.load(Ordering::Relaxed) || crate::process::exiting() {
            return;
        }
        let payload = json!({
            "session_id": self.session.id,
            "transcript_path": self.session.display_path(),
            "tool_name": name,
            "tool_input": input,
            "tool_response": { "output": output, "is_error": is_error },
        });
        self.hook_context.extend(hooks.run("PostToolUse", Some(name), &payload, &self.cwd).additional_context);
    }

    /// `output` with what the hooks said since the last result.
    pub(super) fn with_hook_context(&mut self, output: String) -> String {
        if self.hook_context.is_empty() {
            return output;
        }
        let context = std::mem::take(&mut self.hook_context).join("\n");
        // A script's calls can add up to thousands of notes.
        format!("{output}\n\n{}", tools::truncate_head(context, "hooks"))
    }

    /// Why the turn's state keeps a call from running: the user stopped the turn, or plan mode blocks the call.
    pub(super) fn stopped(&self, name: &str, input: &Value) -> Option<String> {
        if self.abort.load(Ordering::Relaxed) || crate::process::exiting() {
            return Some(ABORTED.into());
        }
        if *self.plan.lock().unwrap() == Plan::Off || self.mcp.client_reads(name) { None } else { plan::blocked(name, input) }
    }

    /// Why a call `stopped` let through may not run: a Bash guard or the permission check.
    pub(super) fn refusal(&mut self, hooks: &hooks::HookConfig, id: &str, name: &str, input: &Value, targets: &[PathBuf], emit: &mut dyn FnMut(Event)) -> Option<String> {
        if name == "Bash" {
            let command = input["command"].as_str().unwrap_or_default();
            // Only a script gets here with a plain `cat`: it parses what `cat` prints (`JSON.parse`), so there it stays a command.
            // The Read it stands for is still checked: a deny rule on the file holds.
            if let Some(read) = guard::file_read(command)
                && let Some(reason) = self.check_permission(Some(id), "Read", &read, &[], emit)
            {
                return Some(reason);
            }
            if let Some(reason) = guard::bash(command, &self.cwd).or_else(|| conflicts::commit_blocked(command, &self.cwd)) {
                return Some(reason);
            }
        }
        // Before the hooks: one that allows the call skips `check_permission`, and must not lift this limit.
        if let Some(reason) = self.limited(name) {
            return Some(reason);
        }
        let mut allowed = false;
        if hooks.has_active("PreToolUse") {
            let payload = json!({
                "session_id": self.session.id,
                "transcript_path": self.session.display_path(),
                "tool_name": name,
                "tool_input": input,
            });
            let outcome = hooks.run("PreToolUse", Some(name), &payload, &self.cwd);
            if let Some(reason) = outcome.blocked {
                return Some(reason);
            }
            allowed = outcome.allow;
        }
        if !allowed && let Some(reason) = self.check_permission(Some(id), name, input, targets, emit) {
            return Some(reason);
        }
        if matches!(name, "Write" | "Edit" | "ReplaceLines" | "InsertLines") {
            let rules = targets.iter().map(|path| self.nested_rules(path)).filter(|s| !s.is_empty()).collect::<Vec<_>>();
            if rules.is_empty() && targets.iter().any(|file| self.instructions.lock().unwrap().awaiting_delivery(file)) {
                return Some("No files changed. Review the instructions from the earlier call in this response before retrying.".into());
            }
            if !rules.is_empty() {
                return Some(format!("No files changed. Apply these newly loaded instructions and retry the edit.\n{}", rules.join("\n")));
            }
        }
        None
    }

    fn nested_rules(&mut self, path: &Path) -> String {
        prompt::nested_with_sources(&self.cwd, &self.extra_dirs, path, &mut self.nested_instructions, self.context_source, &mut self.instructions.lock().unwrap())
    }

    /// The sandbox a Bash call runs in, open to the `ask` paths it names once the user allows each; otherwise the refusal.
    fn sandbox_for(&mut self, id: &str, name: &str, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<tools::sandbox::Config, String> {
        let mut sandbox = self.sandbox.clone();
        if name != "Bash" || sandbox.ask.is_empty() || !tools::sandbox::is_active(&sandbox) {
            return Ok(sandbox);
        }
        let command = input["command"].as_str().unwrap_or_default();
        for path in tools::sandbox::asked(&sandbox, command, &self.cwd) {
            let request = permissions::path_request(&path, command);
            let granted = self.grants.lock().unwrap().allows(&request);
            if !granted && let Some(reason) = self.ask_permission(Some(id), request, emit) {
                return Err(reason);
            }
            sandbox.ask.retain(|asks| *asks != path);
        }
        Ok(sandbox)
    }

    fn run_file_tool(&mut self, id: &str, name: &str, input: &Value, sandbox: &tools::sandbox::Config, emit: &mut dyn FnMut(Event)) -> (String, bool) {
        let mut read = Vec::new();
        let (mut output, is_error) = match &self.editor_terminal {
            _ if name == "Read" => match tools::read_files(input, &self.cwd, &mut self.anchors, &mut read) {
                Ok(body) => (body, false),
                Err(error) => (error, true),
            },
            // The editor runs its terminal outside the sandbox.
            Some(terminal) if name == "Bash" && !sandbox.enabled() => tools::bash_in_terminal(terminal.as_ref(), id, input, &self.cwd, &self.rtk, &self.abort),
            _ if name == "Bash" => {
                let mut progress = |text| emit(Event::ToolProgress { id: id.into(), text });
                tools::bash_foreground(input, &self.cwd, &self.rtk, &self.abort, &self.background_request, &self.terminals, &self.follow_ups, Some((sandbox, &self.home)), &mut progress)
            }
            _ => tools::run(name, input, &self.cwd, &mut self.anchors, &self.rtk, &self.abort),
        };
        if name == "Bash"
            && let Some(hint) = conflicts::hint(input["command"].as_str().unwrap_or_default(), &self.cwd)
        {
            output = format!("{output}\n\n{hint}");
        }
        if name == "Read" && !is_error {
            for path in read {
                self.record_skill_read(&path);
                let nested = self.nested_rules(&path);
                if !nested.is_empty() {
                    output = format!("{output}\n\n{nested}");
                }
            }
        }
        (output, is_error)
    }

    /// The image file a single-path `Read` names; it goes to the model as an image block, not as anchored text.
    pub(super) fn requested_image(&self, name: &str, input: &Value) -> Option<PathBuf> {
        if name != "Read" {
            return None;
        }
        let path = tools::hashline::resolve(&self.cwd, input["file_path"].as_str()?);
        crate::image::media_type(&path).map(|_| path)
    }

    /// A read SKILL.md counts as the agent using that skill.
    pub(super) fn record_skill_read(&self, path: &Path) {
        if path.file_name().is_none_or(|name| name != "SKILL.md") {
            return;
        }
        let mut trace = self.instructions.lock().unwrap();
        if !trace.nested.iter().any(|r| r.path == path && r.status == prompt::SourceStatus::Manual) {
            trace.nested.push(prompt::Source { path: path.into(), parent: None, depth: 0, status: prompt::SourceStatus::Manual });
        }
        drop(trace);
        let Some(skill) = prompt::parse_skill(path) else { return };
        // Usage stats must not fail the read that triggered them.
        let _ = skill_usage::record(&self.agent_dir, &skill.name, skill_usage::By::Agent, &self.cwd);
    }

    /// Why a thread moved here with limits may not use `tool`.
    fn limited(&self, tool: &str) -> Option<String> {
        let refused = matches!(tool, "StartSession" | "delegate_task" | "Agent" | "SendMessage" | "ListAgents" | "TaskStop" | "Workflow" | "EnterWorktree" | "ExitWorktree")
            && self.session.path.as_deref().is_some_and(|path| crate::move_thread::constrained(path).unwrap_or(true));
        refused.then(|| "A limited thread cannot delegate, use host links or manage other sessions. Its owner can review /move normal in a trusted window.".into())
    }

    /// None when the call may run; otherwise the tool result that explains the refusal.
    pub(super) fn check_permission(&mut self, call: Option<&str>, tool: &str, input: &Value, edited_files: &[PathBuf], emit: &mut dyn FnMut(Event)) -> Option<String> {
        if let Some(reason) = self.limited(tool) {
            return Some(reason);
        }
        // A script file is checked as the text it holds now, like an inline script: a path alone would show no code and cover every later content.
        let resolved;
        let input = match input["scriptPath"].as_str() {
            Some(path) if tool == "Workflow" => {
                let path = tools::hashline::resolve(&self.cwd, path);
                let script = match std::fs::read_to_string(&path) {
                    Ok(script) => script,
                    Err(e) => return Some(format!("Cannot read {}: {e}", path.display())),
                };
                let mut with_script = input.clone();
                with_script.as_object_mut()?.remove("scriptPath");
                with_script["script"] = json!(script);
                resolved = with_script;
                &resolved
            }
            _ => input,
        };
        // A saved workflow is granted by its file, so a project workflow that later shadows the same name asks again.
        let saved_file: Vec<PathBuf> = match (tool, input["name"].as_str()) {
            ("Workflow", Some(name)) => self.saved_workflow(name.trim_start_matches('/')).and_then(|saved| saved.path).into_iter().collect(),
            _ => Vec::new(),
        };
        let files = if tool == "Workflow" { &saved_file } else { edited_files };
        // Above request_for: a deny rule also covers Read, which never asks.
        let subjects = permissions::subjects(tool, input, files, &self.cwd);
        let rule_tool = if tool == "Bash" { crate::process::Shell::active().tool() } else { tool };
        let verdict = permissions::verdict(&self.permission_rules, rule_tool, &subjects, &self.cwd);
        let verdict = verdict.or_else(|| {
            (self.memory_mode && matches!(tool, "Write" | "Edit" | "ReplaceLines" | "InsertLines") && memory::Directories::new(&self.home, &self.cwd).allows(files, self.context_source))
                .then_some(Verdict::Allow)
        });
        // When an OS sandbox is active, Ask mode stops prompting for shell commands that run inside it
        // (explicit deny/ask rules in settings.json still take precedence).
        let verdict = verdict.or_else(|| (tool == "Bash" && tools::sandbox::is_active(&self.sandbox)).then_some(Verdict::Allow));
        // A deny rule refuses the call without running the user's hooks.
        let hook_refusal = if matches!(verdict, Some(Verdict::Deny(_))) { None } else { self.before_tool_refusal(rule_tool, input, &subjects) };
        let decided = permissions::decide(permissions::Call {
            tool,
            input,
            files,
            verdict,
            hook_refusal,
            // Read after the hooks run; acp.rs relies on that order.
            mode: *self.permission_mode.lock().unwrap(),
            grants: &self.grants.lock().unwrap(),
            cwd: &self.cwd,
            extra_dirs: &self.extra_dirs,
            user_requests: &self.user_requests,
            follow_up: self.follow_up.as_deref(),
            script_reviewed: self.script_reviewed,
        });
        let request = match decided {
            Step::Allow => {
                if let Some(request) = permissions::request_for(tool, input, files) {
                    self.grants.lock().unwrap().spend_once(&request);
                }
                return None;
            }
            Step::Deny(reason) => return Some(reason),
            Step::Review(request, prompt) => return self.review(&request, prompt, emit),
            Step::AskUser(request) => request,
        };
        self.ask_permission(call, request, emit)
    }

    /// A user's "No" also stops the turn, like Esc; a "No" that says what to do instead keeps it going.
    fn ask_permission(&mut self, call: Option<&str>, request: Request, emit: &mut dyn FnMut(Event)) -> Option<String> {
        let (reply, answer) = mpsc::channel();
        let asked = Instant::now();
        emit(Event::Permission { call: call.map(String::from), request: request.clone(), reply });
        self.report_wait("approve a tool call", &request.brief(), emit);
        let decision = answer.recv().unwrap_or(Decision::Deny);
        self.waited_on_user += asked.elapsed();
        match decision {
            Decision::Allow => None,
            Decision::AllowAlways => {
                self.grants.lock().unwrap().add(&request);
                None
            }
            Decision::Deny => {
                self.abort.store(true, Ordering::Relaxed);
                Some("The user denied this tool call.".into())
            }
            Decision::Redirect(result) => Some(result),
        }
    }

    /// Auto mode: a small model allows or denies the call; a failed review or a call too long to show whole denies it.
    pub(super) fn review(&mut self, request: &Request, prompt: Option<String>, emit: &mut dyn FnMut(Event)) -> Option<String> {
        let (allowed, reason) = match prompt {
            Some(prompt) => self.ask_reviewer(&prompt),
            None => (false, permissions::too_long_reason()),
        };
        emit(Event::Reviewed { allowed, reason: reason.clone(), request: request.clone() });
        let entry = json!({"type": "review", "kind": request.kind.label(), "detail": request.brief(), "allowed": allowed, "reason": reason});
        if let Err(error) = self.session.append(&entry) {
            return Some(format!("Denied: the review could not be saved: {error}."));
        }
        if allowed { None } else { Some(format!("Denied by the auto-mode reviewer: {reason}. Try another way or ask the user.")) }
    }

    fn ask_reviewer(&mut self, prompt: &str) -> (bool, String) {
        match self.client.send_quiet(&permissions::review_request(&self.reviewer_model, prompt), &self.abort) {
            Ok(reply) => {
                self.usage.add(reply.usage);
                if let Err(error) = self.session.append(&usage::reply_entry(&reply, now_ms())) {
                    return (false, format!("the review could not be saved: {error}"));
                }
                permissions::parse_review(&text_of(&reply.message))
            }
            Err(error) => (false, format!("review failed: {error}")),
        }
    }
}
