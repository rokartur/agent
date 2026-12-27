//! The rules behind the window's keys, against T3 Code's at 3f4e5a2 (packages/shared/src/keybindings.ts,
//! apps/server/src/keybindings.ts, apps/web/src/keybindings.ts) and 0.1.138's keybindings.json.

use super::super::commands::context;
use super::*;

fn spec(id: &str, keys: &[&str], when: &str) -> Spec {
    Spec { id: id.to_string().into(), title: id.to_string().into(), keys: keys.iter().map(|key| key.to_string().into()).collect(), when: parse_when(when), repeats: false, over_shell: false }
}

fn some_commands(mac: bool) -> Context {
    let commands = vec![
        spec("ade::ToggleSidebar", &["secondary-b"], ""),
        spec("ade::NewSession", &["secondary-n", "secondary-shift-o"], "!Terminal"),
        spec("terminal::NewTerminal", &["secondary-n"], "Terminal"),
        spec("ade::ReviewChanges", &["secondary-d"], "!Terminal && !Editor"),
        spec("ade::CommandPalette", &["secondary-k"], ""),
        spec("ade::ShowUsage", &[], ""),
    ];
    Context { commands, mac, aliases: &[("sidebar.toggle", "ade::ToggleSidebar")] }
}

fn linux() -> Context {
    some_commands(false)
}

fn state(text: &str) -> KeyState {
    KeyState::read(Some(text), &linux())
}

/// `ctrl alt shift meta key`: the stroke of the key held with the named modifiers.
fn stroke(words: &str) -> Stroke {
    let mut words: Vec<&str> = words.split(' ').collect();
    let key = words.pop().unwrap().to_string();
    let held = |name: &str| words.contains(&name);
    Stroke { key, ctrl: held("ctrl"), alt: held("alt"), shift: held("shift"), meta: held("meta") }
}

fn key(text: &str) -> Stroke {
    parse_key(text, false).unwrap()
}

fn refusal(text: &str) -> String {
    parse_key(text, false).unwrap_err()
}

fn when(text: &str) -> Option<When> {
    parse_when(text)
}

fn is(text: &str, truths: &[&str]) -> bool {
    parse_when(text).unwrap().holds(&|name| truths.contains(&name))
}

/// The keys of a command's rules, in ADE's words.
fn bound(state: &KeyState, id: &str) -> Vec<String> {
    state.rules.iter().filter(|rule| rule.command == id).map(|rule| dash_key(&rule.stroke, "super")).collect()
}

fn rule<'a>(state: &'a KeyState, id: &str, at: usize) -> &'a Rule {
    state.rules.iter().filter(|rule| rule.command == id).nth(at).unwrap()
}

fn input(command: &str, key: &str, when: &str) -> Input {
    Input { command: command.to_string().into(), key: key.into(), when: when.into() }
}

// --- Keys --------------------------------------------------------------------------------------------------------

#[test]
fn t3_codes_spelling() {
    assert_eq!(key("mod+shift+k"), stroke("ctrl shift k"));
    assert_eq!(parse_key("mod+shift+k", true).unwrap(), stroke("shift meta k"));
    assert_eq!(key("mod++"), stroke("ctrl +"));
    assert_eq!(key("ctrl+alt+["), stroke("ctrl alt ["));
    assert_eq!(key("cmd+k"), stroke("meta k"));
    assert_eq!(key("meta+k"), stroke("meta k"));
    assert_eq!(key("option+control+k"), stroke("ctrl alt k"));
    assert_eq!(key("esc"), stroke("escape"));
    assert_eq!(key("space"), stroke("space"));
    assert_eq!(key("alt+arrowup"), stroke("alt up"));
    assert_eq!(key("Mod+Shift+K"), stroke("ctrl shift k"));
}

