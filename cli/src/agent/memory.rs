use super::{Agent, Event, permissions, prompt};
use crate::settings::ContextSource;
use std::path::{Path, PathBuf};
use wyhash_final4::{WyHash64, generics::WyHashVariant};

/// Claude Code's load limit, so both load the same part of a shared index. It counts UTF-16 units, not bytes,
/// after leaving out frontmatter and comments, and shows the 25,000 units as 24.4KB.
const INDEX_UNITS: usize = 25_000;
const INDEX_LINES: usize = 200;

/// How much of one `MEMORY.md` the model gets.
#[derive(Clone, Debug, PartialEq)]
pub struct Index {
    /// Below the home folder as `~/…`.
    pub path: String,
    pub lines: usize,
    /// UTF-16 units, the characters of most text.
    pub units: usize,
    /// Whole lines the model gets; 0 when the first line alone is over the limit and only its start fits.
    pub loaded: usize,
}

impl Index {
    pub fn truncated(&self) -> bool {
        self.loaded < self.lines
    }

    /// `155 of 158 lines loaded, 25438 characters (limit: 200 lines, 25000 characters)`, or the size alone when all of it fits.
    pub fn summary(&self) -> String {
        let Self { lines, units, loaded, .. } = self;
        let plural = if *lines == 1 { "" } else { "s" };
        if !self.truncated() {
            return format!("{lines} line{plural}, {units} characters");
        }
        let part = if *loaded == 0 { "only the start of line 1".into() } else { format!("{loaded} of {lines} lines") };
        format!("{part} loaded, {units} characters (limit: {INDEX_LINES} lines, {INDEX_UNITS} characters)")
    }
}

impl Agent {
    /// Loads the indexes when a new session, another project or other settings left them unread, so a too large one is reported before the first message.
    pub fn check_memory(&mut self, emit: &mut dyn FnMut(Event)) {
        if self.memory_indexes.lock().unwrap().is_none() {
            self.refresh_memory(emit);
        }
    }

    pub(super) fn forget_memory(&mut self) {
        self.memory_notes.clear();
        *self.memory_indexes.lock().unwrap() = None;
    }

    /// Refresh the request-only copy so a new session, a project switch or an edit uses the current indexes.
    /// Reports an index when it goes over the load limit, not again while it stays there.
    pub(super) fn refresh_memory(&mut self, emit: &mut dyn FnMut(Event)) {
        if !self.memory_mode {
            return self.forget_memory();
        }
        self.memory_notes.clear();
        let before = self.memory_indexes.lock().unwrap().clone().unwrap_or_default();
        let dirs = Directories::new(&self.home, &self.cwd);
        let mut loaded = Vec::new();
        let mut indexes = Vec::new();
        let mut warnings = Vec::new();
        for (_, dir) in dirs.active(self.context_source) {
            let Ok(path) = crate::process::canonicalize(dir.join("MEMORY.md")) else { continue };
            if !path.starts_with(dir) || !path.is_file() || loaded.contains(&path) {
                continue;
            }
            let input = serde_json::json!({"file_path": path});
            if self.check_permission(None, "Read", &input, &[], emit).is_some() {
                continue;
            }
            if let Some((notes, index)) = read_index(&path, &self.home) {
                self.memory_notes.push_str(&format!("\n\nFrom {}:\n{notes}", path.display()));
                if index.truncated() && !before.iter().any(|old| old.path == index.path && old.truncated()) {
                    warnings.push(Event::Notice(format!("[memory] {} is over the load limit: {}. Shorten its entries or move detail into topic files.", index.path, index.summary())));
                }
                loaded.push(path);
                indexes.push(index);
            }
        }
        // Before the warnings: the terminal can draw /status as soon as it gets one.
        *self.memory_indexes.lock().unwrap() = Some(indexes);
        warnings.into_iter().for_each(emit);
    }
}

