//! What a paired client may do. The names are T3 Code's, so a pairing reads the same in both; only the scopes this
//! module enforces exist here. A client's scopes are fixed when it pairs: a different set takes a new pairing.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type)]
pub enum Scope {
    /// Sessions, their transcripts and status, projects, agents and pull requests.
    #[serde(rename = "orchestration:read")]
    Read,
    /// New sessions, prompts, stopping a turn and answering what an agent asks.
    #[serde(rename = "orchestration:operate")]
    Operate,
    /// Writes to the host of a project's repository: its pull requests and issues.
    #[serde(rename = "source-control:write")]
    SourceControl,
    /// Usage totals and limits.
    #[serde(rename = "diagnostics:read")]
    Diagnostics,
    /// The names of the files in a session's folder, and its changes.
    #[serde(rename = "filesystem:read")]
    Files,
    /// A separately confirmed browser grant. Never part of ordinary pairing.
    #[serde(rename = "terminal:operate")]
    Terminal,
}

impl Scope {
    /// Every permission an ordinary pairing may offer.
    pub const ALL: [Scope; 5] = [Scope::Read, Scope::Operate, Scope::SourceControl, Scope::Diagnostics, Scope::Files];

    pub fn name(self) -> &'static str {
        match self {
            Scope::Read => "orchestration:read",
            Scope::Operate => "orchestration:operate",
            Scope::SourceControl => "source-control:write",
            Scope::Diagnostics => "diagnostics:read",
            Scope::Files => "filesystem:read",
            Scope::Terminal => "terminal:operate",
        }
    }

    pub fn named(name: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|scope| scope.name() == name)
    }

    pub fn title(self) -> &'static str {
        match self {
            Scope::Read => "View environment",
            Scope::Operate => "Operate tasks",
            Scope::SourceControl => "Change pull requests and issues",
            Scope::Diagnostics => "View diagnostics and usage",
            Scope::Files => "Read files",
            Scope::Terminal => "Use terminals",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Scope::Read => "Read threads, their status, projects and pull requests.",
            Scope::Operate => "Start, change and stop threads, send prompts, and answer what an agent asks, its permission requests included.",
            Scope::SourceControl => "File, edit, comment on, close and merge pull requests and issues on their host, as this computer's user there.",
            Scope::Diagnostics => "Read usage totals and limits.",
            Scope::Files => "List the files of a thread's folder and read its changes.",
            Scope::Terminal => "Open and control a login shell in a trusted project as this computer's user.",
        }
    }
}

/// A scope as the pairing dialog offers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ScopeOption {
    pub scope: Scope,
    pub title: String,
    pub description: String,
    /// Every client has it: without reading, a client shows nothing.
    pub required: bool,
    /// Checked when the dialog opens.
    pub preset: bool,
}

pub fn options() -> Vec<ScopeOption> {
    Scope::ALL
        .into_iter()
        .map(|scope| ScopeOption { scope, title: scope.title().into(), description: scope.description().into(), required: scope == Scope::Read, preset: scope != Scope::Files })
        .collect()
}

/// The scopes of a new pairing from the names the page sent: known ones only, each once, in the order above, and
/// always reading. An unknown name is an error, never a wider grant.
pub fn chosen(names: &[String]) -> Result<Vec<Scope>, String> {
    let mut scopes = vec![Scope::Read];
    for name in names {
        let scope = Scope::named(name).ok_or_else(|| format!("Agent has no permission named {name}. Nothing was created."))?;
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    scopes.sort();
    Ok(scopes)
}
