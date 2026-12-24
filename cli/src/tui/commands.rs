use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum MidTurn {
    /// Leaves the conversation alone, so it runs mid-turn too. What needs the agent itself, as settings and /context do,
    /// goes to the worker, which takes it before the next model request (`Inbox::run_waiting`).
    Runs,
    /// Changes the conversation or is a prompt: waits in `queued_commands` and runs when the turn ends.
    Waits,
}

/// Built-in commands: pi's wording for pi's commands, fx's for the ones taken from fx.
pub(super) const BUILTIN_COMMANDS: &[(&str, MidTurn, &str)] = &[
    ("help", MidTurn::Runs, "Show available slash commands"),
    ("clear", MidTurn::Waits, "Start a fresh conversation"),
    ("new", MidTurn::Waits, "Alias of /clear"),
    ("resume", MidTurn::Runs, "Resume a saved session"),
    ("rename-title", MidTurn::Runs, "Rename the current session"),
    ("rename", MidTurn::Runs, "Alias of /rename-title"),
    ("rewind", MidTurn::Waits, "Go back to an earlier prompt: restore code, conversation or both, or summarize from there"),
    ("rename-title-ai", MidTurn::Runs, "Name the session again from its first prompt"),
    ("clone", MidTurn::Waits, "Duplicate the current session at the current position"),
    ("branch", MidTurn::Waits, "Alias of /clone: continue in a copy, the original stays as it was"),
    ("import", MidTurn::Waits, "<file.jsonl>: Resume a session agent's /export wrote; not Claude Code logs, text or settings"),
    ("export", MidTurn::Runs, "[path]: Write this session to a new file: .jsonl for /import (default), .md for plain text"),
    ("workspace", MidTurn::Runs, "[add <path> | remove <path> | list]: Extra directories this session also works in"),
    ("add-dir", MidTurn::Runs, "<path>: Alias of /workspace add <path>"),
    ("cd", MidTurn::Waits, "<path>: Move this session to another directory, keeping the conversation"),
    ("pwd", MidTurn::Runs, "Show the working directory"),
    ("model", MidTurn::Runs, "[search]: Select model"),
    ("settings", MidTurn::Runs, "Open settings menu"),
    ("config", MidTurn::Runs, "Search and change settings, or set one: /config theme=light"),
    ("theme", MidTurn::Runs, "Pick colors for a dark or light terminal, or a color-blind or 16-color one, and the code highlighting theme"),
    ("permissions", MidTurn::Runs, "[mode]: Pick the mode, and list, add and delete allow, ask and deny rules and this session's grants"),
    ("approvals", MidTurn::Runs, "Alias of /permissions"),
    ("auto-review", MidTurn::Runs, "List calls the auto-mode reviewer denied; <n> allows one once, <n> session for the session"),
    ("thinking", MidTurn::Runs, "[level]: Pick or set reasoning effort"),
    ("effort", MidTurn::Runs, "[level]: Pick or set reasoning effort"),
    ("init", MidTurn::Waits, "Explore the repo and create or update AGENTS.md; ~/.agents/prompts/init.md overrides the prompt"),
    ("memory", MidTurn::Runs, "Review instruction sources and imports, manage memory and notes"),
    ("code-mode", MidTurn::Runs, "Turn Code mode on or off: the model writes one script for many tool calls"),
    ("fast", MidTurn::Runs, "Step speed, or on (fast), off (standard), ultrafast; quicker output, billed higher, on models that offer it"),
    ("ponytail", MidTurn::Runs, "<off | lite | full | ultra>: Set the ponytail level"),
    ("caveman", MidTurn::Runs, "<off | full | ultra | wenyan>: Set the caveman level"),
    ("voice", MidTurn::Runs, "[settings]: Dictate in any language with whisper.cpp, Enter to stop; settings picks the model and language"),
    ("context", MidTurn::Runs, "Show what fills the context window and how well it caches"),
    ("context-window", MidTurn::Runs, "<100k to 1M | auto>: Set this model's context window"),
    ("copy", MidTurn::Runs, "[n]: Copy the last agent message, or the nth latest, to clipboard"),
    ("copy-session-path", MidTurn::Runs, "Copy this session's file path to clipboard for another session to read"),
    ("session", MidTurn::Runs, "Show the session id, file and context use"),
    ("status", MidTurn::Runs, "Show version, session, model, account, permissions, MCP servers and context"),
    ("hotkeys", MidTurn::Runs, "Show all keyboard shortcuts"),
    ("raw", MidTurn::Runs, "Toggle raw mode (disable mouse capture for native terminal selection)"),
    ("vim", MidTurn::Runs, "Toggle Vim editing mode for the composer"),
    ("statusline", MidTurn::Runs, "[toggle <item> | command <cmd> | reset]: Configure status corner items or custom status line command"),
    ("hooks", MidTurn::Runs, "List configured lifecycle hooks (PreToolUse, PostToolUse, UserPromptSubmit, Stop, ...) and before_tool rules"),
    ("sandbox", MidTurn::Runs, "[off | workspace-write | read-only | network on|off]: Configure OS sandbox for shell commands"),
    ("keybindings", MidTurn::Runs, "Open ~/.agents/keybindings.json in your editor and reload on save"),
    ("terminal-setup", MidTurn::Runs, "[apply]: Check or install Shift+Enter newline and Option-as-Meta setup for this terminal"),
    ("compact", MidTurn::Waits, "[note]: Summarize older messages"),
    ("handoff", MidTurn::Waits, "[next task]: Summarize this conversation and continue in a fresh session"),
    ("plan", MidTurn::Waits, "[task | export [file] | implement | exit]: Plan mode, read-only until you pick what to do with the plan; ~/.agents/prompts/plan.md overrides the prompt"),
    ("code-review", MidTurn::Waits, "[ref | a..b | PR number]: Review a change for the bugs it introduces, by the rules in REVIEW.md; ~/.agents/prompts/code-review.md overrides the prompt"),
    (
        "eval-builder",
        MidTurn::Waits,
        "[reviewer]: Test /code-review on past changes that introduced a bug, then tune REVIEW.md; reviewer tests the auto-mode reviewer on saved tool calls; ~/.agents/prompts/eval-builder.md and eval-reviewer.md override the prompts",
    ),
    ("todos", MidTurn::Runs, "Show and edit the todo list"),
    ("plugins", MidTurn::Runs, "Install, enable and disable plugins"),
    ("skills", MidTurn::Runs, "Enable and disable skills"),
    ("trust", MidTurn::Runs, "Load this project's settings, skills and prompts and run its edit hooks"),
    ("untrust", MidTurn::Runs, "Stop loading this project's settings, skills and prompts and running its edit hooks"),
    ("reload", MidTurn::Runs, "Install a newer release if there is one and restart this session in place: skills, settings, plugins, MCP servers, AGENTS.md and CLAUDE.md load again"),
    ("reload-skills", MidTurn::Runs, "Read skills and prompts from disk again, without restarting the session"),
    ("mcp", MidTurn::Runs, "Manage MCP servers or import from Claude Code and Codex with /mcp import global|project"),
    ("usage", MidTurn::Runs, "Show token usage, cost and subscription limits"),
    ("cost", MidTurn::Runs, "Alias of /usage"),
    ("stats", MidTurn::Runs, "Show sessions and tokens over time"),
    ("release-notes", MidTurn::Runs, "Link the release notes of this version"),
    ("history", MidTurn::Runs, "Search previous prompts"),
    ("changes", MidTurn::Runs, "List files changed in this session and show their diffs"),
    ("git", MidTurn::Runs, "Show a sidebar of every repository and worktree here and their uncommitted changes"),
    ("diff", MidTurn::Runs, "Alias of /git: uncommitted changes, untracked files included"),
    ("skill-usage", MidTurn::Runs, "Show how often each skill was used, least used first"),
    ("rtk", MidTurn::Runs, "Show rtk token savings"),
    ("tasks", MidTurn::Runs, "Show background shells, subagent runs and scheduled tasks"),
    ("agents", MidTurn::Runs, "[new <name> | edit <name>]: List custom Markdown subagents (.agents/agents, .claude/agents), create or edit one"),
    ("ps", MidTurn::Runs, "Alias of /tasks"),
    ("workflows", MidTurn::Runs, "Show workflow runs: progress, pause, stop, save as a command"),
    ("goal", MidTurn::Runs, "[objective | pause | resume | stop | done]: Set a goal the agent keeps working toward, or manage it"),
    ("btw", MidTurn::Runs, "<question>: Ask a side question without touching the session"),
    ("worktree", MidTurn::Runs, "[name]: Move this session to a git worktree or remove one: pick one, or name a branch to open or create"),
    ("login", MidTurn::Runs, "Add a Claude or ChatGPT account or an API key"),
    ("logout", MidTurn::Runs, "Remove a saved account"),
    ("account", MidTurn::Runs, "Show accounts and their usage; pick one to use until it reaches the switch threshold"),
    ("detach", MidTurn::Runs, "Close this terminal's view and leave the session running; `agent attach` returns to it"),
    ("attach", MidTurn::Runs, "Show the running sessions: switch this terminal to one, or stop it"),
    ("back", MidTurn::Runs, "Switch this terminal to the session that started this one with StartSession"),
    ("move", MidTurn::Waits, "<name>: Move this thread with its branch, commits and uncommitted changes to another computer and go on there"),
    ("env", MidTurn::Runs, "[name]: Pick, add or remove the computers sessions can run on, or start a new session on one; this one keeps running"),
    ("quit", MidTurn::Runs, "Quit agent"),
];