/// The start of the index up to the load limit, cut after a whole line.
fn read_index(path: &Path, home: &Path) -> Option<(String, Index)> {
    let bytes = std::fs::read(path).ok()?;
    let text = prompt::clean(&String::from_utf8_lossy(&bytes));
    if text.is_empty() {
        return None;
    }
    // Not `lines()`: the `\r` of a CRLF ending counts toward the size.
    let lines: Vec<&str> = text.split('\n').collect();
    let mut used = 0;
    let fits = |line: &&&str| {
        used += line.encode_utf16().count();
        let fits = used <= INDEX_UNITS;
        used += 1;
        fits
    };
    let loaded = lines.iter().take(INDEX_LINES).take_while(fits).count();
    let mut notes = lines[..loaded].iter().map(|line| line.trim_end_matches('\r')).collect::<Vec<_>>().join("\n");
    if loaded == 0 {
        let mut used = 0;
        notes.extend(lines[0].chars().take_while(|c| {
            used += c.len_utf16();
            used <= INDEX_UNITS
        }));
    }
    let index = Index { path: below_home(path, home), lines: lines.len(), units: text.encode_utf16().count(), loaded };
    if index.truncated() {
        notes.push_str("\n[Memory index truncated. Use Read for the rest.]");
    }
    Some((notes, index))
}

