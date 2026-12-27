//! The rule that runs on a press is the last that matches it with its condition holding, as T3 Code's
//! resolveShortcutCommand. Off macOS, as the web's tests had it, where nothing else is said: mod is ctrl.

use super::super::commands::context;
use super::super::rules::KeyState;
use super::*;

/// The web's tests name the views one after another; here they are the contexts of the focused element, outside in.
fn stack(names: &str) -> Vec<KeyContext> {
    names.split_whitespace().map(|name| KeyContext::parse(name).unwrap()).collect()
}

fn press(place: &str, typed: &str, held: &str) -> Press {
    let held: Vec<&str> = held.split(' ').collect();
    Press { place: place.into(), typed: typed.into(), ctrl: held.contains(&"ctrl"), alt: held.contains(&"alt"), shift: held.contains(&"shift"), meta: held.contains(&"meta"), ..Press::default() }
}

fn ctrl(key: &str) -> Press {
    press(key, key, "ctrl")
}

struct Window {
    state: KeyState,
    values: BTreeMap<SharedString, bool>,
    skip: Vec<Command>,
    undo: Undo,
    mac: bool,
    modal: bool,
}

impl Window {
    fn new(text: Option<&str>) -> Window {
        Window { state: KeyState::read(text, context(false, false)), values: BTreeMap::new(), skip: Vec::new(), undo: Undo::default(), mac: false, modal: false }
    }

    fn mac() -> Window {
        Window { state: KeyState::read(None, context(true, false)), mac: true, ..Window::new(None) }
    }

    fn with(mut self, values: &[&str]) -> Window {
        self.values = values.iter().map(|name| (SharedString::from(name.to_string()), true)).collect();
        self
    }

    fn decide(&mut self, press: &Press, focus: &str) -> Decision {
        let context = context(self.mac, false);
        let focus = stack(focus);
        let keyboard = Keyboard { rules: &self.state.rules, spec: &|id| context.spec(id), mac: self.mac, focus: Focus(&focus), values: &self.values, skip: &self.skip, modal: self.modal };
        keyboard.decide(press, &mut self.undo)
    }

    /// The command a press runs with the focus there.
    fn runs(&mut self, press: &Press, focus: &str) -> Option<String> {
        match self.decide(press, focus) {
            Decision::Taken(command) => command.map(|command| command.to_string()),
            _ => None,
        }
    }
}

fn is(command: &str) -> Option<String> {
    Some(command.into())
}

