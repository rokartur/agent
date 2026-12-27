//! The window's commands and their keys. Each command keeps the id it had in 0.1.138, and
//! `~/.agents/app/keybindings.json` maps an id to its key, or to null for no key, so a user's file from then works
//! unchanged.

use std::sync::LazyLock;

use super::rules::{Context, Spec, parse_when};

/// `keys` are parted by a space, the one a hint shows first; `when` is empty for the whole window.
fn spec(id: &str, title: &str, keys: &str, when: &str) -> Spec {
    let when = (!when.is_empty()).then(|| parse_when(when).expect("a command's condition parses"));
    Spec { id: id.to_string().into(), title: title.to_string().into(), keys: keys.split_whitespace().map(|key| key.to_string().into()).collect(), when, repeats: false, over_shell: false }
}

impl Spec {
    fn repeats(self) -> Spec {
        Spec { repeats: true, ..self }
    }

    fn over_shell(self) -> Spec {
        Spec { over_shell: true, ..self }
    }
}

/// The commands the window runs from a key or the command palette. The default keys are T3 Code's for the same action
/// (`packages/shared/src/keybindings.ts` at 3f4e5a2), and 0.1.138's where T3 Code has no such action.
fn commands(mac: bool) -> Vec<Spec> {
    let mut commands = vec![
        // A browser tab reloads and zooms its own page on these keys, from its address field and from the page.
        spec("desktop::Reload", "Reload", "secondary-r", "!Browser"),
        spec("desktop::ForceReload", "Force reload", "secondary-shift-r", "!Browser"),
        spec("desktop::ToggleDevTools", "Toggle developer tools", if mac { "alt-cmd-i" } else { "ctrl-shift-i" }, ""),
        spec("desktop::ZoomReset", "Actual size", "secondary-0", "!Browser").repeats(),
        spec("desktop::ZoomIn", "Zoom in", "secondary-= secondary-shift-= secondary-+ secondary-numpadadd", "!Browser").repeats(),
        spec("desktop::ZoomOut", "Zoom out", "secondary-- secondary-numpadsubtract", "!Browser").repeats(),
        spec("desktop::ToggleFullScreen", "Toggle full screen", if mac { "ctrl-cmd-f" } else { "f11" }, ""),
        spec("desktop::PasteAsText", "Paste as text", "secondary-shift-v", ""),
        spec("desktop::CustomFrontend", "Custom frontend: Configure…", "", ""),
        spec("desktop::RestoreFrontend", "Custom frontend: Restore bundled frontend", "", ""),
        spec("desktop::CopyPromptLink", "Copy prompt link", "", ""),
        spec("desktop::CopyPromptLinkWithContext", "Copy prompt link with context", "", ""),
        spec("desktop::CopyReference", "Copy thread reference", "secondary-shift-c", "!Terminal"),
        spec("ade::Quit", "Quit", "secondary-q", ""),
        // T3 Code: chat.new on mod+n and mod+shift+o outside a terminal, where mod+n is terminal.new.
        spec("ade::NewSession", "New session", "secondary-n secondary-shift-o", "!Terminal"),
        spec("ade::NewLocalSession", "New session in this checkout", "secondary-shift-n", "!Terminal"),
        spec("ade::NewScratchSession", "New session without a project", "secondary-alt-n", "!Terminal"),
        spec("ade::OpenSettings", "Open settings", "secondary-,", ""),
        // T3 Code has no session jumper and gives mod+j to the terminal; the command palette lists the sessions.
        spec("ade::JumpPalette", "Jump to session", "", ""),
        spec("ade::CommandPalette", "Command palette", "secondary-k", ""),
        // The file editor comments a line on mod+/.
        spec("ade::ShowShortcuts", "Keyboard shortcuts", "secondary-/", "!Editor"),
        spec("ade::QuickOpen", "Open a file", "secondary-p", ""),
        spec("ade::SearchFiles", "Search the files", "secondary-shift-f", "!Terminal"),
        spec("ade::SearchSessions", "Search the sessions", "secondary-alt-f", "!Terminal"),
        spec("ade::OpenBrowser", "Open browser", "secondary-shift-j", ""),
        spec("ade::GoBack", "Go back", "secondary-[", "!Terminal"),
        spec("ade::GoForward", "Go forward", "secondary-]", "!Terminal"),
        spec("ade::ShowProjects", "Browse projects", "", ""),
        spec("ade::ToggleSidebar", "Toggle sidebar", "secondary-b", ""),
        spec("ade::ToggleBroadcast", "Toggle Broadcast mode", "", ""),
        spec("ade::MaximizePanel", "Toggle maximized right panel", "secondary-alt-e", ""),
        spec("ade::PinThread", "Pin or unpin thread", "secondary-shift-p", "!Terminal"),
        spec("ade::SettleThread", "Settle or reopen thread", "secondary-shift-s", "!Terminal"),
        spec("ade::RegenerateTitle", "Regenerate title", "", ""),
        spec("ade::ToggleThreadRead", "Mark thread read or unread", "", ""),
        // Taken only while the sidebar offers an undo (`Undo` in dispatch.rs).
        spec("ade::UndoThreadChange", "Undo thread action", "secondary-z", "!terminalFocus && !editableFocus"),
        spec("ade::FindInThread", "Find in thread", "secondary-f", "!terminalFocus && !previewFocus && !editorFocus && !browserFocus && !diffFocus"),
        spec("ade::PreviousTurn", "Previous turn", "", ""),
        spec("ade::NextTurn", "Next turn", "", ""),
        spec("thread::ScrollUp", "Thread scroll up", "up", "Thread").repeats(),
        spec("thread::ScrollDown", "Thread scroll down", "down", "Thread").repeats(),
        spec("thread::ScrollToTop", "Thread scroll to top", "home", "Thread"),
        spec("thread::ScrollToBottom", "Thread scroll to bottom", "end", "Thread"),
        spec("ade::ForkThread", "Fork thread", "", ""),
        // T3's Settle takes mod+shift+s. Keep a distinct chord and the ADE action id for a user's override.
        spec("ade::SideChat", "Open a side chat", "secondary-alt-shift-s", "!Terminal"),
        spec("ade::PopOutTab", "Pop out into window", "", "!Terminal"),
        spec("ade::ThreadDetails", "Toggle thread details panel", "secondary-shift-b", "!Terminal"),
        spec("ade::NewPanelTab", "New panel tab", "secondary-t", "!Terminal"),
        spec("ade::Appearance", "Appearance", "", ""),
        spec("ade::Tools", "Tools, MCP servers and skills", "", ""),
        spec("ade::TogglePanel", "Toggle panel", "secondary-alt-b", ""),
        spec("ade::NextTab", "Next tab", "secondary-shift-]", "!multipleThreads && !terminalFocus").repeats(),
        spec("ade::PreviousTab", "Previous tab", "secondary-shift-[", "!multipleThreads && !terminalFocus").repeats(),
        spec("ade::CloseTab", "Close tab", "secondary-w", "!Terminal").repeats(),
        spec("ade::CloseOtherTabs", "Close other tabs", "", "!Terminal"),
        spec("ade::ReopenClosedTab", "Reopen closed tab", "secondary-shift-t", "!Terminal").repeats(),
        spec("ade::SplitRight", "Split right", "secondary-\\", "!Terminal"),
        spec("ade::SplitDown", "Split down", "", "!Terminal"),
        spec("ade::PreviousRecentTab", "Previous recent tab", "ctrl-tab", "!multipleThreads").repeats(),
        // The same chords navigate the sidebar as soon as there is another thread to visit.
        spec("ade::NextThread", "Next thread", "secondary-shift-] ctrl-tab", "multipleThreads && !terminalFocus").repeats(),
        spec("ade::PreviousThread", "Previous thread", "secondary-shift-[ ctrl-shift-tab", "multipleThreads && !terminalFocus").repeats(),
        spec("ade::RecentThreadNext", "Next recent session", "", "").repeats(),
        spec("ade::RecentThreadPrevious", "Previous recent session", "", "").repeats(),
    ];
    commands.extend((1..=9).map(|slot| spec(&format!("ade::JumpThread{slot}"), &format!("Open session {slot}"), &format!("secondary-{slot}"), "!modelPickerOpen && isDesktop")));
    commands.extend([
        spec("ade::CiteSelection", "Cite selection", "", ""),
        // F6 walks the panes as in VS Code and Windows; Tab stays with the controls inside a pane. T3 Code adds mod-F6, which
        // reaches the page where the browser keeps plain F6 for itself.
        spec("ade::FocusNextPane", "Focus next pane", "f6 secondary-f6", "").repeats(),
        spec("ade::FocusPreviousPane", "Focus previous pane", "shift-f6 secondary-shift-f6", "").repeats(),
        spec("ade::PickEffort", "Choose reasoning effort", "secondary-shift-e", "!terminalFocus"),
        spec("ade::IncreaseEffort", "Increase reasoning effort", "ctrl-shift-.", "!terminalFocus && !previewFocus && (!editableFocus || composerFocus)"),
        spec("ade::DecreaseEffort", "Decrease reasoning effort", "ctrl-shift-,", "!terminalFocus && !previewFocus && (!editableFocus || composerFocus)"),
        spec("ade::ShowFiles", "Show files", "", ""),
        spec("ade::OpenFavoriteEditor", "Open in preferred editor", "secondary-o", ""),
        // T3 Code: diff.toggle on mod+d outside a terminal; the file editor selects the next match on it.
        spec("ade::ReviewChanges", "Review the changes", "secondary-d", "!Terminal && !Editor"),
        spec("ade::ShowPullRequests", "Show pull requests", "", ""),
        spec("ade::ShowIssues", "Show issues", "", ""),
        spec("ade::ChooseWorkspace", "Choose workspace", "", ""),
        spec("ade::CycleWorkspace", "Cycle workspace mode", "secondary-shift-x", "!Terminal && !Editor"),
        spec("ade::PreviousWorktree", "Use previous worktree", "secondary-shift-l", "!Terminal && !Editor"),
        spec("ade::BaseBranch", "Choose base branch", "secondary-shift-g", "!Terminal && !Editor"),
        spec("ade::AddProject", "Add project", "", ""),
        spec("ade::PickModel", "Toggle model picker", "secondary-shift-m", "!Terminal"),
        spec("modelPicker.previousProvider", "Previous model provider", "secondary-shift-up", "modelPickerOpen"),
        spec("modelPicker.nextProvider", "Next model provider", "secondary-shift-down", "modelPickerOpen"),
    ]);
    commands.extend((1..=9).map(|n| spec(&format!("modelPicker.jump.{n}"), &format!("Choose model {n}"), &format!("secondary-{n}"), "modelPickerOpen && isDesktop")));
    commands.extend([
        spec("ade::Providers", "Providers", "", ""),
        spec("ade::Environments", "Environments", "", ""),
        spec("ade::EnvironmentPicker", "Start a session on another environment", "secondary-shift-h", "!Terminal && !Editor"),
        spec("ade::CycleHost", "Cycle session host", "", ""),
        spec("ade::Handoff", "Continue on another machine…", "", ""),
        spec("ade::OpenWorkflows", "Open workflows", "", ""),
        spec("ade::ShowSchedules", "Show schedules", "", ""),
        spec("ade::ShowHistory", "Import Claude Code or Codex history", "", ""),
        spec("ade::ScheduledTasks", "Scheduled tasks", "", ""),
        spec("ade::ShowUsage", "Usage", "secondary-u", "!Terminal"),
        spec("ade::ShowActivity", "Show activity", "", ""),
        spec("ade::OpenCliSession", "Open Agent CLI session", "", ""),
        // T3 Code: terminal.toggle on mod+j everywhere, so ctrl-j off macOS hides a focused terminal rather than reaching its
        // shell; ctrl-` stays from 0.1.138 and VS Code.
        spec("terminal::ToggleTerminal", "Toggle terminal", "secondary-j ctrl-`", "").over_shell(),
        spec("terminal::Previous", "Previous terminal", if mac { "secondary-shift-[" } else { "ctrl-alt-[" }, "Terminal").repeats(),
        spec("terminal::Next", "Next terminal", if mac { "secondary-shift-]" } else { "ctrl-alt-]" }, "Terminal").repeats(),
        spec("terminal::Split", "Split terminal right", "secondary-d", "Terminal").over_shell(),
        spec("terminal::SplitVertical", "Split terminal down", "secondary-shift-d", "Terminal"),
        spec("terminal::FloatTerminal", "Floating terminal", "ctrl-shift-`", ""),
        // T3 Code: terminal.new on mod+n in a terminal.
        spec("terminal::NewTerminal", "New terminal", "secondary-n", "Terminal").over_shell(),
    ]);
    commands
}

