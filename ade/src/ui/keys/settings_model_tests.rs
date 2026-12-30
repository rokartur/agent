//! Settings → Keybindings as T3 Code's KeybindingsSettings.logic.ts lists and edits rules, on the window's commands.
//! Off macOS, as the web's tests had it: mod is ctrl.

use super::super::commands::context;
use super::*;

fn of(rows: &[KeyRow], command: &str) -> Vec<KeyRow> {
    rows.iter().filter(|row| row.command == command).cloned().collect()
}

#[test]
fn the_navigation_keys_of_0_1_138_keep_explicit_bindings_and_nulls_on_both_platforms() {
    for mac in [true, false] {
        let context = context(mac, true);
        let original = KeyState::read(None, context);
        assert!(original.issues().is_empty());
        let commands = ["ade::SearchSessions", "ade::ChooseWorkspace", "ade::BaseBranch", "ade::OpenBrowser", "ade::ThreadDetails"];
        let moved: Vec<_> = original.rules.iter().filter(|rule| commands.contains(&rule.command.as_ref())).collect();
        assert_eq!(moved.len(), 5);
        for rule in moved {
            assert_eq!(original.rules.iter().filter(|other| other.stroke == rule.stroke).count(), 1, "{}", rule.command);
        }
        let custom = KeyState::read(Some(r#"{"ade::PickBranch": null, "ade::SearchSessions": "secondary-alt-f"}"#), context);
        assert!(!custom.rules.iter().any(|rule| rule.command == "ade::BaseBranch"));
        assert_eq!(custom.rules.iter().filter(|rule| rule.command == "ade::SearchSessions").map(|rule| rule.key.as_str()).collect::<Vec<_>>(), ["secondary-alt-f"]);
        assert_eq!(of(&rows(&custom, context), "ade::SearchSessions")[0].default.as_ref().map(|(key, _)| key.as_str()), Some("mod+shift+j"));
    }
}
