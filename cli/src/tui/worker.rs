use super::*;

/// What the agent thread reads commands from, during a turn too.
struct Inbox {
    commands: Receiver<Command>,
    events: Sender<Msg>,
    /// Commands that came during a turn and need it to end.
    held: VecDeque<Command>,
    /// The account picked in /account, for the session and model it was picked in.
    picked: Option<(String, String, (String, String))>,
}

impl Inbox {
    fn next(&mut self, wait: Duration) -> Result<Command, RecvTimeoutError> {
        self.held.pop_front().map_or_else(|| self.commands.recv_timeout(wait), Ok)
    }

    /// Between two requests of a turn: runs what leaves the conversation alone and holds the rest.
    fn run_waiting(&mut self, agent: &mut Agent) {
        while let Ok(command) = self.commands.try_recv() {
            let held = self.run_light(agent, command);
            self.held.extend(held);
        }
    }

    /// Runs a command that is safe in the middle of a turn, or gives it back.
    fn run_light(&mut self, agent: &mut Agent, command: Command) -> Option<Command> {
        if self.picked.as_ref().is_some_and(|(session, model, _)| session != &agent.session.id || model != &agent.model) {
            self.picked = None;
        }
        match command {
            Command::ReloadInstructions(settings) => {
                agent.reload_instructions(&settings);
                let _ = self.events.send(Msg::Agent(Event::Notice("Instructions reloaded. Check /memory for import status.".into())));
            }
            Command::Apply(mut settings) => {
                let _ = self.events.send(settle_model(agent, &mut settings, Vec::new()));
            }
            Command::ModelsListed(listing, mut settings) => {
                let failures = agent.client.adopt(listing);
                let model = agent.resettle_model(&mut settings).map(|swapped| {
                    // As an event it reaches the attached windows too, which see no ModelSettled notice.
                    if let Some(notice) = swapped {
                        let _ = self.events.send(Msg::Agent(Event::Notice(format!("[models] {notice}"))));
                    }
                    (settings.model, None)
                });
                let _ = self.events.send(Msg::ModelSettled { model, failures, restored_effort: None });
            }
            Command::Rename(name) => {
                let result = agent.rename_session(Some(name));
                let _ = self.events.send(Msg::Agent(result.map_or_else(Event::Notice, Event::Titled)));
            }
            Command::RenameTitle => {
                let (session, events) = (agent.session.id.clone(), self.events.clone());
                match agent.suggest_title() {
                    Ok(ask) => {
                        std::thread::spawn(move || {
                            let _ = events.send(Msg::TitleSuggested { session, title: ask() });
                        });
                    }
                    Err(error) => _ = self.events.send(Msg::Agent(Event::Notice(error))),
                }
            }
            Command::Context => {
                let (split, instructions) = agent.context_split();
                let _ = self.events.send(Msg::Context { split, instructions, session: agent.usage });
            }
            Command::Changes => {
                let _ = self.events.send(Msg::Changes(agent.changes()));
            }
            Command::Export(out) => {
                let notice = match agent.export_session(&out) {
                    Ok(()) => format!("Exported to {}", out.display()),
                    Err(error) => error,
                };
                let _ = self.events.send(Msg::Agent(Event::Notice(notice)));
            }
            Command::Workspace(args) => {
                let _ = self.events.send(Msg::Agent(Event::Notice(workspace(agent, &args))));
                let _ = self.events.send(Msg::Workspace(agent.extra_dirs.clone()));
            }
            Command::AccountPicked(selection) => {
                self.picked = selection.map(|account| (agent.session.id.clone(), agent.model.clone(), account));
                agent.plugins.event(json!({"type": "account_change", "context": agent.plugin_context()}));
            }
            Command::AccountReplaced { previous_id, account_id } => {
                let params = json!({"type": "account_replace", "previousAccountId": previous_id, "accountId": account_id, "context": agent.plugin_context()});
                agent.plugins.event(params);
            }
            Command::PluginEvent(name, mut params) => {
                params["context"] = agent.plugin_context();
                agent.plugins.event_to(&name, params, None, crate::plugins::Viewer::Terminal);
            }
            Command::Plugin(name, args) => {
                let target = self.picked.as_ref().map(|(_, _, account)| account);
                let notice = plugin_command(agent, &name, &args, target, crate::plugins::Viewer::Terminal).unwrap_or_else(|error| error);
                let _ = self.events.send(Msg::PluginReply(notice));
            }
            Command::SaveSpent(_) | Command::SaveGoal => {
                let saved = match command {
                    Command::SaveSpent(spent) => agent.save_spent(spent),
                    _ => agent.save_goal(),
                };
                if let Err(error) = saved {
                    let _ = self.events.send(Msg::Agent(Event::Notice(error)));
                }
            }
            Command::SavePlan => {
                if let Err(error) = agent.save_plan() {
                    let _ = self.events.send(Msg::Agent(Event::Notice(error)));
                }
            }
            command => return Some(command),
        }
        None
    }
}