/// Where `/cd <args>` goes from `cwd`.
pub(super) fn cd_target(cwd: &Path, args: &str) -> Result<PathBuf, String> {
    match crate::process::canonicalize(crate::tools::hashline::resolve(cwd, args)) {
        Ok(path) if path.is_dir() => Ok(path),
        Ok(path) => Err(format!("{} is not a directory.", path.display())),
        Err(error) => Err(format!("Cannot open {args}: {error}")),
    }
}

pub(super) fn release_notes() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("agent {version}: {}/tag/v{version}\nAll releases: {}", crate::update::RELEASES, crate::update::RELEASES)
}

/// The own subagents `/agents` lists, in the terminal and in the window.
pub(super) fn agents_report(agents: &[crate::agent::agents::CustomAgent]) -> String {
    if agents.is_empty() {
        return "No custom subagents found in ~/.agents/agents, .agents/agents, ~/.claude/agents or .claude/agents. Create one with `/agents new <name>`.".into();
    }
    let row = |a: &crate::agent::agents::CustomAgent| {
        let status = if a.skipped_untrusted { " [skipped: untrusted project]" } else { "" };
        let tools = a.tools.as_ref().map(|t| format!(" tools:[{}]", t.join(","))).unwrap_or_default();
        let model = a.model.as_ref().map(|m| format!(" model:{m}")).unwrap_or_default();
        format!("- {} ({}){model}{tools}{status}: {}", a.name, a.source, a.description)
    };
    agents.iter().map(row).collect::<Vec<_>>().join("\n")
}

impl App {
    /// The lifecycle hooks and before_tool rules of this session, for the terminal's and the window's `/hooks`.
    pub(super) fn hooks_report(&self) -> String {
        let trusted = self.settings.trusts(&self.cwd);
        let hooks = crate::agent::hooks::HookConfig::load(&self.home, &self.cwd, trusted, &self.settings.hooks).entries;
        let mut lines: Vec<String> = hooks
            .iter()
            .map(|entry| {
                let matcher = if entry.matcher.is_empty() { "*" } else { &entry.matcher };
                let skipped = if entry.skipped_untrusted { " [skipped: untrusted project]" } else { "" };
                format!("- {} [{matcher}] ({}){skipped}: {}", entry.event, entry.source, entry.command)
            })
            .collect();
        lines.extend(self.settings.before_tool.iter().map(|rule| format!("- before_tool [{}]: {}", rule.matches, rule.command)));
        if lines.is_empty() { "No lifecycle hooks configured in settings.json or .claude/settings.json.".into() } else { lines.join("\n") }
    }

    pub(super) fn custom_agents(&self) -> Vec<crate::agent::agents::CustomAgent> {
        crate::agent::agents::load(&self.home, &self.cwd, self.settings.trusts(&self.cwd), &self.settings.conflict_priority)
    }

