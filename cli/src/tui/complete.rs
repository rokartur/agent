use super::*;

impl App {
    pub(super) fn menu_matches(&self) -> Vec<(String, String)> {
        if let Some(query) = self.workspace_query() {
            return self.workspace_matches(query);
        }
        if let Some(query) = self.pr_query() {
            return list::search(self.pull_requests.iter().flatten().cloned(), query, |(number, title)| format!("{number} {title}"));
        }
        if let Some(query) = self.snippet_query() {
            let skills: Vec<_> = self.enabled_skills().map(|skill| (skill.name.clone(), skill.description.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
            return matching_commands(&skills, &format!("/{query}"));
        }
        match self.file_query() {
            Some(query) => self.listed_paths(query),
            None => {
                // A closed menu forgets its listing, so typing `@` again sees files created since.
                self.path_matches.take();
                let mut commands = self.commands_without_skills(self.plugins.commands());
                let skills: Vec<_> = self
                    .enabled_skills()
                    .map(|skill| {
                        let description = skill.description.split_whitespace().collect::<Vec<_>>().join(" ");
                        (format!("skill:{}", skill.name), with_hint(&skill.argument_hint, description))
                    })
                    .collect();
                if let Some(word) = self.skill_query() {
                    return matching_commands(&skills, &format!("/skill:{}", word.strip_prefix("skill:").unwrap_or(word)));
                }
                commands.extend(skills);
                let text = self.editor.text();
                let query = slash_query(&text, self.editor.before_cursor());
                let mut matches = matching_commands(&commands, query);
                if query.starts_with("/effort ") || query.starts_with("/thinking ") {
                    let efforts = self.efforts();
                    matches.retain(|(name, _)| name.split_once(' ').is_some_and(|(_, level)| efforts.levels.contains(&level)));
                }
                matches
            }
        }
    }

    pub(super) fn commands_without_skills(&self, plugins: Vec<(String, String)>) -> Vec<(String, String)> {
        let mut commands = self.slash_commands.clone();
        commands.extend(self.templates.iter().map(|template| (format!("prompt:{}", template.name), with_hint(&template.argument_hint, template.description.clone()))));
        commands.extend(self.settings.skill_profiles.keys().map(|profile| {
            let action = if self.settings.active_profiles.contains(profile) { "turn off" } else { "turn on" };
            (format!("profile:{profile}"), format!("{action} {}", self.profile_skills(profile)))
        }));
        commands.extend(plugins);
        commands.extend(self.saved_workflows.iter().map(|saved| (saved.meta.name.clone(), saved.meta.description.clone())));
        commands
    }

    /// The `@` token right before the cursor, without the `@`.
    pub(super) fn file_query(&self) -> Option<&str> {
        self.editor.before_cursor().rsplit(char::is_whitespace).next()?.strip_prefix('@')
    }

    /// The path typed after `/workspace add ` or `/workspace remove `, up to the cursor.
    pub(super) fn workspace_query(&self) -> Option<&str> {
        let before = self.editor.before_cursor();
        before.strip_prefix("/workspace add ").or_else(|| before.strip_prefix("/workspace remove "))
    }

    /// Remove offers the added directories; add offers directories, led by the typed one once it ends in `/` so Enter can add it.
    pub(super) fn workspace_matches(&self, query: &str) -> Vec<(String, String)> {
        if self.editor.before_cursor().starts_with("/workspace remove ") {
            return added_directories(&self.extra_dirs, query);
        }
        matching_directories(&self.cwd, query, self.listed_paths(query))
    }

    /// Redraws repeat every 80 ms while the agent works, so the listing runs once per typed query.
    /// Keyed by the text, not a `Path`: `..` and `../` compare equal as paths but list different entries.
    pub(super) fn listed_paths(&self, query: &str) -> Vec<(String, String)> {
        let mut cached = self.path_matches.borrow_mut();
        let key = format!("{}\n{query}", self.cwd.display());
        if cached.0 != key {
            *cached = (key, matching_paths(&self.cwd, query));
        }
        cached.1.clone()
    }

    /// A mid-text `/word` or a `$word`: both pick a skill to run.
    pub(super) fn skill_query(&self) -> Option<&str> {
        let before = self.editor.before_cursor();
        mid_text_skill(before).or_else(|| sigil_word(before, '$'))
    }

    /// A `:word` picks a skill whose body goes into the draft.
    pub(super) fn snippet_query(&self) -> Option<&str> {
        sigil_word(self.editor.before_cursor(), ':')
    }

    /// A `#word` picks a pull request of this repository.
    pub(super) fn pr_query(&self) -> Option<&str> {
        sigil_word(self.editor.before_cursor(), '#')
    }

    /// Lists pull requests in the background once a `#` menu opens; a closed menu forgets them so the next one is fresh.
    pub(super) fn load_pull_requests(&mut self) {
        if self.pr_query().is_none() {
            self.pull_requests = None;
            return;
        }
        if self.pull_requests.is_some() {
            return;
        }
        self.pull_requests = Some(Vec::new());
        let (cwd, events) = (self.cwd.clone(), self.events.clone());
        std::thread::spawn(move || {
            let _ = events.send(Msg::PullRequests(recent_pull_requests(&cwd)));
        });
    }

    /// Swaps the typed `#query` for `#N` and the pull request's title, body and diff as a pasted block.
    pub(super) fn accept_pull_request(&mut self, number: &str) {
        let attached = match pull_request_text(&self.cwd, &number[1..]) {
            Ok(text) => text,
            Err(error) => return self.push(Item::Error(error)),
        };
        let typed = self.pr_query().map_or(0, |query| query.chars().count() + 1);
        for _ in 0..typed {
            self.editor.backspace();
        }
        self.editor.insert(&format!("{number} "));
        self.editor.paste(&attached);
        self.editor.insert(" ");
        self.menu_index = 0;
    }

    /// Swaps the typed `:query` for the skill's body without its frontmatter.
    pub(super) fn accept_snippet(&mut self, name: &str) {
        let skill = self.skills.iter().find(|skill| skill.name == name).expect("the menu lists loaded skills");
        let content = match std::fs::read_to_string(&skill.path) {
            Ok(content) => content,
            Err(error) => return self.push(Item::Error(format!("Cannot read {}: {error}", skill.path.display()))),
        };
        let typed = self.snippet_query().map_or(0, |query| query.chars().count() + 1);
        for _ in 0..typed {
            self.editor.backspace();
        }
        self.editor.insert(crate::agent::prompt::without_frontmatter(&content));
        self.menu_index = 0;
    }

    /// The rest of the highlighted pick after the typed word, drawn dim after the cursor; None when the pick does not start with it.
    pub(super) fn completion_tail(&self) -> Option<String> {
        if !self.editor.at_end() {
            return None;
        }
        let matches = self.menu_matches();
        let pick = &matches.get(self.menu_index.min(matches.len().checked_sub(1)?))?.0;
        let word = self.editor.before_cursor().rsplit(char::is_whitespace).next()?;
        let unsigiled = word.strip_prefix(['/', '$', ':', '#', '@']).unwrap_or(word);
        let names = [pick.as_str(), pick.strip_prefix("skill:").unwrap_or(pick), pick.rsplit(' ').next().unwrap_or(pick)];
        for typed in [word, unsigiled] {
            if let Some(tail) = names.iter().find_map(|name| name.strip_prefix(typed).filter(|tail| !tail.is_empty())) {
                return Some(tail.to_string());
            }
        }
        None
    }

    pub(super) fn accept_skill(&mut self, name: &str) {
        let typed = self.skill_query().map_or(0, |word| word.chars().count() + 1);
        for _ in 0..typed {
            self.editor.backspace();
        }
        // Only a leading `/name` expands on submit, so the pick moves to the front.
        let text = self.editor.text();
        self.editor.set(&format!("/{name} {}", text.trim_start()));
        self.menu_index = 0;
    }

    /// Swaps the typed query for the path; a directory keeps the menu open for its entries.
    pub(super) fn accept_path(&mut self, path: &str) {
        let typed = self.file_query().or(self.workspace_query()).map_or(0, |query| query.chars().count());
        for _ in 0..typed {
            self.editor.backspace();
        }
        self.editor.insert(path);
        if !path.ends_with('/') {
            self.editor.insert(" ");
        }
        self.menu_index = 0;
    }

    /// Fills the editor with the selected command; commands without arguments run right away on Enter.
    /// A `/` typed in front of existing text keeps that text as the command's arguments, or in the editor for a command without them.
    pub(super) fn accept_slash(&mut self, run: bool) {
        let matches = self.menu_matches();
        let name = matches[self.menu_index.min(matches.len() - 1)].0.clone();
        let text = self.editor.text();
        let takes_args = (!run && matches!(name.as_str(), "thinking" | "effort"))
            || matches!(name.as_str(), "rename-title" | "btw" | "import" | "workspace add" | "workspace remove")
            // Typed in full, it shows the goal. A space first would open its arguments, where Enter pauses it.
            || (name == "goal" && !(run && text == "/goal"))
            || name.starts_with("prompt:")
            || name.starts_with("skill:")
            || self.saved_workflows.iter().any(|saved| saved.meta.name == name);
        let rest = text[slash_query(&text, self.editor.before_cursor()).len()..].trim().to_string();
        if takes_args {
            self.editor.set(&format!("/{name} {rest}"));
        } else if run || !rest.is_empty() {
            let command = format!("/{name}");
            self.editor.remember(&command);
            self.editor.set(&rest);
            self.save_history(&command);
            self.submit(command, false);
        } else {
            self.editor.set(&format!("/{name}"));
        }
    }

    pub(super) fn menu(&self, width: usize) -> Vec<Line> {
        let matches = self.menu_matches();
        if matches.is_empty() {
            return Vec::new();
        }
        let sigil = if self.snippet_query().is_some() {
            ":"
        } else if self.file_query().is_none() && self.workspace_query().is_none() && self.pr_query().is_none() {
            "/"
        } else {
            ""
        };
        let selected = self.menu_index.min(matches.len() - 1);
        let menu_rows = self.settings.menu_rows;
        let first = (selected + 1).saturating_sub(menu_rows);
        let mut rows = vec![Vec::new()];
        for (index, (name, description)) in matches.iter().enumerate().skip(first).take(menu_rows) {
            let is_selected = index == selected;
            let (marker, marker_style, name_style, desc_style) = if is_selected { ("  → ", OK, BRIGHT.bold(), BRIGHT) } else { ("    ", MUTED, MUTED, MUTED) };
            let label = format!("{sigil}{name}");
            let row = vec![span(marker, marker_style), span(format!("{label:<31} "), name_style), span(description.lines().next().unwrap_or_default(), desc_style)];
            rows.push(truncate(&row, width));
        }
        let remaining = matches.len().saturating_sub(first + menu_rows);
        if remaining > 0 {
            rows.push(vec![span(format!("    ↓ {remaining} more"), DIM)]);
        } else if matches.len() > menu_rows {
            rows.push(vec![span(format!("    {}/{}", selected + 1, matches.len()), DIM)]);
        }
        rows
    }
}

pub(super) fn matching_skills<'a>(skills: &'a [Skill], query: &str) -> Vec<&'a Skill> {
    list::search(skills, query, |skill| format!("{} {}", skill.name, skill.source.as_deref().unwrap_or_default()))
}

