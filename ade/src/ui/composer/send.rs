//! What a key in the composer sends, after T3 Code at 3f4e5a2: `settings.ts` (`sendShortcut`, `followUpBehavior`),
//! `composerSubmission.ts`, `composerShortcuts.ts` and the composer's rows of `packages/shared/src/keybindings.ts`. Copyright
//! (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::sync::LazyLock;

use ade_host::ipc::SessionAction;
use gpui_kit::Keystroke;
use onig::Regex;

use super::tokens::regex;
use crate::prefs::{FollowUp, SendShortcut};

const MAC: bool = cfg!(target_os = "macos");

/// Whether Enter alone writes a new line, so sending takes the modifier.
pub fn requires_modifier(shortcut: SendShortcut, prompt: &str) -> bool {
    shortcut == SendShortcut::ModEnter || (shortcut == SendShortcut::ModEnterMultiline && prompt.contains('\n'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// The prompt goes, or follows up on the running turn in the configured way.
    Send,
    /// The other follow-up: queue instead of steer, or the reverse.
    Alternate,
    /// Sent from a new session, which stays in the background while another draft opens.
    Background,
    /// Sent, then a new session opens.
    New,
    /// Sent, then the next session of the list opens.
    Next,
    /// The oldest queued message goes now.
    SteerQueued,
    /// The draft and everything that waits go into the running turn at once, the CLI's Ctrl+Enter.
    Now,
    Newline,
    /// Nothing, for a held sending chord.
    Swallow,
}

#[derive(Clone, Copy, Debug)]
pub struct EnterState<'a> {
    pub shortcut: SendShortcut,
    pub prompt: &'a str,
    /// A turn is running.
    pub working: bool,
    /// The session has no history yet: T3 Code's draft thread.
    pub pristine: bool,
    /// Messages waiting in the window's queue.
    pub queued: usize,
    /// A served session's turn runs and asks nothing: messages can be sent into it at once.
    pub live: bool,
}

/// What Enter does with these modifiers. None is not the composer's key: the field does what it does.
pub fn enter(key: &Keystroke, repeated: bool, state: &EnterState) -> Option<Enter> {
    let held = &key.modifiers;
    if held.control && !held.platform && !held.alt && !held.shift && key.key == "j" {
        return Some(Enter::Newline);
    }
    if key.key != "enter" {
        return None;
    }
    let intent = pressed(key, state, MAC)?;
    Some(if repeated && intent != Enter::Newline { Enter::Swallow } else { intent })
}

fn pressed(key: &Keystroke, state: &EnterState, mac: bool) -> Option<Enter> {
    let held = &key.modifiers;
    let chord = if mac { held.platform } else { held.control };
    // On macOS ctrl is a key of its own: thread.steerQueuedMessage. With nothing queued it sends as mod does.
    let mac_ctrl = mac && held.control && !held.platform;
    let empty = state.prompt.trim().is_empty();
    let needs = requires_modifier(state.shortcut, state.prompt);
    if !chord && !mac_ctrl {
        return match (held.alt, held.shift) {
            (true, true) => None,
            (true, false) if state.working => Some(Enter::Alternate),
            (true, false) | (false, true) => Some(Enter::Newline),
            (false, false) => Some(if needs { Enter::Newline } else { Enter::Send }),
        };
    }
    if !held.alt && !held.shift {
        if mac_ctrl && state.live {
            return Some(Enter::Now);
        }
        // Off macOS ctrl+Enter is the composer's own chord, so it sends the queued message only from an empty composer.
        if state.queued > 0 && (mac_ctrl || (!mac && empty)) {
            return Some(Enter::SteerQueued);
        }
    }
    if held.alt {
        return (!held.shift).then_some(if state.pristine { Enter::Background } else { Enter::New });
    }
    let other = if state.pristine {
        Enter::Background
    } else if state.working {
        Enter::Alternate
    } else {
        Enter::Next
    };
    if held.shift {
        // mod+shift+Enter: thread.steerQueuedMessage, and the home of the other actions when mod+Enter itself sends.
        if state.queued > 0 && (!needs || empty) {
            return Some(Enter::SteerQueued);
        }
        return needs.then_some(other);
    }
    Some(if needs { Enter::Send } else { other })
}

/// Whose queue or turn takes a follow-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Server,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub action: FollowUp,
    pub place: Place,
    pub notice: Option<&'static str>,
}