#[test]
fn ades_spelling() {
    assert_eq!(key("secondary-shift-]"), stroke("ctrl shift ]"));
    assert_eq!(parse_key("secondary-shift-]", true).unwrap(), stroke("shift meta ]"));
    assert_eq!(key("cmd--"), stroke("meta -"));
    assert_eq!(key("secondary-+"), stroke("ctrl +"));
    assert_eq!(key("alt-cmd-i"), stroke("alt meta i"));
    assert_eq!(key("ctrl-`"), stroke("ctrl `"));
    assert_eq!(key("shift-f6"), stroke("shift f6"));
    assert_eq!(key("secondary-numpadadd"), stroke("ctrl numpadadd"));
    assert_eq!(key("super-shift-u"), stroke("shift meta u"));
}

#[test]
fn a_key_that_is_no_key_a_sequence_or_too_long_is_refused_with_a_reason() {
    for text in ["", "mod+", "mod+a+b", "mod+shift", "ctrl-banana", "f25", "f01"] {
        assert!(refusal(text).contains("no key"), "{text}: {}", refusal(text));
    }
    assert!(refusal("ctrl-k ctrl-s").contains("sequence"));
    assert!(refusal("hyper-a").contains("unknown modifier hyper"));
    assert!(refusal(&format!("ctrl+{}", "a".repeat(60))).contains("64"));
}

#[test]
fn a_stroke_written_back_reads_as_the_same_stroke_in_both_spellings() {
    for text in ["mod+shift+]", "ctrl+alt+[", "mod++", "mod+-", "alt+arrowup", "shift+f6", "mod+space", "escape"] {
        for mac in [false, true] {
            let stroke = parse_key(text, mac).unwrap();
            assert_eq!(parse_key(&t3_key(&stroke, mac), mac).unwrap(), stroke, "{text} as T3 Code's");
            assert_eq!(parse_key(&dash_key(&stroke, if mac { "cmd" } else { "super" }), mac).unwrap(), stroke, "{text} as ADE's");
        }
    }
    assert_eq!(t3_key(&stroke("ctrl +"), false), "mod++");
    assert_eq!(dash_key(&stroke("shift meta u"), "win"), "win-shift-u");
}

#[test]
fn a_hint_writes_a_stroke_as_t3_code_does() {
    assert_eq!(label(&stroke("ctrl alt shift meta k"), true), "⌃⌥⇧⌘K");
    assert_eq!(label(&stroke("ctrl shift pageup"), false), "Ctrl+Shift+PageUp");
    assert_eq!(label_parts(&stroke("meta escape"), true), ["⌘", "Esc"]);
    assert_eq!(label(&stroke("f6"), true), "F6");
    assert_eq!(label(&stroke("ctrl up"), false), "Ctrl+Up");
}

#[test]
fn every_command_of_the_window_has_default_keys_that_parse_and_none_shares_one_where_both_run() {
    for mac in [false, true] {
        for navigation in [false, true] {
            let context = context(mac, navigation);
            let state = KeyState::read(None, context);
            for spec in &context.commands {
                let own = context.defaults_of(&spec.id);
                assert_eq!(own.len(), spec.keys.len(), "{}", spec.id);
                assert_eq!(strokes_of(&state.rules, &spec.id).len(), spec.keys.len(), "{}", spec.id);
                for rule in own {
                    let other = conflict(&state.rules, &spec.id, &rule.stroke, rule.when.as_ref(), mac);
                    assert!(other.is_none(), "{} and {}", spec.id, other.unwrap().command);
                }
            }
        }
    }
}

// --- When --------------------------------------------------------------------------------------------------------

#[test]
fn and_binds_tighter_than_or_not_tighter_than_both_and_parentheses_group() {
    assert!(is("a || b && c", &["a"]) && !is("a || b && c", &["b"]) && is("a || b && c", &["b", "c"]));
    assert!(!is("(a || b) && c", &["a"]) && is("(a || b) && c", &["a", "c"]));
    assert!(is("!(a || b)", &[]) && !is("!(a || b)", &["b"]));
    assert!(is("!!a", &["a"]));
}

#[test]
fn true_and_false_are_themselves_and_an_unknown_name_is_false() {
    assert!(is("true", &[]) && !is("false", &["false"]));
    assert!(!is("someFutureKey", &[]) && is("!someFutureKey", &[]));
    assert!(holds(None, &|_| false));
}