/// Accounts whose name or provider matches the query, see `list::search`.
pub(super) fn matching_accounts(accounts: Vec<AccountView>, query: &str) -> Vec<AccountView> {
    list::search(accounts, query, |a| format!("{} {}", a.name, a.provider))
}

/// The prompts in scope that match `query`, each repeated prompt once at its best-ranked place.
pub(super) fn matching_prompts<'a>(entries: &'a [history::Entry], query: &str, in_scope: impl Fn(&history::Entry) -> bool) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    let matches = list::search(entries.iter().filter(|entry| in_scope(entry)), query, |entry| entry.prompt.clone());
    matches.into_iter().map(|entry| entry.prompt.as_str()).filter(|prompt| seen.insert(*prompt)).collect()
}

/// What the slash menu completes: the `/word` up to the cursor when the cursor sits in the text's first word, else the whole text.
pub(super) fn slash_query<'a>(text: &'a str, before_cursor: &'a str) -> &'a str {
    if text.starts_with(before_cursor) && !before_cursor.contains(char::is_whitespace) { before_cursor } else { text }
}

/// A `/word` right before the cursor with text in front of it, without the `/`: there the menu offers only skills.
/// A shell line and a path like `/tmp/x` open no menu.
pub(super) fn mid_text_skill(before: &str) -> Option<&str> {
    let word = before.rsplit(char::is_whitespace).next()?;
    let name = word.strip_prefix('/')?;
    let in_front = before[..before.len() - word.len()].trim();
    (!in_front.is_empty() && !before.starts_with('!') && !name.contains('/')).then_some(name)
}

