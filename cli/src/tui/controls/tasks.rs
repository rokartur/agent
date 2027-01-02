use super::*;

// TaskStop escalates a stalled shell after two seconds. Waiting here must neither block the UI
// nor consume a model follow-up as ToolOutput or WaitForAgents would do.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

fn shell_summary(shell: &Terminal) -> String {
    format!("{} · {} · {}", shell.id, shell.status().as_str(), privacy::masked(&shell.title))
}

fn view_shell(id: &str) -> Value {
    choice(format!("View terminal {id}"), format!("/tasks show shell {id}"))
}

fn view_agent(id: &str) -> Value {
    choice(format!("View agent {id}"), format!("/tasks show agent {id}"))
}

#[derive(Default)]
struct TaskList {
    tasks: Vec<Value>,
    lines: Vec<String>,
    rows: Vec<Value>,
}

impl TaskList {
    fn task(&mut self, kind: &str, id: &str, summary: String) {
        self.tasks.push(json!({"kind":kind,"id":id,"summary":summary}));
        self.lines.push(summary);
    }

    fn shell(&mut self, shell: &Terminal) {
        self.task("shell", &shell.id, shell_summary(shell));
        self.rows.push(view_shell(&shell.id));
        if shell.status() != TerminalStatus::Running {
            return;
        }
        if let Some(task) = self.tasks.last_mut() {
            task["started"] = json!(shell.started_ms());
        }
        self.rows.push(choice(format!("Stop {}", shell.id), format!("/tasks stop shell {}", shell.id)));
    }

    /// `id` is `<computer>:<session>` for a session on another computer.
    fn session(&mut self, id: &str, busy: bool, title: &str, may_stop: bool) {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-.:".contains(c)) {
            return;
        }
        self.task("session", id, format!("{id} · {} · {}", if busy { "working" } else { "idle" }, privacy::masked(title)));
        self.rows.push(choice(format!("Attach to {id}"), format!("/attach {id}")));
        if may_stop {
            self.rows.push(choice(format!("Stop session {id}"), format!("/tasks stop session {id}")));
        }
    }

    fn panel(mut self) -> Value {
        if self.lines.is_empty() {
            self.lines.push("No background tasks yet.".into());
        }
        let mut result = panel(self.lines.join("\n"), self.rows);
        result["tasks"] = json!(self.tasks);
        result
    }
}

impl App {
    pub(super) fn todo_list(&mut self, args: &str) -> Result<Value, String> {
        if !args.is_empty() {
            let (action, id) = args.split_once(' ').ok_or("Select a todo.")?;
            let id = id.parse::<u64>().map_err(|_| "Select a todo.")?;
            if !matches!(action, "cycle" | "delete") {
                return Err("Select an action for this todo.".into());
            }
            self.edit_todo(id, action == "delete")?;
        }
        let todos = self.todos.lock().unwrap();
        let mut rows = Vec::new();
        let mut lines = vec![format!("Todos · {}", todos.visible().count())];
        for task in todos.visible() {
            lines.push(format!("#{} · {} · {}", task.id, task.status.as_str(), privacy::masked(&task.subject)));
            if let Some(description) = &task.description {
                lines.push(privacy::masked(description));
            }
            rows.push(choice(format!("Change status of #{}", task.id), format!("/todos cycle {}", task.id)));
            rows.push(choice(format!("Delete #{}", task.id), format!("/todos delete {}", task.id)));
        }
        Ok(panel(lines.join("\n"), rows))
    }