#[test]
fn the_context_keys_of_t3_code_and_ades_own_parse() {
    for name in super::super::commands::WHEN_VARIABLES.iter().filter(|name| **name != "false") {
        assert!(is(name, &[name]), "{name}");
    }
    assert_eq!(when("!Terminal && !Editor").unwrap().to_string(), "!terminalFocus && !editorFocus");
    assert_eq!(when("!Browser").unwrap().to_string(), "!browserFocus");
    assert!(is("Terminal", &["terminalFocus"]));
}

#[test]
fn a_condition_that_does_not_parse_or_is_past_the_limits_is_refused() {
    for bad in ["", "a &&", "(a", "a b", "a & b", "a | b", "&& a", "a)", "1a", "a || || b"] {
        assert_eq!(when(bad), None, "{bad}");
    }
    assert_eq!(when_error("a &&"), Some("Use variables with !, &&, ||, and parentheses."));
    assert_eq!(when_error("terminalFocus"), None);
    let ands = |count: usize| format!("a{}", " && a".repeat(count));
    assert!(when(&ands(51)).is_some() && when(&ands(52)).is_none());
    assert!(when_error(&ands(52)).unwrap().contains("256"));
    let nested = |depth: usize| format!("{}a{}", "(".repeat(depth), ")".repeat(depth));
    assert!(when(&nested(64)).is_some() && when(&nested(65)).is_none());
    let nots = |count: usize| format!("{}a", "!".repeat(count));
    assert!(when(&nots(64)).is_some() && when(&nots(65)).is_none());
}

#[test]
fn a_condition_writes_back_with_only_the_parentheses_it_needs() {
    for text in ["a || b && c", "(a || b) && c", "!(a && b)", "!a && (b || !c)", "a.b-c_d"] {
        assert_eq!(when(text).unwrap().to_string(), text);
    }
    assert_eq!(when("((a))").unwrap().to_string(), "a");
}

#[test]
fn two_conditions_overlap_when_some_focus_and_panels_satisfy_both_on_this_platform() {
    let overlaps = |a: &str, b: &str, mac: bool| overlap(when(a).as_ref(), when(b).as_ref(), mac);
    assert!(!overlaps("terminalFocus", "!terminalFocus", true));
    assert!(!overlaps("a && b", "!a || !b", true));
    assert!(overlaps("a", "b", true));
    assert!(overlaps("", "b", true));
    assert!(!overlaps("false", "", true));
    assert!(overlaps("isMac && a", "b", true));
    assert!(!overlaps("!isMac", "", true) && overlaps("!isMac", "", false));
}

// --- keybindings.json --------------------------------------------------------------------------------------------