pub(super) fn spawn_worker(mut agent: Agent, mut settings: Settings, model_lists: JoinHandle<crate::api::Listing>, resume: ResumeOptions, commands: Receiver<Command>, events: Sender<Msg>) {
    std::thread::spawn(move || {
        let listed = move || model_lists.join().expect("the model lists thread");
        let cached = !agent.client.catalog().is_empty();
        let (notices, refresh) = if cached { (Vec::new(), Some(listed)) } else { (agent.client.adopt(listed()), None) };
        let catalog = agent.client.catalog();
        if let Some(id) = resume.model
            && catalog.iter().any(|model| model.id == id && controls::usable(model))
        {
            settings.model = id;
        }
        let restored = resume.effort.filter(|level| {
            let model = catalog.iter().find(|model| model.id == settings.model);
            model.is_some() && Efforts::new(model, level).levels.contains(&level.as_str())
        });
        if let Some(level) = &restored {
            settings.thinking = level.clone();
        }
        drop(catalog);
        let mut settled = settle_model(&mut agent, &mut settings, notices);
        if let Msg::ModelSettled { restored_effort, .. } = &mut settled {
            *restored_effort = restored;
        }
        let _ = events.send(settled);
        if let Some(listed) = refresh {
            let events = events.clone();
            std::thread::spawn(move || _ = events.send(Msg::ModelsListed(listed())));
        }
        agent.announce_session();
        let inbox = Arc::new(Mutex::new(Inbox { commands, events: events.clone(), held: VecDeque::new(), picked: None }));
        let during_turn = inbox.clone();
        agent.between_requests = Some(Box::new(move |agent| during_turn.lock().unwrap().run_waiting(agent)));
        loop {
            agent.check_memory(&mut |event| {
                let _ = events.send(Msg::Agent(event));
            });
            if let Some(title) = agent.finished_title() {
                agent.describe_to_peers(false);
                let _ = events.send(Msg::Agent(Event::Titled(title)));
            }
            agent.lsp.stop_idle();
            // Poll only while a name is outstanding. A manual rename must never wait for the model.
            let naming = agent.naming();
            let interval = if naming { Duration::from_millis(100) } else { Duration::from_secs(60) };
            // The guard must not outlive the statement: a turn locks the inbox again between its requests.
            let picked = inbox.lock().unwrap().picked.is_some();
            agent.at_rest.store(!picked && !agent.holds_state(), Ordering::SeqCst);
            let next = inbox.lock().unwrap().next(interval);
            agent.at_rest.store(false, Ordering::SeqCst);
            let command = match next {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) if naming => continue,
                Err(RecvTimeoutError::Timeout) => {
                    match agent.compact_idle() {
                        Ok(Some(summary)) => _ = events.send(Msg::Agent(Event::Compacted { summary })),
                        Ok(None) => {}
                        Err(error) => _ = events.send(Msg::Agent(Event::Notice(format!("[compact] Compacting the idle session failed: {error}")))),
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let light = inbox.lock().unwrap().run_light(&mut agent, command);
            let Some(command) = light else { continue };
            let result = match command {
                Command::Window(request, operation) => {
                    let picked = inbox.lock().unwrap().picked.clone();
                    let result = operation.run(&mut agent, &events, picked.as_ref().map(|(_, _, account)| account));
                    let _ = events.send(Msg::WindowResult(request, result));
                    continue;
                }
                Command::Prompt(text, images, display) => {
                    agent.images = images;
                    agent.prompt_display = display;
                    agent.mcp.client_settled(crate::acp::MCP_WAIT);
                    let result = agent.pursue(&text, &mut |event| {
                        let _ = events.send(Msg::Agent(event));
                    });
                    // A plugin can reject input before the agent even records the prompt.
                    agent.prompt_display = None;
                    result
                }
                Command::Bash { command, keep } => {
                    agent.run_bash(&command, keep, &mut |event| {
                        let _ = events.send(Msg::Agent(event));
                    });
                    Ok(String::new())
                }
                Command::Compact(focus) => match agent.compact(focus.as_deref()) {
                    Ok(Some(summary)) => {
                        let _ = events.send(Msg::Agent(Event::Compacted { summary }));
                        Ok(String::new())
                    }
                    Ok(None) => Err("Nothing to compact yet.".into()),
                    Err(error) => Err(error),
                },
                Command::Clear => agent.new_session().map(|()| {
                    let path = agent.session.display_path();
                    let _ = events.send(Msg::Agent(Event::SessionStarted { id: agent.session.id.clone(), path }));
                    String::new()
                }),
                Command::Handoff(goal) => agent.handoff_prompt(goal.as_deref()).and_then(|prompt| {
                    let _ = events.send(Msg::HandedOff(prompt.clone()));
                    start_fresh(&mut agent, &events, &prompt)
                }),
                Command::Fresh(text) => start_fresh(&mut agent, &events, &text),
                Command::Resume(_) | Command::Import(_) => {
                    let opened = match command {
                        Command::Resume(id) => agent.open_session(&id),
                        Command::Import(file) => agent.import_session(&file),
                        _ => unreachable!("the outer arm matched Resume or Import"),
                    };
                    match opened {
                        // The TUI's model, effort and mode follow settings.json.
                        Ok(Opened { mut messages, accounts, .. }) => {
                            let path = agent.session.display_path();
                            agent.history.apply_displays(&mut messages);
                            let _ = events.send(Msg::Resumed {
                                id: agent.session.id.clone(),
                                path,
                                messages,
                                context_tokens: agent.last_context_tokens,
                                spent: agent.spent,
                                notice: agent.session.fork_notice(&agent.home),
                                accounts,
                            });
                            let _ = events.send(Msg::Workspace(agent.extra_dirs.clone()));
                            if let Some(notice) = agent.cold_resume_notice() {
                                let _ = events.send(Msg::Agent(Event::Notice(format!("[session] {notice}"))));
                            }
                            continue;
                        }
                        Err(error) => Err(error),
                    }
                }
                Command::RewindPoints => {
                    let _ = events.send(Msg::RewindPoints(agent::rewind_points(&agent.history.messages)));
                    continue;
                }
                Command::Retract => {
                    let unanswered = agent::rewind_points(&agent.history.messages).pop().filter(|point| point.at + 1 == agent.history.messages.len());
                    let retracted = unanswered.and_then(|point| match agent.rewind(point.at) {
                        Ok(_) => Some(point),
                        Err(error) => {
                            let _ = events.send(Msg::Agent(Event::Notice(error)));
                            None
                        }
                    });
                    let _ = events.send(Msg::Retracted(retracted));
                    continue;
                }
                Command::Rewind { at, entry, scope } => {
                    let rewound = match scope {
                        RewindScope::Both => agent.rewind(at),
                        RewindScope::Conversation => agent.forget_from(at).map(|()| None),
                        RewindScope::Code => agent.restore_files_only(at),
                        RewindScope::Summarize => agent.summarize_from(at).map(|()| None),
                    };
                    match rewound {
                        Ok(files) => {
                            let _ = events.send(Msg::Rewound {
                                messages: agent.history.display_messages().into_owned(),
                                context_tokens: agent.last_context_tokens,
                                note: rewind_note(scope, files),
                                entry,
                                scope,
                            });
                            continue;
                        }
                        Err(error) => Err(error),
                    }
                }
                Command::Worktree(cwd) => agent
                    .move_to(cwd, &mut |event| {
                        let _ = events.send(Msg::Agent(event));
                    })
                    .map(|()| String::new()),
                Command::Clone => match agent.clone_session() {
                    Ok(()) => {
                        let path = agent.session.display_path();
                        let _ = events.send(Msg::Cloned { id: agent.session.id.clone(), path });
                        continue;
                    }
                    Err(error) => Err(error),
                },
                Command::FollowUps => agent.run_follow_ups(&mut |event| {
                    let _ = events.send(Msg::Agent(event));
                }),
                Command::Reload { settings, trust_for_run } => {
                    let notice = update_for_reload(&agent.home, &settings.update_channel);
                    match reload_command(&agent, &settings, trust_for_run.as_deref(), &notice) {
                        Ok(command) => {
                            let _ = events.send(Msg::Reload(command));
                            continue;
                        }
                        Err(error) => Err(error),
                    }
                }
                Command::ReloadInstructions(_)
                | Command::Apply(_)
                | Command::ModelsListed(..)
                | Command::Rename(_)
                | Command::RenameTitle
                | Command::Context
                | Command::Changes
                | Command::Export(_)
                | Command::Workspace(_)
                | Command::AccountPicked(_)
                | Command::AccountReplaced { .. }
                | Command::PluginEvent(..)
                | Command::Plugin(..)
                | Command::SaveSpent(_)
                | Command::SaveGoal
                | Command::SavePlan => unreachable!("run_light takes it"),
            };
            if events.send(Msg::Done(result)).is_err() {
                return;
            }
        }
    });
}

pub(super) fn plugin_command(agent: &Agent, name: &str, args: &str, picked: Option<&(String, String)>, viewer: crate::plugins::Viewer) -> Result<String, String> {
    use crate::api::accounts::POOL;
    let mut context = agent.plugin_context();
    // /account pins independently per provider. The model may still use a different provider.
    if name == "usagefleet" {
        if let Some((provider, account)) = picked {
            let selected =
                agent.client.accounts().into_iter().find(|a| a.provider == *provider && a.name == *account).ok_or("The selected account is no longer saved. Choose another with /account.")?;
            context["provider"] = json!(provider);
            context["accountName"] = json!(account);
            context["accountId"] = json!(selected.account_id);
            context["accountUsage"] = Value::Null;
        }
        if context["provider"] == POOL {
            let account = context["accountName"].as_str().ok_or("Choose a UsageFleet account with /account.")?;
            if args.contains(char::is_whitespace) {
                return Err("Usage: /usagefleet <token>".into());
            }
            let token = agent.client.pool_token(account, (!args.is_empty()).then_some(args))?;
            let verb = if args.is_empty() { "uses" } else { "now uses" };
            return Ok(format!("UsageFleet account {account} {verb} token {token}."));
        }
    }
    agent.plugins.command(name, args, &context, viewer).unwrap_or_else(|| Err(format!("No running plugin offers /{name}.")))
}

pub(super) fn start_fresh(agent: &mut Agent, events: &Sender<Msg>, prompt: &str) -> Result<String, String> {
    agent.new_session()?;
    let path = agent.session.display_path();
    let _ = events.send(Msg::Agent(Event::SessionStarted { id: agent.session.id.clone(), path }));
    let _ = events.send(Msg::FreshPrompt(prompt.into()));
    agent.pursue(prompt, &mut |event| {
        let _ = events.send(Msg::Agent(event));
    })
}

/// The notice /workspace shows: the result of add or remove, then the list.
pub(super) fn workspace(agent: &mut Agent, args: &str) -> String {
    workspace_result(agent, args).unwrap_or_else(|error| error)
}

pub(super) fn workspace_result(agent: &mut Agent, args: &str) -> Result<String, String> {
    let changed = match args.split_once(' ').map(|(action, path)| (action, path.trim())) {
        Some(("add", path)) if !path.is_empty() => agent.add_dir(path).map(|notice| notice + "\n"),
        Some(("remove", path)) if !path.is_empty() => agent.remove_dir(path).map(|notice| notice + "\n"),
        None if args.is_empty() || args == "list" => Ok(String::new()),
        _ => return Err("Usage: /workspace [add <path> | remove <path> | list]".into()),
    }?;
    let dirs: Vec<String> = agent.extra_dirs.iter().map(|dir| format!("  {}", dir.display())).collect();
    let list = if dirs.is_empty() { "No extra directories. Add one with /workspace add <path>.".to_string() } else { format!("Extra directories:\n{}", dirs.join("\n")) };
    Ok(format!("{changed}{list}"))
}

pub(super) fn settle_model(agent: &mut Agent, settings: &mut Settings, failures: Vec<String>) -> Msg {
    let model = agent.settle_model(settings).map(|swapped| (settings.model.clone(), swapped));
    Msg::ModelSettled { model, failures, restored_effort: None }
}

pub(super) fn spawn_update(home: PathBuf, channel: String, events: Sender<Msg>) {
    std::thread::spawn(move || {
        let notice = match crate::update::install_latest(&channel) {
            Ok(Some(version)) => match crate::service::restart_if_installed(&home) {
                Ok(_) => format!("Updated to v{version}. Restart agent to use it."),
                Err(error) => format!("Updated to v{version}. Restart agent to use it. The listener still runs the old release: {error}"),
            },
            Ok(None) => return,
            Err(error) => format!("Update failed: {error}"),
        };
        let _ = events.send(Msg::Agent(Event::Notice(notice)));
    });
}

/// /reload installs a newer release first, so the server it execs runs it. The new server shows the result.
fn update_for_reload(home: &Path, channel: &str) -> String {
    let current = env!("CARGO_PKG_VERSION");
    if !crate::update::enabled() {
        return format!("Reloaded v{current}, a local build that does not update itself.");
    }
    match crate::update::install_now(channel, &|_| ()) {
        Ok(None) => format!("Reloaded v{current}, the newest release."),
        Ok(Some(version)) => match crate::service::restart_if_installed(home) {
            Ok(_) => format!("Reloaded on v{version}, updated from v{current}."),
            Err(error) => format!("Reloaded on v{version}, updated from v{current}. The listener still runs the old release: {error}"),
        },
        Err(error) => format!("Reloaded v{current}; the update failed: {error}"),
    }
}

fn reload_command(agent: &Agent, settings: &Settings, trust_for_run: Option<&Path>, notice: &str) -> Result<std::process::Command, String> {
    let exe = crate::process::own_program()?;
    #[allow(clippy::disallowed_methods, reason = "exec replaces this server, which keeps its session and stdio, where process::command would setsid it")]
    let mut command = std::process::Command::new(exe);
    command.current_dir(&agent.cwd).args(reload_args(&agent.session.id, settings, &agent.cwd, trust_for_run, agent.started_by.as_deref(), agent.delegated, notice));
    Ok(command)
}

/// The same session, model, effort and mode; the rest a resume restores from the session file.
pub(super) fn reload_args(session: &str, settings: &Settings, cwd: &Path, trust_for_run: Option<&Path>, started_by: Option<&str>, delegated: bool, notice: &str) -> Vec<String> {
    let mode = match settings.permission_mode {
        Mode::Ask => "--ask",
        Mode::AcceptEdits => "--accept-edits",
        Mode::Auto => "--auto",
        Mode::FullAccess => "--full-access",
    };
    let mut args: Vec<String> = ["serve", "--resume", session, "--model", &settings.model, "--thinking", &settings.thinking, mode, "--placed", notice].map(String::from).to_vec();
    // A different session may have revoked a saved grant. Read saved trust again at startup.
    if trust_for_run.is_some_and(|root| root == crate::agent::prompt::trust_root(cwd)) && settings.trusts(cwd) {
        args.push("--trust".into());
    }
    if let Some(started_by) = started_by {
        args.extend(["--started-by".into(), started_by.into()]);
    }
    if delegated {
        args.push("--delegated".into());
    }
    args
}

/// One thread per command, so a long-running entry such as a dev server does not hold back the rest.
pub(super) fn spawn_on_start(commands: Vec<String>, events: Sender<Msg>) {
    for command in commands {
        let events = events.clone();
        std::thread::spawn(move || {
            let output = crate::process::Shell::active().command(&command, true).and_then(|mut sh| sh.output().map_err(|e| e.to_string()));
            let failure = match output {
                Ok(output) if output.status.success() => return,
                Ok(output) => tail(&String::from_utf8_lossy(&output.stderr)),
                Err(e) => e,
            };
            let _ = events.send(Msg::Agent(Event::Notice(format!("on_start \"{command}\" failed: {failure}"))));
        });
    }
}

/// `install apply` restarts the proxy, so a reinstall at start can fail the first request or two.
pub(super) fn spawn_headroom_sync(home: PathBuf, env: std::collections::BTreeMap<String, String>, events: Sender<Msg>) {
    std::thread::spawn(move || {
        if let Err(error) = crate::headroom::sync(&home, &env) {
            let _ = events.send(Msg::Agent(Event::Notice(format!("headroom sync failed: {}", tail(&error)))));
        }
    });
}

pub(super) fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    lines[lines.len().saturating_sub(5)..].join("\n")
}