/// `path` with the home folder as `~`, also when `path` is resolved and `home` goes through a link.
pub(crate) fn below_home(path: &Path, home: &Path) -> String {
    let real = crate::process::canonicalize(home).unwrap_or_else(|_| home.to_owned());
    match path.strip_prefix(home).or_else(|_| path.strip_prefix(real)) {
        Ok(local) => Path::new(if cfg!(windows) { "%USERPROFILE%" } else { "~" }).join(local).display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

pub(crate) struct Directories {
    global: PathBuf,
    project: PathBuf,
    claude: PathBuf,
}

impl Directories {
    pub fn new(home: &Path, cwd: &Path) -> Self {
        let home = crate::process::canonicalize(home).unwrap_or_else(|_| home.to_owned());
        let project = prompt::project_root(cwd);
        let claude_key = claude_project_key(&prompt::trust_root(&project).to_string_lossy());
        // The user can keep their global configuration in dotfiles and symlink it into HOME.
        let config_dir = |name| {
            let path = home.join(name);
            crate::process::canonicalize(&path).unwrap_or(path)
        };
        Self { global: config_dir(".agents").join("memory"), project: project.join(".agents/memory"), claude: config_dir(".claude").join("projects").join(claude_key).join("memory") }
    }

    pub(crate) fn active(&self, source: ContextSource) -> impl Iterator<Item = (&'static str, &Path)> {
        [("Global", self.global.as_path(), source.agents()), ("Project", self.project.as_path(), source.agents()), ("Claude Code project", self.claude.as_path(), source.claude())]
            .into_iter()
            .filter(|(_, _, enabled)| *enabled)
            .map(|(scope, dir, _)| (scope, dir))
    }

    pub fn instructions(&self, source: ContextSource) -> String {
        let mut section = String::from(
            "\n<memory>\nThe session includes available MEMORY.md indexes as reference notes. Use Read for relevant topic files. Save and update notes in the directories listed below. Use the global directory for cross-project preferences when available. Keep indexes current, keep notes concise and omit secrets.",
        );
        for (scope, dir) in self.active(source) {
            section.push_str(&format!("\n{scope}: {}", dir.display()));
        }
        section.push_str("\n</memory>");
        section
    }

    pub fn allows(&self, files: &[PathBuf], source: ContextSource) -> bool {
        !files.is_empty()
            && files.iter().all(|file| {
                let Some(target) = permissions::real_path(file) else { return false };
                // Compare the resolved target to the intended directories, so a redirected memory directory cannot grant its destination.
                self.active(source).any(|(_, root)| target.strip_prefix(root).is_ok_and(|relative| !relative.as_os_str().is_empty() && !permissions::is_protected(relative)))
            })
    }
}

/// Claude Code replaces non-ASCII-alphanumeric UTF-16 units with '-' and shortens long keys with Bun.hash in base 36.
fn claude_project_key(path: &str) -> String {
    let mut key: String = path.encode_utf16().map(|unit| u8::try_from(unit).ok().filter(u8::is_ascii_alphanumeric).map_or('-', char::from)).collect();
    if key.len() > 200 {
        key.truncate(200);
        key.push('-');
        key.push_str(&crate::process::base36(WyHash64::with_seed(0).hash(path.as_bytes())));
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Agent, Client, Mode, Session, edit_hooks};
    use serde_json::json;

    #[test]
    fn claude_project_names_match_the_cli() {
        assert_eq!(claude_project_key("/home/me/my_app.🦀"), "-home-me-my-app---");
        assert_eq!(claude_project_key(&"/deep".repeat(42)), format!("{}-337ovbl4ukr2j", "-deep".repeat(40)));
    }

    #[test]
    fn memory_mode_reads_and_updates_only_the_current_memory_stores_without_asking() {
        let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-memory-mode-{}", std::process::id()));
        let project = home.join("project");
        let cwd = project.join("src");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir(project.join(".git")).unwrap();
        let mut settings = crate::settings::load(&home).unwrap();
        settings.permission_mode = Mode::Ask;
        settings.memory_mode = false;
        let session = Session::start(&home.join("sessions"), false, &cwd, "m").unwrap();
        let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
        let global = home.join(".agents/memory/MEMORY.md");
        let write = |agent: &mut Agent, path: &Path| {
            let input = json!({"file_path": path, "content": "remember me"});
            let files = edit_hooks::edited_files("Write", &input, &agent.cwd, &agent.anchors);
            // Each attempt is a new turn; denying a permission aborts the previous one.
            agent.abort.store(false, std::sync::atomic::Ordering::Relaxed);
            let (output, failed) = agent.run_tool("write", "Write", &input, &files, &mut |_| {});
            if failed { Err(output) } else { Ok(()) }
        };
        assert!(!agent.cwd_section().contains("<memory>"));
        assert_eq!(write(&mut agent, &global).unwrap_err(), "The user denied this tool call.");
        agent.memory_mode = true;
        let key = claude_project_key(&project.to_string_lossy());
        for path in [&global, &project.join(".agents/memory/MEMORY.md"), &home.join(".claude/projects").join(key).join("memory/MEMORY.md")] {
            assert!(agent.cwd_section().replace('\\', "/").contains(&path.parent().unwrap().to_string_lossy().replace('\\', "/")));
            write(&mut agent, path).unwrap();
            let (output, failed) = agent.run_tool("read", "Read", &json!({"file_path": path}), &[], &mut |_| {});
            assert!(!failed && output.contains("remember me"), "{output}");
        }
        for path in [home.join(".agents/settings.json"), project.join(".claude/settings.json"), home.join(".claude/projects/other/memory/MEMORY.md")] {
            assert_eq!(write(&mut agent, &path).unwrap_err(), "The user denied this tool call.");
        }
        let dirs = Directories::new(&home, &project);
        for source in [ContextSource::Agents, ContextSource::Claude] {
            agent.context_source = source;
            agent.refresh_memory(&mut |_| {});
            assert_eq!(agent.memory_notes.matches("remember me").count(), if source.agents() { 2 } else { 1 });
            for (dir, selected) in [(&dirs.global, source.agents()), (&dirs.project, source.agents()), (&dirs.claude, source.claude())] {
                assert_eq!(agent.cwd_section().contains(&dir.display().to_string()), selected);
                assert_eq!(write(&mut agent, &dir.join("MEMORY.md")).is_ok(), selected);
            }
        }
        agent.context_source = ContextSource::Both;
        agent.permission_rules.deny.push("Write".into());
        assert!(write(&mut agent, &global).unwrap_err().contains("Denied by the permission rule"));
        agent.permission_rules.deny.clear();
        agent.permission_rules.ask.push("Write".into());
        assert_eq!(write(&mut agent, &global).unwrap_err(), "The user denied this tool call.");
        agent.permission_rules.ask.clear();
        agent.memory_mode = false;
        assert_eq!(write(&mut agent, &global).unwrap_err(), "The user denied this tool call.");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn memory_indexes_reach_the_first_request_and_follow_the_current_project() {
        let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-memory-requests-{}", std::process::id()));
        let project = home.join("project");
        let other = home.join("other");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let dirs = Directories::new(&home, &project);
        for (dir, text) in [(&dirs.global, "saved global note"), (&dirs.project, "saved project note"), (&dirs.claude, "---\nt: 1\n---\n<!-- hidden -->\nsaved Claude note @topic.md")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("MEMORY.md"), text).unwrap();
        }
        let reply = crate::agent::tests::anthropic_reply(None);
        let (client, requests) = crate::api::images::tests::fake_anthropic_client(&home, &[(200, reply.as_str()); 5]);
        let model = crate::api::models::Model { provider: "anthropic".into(), id: "claude-x".into(), context_window: 200_000, max_tokens: 8192, ..Default::default() };
        std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
        std::fs::write(home.join(".agents/cache/models.json"), crate::api::models::to_cache(&[model])).unwrap();
        assert!(client.load_cached_catalog("claude-x"));
        let settings = crate::settings::load(&home).unwrap();
        let session = Session::start(&home.join("sessions"), true, &project, "m").unwrap();
        let id = session.id.clone();
        let mut agent = Agent::new(client, &settings, home.clone(), project, session, home.join("sessions"), None);
        agent.model = "claude-x".into();
        agent.auto_compact = false;
        agent.tools = agent.tool_schemas();
        let ask = |agent: &mut Agent| {
            assert_eq!(agent.prompt("hello", &mut |_| {}).unwrap(), "ok");
            requests.recv_timeout(std::time::Duration::from_secs(2)).unwrap().2["messages"].to_string()
        };
        let first = ask(&mut agent);
        for note in ["saved global note", "saved project note", "saved Claude note"] {
            assert!(first.contains(note), "{first}");
        }
        // Claude Code sends the index without its frontmatter and comments, and an `@path` in it as text.
        assert!(first.contains("MEMORY.md:\\nsaved Claude note @topic.md"), "{first}");
        assert!(!std::fs::read_to_string(agent.session.path.as_ref().unwrap()).unwrap().contains("saved Claude note"));
        agent.new_session().unwrap();
        agent.open_session(&id).unwrap();
        std::fs::write(dirs.claude.join("MEMORY.md"), "updated Claude note").unwrap();
        assert!(ask(&mut agent).contains("updated Claude note"));
        agent.move_to(other, &mut |_| {}).unwrap();
        std::fs::write(dirs.global.join("MEMORY.md"), "updated global note").unwrap();
        let moved = ask(&mut agent);
        assert!(moved.contains("updated global note"));
        for old in ["saved global note", "saved project note", "updated Claude note"] {
            assert!(!moved.contains(old));
        }
        agent.permission_rules.deny.push("Read(MEMORY.md)".into());
        assert!(!ask(&mut agent).contains("updated global note"));
        agent.permission_rules.deny.clear();
        agent.memory_mode = false;
        assert!(!ask(&mut agent).contains("updated global note"));
        std::fs::remove_dir_all(home).unwrap();
    }

    /// The cuts follow Claude Code 2.1.358, measured on files like these.
    #[test]
    fn an_index_loads_the_same_lines_as_in_claude_code() {
        let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-memory-index-limits-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join("MEMORY.md");
        let entries = |count: usize, width: usize, fill: &str, end: &str| -> String {
            (1..=count).map(|n| format!("{}{end}", format!("- L{n:03} {}", fill.repeat(width)).chars().take(width).collect::<String>())).collect()
        };
        let frontmatter = format!("---\n{}---\n", "key: value\n".repeat(8));
        let comment = format!("<!-- {} -->\n", "c".repeat(1000));
        for (name, text, lines, units, loaded) in [
            ("Polish", entries(155, 160, "ż", "\n"), 155, 24_954, 155),
            ("ASCII", entries(158, 160, "a", "\n"), 158, 25_437, 155),
            ("CRLF", entries(154, 161, "a", "\r\n"), 154, 25_100, 153),
            ("emoji", entries(100, 160, "🦀", "\n"), 100, 31_399, 79),
            ("200 short CRLF lines", entries(200, 40, "a", "\r\n"), 200, 8_398, 200),
            ("201 short lines", entries(201, 40, "a", "\n"), 201, 8_240, 200),
            ("frontmatter", frontmatter + &entries(195, 20, "a", "\n"), 195, 4_094, 195),
            ("comment", comment + &entries(150, 163, "a", "\n"), 150, 24_599, 150),
            ("long second line", format!("- L001 first\n- L002 {}\n- L003 tail\n", "a b ".repeat(7500)), 3, 30_032, 1),
            ("long first line", format!("- L001 {}\n- L002 tail\n", "🦀".repeat(15_000)), 2, 30_019, 0),
        ] {
            std::fs::write(&file, text).unwrap();
            let (notes, index) = read_index(&file, &home).unwrap();
            assert_eq!((index.lines, index.units, index.loaded), (lines, units, loaded), "{name}");
            assert_eq!(notes.contains("[Memory index truncated"), loaded < lines, "{name}");
            let last = loaded.max(1);
            assert!(notes.contains(&format!("- L{last:03}")) && !notes.contains(&format!("- L{:03}", last + 1)) && !notes.contains('\r'), "{name}");
        }
        let (notes, index) = read_index(&file, &home).unwrap();
        assert_eq!(notes.matches('🦀').count(), (INDEX_UNITS - 7) / 2);
        assert_eq!(index.summary(), "only the start of line 1 loaded, 30019 characters (limit: 200 lines, 25000 characters)");
        std::fs::write(&file, "\n").unwrap();
        assert!(read_index(&file, &home).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn an_index_over_the_limit_is_reported_once_until_it_fits_again() {
        let home = std::env::temp_dir().join(format!("agent-memory-warning-{}", std::process::id()));
        let cwd = home.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let file = home.join(".agents/memory/MEMORY.md");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let settings = crate::settings::load(&home).unwrap();
        let session = Session::start(&home.join("sessions"), true, &cwd, "m").unwrap();
        let mut agent = Agent::new(Client::new(&home).unwrap(), &settings, home.clone(), cwd, session, home.join("sessions"), None);
        let notices = |agent: &mut Agent, lines: usize, check: bool| {
            std::fs::write(&file, "- note\n".repeat(lines)).unwrap();
            let mut notices = Vec::new();
            let mut emit = |event| {
                if let Event::Notice(text) = event {
                    notices.push(text);
                }
            };
            if check {
                agent.check_memory(&mut emit)
            } else {
                agent.refresh_memory(&mut emit)
            }
            notices
        };
        let path = if cfg!(windows) { r"%USERPROFILE%\.agents\memory\MEMORY.md" } else { "~/.agents/memory/MEMORY.md" };
        let warning = |lines: usize| {
            let size = format!("200 of {lines} lines loaded, {} characters (limit: 200 lines, 25000 characters)", lines * 7 - 1);
            vec![format!("[memory] {path} is over the load limit: {size}. Shorten its entries or move detail into topic files.")]
        };
        assert_eq!(notices(&mut agent, 201, true), warning(201));
        assert!(notices(&mut agent, 202, true).is_empty() && notices(&mut agent, 202, false).is_empty());
        assert!(notices(&mut agent, 200, false).is_empty());
        assert_eq!(agent.memory_indexes.lock().unwrap().as_deref(), Some(&[Index { path: path.into(), lines: 200, units: 1399, loaded: 200 }][..]));
        assert_eq!(notices(&mut agent, 203, false), warning(203));
        agent.new_session().unwrap();
        assert_eq!(notices(&mut agent, 203, true), warning(203));
        agent.memory_mode = false;
        assert!(notices(&mut agent, 203, false).is_empty());
        assert!(agent.memory_indexes.lock().unwrap().is_none());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_in_memory_cannot_grant_writes_outside_it() {
        let home = crate::process::canonicalize(std::env::temp_dir()).unwrap().join(format!("agent-memory-links-{}", std::process::id()));
        let cwd = home.join("repo");
        std::fs::create_dir_all(cwd.join(".agents")).unwrap();
        let dotfiles = home.join("dotfiles/.agents");
        std::fs::create_dir_all(&dotfiles).unwrap();
        std::os::unix::fs::symlink(&dotfiles, home.join(".agents")).unwrap();
        let dirs = Directories::new(&home, &cwd);
        assert!(dirs.allows(&[home.join(".agents/memory/MEMORY.md")], ContextSource::Both));
        assert!(!dirs.allows(&[home.join(".agents/settings.json")], ContextSource::Both));
        std::fs::create_dir_all(&dirs.global).unwrap();
        std::os::unix::fs::symlink(&home, &dirs.project).unwrap();
        assert!(!dirs.allows(&[dirs.project.join("other.md")], ContextSource::Both));
        std::os::unix::fs::symlink(home.join("missing.md"), dirs.global.join("linked.md")).unwrap();
        assert!(!dirs.allows(&[dirs.global.join("linked.md")], ContextSource::Both));
        assert!(!dirs.allows(&[dirs.global.join("../../other.md")], ContextSource::Both));
        std::fs::remove_dir_all(home).unwrap();
    }
}
