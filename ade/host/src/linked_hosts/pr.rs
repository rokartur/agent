//! Pull request sharing between linked computers (HOST-16): one computer reads, and with "Read and act" changes,
//! pull requests through the other's source control access. Both computers opt in, each for this one link, and the
//! tokens stay where they are: the computer that holds them runs `gh` or `glab` itself and answers with the result.
//! What may be asked is a closed table.

use serde_json::Value;

use super::model::Pr;

/// The methods a linked computer may ask for, whether each changes anything, and the client access method that
/// answers it there.
pub const METHODS: &[(&str, bool)] =
    &[("forge_list", false), ("forge_query", false), ("forge_item", false), ("forge_repo", false), ("forge_links", false), ("forge_ci_logs", false), ("forge_act", true), ("forge_ci", true)];

/// Whether `method` is in the table, and whether it changes anything.
pub fn writes(method: &str) -> Option<bool> {
    METHODS.iter().find(|(name, _)| *name == method).map(|(_, writes)| *writes)
}

/// Whether both computers allow a call: reading needs both at `Read PRs` at least, changing needs both at `Read and
/// act`. `here` and `there` name the two computers in the refusal.
pub fn allowed(local: Pr, remote: Pr, writes: bool, here: &str, there: &str) -> Result<(), String> {
    let needed = if writes { Pr::Act } else { Pr::Read };
    if local < needed {
        return Err(format!(
            "Pull request sharing with {there} is {} on {here}. Turn it on in Settings → Linked environments → Pull request sharing.",
            if local == Pr::Off { "off".to_string() } else { format!("set to {}", local.title()) }
        ));
    }
    if remote < needed {
        return Err(format!("{there} does not share its pull requests {}with {here}. Its owner can allow it in {there}'s Linked environments.", if writes { "for changes " } else { "" }));
    }
    Ok(())
}

/// The arguments of a CI call that reads logs, the only CI action reading allows: `forge_ci`'s action is tagged by
/// its `type`.
pub fn logs_only(params: &Value) -> bool {
    params.get("action").and_then(|action| action.get("type")).and_then(Value::as_str) == Some("logs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_needs_both_sides_and_acting_needs_both_at_read_and_act() {
        assert!(allowed(Pr::Read, Pr::Read, false, "Laptop", "Studio").is_ok());
        assert!(allowed(Pr::Act, Pr::Read, false, "Laptop", "Studio").is_ok());
        assert!(allowed(Pr::Act, Pr::Act, true, "Laptop", "Studio").is_ok());
        let here = allowed(Pr::Off, Pr::Act, false, "Laptop", "Studio").unwrap_err();
        assert!(here.starts_with("Pull request sharing with Studio is off on Laptop."), "{here}");
        let there = allowed(Pr::Read, Pr::Off, false, "Laptop", "Studio").unwrap_err();
        assert!(there.starts_with("Studio does not share its pull requests with Laptop."), "{there}");
        assert!(allowed(Pr::Read, Pr::Act, true, "Laptop", "Studio").unwrap_err().contains("set to Read PRs"));
        assert!(allowed(Pr::Act, Pr::Read, true, "Laptop", "Studio").unwrap_err().contains("for changes"));
    }

    #[test]
    fn the_table_is_closed() {
        assert_eq!(writes("forge_query"), Some(false));
        assert_eq!(writes("forge_act"), Some(true));
        assert_eq!(writes("forge_settings_save"), None);
        assert_eq!(writes("start_session"), None);
        assert!(logs_only(&serde_json::json!({"action": {"type": "logs", "url": "https://github.com/o/r/actions/runs/1"}})));
        assert!(!logs_only(&serde_json::json!({"action": {"type": "rerun", "url": "u", "failed_only": true}})));
        assert!(!logs_only(&serde_json::json!({"action": {"type": "artifact", "path": "report.md"}})));
        assert!(!logs_only(&serde_json::json!({"action": "logs"})));
    }
}