    fn task_details(&self, target: &str) -> Result<Action, String> {
        let (kind, id) = target.split_once(' ').ok_or("Select a task.")?;
        let choices = vec![choice("Refresh", format!("/tasks show {target}")), choice("Back to tasks", "/tasks")];
        let text = match kind {
            "shell" => {
                let shell = self.terminals.lock().unwrap().list.iter().find(|t| t.id == id).cloned().ok_or("That terminal is no longer available.")?;
                return Ok(Action::Background(Box::new(move || {
                    let log = strip_ansi(&shell.log());
                    let text = format!("{} · {} · {}\n{}", shell.id, shell.status().as_str(), shell.title, log);
                    Ok(panel(privacy::masked(&text), choices))
                })));
            }
            "agent" => {
                let run = self.subagents.lock().unwrap().list.iter().find(|run| run.id == id).cloned().ok_or("That agent is no longer available.")?;
                let mut text = format!("{} · {} · {}\n{}", run.summary(), run.model, run.thinking, run.task);
                if !run.is_running() {
                    text.push('\n');
                    text.push_str(&run.result_text());
                    if let Some(notice) = run.private_notice() {
                        text.push('\n');
                        text.push_str(&notice);
                    }
                }
                text
            }
            "job" => {
                let list = self.crons.lock().unwrap();
                let job = list.jobs().iter().find(|job| job.id == id).ok_or("That job is no longer scheduled.")?;
                format!("{} · {}\n{}", job.id, job.when(), job.prompt)
            }
            _ => return Err("Select a task.".into()),
        };
        Ok(Reply(panel(privacy::masked(&text), choices)))
    }