#[test]
fn a_rule_with_a_condition_runs_only_where_it_holds() {
    let mut window = Window::new(Some(r#"[{"key": "mod+k", "command": "ade::ToggleSidebar", "when": "composerFocus"}]"#));
    assert_eq!(window.runs(&ctrl("k"), "Composer Input"), is("ade::ToggleSidebar"));
    assert_eq!(window.runs(&ctrl("k"), ""), is("ade::CommandPalette"));
    // The rule replaces the command's default key.
    assert_eq!(window.decide(&ctrl("b"), ""), Decision::Unknown);
}

#[test]
fn the_last_rule_that_matches_wins_even_when_it_spells_the_key_otherwise() {
    let mut window = Window::new(Some(r#"[{"key": "ctrl+}", "command": "ade::ShowUsage"}]"#));
    assert_eq!(window.runs(&press("]", "}", "ctrl shift"), ""), is("ade::ShowUsage"));
    assert_eq!(window.runs(&press("[", "{", "ctrl shift"), ""), is("ade::PreviousTab"));
}

#[test]
fn when_false_unassigns_a_key() {
    let mut window = Window::new(Some(r#"[{"key": "mod+n", "command": "ade::NewSession", "when": "false"}]"#));
    assert_eq!(window.decide(&ctrl("n"), ""), Decision::Left);
    assert_eq!(window.runs(&ctrl("n"), "Terminal"), is("terminal::NewTerminal"));
}

#[test]
fn a_held_key_repeats_only_the_commands_that_say_so() {
    let mut window = Window::new(None);
    let held = |press: Press| Press { held: true, ..press };
    assert_eq!(window.decide(&held(ctrl("b")), ""), Decision::Taken(None));
    assert_eq!(window.runs(&held(press("]", "}", "ctrl shift")), ""), is("ade::NextTab"));
}

#[test]
fn a_command_the_window_does_itself_is_left_to_it() {
    let mut window = Window::new(None);
    window.skip = vec!["ade::Quit".into()];
    assert_eq!(window.decide(&ctrl("q"), ""), Decision::Skipped);
}

#[test]
fn a_press_an_input_method_composes_runs_nothing() {
    assert_eq!(Window::new(None).decide(&Press { composing: true, ..ctrl("k") }, "Composer Input"), Decision::Left);
}

#[test]
fn a_script_runs_on_its_key() {
    assert_eq!(Window::new(Some(r#"{"script.dev.run": "ctrl-shift-1"}"#)).runs(&press("1", "!", "ctrl shift"), "Terminal"), is("script.dev.run"));
}

#[test]
fn a_terminal_keeps_ctrl_with_a_letter_for_its_shell_and_nothing_else() {
    let mut window = Window::new(None);
    for (key, elsewhere) in [("w", "ade::CloseTab"), ("b", "ade::ToggleSidebar"), ("k", "ade::CommandPalette"), ("p", "ade::QuickOpen")] {
        assert_eq!(window.decide(&ctrl(key), "Terminal"), Decision::Left, "{key}");
        assert_eq!(window.runs(&ctrl(key), ""), is(elsewhere));
        assert_eq!(window.runs(&press(key, key, "meta"), "Terminal"), None);
    }
    // The commands for the terminal outrank its shell.
    assert_eq!(window.runs(&ctrl("n"), "Terminal"), is("terminal::NewTerminal"));
    assert_eq!(window.runs(&ctrl("d"), "Terminal"), is("terminal::Split"));
    assert_eq!(window.runs(&ctrl("j"), "Terminal"), is("terminal::ToggleTerminal"));
    assert_eq!(window.runs(&press("tab", "tab", "ctrl"), "Terminal"), is("ade::PreviousRecentTab"));
    // Its search field is no shell.
    assert_eq!(window.runs(&ctrl("b"), "Terminal Input"), is("ade::ToggleSidebar"));
    // On macOS the platform key is command, which no shell has.
    assert_eq!(Window::mac().runs(&press("k", "k", "meta"), "Terminal"), is("ade::CommandPalette"));
}

#[test]
fn ctrl_tilde_floats_the_terminal_and_ctrl_backquote_toggles_the_drawer() {
    let mut window = Window::new(None);
    for focus in ["Terminal", "Composer Input"] {
        assert_eq!(window.runs(&press("`", "~", "ctrl shift"), focus), is("terminal::FloatTerminal"));
        assert_eq!(window.runs(&ctrl("`"), focus), is("terminal::ToggleTerminal"));
    }
}

#[test]
fn the_reload_and_zoom_keys_yield_to_a_browser_tab() {
    let mut window = Window::new(None);
    for (press, command) in [
        (ctrl("r"), "desktop::Reload"),
        (press("r", "r", "ctrl shift"), "desktop::ForceReload"),
        (ctrl("="), "desktop::ZoomIn"),
        (press("numpadadd", "+", "ctrl"), "desktop::ZoomIn"),
        (ctrl("-"), "desktop::ZoomOut"),
        (press("numpadsubtract", "-", "ctrl"), "desktop::ZoomOut"),
        (ctrl("0"), "desktop::ZoomReset"),
        (press("numpad0", "0", "ctrl"), "desktop::ZoomReset"),
    ] {
        assert_eq!(window.decide(&press, "Browser Input"), Decision::Left, "{command}");
        assert_eq!(window.runs(&press, ""), is(command));
    }
    assert_eq!(window.runs(&ctrl("b"), "Browser"), is("ade::ToggleSidebar"));
    assert_eq!(window.runs(&ctrl("["), "Browser"), is("ade::GoBack"));
}

#[test]
fn find_yields_to_the_document_in_front() {
    let mut window = Window::new(None);
    assert_eq!(window.runs(&ctrl("f"), "Composer Input"), is("ade::FindInThread"));
    for focus in ["Terminal", "Editor", "Preview", "Browser", "Diff"] {
        assert_eq!(window.runs(&ctrl("f"), focus), None, "{focus}");
    }
    for name in ["previewFocus", "editorFocus", "browserFocus"] {
        assert!(!condition(name, &Focus(&stack("Diff")), &BTreeMap::new(), false), "{name}");
    }
    assert!(condition("previewFocus", &Focus(&stack("Browser")), &BTreeMap::new(), false));
}

#[test]
fn thread_scrolling_is_for_the_log_never_a_button_in_a_row_or_the_composer() {
    let mut window = Window::new(None);
    for (key, command) in [("up", "thread::ScrollUp"), ("down", "thread::ScrollDown"), ("home", "thread::ScrollToTop"), ("end", "thread::ScrollToBottom")] {
        assert_eq!(window.runs(&press(key, key, ""), "Workspace Thread"), is(command));
        assert_eq!(window.runs(&press(key, key, ""), "Workspace Thread Button"), None);
        assert_eq!(window.runs(&press(key, key, ""), "Workspace Composer Input"), None);
    }
}

#[test]
fn keys_that_type_stay_with_the_field_the_list_and_the_button() {
    let mut window = Window::new(Some(
        r#"[{"key": "j", "command": "ade::ShowUsage"}, {"key": "enter", "command": "ade::NewSession"}, {"key": "escape", "command": "ade::GoBack"}, {"key": "f5", "command": "ade::OpenBrowser"}]"#,
    ));
    assert_eq!(window.runs(&press("j", "j", ""), "Workspace"), is("ade::ShowUsage"));
    for focus in ["Composer Input", "Terminal", "Editor", "Menu"] {
        assert_eq!(window.decide(&press("j", "j", ""), focus), Decision::Left, "{focus}");
        assert_eq!(window.runs(&press("f5", "f5", ""), focus), is("ade::OpenBrowser"), "{focus}");
    }
    assert_eq!(window.decide(&press("enter", "enter", ""), "Workspace"), Decision::Left);
    assert_eq!(window.runs(&press("enter", "enter", ""), ""), is("ade::NewSession"));
    assert_eq!(window.runs(&press("escape", "escape", ""), "Composer Input"), is("ade::GoBack"));
    assert_eq!(window.decide(&press("escape", "escape", ""), "Overlay"), Decision::Left);
}

#[test]
fn plain_ctrl_r_stays_with_the_clis_history_search() {
    let mut window = Window::new(None);
    assert_eq!(window.decide(&ctrl("r"), "Composer CliHistory Input"), Decision::Left);
    assert_eq!(window.runs(&press("r", "r", "ctrl shift"), "Composer CliHistory Input"), is("desktop::ForceReload"));
    // A rule of the user's on ctrl-r yields there too.
    assert_eq!(Window::new(Some(r#"{"ade::ToggleSidebar": "ctrl-r"}"#)).decide(&ctrl("r"), "CliHistory"), Decision::Left);
    assert_eq!(Window::mac().runs(&press("r", "r", "meta"), "CliHistory"), is("desktop::Reload"));
}

#[test]
fn some_views_keep_a_key_of_their_own() {
    let mut window = Window::new(None);
    assert_eq!(window.decide(&ctrl("d"), "VoiceModels"), Decision::Left);
    assert_eq!(window.decide(&ctrl("d"), "ModelRow"), Decision::Left);
    assert_eq!(window.runs(&ctrl("d"), ""), is("ade::ReviewChanges"));
    // PKEY-32 and KEY-31.
    assert_eq!(window.decide(&ctrl("b"), "SavedSessions"), Decision::Left);
    assert_eq!(window.decide(&ctrl("b"), "Composer CliTurn Input"), Decision::Left);
    assert_eq!(window.decide(&press("b", "b", "ctrl shift"), "Composer CliWorktree Input"), Decision::Left);
    assert_eq!(window.runs(&press("b", "b", "ctrl shift"), "Composer Input"), is("ade::ThreadDetails"));
    // On macOS the sidebar is on command, which none of them has.
    assert_eq!(Window::mac().runs(&press("b", "b", "meta"), "Composer CliTurn Input"), is("ade::ToggleSidebar"));
}

#[test]
fn effort_keys_stay_distinct_on_azerty_and_follow_the_typed_brackets_on_dvorak() {
    let mut window = Window::new(None);
    for (place, typed, command) in [
        (",", ".", "ade::DecreaseEffort"),
        (".", "/", "ade::IncreaseEffort"),
        ("w", "<", "ade::DecreaseEffort"),
        ("e", ">", "ade::IncreaseEffort"),
        (",", "<", "ade::DecreaseEffort"),
        (".", ">", "ade::IncreaseEffort"),
    ] {
        assert_eq!(window.runs(&press(place, typed, "ctrl shift"), "Composer Input"), is(command), "{place} {typed}");
    }
    let mut own = Window::new(Some(r#"{"ade::DecreaseEffort": "ctrl-shift-,"}"#));
    assert_eq!(own.runs(&press("w", "<", "ctrl shift"), ""), None);
}

#[test]
fn what_the_window_says_decides_the_shared_chords() {
    let next = press("]", "}", "ctrl shift");
    assert_eq!(Window::new(None).with(&["multipleThreads"]).runs(&next, ""), is("ade::NextThread"));
    assert_eq!(Window::new(None).runs(&next, ""), is("ade::NextTab"));
    assert_eq!(Window::mac().with(&["multipleThreads"]).runs(&press("]", "}", "meta shift"), "Terminal"), is("terminal::Next"));
    // CMD-10: only the open model picker owns the digits.
    assert_eq!(Window::new(None).with(&["modelPickerOpen"]).runs(&ctrl("3"), "Input"), is("modelPicker.jump.3"));
    assert_eq!(Window::new(None).runs(&ctrl("3"), "Input"), is("ade::JumpThread3"));
}

#[test]
fn mod_z_undoes_only_while_the_sidebar_offers_it_and_first_of_all_right_after_the_action() {
    let mut window = Window::new(Some("[]"));
    let z = ctrl("z");
    let undo = is(UNDO);
    assert_eq!(window.decide(&z, ""), Decision::Left);

    // A fresh notice owns the key in the composer too, but never in a terminal, nor under a dialog or the model picker.
    window.undo.offer(true);
    assert_eq!(window.decide(&z, "Terminal"), Decision::Left);
    window.modal = true;
    assert_eq!(window.decide(&z, "Overlay"), Decision::Left);
    window.modal = false;
    window.values.insert("modelPickerOpen".into(), true);
    assert_eq!(window.decide(&z, ""), Decision::Left);
    window.values.clear();
    assert_eq!(window.runs(&z, "Composer Input"), undo);

    // Once the user types, the field's own undo has the key; elsewhere the notice keeps it.
    window.undo.offer(true);
    window.decide(&press("a", "a", ""), "Composer Input");
    assert_eq!(window.decide(&z, "Composer Input"), Decision::Left);
    assert_eq!(window.runs(&z, ""), undo);
    // So does an edit without a key, as a paste from a menu.
    window.undo.offer(true);
    window.decide(&press("a", "a", ""), "");
    window.undo.offer(true);
    window.undo.release();
    assert_eq!(window.decide(&z, "Composer Input"), Decision::Left);

    // The press that undid holds its repeats back from the field, and runs once.
    window.undo.offer(true);
    assert_eq!(window.runs(&z, "Composer Input"), undo);
    window.undo.offer(false);
    let held = Press { held: true, ..z.clone() };
    assert_eq!(window.decide(&held, "Composer Input"), Decision::Taken(None));
    assert_eq!(window.decide(&z, "Composer Input"), Decision::Left);
}

#[test]
fn ctrl_c_backs_out_of_a_dialog_or_a_menu_but_never_of_a_terminal() {
    let backs = |press: &Press, focus: &str| backs_out(press, &Focus(&stack(focus)));
    assert!(backs(&ctrl("c"), "Workspace Overlay Input") && backs(&ctrl("c"), "Menu"));
    assert!(!backs(&ctrl("c"), "Workspace Composer Input") && !backs(&ctrl("c"), "Overlay Terminal") && !backs(&ctrl("c"), "Overlay SideQuestion"));
    assert!(!backs(&press("c", "c", "ctrl shift"), "Overlay") && !backs(&Press { composing: true, ..ctrl("c") }, "Overlay"));
}
