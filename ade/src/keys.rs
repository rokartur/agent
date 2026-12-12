use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, Keystroke, Unbind};

use crate::ui::composer::SendInBackground;
use crate::ui::palette::{CommandPalette, JumpPalette, QuickOpen, SearchFiles, SearchSessions, ShowShortcuts};
use crate::ui::sidebar::{OpenSelected, OpenSelectedInLane, SelectNext, SelectPrevious};
use crate::ui::term::{
    CloseFind, CopySelection, Find, FindPrevious, FloatTerminal, NewTerminal, PageDown, PageUp, PasteClipboard, ScrollBottom, ScrollTop, SelectAll, SendBackTab, SendTab, ToggleTerminal,
};
use crate::ui::thread::{FindInThread, ScrollDown, ScrollToBottom, ScrollToTop, ScrollUp};
use crate::{
    CloseOtherTabs, CloseTab, FocusNextPane, FocusPreviousPane, GoBack, GoForward, NewSession, NextTab, OpenBrowser, OpenSettings, PickAgent, PickBranch, PickEffort, PickMode, PickModel,
    PickWorkspace, PopOutTab, PreviousRecentTab, PreviousTab, Quit, ReviewChanges, ShowActivity, ShowFiles, ShowHistory, ShowIssues, ShowPullRequests, ShowSchedules, ShowUsage, SideChat, SplitDown,
    SplitRight, TogglePanel, ToggleSidebar, Triage,
};

/// Under the app's root, `~/.agents/app`.
pub const FILE: &str = "keybindings.json";

/// A command a key, the palette or the shortcut sheet runs. Its id is the GPUI action name, such as `ade::NewSession`.
pub struct Command {
    pub title: &'static str,
    /// The default key; `keybindings.json` overrides it.
    pub key: Option<&'static str>,
    /// The key context the key works in; None is the whole window.
    pub context: Option<&'static str>,
    pub action: fn() -> Box<dyn Action>,
}

impl Command {
    pub fn id(&self) -> &'static str {
        (self.action)().name()
    }
}