/// How a message sent during a turn follows up. A served session steers and queues on its server. Every other adapter has
/// no way into a running turn, so the message waits in the window's queue; so does one with attachments.
pub fn follow_up(setting: FollowUp, alternate: bool, served: bool, files: usize) -> Plan {
    let action = match (setting, alternate) {
        (FollowUp::Steer, false) | (FollowUp::Queue, true) => FollowUp::Steer,
        _ => FollowUp::Queue,
    };
    if served && files == 0 {
        return Plan { action, place: Place::Server, notice: None };
    }
    let notice = match action {
        FollowUp::Queue => None,
        FollowUp::Steer if served => Some("Attachments cannot join a running turn. The message was queued."),
        FollowUp::Steer => Some("This agent cannot be steered during a turn. The message was queued."),
    };
    Plan { action: FollowUp::Queue, place: Place::Window, notice }
}

const ALREADY_WAITING: &str = "A message is already waiting. Queue this one to keep them in order.";
/// An older Agent CLI has no `send_now`.
pub const UNKNOWN_CONTROL: &str = "Unknown session control. Reconnect with a compatible Agent version.";

/// Where a message goes that the session's server refused before anything read it: the server's queue behind a message that
/// waits there, or the window's queue when the turn ended while the message was on its way or a command runs instead of
/// one. None for every other error: the message may have arrived, so it is never sent again by itself.
pub fn after_refusal(reason: &str, action: SessionAction) -> Option<Place> {
    match reason {
        "The turn already ended. Send the message as a new prompt." | "A command is running, not a turn. Send the message when it ends." => Some(Place::Window),
        ALREADY_WAITING if matches!(action, SessionAction::Steer | SessionAction::FollowUp) => Some(Place::Server),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    Unavailable,
    Retry,
    Update,
    Stop,
    Resume,
    Run,
    Steer,
    Queue,
    Send,
}

impl Primary {
    pub fn label(self) -> &'static str {
        match self {
            // The reason the project gives is shown instead.
            Primary::Unavailable => "",
            Primary::Retry => "Retry connecting to Agent CLI",
            Primary::Update => "Update queued message",
            Primary::Stop => "Stop",
            Primary::Resume => "Resume thread",
            Primary::Run => "Run command",
            Primary::Steer => "Steer message",
            Primary::Queue => "Queue message",
            Primary::Send => "Send message",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PrimaryState {
    /// The project cannot take a prompt yet: it is being cloned.
    pub cloning: bool,
    pub missing_agent: bool,
    /// The draft is a command (`/name`).
    pub command: bool,
    pub served: bool,
    /// There is text or a file to send.
    pub content: bool,
    pub files: usize,
    /// A queued message is open in the composer.
    pub editing: bool,
    /// A turn runs, or a message is on its way.
    pub working: bool,
    /// The queue is held and something waits in it.
    pub held: bool,
    pub follow_up: FollowUp,
}

/// What the round button of the composer does, after T3 Code's `ComposerPrimaryActions.tsx`: Stop for an empty composer
/// during a turn, Resume for one whose queue is held, and for a message the way it would go now.
pub fn primary(state: PrimaryState) -> Primary {
    match state {
        _ if state.cloning => Primary::Unavailable,
        // A command of the window needs no agent.
        _ if state.missing_agent && !state.command => Primary::Retry,
        _ if state.editing => Primary::Update,
        _ if !state.content && state.working => Primary::Stop,
        _ if !state.content && state.held => Primary::Resume,
        _ if !state.content => Primary::Send,
        _ if state.served && state.command && state.files == 0 => Primary::Run,
        _ if state.working => {
            let plan = follow_up(state.follow_up, false, state.served, state.files);
            if plan.place == Place::Server && plan.action == FollowUp::Steer { Primary::Steer } else { Primary::Queue }
        }
        _ => Primary::Send,
    }
}

/// Whether a send was refused because a file that went with the message is gone: the host's `validate_attachments` ("An
/// attachment is missing or outside Agent storage…") and a private draft's uploads ("…is no longer…").
pub fn is_lost_attachment(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("attachment") && ["missing", "no longer", "not found", "outside"].iter().any(|reason| error.contains(reason))
}

/// thread.editQueuedMessage: alt+Up opens the last queued message in the composer.
pub fn is_edit_queued_key(key: &Keystroke) -> bool {
    let held = &key.modifiers;
    key.key == "up" && held.alt && !held.shift && !held.platform && !held.control
}

/// composer.stash: mod+S and the CLI's Ctrl+S.
pub fn is_stash_key(key: &Keystroke) -> bool {
    let held = &key.modifiers;
    let chord = if MAC { held.platform != held.control } else { held.control && !held.platform };
    key.key == "s" && chord && !held.alt && !held.shift
}

static COMMAND: LazyLock<Regex> = LazyLock::new(|| regex(r"\A/[^\s/]+(?:\s|\z)"));

/// Mirrors `is_command_name` of the CLI. A slash inside the first word is a path.
pub fn is_command(text: &str) -> bool {
    COMMAND.find(text).is_some()
}

/// Whether the draft can go into a running turn: words, with no file and no command among them.
pub fn is_text(text: &str, files: usize) -> bool {
    files == 0 && !text.trim().is_empty() && !is_command(text) && !text.trim_start().starts_with('!')
}

/// The command with its own name in the place of an alias. The composer decides by a command's name: a fresh start waits
/// for /clear, /git has a panel of its own. Keep in sync with the "Alias of" rows of BUILTIN_COMMANDS in
/// cli/src/tui/commands.rs.
pub fn canonical_command(text: &str) -> String {
    let Some(name) = text.strip_prefix('/').and_then(|rest| rest.split(char::is_whitespace).next()) else { return text.into() };
    let own = match name {
        "new" => "clear",
        "rename" => "rename-title",
        "branch" => "clone",
        "add-dir" => "workspace add",
        "approvals" => "permissions",
        "cost" => "usage",
        "diff" => "git",
        "ps" => "tasks",
        _ => return text.into(),
    };
    format!("/{own}{}", &text[1 + name.len()..])
}

/// Whether a pick gives the agent every permission, so it is asked about first.
pub fn requires_confirmation(category: &str, value: &str) -> bool {
    category == "mode" && ["full-access", "bypasspermissions", "full access", "full", "yolo"].contains(&value.trim().to_lowercase().as_str())
}

/// Commands of the window do not depend on the session's worker. Without a policy of the server's a slash command stays in
/// the window's queue until the running turn ends.
pub fn waits_for_turn<'a>(text: &str, commands: impl IntoIterator<Item = (&'a str, Option<bool>)>) -> bool {
    if matches!(text.trim(), "/voice" | "/detach") {
        return false;
    }
    let name = text.strip_prefix('/').unwrap_or(text).split(char::is_whitespace).next().unwrap_or_default();
    commands.into_iter().find(|(command, _)| *command == name).and_then(|(_, waits)| waits).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: EnterState = EnterState { shortcut: SendShortcut::Enter, prompt: "hi", working: false, pristine: false, queued: 0, live: false };

    fn on(mac: bool, key: &str, state: EnterState) -> Option<Enter> {
        pressed(&Keystroke::parse_with_os(key, gpui_kit::OperatingSystem::Mac).unwrap(), &state, mac)
    }

    #[test]
    fn enter_sends_and_with_shift_or_option_writes_a_line() {
        for mac in [true, false] {
            assert_eq!(on(mac, "enter", IDLE), Some(Enter::Send));
            assert_eq!(on(mac, "shift-enter", IDLE), Some(Enter::Newline));
            assert_eq!(on(mac, "alt-enter", IDLE), Some(Enter::Newline));
            assert_eq!(on(mac, "alt-enter", EnterState { working: true, ..IDLE }), Some(Enter::Alternate));
            assert_eq!(on(mac, "alt-shift-enter", IDLE), None);
        }
    }

    #[test]
    fn with_the_modifier_setting_enter_alone_is_a_line() {
        let with = |shortcut, prompt| EnterState { shortcut, prompt, ..IDLE };
        assert_eq!(on(true, "enter", with(SendShortcut::ModEnter, "hi")), Some(Enter::Newline));
        assert_eq!(on(true, "cmd-enter", with(SendShortcut::ModEnter, "hi")), Some(Enter::Send));
        assert_eq!(on(false, "ctrl-enter", with(SendShortcut::ModEnter, "hi")), Some(Enter::Send));
        assert_eq!(on(true, "enter", with(SendShortcut::ModEnterMultiline, "one line")), Some(Enter::Send));
        assert_eq!(on(true, "enter", with(SendShortcut::ModEnterMultiline, "two\nlines")), Some(Enter::Newline));
        assert_eq!(on(true, "cmd-shift-enter", with(SendShortcut::ModEnter, "hi")), Some(Enter::Next));
    }

    #[test]
    fn the_modifier_goes_on_to_another_session_or_uses_the_other_follow_up() {
        assert_eq!(on(true, "cmd-enter", IDLE), Some(Enter::Next));
        assert_eq!(on(true, "cmd-enter", EnterState { working: true, ..IDLE }), Some(Enter::Alternate));
        assert_eq!(on(true, "cmd-enter", EnterState { pristine: true, ..IDLE }), Some(Enter::Background));
        assert_eq!(on(true, "cmd-alt-enter", IDLE), Some(Enter::New));
        assert_eq!(on(true, "cmd-alt-enter", EnterState { pristine: true, ..IDLE }), Some(Enter::Background));
        assert_eq!(on(true, "cmd-alt-shift-enter", IDLE), None);
        assert_eq!(on(true, "cmd-shift-enter", IDLE), None);
    }

    #[test]
    fn a_queued_message_goes_by_its_own_chord() {
        let queued = EnterState { queued: 2, ..IDLE };
        assert_eq!(on(true, "ctrl-enter", queued), Some(Enter::SteerQueued));
        assert_eq!(on(true, "cmd-shift-enter", queued), Some(Enter::SteerQueued));
        assert_eq!(on(true, "ctrl-enter", EnterState { live: true, ..queued }), Some(Enter::Now));
        assert_eq!(on(true, "ctrl-enter", IDLE), Some(Enter::Next));
        assert_eq!(on(false, "ctrl-enter", queued), Some(Enter::Next));
        assert_eq!(on(false, "ctrl-enter", EnterState { prompt: " ", ..queued }), Some(Enter::SteerQueued));
    }

    #[test]
    fn a_held_chord_sends_once() {
        let key = |name: &str| Keystroke::parse_with_os(name, gpui_kit::OperatingSystem::Mac).unwrap();
        assert_eq!(enter(&key("enter"), true, &IDLE), Some(Enter::Swallow));
        assert_eq!(enter(&key("shift-enter"), true, &IDLE), Some(Enter::Newline));
        assert_eq!(enter(&key("ctrl-j"), false, &IDLE), Some(Enter::Newline));
        assert_eq!(enter(&key("j"), false, &IDLE), None);
    }

    #[test]
    fn a_follow_up_goes_to_the_server_or_waits_in_the_window() {
        let plan = |setting, alternate, served, files| {
            let plan = follow_up(setting, alternate, served, files);
            (plan.action, plan.place, plan.notice.is_some())
        };
        assert_eq!(plan(FollowUp::Steer, false, true, 0), (FollowUp::Steer, Place::Server, false));
        assert_eq!(plan(FollowUp::Steer, true, true, 0), (FollowUp::Queue, Place::Server, false));
        assert_eq!(plan(FollowUp::Queue, true, true, 0), (FollowUp::Steer, Place::Server, false));
        assert_eq!(plan(FollowUp::Queue, false, false, 0), (FollowUp::Queue, Place::Window, false));
        assert_eq!(plan(FollowUp::Steer, false, false, 0), (FollowUp::Queue, Place::Window, true));
        assert_eq!(plan(FollowUp::Steer, false, true, 1), (FollowUp::Queue, Place::Window, true));
    }

    #[test]
    fn only_a_refusal_before_anything_read_it_sends_a_message_elsewhere() {
        assert_eq!(after_refusal("The turn already ended. Send the message as a new prompt.", SessionAction::Queue), Some(Place::Window));
        assert_eq!(after_refusal(ALREADY_WAITING, SessionAction::Steer), Some(Place::Server));
        assert_eq!(after_refusal(ALREADY_WAITING, SessionAction::Queue), None);
        assert_eq!(after_refusal("Connection lost.", SessionAction::Steer), None);
    }

    #[test]
    fn the_round_button_says_what_it_does() {
        let state =
            PrimaryState { cloning: false, missing_agent: false, command: false, served: true, content: true, files: 0, editing: false, working: false, held: false, follow_up: FollowUp::Steer };
        for (state, expected) in [
            (state, Primary::Send),
            (PrimaryState { cloning: true, ..state }, Primary::Unavailable),
            (PrimaryState { missing_agent: true, ..state }, Primary::Retry),
            (PrimaryState { missing_agent: true, command: true, ..state }, Primary::Run),
            (PrimaryState { editing: true, working: true, ..state }, Primary::Update),
            (PrimaryState { content: false, working: true, held: true, ..state }, Primary::Stop),
            (PrimaryState { content: false, held: true, ..state }, Primary::Resume),
            (PrimaryState { content: false, ..state }, Primary::Send),
            (PrimaryState { working: true, ..state }, Primary::Steer),
            (PrimaryState { working: true, files: 1, ..state }, Primary::Queue),
            (PrimaryState { working: true, served: false, ..state }, Primary::Queue),
            (PrimaryState { command: true, served: false, ..state }, Primary::Send),
        ] {
            assert_eq!(primary(state), expected, "{state:?}");
        }
    }

    #[test]
    fn commands_go_by_their_own_names_and_wait_by_the_servers_policy() {
        assert!(is_command("/clear") && is_command("/skill:review now"));
        assert!(!is_command("/usr/bin") && !is_command("/ x") && !is_command("say /clear"));
        assert_eq!(canonical_command("/new"), "/clear");
        assert_eq!(canonical_command("/add-dir ../x"), "/workspace add ../x");
        assert_eq!(canonical_command("/newest"), "/newest");
        let commands = [("history", Some(false)), ("clear", None)];
        assert!(!waits_for_turn("/history", commands));
        assert!(waits_for_turn("/clear", commands) && waits_for_turn("/other x", commands));
        assert!(!waits_for_turn("/voice", commands));
        assert!(requires_confirmation("mode", " Full-Access ") && !requires_confirmation("model", "full"));
    }

    #[test]
    fn a_lost_file_is_told_from_other_errors() {
        assert!(is_lost_attachment("An attachment is missing or outside Agent storage."));
        assert!(!is_lost_attachment("The attachment is too large.") && !is_lost_attachment("The session is missing."));
    }
}
