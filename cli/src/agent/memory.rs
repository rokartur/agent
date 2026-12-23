use super::{Agent, Event, permissions, prompt};
use crate::settings::ContextSource;
use std::io::Read;
use std::path::{Path, PathBuf};
use wyhash_final4::{WyHash64, generics::WyHashVariant};

const INDEX_BYTES: usize = 25 * 1024;
const INDEX_LINES: usize = 200;

impl Agent {
    /// Refresh the request-only copy so a new session, a project switch or an edit uses the current indexes.
    pub(super) fn refresh_memory(&mut self, emit: &mut dyn FnMut(Event)) {
        self.memory_notes.clear();
        if !self.memory_mode {
            return;
        }
        let dirs = Directories::new(&self.home, &self.cwd);
        let mut loaded = Vec::new();
        for (_, dir) in dirs.active(self.context_source) {
            let Ok(path) = crate::process::canonicalize(dir.join("MEMORY.md")) else { continue };
            if !path.starts_with(dir) || !path.is_file() || loaded.contains(&path) {
                continue;
            }
            let input = serde_json::json!({"file_path": path});
            if self.check_permission(None, "Read", &input, &[], emit).is_some() {
                continue;
            }
            if let Some(notes) = read_index(&path) {
                self.memory_notes.push_str(&format!("\n\nFrom {}:\n{notes}", path.display()));
                loaded.push(path);
            }
        }
    }
}

fn read_index(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(INDEX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    let truncated = bytes.len() > INDEX_BYTES;
    bytes.truncate(INDEX_BYTES);
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if truncated && error.error_len().is_none() => std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let text = prompt::clean(text);
    let mut lines = text.lines();
    let mut notes = lines.by_ref().take(INDEX_LINES).collect::<Vec<_>>().join("\n");
    if truncated || lines.next().is_some() {
        notes.push_str("\n[Memory index truncated. Use Read for the rest.]");
    }
    (!notes.trim().is_empty()).then_some(notes)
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

    #[test]
    fn index_preview_limits_lines_and_bytes_at_a_utf8_boundary() {
        let file = std::env::temp_dir().join(format!("agent-memory-index-limits-{}", std::process::id()));
        std::fs::write(&file, format!("{}omitted line", "line\n".repeat(INDEX_LINES))).unwrap();
        let preview = read_index(&file).unwrap();
        assert_eq!(preview.matches("line\n").count(), INDEX_LINES);
        assert!(!preview.contains("omitted line"));
        let prefix = "x".repeat(INDEX_BYTES - 1);
        std::fs::write(&file, format!("{prefix}ą omitted tail")).unwrap();
        let preview = read_index(&file).unwrap();
        assert!(preview.starts_with(&prefix) && preview.contains("truncated") && !preview.contains("omitted tail"));
        std::fs::remove_file(file).unwrap();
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