    /// Keep the terminal and window help in registry order. Completions also include aliases,
    /// bundled workflows and each individual skill, template and profile.
    pub(super) fn command_help(&self) -> String {
        let mut lines: Vec<String> = self.slash_commands.iter().map(|(name, description)| format!("/{name:<14}\t{description}")).collect();
        let mut seen = self.slash_commands.iter().map(|(name, _)| name.clone()).collect::<HashSet<_>>();
        seen.insert("exit".into());
        let saved = self.saved_workflows.iter().filter(|saved| saved.path.is_some()).map(|saved| (saved.meta.name.clone(), saved.meta.description.clone()));
        for (name, description) in self.plugins.commands().into_iter().chain(saved) {
            if seen.insert(name.clone()) {
                lines.push(format!("/{name:<14}\t{}", controls::command_description(&description)));
            }
        }
        lines.push(format!("/{:<14}\trun a skill ({} loaded)", "skill:<name>", self.enabled_skills().count()));
        lines.push(format!("/{:<14}\trun a prompt ({} loaded)", "prompt:<name>", self.templates.len()));
        lines.push(format!("/{:<14}\tturn a skill profile on or off ({} defined)", "profile:<name>", self.settings.skill_profiles.len()));
        format!("{} commands\n{}", lines.len(), lines.join("\n"))
    }

    pub(super) fn stop_requested_modes(&mut self, text: &str) {
        // Like the official hooks, the phrase turns the mode off and still reaches the model.
        let (stop_ponytail, stop_caveman) = modes::stopped_by(text.trim());
        if stop_ponytail || stop_caveman {
            self.update_settings(|s| {
                if stop_ponytail {
                    s.ponytail = "off".into();
                }
                if stop_caveman {
                    s.caveman = "off".into();
                }
            });
        }
    }

    /// Claude Code's send now: waiting messages reach the model at once. A running command or subagent moves to the background; anything else is interrupted.
    pub(super) fn send_waiting_now(&mut self) {
        while self.queued_commands.front().is_some_and(|(text, _, _)| !is_command(text)) {
            let input = self.queued_commands.pop_front().expect("checked above");
            self.steering.lock().unwrap().push(input);
        }
        let commands_wait = !self.queued_commands.is_empty();
        if !commands_wait && self.steering.lock().unwrap().is_empty() {
            return;
        }
        if (commands_wait || self.abort.load(Ordering::Relaxed) || !self.move_to_background()) && !self.abort.swap(true, Ordering::Relaxed) {
            self.hint = None;
            self.system("agent", "Interrupting to send now...");
        }
    }

    /// Ctrl+B: the running foreground command or subagent goes on in the background; false when none runs. A request
    /// left without one would send the next command there.
    pub(super) fn move_to_background(&mut self) -> bool {
        // Only a call this process started has `started`; a replayed one without a result is not running. The user's own
        // `!cmd` has nowhere to go on: only the model's calls have terminals.
        let running = self
            .entries
            .iter()
            .any(|entry| matches!(&entry.item, Item::Tool { id, name, result: None, started: Some(_), .. } if name == "Agent" || (name == "Bash" && !id.starts_with(crate::agent::USER_BASH))));
        if running {
            self.background_request.store(true, Ordering::Relaxed);
        }
        self.hint = Some((if running { MOVING_TO_BACKGROUND } else { NOTHING_TO_MOVE }.into(), Instant::now()));
        running
    }

