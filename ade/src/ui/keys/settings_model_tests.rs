//! Settings → Keybindings as T3 Code's KeybindingsSettings.logic.ts lists and edits rules, on the window's commands.
//! Off macOS, as the web's tests had it: mod is ctrl.

use serde_json::{Value, json};

use super::super::commands::context;
use super::super::rules::parse_when;
use super::*;

fn linux() -> &'static Context {
    context(false, false)
}

fn state(text: &str) -> KeyState {
    KeyState::read(Some(text), linux())
}

fn of(rows: &[KeyRow], command: &str) -> Vec<KeyRow> {
    rows.iter().filter(|row| row.command == command).cloned().collect()
}

fn row(state: &KeyState, command: &str) -> KeyRow {
    of(&rows(state, linux()), command).remove(0)
}

/// Whether the row's menu offers Reset, Unassign and Remove.
fn actions(row: &KeyRow) -> [bool; 3] {
    [row.can_reset(), row.can_unassign(), row.can_remove()]
}

fn default(key: &str, when: &str) -> Option<(String, String)> {
    Some((key.into(), when.into()))
}

#[test]
fn a_row_for_every_default_key_and_every_command_with_none() {
    let fresh = KeyState::read(None, linux());
    let sidebar = row(&fresh, "ade::ToggleSidebar");
    assert_eq!((sidebar.key.as_str(), sidebar.shortcut.as_str(), sidebar.when.as_str()), ("mod+b", "Ctrl+B", ""));
    assert_eq!((sidebar.custom, sidebar.unassigned, &sidebar.default), (false, false, &default("mod+b", "")));
    assert!(sidebar.conflicts.is_empty());
    let sessions = of(&rows(&fresh, linux()), "ade::NewSession");
    assert_eq!(sessions.iter().map(|row| (row.key.as_str(), row.when.as_str())).collect::<Vec<_>>(), [("mod+n", "!terminalFocus"), ("mod+shift+o", "!terminalFocus")]);
    let jump = row(&fresh, "ade::JumpPalette");
    assert!(jump.rule.is_none() && jump.key.is_empty() && jump.unassigned && !jump.custom && jump.default.is_none());
    assert_eq!(actions(&sidebar), [false, true, false]);
    assert_eq!(actions(&jump), [false, false, false]);
}