pub const COMMANDS: &[Command] = &[
    Command { title: "Quit", key: Some("secondary-q"), context: None, action: || Box::new(Quit) },
    Command { title: "New session", key: Some("secondary-n"), context: None, action: || Box::new(NewSession) },
    Command { title: "Open settings", key: Some("secondary-,"), context: None, action: || Box::new(OpenSettings) },
    Command { title: "Jump to session", key: Some("secondary-j"), context: None, action: || Box::new(JumpPalette) },
    Command { title: "Command palette", key: Some("secondary-k"), context: None, action: || Box::new(CommandPalette) },
    Command { title: "Open a file", key: Some("secondary-p"), context: None, action: || Box::new(QuickOpen) },
    Command { title: "Search the files", key: Some("secondary-shift-f"), context: None, action: || Box::new(SearchFiles) },
    Command { title: "Search the sessions", key: Some("secondary-shift-j"), context: None, action: || Box::new(SearchSessions) },
    Command { title: "Keyboard shortcuts", key: Some("secondary-/"), context: None, action: || Box::new(ShowShortcuts) },
    Command { title: "Toggle sidebar", key: Some("secondary-b"), context: None, action: || Box::new(ToggleSidebar) },
    Command { title: "Toggle panel", key: Some("secondary-alt-b"), context: None, action: || Box::new(TogglePanel) },
    Command { title: "Next tab", key: Some("secondary-shift-]"), context: None, action: || Box::new(NextTab) },
    Command { title: "Previous tab", key: Some("secondary-shift-["), context: None, action: || Box::new(PreviousTab) },
    Command { title: "Show activity", key: Some("secondary-shift-i"), context: None, action: || Box::new(ShowActivity) },
    Command { title: "Show pull requests", key: None, context: None, action: || Box::new(ShowPullRequests) },
    Command { title: "Show issues", key: None, context: None, action: || Box::new(ShowIssues) },
    Command { title: "Show schedules", key: None, context: None, action: || Box::new(ShowSchedules) },
    Command { title: "Show usage", key: None, context: None, action: || Box::new(ShowUsage) },
    Command { title: "Triage an ADE problem from its log", key: None, context: None, action: || Box::new(Triage) },
    Command { title: "Import Claude Code or Codex history", key: None, context: None, action: || Box::new(ShowHistory) },
    Command { title: "Back to the previous session", key: Some("secondary-["), context: None, action: || Box::new(GoBack) },
    Command { title: "Forward to the next session", key: Some("secondary-]"), context: None, action: || Box::new(GoForward) },
    Command { title: "Previous recent tab", key: Some("ctrl-tab"), context: None, action: || Box::new(PreviousRecentTab) },
    Command { title: "Pop out tab", key: Some("secondary-shift-o"), context: None, action: || Box::new(PopOutTab) },
    Command { title: "Split tab right", key: Some("secondary-\\"), context: None, action: || Box::new(SplitRight) },
    Command { title: "Split tab down", key: None, context: None, action: || Box::new(SplitDown) },
    Command { title: "Close tab", key: Some("secondary-w"), context: None, action: || Box::new(CloseTab) },
    Command { title: "Close other tabs", key: None, context: None, action: || Box::new(CloseOtherTabs) },
    Command { title: "Show files", key: None, context: None, action: || Box::new(ShowFiles) },
    Command { title: "Open browser", key: None, context: None, action: || Box::new(OpenBrowser) },
    Command { title: "Open a side chat", key: Some("secondary-shift-s"), context: None, action: || Box::new(SideChat) },
    Command { title: "Review the changes", key: None, context: None, action: || Box::new(ReviewChanges) },
    Command { title: "Find in thread", key: Some("secondary-f"), context: None, action: || Box::new(FindInThread) },
    // F6 walks the panes as in VS Code and Windows; Tab stays with the controls inside a pane.
    Command { title: "Focus next pane", key: Some("f6"), context: None, action: || Box::new(FocusNextPane) },
    Command { title: "Focus previous pane", key: Some("shift-f6"), context: None, action: || Box::new(FocusPreviousPane) },
    Command { title: "Select previous session", key: Some("up"), context: Some("Sidebar"), action: || Box::new(SelectPrevious) },
    Command { title: "Select next session", key: Some("down"), context: Some("Sidebar"), action: || Box::new(SelectNext) },
    Command { title: "Open selected session", key: Some("enter"), context: Some("Sidebar"), action: || Box::new(OpenSelected) },
    Command { title: "Open selected session in a new lane", key: Some("secondary-enter"), context: Some("Sidebar"), action: || Box::new(OpenSelectedInLane) },
    Command { title: "Thread scroll up", key: Some("up"), context: Some("Thread"), action: || Box::new(ScrollUp) },
    Command { title: "Thread scroll down", key: Some("down"), context: Some("Thread"), action: || Box::new(ScrollDown) },
    Command { title: "Thread scroll to top", key: Some("home"), context: Some("Thread"), action: || Box::new(ScrollToTop) },
    Command { title: "Thread scroll to bottom", key: Some("end"), context: Some("Thread"), action: || Box::new(ScrollToBottom) },
    Command { title: "Pick agent", key: Some("secondary-shift-a"), context: None, action: || Box::new(PickAgent) },
    Command { title: "Pick model", key: Some("secondary-shift-m"), context: None, action: || Box::new(PickModel) },
    Command { title: "Pick effort", key: Some("secondary-shift-e"), context: None, action: || Box::new(PickEffort) },
    Command { title: "Pick mode", key: Some("secondary-shift-x"), context: None, action: || Box::new(PickMode) },
    Command { title: "Pick workspace", key: Some("secondary-shift-g"), context: None, action: || Box::new(PickWorkspace) },
    Command { title: "Pick branch", key: Some("secondary-shift-b"), context: None, action: || Box::new(PickBranch) },
    Command { title: "Send in background", key: Some("secondary-alt-enter"), context: Some("Composer"), action: || Box::new(SendInBackground) },
    Command { title: "Toggle terminal", key: Some("ctrl-`"), context: None, action: || Box::new(ToggleTerminal) },
    Command { title: "Floating terminal", key: Some("ctrl-~"), context: None, action: || Box::new(FloatTerminal) },
    Command { title: "New terminal", key: None, context: None, action: || Box::new(NewTerminal) },
    // Off macOS ctrl-c and the other ctrl keys belong to the program in the terminal, so these take ctrl-shift.
    Command { title: "Copy terminal selection", key: Some(if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-shift-c" }), context: Some("Terminal"), action: || Box::new(CopySelection) },
    Command { title: "Paste into terminal", key: Some(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-shift-v" }), context: Some("Terminal"), action: || Box::new(PasteClipboard) },
    Command { title: "Select all terminal text", key: Some(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-shift-a" }), context: Some("Terminal"), action: || Box::new(SelectAll) },
    Command { title: "Find in terminal", key: Some(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-shift-f" }), context: Some("Terminal"), action: || Box::new(Find) },
    Command { title: "Find previous in terminal", key: Some("shift-enter"), context: Some("TerminalFind"), action: || Box::new(FindPrevious) },
    Command { title: "Close terminal find", key: Some("escape"), context: Some("TerminalFind"), action: || Box::new(CloseFind) },
    Command { title: "Terminal page up", key: Some("shift-pageup"), context: Some("Terminal"), action: || Box::new(PageUp) },
    Command { title: "Terminal page down", key: Some("shift-pagedown"), context: Some("Terminal"), action: || Box::new(PageDown) },
    Command { title: "Terminal scroll to top", key: Some(if cfg!(target_os = "macos") { "cmd-home" } else { "ctrl-shift-home" }), context: Some("Terminal"), action: || Box::new(ScrollTop) },
    Command { title: "Terminal scroll to bottom", key: Some(if cfg!(target_os = "macos") { "cmd-end" } else { "ctrl-shift-end" }), context: Some("Terminal"), action: || Box::new(ScrollBottom) },
    // The kit's root binds tab to move focus; inside a terminal it goes to the program.
    Command { title: "Send tab to terminal", key: Some("tab"), context: Some("Terminal"), action: || Box::new(SendTab) },
    Command { title: "Send shift-tab to terminal", key: Some("shift-tab"), context: Some("Terminal"), action: || Box::new(SendBackTab) },
];

/// The secondary modifier as a hint writes it: `⌘` on macOS, `Ctrl+` on Windows and Linux.
pub const MOD: &str = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };

/// `keybindings.json`: a command id to its key, or to null for no key. Commands it leaves out keep their default.
pub type Overrides = BTreeMap<String, Option<String>>;

/// The key `command` runs on under `overrides`.
pub fn key<'a>(command: &'a Command, overrides: &'a Overrides) -> Option<&'a str> {
    match overrides.get(command.id()) {
        Some(key) => key.as_deref(),
        None => command.key,
    }
}

/// `keybindings.json` under `root`; a broken file is reported and leaves every default in place.
pub fn read(root: &Path) -> Overrides {
    crate::store::read_json(&root.join(FILE))
        .unwrap_or_else(|error| {
            eprintln!("ade: {error}");
            None
        })
        .unwrap_or_default()
}

/// Binds every command to its key under `overrides`. An unknown id or a key that does not parse is reported and skipped.
pub fn bind(overrides: &Overrides, cx: &mut App) {
    for id in overrides.keys().filter(|id| find(id).is_none()) {
        eprintln!("ade: {FILE}: no command {id}");
    }
    let mut bindings = Vec::new();
    for command in COMMANDS {
        let Some(key) = key(command, overrides) else { continue };
        match binding(key, (command.action)(), command, cx) {
            Ok(binding) => bindings.push(binding),
            Err(error) => eprintln!("ade: {FILE}: {error}"),
        }
    }
    cx.bind_keys(bindings);
}

/// Sets the key of command `id`, None for no key, in `root`'s `keybindings.json`, and rebinds it in the running app.
pub fn write_binding(root: &Path, id: &str, key: Option<&str>, cx: &mut App) -> Result<(), String> {
    let command = find(id).ok_or_else(|| format!("no command {id}"))?;
    let path = root.join(FILE);
    let mut overrides: Overrides = crate::store::read_json(&path)?.unwrap_or_default();
    let new = key.map(|key| binding(key, (command.action)(), command, cx)).transpose()?;
    let old = self::key(command, &overrides).map(|old| binding(old, Box::new(Unbind(id.into())), command, cx));
    if same_keys(key, command.key, cx) {
        overrides.remove(id);
    } else {
        overrides.insert(id.to_string(), key.map(str::to_string));
    }
    crate::store::write_json(&path, &serde_json::to_value(&overrides).expect("a map of strings serializes"))?;
    // An old key that did not parse was never bound, so there is nothing to unbind.
    cx.bind_keys(old.and_then(Result::ok).into_iter().chain(new));
    Ok(())
}

/// Whether two keys are the same strokes on this platform: the recorder writes `cmd-b` where a default is `secondary-b`.
fn same_keys(a: Option<&str>, b: Option<&str>, cx: &App) -> bool {
    let os = cx.platform_info().os;
    let strokes = |key: &str| key.split_whitespace().map(|stroke| Keystroke::parse_with_os(stroke, os).ok()).collect::<Vec<_>>();
    match (a, b) {
        (Some(a), Some(b)) => strokes(a) == strokes(b),
        (a, b) => a == b,
    }
}

fn find(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.id() == id)
}

fn binding(key: &str, action: Box<dyn Action>, command: &Command, cx: &App) -> Result<KeyBinding, String> {
    let context = command.context.map(|context| Rc::new(KeyBindingContextPredicate::parse(context).expect("a valid key context")));
    KeyBinding::load(key, action, context, false, None, cx).map_err(|error| format!("{}: {error}", command.id()))
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn every_command_has_its_own_id_and_a_default_key_that_parses(cx: &mut TestAppContext) {
        let mut ids = std::collections::HashSet::new();
        for command in super::COMMANDS {
            assert!(ids.insert(command.id()), "two commands are {}", command.id());
            if let Some(key) = command.key {
                cx.update(|cx| super::binding(key, (command.action)(), command, cx)).unwrap();
                // cmd is the Windows key on Windows; secondary is ctrl there. The terminal's keys differ by target_os.
                let windows = gpui_kit::Keystroke::parse_with_os(key, gpui_kit::OperatingSystem::Windows).unwrap();
                assert!(command.context == Some("Terminal") || !windows.modifiers.platform, "{} takes the Windows key on Windows", command.id());
            }
        }
    }
}
