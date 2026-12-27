//! What one key press does (`hotkeys.ts`, `keys-context.ts`, `panel-keys.ts` and the undo key of `sidebar-commands.ts`):
//! of the rules it matches the last one whose condition holds runs, as T3 Code's resolveShortcutCommand, unless the
//! focused view keeps that key for itself.

use std::collections::BTreeMap;

use gpui_kit::{KeyContext, SharedString};

use super::Command;
use super::press::Press;
use super::rules::{Origin, Rule, Spec, Stroke, When, never, platform_value, winner};

pub const UNDO: &str = "ade::UndoThreadChange";

/// The views the focused element stands in, by the names they give `key_context`, the window's own first.
pub struct Focus<'a>(pub &'a [KeyContext]);

impl Focus<'_> {
    pub fn is_in(&self, names: &[&str]) -> bool {
        self.0.iter().any(|context| names.iter().any(|name| context.contains(name)))
    }

    /// Whether keys type here: what takes a character, moves a caret or picks from a list keeps those keys.
    fn types(&self) -> bool {
        self.is_in(&["Input", "Terminal", "Editor", "Menu", "PopupMenu", "AppMenuBar", "Select", "Combobox", "List", "Tree"])
    }

    /// Whether escape closes something here before it is any command's.
    fn closes(&self) -> bool {
        self.is_in(&["Overlay", "Menu", "PopupMenu", "Select", "Combobox"])
    }

    /// The log itself, and never a button in one of its rows or the composer below it.
    fn is_thread(&self) -> bool {
        self.0.last().is_some_and(|context| context.contains("Thread"))
    }
}

/// What the conditions of the rules read: what the window said (`keys::values`) first, then the focus.
pub fn condition(name: &str, focus: &Focus, values: &BTreeMap<SharedString, bool>, mac: bool) -> bool {
    if let Some(value) = values.get(name) {
        return *value;
    }
    match name {
        "terminalFocus" => focus.is_in(&["Terminal"]),
        "threadFocus" => focus.is_thread(),
        "editorFocus" => focus.is_in(&["Editor"]),
        "browserFocus" => focus.is_in(&["Browser"]),
        "diffFocus" => focus.is_in(&["Diff"]),
        "previewFocus" => focus.is_in(&["Browser", "Preview"]),
        "composerFocus" => focus.is_in(&["Composer"]),
        "composerEmpty" => focus.is_in(&["ComposerEmpty"]),
        // A terminal and the file editor type too.
        "editableFocus" => focus.is_in(&["Input", "Terminal", "Editor"]),
        "menuOpen" => focus.is_in(&["Menu", "PopupMenu", "AppMenuBar", "Select", "Combobox"]),
        // An unknown name is false, as in T3 Code.
        name => platform_value(name, mac).unwrap_or(false),
    }
}

/// T3 Code's mod+z. A new notice owns it even inside a text field, until another key press or an edit hands the key back
/// to the field's own undo. A held key undoes once.
#[derive(Default)]
pub struct Undo {
    offered: bool,
    claimed: bool,
    /// The key that undid and is still down: its repeats must not reach the field below.
    down: Option<String>,
}

impl Undo {
    /// Whether the sidebar offers an undo now; each new offer claims the key again.
    pub fn offer(&mut self, on: bool) {
        (self.offered, self.claimed) = (on, on);
    }

    /// Text changed without a key press, by a paste from a menu or dictation: the field's undo is its own again.
    pub fn release(&mut self) {
        self.claimed = false;
    }

    /// Hears each key press before any command does; `undoes` says the press is the undo key's.
    fn hear(&mut self, press: &Press, undoes: bool) {
        if !press.held {
            self.down = None;
            self.claimed &= undoes;
        }
    }

    /// Whether the undo key works inside a text field too: under a fresh offer, and while the press that undid lasts.
    fn claims_fields(&self) -> bool {
        self.offered && self.claimed || self.down.is_some()
    }

    /// Whether the undo key does something: an undo is offered, or the key that undid is still down.
    fn takes(&self, press: &Press) -> bool {
        if press.held { self.down.as_ref() == Some(&press.place) } else { self.offered }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// No rule has this key.
    Unknown,
    /// A rule has the key, but not here: the view below gets it.
    Left,
    /// The key of a command the window does by itself.
    Skipped,
    /// The key is a command's and goes no further; None for a repeat of one that runs once per press.
    Taken(Option<Command>),
}

pub struct Keyboard<'a> {
    pub rules: &'a [Rule],
    pub spec: &'a dyn Fn(&str) -> Option<&'a Spec>,
    pub mac: bool,
    pub focus: Focus<'a>,
    pub values: &'a BTreeMap<SharedString, bool>,
    /// The commands the window does by itself.
    pub skip: &'a [Command],
    /// A dialog covers the window.
    pub modal: bool,
}