/// The `<sigil>word` right before the cursor, without the sigil. A shell line and a word holding a path or another sigil open no menu.
pub(super) fn sigil_word(before: &str, sigil: char) -> Option<&str> {
    let name = before.rsplit(char::is_whitespace).next()?.strip_prefix(sigil)?;
    (!before.starts_with('!') && !name.contains(['/', '$', ':', '#', '@'])).then_some(name)
}

/// The repository's 30 newest pull requests as `#N` and title; empty when `gh` fails, as outside a GitHub repository.
fn recent_pull_requests(cwd: &Path) -> Vec<(String, String)> {
    let Ok(output) = crate::process::command("gh").args(["pr", "list", "--state", "all", "--limit", "30", "--json", "number,title,state"]).current_dir(cwd).output() else { return Vec::new() };
    let list: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap_or_default();
    list.iter().map(|pr| (format!("#{}", pr["number"]), format!("{} · {}", pr["title"].as_str().unwrap_or_default(), pr["state"].as_str().unwrap_or_default().to_lowercase()))).collect()
}

fn pull_request_text(cwd: &Path, number: &str) -> Result<String, String> {
    let gh = |args: &[&str]| -> Result<String, String> {
        let output = crate::process::command("gh").args(args).current_dir(cwd).output().map_err(|error| format!("gh: {error}"))?;
        if !output.status.success() {
            return Err(format!("gh {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let view: Value = serde_json::from_str(&gh(&["pr", "view", number, "--json", "title,body,url"])?).map_err(|error| format!("gh pr view {number}: {error}"))?;
    let diff = gh(&["pr", "diff", number])?;
    Ok(format!(
        "Pull request #{number}: {}\n{}\n\n{}\n\n```diff\n{}\n```",
        view["title"].as_str().unwrap_or_default(),
        view["url"].as_str().unwrap_or_default(),
        view["body"].as_str().unwrap_or_default(),
        diff.trim_end()
    ))
}

fn with_hint(hint: &Option<String>, description: String) -> String {
    match hint {
        Some(hint) => format!("{hint} {description}"),
        None => description,
    }
}

/// Commands matching a typed `/name`: prefix matches first, then names containing it. Past the name, its known arguments.
pub(super) fn matching_commands(commands: &[(String, String)], text: &str) -> Vec<(String, String)> {
    let Some(query) = text.strip_prefix('/') else { return Vec::new() };
    if let Some((name, arg)) = query.split_once(' ') {
        return matching_args(name, arg);
    }
    let query = query.to_lowercase();
    let (mut matches, mut inner, mut fuzzy) = (Vec::new(), Vec::new(), Vec::new());
    for command in commands {
        if command.0.starts_with(&query) {
            matches.push(command.clone());
            continue;
        }
        match list::search_rank(&command.0, &query) {
            Some(0) => inner.push(command.clone()),
            Some(_) => fuzzy.push(command.clone()),
            None => {}
        }
    }
    matches.extend(inner);
    matches.extend(fuzzy);
    matches
}

/// Fixed argument values of `name` starting with `arg`, as whole `name value` entries so accepting one fills or runs the command.
pub(super) fn matching_args(name: &str, arg: &str) -> Vec<(String, String)> {
    let values: Vec<(&str, &str)> = match name {
        "thinking" | "effort" => THINKING_LEVELS.iter().map(|level| (*level, "")).collect(),
        "ponytail" => PONYTAIL_LEVELS.iter().map(|level| (*level, "")).collect(),
        "caveman" => CAVEMAN_LEVELS.iter().map(|level| (*level, "")).collect(),
        "voice" => vec![("settings", "Pick the model and language")],
        "mcp" => vec![("import global", "Import user servers from Claude Code and Codex"), ("import project", "Import servers for this project from Claude Code and Codex")],
        "permissions" => MODES.iter().map(|mode| (mode.label(), mode.description())).collect(),
        "goal" => vec![("pause", "Pause the goal"), ("resume", "Resume the goal"), ("stop", "Stop the goal"), ("done", "Mark the goal done")],
        "plan" => vec![
            ("export", "Write the ready plan to <TITLE>_PLAN.md or the file named after it"),
            ("implement", "Pick model and effort, then implement the ready plan in a new session"),
            ("exit", "Leave plan mode, dropping a ready plan"),
        ],
        "eval-builder" => vec![("reviewer", "Test the auto-mode reviewer on saved tool calls")],
        "context-window" => vec![("auto", "Drop this model's override")],
        "workspace" => vec![("add", "Add a directory"), ("remove", "Remove an added directory"), ("list", "List the added directories")],
        _ => return Vec::new(),
    };
    let arg = arg.to_lowercase();
    let mut matches = Vec::new();
    for (value, description) in values {
        if value.starts_with(&arg) {
            matches.push((format!("{name} {value}"), description.to_string()));
        }
    }
    matches
}

pub(super) fn added_directories(extra_dirs: &[PathBuf], query: &str) -> Vec<(String, String)> {
    let added = extra_dirs.iter().map(|dir| dir.display().to_string());
    // Windows lists `C:\notes` and also takes `C:/notes`.
    let query = if cfg!(windows) { query.replace('/', "\\") } else { query.to_string() };
    added.filter(|dir| dir.starts_with(&query)).map(|dir| (dir, String::new())).collect()
}

pub(super) fn matching_directories(cwd: &Path, query: &str, entries: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut dirs = Vec::new();
    if query.ends_with(std::path::is_separator) && crate::tools::hashline::resolve(cwd, query).is_dir() {
        dirs.push((query.to_string(), "this directory".to_string()));
    }
    dirs.extend(entries.into_iter().filter(|(path, _)| path.ends_with('/')));
    dirs
}

/// Entries of the query's directory whose names start with its last part, directories first with a trailing `/`.
/// A dotfile matches with or without its dot typed; `.git` shows only once the dot is typed.
/// A query without a `/` also lists deeper paths whose names start with it, after the top-level ones.
pub(super) fn matching_paths(cwd: &Path, query: &str) -> Vec<(String, String)> {
    let (dir, prefix) = query.split_at(query.rfind(std::path::is_separator).map_or(0, |slash| slash + 1));
    let Ok(entries) = std::fs::read_dir(crate::tools::hashline::resolve(cwd, dir)) else { return Vec::new() };
    let prefix = prefix.to_lowercase();
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let undotted = lower.strip_prefix('.').unwrap_or(&lower);
        if !(lower.starts_with(&prefix) || undotted.starts_with(&prefix)) || (name == ".git" && !prefix.starts_with('.')) {
            continue;
        }
        let is_dir = entry.path().is_dir();
        paths.push((!is_dir, format!("{dir}{name}{}", if is_dir { "/" } else { "" })));
    }
    paths.sort();
    if dir.is_empty() && !prefix.is_empty() {
        paths.extend(nested_paths(cwd, &prefix));
    }
    paths.into_iter().map(|(_, path)| (path, String::new())).collect()
}

/// Paths below the top level whose names start with `prefix`, from `fd` so ignored trees like target/ stay out.
/// fd is killed after 150 ms, so a huge tree (a home directory takes 7 s) lists nothing deeper instead of freezing typing.
pub(super) fn nested_paths(cwd: &Path, prefix: &str) -> Vec<(bool, String)> {
    let mut fd = crate::process::tool_command("fd");
    fd.args(["--color=never", "--ignore-case", "--glob", "--hidden", "--exclude=.git", "--min-depth=2", "--max-results=50", "--path-separator=/"]).current_dir(cwd);
    fd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let Ok(mut child) = fd.arg(format!("{{{prefix}*,.{prefix}*}}")).spawn() else { return Vec::new() };
    let started = Instant::now();
    while child.try_wait().is_ok_and(|status| status.is_none()) {
        // Tests get longer: a loaded 3-core CI runner took over 150 ms to start fd.
        if started.elapsed() > Duration::from_millis(if cfg!(test) { 5000 } else { 150 }) {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let Ok(output) = child.wait_with_output() else { return Vec::new() };
    if !output.status.success() {
        return Vec::new();
    }
    let mut paths: Vec<(bool, String)> = String::from_utf8_lossy(&output.stdout).lines().map(|path| (!path.ends_with('/'), path.to_string())).collect();
    paths.sort();
    paths
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // The test starts itself again; no TUI shares its terminal.
#[test]
fn deeper_files_are_listed_when_fd_is_on_path() {
    // In a process of its own per PATH: changing this one's would race the other tests.
    if let Some(dir) = std::env::var_os("AGENT_TEST_FD_IN") {
        println!("listed: {:?}", nested_paths(Path::new(&dir), "needle"));
        return;
    }
    let dir = std::env::temp_dir().join(format!("agent-fd-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src/empty")).unwrap();
    std::fs::write(dir.join("src/needle.txt"), "").unwrap();
    let listed = |path: std::ffi::OsString| {
        let name = concat!(module_path!(), "::deeper_files_are_listed_when_fd_is_on_path").split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap()).args([name, "--exact", "--nocapture"]).env("AGENT_TEST_FD_IN", &dir).env("PATH", path).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8_lossy(&output.stdout).contains(r#"listed: [(true, "src/needle.txt")]"#)
    };
    let found = listed(std::env::var_os("PATH").unwrap());
    let without = listed(dir.join("src/empty").into());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(found);
    // On macOS Homebrew's folder counts as on PATH.
    assert!(!without || cfg!(target_os = "macos") && Path::new("/opt/homebrew/bin/fd").exists());
}