#[test]
fn rules_of_the_file_are_custom_and_a_command_it_leaves_keyless_can_go_back() {
    let state = state(r#"{"ade::ToggleSidebar": "ctrl-shift-u", "ade::CommandPalette": null}"#);
    let sidebar = row(&state, "ade::ToggleSidebar");
    assert_eq!((sidebar.key.as_str(), sidebar.custom, &sidebar.default), ("mod+shift+u", true, &default("mod+b", "")));
    assert_eq!(actions(&sidebar), [true, false, true]);
    let palette = row(&state, "ade::CommandPalette");
    assert!(palette.rule.is_none() && palette.unassigned && palette.custom);
    assert_eq!(palette.default, default("mod+k", ""));
    assert_eq!(actions(&palette), [true, false, false]);
}

#[test]
fn a_default_key_turned_off_with_when_false_is_an_unassigned_row_that_resets() {
    let off = row(&state(r#"[{"key": "mod+n", "command": "ade::NewSession", "when": "false"}]"#), "ade::NewSession");
    assert_eq!((off.key.as_str(), off.shortcut.as_str(), off.when.as_str()), ("mod+n", "", "false"));
    assert!(off.unassigned && off.custom);
    assert_eq!(actions(&off), [true, false, false]);
}

#[test]
fn a_key_two_commands_share_conflicts_both_ways_where_both_run() {
    let shared = state(r#"[{"key": "mod+k", "command": "sidebar.toggle"}]"#);
    assert_eq!(row(&shared, "ade::ToggleSidebar").conflicts, ["Command palette"]);
    assert_eq!(row(&shared, "ade::CommandPalette").conflicts, ["Toggle sidebar"]);
    // mod+n makes a session outside a terminal and a terminal in one.
    assert!(row(&KeyState::read(None, linux()), "ade::NewSession").conflicts.is_empty());
    let never = state(r#"[{"key": "mod+k", "command": "sidebar.toggle", "when": "false"}]"#);
    assert!(row(&never, "ade::CommandPalette").conflicts.is_empty());
    let said = |titles: &[&'static str]| conflict_text(&titles.iter().map(|title| SharedString::from(*title)).collect::<Vec<_>>());
    assert_eq!(said(&["A", "B"]).as_deref(), Some("Conflicts with A, B."));
    assert_eq!(said(&["A", "B", "C", "D"]).as_deref(), Some("Conflicts with A, B, C, and more."));
    assert_eq!(said(&[]), None);
}

#[test]
fn the_rows_group_by_t3_codes_command_names() {
    let groups = groups(rows(&KeyState::read(None, linux()), linux()));
    let group_of = |command: &str| groups.iter().find(|group| group.rows.iter().any(|row| row.command == command)).map(|group| group.title);
    assert_eq!(group_of("ade::ToggleSidebar"), Some("Navigation"));
    assert_eq!(group_of("ade::NewSession"), Some("Threads"));
    assert_eq!(group_of("terminal::NewTerminal"), Some("Terminal"));
    assert_eq!(group_of("ade::ReviewChanges"), Some("Preview & diff"));
    assert_eq!(group_of("desktop::Reload"), Some("Window"));
    assert_eq!(group_of("ade::OpenWorkflows"), Some("Other"));
    assert_eq!(groups.iter().map(|group| group.title).collect::<Vec<_>>(), ["Navigation", "Threads", "Composer", "Terminal", "Preview & diff", "Window", "Other"]);
}

#[test]
fn a_search_finds_a_row_by_title_id_condition_custom_or_key_in_any_spelling() {
    let all = rows(&state(r#"{"ade::ShowUsage": "ctrl-alt-u"}"#), linux());
    let found = |query: &str| filter(all.clone(), query, false).into_iter().map(|row| row.command.to_string()).collect::<Vec<_>>();
    let finds = |query: &str, command: &str| found(query).iter().any(|each| each == command);
    assert_eq!(found("toggle sidebar"), ["ade::ToggleSidebar"]);
    assert_eq!(found("ade::ToggleSidebar"), ["ade::ToggleSidebar"]);
    for query in ["ctrl b", "Ctrl+B", "mod+b", "control+b"] {
        assert!(finds(query, "ade::ToggleSidebar"), "{query}");
    }
    assert!(!finds("ctrl b", "ade::CommandPalette"));
    assert!(finds("Custom", "ade::ShowUsage") && !finds("Custom", "ade::ToggleSidebar"));
    assert!(finds("terminalFocus", "terminal::NewTerminal"));
    assert!(finds("RÉLOAD", "desktop::Reload"));
    assert_eq!(found("+"), ["desktop::ZoomIn"]);
    assert_eq!(found("   ").len(), all.len());
    assert!(found("no such thing").is_empty());
}

#[test]
fn a_mac_search_reads_the_symbols_of_the_hints() {
    let mac = context(true, false);
    let all = rows(&KeyState::read(None, mac), mac);
    let finds = |query: &str, command: &str| filter(all.clone(), query, true).iter().any(|row| row.command == command);
    assert!(finds("⌘B", "ade::ToggleSidebar") && finds("cmd b", "ade::ToggleSidebar") && finds("⌥⌘B", "ade::TogglePanel"));
    assert!(finds("⌘+", "desktop::ZoomIn") && !finds("⌘+", "ade::ToggleSidebar"));
    assert!(finds("cmd++", "desktop::ZoomIn"));
}

#[test]
fn a_condition_naming_no_context_says_so() {
    assert_eq!(unknown_conditions(parse_when("terminalFocus && fooBar || !menuOpen && true").as_ref()), ["fooBar"]);
    assert!(unknown_conditions(parse_when("Editor && browserFocus").as_ref()).is_empty());
    assert_eq!(unknown_text(&["a"]).as_deref(), Some("Unknown condition: a"));
    assert_eq!(unknown_text(&["a", "b"]).as_deref(), Some("Unknown conditions: a, b"));
}

fn input(command: &str, key: &str, when: &str) -> Input {
    Input { command: command.to_string().into(), key: key.into(), when: when.into() }
}

#[test]
fn save_writes_the_key_0_1_138_reads_and_unassign_reset_and_remove_follow_t3_code() {
    let fresh = KeyState::read(None, linux());
    let sidebar = row(&fresh, "ade::ToggleSidebar");
    assert_eq!(rules::upsert(&fresh, linux(), &input("ade::ToggleSidebar", "mod+shift+u", ""), sidebar.rule.as_ref()), Ok(json!({ "ade::ToggleSidebar": "ctrl-shift-u" })));
    assert_eq!(sidebar.unassign(&fresh, linux()), Ok(json!({ "ade::ToggleSidebar": null })));
    let changed = state(r#"{"ade::ToggleSidebar": "ctrl-shift-u"}"#);
    let mine = row(&changed, "ade::ToggleSidebar");
    assert_eq!(mine.reset(&changed, linux()), Ok(json!({})));
    assert_eq!(mine.remove(&changed, linux()), Ok(json!({})));
}

#[test]
fn in_t3_codes_array_a_reset_puts_the_default_in_place_of_one_of_several_rules() {
    let state = state(r#"[{"key": "mod+e", "command": "ade::ShowUsage"}, {"key": "mod+alt+u", "command": "ade::ShowUsage", "when": "usagePageOpen"}]"#);
    let usage = of(&rows(&state, linux()), "ade::ShowUsage");
    assert_eq!(
        usage[0].reset(&state, linux()),
        Ok(json!([{ "key": "mod+alt+u", "command": "ade::ShowUsage", "when": "usagePageOpen" }, { "key": "mod+u", "command": "ade::ShowUsage", "when": "!terminalFocus" }]))
    );
    assert_eq!(usage[1].remove(&state, linux()), Ok(json!([{ "key": "mod+e", "command": "ade::ShowUsage" }])));
    // A new rule for a command with none.
    let Ok(Value::Array(saved)) = rules::upsert(&state, linux(), &input("ade::JumpPalette", "mod+shift+j", "!terminalFocus"), None) else { panic!("not an array") };
    assert!(saved.contains(&json!({ "key": "mod+shift+j", "command": "ade::JumpPalette", "when": "!terminalFocus" })));
}

#[test]
fn a_broken_file_refuses_every_edit_and_keeps_the_defaults_listed() {
    let state = state("{");
    let sidebar = row(&state, "ade::ToggleSidebar");
    assert_eq!((sidebar.key.as_str(), sidebar.custom), ("mod+b", false));
    assert!(sidebar.unassign(&state, linux()).is_err());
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

/// The settings' search and the editor translate these, so the catalogs must have them.
#[test]
fn the_catalogs_translate_the_groups_and_the_conditions_errors() {
    let polish: serde_json::Map<String, Value> = serde_json::from_str(include_str!("../../../locales/pl.json")).unwrap();
    let errors = ["a &&", &"x".repeat(rules::MAX_WHEN + 1)].map(|when| rules::when_error(when).unwrap());
    for text in GROUPS.iter().map(|(title, _)| *title).chain(errors) {
        assert!(polish.contains_key(text), "{text}");
    }
}
