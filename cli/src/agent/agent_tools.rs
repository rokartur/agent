use super::*;

fn waits_only() -> String {
    crate::process::Shell::active()
        .named("WaitForAgents waits for subagents only. A background Bash task (bt-N) reports its exit as a message: keep working or end the turn, or wait with TaskOutput and `block`.")
}

impl Agent {
    pub(super) fn todo(&mut self, input: &Value) -> Result<String, String> {
        let (text, changed) = self.todos.lock().unwrap().apply(input)?;
        if changed {
            self.session.append(&self.todos.lock().unwrap().entry())?;
        }
        Ok(text)
    }

    pub(super) fn task_output(&self, input: &Value) -> Result<String, String> {
        if input["block"] == true
            && let Some(id) = input["task_id"].as_str()
        {
            // The UI reads the terminals while this waits, so the lock is released first.
            let terminal = self.terminals.lock().unwrap().find(id)?;
            bg::wait_for_exit(&terminal, bg::block_timeout(input), &self.abort)?;
            let status = self.terminals.lock().unwrap().status_of(input, &self.follow_ups)?;
            let running = terminal.status() == bg::Status::Running;
            return Ok(if running { format!("{status}\n\nStill running: call TaskOutput with `block` again to keep waiting.") } else { status });
        }
        self.terminals.lock().unwrap().status_of(input, &self.follow_ups)
    }