/// The keys of 0.1.138 that overlap T3 Code's defaults, for whoever chose them (`ade_navigation_keys`). They change the
/// defaults before the user's file is read, so its rules, unassignments and conditions always win.
const NAVIGATION: [(&str, &str); 5] = [
    ("ade::SearchSessions", "secondary-shift-j"),
    ("ade::ChooseWorkspace", "secondary-shift-g"),
    ("ade::BaseBranch", "secondary-shift-b"),
    ("ade::OpenBrowser", "secondary-alt-j"),
    ("ade::ThreadDetails", "secondary-alt-shift-b"),
];

/// By platform and by whether the navigation keys of 0.1.138 are on.
static CONTEXTS: LazyLock<[[Context; 2]; 2]> = LazyLock::new(|| {
    [false, true].map(|mac| {
        [false, true].map(|navigation| {
            let mut commands = commands(mac);
            for spec in commands.iter_mut().filter(|_| navigation) {
                if let Some((_, key)) = NAVIGATION.iter().find(|(id, _)| spec.id == *id) {
                    spec.keys = vec![(*key).into()];
                }
            }
            Context { commands, mac, aliases: &T3_ALIASES }
        })
    })
});

/// The commands as `keybindings.json`'s rules read them on a platform, with T3 Code's names for those it has.
pub fn context(mac: bool, navigation: bool) -> &'static Context {
    &CONTEXTS[usize::from(mac)][usize::from(navigation)]
}

