use super::*;

/// Only the session worker may change the agent's history or settle a model. A control never sends Msg::Done.
pub(in crate::tui) enum Work {
    SetOption(Choice, Box<Settings>),
    Rewind { nth: usize, scope: RewindScope, expected: Option<String> },
    Changes(String),
    Context { window: u64, last: Usage },
    Workspace(String),
    Worktree(workspace::Operation),
    Rename(Option<String>),
    Export(PathBuf),
    Plugin(String, String, Request),
    PluginSelect { plugin: String, run: u64, params: Value, request: Request },
    UpdatePlugin(String),
    Session(sessions::Branch),
    PrivateSession { session: String, clear: bool },
}

pub(in crate::tui) enum Choice {
    Model(String),
    SaveModel(String),
    Effort(String),
    Speed(String),
    CyberAccess(String),
    EffortPanel { model: Option<String>, level: String, source: &'static str, ultracode: bool, save: bool, save_model: bool },
    Mode(Mode),
    Plan,
}

impl Work {
    pub(in crate::tui) fn run(self, agent: &mut Agent, events: &Sender<Msg>, picked: Option<&(String, String)>) -> Result<Value, String> {
        match self {
            Work::UpdatePlugin(name) => {
                let update = crate::plugins::update(&agent.home, std::slice::from_ref(&name), &crate::plugins::fetch_from_main)?.pop().ok_or("The plugin is no longer installed.")?;
                let notice = privacy::masked(&update.notice());
                match update.outcome {
                    Ok(crate::plugins::Outcome::Copied { .. }) => {
                        let _ = events.send(Msg::PluginUpdated(name));
                    }
                    Ok(crate::plugins::Outcome::Newest) => {}
                    Ok(crate::plugins::Outcome::NoSource) | Err(_) => return Err(notice),
                }
                Ok(json!({"text":notice}))
            }
            Work::Session(operation) => {
                let transfer = matches!(operation, sessions::Branch::Handoff(_));
                let result = operation.create(agent);
                if transfer {
                    let state = crate::move_thread::public_state(agent.session.path.as_deref());
                    let _ = events.send(Msg::WindowTransfer(state));
                }
                result
            }
            Work::PrivateSession { session, clear } => {
                if agent.session.path.is_some() || agent.session.id != session {
                    return Err("The conversation changed. Choose the session operation again.".into());
                }
                if clear {
                    agent.new_session()?;
                    let _ = events.send(Msg::WindowCleared(agent.session.id.clone()));
                    Ok(json!({"text":"Started a fresh private conversation."}))
                } else {
                    agent.clone_session()?;
                    let _ = events.send(Msg::Cloned { id: agent.session.id.clone(), path: None });
                    Ok(json!({"text":"Continued in an unsaved copy."}))
                }
            }
            Work::Worktree(operation) => operation.run(agent, events).map_err(|why| privacy::masked(&why)),
            Work::Changes(args) => {
                let Some(files) = agent.changes()? else {
                    return Ok(json!({"text":"File snapshots are off outside a git repo."}));
                };
                if !args.is_empty() {
                    let path: String = serde_json::from_str(&args).map_err(|_| "Select a file from /changes.")?;
                    let file = files.iter().find(|file| file.path == path).ok_or("This file is no longer listed in /changes.")?;
                    return Ok(panel(format!("{}\n{}", file.path, privacy::masked(&file.diff)), vec![choice("Back to changes", "/changes")]));
                }
                let text = if files.is_empty() { "No files changed in this session.".into() } else { format!("{} files changed in this session.", files.len()) };
                let choices = files.into_iter().map(|file| choice(&file.path, format!("/changes {}", json!(file.path)))).collect();
                Ok(panel(text, choices))
            }
            Work::Context { window, last } => {
                let (split, instructions) = agent.context_split();
                let text = lines_text(&context_lines(split, &instructions, window, agent.usage, last));
                Ok(json!({"text":text}))
            }
            Work::Workspace(args) => {
                let text = crate::tui::worker::workspace_result(agent, &args)?;
                let _ = events.send(Msg::Workspace(agent.extra_dirs.clone()));
                let choices = agent.extra_dirs.iter().map(|dir| choice(format!("Remove {}", dir.display()), format!("/workspace remove {}", dir.display()))).collect();
                Ok(panel(text, choices))
            }
            Work::Rename(name) => {
                let title = agent.rename_session(name)?;
                let _ = events.send(Msg::Agent(Event::Titled(title.clone())));
                Ok(json!({"text":format!("Renamed to {title}")}))
            }
            Work::Export(out) => {
                let path = out.display().to_string();
                let label = if path.contains(char::is_control) { "[private path]".into() } else { privacy::masked(&path) };
                agent.export_session(&out).map_err(|reason| {
                    let reason = reason.replace(&path, &label);
                    if reason.ends_with(" exists.") {
                        format!("{reason} The file was left unchanged. Choose a new export path.")
                    } else if privacy::sensitive(&reason) {
                        "Could not export the session. Check the file permissions and choose a new path.".into()
                    } else {
                        reason
                    }
                })?;
                Ok(json!({"text":format!("Exported to {label}")}))
            }
            Work::PluginSelect { plugin, run, mut params, request } => {
                let viewer = crate::plugins::Viewer::Window { client: request.client, request: request.id };
                params["context"] = agent.plugin_context();
                if agent.plugins.select(&plugin, params, run, viewer) { Ok(json!({"text":"Selection sent."})) } else { Err("The plugin is unavailable. Open its panel again.".into()) }
            }
            Work::Plugin(name, args, request) => {
                let viewer = crate::plugins::Viewer::Window { client: request.client, request: request.id };
                plugin_reply(crate::tui::worker::plugin_command(agent, &name, &args, picked, viewer))
            }
            Work::SetOption(mut choice, mut settings) => {
                let description = match &mut choice {
                    Choice::Speed(speed) => {
                        agent.speed.clone_from(speed);
                        format!("Speed: {speed}")
                    }
                    Choice::CyberAccess(program) => {
                        agent.cyber_access.clone_from(program);
                        format!("Cyber Access: {program}")
                    }
                    Choice::Mode(mode) => {
                        agent.session.save_options(*mode, &agent.model, &agent.effort, Some(&Plan::Off))?;
                        *agent.permission_mode.lock().unwrap() = *mode;
                        *agent.plan.lock().unwrap() = Plan::Off;
                        format!("Mode set to {}.", mode.label())
                    }
                    Choice::Plan => {
                        let mode = *agent.permission_mode.lock().unwrap();
                        let mut plan = agent.plan.lock().unwrap().clone();
                        if plan == Plan::Off {
                            plan = Plan::Drafting;
                        }
                        agent.session.save_options(mode, &agent.model, &agent.effort, Some(&plan))?;
                        *agent.plan.lock().unwrap() = plan;
                        "Plan mode on. The agent explores the project without editing it.".into()
                    }
                    Choice::Model(_) | Choice::SaveModel(_) | Choice::Effort(_) | Choice::EffortPanel { .. } => {
                        let before = settings.clone();
                        let description = match &mut choice {
                            Choice::Model(id) | Choice::SaveModel(id) => {
                                settings.model = id.clone();
                                format!("Model set to {id}.")
                            }
                            Choice::EffortPanel { model, level, source, ultracode, .. } => {
                                if let Some(id) = model {
                                    settings.model.clone_from(id);
                                }
                                settings.thinking = level.clone();
                                if let Some(id) = model {
                                    format!("Model set to {id}. Effort: {level} ({source})")
                                } else {
                                    format!("Effort: {level} ({source}) · Ultracode: {}", if *ultracode { "on" } else { "off" })
                                }
                            }
                            Choice::Effort(level) => {
                                settings.thinking = level.clone();
                                format!("Effort set to {level}.")
                            }
                            _ => unreachable!(),
                        };
                        let (model, cheap_model) = crate::agent::settled_models(&settings, &agent.client.catalog())
                            .filter(|(model, _)| model.id == settings.model && usable(model))
                            .ok_or("The selected model is no longer available.")?;
                        // Another client can tighten permissions while a model is being picked.
                        settings.permission_mode = *agent.permission_mode.lock().unwrap();
                        agent.session.save_options(settings.permission_mode, &settings.model, &settings.thinking, None)?;
                        agent.apply(&settings, &model, &cheap_model);
                        let save_model = matches!(choice, Choice::SaveModel(_) | Choice::EffortPanel { save_model: true, .. });
                        let save_effort = matches!(choice, Choice::EffortPanel { save: true, .. });
                        if save_model || save_effort {
                            // Persist each explicit change independently of pins and concurrent permission changes.
                            let mut old = settings.clone();
                            if save_effort {
                                old.thinking = before.thinking;
                                if !settings.default_thinking.is_empty() {
                                    settings.default_thinking.clone_from(&settings.thinking);
                                }
                            }
                            if save_model {
                                old.model = before.model;
                            }
                            if let Err(error) = settings::save_edit(&agent.home, &old, &settings, save_effort) {
                                if let Choice::EffortPanel { source, save, .. } = &mut choice {
                                    *source = "session only";
                                    *save = false;
                                }
                                let _ = events.send(Msg::WindowOption(choice));
                                return Err(format!("Selection changed for this session only. Could not save the default: {error}"));
                            }
                        }
                        description
                    }
                };
                let _ = events.send(Msg::WindowOption(choice));
                Ok(json!({"text":description}))
            }
            Work::Rewind { nth, scope, expected } => {
                let point = agent.history.window_prompts().into_iter().nth(nth).ok_or("That prompt is no longer in the conversation.")?;
                if expected.is_some_and(|text| text != point.text) {
                    return Err("The conversation changed. Select the prompt to rewind again.".into());
                }
                let restores = matches!(scope, RewindScope::Both | RewindScope::Code);
                if restores
                    && let Some(tree) = &agent.snapshots
                    && crate::agent::peers::active(&agent.home).iter().any(|peer| peer.session != agent.session.id && !peer.cwd.is_empty() && tree.contains_checkout(Path::new(&peer.cwd)))
                {
                    return Err("Another active session uses this worktree. Revert and keep changes instead.".into());
                }
                let restored = match scope {
                    RewindScope::Both => agent.rewind(point.at)?,
                    RewindScope::Code => agent.restore_files_only(point.at)?,
                    RewindScope::Conversation => agent.forget_from(point.at).map(|()| None)?,
                    RewindScope::Summarize => agent.summarize_from(point.at).map(|()| None)?,
                };
                let mut note = if scope == RewindScope::Conversation { "Rewound the conversation. Files were left unchanged.".into() } else { rewind_note(scope, restored) };
                if restores && agent.snapshots.is_none() {
                    let skipped = skipped_repositories(&agent.cwd);
                    if !skipped.is_empty() {
                        note.push_str(&format!(" Skipped repositories: {}.", skipped.join(", ")));
                    }
                }
                let _ = events.send(Msg::Rewound { messages: agent.history.display_messages().into_owned(), context_tokens: agent.last_context_tokens, note: note.clone(), entry: None, scope });
                // As in the terminal, only a prompt that left the conversation goes back to the editor.
                let draft = matches!(scope, RewindScope::Both | RewindScope::Conversation).then_some(point.text);
                Ok(json!({"text":note, "draft":draft}))
            }
        }
    }
}

/// Match project discovery depth without following symlinks or reading checkout contents.
fn skipped_repositories(root: &Path) -> Vec<String> {
    let mut skipped = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || name == "node_modules" || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if path.join(".git").exists() {
                skipped.push(path.strip_prefix(root).unwrap_or(&path).to_string_lossy().escape_debug().to_string());
            } else if dir == root {
                dirs.push(path);
            }
        }
    }
    skipped.sort();
    if skipped.len() > 32 {
        let more = skipped.len() - 32;
        skipped.truncate(32);
        skipped.push(format!("and {more} more"));
    }
    skipped
}

pub(super) fn plugin_reply(result: Result<String, String>) -> Result<Value, String> {
    let text = privacy::masked(&result.map_err(|error| privacy::masked(&error))?);
    Ok(json!({"text":if text.is_empty() { "The plugin command finished." } else { &text }}))
}