impl Keyboard<'_> {
    fn condition(&self, name: &str) -> bool {
        condition(name, &self.focus, self.values, self.mac)
    }

    /// What `press` does here.
    pub fn decide(&self, press: &Press, undo: &mut Undo) -> Decision {
        undo.hear(press, self.rules.iter().any(|rule| rule.command == UNDO && press.matches(&rule.stroke)));
        if press.composing {
            return Decision::Left;
        }
        let matches = |rule: &Rule| press.matches(&rule.stroke) || types_effort(rule, press);
        let read = |name: &str| self.condition(name);
        // A fresh undo notice's key works in a text field too, as in T3 Code.
        let claimed = undo.claims_fields().then(|| winner(self.rules, |rule| rule.command == UNDO && matches(rule), &|name| name != "editableFocus" && read(name))).flatten();
        let Some(rule) = claimed.or_else(|| winner(self.rules, matches, &read)) else {
            return if self.rules.iter().any(matches) { Decision::Left } else { Decision::Unknown };
        };
        if self.skip.contains(&rule.command) {
            return Decision::Skipped;
        }
        let over_shell = (self.spec)(&rule.command).is_some_and(|spec| spec.over_shell);
        if never(rule.when.as_ref()) || self.keeps(rule, press, over_shell) || rule.command == UNDO && !self.undoes(press, undo) {
            return Decision::Left;
        }
        // A held toggle would flicker, a held New session would make many.
        if press.held && !(self.spec)(&rule.command).is_some_and(|spec| spec.repeats) {
            return Decision::Taken(None);
        }
        if rule.command == UNDO {
            undo.down = Some(press.place.clone());
        }
        Decision::Taken(Some(rule.command.clone()))
    }

    /// With nothing to undo, or a dialog or the model picker over the list, the key stays the view's own.
    fn undoes(&self, press: &Press, undo: &Undo) -> bool {
        undo.takes(press) && !self.modal && !self.condition("modelPickerOpen")
    }

    /// Whether the focused view keeps this key, though `rule` has it.
    fn keeps(&self, rule: &Rule, press: &Press, over_shell: bool) -> bool {
        let focus = &self.focus;
        // The keys that type and move are the field's, the list's or the button's own.
        if !press.is_chord() && (focus.types() || matches!(press.place.as_str(), "enter" | "space") && !press.alt && !press.shift && !focus.0.is_empty()) {
            return true;
        }
        if press.place == "escape" && focus.closes() {
            return true;
        }
        match rule.command.as_ref() {
            "ade::ThreadDetails" if focus.is_in(&["CliWorktree"]) && press.is_mod("b", true, self.mac) => return true,
            // During a turn of the CLI its message field has Ctrl+B: the running command goes to the background.
            "ade::ToggleSidebar" if focus.is_in(&["CliTurn"]) && press.is_ctrl("b") => return true,
            _ => {}
        }
        // The list of saved sessions has the Control keys of the terminal's `/resume`, over the sidebar's Ctrl+B.
        if focus.is_in(&["SavedSessions"]) && ["a", "b", "d", "p", "r"].iter().any(|key| press.is_ctrl(key)) {
            return true;
        }
        // The focused model row owns Mod+D, for its star or a voice model's delete.
        if focus.is_in(&["ModelRow", "VoiceModels"]) && press.is_mod("d", false, self.mac) {
            return true;
        }
        // The message field of a served session searches the Agent CLI's history on plain ctrl-r, which off macOS is also
        // Reload: from every command.
        if focus.is_in(&["CliHistory"]) && rule.stroke.plain_ctrl() && rule.stroke.key == "r" {
            return true;
        }
        !over_shell && focus.is_in(&["Terminal"]) && !focus.is_in(&["Input"]) && shell_owns(&rule.stroke)
    }
}

/// Whether a terminal takes this key, though a command has it: ctrl with a letter and nothing else is the shell's (ctrl-w
/// deletes a word, ctrl-b is tmux's prefix), as T3 Code leaves ctrl chords to a focused terminal.
fn shell_owns(stroke: &Stroke) -> bool {
    stroke.plain_ctrl() && stroke.key.len() == 1 && stroke.key.as_bytes()[0].is_ascii_lowercase()
}

/// Dvorak types < and > on the places of w and e, so the default effort keys follow the character there too. The physical
/// comma and period come first on AZERTY, where the comma's key can type a period. A rule of the user's is only itself.
fn types_effort(rule: &Rule, press: &Press) -> bool {
    let typed = match (rule.command.as_ref(), rule.stroke.key.as_str()) {
        ("ade::DecreaseEffort", ",") => "<",
        ("ade::IncreaseEffort", ".") => ">",
        _ => return false,
    };
    let stroke = Stroke { key: typed.into(), ..rule.stroke.clone() };
    rule.origin == Origin::Default && !matches!(press.place.as_str(), "," | ".") && press.matches(&stroke)
}

/// A Ctrl+C that copies nothing backs out of a dialog or a menu by one level, like the CLI's panel_key.
pub fn backs_out(press: &Press, focus: &Focus) -> bool {
    press.is_ctrl("c") && !press.composing && focus.is_in(&["Overlay", "Menu", "PopupMenu"]) && !focus.is_in(&["Terminal", "SideQuestion"])
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod tests;
