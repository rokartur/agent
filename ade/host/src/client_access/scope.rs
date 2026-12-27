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
    /// The names of the files in a session's folder.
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
            Scope::Read => "Read sessions, their status, projects and pull requests.",
            Scope::Operate => "Start, change and stop sessions, send prompts, and answer what an agent asks, its permission requests included.",
            Scope::SourceControl => "File, edit, comment on, close and merge pull requests and issues on their host, as this computer's user there.",
            Scope::Diagnostics => "Read usage totals and limits.",
            Scope::Files => "List the files of a session's folder.",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_is_written_as_t3_code_names_it() {
        for scope in Scope::ALL {
            assert_eq!(serde_json::to_value(scope).unwrap(), serde_json::json!(scope.name()));
            assert_eq!(serde_json::from_value::<Scope>(serde_json::json!(scope.name())).unwrap(), scope);
            assert_eq!(Scope::named(scope.name()), Some(scope));
        }
        assert_eq!(Scope::named("terminal:operate"), None, "a terminal grant cannot be requested by name");
        assert_eq!(serde_json::to_value(Scope::Terminal).unwrap(), serde_json::json!("terminal:operate"));
        assert!(serde_json::from_value::<Scope>(serde_json::json!("access:write")).is_err());
    }

    #[test]
    fn a_pairing_always_reads_and_takes_no_unknown_scope() {
        assert_eq!(chosen(&[]).unwrap(), [Scope::Read]);
        assert_eq!(chosen(&["diagnostics:read".into(), "orchestration:operate".into(), "diagnostics:read".into()]).unwrap(), [Scope::Read, Scope::Operate, Scope::Diagnostics]);
        assert_eq!(chosen(&["filesystem:read".into()]).unwrap(), [Scope::Read, Scope::Files]);
        let refused = chosen(&["orchestration:operate".into(), "terminal:operate".into()]).unwrap_err();
        assert!(refused.contains("terminal:operate") && refused.contains("Nothing was created"), "{refused}");
        assert!(chosen(&["*".into()]).is_err());
    }

    #[test]
    fn the_dialog_offers_every_scope_once_with_reading_required() {
        let options = options();
        assert_eq!(options.iter().map(|option| option.scope).collect::<Vec<_>>(), Scope::ALL);
        assert_eq!(options.iter().filter(|option| option.required).map(|option| option.scope).collect::<Vec<_>>(), [Scope::Read]);
        assert!(options.iter().all(|option| !option.title.is_empty() && option.description.ends_with('.')));
        // What a phone needs for its sessions, pull requests and usage card is checked when the dialog opens; files are
        // asked for.
        assert_eq!(options.iter().filter(|option| option.preset).map(|option| option.scope).collect::<Vec<_>>(), [Scope::Read, Scope::Operate, Scope::SourceControl, Scope::Diagnostics]);
    }
}
