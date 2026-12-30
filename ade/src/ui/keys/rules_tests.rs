//! The rules behind the window's keys, against T3 Code's at 3f4e5a2 (packages/shared/src/keybindings.ts,
//! apps/server/src/keybindings.ts, apps/web/src/keybindings.ts) and 0.1.138's keybindings.json.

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

fn input(command: &str, key: &str, when: &str) -> Input {
    Input { command: command.to_string().into(), key: key.into(), when: when.into() }
}

// --- Editing keybindings.json ------------------------------------------------------------------------------------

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
