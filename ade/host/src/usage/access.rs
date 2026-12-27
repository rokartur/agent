//! The consent the Usage page asks before it reads another agent's history (T3 Code's "Usage access"). The Agent
//! CLI's journals and this window's own session logs are Agent's data and need none. The history of Claude Code and
//! Codex, run on their own, belongs to those programs: it is read only for an agent the user allowed, and an agent
//! nobody was asked about counts as denied.
//!
//! The answer is kept on this device, in the store's folder, so it never travels with a session or a project. This
//! module is the only place that decides, and the scanners are not even handed a folder of an agent that is not allowed.
//! Sign-ins, tokens and keys of those agents are never read, with or without consent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const FILE: &str = "usage-access.json";
const VERSION: u64 = 1;

/// The agents that run outside Agent and keep their own history. Add one here, with a reader, to ask about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UsageAgent {
    Claude,
    Codex,
}

pub const AGENTS: [UsageAgent; 2] = [UsageAgent::Claude, UsageAgent::Codex];

impl UsageAgent {
    pub fn key(self) -> &'static str {
        match self {
            UsageAgent::Claude => "claude",
            UsageAgent::Codex => "codex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UsageAgent::Claude => "Claude Code",
            UsageAgent::Codex => "Codex",
        }
    }

    /// What allowing this agent lets Agent read, in the words the switch shows.
    pub fn reads(self) -> &'static str {
        match self {
            UsageAgent::Claude => "Session history. Its sign-in is never read.",
            UsageAgent::Codex => "Session history and the limits it recorded. Its sign-in is never read.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum UsageAccessState {
    /// Nobody was asked yet. Treated as denied.
    Unanswered,
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageAccessAgent {
    pub agent: UsageAgent,
    pub label: String,
    /// What allowing reads.
    pub reads: String,
    pub state: UsageAccessState,
    /// When the answer was given (ms), none while unanswered.
    pub answered_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct UsageAccess {
    pub agents: Vec<UsageAccessAgent>,
    /// Set when the saved answers cannot be changed from this build, with what was kept and what to do.
    pub notice: Option<String>,
    /// True when `notice` means the file is from a newer Agent and is left untouched.
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, specta::Type)]
pub struct UsageAccessChoice {
    pub agent: UsageAgent,
    pub allowed: bool,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
pub struct UsageAccessInput {
    pub choices: Vec<UsageAccessChoice>,
}

impl UsageAccess {
    pub fn state(&self, agent: UsageAgent) -> UsageAccessState {
        self.agents.iter().find(|row| row.agent == agent).map_or(UsageAccessState::Unanswered, |row| row.state)
    }

    /// The only question the scanners ask. A locked file allows nothing.
    pub fn allows(&self, agent: UsageAgent) -> bool {
        !self.locked && self.state(agent) == UsageAccessState::Allowed
    }

    #[cfg(test)]
    pub fn unanswered(&self) -> bool {
        self.agents.iter().any(|row| row.state == UsageAccessState::Unanswered)
    }
}

fn path(root: &Path) -> PathBuf {
    root.join(FILE)
}

enum Saved {
    Missing,
    Fine(Map<String, Value>),
    /// Not JSON, or not what this build wrote. Nothing in it is trusted.
    Broken,
    Newer,
}

fn load(root: &Path) -> Saved {
    let text = match std::fs::read_to_string(path(root)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Saved::Missing,
        Err(_) => return Saved::Broken,
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => match map.get("version").and_then(Value::as_u64) {
            Some(version) if version > VERSION => Saved::Newer,
            Some(_) => Saved::Fine(map),
            None => Saved::Broken,
        },
        _ => Saved::Broken,
    }
}

fn answer(map: &Map<String, Value>, agent: UsageAgent) -> (UsageAccessState, Option<u64>) {
    let Some(entry) = map.get("agents").and_then(|agents| agents.get(agent.key())) else { return (UsageAccessState::Unanswered, None) };
    let state = match entry.get("access").and_then(Value::as_str) {
        Some("allowed") => UsageAccessState::Allowed,
        Some("denied") => UsageAccessState::Denied,
        // A word this build does not know is not a yes.
        _ => UsageAccessState::Unanswered,
    };
    (state, entry.get("at").and_then(Value::as_u64))
}

fn view(map: Option<&Map<String, Value>>, notice: Option<String>, locked: bool) -> UsageAccess {
    let agents = AGENTS
        .iter()
        .map(|&agent| {
            let (state, answered_at) = map.map_or((UsageAccessState::Unanswered, None), |map| answer(map, agent));
            UsageAccessAgent { agent, label: agent.label().into(), reads: agent.reads().into(), state, answered_at }
        })
        .collect();
    UsageAccess { agents, notice, locked }
}

/// The saved answers. Never fails: what cannot be read is unanswered, which reads nothing.
pub fn read(root: &Path) -> UsageAccess {
    match load(root) {
        Saved::Missing => view(None, None, false),
        Saved::Fine(map) => view(Some(&map), None, false),
        Saved::Broken => view(None, Some("The saved usage access could not be read, so no other agent's history is read. Answer again to replace it.".into()), false),
        Saved::Newer => view(None, Some("The saved usage access was written by a newer Agent. It was left as it is and no other agent's history is read. Update Agent to change it.".into()), true),
    }
}

/// Records the answers, keeping every field and agent this build does not know, and returns the result. A file from a
/// newer Agent is not touched. The write replaces the file whole, so a crash leaves the old answers or the new.
pub fn write(root: &Path, choices: &[UsageAccessChoice], now: u64) -> Result<UsageAccess, String> {
    if choices.is_empty() {
        return Err("No usage access choice was given. Nothing was changed.".into());
    }
    let mut map = match load(root) {
        Saved::Newer => {
            return Err("The saved usage access was written by a newer Agent. It was left as it is. Update Agent to change it.".into());
        }
        Saved::Fine(map) => map,
        Saved::Missing | Saved::Broken => Map::new(),
    };
    map.insert("version".into(), json!(VERSION));
    let agents = map.entry("agents").or_insert_with(|| Value::Object(Map::new()));
    if !agents.is_object() {
        *agents = Value::Object(Map::new());
    }
    // The last choice per agent wins.
    let mut last: BTreeMap<UsageAgent, bool> = BTreeMap::new();
    for choice in choices {
        last.insert(choice.agent, choice.allowed);
    }
    for (agent, allowed) in last {
        let entry = agents.as_object_mut().expect("made an object above").entry(agent.key()).or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        let entry = entry.as_object_mut().expect("made an object above");
        entry.insert("access".into(), json!(if allowed { "allowed" } else { "denied" }));
        entry.insert("at".into(), json!(now));
    }
    let text = serde_json::to_string_pretty(&Value::Object(map.clone())).map_err(|error| format!("Usage access could not be saved ({error}). Nothing was changed."))?;
    save(root, &text).map_err(|error| format!("Usage access could not be saved ({error}). The earlier answers were kept. Check that Agent's folder is writable, then try again."))?;
    Ok(view(Some(&map), None, false))
}

fn save(root: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(root)?;
    let target = path(root);
    let temporary = root.join(format!("{FILE}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(agent: UsageAgent, allowed: bool) -> UsageAccessChoice {
        UsageAccessChoice { agent, allowed }
    }

    #[test]
    fn nobody_is_asked_yet_and_so_nothing_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let access = read(dir.path());
        assert_eq!(access.agents.len(), 2);
        assert!(access.unanswered());
        for agent in AGENTS {
            assert_eq!(access.state(agent), UsageAccessState::Unanswered);
            assert!(!access.allows(agent), "{agent:?} must not be read before it is allowed");
        }
        assert_eq!(access.notice, None);
        assert!(!dir.path().join(FILE).exists(), "reading the answers must not create the file");
    }

    #[test]
    fn an_answer_is_kept_per_agent_and_can_be_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let saved = write(dir.path(), &[choice(UsageAgent::Claude, true), choice(UsageAgent::Codex, false)], 1_000).unwrap();
        assert!(saved.allows(UsageAgent::Claude));
        assert!(!saved.allows(UsageAgent::Codex));
        assert!(!saved.unanswered());
        let again = read(dir.path());
        assert_eq!(again, saved);
        assert_eq!(again.agents[0].answered_at, Some(1_000));
        // Revoking is one more answer, and it takes effect at once.
        let revoked = write(dir.path(), &[choice(UsageAgent::Claude, false)], 2_000).unwrap();
        assert!(!revoked.allows(UsageAgent::Claude));
        assert_eq!(revoked.state(UsageAgent::Claude), UsageAccessState::Denied);
        assert_eq!(revoked.agents[0].answered_at, Some(2_000));
        assert_eq!(revoked.agents[1].answered_at, Some(1_000), "the other agent's answer is untouched");
    }

    #[test]
    fn a_later_choice_for_the_same_agent_wins() {
        let dir = tempfile::tempdir().unwrap();
        let saved = write(dir.path(), &[choice(UsageAgent::Claude, false), choice(UsageAgent::Claude, true)], 5).unwrap();
        assert!(saved.allows(UsageAgent::Claude));
    }

    #[test]
    fn an_empty_answer_is_refused_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(dir.path(), &[], 1).unwrap_err().contains("Nothing was changed"));
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn unknown_fields_and_agents_survive_a_new_answer() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"version":1,"note":"keep","agents":{"claude":{"access":"allowed","at":7,"extra":true},"future":{"access":"allowed"}}}"#).unwrap();
        write(dir.path(), &[choice(UsageAgent::Codex, true)], 9).unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(saved["note"], "keep");
        assert_eq!(saved["agents"]["future"]["access"], "allowed");
        assert_eq!(saved["agents"]["claude"]["extra"], true);
        assert_eq!(saved["agents"]["claude"]["access"], "allowed");
        assert_eq!(saved["agents"]["codex"]["access"], "allowed");
        assert_eq!(saved["agents"]["codex"]["at"], 9);
    }

    #[test]
    fn a_word_this_build_does_not_know_is_not_a_yes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"version":1,"agents":{"claude":{"access":"always"},"codex":{"access":"Allowed"}}}"#).unwrap();
        let access = read(dir.path());
        assert!(!access.allows(UsageAgent::Claude));
        assert!(!access.allows(UsageAgent::Codex));
    }

    #[test]
    fn a_file_from_a_newer_agent_is_left_alone_and_allows_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"version":2,"agents":{"claude":{"access":"allowed"}}}"#;
        std::fs::write(dir.path().join(FILE), text).unwrap();
        let access = read(dir.path());
        assert!(access.locked);
        assert!(!access.allows(UsageAgent::Claude), "a newer file is not interpreted");
        assert!(access.notice.as_deref().unwrap().contains("newer Agent"));
        let error = write(dir.path(), &[choice(UsageAgent::Claude, true)], 1).unwrap_err();
        assert!(error.contains("newer Agent") && error.contains("left as it is"), "{error}");
        assert_eq!(std::fs::read_to_string(dir.path().join(FILE)).unwrap(), text);
    }

    #[test]
    fn a_broken_file_asks_again_and_is_replaced_by_the_next_answer() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{not json").unwrap();
        let access = read(dir.path());
        assert!(access.unanswered() && !access.locked);
        assert!(access.notice.is_some());
        let saved = write(dir.path(), &[choice(UsageAgent::Codex, true)], 3).unwrap();
        assert!(saved.allows(UsageAgent::Codex));
        assert_eq!(saved.notice, None);
        assert!(serde_json::from_str::<Value>(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).is_ok());
    }

    #[test]
    fn a_failed_save_keeps_the_earlier_answers_and_says_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &[choice(UsageAgent::Claude, true)], 1).unwrap();
        // A folder where the temporary file belongs makes the replace fail on every platform.
        let blocked = dir.path().join(format!("{FILE}.{}.tmp", std::process::id()));
        std::fs::create_dir(&blocked).unwrap();
        let error = write(dir.path(), &[choice(UsageAgent::Claude, false)], 2).unwrap_err();
        assert!(error.contains("earlier answers were kept") && error.contains("try again"), "{error}");
        assert!(read(dir.path()).allows(UsageAgent::Claude));
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &[choice(UsageAgent::Claude, true)], 1).unwrap();
        assert_eq!(std::fs::metadata(dir.path().join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