    /// The async-tools wait call, answered in the wording Anthropic recommends. It holds only when it is the reply's
    /// one call: one message answers every call, so holding would delay the other results.
    /// A held wait that times out also returns a progress update for each call whose terminal wrote output since.
    pub(super) fn answer_wait(&mut self, id: &str, input: &Value, alone: bool, emit: &mut dyn FnMut(Event)) -> Result<Vec<Value>, String> {
        let started = self.start_call(id, "wait", input, &[], emit);
        let limit = Duration::from_secs(input["timeout_seconds"].as_u64().unwrap_or(u64::MAX)).min(bg::BLOCK_AT_MOST);
        let running = || self.has_background_work() || self.terminals.lock().unwrap().running() > 0;
        let typed = || !self.steering.lock().unwrap().is_empty();
        let arrived = || self.search_ready() || !self.follow_ups.lock().unwrap().is_empty();
        let mut aborted = false;
        while alone && started.elapsed() < limit && running() && !typed() && !arrived() {
            if self.abort.load(Ordering::Relaxed) {
                aborted = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut progress = Vec::new();
        if alone && !aborted && !arrived() && !typed() {
            let terminals = self.terminals.lock().unwrap().list.clone();
            for terminal in terminals.iter().filter(|terminal| terminal.status() == bg::Status::Running) {
                if let (Some(call), Some(output)) = (&terminal.call, terminal.new_output()) {
                    let text = format!("{} is still running. Its output since the last report:\n\n{output}", terminal.id);
                    progress.push(json!({"type": "tool_result", "tool_use_id": call, "content": text, "status": "running"}));
                }
            }
        }
        let mut text = if aborted {
            ABORTED.to_string()
        } else if arrived() || !progress.is_empty() {
            "A result arrived.".to_string()
        } else if !running() {
            "No call is running.".to_string()
        } else {
            format!("No news. The wait ended after {} seconds.", started.elapsed().as_secs())
        };
        if !aborted && typed() && running() {
            text.push_str(" If a message from the user follows that you have not answered and it needs a tool call, make that call now. Otherwise write your reply in a response with no call, even if you can only say that the work is still running. Do not call wait in that response.");
        }
        self.end_call(id, "wait", started, &text, aborted, emit)?;
        progress.insert(0, json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": aborted}));
        Ok(progress)
    }

    /// TaskStop: `sa-N` stops a subagent, `wf-N` a workflow, `bt-N` a background terminal, anything else a session this one started.
    pub(super) fn task_stop(&self, input: &Value) -> Result<String, String> {
        let id = input["task_id"].as_str().filter(|id| !id.is_empty()).ok_or("TaskStop needs `task_id`.")?;
        if id.starts_with("wf-") {
            let run = self.workflows.lock().unwrap().iter().find(|run| run.id == id).cloned().ok_or_else(|| format!("No workflow {id}."))?;
            if !run.is_running() && run.live_agents() == 0 {
                return Ok(format!("{} ({}) was already {}.", run.id, run.name, run.status()));
            }
            run.stop();
            if !self.ended(|| !run.is_running() && run.live_agents() == 0) {
                return Ok(format!("{} ({}) did not end {}; its agents still running: {}.", run.id, run.name, bg::still_running(&self.abort), run.live_agents()));
            }
            if run.status() != "stopped" {
                return Ok(format!("{} ({}) ended on its own before the stop landed: {}. Its result arrives as a message.", run.id, run.name, run.status()));
            }
            self.withdraw_report(&run.id);
            return Ok(format!("Stopped {} ({}) and its agents: {}. Relaunch with resumeFromRunId {} to reuse its finished agents.", run.id, run.name, run.summary(), run.run_id));
        }
        if id.starts_with("sa-") {
            let run = self.subagents.lock().unwrap().named(id).ok_or_else(|| format!("No subagent {id}."))?;
            if !run.is_running() {
                return Ok(format!("{} ({}) was already {}.", run.id, run.label, run.status()));
            }
            run.stop();
            if !self.ended(|| !run.is_running()) {
                return Ok(format!("{} ({}) did not exit {}.", run.id, run.label, bg::still_running(&self.abort)));
            }
            if run.status() != "stopped" {
                return Ok(format!("{} ({}) ended on its own before the stop landed: {}. Its result arrives as a message.", run.id, run.label, run.status()));
            }
            self.withdraw_report(&run.id);
            let resume = if run.can_resume() { " SendMessage resumes it with its whole conversation." } else { "" };
            return Ok(format!("Stopped {}.{resume}", run.summary()));
        }
        if id.starts_with("bt-") {
            // Stopping can take seconds, so the terminals lock is released before the kill.
            let terminal = self.terminals.lock().unwrap().find(id)?;
            return Ok(bg::kill(&[terminal], &self.follow_ups, &self.abort));
        }
        self.stop_session(id)
    }

    /// Waits for what a stop asked for; false when `gone` stays false for `STOP_TIMEOUT` or Esc ends the wait.
    fn ended(&self, gone: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + bg::STOP_TIMEOUT;
        while !gone() {
            if Instant::now() >= deadline || self.abort.load(Ordering::Relaxed) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// TaskStop returned the final state, so the message a run queued when it ended would only repeat it.
    fn withdraw_report(&self, id: &str) {
        self.follow_ups.lock().unwrap().retain(|queued| queued.source != id);
    }

    fn stop_session(&self, id: &str) -> Result<String, String> {
        // `local` names this computer in `on` and in the `agent attach` list, so `local:<id>` is a session here.
        let id = id.strip_prefix("local:").unwrap_or(id);
        if id.is_empty() {
            return Err("TaskStop needs `task_id`.".into());
        }
        if let Some((environment, session)) = id.split_once(':') {
            let settings = crate::settings::load(&self.home)?;
            tailnet::check(&settings, environment)?;
            let ended = tailnet::stop(&settings, environment, session, &self.first_session, &self.abort)?;
            let state = if ended { "Stopped" } else { "Asked to stop, still running:" };
            return Ok(format!("{state} session {id}. It stays saved on {environment}, with its worktree and branch."));
        }
        let peer = crate::serve::find_managed(&self.home, id, &self.first_session)?;
        let state = if crate::serve::stop_and_wait(&self.home, peer.pid, &self.abort)? { "Stopped" } else { "Asked to stop, still running:" };
        Ok(format!("{state} session {}. It stays saved, with its worktree and branch; `agent attach {}` opens it again.", peer.session, peer.session))
    }

    /// StartSession: a whole interactive session, here or on another computer, that reports each answer back (ADR 0004).
    pub(super) fn start_session(&mut self, input: &Value) -> Result<String, String> {
        self.launch_session(input, false)
    }

    pub(super) fn launch_session(&mut self, input: &Value, delegated: bool) -> Result<String, String> {
        // The tool is not offered to a managed session; a model that names it anyway starts nothing (ADR 0004).
        if self.started_by.is_some() {
            return Err("A session that StartSession started starts no sessions itself.".into());
        }
        let model = input["model"].as_str().filter(|m| *m != "inherit");
        // A session with an unknown model exits before it lists itself, so reject it here.
        if let Some(model) = model.filter(|m| !self.client.catalog().iter().any(|c| c.id == *m)) {
            return Err(format!("Unknown model {model}."));
        }
        let model = model.unwrap_or(&self.model).to_string();
        let thinking = subagent::effort(input)?.unwrap_or_else(|| self.effort.clone());
        if self.inbox.is_none() {
            return Err("Only an interactive session can start sessions: their answers arrive as messages.".into());
        }
        let text = |key: &str| input[key].as_str().map(str::trim).filter(|value| !value.is_empty());
        let title = text("title").ok_or("A session needs `title`.")?;
        let parent = *self.permission_mode.lock().unwrap();
        let cwd = match input["cwd"].as_str() {
            Some(dir) => tools::hashline::resolve(&self.cwd, dir),
            None => self.cwd.clone(),
        };
        // One path for the copy and the request: a project is copied to its real path.
        let cwd = crate::process::canonicalize(&cwd).unwrap_or(cwd);
        let managed = crate::serve::Managed {
            cwd: &cwd,
            worktree: text("worktree"),
            title,
            model: &model,
            thinking: &thinking,
            // The model does not pick it.
            mode: if delegated || parent == Mode::FullAccess { parent } else { Mode::Auto },
            private: self.session.path.is_none(),
            started_by: &self.first_session,
            delegated,
            prompt: if delegated { text("task").ok_or("delegate_task needs `task`.")? } else { text("prompt").ok_or("StartSession needs `prompt`.")? },
        };
        crate::serve::check_request(&managed)?;
        let (address, started_in) = match self.placed_on(input, &cwd)? {
            Some((environment, settings)) => {
                // What is copied there is judged here: the host knows only its own home directory.
                if cwd.is_dir() {
                    crate::serve::check_project(&self.home, &cwd)?;
                }
                if !settings.serve_tailnet {
                    return Err(format!("A session on {environment} reports back through this computer's listener, which is off. Run `agent service install` here first."));
                }
                let (session, started_in) = tailnet::session(&settings, &environment, &managed)?;
                (format!("{environment}:{session}"), format!("{started_in} on {environment}"))
            }
            None => {
                let peer = crate::serve::start_managed(&self.home, &managed, self.user_device.as_deref())?;
                (peer.session, peer.cwd)
            }
        };
        Ok(format!(
            "Started session {address} \"{title}\" in {started_in}. Its answers and its waits for the user arrive as messages. SendMessage to `{address}` continues it; TaskStop with `{address}` stops it."
        ))
    }

    /// The computer `on` names for a subagent or a session in `cwd`, with the settings to reach it; None for this one.
    fn placed_on(&self, input: &Value, cwd: &Path) -> Result<Option<(String, Settings)>, String> {
        let Some(on) = input["on"].as_str().filter(|on| *on != tailnet::LOCAL) else { return Ok(None) };
        let settings = crate::settings::load(&self.home)?;
        tailnet::check(&settings, on)?;
        let on = if on == tailnet::AUTO { tailnet::place(&settings, cwd).0 } else { on.to_string() };
        if on == tailnet::LOCAL {
            return Ok(None);
        }
        Ok(Some((on, settings)))
    }

    /// Tells the orchestrator of this managed session how a turn ended or what it waits for.
    pub(super) fn report_to_orchestrator(&mut self, report: &str, emit: &mut dyn FnMut(Event)) {
        let Some(orchestrator) = self.started_by.clone() else { return };
        // An orchestrator that exited or sleeps misses this; ListAgents lists this session once it is back.
        let sent = self.send_message(&json!({"to": orchestrator, "message": report}), emit);
        // Told once: this session stays loaded after its orchestrator ends, and each of its turns reports.
        let told = std::mem::replace(&mut self.orchestrator_missed, sent.is_err());
        if let Err(error) = sent
            && !told
        {
            let error = error.trim_end_matches(peers::NOT_NEWS);
            emit(Event::Notice(format!("The session that started this one, {orchestrator}, did not get this report: {error}")));
        }
    }

    /// A managed session waits for the user, who alone can answer: its orchestrator can only pass that on. Call it
    /// after the prompt is shown, since an orchestrator on a computer that is off takes seconds to give up on.
    pub(super) fn report_wait(&mut self, what: &str, detail: &str, emit: &mut dyn FnMut(Event)) {
        const MAX_DETAIL_CHARS: usize = 2000;
        let detail: String = detail.chars().take(MAX_DETAIL_CHARS).collect();
        self.report_to_orchestrator(&format!("Waiting for the user to {what}. Only the user can, in `agent attach {}`: tell them, do not answer for them.\n\n{detail}", self.session.id), emit);
    }

    pub(super) fn send_message(&mut self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let to = input["to"].as_str().map(|to| to.trim().trim_start_matches('@')).filter(|to| !to.is_empty()).ok_or("SendMessage needs `to`.")?;
        let text = input["message"].as_str().unwrap_or_default();
        let notify_when_idle = input["notify_when_idle"] == true;
        if text.is_empty() && !notify_when_idle {
            return Err("SendMessage needs a message.".into());
        }
        if self.parent.is_some() {
            emit(Event::Outbox { to: to.to_string(), text: text.to_string() });
            return Ok(format!("Sent to {to}."));
        }
        if to == "main" {
            return Err("You are main, the agent the user talks to.".into());
        }
        let run = self.subagents.lock().unwrap().named(to);
        if let Some(run) = run {
            if text.is_empty() {
                return Err("SendMessage needs a message; notify_when_idle is for other sessions.".into());
            }
            if run.id != to {
                if let Some(earlier) = self.addressed.get(to).filter(|earlier| **earlier != run.id) {
                    return Err(format!(
                        "{to} now reaches {}, a newer agent than {earlier}, which you messaged before. Send to {earlier} for the earlier one or to {} for the newer one.",
                        run.id, run.id
                    ));
                }
                self.addressed.insert(to.to_string(), run.id.clone());
            }
            return subagent::send(&self.subagents, &run.id, text, None, &self.follow_ups);
        }
        if let Some((environment, session)) = to.split_once(':') {
            let settings = crate::settings::load(&self.home)?;
            if environment != tailnet::LOCAL && tailnet::environments(&settings).iter().any(|known| known == environment) {
                if notify_when_idle {
                    return Err("notify_when_idle works only for sessions on this computer.".into());
                }
                return tailnet::message(&settings, environment, session, &self.session.id, &self.cwd, text);
            }
        }
        let unknown = || format!("No subagent or session named {to}. ListAgents lists the ones you can message.");
        let peer = peers::find(&self.home, to)?.ok_or_else(|| peers::not_running(&self.home, to).unwrap_or_else(unknown))?;
        let reply_to = self.inbox.as_ref().map(peers::Inbox::socket);
        if notify_when_idle && reply_to.is_none() {
            return Err("Only an interactive session can get idle notices.".into());
        }
        peers::send(&peer, &self.session.id, &self.cwd, text, reply_to.as_deref().filter(|_| notify_when_idle))
    }

    pub(super) fn list_agents(&self) -> Result<String, String> {
        let mut sections = Vec::new();
        let subagents: Vec<String> = self.subagents.lock().unwrap().list.iter().filter(|run| run.workflow.is_none()).map(|run| format!("- {} ({}), {}", run.id, run.label, run.status())).collect();
        if !subagents.is_empty() {
            let note = if self.session.path.is_none() { "--no-session keeps no transcript to resume a finished child" } else { "a finished one resumes in the background" };
            sections.push(format!("Subagents (`to`: id or label; {note}):\n{}", subagents.join("\n")));
        }
        let started = |peer: &peers::Peer| if peer.started_by == self.first_session { ", started by you" } else { "" };
        let sessions: Vec<String> = peers::list(&self.home).iter().map(|peer| format!("{}{}", peer.line(), started(peer))).collect();
        if !sessions.is_empty() {
            sections.push(format!("Other sessions on this machine (`to`: session id or its prefix, title, or pid):\n{}", sessions.join("\n")));
        }
        let (remote, _) = tailnet::listing(&self.home, &crate::settings::load(&self.home)?);
        let remote: Vec<String> = remote
            .iter()
            .filter(|listed| listed.reachable)
            .map(|listed| {
                let state = if listed.busy { "working" } else { "idle" };
                let title = if listed.title.is_empty() { String::new() } else { format!(" \"{}\"", listed.title) };
                // The host names this session `<this computer>:<id>`, and only the host knows that computer's name.
                let started = if listed.started_by.ends_with(&format!(":{}", self.first_session)) { ", started by you" } else { "" };
                format!("- session {}:{}{title}, {state}, in {}{started}", listed.environment, listed.session, listed.cwd)
            })
            .collect();
        if !remote.is_empty() {
            sections.push(format!("Sessions on your other computers (`to`: <computer>:<session id or its prefix or title>):\n{}", remote.join("\n")));
        }
        if sections.is_empty() {
            return Ok("No other agents. Subagents you start with Agent and other interactive sessions on this and your other computers show here.".into());
        }
        Ok(sections.join("\n\n"))
    }

    pub(super) fn bg_wait(&self, input: &Value) -> Result<String, String> {
        let runs: Vec<_> = {
            let subagents = self.subagents.lock().unwrap();
            match input["task_ids"].as_array() {
                Some(ids) => ids
                    .iter()
                    .map(|id| {
                        let id = id.as_str().unwrap_or_default();
                        subagents.list.iter().find(|r| r.id == id && r.background.load(Ordering::Relaxed)).cloned().ok_or_else(|| format!("No background subagent {id}. {}", waits_only()))
                    })
                    .collect::<Result<_, _>>()?,
                None => subagents.list.iter().filter(|r| r.background.load(Ordering::Relaxed) && r.is_running()).cloned().collect(),
            }
        };
        if runs.is_empty() {
            return Err(format!("No background subagents are running. {}", waits_only()));
        }
        let timeout = Duration::from_millis(input["timeout"].as_u64().unwrap_or(600_000).min(86_400_000));
        subagent::wait_background(&runs, timeout, &self.abort, &self.follow_ups)
    }

    /// Runs child agents: in the foreground `subagent_concurrency` at a time, or all in the background.
    pub(super) fn subagent(&mut self, call: &str, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let tasks = subagent::tasks(input)?;
        // A child with an unknown model dies before its first JSONL line, so reject it here.
        if let Some(model) = tasks.iter().filter_map(|t| t.model.as_deref()).find(|m| !self.client.catalog().iter().any(|c| c.id == *m)) {
            return Err(format!("Unknown model {model}."));
        }
        let cwd = match input["cwd"].as_str() {
            Some(dir) => tools::hashline::resolve(&self.cwd, dir),
            None => self.cwd.clone(),
        };
        let on = self.placed_on(input, &cwd)?;
        let background = input["run_in_background"].as_bool() == Some(true);
        let batch = if background { tasks.len() } else { self.subagent_concurrency.max(1) };
        let mode = *self.permission_mode.lock().unwrap();
        let mut runs = Vec::new();
        let trusted = prompt::is_trusted(&self.trusted_projects, &cwd);
        let conflict_priority = crate::settings::load(&self.home).map(|s| s.conflict_priority).unwrap_or_default();
        let custom_agents = super::agents::load(&self.home, &cwd, trusted, &conflict_priority);
        let catalog = self.client.catalog();
        for chunk in tasks.chunks(batch) {
            let mut started = Vec::new();
            for task in chunk {
                let default_model = if self.subagent_model.is_empty() { &self.model } else { &self.subagent_model };
                let custom = if let Some(kind) = task.subagent_type.as_deref() {
                    match custom_agents.iter().find(|a| !a.skipped_untrusted && a.name.eq_ignore_ascii_case(kind)) {
                        Some(agent) => Some(agent),
                        None => return Err(format!("Unknown subagent_type `{kind}`. Use /agents to list available custom subagents.")),
                    }
                } else {
                    None
                };
                let model = if let Some(explicit) = &task.model {
                    explicit.clone()
                } else if let Some(spec) = custom.and_then(|c| c.model.as_deref()) {
                    super::agents::resolve_model_alias(spec, &catalog, default_model).ok_or_else(|| format!("Unknown model `{spec}` in custom subagent `{}`.", custom.unwrap().name))?
                } else {
                    default_model.clone()
                };
                let task_prompt = match custom {
                    Some(c) if !c.prompt.is_empty() => format!("{}\n\n{}", c.prompt, task.prompt),
                    _ => task.prompt.clone(),
                };
                let thinking = task.effort.clone().unwrap_or_else(|| self.effort.clone());
                let provider = catalog.iter().find(|c| c.id == model).map(|c| c.provider.clone());
                let account = provider.and_then(|provider| Some(format!("{provider}={}", self.client.account(&provider)?.0)));
                let launch = Launch {
                    call: call.into(),
                    label: task.label.clone(),
                    task: task_prompt,
                    cwd: cwd.clone(),
                    model,
                    thinking,
                    mode,
                    parent_session: self.session.id.clone(),
                    private: self.session.path.is_none(),
                    explore: task.explore,
                    account,
                    extra_dirs: self.extra_dirs.clone(),
                    trusted,
                    web: false,
                    search_session: self.searches.id(),
                    client_mcp: self.mcp.client_list(),
                    on: on.clone(),
                    script: false,
                    only_tools: custom.and_then(|c| c.tools.clone()),
                };
                // The tool reports failure, so this chunk's runs must not keep going; earlier chunks have finished.
                match subagent::spawn(&self.subagents, launch, background, None, &self.follow_ups) {
                    Ok(run) => started.push(run),
                    Err(error) => return Err(stop_after_failed_spawn(error, &started, &runs)),
                }
            }
            if !background {
                if subagent::wait_or_background(&started, &self.abort, &self.background_request) {
                    runs.extend(started);
                    let names: Vec<String> = runs.iter().map(|r| format!("{} ({})", r.id, r.label)).collect();
                    return Ok(format!("Moved {} to the background. Each answer arrives as a message when it finishes, or WaitForAgents waits for them; /tasks shows progress.", names.join(", ")));
                }
                for run in &started {
                    emit(Event::SubagentDone(run.clone()));
                }
            }
            runs.extend(started);
            if self.abort.load(Ordering::Relaxed) {
                return Err(ABORTED.into());
            }
        }
        if background {
            let names: Vec<String> = runs.iter().map(|r| format!("{} ({})", r.id, r.label)).collect();
            return Ok(format!("Started {} in the background. Each answer arrives as a message when it finishes, or WaitForAgents waits for them; /tasks shows progress.", names.join(", ")));
        }
        if let [run] = runs.as_slice() {
            return Ok(run.result_text());
        }
        Ok(result_sections(&runs))
    }

    /// Workflow: resolves the script (scriptPath, then script, then a saved or bundled name) and starts it in the background.
    pub(super) fn workflow(&mut self, call: &str, input: &Value) -> Result<String, String> {
        let script = match (input["scriptPath"].as_str(), input["script"].as_str(), input["name"].as_str()) {
            (Some(path), _, _) => {
                let path = tools::hashline::resolve(&self.cwd, path);
                std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?
            }
            (None, Some(script), _) => script.to_string(),
            (None, None, Some(name)) => {
                let name = name.trim_start_matches('/');
                self.saved_workflow(name).ok_or_else(|| format!("No workflow named {name}."))?.script
            }
            (None, None, None) => match input["resumeFromRunId"].as_str() {
                Some(run_id) => {
                    let path = workflow::run_dir(&self.workflow_runs_dir(), run_id)?.join("script.js");
                    std::fs::read_to_string(&path).map_err(|_| format!("Run {run_id}: nothing to resume. Start the workflow over as a new run."))?
                }
                None => return Err("Workflow needs `script`, `name`, `scriptPath` or `resumeFromRunId`.".into()),
            },
        };
        let mode = *self.permission_mode.lock().unwrap();
        let default_model = if self.subagent_model.is_empty() { &self.model } else { &self.subagent_model };
        let models: Vec<(String, Option<String>)> =
            self.client.catalog().iter().map(|model| (model.id.clone(), self.client.account(&model.provider).map(|account| format!("{}={}", model.provider, account.0)))).collect();
        let account = models.iter().find(|(id, _)| id == default_model).and_then(|(_, account)| account.clone());
        let base = Launch {
            call: call.into(),
            label: String::new(),
            task: String::new(),
            cwd: self.cwd.clone(),
            model: default_model.clone(),
            thinking: self.effort.clone(),
            mode,
            parent_session: self.session.id.clone(),
            private: self.session.path.is_none(),
            explore: false,
            account,
            extra_dirs: self.extra_dirs.clone(),
            trusted: prompt::is_trusted(&self.trusted_projects, &self.cwd),
            web: true,
            search_session: self.searches.id(),
            client_mcp: self.mcp.client_list(),
            on: None,
            script: false,
            only_tools: None,
        };
        let host = workflow::Host { runs: self.subagents.clone(), follow_ups: self.follow_ups.clone(), base, models };
        let runs_dir = self.workflow_runs_dir();
        let run = workflow::launch(&self.workflows, script, input["args"].clone(), input["resumeFromRunId"].as_str(), &runs_dir, host)?;
        Ok(json!({
            "status": "async_launched",
            "taskId": run.id,
            "taskType": "local_workflow",
            "workflowName": run.name,
            "runId": run.run_id,
            "summary": run.description,
            "transcriptDir": run.script_path.parent(),
            "scriptPath": run.script_path,
            "note": "The run's result arrives as a message when it finishes. /workflows shows its progress; TaskStop stops it."
        })
        .to_string())
    }

    /// Saved workflows this session can run by name: the project's when it is trusted, the personal ones, the bundled ones.
    pub fn saved_workflows(&self) -> Vec<workflow::Saved> {
        let trusted = prompt::is_trusted(&self.trusted_projects, &self.cwd);
        workflow::saved(&prompt::project_agents_dirs(&self.cwd, trusted), &self.agent_dir)
    }

    pub(super) fn saved_workflow(&self, name: &str) -> Option<workflow::Saved> {
        self.saved_workflows().into_iter().find(|saved| saved.meta.name == name)
    }

    /// `sessions/<id>/` beside the session file, for its pages and workflow runs; prune removes it with the file.
    fn session_folder(&self) -> Option<PathBuf> {
        self.session.path.as_ref().map(|path| path.with_extension(""))
    }

    /// One directory per run next to the session file, so a resumed session can still relaunch its runs.
    fn workflow_runs_dir(&self) -> PathBuf {
        match self.session_folder() {
            Some(folder) => folder.join("workflows"),
            None => std::env::temp_dir().join("agent-workflows").join(&self.session.id),
        }
    }

    pub(super) fn complete_plan(&mut self, input: &Value) -> Result<String, String> {
        let plan = input["plan"].as_str().map(str::trim).unwrap_or_default();
        if plan.is_empty() {
            return Err("Error: plan required".into());
        }
        *self.plan.lock().unwrap() = Plan::Ready(plan.to_string());
        self.save_plan()?;
        Ok("Plan submitted. End your turn now; the user picks what happens next.".into())
    }

    /// Claude Code's EnterPlanMode: the user consents before plan mode starts.
    pub(super) fn enter_plan(&mut self, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if *self.plan.lock().unwrap() != Plan::Off {
            return Err("Already in plan mode.".into());
        }
        if !self.asks {
            return Err(ask::NO_UI.into());
        }
        let questions = ask::parse(&json!({"questions": [{
            "question": "Enter plan mode? The agent explores and designs an approach for your approval before changing anything.",
            "header": "Plan mode",
            "options": [
                {"label": "Yes, enter plan mode", "description": "Read-only until you approve a plan"},
                {"label": "No, start implementing", "description": "Skip planning and work on the task now"}
            ]
        }]}))?;
        let (reply, answers) = mpsc::channel();
        emit(Event::Ask { questions, files: None, reply });
        self.report_wait("answer a question", "Enter plan mode?", emit);
        match answers.recv().unwrap_or_default().0.first() {
            Some(Some(ask::Answer::Picked(0))) => {}
            Some(Some(ask::Answer::Typed(text))) => return Err(format!("User declined to enter plan mode and said: {text}")),
            _ => return Err("User declined to enter plan mode. Continue with the task without planning.".into()),
        }
        *self.plan.lock().unwrap() = Plan::Drafting;
        self.save_plan()?;
        Ok("Entered plan mode. You should now focus on exploring the codebase and designing an implementation approach.\n\nIn plan mode, you should:\n1. Thoroughly explore the codebase to understand existing patterns\n2. Identify similar features and architectural approaches\n3. Consider multiple approaches and their trade-offs\n4. Use AskUserQuestion if you need to clarify the approach\n5. Design a concrete implementation strategy\n6. When ready, use ExitPlanMode to present your plan for approval\n\nRemember: DO NOT write or edit any files yet. This is a read-only exploration and planning phase.".into())
    }

    /// Looks the skill up the way the system prompt lists it, so a name outside that list never reads a file.
    pub(super) fn skill(&self, input: &Value) -> Result<String, String> {
        let name = input["skill"].as_str().unwrap_or_default().trim().trim_start_matches('/');
        let args = input["args"].as_str().unwrap_or_default();
        let settings = crate::settings::load(&self.home)?;
        // `--trust` reaches only the agent, never the settings file.
        let trusted = prompt::is_trusted(&self.trusted_projects, &self.cwd);
        let mut skills = prompt::load_skills(&self.agent_dir, &self.cwd, trusted, |skill| settings.skill_enabled(skill), settings.prefer_global(), self.context_source);
        skills.retain(|skill| skill.model_invocable);
        let skill = skills.iter().find(|skill| skill.name == name).ok_or_else(|| format!("Unknown skill: {name}"))?;
        self.record_skill_read(&skill.path);
        prompt::expand_skill(&format!("/skill:{name} {args}"), &skills)
    }

    pub(super) fn enter_worktree(&mut self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        match (input["name"].as_str(), input["path"].as_str()) {
            (Some(_), Some(_)) => Err("name and path are mutually exclusive.".into()),
            (None, Some(path)) => self.switch_worktree(path, emit),
            (name, None) => self.create_worktree(name, emit),
        }
    }

    fn create_worktree(&mut self, name: Option<&str>, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if self.worktree_session.is_some() {
            return Err("Already in a worktree session. Use ExitWorktree first, or pass path to switch into another existing worktree.".into());
        }
        let name = name.map_or_else(|| format!("wt-{:x}", now_ms()), str::to_string);
        let created = crate::worktree::create(&self.cwd, &name)?;
        let original_cwd = self.cwd.clone();
        self.move_to(created.path.clone(), emit)?;
        let text = format!("Created worktree at {} on branch {}. The session is now working in the worktree. Use ExitWorktree to leave it.", created.path.display(), created.branch);
        self.worktree_session = Some(WorktreeSession { original_cwd, created: Some(created) });
        Ok(text)
    }

    fn switch_worktree(&mut self, path: &str, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let typed = tools::hashline::resolve(&self.cwd, path);
        let path = crate::process::canonicalize(&typed).map_err(|e| format!("Cannot open {}: {e}", typed.display()))?;
        let (worktrees, current) = crate::worktree::list(&self.cwd)?;
        if !worktrees.iter().any(|worktree| crate::process::canonicalize(&worktree.path).is_ok_and(|known| known == path)) {
            return Err(format!("{} is not in `git worktree list` of this repository.", path.display()));
        }
        if path == current {
            return Ok(format!("Already in {}.", path.display()));
        }
        let original_cwd = self.worktree_session.as_ref().map_or_else(|| self.cwd.clone(), |session| session.original_cwd.clone());
        self.move_to(path.clone(), emit)?;
        self.worktree_session = Some(WorktreeSession { original_cwd, created: None });
        Ok(format!("Switched to worktree at {}. ExitWorktree will not remove it; use action \"keep\" to return.", path.display()))
    }

    pub(super) fn exit_worktree(&mut self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let remove = match input["action"].as_str() {
            Some("keep") => false,
            Some("remove") => true,
            _ => return Err("action must be \"keep\" or \"remove\".".into()),
        };
        let Some(session) = self.worktree_session.clone() else {
            return Ok("No active worktree session to exit. ExitWorktree only operates on worktrees created by EnterWorktree in this session; nothing was changed.".into());
        };
        let worktree = self.cwd.clone();
        let created = match (&session.created, remove) {
            (_, false) => None,
            (None, true) => return Err("This worktree was entered by path, so ExitWorktree will not remove it. Use action \"keep\".".into()),
            (Some(created), true) => Some(created),
        };
        if let Some(created) = created
            && input["discard_changes"] != true
        {
            let changes = crate::worktree::changes(created)?;
            if !changes.is_empty() {
                return Err(format!(
                    "The worktree has uncommitted files or commits not on the original branch:\n{changes}\nConfirm with the user, then call again with discard_changes: true, or use action \"keep\"."
                ));
            }
        }
        self.move_to(session.original_cwd.clone(), emit)?;
        self.worktree_session = None;
        let back = format!("Exited worktree. The session is back in {}.", session.original_cwd.display());
        let Some(created) = created else {
            return Ok(format!("{back} The worktree at {} was kept.", worktree.display()));
        };
        match crate::worktree::discard(&session.original_cwd, created) {
            Ok(()) => Ok(format!("{back} Removed the worktree at {} and its branch {}.", created.path.display(), created.branch)),
            Err(error) => Err(format!("{back} Removing the worktree at {} failed: {error}", created.path.display())),
        }
    }

    pub(super) fn goal_tool(&mut self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let mut goal = self.goal.lock().unwrap();
        let (next, text) = match input["action"].as_str().unwrap_or_default() {
            "create" => {
                let objective = input["objective"].as_str().filter(|o| !o.trim().is_empty()).ok_or("Objective required.")?;
                let budget = input.get("token_budget").map(|v| v.as_u64().filter(|&n| n > 0).ok_or("Expected a positive whole-token budget.")).transpose()?;
                if !self.asks {
                    return Err(ask::NO_UI.into());
                }
                // A provider cannot authorize its own continuing turns. Do not hold the goal lock while the user decides.
                let previous = goal.clone();
                drop(goal);
                let verb = if previous.is_some() { "Replace the current goal" } else { "Create a goal" };
                let limit = budget.map_or_else(|| "no token budget".into(), |n| format!("{n} tokens"));
                let question = format!("{verb} ({limit})? The agent will keep working toward this objective:\n{objective}");
                let questions = ask::parse(&json!({"questions": [{
                    "header": "Goal", "question": question,
                    "options": [{"label": "Cancel", "description": ""}, {"label": "Set goal", "description": ""}]
                }]}))?;
                let (reply, answers) = mpsc::channel();
                let asked = Instant::now();
                emit(Event::Ask { questions, files: None, reply });
                self.report_wait("confirm a goal", &question, emit);
                let answers = answers.recv().unwrap_or_default().0;
                self.waited_on_user += asked.elapsed();
                if !matches!(answers.as_slice(), [Some(ask::Answer::Picked(1))]) || self.abort.load(Ordering::Relaxed) {
                    return Err("Goal creation declined.".into());
                }
                goal = self.goal.lock().unwrap();
                if *goal != previous {
                    return Err("The goal changed during confirmation.".into());
                }
                (Goal::new(objective, budget), format!("Goal created: {objective}"))
            }
            "complete" => {
                let mut next = goal.clone().ok_or("No goal.")?;
                next.complete_by_model(input["evidence"].as_str())?;
                (next, "Goal marked complete (acting model, evidence recorded).".into())
            }
            "impossible" => {
                let mut next = goal.clone().ok_or("No goal.")?;
                next.mark_impossible_by_model(input["evidence"].as_str())?;
                (next, "Goal marked impossible (acting model, reason recorded).".into())
            }
            "get" => return Ok(goal.as_ref().map_or("No goal.".into(), Goal::summary)),
            other => return Err(format!("Unknown action {other:?}; use create, get, complete or impossible.")),
        };
        self.session.append(&Goal::entry(Some(&next)))?;
        *goal = Some(next);
        Ok(text)
    }

    /// Runs `text`, then keeps prompting while an active goal is not complete; Esc or a spent budget pause it.
    pub fn pursue(&mut self, text: &str, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        // The interactive caller clears it before enqueueing. Stop may have arrived in the meantime.
        if !self.interactive {
            self.abort.store(false, Ordering::Relaxed);
        }
        let mut answer = self.prompt(text, emit)?;
        loop {
            // A finished run queues a follow-up, and the idle TUI turns it into a turn that pursues the goal again.
            let background_running = self.yielded_to_wakeup || self.has_background_work() || self.terminals.lock().unwrap().running() > 0;
            let next = match self.goal.lock().unwrap().as_mut() {
                Some(goal) => goal.after_turn(self.abort.load(Ordering::Relaxed), background_running),
                None => AfterTurn::Idle,
            };
            match next {
                AfterTurn::Idle => return Ok(answer),
                AfterTurn::Paused(note) => {
                    self.save_goal()?;
                    emit(Event::Notice(note));
                    return Ok(answer);
                }
                AfterTurn::Waiting(note) => {
                    emit(Event::Notice(note));
                    return Ok(answer);
                }
                AfterTurn::Continue(prompt) => {
                    self.save_goal()?;
                    emit(Event::Steered(prompt.clone()));
                    answer = self.turn(&prompt, false, emit)?;
                }
            }
        }
    }

    pub(super) fn push_notification(&self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if !self.interactive {
            return Err(ask::NO_UI.into());
        }
        let message = input["message"].as_str().map(str::trim).filter(|m| !m.is_empty()).ok_or("message required.")?;
        emit(Event::Push(message.to_string()));
        Ok("Sent. It shows only while the terminal is in the background and notifications are on in /settings.".into())
    }

    /// Serves pages on this computer's tailnet address, so a terminal that attaches later from another device can open
    /// them too, or on 127.0.0.1 without Tailscale or when that address cannot be bound.
    pub(super) fn page(&mut self, id: &str, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if !self.interactive {
            return Err(ask::NO_UI.into());
        }
        let html = tools::page::render(input)?;
        if self.pages.is_none() {
            let tailnet = tailnet::self_address().and_then(|(ip, owner)| tools::page::Pages::start(ip, Some(owner)));
            self.pages = Some(match tailnet {
                Ok(pages) => pages,
                Err(_) => tools::page::Pages::start(std::net::Ipv4Addr::LOCALHOST.into(), None)?,
            });
        }
        let dir = match self.session_folder() {
            Some(folder) => folder.join("pages"),
            None => {
                crate::process::private_dir(&tools::spill_dir())?;
                tools::spill_dir().join("pages")
            }
        };
        let pages = self.pages.as_ref().expect("started above");
        let wait = input["wait"] == true;
        let published = pages.publish(&dir, &html, wait)?;
        emit(Event::OpenPage(published.url.clone()));
        let shown = format!("Sent {} to the user's browser, saved as {}.", published.url, published.path.display());
        if !wait {
            return Ok(shown);
        }
        emit(Event::ToolProgress { id: id.into(), text: format!("waiting for {}, Esc cancels", published.url) });
        self.report_wait("submit a page", &published.url, emit);
        let submitted = self.pages.as_ref().expect("started above").wait(published.number, &self.abort).ok_or(ABORTED)?;
        Ok(format!("{shown}\n{}", tools::truncate_head(tools::page::answer(input, &submitted), "page")))
    }

    pub(super) fn ask_user(&mut self, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        if !self.asks {
            return Err(ask::NO_UI.into());
        }
        let questions = ask::parse(input)?;
        let (reply, answers) = mpsc::channel();
        let asked = std::time::Instant::now();
        let files = answer_files::Target { journal: self.session.path.clone(), at: self.history.messages.len() };
        emit(Event::Ask { questions: questions.clone(), files: Some(files), reply });
        self.report_wait("answer a question", &input["questions"].to_string(), emit);
        let (answers, blocks) = answers.recv().unwrap_or_default();
        self.waited_on_user += asked.elapsed();
        if answers.is_empty() {
            self.abort.store(true, Ordering::Relaxed);
            return Err(ask::REJECTED.into());
        }
        self.result_blocks = image_blocks(blocks);
        Ok(ask::response(&questions, &answers))
    }

    pub(super) fn video(&mut self, id: &str, input: &Value, emit: &mut dyn FnMut(Event)) -> Result<String, String> {
        let mut progress = |text| emit(Event::ToolProgress { id: id.into(), text });
        let spent = Arc::new(Mutex::new(None));
        let (client, model, abort, slot) = (self.client.clone(), self.cheap_model.clone(), self.abort.clone(), spent.clone());
        let summarize = move |description: &str| {
            let request = api::plain_request(&model, tools::video::SUMMARY_SYSTEM, description, tools::video::SUMMARY_MAX_TOKENS);
            let reply = client.send_quiet(&request, &abort)?;
            let summary = text_of(&reply.message);
            let stop_reason = reply.stop_reason.clone();
            *slot.lock().unwrap() = Some(reply);
            if stop_reason != "end_turn" || summary.trim().is_empty() {
                return Err(format!("{model} stopped with {stop_reason}"));
            }
            Ok(summary)
        };
        let voice_model = crate::settings::load(&self.home)?.voice_model;
        let watched = tools::video::watch(input, &self.cwd, &self.agent_dir, &voice_model, &self.abort, &mut progress, summarize);
        if let Some(reply) = spent.lock().unwrap().take() {
            self.usage.add(reply.usage);
            self.session.append(&usage::reply_entry(&reply, now_ms()))?;
        }
        let (text, blocks) = watched?;
        self.result_blocks = blocks;
        Ok(text)
    }

    /// Writes the generated image to `file_path` and attaches it, read back like a Read of an image.
    pub(super) fn generate_image(&mut self, input: &Value) -> Result<String, String> {
        let prompt = tools::hashline::str_arg(input, "prompt")?;
        let path = tools::hashline::resolve(&self.cwd, tools::hashline::str_arg(input, "file_path")?);
        let images: Option<Vec<String>> = serde_json::from_value(input["images"].clone()).map_err(|_| "\"images\" must be an array of paths.")?;
        let mut inputs = Vec::new();
        for image in images.unwrap_or_default() {
            inputs.push(crate::image::block(&tools::hashline::resolve(&self.cwd, &image))?);
        }
        // Before the request: an image drawn for a target that cannot take it is paid for and lost.
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
        }
        tools::check_target(&path)?;
        let bytes = self.client.generate_image(&self.image_model, prompt, &inputs, &self.abort)?;
        let media_type = crate::image::sniffed_media_type(&bytes).ok_or("The image model answered with something that is not a PNG, JPEG, GIF or WebP image.")?;
        tools::hashline::replace_file(&path, &bytes)?;
        let mut text = format!("Wrote {} ({media_type}) to {}", tools::format_size(bytes.len()), path.display());
        match crate::image::block(&path) {
            Ok(block) => {
                self.result_blocks = vec![block];
                text.push_str("; it is attached as an image.");
            }
            // The file is written; an error here would have the model pay for the same image again.
            Err(error) => text.push_str(&format!("; it could not be attached: {error}")),
        }
        // A Gemini image model answers in the format it likes, which need not be the one the path's extension names.
        if let Some(named) = crate::image::media_type(&path).filter(|named| *named != media_type) {
            text.push_str(&format!(" The extension says {named}: rename the file if that matters."));
        }
        Ok(text)
    }
}

fn result_sections(runs: &[Arc<subagent::Run>]) -> String {
    let sections: Vec<String> = runs.iter().map(|r| format!("## {} ({})\n\n{}", r.label, r.id, r.result_text())).collect();
    sections.join("\n\n")
}

/// Stops the runs of the chunk whose spawn failed, and keeps the answers of earlier chunks, which have finished.
fn stop_after_failed_spawn(error: String, started: &[Arc<subagent::Run>], finished: &[Arc<subagent::Run>]) -> String {
    let mut message = error;
    if !started.is_empty() {
        for run in started {
            run.stop();
        }
        // A stopped background run still reports as a follow-up, so the model needs its id.
        let ids: Vec<&str> = started.iter().map(|run| run.id.as_str()).collect();
        message = format!("{message} Stopped the ones already started: {}.", ids.join(", "));
    }
    if !finished.is_empty() {
        message = format!("{message}\n\nEarlier subagents finished:\n\n{}", result_sections(finished));
    }
    message
}