    /// `flip` sends a mid-turn message the other way than `mid_turn` says.
    pub(super) fn submit(&mut self, text: String, flip: bool) {
        if let Err(error) = self.check_handoff_input(&text, false) {
            return self.push(Item::Error(error));
        }
        if self.pending_control.is_some() {
            self.queued_commands.push_back((text, std::mem::take(&mut self.images), None));
            return;
        }
        self.scroll = 0;
        // A side question and /goal pause work mid-turn, so they skip the steering queue.
        if let Some(question) = command_args(&text, "/btw") {
            self.open_btw(question);
            return;
        }
        if let Some(args) = command_args(&text, "/goal") {
            self.goal_command(args);
            return;
        }
        // Only the switch itself runs mid-turn: a task is a prompt, and a ready plan's menu can clear the conversation.
        if let Some(args) = command_args(&text, "/plan")
            && (self.working.is_none() || matches!(args, "" | "exit") && !matches!(*self.plan.lock().unwrap(), Plan::Ready(_)))
        {
            self.plan_command(args);
            return;
        }
        let local = command_args(&text, "/exit").is_some() || BUILTIN_COMMANDS.iter().any(|(name, mid_turn, _)| *mid_turn == MidTurn::Runs && command_args(&text, &format!("/{name}")).is_some());
        // Plugin commands can carry secrets such as tokens, so they never become steering text.
        let plugin = self.plugins.commands().iter().any(|(name, _)| command_args(&text, &format!("/{name}")).is_some());
        if self.working.is_some() && !local && !plugin {
            self.cancel_move_proposal();
            // Text typed after a waiting prompt waits behind it, or steering would reach the model first.
            let queued = (self.settings.mid_turn == "queued") != flip;
            if is_command(&text) || queued || !self.queued_commands.is_empty() {
                // The images travel with their text, so an image pasted for the next prompt starts again at #1.
                self.queued_commands.push_back((text, std::mem::take(&mut self.images), None));
            } else {
                // All of them, in order: Alt+Up maps image n back to `[Image #n]`.
                let images = std::mem::take(&mut self.images);
                self.steering.lock().unwrap().push((text, images, None));
            }
            return;
        }
        let trimmed = text.trim();
        // pi's shell escape: `!cmd` runs and adds its output to the next prompt, `!!cmd` runs without that.
        if let Some(rest) = text.strip_prefix('!') {
            let keep = !rest.starts_with('!');
            let command = rest.trim_start_matches('!').trim();
            if !command.is_empty() {
                self.start(Command::Bash { command: command.to_string(), keep });
            }
            return;
        }
        self.stop_requested_modes(trimmed);
        let (name, args) = trimmed.strip_prefix('/').map_or(("", ""), |rest| rest.split_once(' ').map_or((rest, ""), |(name, args)| (name, args.trim())));
        // Claude Code's and Codex's names for the same commands.
        let name = match name {
            "effort" => "thinking",
            "new" => "clear",
            "rename" => "rename-title",
            "branch" => "clone",
            "approvals" => "permissions",
            "cost" => "usage",
            "diff" => "git",
            "ps" => "tasks",
            name => name,
        };
        match name {
            "quit" | "exit" => self.quit = true,
            "detach" => self.detach(),
            "attach" => self.open_running(),
            "back" => self.back_to_starter(),
            "env" => self.switch_environment(args),
            "move" => self.move_thread(args),
            "compact" => {
                let status = "Compacting context...";
                self.system("compact", status);
                self.start(Command::Compact(Some(args.to_string()).filter(|focus| !focus.is_empty())));
                self.stream.status(status);
            }
            "handoff" => {
                self.system("handoff", "Summarizing for a fresh session...");
                self.start(Command::Handoff(Some(args.to_string()).filter(|goal| !goal.is_empty())));
            }
            "clear" => {
                if !self.allow_plan_exit() {
                    return;
                }
                self.entries.truncate(self.header_len);
                self.context_tokens = 0;
                self.reset_effort();
                self.start(Command::Clear);
            }
            "rewind" => _ = self.commands.send(Command::RewindPoints),
            "rename-title" if args.is_empty() => self.push(Item::Error("Usage: /rename-title <name>".into())),
            "rename-title" => {
                self.rename(args);
            }
            "rename-title-ai" => self.ask_agent(Command::RenameTitle),
            "clone" => self.start(Command::Clone),
            "import" if args.is_empty() => self.push(Item::Error("Usage: /import <file.jsonl>, a file agent's /export wrote. Its first line is {\"type\":\"session\",\"id\":...}.".into())),
            "import" => self.start(Command::Import(crate::tools::hashline::resolve(&self.cwd, args))),
            "export" => {
                let out = if args.is_empty() { format!("session-{}.jsonl", self.session_id) } else { args.to_string() };
                self.ask_agent(Command::Export(crate::tools::hashline::resolve(&self.cwd, &out)));
            }
            "workspace" => self.ask_agent(Command::Workspace(args.to_string())),
            "add-dir" => self.ask_agent(Command::Workspace(format!("add {args}"))),
            "pwd" => self.system("pwd", self.cwd.display().to_string()),
            "cd" if args.is_empty() => self.push(Item::Error("Usage: /cd <path>".into())),
            "cd" => match cd_target(&self.cwd, args) {
                Ok(path) => self.start(Command::Worktree(path)),
                Err(error) => self.push(Item::Error(error)),
            },
            "status" => self.open_settings_tab(0),
            "stats" => self.open_settings_tab(3),
            "release-notes" => self.system("release-notes", release_notes()),
            "model" => self.open_models(Setting::Model, args, ModelsBack::Close),
            "thinking" => self.effort_command(args),
            "fast" => {
                let speed = match args {
                    "" => step(&SPEEDS, &self.settings.speed.as_str(), true),
                    "on" => "fast",
                    "off" => "standard",
                    speed if SPEEDS.contains(&speed) => speed,
                    _ => return self.push(Item::Error(format!("Usage: /fast [on|off|{}]", SPEEDS.join("|")))),
                }
                .to_string();
                self.update_settings(|s| s.speed = speed);
                self.system("fast", format!("Speed: {}", self.settings.speed));
            }
            "memory" => {
                match args {
                    "on" | "off" => self.update_settings(|s| s.memory_mode = args == "on"),
                    "" => return self.open_memory(),
                    _ => return self.push(Item::Error("Usage: /memory [on|off]".into())),
                }
                self.system("memory", if self.settings.memory_mode { "Memory mode on" } else { "Memory mode off" });
            }
            "code-mode" => {
                self.update_settings(|s| s.code_mode = !s.code_mode);
                self.system("code-mode", if self.settings.code_mode { "Code mode on" } else { "Code mode off" });
            }
            "ponytail" | "caveman" if args.is_empty() => {
                let (level, levels) = if name == "ponytail" { (&self.settings.ponytail, PONYTAIL_LEVELS) } else { (&self.settings.caveman, CAVEMAN_LEVELS) };
                self.system(name, format!("{level}. Levels: {}", levels.join(", ")));
            }
            "ponytail" if PONYTAIL_LEVELS.contains(&args) => {
                self.update_settings(|s| s.ponytail = args.to_string());
                self.system(name, format!("Level set to {args}"));
            }
            "caveman" if CAVEMAN_LEVELS.contains(&args) => {
                self.update_settings(|s| s.caveman = args.to_string());
                self.system(name, format!("Level set to {args}"));
            }
            "ponytail" => self.push(Item::Error(format!("Unknown ponytail level {args}. Levels: {}", PONYTAIL_LEVELS.join(", ")))),
            "caveman" => self.push(Item::Error(format!("Unknown caveman level {args}. Levels: {}", CAVEMAN_LEVELS.join(", ")))),
            "auto-review" if self.auto_denials.is_empty() => self.system("auto-review", "The auto-mode reviewer has denied no calls in this session."),
            "auto-review" if args.is_empty() => {
                let denials: Vec<String> = self.auto_denials.iter().rev().enumerate().map(|(n, request)| format!("{}. {}: {}", n + 1, request.kind.label(), request.brief())).collect();
                self.system("auto-review", format!("{}\nAllow one with /auto-review <n> (once) or /auto-review <n> session", denials.join("\n")));
            }
            "auto-review" => {
                let (number, scope) = args.split_once(' ').map_or((args, ""), |(number, scope)| (number, scope.trim()));
                match number.parse::<usize>() {
                    Ok(n @ 1..) if n <= self.auto_denials.len() && matches!(scope, "" | "once" | "session") => self.allow_denied(self.auto_denials.len() - n, scope == "session"),
                    _ => self.push(Item::Error(format!("Usage: /auto-review <1-{}> [once|session]", self.auto_denials.len()))),
                }
            }
            "permissions" if args.is_empty() => self.open_permissions(),
            "sandbox" => {
                if args.is_empty() {
                    self.system("sandbox", crate::tools::sandbox::status_report(&self.settings.sandbox, &self.cwd));
                } else if let Some(rest) = args.strip_prefix("network") {
                    match rest.trim() {
                        "on" | "allow" | "true" => {
                            self.update_settings(|s| s.sandbox.network = true);
                            self.system("sandbox", crate::tools::sandbox::status_report(&self.settings.sandbox, &self.cwd));
                        }
                        "off" | "block" | "deny" | "false" => {
                            self.update_settings(|s| s.sandbox.network = false);
                            self.system("sandbox", crate::tools::sandbox::status_report(&self.settings.sandbox, &self.cwd));
                        }
                        _ => self.push(Item::Error("Usage: /sandbox network <on|off>".into())),
                    }
                } else if let Some(mode) = crate::tools::sandbox::Mode::parse(args) {
                    self.update_settings(|s| s.sandbox.mode = mode);
                    self.system("sandbox", crate::tools::sandbox::status_report(&self.settings.sandbox, &self.cwd));
                } else {
                    self.push(Item::Error(format!("Unknown sandbox mode `{args}`. Use: {}", crate::tools::sandbox::MODES.join(", "))));
                }
            }
            "permissions" => match Mode::parse(args) {
                Some(mode) => {
                    self.update_settings(|s| s.permission_mode = mode);
                    self.system("permissions", format!("mode set to {}", mode.label()));
                }
                None => self.push(Item::Error(unknown_mode(args))),
            },
            "settings" | "config" if args.is_empty() => self.open_settings_tab(CONFIG_TAB),
            "settings" | "config" => self.config_command(args),
            "todos" => self.panel = Some(Panel::Todos { index: 0 }),
            "plugins" => self.panel = Some(Panel::Plugins { index: 0, confirm: false }),
            "skills" => self.panel = Some(Panel::Skills { query: Editor::new(), index: 0 }),
            "trust" => self.set_trust(true),
            "untrust" => self.set_trust(false),
            "reload" => self.reload(),
            "reload-skills" => self.reload_skills(),
            "mcp" if !args.is_empty() => match self.mcp.prepare_import(args) {
                Ok(import) => self.panel = Some(Panel::McpImport { import, index: 0 }),
                Err(error) => self.push(Item::Error(error)),
            },
            "mcp" => self.panel = Some(Panel::Mcp { index: 0, confirm: false }),
            "changes" => self.ask_agent(Command::Changes),
            "git" => self.open_git_sidebar(),
            "context" => self.ask_agent(Command::Context),
            "history" => self.open_history(),
            "usage" => self.open_settings_tab(USAGE_TAB),
            "skill-usage" => self.skill_usage(),
            "rtk" => self.rtk_gain(),
            "tasks"
                if self.terminals.lock().unwrap().list.is_empty()
                    && self.subagents.lock().unwrap().list.is_empty()
                    && self.started_sessions.is_empty()
                    && self.crons.lock().unwrap().jobs().is_empty() =>
            {
                self.system("tasks", "No background tasks yet. The agent starts them with Bash run_in_background, Agent, StartSession, CronCreate or ScheduleWakeup.");
            }
            "agents" => {
                let defs = self.custom_agents();
                let mut parts = args.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some("new"), Some(name)) => match crate::agent::agents::create_template(&self.home, name) {
                        Ok(path) => {
                            let display = path.display().to_string();
                            self.system("agents", format!("Created {display}; opening in editor."));
                            self.ask_terminal(json!({"edit": {"path": display}}));
                        }
                        Err(e) => self.push(Item::Error(e)),
                    },
                    (Some("edit"), Some(name)) => match defs.iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
                        Some(agent) => self.ask_terminal(json!({"edit": {"path": agent.path.display().to_string()}})),
                        None => self.push(Item::Error(format!("No custom agent named `{name}`."))),
                    },
                    _ => {
                        let hint = if defs.is_empty() { "" } else { "\n\nUse `/agents new <name>` or `/agents edit <name>`." };
                        self.system("agents", agents_report(&defs) + hint);
                    }
                }
            }
            "tasks" => {
                let tab = self.pill_tabs().first().copied().unwrap_or(if self.subagents.lock().unwrap().list.is_empty() { TaskTab::Shells } else { TaskTab::Agents });
                self.open_tasks(tab);
            }
            "workflows" => self.open_workflows(),
            "login" => self.panel = Some(Panel::Login(login::Login::Kind { index: 0, providers: self.plugins.providers() })),
            "theme" => self.panel = Some(Panel::Settings { row: Setting::Theme, query: None, focus: SettingsFocus::List }),
            "voice" if args == "settings" => self.panel = Some(Panel::Settings { row: Setting::VoiceModel, query: None, focus: SettingsFocus::List }),
            "voice" => match voice::start(&self.home, &self.settings.voice_model, &self.settings.voice_language) {
                Ok(recording) => self.recording = Some(recording),
                Err(e) => self.push(Item::Error(e)),
            },
            "logout" | "account" if self.client.accounts().is_empty() => self.system(name, "No accounts. Add one with /login."),
            "logout" | "account" => {
                self.panel = Some(Panel::Accounts { logout: name == "logout", query: Editor::new(), index: 0 });
                self.refresh_usage_in_background();
            }
            "worktree" => {
                if let Err(error) = self.worktree(args) {
                    self.push(Item::Error(error));
                }
            }
            "context-window" if args.is_empty() => self.system("context-window", format!("{}. Set 100k to 1M or auto for this model, per provider in /settings", tokens(self.context_window()))),
            "context-window" if args == "auto" => {
                let Some(key) = self.loaded_model_key() else { return };
                self.update_settings(|s| {
                    s.context_windows.remove(&key);
                });
                self.system("context-window", format!("Back to {}", tokens(self.context_window())));
            }
            "context-window" => match parse_context_window(args) {
                Some(window) => {
                    let Some(key) = self.loaded_model_key() else { return };
                    self.system("context-window", format!("Set {key} to {}", tokens(window)));
                    self.update_settings(|s| {
                        s.context_windows.insert(key, window);
                    });
                }
                None => self.push(Item::Error(format!("Context window must be 100k to 1M, got {args}"))),
            },
            "copy" => {
                let Some(n) = args.parse::<usize>().ok().filter(|n| *n > 0).or(args.is_empty().then_some(1)) else {
                    return self.push(Item::Error("Usage: /copy [n], n = 1 for the latest agent message".into()));
                };
                let answer = self.answers().nth(n - 1);
                match answer {
                    Some(answer) if n == 1 => self.copy(&answer, Copied::Line("Copied last agent message to clipboard".into())),
                    Some(answer) => self.copy(&answer, Copied::Line(format!("Copied agent message {n} from the end to clipboard"))),
                    None if n == 1 => self.push(Item::Error("No agent message to copy yet.".into())),
                    None => self.push(Item::Error(format!("There are fewer than {n} agent messages."))),
                }
            }
            "copy-session-path" => {
                let Some(path) = self.session_path.clone() else {
                    return self.push(Item::Error("This session is not saved, so there is no file to share.".into()));
                };
                self.copy(&path, Copied::Line(format!("Copied {path}")));
            }
            "session" => {
                let info = format!("{}\n{}", self.session_id, self.session_details());
                self.system("session", info);
            }
            "hotkeys" => self.push(Item::Lines(hotkeys_lines(&self.keymap))),
            "raw" => {
                self.raw_mode = !self.raw_mode;
                self.ask_terminal(json!({"raw_mouse": self.raw_mode}));
                let msg = if self.raw_mode { "Raw mode on: mouse capture disabled for native terminal selection. Run `/raw` again to re-enable." } else { "Raw mode off: mouse capture re-enabled." };
                self.system("raw", msg);
            }
            "vim" => {
                let enable = self.settings.editor_mode != "vim";
                let next = if enable { "vim" } else { "normal" };
                self.update_settings(|s| s.editor_mode = next.into());
                self.editor.set_vim_mode(editor::VimMode::Insert);
                self.system("vim", if enable { "Vim mode on (Esc enters NORMAL, i/a/o returns to INSERT)." } else { "Vim mode off." });
            }
            "hooks" => self.system("hooks", self.hooks_report()),
            "statusline" => {
                let trimmed = args.trim();
                if let Some(item) = trimmed.strip_prefix("toggle ").map(str::trim) {
                    if !statusline::DEFAULT_ITEMS.contains(&item) {
                        self.push(Item::Error(format!("Unknown status item `{item}`. Valid: {}.", statusline::DEFAULT_ITEMS.join(", "))));
                    } else {
                        let name = item.to_string();
                        self.update_settings(|s| {
                            if let Some(pos) = s.status_items.iter().position(|i| i == &name) {
                                s.status_items.remove(pos);
                            } else {
                                s.status_items.push(name.clone());
                            }
                        });
                        self.system("statusline", format!("Status items: {}", self.settings.status_items.join(", ")));
                    }
                } else if let Some(cmd) = trimmed.strip_prefix("command ").map(str::trim) {
                    let cmd = cmd.to_string();
                    self.update_settings(|s| s.status_line_command = cmd.clone());
                    self.custom_status_lines.clear();
                    self.refresh_status_line();
                    self.system("statusline", if cmd.is_empty() { "Cleared custom status line command.".into() } else { format!("Set status line command: {cmd}") });
                } else if trimmed == "reset" {
                    self.update_settings(|s| {
                        s.status_items = statusline::DEFAULT_ITEMS.iter().map(|i| (*i).to_string()).collect();
                        s.status_line_command.clear();
                    });
                    self.custom_status_lines.clear();
                    self.system("statusline", "Reset status line to defaults.");
                } else {
                    let cmd = if !self.settings.status_line_command.is_empty() {
                        self.settings.status_line_command.clone()
                    } else if let Some(c) = statusline::claude_status_line_command(&self.home) {
                        format!("{c} (from ~/.claude/settings.json)")
                    } else {
                        "(none)".into()
                    };
                    self.system(
                        "statusline",
                        format!(
                            "Items: {} (available: {})\nCommand: {cmd}\nUsage: /statusline toggle <item> | /statusline command <cmd> | /statusline reset",
                            self.settings.status_items.join(", "),
                            statusline::DEFAULT_ITEMS.join(", ")
                        ),
                    );
                }
            }
            "keybindings" => match keybindings::Keymap::ensure_file(&self.home) {
                Ok(path) => {
                    let display = path.display().to_string();
                    self.system("keybindings", format!("Opening {display} (reloads on save)."));
                    self.ask_terminal(json!({"edit": {"path": display}}));
                }
                Err(err) => self.push(Item::Error(err)),
            },
            "terminal-setup" => {
                // The session server's own variables belong to the terminal that started it, maybe not the attached one.
                let client = self.clients.iter().find(|c| Some(c.id) == self.typing_client).or_else(|| self.clients.last());
                let term = terminal_setup::detect(|name| client.map_or_else(|| std::env::var(name).ok(), |client| client.env(name)));
                if args.trim().eq_ignore_ascii_case("apply") {
                    match terminal_setup::apply(&term, &self.home) {
                        Ok(msg) => self.system("terminal-setup", msg),
                        Err(err) => self.push(Item::Error(err)),
                    }
                } else {
                    self.system("terminal-setup", terminal_setup::plan(&term, &self.home));
                }
            }
            "help" => self.system("help", self.command_help()),
            "resume" => self.open_resume(),
            "code-review" => self.send_expanded(&text, crate::agent::prompt::expand_builtin(&self.templates, crate::agent::prompt::CODE_REVIEW, args)),
            "init" => self.send_expanded(&text, crate::agent::prompt::expand_builtin(&self.templates, crate::agent::prompt::INIT, args)),
            "eval-builder" => self.send_expanded(&text, crate::agent::prompt::expand_eval_builder(&self.templates, args)),
            skill
                if let Some(skill) = skill.strip_prefix("skill:")
                    && self.enabled_skills().any(|s| s.name == skill) =>
            {
                match crate::agent::prompt::expand_skill(trimmed, &self.skills) {
                    Ok(expanded) => {
                        if let Err(error) = skill_usage::record(&self.home.join(".agents"), skill, skill_usage::By::User, &self.cwd) {
                            self.push(Item::Error(error));
                        }
                        self.push(Item::User(text.clone()));
                        self.start_prompt(text, Some(expanded));
                    }
                    Err(error) => self.push(Item::Error(error)),
                }
            }
            name if let Some(profile) = name.strip_prefix("profile:") => self.toggle_profile(profile),
            name if self.plugins.commands().iter().any(|(command, _)| command == name) => {
                self.ask_agent(Command::Plugin(name.to_string(), args.to_string()));
            }
            name if let Some(template) = name.strip_prefix("prompt:").and_then(|name| self.templates.iter().find(|t| t.name == name)) => match crate::agent::prompt::expand_template(template, args) {
                Ok(expanded) => {
                    self.push(Item::User(expanded.clone()));
                    self.start_prompt(text, Some(expanded));
                }
                Err(error) => self.push(Item::Error(error)),
            },
            name if self.saved_workflows.iter().any(|saved| saved.meta.name == name) => {
                self.push(Item::User(text.clone()));
                self.start(Command::Prompt(workflow::command_prompt(name, args), Vec::new(), Some(PromptDisplay { text, attachments: Vec::new() })));
            }
            name if is_command_name(name) => self.push(Item::Error(format!("Unknown command /{name}. /help lists them."))),
            _ => {
                self.push(Item::User(text.clone()));
                let expanded = (self.ultracode || mentions_ultracode(&text)).then(|| format!("{text}\n\n{ULTRACODE_NOTE}"));
                self.start_prompt(text, expanded);
            }
        }
    }

    /// Sends what only the agent thread can answer. During a turn it answers between two requests to the model.
    fn ask_agent(&mut self, command: Command) {
        let _ = self.commands.send(command);
        if self.working.is_some() {
            self.hint = Some(("Runs after the current step".into(), Instant::now()));
        }
    }

    pub(super) fn rename(&mut self, title: &str) {
        let _ = self.commands.send(Command::Rename(title.to_string()));
        self.set_title(title);
        self.system("session", format!("Renamed to {title}"));
    }

    /// Grants `auto_denials[index]` once or for the session, by its exact grant key, and asks the model to retry it.
    pub(super) fn allow_denied(&mut self, index: usize, session: bool) {
        let request = self.auto_denials.remove(index);
        if session {
            self.grants.lock().unwrap().add(&request);
        } else {
            self.grants.lock().unwrap().add_once(&request);
        }
        let scope = if session { "for this session" } else { "once" };
        // Without the call's text: this prompt counts as the user's request for the reviewer, and the model wrote that text.
        self.submit(format!("I allowed the call the auto-mode reviewer denied, {scope}. Retry it exactly as before."), false);
    }

    /// Keep terminal image paths and expanded instructions out of a window's copy of the user's message.
    fn start_prompt(&mut self, typed: String, expanded: Option<String>) {
        let (images, attachments) = self.take_images(&typed);
        let display = (expanded.is_some() || !attachments.is_empty()).then(|| PromptDisplay { text: typed.clone(), attachments });
        self.start(Command::Prompt(expanded.unwrap_or(typed), images, display));
    }

    /// Shows `typed` as the user's message and sends the prompt it expanded to.
    fn send_expanded(&mut self, typed: &str, expanded: Result<String, String>) {
        match expanded {
            Ok(prompt) => {
                self.push(Item::User(typed.to_string()));
                self.start_prompt(typed.to_owned(), Some(prompt));
            }
            Err(error) => self.push(Item::Error(error)),
        }
    }

    /// /reload starts the binary on disk as this session's server (`reload_server` in main.rs); `handover` keeps its
    /// scheduled tasks, on Unix also its terminals and subagents, but a workflow's script runs in this process and would end.
    pub(super) fn check_reload(&self) -> Result<(), String> {
        if self.session_path.is_none() {
            return Err("This session is not saved, so a restart could not reopen it.".into());
        }
        let running = self.workflows.lock().unwrap().iter().filter(|run| run.is_running()).count();
        if running > 0 {
            return Err(format!("{running} workflows still run and a restart would end them. Stop them in /workflows, or wait, then /reload."));
        }
        // Windows has no exec: the new server gets a pid of its own, and this one's job ends every child it started.
        // After the workflows, whose agents are subagents too: only /workflows stops those.
        if cfg!(windows) && self.terminals.lock().unwrap().running() + self.subagents.lock().unwrap().running() > 0 {
            return Err("Background terminals or subagents still run, and on Windows a restart would end them. Stop them, or wait, then /reload.".into());
        }
        // The restarted server would not have them, and Msg::Reload refuses then anyway, after the turn was already cut.
        if !self.queued_commands.is_empty() || !self.steering.lock().unwrap().is_empty() {
            return Err("Messages wait for this turn and a restart would lose them. Alt+Up takes them back into the editor, or /reload once they ran.".into());
        }
        Ok(())
    }

    fn reload(&mut self) {
        if let Err(error) = self.check_reload() {
            self.push(Item::Error(error));
            return;
        }
        if self.working.is_some() {
            self.abort.store(true, Ordering::Relaxed);
            self.system("reload", "Interrupting the turn to restart...");
        }
        self.system("reload", if crate::update::enabled() { "Checking for a newer release..." } else { "Restarting..." });
        self.start(Command::Reload { settings: Box::new(self.settings.clone()), trust_for_run: self.trust_for_run.clone() });
    }

    /// /goal: no argument shows the goal, a keyword manages it, anything else sets a new goal and starts on it.
    pub(super) fn goal_command(&mut self, args: &str) {
        let mut slot = self.goal.lock().unwrap();
        if args.is_empty() {
            let text = slot.as_ref().map_or("No goal. Set one with /goal <objective>.".into(), Goal::summary);
            drop(slot);
            self.system("goal", text);
            return;
        }
        let change = match (args, slot.as_mut()) {
            ("pause" | "resume" | "stop" | "done", None) => None,
            // A finished goal is not running, and a pause would hide how it ended.
            ("pause", Some(goal)) if goal.finished() => {
                let text = format!("The goal is already {}.", goal.status.as_str());
                drop(slot);
                self.push(Item::Error(text));
                return;
            }
            ("pause", Some(goal)) => {
                goal.status = GoalStatus::Paused;
                Some(("Goal paused.", false))
            }
            ("resume", Some(goal)) => {
                goal.reopen();
                Some(("Goal resumed.", true))
            }
            ("done", Some(goal)) => {
                goal.complete_by_user();
                Some(("Goal marked done.", false))
            }
            ("stop", Some(_)) => {
                *slot = None;
                Some(("Goal stopped.", false))
            }
            (objective, _) => {
                *slot = Some(Goal::new(objective, None));
                Some(("Goal set.", true))
            }
        };
        let prompt = slot.as_ref().map(Goal::prompt);
        drop(slot);
        let Some((note, run)) = change else {
            self.push(Item::Error("No goal. Set one with /goal <objective>.".into()));
            return;
        };
        self.system("goal", note);
        let _ = self.commands.send(Command::SaveGoal);
        // A running turn picks the active goal up when it ends.
        if let Some(prompt) = prompt.filter(|_| run && self.working.is_none()) {
            self.push(Item::User(prompt.clone()));
            self.start(Command::Prompt(prompt, Vec::new(), None));
        }
    }

    /// /plan: no argument turns plan mode on, or off when it is on; a ready plan reopens its menu.
    /// Text starts planning on it through the plan prompt. A ready plan also takes `export [file]` and `implement`; `exit` leaves plan mode.
    pub(super) fn plan_command(&mut self, args: &str) {
        if (args == "exit" || args.is_empty() && *self.plan.lock().unwrap() == Plan::Drafting) && !self.allow_plan_exit() {
            return;
        }
        let ready = matches!(*self.plan.lock().unwrap(), Plan::Ready(_));
        match args.split_once(' ').map_or((args, ""), |(word, rest)| (word, rest.trim())) {
            ("exit", "") => {
                self.set_plan(Plan::Off);
                return self.system("plan", "Plan mode off.");
            }
            ("export", file) if ready => return self.export_plan(file),
            ("implement", "") if ready => return self.plan_action(0),
            _ => {}
        }
        if args.is_empty() {
            let current = self.plan.lock().unwrap().clone();
            match current {
                Plan::Off => {
                    self.set_plan(Plan::Drafting);
                    self.system("plan", "Plan mode on: read-only until you pick what to do with the plan.");
                }
                Plan::Drafting => {
                    self.set_plan(Plan::Off);
                    self.system("plan", "Plan mode off.");
                }
                Plan::Ready(_) => self.panel = Some(Panel::Plan { index: 0 }),
            }
            return;
        }
        let prompt = match crate::agent::prompt::expand_builtin(&self.templates, crate::agent::prompt::PLAN, args) {
            Ok(prompt) => prompt,
            Err(error) => return self.push(Item::Error(error)),
        };
        self.set_plan(Plan::Drafting);
        self.push(Item::User(format!("/plan {args}")));
        self.start_prompt(format!("/plan {args}"), Some(prompt));
    }

    pub(super) fn plan_action(&mut self, choice: usize) {
        self.panel = None;
        let Plan::Ready(_) = *self.plan.lock().unwrap() else { return };
        match choice {
            0 => self.panel = Some(Panel::PlanFresh { index: PLAN_FRESH_ROWS.len() - 1 }),
            1 => self.export_plan(""),
            _ => {
                self.set_plan(Plan::Drafting);
                self.system("plan", "Still planning. Say what to change.");
            }
        }
    }

    /// Clears the transcript and implements the ready plan in a new session with the picked model and thinking level.
    pub(super) fn start_fresh_plan(&mut self) {
        if self.stream.thread_limit().is_some() {
            return self.push(Item::Error("A limited thread cannot create a fresh session. Keep planning or review /move normal first.".into()));
        }
        if !self.allow_plan_exit() {
            return;
        }
        self.panel = None;
        let Plan::Ready(text) = self.plan.lock().unwrap().clone() else { return };
        self.set_plan(Plan::Off);
        self.entries.truncate(self.header_len);
        self.context_tokens = 0;
        let prompt = format!("Implement this plan:\n\n{text}");
        self.push(Item::User(prompt.clone()));
        self.start(Command::Fresh(prompt));
    }

    /// Sets plan mode and writes it to the session, so resuming it comes back in the same mode.
    pub(super) fn set_plan(&mut self, plan: Plan) {
        self.window_sessions.clear_permissions();
        *self.plan.lock().unwrap() = plan;
        let _ = self.commands.send(Command::SavePlan);
        self.refresh_controls(None);
    }

    /// Writes the ready plan to `file` under the cwd, or to `<TITLE>_PLAN.md` when `file` is empty.
    /// A failure keeps the plan ready so `/plan export <file>` can retry.
    pub(super) fn export_plan(&mut self, file: &str) {
        if !self.allow_plan_exit() {
            return;
        }
        let Plan::Ready(text) = self.plan.lock().unwrap().clone() else { return };
        let path = crate::tools::hashline::resolve(&self.cwd, &if file.is_empty() { plan_file_name(&text) } else { file.to_string() });
        // create_new: an existing file is the user's, never overwrite it.
        let written = std::fs::File::create_new(&path).and_then(|mut file| std::io::Write::write_all(&mut file, format!("{text}\n").as_bytes()));
        match written {
            Ok(()) => {
                self.set_plan(Plan::Off);
                self.system("plan", format!("Exported to {}", path.display()));
            }
            Err(error) => self.push(Item::Error(format!("Cannot export to {}: {error}. /plan export <file> writes it elsewhere.", path.display()))),
        }
    }

    pub(super) fn session_details(&self) -> String {
        let file = self.session_path.as_deref().unwrap_or("not saved");
        let window = self.context_window();
        let percent = self.context_tokens.saturating_mul(100).checked_div(window).unwrap_or(0);
        format!("File: {file}\nContext: {} of {} ({percent}%)", tokens(self.context_tokens), tokens(window))
    }

    /// pi's worktree extension: no name picks a worktree, or a branch to switch this checkout to; a name opens or creates that worktree.
    pub(super) fn worktree(&mut self, name: &str) -> Result<(), String> {
        self.check_handoff_input("/worktree", false)?;
        if name.is_empty() {
            self.panel = Some(Panel::Worktrees(WorktreesPanel::read(&self.cwd)?));
            return Ok(());
        }
        let (worktrees, _) = worktree::list(&self.cwd)?;
        let path = worktree::open(&self.cwd, &worktrees, name)?;
        self.start(Command::Worktree(path));
        Ok(())
    }
}

pub(super) fn unknown_mode(args: &str) -> String {
    format!("Unknown mode {args}. Modes: {}", MODES.map(Mode::label).join(", "))
}

/// Steering reaches the model as plain text and images, so commands wait for the turn to end and run then.
fn is_command(text: &str) -> bool {
    text.starts_with('!') || text.trim().strip_prefix('/').and_then(|rest| rest.split(' ').next()).is_some_and(is_command_name)
}

/// A path such as `/Users/me/a.rs why` goes to the model, so a name with a `/` is not a command.
fn is_command_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/')
}