    pub(super) fn task_list(&mut self, client: u64, args: &str) -> Result<Action, String> {
        if let Some(target) = args.strip_prefix("show ") {
            return self.task_details(target);
        }
        let sessions = crate::serve::live(&self.home).into_iter().filter(|peer| peer.started_by == self.first_session).collect::<Vec<_>>();
        if let Some(token) = args.strip_prefix("confirm ") {
            let (session, pid) = match self.confirmed(client, "tasks", token)? {
                sessions::Pending::StopSession { session, pid } => (session, pid),
                sessions::Pending::StopRemoteSession { host, session } if self.can_trust_extensions(client) => {
                    let (home, by) = (self.home.clone(), self.first_session.clone());
                    return Ok(Action::Background(Box::new(move || {
                        let settings = settings::load(&home)?;
                        crate::tailnet::check(&settings, &host)?;
                        // The host stops it only for the session that started it.
                        let ended = crate::tailnet::stop(&settings, &host, &session, &by, &AtomicBool::new(false))?;
                        let state = if ended { "Stopped" } else { "Asked to stop, still running:" };
                        Ok(panel(format!("{state} session {host}:{session}."), vec![choice("Back to tasks", "/tasks")]))
                    })));
                }
                _ => return Err("Select a session to stop.".into()),
            };
            if !self.can_trust_extensions(client) || !sessions.iter().any(|peer| peer.session == session && peer.pid == pid) {
                return Err("That session is no longer available.".into());
            }
            let home = self.home.clone();
            return Ok(Action::Background(Box::new(move || {
                crate::tailnet::stop_selected(&home, &json!({"session":session,"pid":pid}))?;
                Ok(panel(format!("Stopped session {session}."), vec![choice("Back to tasks", "/tasks")]))
            })));
        }
        if !args.is_empty() {
            let (kind, id) = args.strip_prefix("stop ").and_then(|target| target.split_once(' ')).ok_or("Select a running task.")?;
            match kind {
                "shell" => {
                    let list = self.terminals.lock().unwrap();
                    let task = list.list.iter().find(|task| task.id == id && task.status() == TerminalStatus::Running).cloned().ok_or("That shell is no longer running.")?;
                    return Ok(Action::Background(Box::new(move || {
                        if !task.stop() {
                            return Err("That shell is no longer running.".into());
                        }
                        crate::tools::bg::wait_for_exit(&task, STOP_TIMEOUT, &AtomicBool::new(false))?;
                        if task.status() == TerminalStatus::Running {
                            return Err("The shell is still stopping. Refresh /tasks to check its status.".into());
                        }
                        Ok(panel(shell_summary(&task), vec![view_shell(&task.id), choice("Back to tasks", "/tasks")]))
                    })));
                }
                "agent" => {
                    let list = self.subagents.lock().unwrap();
                    let task = list.list.iter().find(|run| run.id == id && run.is_running()).cloned().ok_or("That agent is no longer running.")?;
                    return Ok(Action::Background(Box::new(move || {
                        task.stop();
                        let deadline = Instant::now() + STOP_TIMEOUT;
                        while task.is_running() {
                            if Instant::now() >= deadline {
                                return Err("The agent is still stopping. Refresh /tasks to check its status.".into());
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        Ok(panel(privacy::masked(&task.summary()), vec![view_agent(&task.id), choice("Back to tasks", "/tasks")]))
                    })));
                }
                "job" => {
                    self.crons.lock().unwrap().cancel(id).ok_or("That job is no longer scheduled.")?;
                }
                "session" if self.can_trust_extensions(client) => {
                    let pending = match id.rsplit_once(':') {
                        Some((host, session)) => sessions::Pending::StopRemoteSession { host: host.into(), session: session.into() },
                        None => {
                            let session = sessions.iter().find(|peer| peer.session == id).ok_or("That session is no longer available.")?;
                            sessions::Pending::StopSession { session: session.session.clone(), pid: session.pid }
                        }
                    };
                    return Ok(Reply(self.confirmation(client, "tasks", format!("Stop session {id} and interrupt its running work?"), "Stop session", pending)));
                }
                _ => return Err("Select a running task.".into()),
            }
        }
        let mut list = TaskList::default();
        for shell in &self.terminals.lock().unwrap().list {
            list.shell(shell);
        }
        for run in &self.subagents.lock().unwrap().list {
            list.task("agent", &run.id, privacy::masked(&run.summary()));
            list.rows.push(view_agent(&run.id));
            if run.is_running() {
                list.rows.push(choice(format!("Stop {}", run.id), format!("/tasks stop agent {}", run.id)));
            }
        }
        for job in self.crons.lock().unwrap().jobs() {
            list.task("job", &job.id, format!("{} · {}", job.id, job.when()));
            list.rows.push(choice(format!("View schedule {}", job.id), format!("/tasks show job {}", job.id)));
            list.rows.push(choice(format!("Cancel {}", job.id), format!("/tasks stop job {}", job.id)));
        }
        let may_stop = self.can_trust_extensions(client);
        for session in &sessions {
            list.session(&session.session, session.busy, &session.title, may_stop);
        }
        // Without this computer's listener no session starts on another one, so there is nobody to ask.
        if !self.settings.serve_tailnet {
            return Ok(Reply(list.panel()));
        }
        // The host names a session it started for this one `<this computer>:<id>`, and only the host knows that name.
        let (home, starter) = (self.home.clone(), format!(":{}", self.first_session));
        Ok(Action::Background(Box::new(move || {
            let (remote, _) = crate::tailnet::listing(&home, &settings::load(&home)?);
            for session in remote.iter().filter(|session| session.reachable && session.started_by.ends_with(&starter)) {
                list.session(&format!("{}:{}", session.environment, session.session), session.busy, &session.title, may_stop);
            }
            Ok(list.panel())
        })))
    }

    pub(super) fn workflow_list(&mut self, args: &str) -> Result<Action, String> {
        let runs = self.workflows.lock().unwrap().clone();
        if !args.is_empty() {
            let (action, id) = args.split_once(' ').ok_or("Select a workflow.")?;
            let (id, agent_id) = if action == "stop-agent" { id.split_once(' ').ok_or("Select a running agent.")? } else { (id, "") };
            let run = runs.iter().find(|run| run.id == id).cloned().ok_or("That workflow is no longer available.")?;
            match action {
                "pause" | "resume" if run.is_running() => run.paused.store(action == "pause", Ordering::Relaxed),
                "stop" | "stop-agent" if run.is_running() => {
                    // A retry can replace a step's process. Select the exact live
                    // child the caller saw, never an index or a duplicate label.
                    let agent = if action == "stop-agent" {
                        let state = run.state.lock().unwrap();
                        let agent = state
                            .phases
                            .iter()
                            .flat_map(|phase| &phase.steps)
                            .filter(|step| step.status == StepStatus::Running)
                            .filter_map(|step| step.run.clone())
                            .find(|agent| agent.id == agent_id && agent.is_running())
                            .ok_or("That agent is no longer running in this workflow.")?;
                        Some(agent)
                    } else {
                        None
                    };
                    return Ok(Action::Background(Box::new(move || {
                        if let Some(agent) = &agent {
                            agent.stop();
                        } else {
                            run.stop();
                        }
                        let deadline = Instant::now() + STOP_TIMEOUT;
                        while agent.as_ref().map_or_else(|| run.is_running(), |agent| agent.is_running()) {
                            if Instant::now() >= deadline {
                                return Err("Still stopping. Refresh /workflows to check its status.".into());
                            }
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        Ok(workflow_panel(runs))
                    })));
                }
                "save" | "personal" => {
                    let personal = action == "personal";
                    let dir = if personal { self.home.join(".agents").join("workflows") } else { workflow::project_save_dir(&self.cwd) };
                    let path = workflow::save(&run.script, &run.name, &dir, !personal)?;
                    self.load_skills_and_prompts();
                    return Ok(Reply(json!({"text":privacy::masked(&format!("Saved {}.",path.display()))})));
                }
                _ => return Err("That action is no longer available.".into()),
            }
        }
        Ok(Reply(workflow_panel(runs)))
    }

    pub(super) fn goal_panel(&self) -> Value {
        let slot = self.goal.lock().unwrap();
        let Some(goal) = slot.as_ref() else { return json!({"text":"No goal. Set one with /goal <objective>."}) };
        let choices = ["pause", "resume", "done", "stop"].into_iter().filter(|action| *action != "pause" || !goal.finished()).map(|action| choice(action, format!("/goal {action}"))).collect();
        panel(privacy::masked_prose(&goal.summary()), choices)
    }
}

fn workflow_panel(runs: Vec<Arc<Workflow>>) -> Value {
    let mut lines = Vec::new();
    let mut choices = Vec::new();
    let mut workflows = Vec::new();
    for run in runs {
        let status = run.status();
        let summary = run.summary();
        let name = privacy::masked(&run.name);
        let description = privacy::masked(&run.description);
        lines.push(format!("{name} · {summary}"));
        if !description.is_empty() {
            lines.push(description.clone());
        }
        if run.is_running() {
            let action = if run.paused.load(Ordering::Relaxed) { "resume" } else { "pause" };
            choices.push(choice(format!("{action} {name}"), format!("/workflows {action} {}", run.id)));
            choices.push(choice(format!("Stop {name}"), format!("/workflows stop {}", run.id)));
        }
        choices.push(choice(format!("Save {name} to project"), format!("/workflows save {}", run.id)));
        choices.push(choice(format!("Save {name} for your account"), format!("/workflows personal {}", run.id)));
        let state = run.state.lock().unwrap();
        let logs = state.logs.iter().rev().take(3).rev().map(|text| privacy::masked(text)).collect::<Vec<_>>();
        lines.extend(logs.iter().map(|log| format!("log: {log}")));
        let mut phases = Vec::new();
        for phase in &state.phases {
            let title = if phase.title.is_empty() { "Agents".to_string() } else { privacy::masked(&phase.title) };
            let counts = step_counts(&phase.steps);
            lines.push(format!("  {title} · {counts}"));
            let mut steps = Vec::new();
            for step in &phase.steps {
                let (label, progress) = step_row(step);
                let label = privacy::masked(&label);
                lines.push(format!("    {label} · {progress}"));
                if let Some(agent) = &step.run {
                    choices.push(choice(format!("View agent {label}"), format!("/tasks show agent {}", agent.id)));
                    if agent.is_running() && step.status == StepStatus::Running && state.result.is_none() {
                        choices.push(choice(format!("Stop agent {label}"), format!("/workflows stop-agent {} {}", run.id, agent.id)));
                    }
                }
                steps.push(json!({"label":label,"summary":progress,"status":step.status.word(),"agent":step.run.as_ref().map(|agent|&agent.id)}));
            }
            phases.push(json!({"title":title,"summary":counts,"steps":steps}));
        }
        let resume = matches!(status, "failed" | "stopped").then(|| privacy::masked(&run.run_id));
        if let Some(id) = &resume {
            lines.push(format!("Relaunch with resumeFromRunId {id} to reuse finished agents."));
        }
        workflows.push(json!({"id":run.id,"name":name,"status":status,"summary":summary,"description":description,"logs":logs,"resumeFromRunId":resume,"phases":phases}));
    }
    if lines.is_empty() {
        lines.push("No workflows yet.".into());
    }
    let mut output = panel(lines.join("\n"), choices);
    output["workflows"] = Value::Array(workflows);
    output
}