/// T3 Code's command names (`packages/contracts/src/keybindings.ts` at 3f4e5a2) for the window's commands that do the
/// same, so a rule copied from T3 Code's `~/.t3/userdata/keybindings.json` runs here. A name whose command this window
/// lacks stays unknown, and keybindings.json's warning names it.
pub const T3_ALIASES: [(&str, &str); 62] = [
    ("modelPicker.toggle", "ade::PickModel"),
    ("sidebar.toggle", "ade::ToggleSidebar"),
    ("workspace.focusNext", "ade::FocusNextPane"),
    ("workspace.focusPrevious", "ade::FocusPreviousPane"),
    ("navigation.back", "ade::GoBack"),
    ("navigation.forward", "ade::GoForward"),
    ("terminal.toggle", "terminal::ToggleTerminal"),
    ("terminal.next", "terminal::Next"),
    ("terminal.previous", "terminal::Previous"),
    ("terminal.split", "terminal::Split"),
    ("terminal.splitVertical", "terminal::SplitVertical"),
    ("terminal.new", "terminal::NewTerminal"),
    ("rightPanel.toggle", "ade::TogglePanel"),
    ("rightPanel.toggleMaximized", "ade::MaximizePanel"),
    ("rightPanel.new", "ade::NewPanelTab"),
    ("rightPanel.close", "ade::CloseTab"),
    ("thread.popout", "ade::PopOutTab"),
    ("threadPanel.toggle", "ade::ThreadDetails"),
    ("view.reopenClosed", "ade::ReopenClosedTab"),
    ("composer.effort", "ade::PickEffort"),
    ("composer.increaseEffort", "ade::IncreaseEffort"),
    ("composer.decreaseEffort", "ade::DecreaseEffort"),
    ("diff.toggle", "ade::ReviewChanges"),
    ("preview.toggle", "ade::OpenBrowser"),
    ("commandPalette.toggle", "ade::CommandPalette"),
    ("filePicker.toggle", "ade::QuickOpen"),
    ("projectSearch.toggle", "ade::SearchFiles"),
    ("usage.open", "ade::ShowUsage"),
    ("chat.new", "ade::NewSession"),
    ("chat.newLocal", "ade::NewLocalSession"),
    ("chat.newWithoutProject", "ade::NewScratchSession"),
    ("composer.host", "ade::EnvironmentPicker"),
    ("composer.cycleHost", "ade::CycleHost"),
    // The original ADE shortcuts clash with composer.branch and threadPanel.toggle.
    // Import explicit bindings of 0.1.138 without changing either default in this window.
    ("ade::PickWorkspace", "ade::ChooseWorkspace"),
    ("ade::PickBranch", "ade::BaseBranch"),
    ("composer.workspace", "ade::CycleWorkspace"),
    ("composer.branch", "ade::BaseBranch"),
    ("composer.previousWorktree", "ade::PreviousWorktree"),
    ("thread.pin", "ade::PinThread"),
    ("thread.settle", "ade::SettleThread"),
    ("thread.regenerateTitle", "ade::RegenerateTitle"),
    ("thread.toggleRead", "ade::ToggleThreadRead"),
    ("thread.undo", "ade::UndoThreadChange"),
    ("thread.previousTurn", "ade::PreviousTurn"),
    ("thread.nextTurn", "ade::NextTurn"),
    ("chat.find", "ade::FindInThread"),
    ("thread.copyReference", "desktop::CopyReference"),
    ("thread.recent.next", "ade::RecentThreadNext"),
    ("thread.recent.previous", "ade::RecentThreadPrevious"),
    ("thread.jump.1", "ade::JumpThread1"),
    ("thread.jump.2", "ade::JumpThread2"),
    ("thread.jump.3", "ade::JumpThread3"),
    ("thread.jump.4", "ade::JumpThread4"),
    ("thread.jump.5", "ade::JumpThread5"),
    ("thread.jump.6", "ade::JumpThread6"),
    ("thread.jump.7", "ade::JumpThread7"),
    ("thread.jump.8", "ade::JumpThread8"),
    ("thread.jump.9", "ade::JumpThread9"),
    ("thread.next", "ade::NextThread"),
    ("thread.previous", "ade::PreviousThread"),
    ("chat.citeSelection", "ade::CiteSelection"),
    ("editor.openFavorite", "ade::OpenFavoriteEditor"),
];

/// T3 Code's context keys (`docs/user/keybindings.md`), in its order, then ADE's own, then the literals: the names a
/// condition may use.
pub const WHEN_VARIABLES: [&str; 23] = [
    "terminalFocus",
    "terminalOpen",
    "previewFocus",
    "previewOpen",
    "rightPanelOpen",
    "modelPickerOpen",
    "usagePageOpen",
    "composerFocus",
    "draftThreadRoute",
    "turnRunning",
    "composerEmpty",
    "editableFocus",
    "isMac",
    "isWeb",
    "isDesktop",
    "threadFocus",
    "editorFocus",
    "browserFocus",
    "diffFocus",
    "menuOpen",
    "multipleThreads",
    "true",
    "false",
];
