//! What the agents of one computer may do on another through a link: T3 Code's link access, in Agent's permission
//! modes. A link never gives more than its access, and a session never more than the mode of the session that asked
//! for it: the session a link starts runs with the tighter of the two as its `max_mode`, which the app on that
//! computer enforces for every prompt and every change of mode (`ipc/state.rs`).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    /// Lists that computer's sessions and reads them; starts and changes nothing.
    ReadOnly,
    /// Starts sessions there and messages them; each runs in `ask` at most.
    #[default]
    Ask,
    AcceptEdits,
    Auto,
    /// Also messages and stops that computer's own sessions, not only the ones the link started.
    #[serde(rename = "full-access")]
    Full,
}

impl Access {
    pub const ALL: [Access; 5] = [Access::ReadOnly, Access::Ask, Access::AcceptEdits, Access::Auto, Access::Full];

    /// The access a name stands for, T3 Code's names included.
    pub fn named(name: &str) -> Option<Access> {
        match name {
            "read-only" => Some(Access::ReadOnly),
            "ask" | "approval-required" | "supervised" => Some(Access::Ask),
            "accept-edits" | "auto-accept-edits" => Some(Access::AcceptEdits),
            "auto" => Some(Access::Auto),
            "full-access" => Some(Access::Full),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Access::ReadOnly => "Read only",
            Access::Ask => "Supervised",
            Access::AcceptEdits => "Auto-accept edits",
            Access::Auto => "Auto",
            Access::Full => "Full access",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Access::ReadOnly => "See its sessions and read them. Start or change nothing.",
            Access::Ask => "Start sessions there and message them. Ask before commands and file changes.",
            Access::AcceptEdits => "Start sessions there; file changes need no approval, commands do.",
            Access::Auto => "Start sessions there that work without asking, within the agent's own safety checks.",
            Access::Full => "Start sessions there with full access, and message or stop its other sessions too.",
        }
    }

    /// The permission mode of a session this access starts, None when it starts none.
    pub fn mode(self) -> Option<&'static str> {
        match self {
            Access::ReadOnly => None,
            Access::Ask => Some("ask"),
            Access::AcceptEdits => Some("accept-edits"),
            Access::Auto => Some("auto"),
            Access::Full => Some("full-access"),
        }
    }

    pub fn operates(self) -> bool {
        self != Access::ReadOnly
    }
}

/// The rank of a permission mode, as `ade_core::event::mode_within` orders them, from the one that asks the most.
fn rank(mode: &str) -> Option<u8> {
    match mode {
        "plan" => Some(0),
        "ask" | "default" => Some(1),
        "acceptEdits" | "accept-edits" => Some(2),
        "auto" => Some(3),
        "full-access" | "bypassPermissions" => Some(4),
        _ => None,
    }
}

/// A mode by its rank, in the names `max_mode` takes.
fn of_rank(rank: u8) -> &'static str {
    match rank {
        0 => "plan",
        1 => "ask",
        2 => "accept-edits",
        3 => "auto",
        _ => "full-access",
    }
}

/// The loosest mode a session started through a link may run in: the link's access, and no looser than `caller`,
/// the mode of the session that asked. A caller whose mode is unknown or not reported counts as `ask`. None when the
/// access starts nothing.
pub fn ceiling(access: Access, caller: &str) -> Option<&'static str> {
    let link = rank(access.mode()?)?;
    let caller = rank(caller).unwrap_or(1);
    Some(of_rank(link.min(caller)))
}

/// The access a link may have when the computer it reaches allows at most `allowed`: the one asked for, or less.
pub fn granted(asked: Access, allowed: Access) -> Access {
    asked.min(allowed)
}

/// What the access picker offers: every access, or only those that start sessions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AccessOption {
    pub access: Access,
    pub title: String,
    pub description: String,
}

pub fn options() -> Vec<AccessOption> {
    Access::ALL.into_iter().map(|access| AccessOption { access, title: access.title().into(), description: access.description().into() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_access_is_written_and_read_by_its_name_and_t3_codes() {
        let names = ["read-only", "ask", "accept-edits", "auto", "full-access"];
        for (access, name) in Access::ALL.into_iter().zip(names) {
            assert_eq!(serde_json::to_value(access).unwrap(), serde_json::json!(name));
            assert_eq!(serde_json::from_value::<Access>(serde_json::json!(name)).unwrap(), access);
            assert_eq!(Access::named(name), Some(access));
        }
        assert_eq!(Access::named("approval-required"), Some(Access::Ask));
        assert_eq!(Access::named("auto-accept-edits"), Some(Access::AcceptEdits));
        assert_eq!(Access::named("admin"), None);
        assert!(serde_json::from_value::<Access>(serde_json::json!("root")).is_err());
        assert_eq!(Access::default(), Access::Ask, "the picker opens on Supervised, as T3 Code's does");
    }

    #[test]
    fn the_ceiling_is_the_tighter_of_the_link_and_the_session_that_asked() {
        assert_eq!(ceiling(Access::Full, "auto"), Some("auto"));
        assert_eq!(ceiling(Access::Auto, "full-access"), Some("auto"));
        assert_eq!(ceiling(Access::Auto, "bypassPermissions"), Some("auto"));
        assert_eq!(ceiling(Access::AcceptEdits, "acceptEdits"), Some("accept-edits"));
        assert_eq!(ceiling(Access::Full, "plan"), Some("plan"));
        assert_eq!(ceiling(Access::Ask, "full-access"), Some("ask"));
        // Not reported, or a mode this module does not know: as supervised as `ask`.
        assert_eq!(ceiling(Access::Full, ""), Some("ask"));
        assert_eq!(ceiling(Access::Auto, "architect"), Some("ask"));
        assert_eq!(ceiling(Access::ReadOnly, "full-access"), None, "read only starts nothing");
    }

    #[test]
    fn every_ceiling_is_within_both_limits_by_the_apps_own_order() {
        let modes = ["plan", "ask", "default", "acceptEdits", "accept-edits", "auto", "full-access", "bypassPermissions", "", "custom"];
        for access in Access::ALL.into_iter().filter(|access| access.operates()) {
            for caller in modes {
                let limit = ceiling(access, caller).unwrap();
                assert!(rank(limit).unwrap() <= rank(access.mode().unwrap()).unwrap(), "{access:?} {caller}");
                assert!(rank(limit).unwrap() <= rank(caller).unwrap_or(1), "{access:?} {caller}");
            }
        }
    }

    #[test]
    fn a_link_gets_what_it_asked_for_or_what_the_other_side_allows() {
        assert_eq!(granted(Access::Full, Access::Ask), Access::Ask);
        assert_eq!(granted(Access::ReadOnly, Access::Full), Access::ReadOnly);
        assert_eq!(granted(Access::Auto, Access::Auto), Access::Auto);
        assert_eq!(options().len(), 5);
        assert!(options().iter().all(|option| option.description.ends_with('.')));
    }
}
