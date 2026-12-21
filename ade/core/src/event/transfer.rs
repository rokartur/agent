//! Public handoff receipt. The transfer ticket and transport details never reach the window.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MoveDestination {
    pub host: String,
    pub session: String,
    pub cwd: String,
    pub project: String,
    pub scratch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branches: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ThreadTransfer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<MoveDestination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_pending: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mode: Option<String>,
}

fn printable(text: &str) -> bool {
    !text.is_empty() && text.len() <= 4096 && !text.contains(char::is_control) && crate::log::redact(text) == text
}

fn valid_mode(mode: &str) -> bool {
    matches!(mode, "plan" | "ask" | "accept-edits" | "auto" | "full-access")
}

impl MoveDestination {
    pub fn valid_host(name: &str) -> bool {
        name.len() <= 255
            && !name.starts_with('-')
            && printable(name)
            && name.bytes().any(|b| b.is_ascii_alphanumeric())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    }

    pub fn valid(&self) -> bool {
        Self::valid_host(&self.host)
            && !self.session.is_empty()
            && self.session.len() <= 255
            && !self.session.starts_with('-')
            && self.session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && printable(&self.cwd)
            && printable(&self.project)
            && self.max_mode.as_deref().is_none_or(valid_mode)
            && self.branches.as_ref().is_none_or(|names| names.len() <= 1024 && names.iter().all(|name| printable(name)))
    }
}

impl ThreadTransfer {
    pub fn active(&self) -> bool {
        self.moved.is_some() || self.move_pending.is_some() || self.max_mode.is_some()
    }

    /// Keep a malformed receipt read-only, without offering an unverified destination.
    pub fn from_status(line: &Value) -> Self {
        match serde_json::from_value::<Self>(line.clone()) {
            Ok(state)
                if state.moved.as_ref().is_none_or(MoveDestination::valid)
                    && state.move_pending.as_deref().is_none_or(MoveDestination::valid_host)
                    && state.max_mode.as_deref().is_none_or(valid_mode)
                    && !(state.moved.is_some() && state.move_pending.is_some()) =>
            {
                state
            }
            _ => Self { move_pending: Some("unavailable".into()), ..Self::default() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_public_destination_and_limit_survive_a_round_trip() {
        let target = json!({"host":"studio","session":"123-abc","cwd":"/work","project":"/root","scratch":false,"branches":["topic"],"maxMode":"ask"});
        let mut line = json!({"session":"source","moved":target,"ticket":"not-public","maxMode":"plan"});
        assert_eq!(json!(ThreadTransfer::from_status(&line)), json!({"moved":target,"maxMode":"plan"}));
        for (field, bad) in [("session", "../other"), ("host", "-options"), ("cwd", "bad\npath"), ("maxMode", "unknown")] {
            let mut invalid = line.clone();
            invalid["moved"][field] = json!(bad);
            let safe = ThreadTransfer::from_status(&invalid);
            assert!(safe.active() && safe.moved.is_none());
        }
        line["movePending"] = json!("another");
        assert!(ThreadTransfer::from_status(&line).moved.is_none());
        assert!(!ThreadTransfer::from_status(&json!({"session":"source"})).active());
    }
}