#[test]
fn a_missing_file_an_object_an_array_a_broken_file_and_a_newer_one() {
    let kind = |text: &str| match read_document(Some(text)) {
        Document::Broken(issue) => issue.kind,
        document => panic!("{document:?}"),
    };
    assert_eq!(read_document(None), Document::Missing);
    assert_eq!(read_document(Some("{}")), Document::Object(Map::new()));
    assert_eq!(read_document(Some("[]")), Document::Array(Vec::new()));
    for broken in ["{", "null", "3", "\"text\"", "true"] {
        assert_eq!(kind(broken), IssueKind::Malformed, "{broken}");
    }
    assert_eq!(kind(r#"{"version": 3, "commands": {}}"#), IssueKind::Version);
}

#[test]
fn in_the_object_a_key_replaces_every_default_and_keeps_the_context_and_null_unassigns() {
    let state = state(r#"{"ade::NewSession": "ctrl-shift-y", "ade::ToggleSidebar": null}"#);
    assert_eq!(bound(&state, "ade::NewSession"), ["ctrl-shift-y"]);
    assert_eq!(rule(&state, "ade::NewSession", 0).when, when("!terminalFocus"));
    assert!(bound(&state, "ade::ToggleSidebar").is_empty());
    assert_eq!(bound(&state, "ade::CommandPalette"), ["ctrl-k"]);
    assert!(state.issues().is_empty() && old_agent_reads(&state.document));
}

#[test]
fn in_the_object_an_unknown_id_a_bad_key_and_another_shape_are_reported() {
    let state = state(r#"{"ade::Gone": "ctrl-g", "ade::ToggleSidebar": "hyper-b", "ade::CommandPalette": 7}"#);
    let issues: Vec<_> = state.issues().iter().map(|issue| (issue.kind, issue.id.as_deref().unwrap())).collect();
    assert_eq!(issues, [(IssueKind::Command, "ade::Gone"), (IssueKind::Entry, "ade::ToggleSidebar"), (IssueKind::Entry, "ade::CommandPalette")]);
    // As 0.1.138 reads it: a key that does not parse leaves its command none; a shape it skips keeps the defaults.
    assert!(bound(&state, "ade::ToggleSidebar").is_empty());
    assert_eq!(bound(&state, "ade::CommandPalette"), ["ctrl-k"]);
}

#[test]
fn the_object_holds_the_newer_rules_with_a_condition_alone_or_as_a_list() {
    let state = state(
        r#"{"ade::CommandPalette": {"key": "mod+shift+k", "when": "!terminalFocus"},
            "ade::ReviewChanges": [{"key": "mod+d"}, {"key": "mod+shift+d", "when": "previewFocus"}],
            "ade::ToggleSidebar": []}"#,
    );
    assert_eq!(rule(&state, "ade::CommandPalette", 0).when, when("!terminalFocus"));
    assert_eq!(bound(&state, "ade::ReviewChanges"), ["ctrl-d", "ctrl-shift-d"]);
    assert_eq!(when_text(rule(&state, "ade::ReviewChanges", 0).when.as_ref()), "!terminalFocus && !editorFocus");
    assert_eq!(when_text(rule(&state, "ade::ReviewChanges", 1).when.as_ref()), "previewFocus");
    assert!(bound(&state, "ade::ToggleSidebar").is_empty());
    assert!(!old_agent_reads(&state.document));
}

#[test]
fn in_t3_codes_array_broken_rules_are_skipped_by_index_and_its_names_understood() {
    let state = state(
        r#"[{"key": "mod+shift+b", "command": "sidebar.toggle"},
            {"key": "mod+e", "command": "chat.nothing"},
            "mod+x",
            {"key": "mod+k", "command": "ade::CommandPalette", "when": "!terminalFocus &&"},
            {"key": 3, "command": "ade::CommandPalette"},
            {"key": "mod+shift+k", "command": "ade::CommandPalette", "when": "!terminalFocus"}]"#,
    );
    let issues: Vec<_> = state.issues().iter().map(|issue| (issue.kind, issue.index.unwrap())).collect();
    assert_eq!(issues, [(IssueKind::Command, 1), (IssueKind::Entry, 2), (IssueKind::Entry, 3), (IssueKind::Entry, 4)]);
    assert_eq!(bound(&state, "ade::ToggleSidebar"), ["ctrl-shift-b"]);
    assert_eq!(bound(&state, "ade::CommandPalette"), ["ctrl-shift-k"]);
    assert_eq!(state.rules.last().unwrap().origin, Origin::Array(5));
}

#[test]
fn past_256_rules_only_the_last_256_apply_with_a_warning() {
    let many: Vec<Value> = (0..MAX_RULES + 4).map(|at| json!({ "key": format!("mod+{}", char::from(b'a' + (at % 26) as u8)), "command": "ade::ShowUsage", "when": format!("w{at}") })).collect();
    let state = state(&Value::Array(many).to_string());
    assert_eq!(state.custom.rules.len(), MAX_RULES);
    assert_eq!(state.custom.rules[0].origin, Origin::Array(4));
    assert_eq!(state.issues().iter().map(|issue| issue.kind).collect::<Vec<_>>(), [IssueKind::TooMany]);
    assert_eq!(state.rules.len(), MAX_RULES);
}

#[test]
fn a_broken_file_leaves_every_default_and_one_issue() {
    let state = state("{");
    assert_eq!(state.rules, linux().defaults());
    assert_eq!(state.issues().len(), 1);
}

#[test]
fn a_script_of_a_project_takes_a_key_by_its_command() {
    let state = state(r#"[{"key": "mod+shift+1", "command": "script.dev-server.run"}, {"key": "mod+2", "command": "script..run"}]"#);
    assert_eq!(bound(&state, "script.dev-server.run"), ["ctrl-shift-1"]);
    assert_eq!(state.issues().len(), 1);
}

// --- Which rule runs ---------------------------------------------------------------------------------------------

fn runs(state: &KeyState, key: &str, truths: &[&str]) -> Option<String> {
    let stroke = parse_key(key, false).unwrap();
    winner(&state.rules, |rule| rule.stroke == stroke, &|name| truths.contains(&name)).map(|rule| rule.command.to_string())
}

#[test]
fn the_last_matching_rule_wins_and_the_one_before_it_when_its_condition_fails() {
    let state = state(r#"[{"key": "mod+k", "command": "ade::ToggleSidebar", "when": "previewFocus"}, {"key": "mod+k", "command": "ade::ShowUsage", "when": "composerFocus"}]"#);
    assert_eq!(runs(&state, "ctrl-k", &["previewFocus", "composerFocus"]).unwrap(), "ade::ShowUsage");
    assert_eq!(runs(&state, "ctrl-k", &["previewFocus"]).unwrap(), "ade::ToggleSidebar");
    assert_eq!(runs(&state, "ctrl-k", &[]).unwrap(), "ade::CommandPalette");
}

#[test]
fn mod_n_makes_a_session_outside_a_terminal_and_a_terminal_in_one() {
    let state = KeyState::read(None, &linux());
    assert_eq!(runs(&state, "ctrl-n", &[]).unwrap(), "ade::NewSession");
    assert_eq!(runs(&state, "ctrl-n", &["terminalFocus"]).unwrap(), "terminal::NewTerminal");
}

#[test]
fn a_rule_with_when_false_unassigns_its_key() {
    let state = state(r#"[{"key": "mod+k", "command": "ade::CommandPalette", "when": "false"}]"#);
    assert_eq!(runs(&state, "ctrl-k", &[]), None);
    assert!(strokes_of(&state.rules, "ade::CommandPalette").is_empty());
}

#[test]
fn a_later_rule_on_the_same_key_claims_it_from_the_command_a_hint_names() {
    let state = state(r#"[{"key": "mod+b", "command": "ade::ShowUsage"}]"#);
    assert!(strokes_of(&state.rules, "ade::ToggleSidebar").is_empty());
    assert_eq!(strokes_of(&state.rules, "ade::ShowUsage"), [stroke("ctrl b")]);
}

#[test]
fn a_conflict_is_another_command_on_the_same_key_where_both_can_run() {
    let state = KeyState::read(None, &linux());
    let found = |text: &str| conflicts(&state.rules, "ade::ToggleSidebar", &stroke("ctrl n"), when(text).as_ref(), false).map(|rule| rule.command.to_string()).collect::<Vec<_>>();
    assert_eq!(found(""), ["ade::NewSession", "terminal::NewTerminal"]);
    assert_eq!(found("editorFocus && terminalFocus").len(), 1);
    assert!(found("false").is_empty());
}

#[test]
fn an_override_replaces_a_commands_alternates_too() {
    let state = KeyState::read(Some(r#"{"terminal::ToggleTerminal": "ctrl-shift-t", "ade::NewSession": null}"#), context(false, false));
    assert_eq!(strokes_of(&state.rules, "terminal::ToggleTerminal"), [key("ctrl-shift-t")]);
    assert!(strokes_of(&state.rules, "ade::NewSession").is_empty());
    assert_eq!(strokes_of(&state.rules, "ade::QuickOpen"), [key("ctrl-p")]);
}

#[test]
fn the_default_keys_are_t3_codes_for_the_actions_the_window_has() {
    // packages/shared/src/keybindings.ts at 3f4e5a2, mod as secondary; and Electron's menu for settings.
    let t3 = [
        ("ade::ToggleSidebar", "secondary-b"),
        ("ade::TogglePanel", "secondary-alt-b"),
        ("terminal::ToggleTerminal", "secondary-j ctrl-`"),
        ("terminal::Next", "ctrl-alt-]"),
        ("terminal::Previous", "ctrl-alt-["),
        ("terminal::Split", "secondary-d"),
        ("terminal::SplitVertical", "secondary-shift-d"),
        ("terminal::NewTerminal", "secondary-n"),
        ("ade::NewSession", "secondary-n secondary-shift-o"),
        ("ade::NewLocalSession", "secondary-shift-n"),
        ("ade::NewScratchSession", "secondary-alt-n"),
        ("ade::CommandPalette", "secondary-k"),
        ("ade::QuickOpen", "secondary-p"),
        ("ade::SearchFiles", "secondary-shift-f"),
        ("ade::PickEffort", "secondary-shift-e"),
        ("ade::IncreaseEffort", "ctrl-shift-."),
        ("ade::DecreaseEffort", "ctrl-shift-,"),
        ("ade::ReviewChanges", "secondary-d"),
        ("ade::CloseTab", "secondary-w"),
        ("ade::FocusNextPane", "f6 secondary-f6"),
        ("ade::FocusPreviousPane", "shift-f6 secondary-shift-f6"),
        ("ade::OpenSettings", "secondary-,"),
        ("ade::PickModel", "secondary-shift-m"),
        ("modelPicker.jump.3", "secondary-3"),
        ("modelPicker.previousProvider", "secondary-shift-up"),
        ("ade::PinThread", "secondary-shift-p"),
        ("ade::SettleThread", "secondary-shift-s"),
        ("ade::SideChat", "secondary-alt-shift-s"),
        ("thread::ScrollToTop", "home"),
        // Its mod+j is the terminal's, so the jumper has none; the Agent CLI session opens from the palette.
        ("ade::JumpPalette", ""),
        ("ade::OpenCliSession", ""),
    ];
    let state = KeyState::read(None, context(false, false));
    for (id, keys) in t3 {
        assert_eq!(strokes_of(&state.rules, id), keys.split_whitespace().map(key).collect::<Vec<_>>(), "{id}");
    }
}

#[test]
fn explicit_workspace_keys_of_0_1_138_win_without_changing_the_defaults() {
    for mac in [false, true] {
        let context = context(mac, false);
        let runs = |state: &KeyState, key: &str| {
            let stroke = parse_key(key, mac).unwrap();
            winner(&state.rules, |rule| rule.stroke == stroke, &|_| false).unwrap().command.to_string()
        };
        let defaults = KeyState::read(None, context);
        assert_eq!(runs(&defaults, "mod+shift+b"), "ade::ThreadDetails");
        assert_eq!(runs(&defaults, "mod+shift+g"), "ade::BaseBranch");
        for text in [
            r#"{"ade::PickWorkspace": "secondary-shift-g", "ade::PickBranch": "secondary-shift-b"}"#,
            r#"[{"key": "mod+shift+g", "command": "ade::PickWorkspace"}, {"key": "mod+shift+b", "command": "ade::PickBranch"}]"#,
        ] {
            let imported = KeyState::read(Some(text), context);
            assert!(imported.issues().is_empty());
            assert_eq!(runs(&imported, "mod+shift+b"), "ade::BaseBranch");
            assert_eq!(runs(&imported, "mod+shift+g"), "ade::ChooseWorkspace");
        }
    }
}

// --- Editing keybindings.json ------------------------------------------------------------------------------------

#[test]
fn a_new_key_in_the_object_stays_the_text_0_1_138_reads_and_the_other_entries_stay_in_place() {
    let state = state(r#"{"ade::Gone": "ctrl-g", "ade::CommandPalette": null, "x": {"y": 1}}"#);
    let value = upsert(&state, &linux(), &input("ade::ToggleSidebar", "ctrl-shift-u", ""), Some(rule(&state, "ade::ToggleSidebar", 0))).unwrap();
    assert_eq!(value, json!({ "ade::Gone": "ctrl-g", "ade::CommandPalette": null, "x": { "y": 1 }, "ade::ToggleSidebar": "ctrl-shift-u" }));
    assert_eq!(value.as_object().unwrap().keys().collect::<Vec<_>>(), ["ade::Gone", "ade::CommandPalette", "x", "ade::ToggleSidebar"]);
    // Taking an entry away leaves the rest in their order too.
    let less = reset(&self::state(&value.to_string()), "ade::Gone").unwrap();
    assert_eq!(less.as_object().unwrap().keys().collect::<Vec<_>>(), ["ade::CommandPalette", "x", "ade::ToggleSidebar"]);
}

#[test]
fn a_missing_file_gets_the_object_and_the_commands_own_condition_is_not_written() {
    let edited = |mac: bool, key: &str, when: &str| {
        let context = some_commands(mac);
        let state = KeyState::read(None, &context);
        upsert(&state, &context, &input("ade::ReviewChanges", key, when), Some(rule(&state, "ade::ReviewChanges", 0))).unwrap()
    };
    // 0.1.138 parses only ADE's words, so T3 Code's mod+e goes in as ctrl-e.
    assert_eq!(edited(false, "mod+e", "!terminalFocus && !editorFocus"), json!({ "ade::ReviewChanges": "ctrl-e" }));
    // Another condition, or none, needs the newer rule.
    assert_eq!(edited(false, "mod+e", "previewFocus"), json!({ "ade::ReviewChanges": [{ "key": "ctrl-e", "when": "previewFocus" }] }));
    assert_eq!(edited(false, "mod+e", ""), json!({ "ade::ReviewChanges": [{ "key": "ctrl-e", "when": "true" }] }));
    assert_eq!(edited(true, "mod+alt+[", ""), json!({ "ade::ReviewChanges": [{ "key": "alt-cmd-[", "when": "true" }] }));
}

#[test]
fn changing_one_of_two_default_keys_keeps_the_other() {
    let state = KeyState::read(None, &linux());
    let value = upsert(&state, &linux(), &input("ade::NewSession", "ctrl-shift-y", "!terminalFocus"), Some(rule(&state, "ade::NewSession", 0))).unwrap();
    assert_eq!(value, json!({ "ade::NewSession": [{ "key": "secondary-shift-o" }, { "key": "ctrl-shift-y" }] }));
    assert_eq!(bound(&self::state(&value.to_string()), "ade::NewSession"), ["ctrl-shift-o", "ctrl-shift-y"]);
}

#[test]
fn unassign_leaves_null_for_the_objects_last_key_and_remove_and_reset_bring_the_defaults_back() {
    let state = state(r#"{"ade::ToggleSidebar": "ctrl-shift-u"}"#);
    let sidebar = rule(&state, "ade::ToggleSidebar", 0);
    assert_eq!(unassign(&state, &linux(), sidebar), Ok(json!({ "ade::ToggleSidebar": null })));
    assert_eq!(remove(&state, &linux(), sidebar), Ok(json!({})));
    assert_eq!(reset(&state, "ade::ToggleSidebar"), Ok(json!({})));
    let fresh = KeyState::read(None, &linux());
    assert_eq!(unassign(&fresh, &linux(), rule(&fresh, "ade::NewSession", 1)), Ok(json!({ "ade::NewSession": "secondary-n" })));
}

#[test]
fn in_the_array_an_edit_copies_the_commands_other_defaults_in_front() {
    let state = state(r#"[{"key": "mod+e", "command": "ade::ShowUsage"}, "keep me"]"#);
    let value = upsert(&state, &linux(), &input("ade::NewSession", "mod+shift+y", "!terminalFocus"), Some(rule(&state, "ade::NewSession", 0)));
    assert_eq!(
        value,
        Ok(json!([
            { "key": "mod+shift+o", "command": "ade::NewSession", "when": "!terminalFocus" },
            { "key": "mod+e", "command": "ade::ShowUsage" },
            "keep me",
            { "key": "mod+shift+y", "command": "ade::NewSession", "when": "!terminalFocus" },
        ]))
    );
}

#[test]
fn in_the_array_replace_drops_the_old_rule_and_any_copy_of_the_new_one() {
    let state = state(r#"[{"key": "mod+e", "command": "ade::ShowUsage"}, {"key": "mod+u", "command": "ade::ShowUsage", "when": "usagePageOpen"}]"#);
    let value = upsert(&state, &linux(), &input("ade::ShowUsage", "mod+u", "usagePageOpen"), Some(rule(&state, "ade::ShowUsage", 0)));
    assert_eq!(value, Ok(json!([{ "key": "mod+u", "command": "ade::ShowUsage", "when": "usagePageOpen" }])));
}

#[test]
fn in_the_array_unassign_writes_when_false_and_remove_and_reset_take_rules_away() {
    let state = state(r#"[{"key": "mod+e", "command": "ade::ShowUsage"}]"#);
    let usage = rule(&state, "ade::ShowUsage", 0);
    assert_eq!(unassign(&state, &linux(), usage), Ok(json!([{ "key": "mod+e", "command": "ade::ShowUsage", "when": "false" }])));
    assert_eq!(remove(&state, &linux(), usage), Ok(json!([])));
    let fresh = self::state("[]");
    assert_eq!(unassign(&fresh, &linux(), rule(&fresh, "ade::ToggleSidebar", 0)), Ok(json!([{ "key": "mod+b", "command": "ade::ToggleSidebar", "when": "false" }])));
    let two = self::state(r#"[{"key": "mod+e", "command": "ade::ShowUsage"}, {"key": "mod+b", "command": "ade::ToggleSidebar"}]"#);
    assert_eq!(reset(&two, "ade::ShowUsage"), Ok(json!([{ "key": "mod+b", "command": "ade::ToggleSidebar" }])));
}

#[test]
fn the_sheet_gives_a_command_exactly_one_key_or_none() {
    let object = state(r#"{"ade::NewSession": [{"key": "mod+1"}, {"key": "mod+2"}]}"#);
    assert_eq!(set_key(&object, &linux(), "ade::NewSession", Some("cmd-shift-u")), Ok(json!({ "ade::NewSession": "cmd-shift-u" })));
    assert_eq!(set_key(&object, &linux(), "ade::NewSession", None), Ok(json!({ "ade::NewSession": null })));
    let array = state(r#"[{"key": "mod+1", "command": "ade::NewSession"}, 7]"#);
    assert_eq!(set_key(&array, &linux(), "ade::NewSession", Some("ctrl-3")), Ok(json!([7, { "key": "mod+3", "command": "ade::NewSession", "when": "!terminalFocus" }])));
    assert_eq!(set_key(&array, &linux(), "ade::NewSession", None), Ok(json!([7, { "key": "mod+n", "command": "ade::NewSession", "when": "false" }])));
    assert!(set_key(&object, &linux(), "ade::NewSession", Some("hyper-b")).is_err());
}

#[test]
fn a_broken_or_newer_file_is_never_written_and_a_bad_key_or_condition_is_refused() {
    for text in ["{", r#"{"version": 2}"#] {
        let state = state(text);
        assert!(upsert(&state, &linux(), &input("ade::ToggleSidebar", "mod+b", ""), None).unwrap_err().contains("unchanged"));
        assert!(reset(&state, "ade::ToggleSidebar").is_err());
    }
    let state = KeyState::read(None, &linux());
    for (command, key, when) in [("ade::ToggleSidebar", "hyper-b", ""), ("ade::ToggleSidebar", "mod+b", "a &&"), ("ade::Gone", "mod+b", "")] {
        assert!(upsert(&state, &linux(), &input(command, key, when), None).is_err(), "{command} {key} {when}");
    }
}

#[test]
fn an_entry_of_a_shape_the_editor_does_not_know_is_left_alone_with_a_reason() {
    let state = state(r#"{"ade::ToggleSidebar": {"sequence": ["a", "b"]}}"#);
    assert!(upsert(&state, &linux(), &input("ade::ToggleSidebar", "mod+u", ""), None).is_err());
    assert_eq!(reset(&state, "ade::ToggleSidebar"), Ok(json!({})));
}

#[test]
fn the_file_is_written_with_two_spaces_and_a_final_newline() {
    assert_eq!(document_text(&json!({ "a": "b" })), "{\n  \"a\": \"b\"\n}\n");
}
