//! Moving a thread to another of the user's computers, as the window drives it over the session's own `/move`
//! (`window_move` in cli/src/tui/controls/sessions.rs, ADR 0006). Every move is the CLI's, after a question the CLI
//! asks and the owner answers. The flow here only says which command goes out next; whoever holds it sends that and
//! hands the answer back.

use ade_core::event::{MoveDestination, ThreadTransfer};
use ade_host::ipc::{HandoffOptions, SessionReply};

pub const PATH_PROBLEM: &str = "Select an absolute project path without credentials or parent components.";
pub const NOTHING_CHANGED: &str = "Nothing changed. The thread stays here.";
/// `movePending` of a receipt the session cannot read (`move_thread::public_state`), not a computer.
const UNREADABLE: &str = "unavailable";
const NO_CONFIRMATION: &str = "The session answered without a confirmation, so nothing was moved. Try again.";
/// What `/move` takes besides a computer.
const NOT_COMPUTERS: [&str; 5] = ["local", "auto", "confirm", "cancel", "normal"];

/// A button of the session's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub command: String,
}

/// The session's answer to a `/move` command.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub choices: Vec<Choice>,
    pub session: Option<String>,
    pub cwd: Option<String>,
    pub host: Option<String>,
    pub moved: bool,
    pub project: Option<String>,
    pub scratch: bool,
    pub max_mode: Option<String>,
    pub detached: bool,
    pub branches: Vec<String>,
}

impl From<SessionReply> for Reply {
    fn from(reply: SessionReply) -> Reply {
        Reply {
            text: reply.text,
            choices: reply.choices.into_iter().map(|choice| Choice { label: choice.label, command: choice.command }).collect(),
            session: reply.session,
            cwd: reply.cwd,
            host: reply.host,
            moved: reply.moved == Some(true),
            project: reply.project,
            scratch: reply.scratch == Some(true),
            max_mode: reply.max_mode,
            detached: reply.detached == Some(true),
            branches: reply.branches.unwrap_or_default(),
        }
    }
}

fn is_computer(name: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    !name.is_empty() && name.bytes().all(plain) && !name.starts_with('-') && !NOT_COMPUTERS.contains(&name)
}

/// The computers the session offers, from its `/move <name>` choices, in its order and once each.
pub fn move_targets(reply: &Reply) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for choice in &reply.choices {
        if let Some(name) = choice.command.strip_prefix("/move ").filter(|name| is_computer(name) && !names.iter().any(|known| known == name)) {
            names.push(name.into());
        }
    }
    names
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub accept: Choice,
    pub cancel: Choice,
}

/// The session's question with its own confirm and cancel commands for one ticket, None for any other answer.
pub fn confirmation_of(reply: &Reply) -> Option<Question> {
    let [one, two] = &reply.choices[..] else { return None };
    let ticket = |choice: &Choice, verb: &str| {
        let ticket = choice.command.strip_prefix("/move ")?.strip_prefix(verb)?.strip_prefix(' ')?;
        (!ticket.is_empty() && ticket.bytes().all(|byte| byte.is_ascii_alphanumeric())).then(|| ticket.to_string())
    };
    let pair = |accept: &Choice, cancel: &Choice| (ticket(accept, "confirm")? == ticket(cancel, "cancel")?).then(|| (accept.clone(), cancel.clone()));
    let (accept, cancel) = pair(one, two).or_else(|| pair(two, one))?;
    (!reply.text.is_empty()).then(|| Question { text: reply.text.clone(), accept, cancel })
}

/// Where a finished move left the thread, None when the answer is not a finished move.
pub fn destination_of(reply: &Reply) -> Option<MoveDestination> {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let (host, session, cwd) = (filled(&reply.host)?, filled(&reply.session)?, filled(&reply.cwd)?);
    reply.moved.then(|| MoveDestination {
        host,
        session,
        cwd,
        project: reply.project.clone().unwrap_or_default(),
        scratch: reply.scratch,
        max_mode: filled(&reply.max_mode),
        detached: reply.detached.then_some(true),
        branches: (!reply.branches.is_empty()).then(|| reply.branches.clone()),
    })
}

/// Whether `path` can name a project folder on the other computer. The CLI checks it again there.
pub fn is_project_path(path: &str) -> bool {
    let value = path.trim_matches(' ');
    let bytes = value.as_bytes();
    let drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    (value.starts_with('/') || drive)
        && !value.starts_with("//")
        && !path.contains(|char: char| char.is_ascii_control())
        && !value.contains("://")
        && !value.split(['/', '\\']).any(|part| part == "." || part == "..")
}

/// A permission mode as the mode picker names it.
pub fn mode_label(mode: &str) -> &str {
    match mode {
        "plan" => "Plan",
        "ask" => "Ask",
        "accept-edits" => "Accept edits",
        "auto" => "Auto",
        "full-access" => "Full access",
        other => other,
    }
}

pub const TITLE: &str = "Continue on another machine";

/// What moving takes along.
pub fn description(scratch: bool) -> &'static str {
    if scratch {
        "The thread moves with its conversation and its No project folder. This copy becomes read-only."
    } else {
        "The thread moves with its conversation and its code, including commits you have not pushed and uncommitted changes. This copy becomes read-only."
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferState {
    Moved(MoveDestination),
    Pending(String),
    Unreadable,
    Limited(String),
}

/// What a thread's transfer receipt means for this copy, None for an ordinary thread.
pub fn transfer_state(transfer: Option<&ThreadTransfer>) -> Option<TransferState> {
    let transfer = transfer?;
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    if let Some(moved) = &transfer.moved {
        return Some(TransferState::Moved(moved.clone()));
    }
    match filled(&transfer.move_pending) {
        Some(host) if host == UNREADABLE => Some(TransferState::Unreadable),
        Some(host) => Some(TransferState::Pending(host)),
        None => filled(&transfer.max_mode).map(TransferState::Limited),
    }
}

/// Why the composer is closed while the thread has moved or is moving away, None while it is open.
pub fn send_block(transfer: Option<&ThreadTransfer>) -> Option<String> {
    match transfer_state(transfer)? {
        TransferState::Moved(destination) => Some(format!("Continues on {}", destination.host)),
        TransferState::Pending(host) => Some(format!("Moving to {host}")),
        TransferState::Unreadable => Some("Transfer state unreadable".into()),
        TransferState::Limited(_) => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// This window does not control the session.
    Owner,
    /// The session server does not offer `thread_handoff`.
    Update,
    Listing,
    Pick(Offer),
    /// `/move <host>` or `/move normal` is out; the session's question comes next.
    Asking {
        host: String,
        normal: bool,
    },
    Confirm {
        host: String,
        normal: bool,
        question: Question,
    },
    Moving {
        host: String,
        normal: bool,
    },
    Moved {
        text: String,
        destination: MoveDestination,
    },
    Missing {
        host: String,
        text: String,
        problem: bool,
    },
    Pending {
        host: String,
        text: String,
    },
    Failed {
        host: Option<String>,
        text: String,
    },
    /// An answer with only words: a move that did not complete, or a thread made normal.
    Done(String),
    Continues(MoveDestination),
    Unreadable,
    Limited(String),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub text: String,
    pub targets: Vec<String>,
    pub chosen: Option<String>,
}

/// Where the flow shows: the dialog closes after Cancel, the banner goes back to the thread's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Dialog,
    Banner,
}

#[derive(Clone, Debug)]
pub struct Props {
    /// A No project thread: its folder moves.
    pub scratch: bool,
    /// The session server accepted `thread_handoff` and `session_controls` from this window.
    pub capable: bool,
    /// This window controls the session; a read-only view of it cannot move it.
    pub owner: bool,
    pub transfer: Option<ThreadTransfer>,
    pub surface: Surface,
}

/// Where the dialog or the banner starts: the thread's transfer state first, then whether this window may move it.
pub fn initial_step(props: &Props) -> Step {
    match transfer_state(props.transfer.as_ref()) {
        Some(TransferState::Moved(destination)) => Step::Continues(destination),
        Some(TransferState::Unreadable) => Step::Unreadable,
        Some(TransferState::Pending(host)) => Step::Pending { host, text: String::new() },
        Some(TransferState::Limited(mode)) => Step::Limited(mode),
        None if !props.owner => Step::Owner,
        None if !props.capable => Step::Update,
        None => Step::Listing,
    }
}

/// A command for the session. It always carries its options, even empty ones: they route it to `window_move` in the CLI,
/// so a server without `thread_handoff` refuses instead of falling back to the older "Transfer a copy".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    pub text: String,
    pub options: Options,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub scratch: bool,
    pub project: Option<String>,
    pub add_project: bool,
}

impl From<Options> for HandoffOptions {
    fn from(options: Options) -> HandoffOptions {
        HandoffOptions { scratch: options.scratch.then_some(true), project: options.project, add_project: options.add_project.then_some(true) }
    }
}

/// What the command that is out was sent for.
#[derive(Clone, Debug)]
enum Out {
    List,
    Ask {
        host: String,
        normal: bool,
    },
    Finish {
        host: String,
        normal: bool,
    },
    /// Gives a ticket back, and then shows this, or stays as it is.
    Release(Option<Step>),
}

/// The move as a sequence of commands. One is out at a time; a press while one is out does nothing. Nothing is confirmed
/// without the owner, and no step widens access by itself.
#[derive(Debug)]
pub struct Flow {
    props: Props,
    home: Step,
    step: Step,
    list: Option<Offer>,
    /// Where Try again returns after a refusal of `/move normal` or of a check, which changes nothing.
    unchanged: Option<Step>,
    out: Option<Out>,
    /// The dialog closed: a question still on its way is cancelled, and nothing else goes out.
    gone: bool,
}

impl Flow {
    pub fn new(props: Props) -> Flow {
        let home = initial_step(&props);
        Flow { props, step: home.clone(), home, list: None, unchanged: None, out: None, gone: false }
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    fn call(&mut self, text: String, options: Options, during: Option<Step>, out: Out) -> Option<Command> {
        if self.out.is_some() || self.gone || !self.props.owner || !self.props.capable {
            return None;
        }
        self.out = Some(out);
        self.step = during.unwrap_or(self.step.clone());
        Some(Command { text, options })
    }

    fn ask(&mut self, host: String, options: Options, normal: bool) -> Option<Command> {
        let text = if normal { "/move normal".into() } else { format!("/move {host}") };
        self.call(text, options, Some(Step::Asking { host: host.clone(), normal }), Out::Ask { host, normal })
    }

    fn release(&mut self, command: String, then: Option<Step>) -> Option<Command> {
        self.out = Some(Out::Release(then));
        Some(Command { text: command, ..Command::default() })
    }

    fn before(&self) -> Step {
        self.unchanged.clone().unwrap_or_else(|| self.home.clone())
    }

    /// The session answered the command that is out, or refused it; what goes out next, if anything.
    pub fn answer(&mut self, answer: Result<Reply, String>) -> Option<Command> {
        let next = match (self.out.take()?, answer) {
            // A ticket that expired has nothing left to cancel, so its refusal changes nothing.
            (Out::Release(then), _) => {
                self.step = then.unwrap_or(self.step.clone());
                return None;
            }
            (Out::List, Ok(reply)) => {
                let targets = move_targets(&reply);
                let offer = Offer { text: reply.text, chosen: targets.first().cloned(), targets };
                self.list = Some(offer.clone());
                Step::Pick(offer)
            }
            (Out::List, Err(text)) => Step::Failed { host: None, text },
            (Out::Ask { host, normal }, Ok(reply)) => match confirmation_of(&reply) {
                Some(question) => Step::Confirm { host, normal, question },
                None => Step::Failed { host: Some(host), text: NO_CONFIRMATION.into() },
            },
            (Out::Finish { host, normal }, Ok(reply)) => match (destination_of(&reply), confirmation_of(&reply)) {
                (Some(destination), _) => Step::Moved { text: reply.text, destination },
                (None, Some(question)) => Step::Confirm { host, normal, question },
                (None, None) => Step::Done(reply.text),
            },
            (Out::Ask { host, .. } | Out::Finish { host, .. }, Err(text)) => failure(host, text),
        };
        if let Step::Confirm { question, .. } = &next
            && self.gone
        {
            return self.release(question.cancel.command.clone(), Some(Step::Closed));
        }
        self.step = next;
        None
    }

    /// Asks the session for its computers, once, from `Listing`.
    pub fn start(&mut self) -> Option<Command> {
        if self.step != Step::Listing {
            return None;
        }
        self.unchanged = None;
        self.call("/move".into(), Options::default(), None, Out::List)
    }

    pub fn choose(&mut self, host: &str) {
        if let Step::Pick(offer) = &mut self.step
            && self.out.is_none()
            && offer.targets.iter().any(|target| target == host)
        {
            offer.chosen = Some(host.into());
            self.list = Some(offer.clone());
        }
    }

    /// Asks to move to the chosen computer; the session answers with its question.
    pub fn go(&mut self) -> Option<Command> {
        let Step::Pick(Offer { chosen: Some(host), .. }) = self.step.clone() else { return None };
        self.unchanged = None;
        self.ask(host, Options { scratch: self.props.scratch, ..Options::default() }, false)
    }

    /// Sends the session's own confirm command.
    pub fn accept(&mut self) -> Option<Command> {
        let Step::Confirm { host, normal, question } = self.step.clone() else { return None };
        self.call(question.accept.command, Options::default(), Some(Step::Moving { host: host.clone(), normal }), Out::Finish { host, normal })
    }

    /// Sends the session's own cancel command.
    pub fn decline(&mut self) -> Option<Command> {
        let Step::Confirm { question, .. } = &self.step else { return None };
        let command = question.cancel.command.clone();
        if self.out.is_some() {
            return None;
        }
        let then = if self.props.surface == Surface::Dialog { Step::Closed } else { self.before() };
        self.release(command, Some(then))
    }

    /// Whether the dialog may close now: not while the thread moves. At the question the session's cancel command goes
    /// out, and a question still on its way is cancelled when it arrives.
    pub fn dismiss(&mut self) -> (bool, Option<Command>) {
        if matches!(self.step, Step::Moving { .. }) {
            return (false, None);
        }
        let first = !std::mem::replace(&mut self.gone, true);
        let cancel = match &self.step {
            Step::Confirm { question, .. } if first && self.out.is_none() => question.cancel.command.clone(),
            _ => return (true, None),
        };
        (true, self.release(cancel, None))
    }

    fn at_project(&mut self, path: &str, add_project: bool) -> Option<Command> {
        let Step::Missing { host, problem, .. } = &mut self.step else { return None };
        if self.out.is_some() {
            return None;
        }
        if !is_project_path(path) {
            *problem = true;
            return None;
        }
        let host = host.clone();
        self.ask(host, Options { add_project, project: Some(path.trim_matches(' ').into()), scratch: false }, false)
    }

    pub fn add_project(&mut self, path: &str) -> Option<Command> {
        self.at_project(path, true)
    }

    pub fn use_checkout(&mut self, path: &str) -> Option<Command> {
        self.at_project(path, false)
    }

    /// Asks the destination for the receipt of a pending transfer; nothing is sent again.
    pub fn check(&mut self) -> Option<Command> {
        let Step::Pending { host, .. } = self.step.clone() else { return None };
        if self.out.is_some() {
            return None;
        }
        self.unchanged = Some(self.step.clone());
        self.call(format!("/move {host}"), Options::default(), Some(Step::Moving { host: host.clone(), normal: false }), Out::Finish { host, normal: false })
    }

    pub fn retry(&mut self) -> Option<Command> {
        let failed = matches!(self.step, Step::Failed { .. });
        if !failed && !matches!(self.step, Step::Done(_)) || self.out.is_some() || self.gone {
            return None;
        }
        // A refused check or `/move normal` left the thread as it was; the banner only ever shows that state.
        if self.props.surface == Surface::Banner || failed && self.unchanged.is_some() {
            self.step = self.before();
            return None;
        }
        // Otherwise the dialog starts the move over: nothing moved, or the thread can move now.
        self.list = None;
        self.step = Step::Listing;
        self.start()
    }

    /// Asks to lift a limited thread's ceiling; the session asks first.
    pub fn normal(&mut self) -> Option<Command> {
        if !matches!(self.step, Step::Limited(_)) || self.out.is_some() {
            return None;
        }
        self.unchanged = Some(self.step.clone());
        self.ask("normal".into(), Options::default(), true)
    }

    pub fn back(&mut self) -> Option<Command> {
        if self.out.is_some() {
            return None;
        }
        let then = self.list.clone().map_or_else(|| self.before(), Step::Pick);
        match self.step.clone() {
            Step::Confirm { question, .. } => self.release(question.cancel.command, Some(then)),
            Step::Missing { .. } => {
                self.step = then;
                None
            }
            _ => None,
        }
    }
}

/// What a refusal means: a project missing there, a receipt not yet confirmed, or nothing changed.
fn failure(host: String, text: String) -> Step {
    if text.starts_with(&format!("Project missing on {host}.")) {
        return Step::Missing { host, text, problem: false };
    }
    // `PENDING` of cli/src/move_thread/handoff.rs. The receipt may wait on another computer than the one asked; it is
    // checked there.
    let waits = text.strip_prefix("Transfer pending on ").and_then(|rest| rest.split_whitespace().next()?.strip_suffix('.'));
    match waits.filter(|name| is_computer(name)).map(String::from) {
        Some(host) => Step::Pending { host, text },
        None => Step::Failed { host: Some(host), text },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const QUESTION: &str = "Move the conversation and the Git checkout and uncommitted changes on studio? This copy will remain here as read-only.";
    const MISSING: &str = "Project missing on studio. Choose Add project and move, or select an existing checkout.";
    const PENDING: &str = "Transfer pending on studio. Reconnect and use /move studio to check the receipt before continuing. Nothing will be sent again.";
    const REFUSAL: &str = "Only an unrestricted window in this trusted project can make the thread normal.";
    const BUSY: &str = "The session is busy. Wait for the turn to finish, steer it or queue your message.";
    const LOST: &str = "The transfer did not complete. You can continue here or start a new move.";

    fn choice(label: &str, command: impl Into<String>) -> Choice {
        Choice { label: label.into(), command: command.into() }
    }

    fn says(text: &str) -> Reply {
        Reply { text: text.into(), ..Reply::default() }
    }

    fn list() -> Reply {
        Reply { choices: vec![choice("studio", "/move studio"), choice("mini", "/move mini")], ..says("Choose the destination computer.") }
    }

    fn ask_as(label: &str, ticket: usize) -> Reply {
        Reply { choices: vec![choice(label, format!("/move confirm {ticket}")), choice("Cancel", format!("/move cancel {ticket}"))], ..says(QUESTION) }
    }

    fn ask() -> Reply {
        ask_as("Move thread", 7)
    }

    fn moved() -> Reply {
        Reply {
            moved: true,
            session: Some("a1b2c3d4".into()),
            cwd: Some("/Users/me/.agents/app/worktrees/agent/a1b2c3d4".into()),
            host: Some("studio".into()),
            project: Some("/Users/me/agent".into()),
            ..says("Moved the conversation to studio. This copy is now read-only.")
        }
    }

    fn props() -> Props {
        Props { scratch: false, capable: true, owner: true, transfer: None, surface: Surface::Dialog }
    }

    fn with(transfer: ThreadTransfer) -> Props {
        Props { transfer: Some(transfer), ..props() }
    }

    fn pending(host: &str) -> ThreadTransfer {
        ThreadTransfer { move_pending: Some(host.into()), ..ThreadTransfer::default() }
    }

    fn limited(mode: &str) -> ThreadTransfer {
        ThreadTransfer { max_mode: Some(mode.into()), ..ThreadTransfer::default() }
    }

    type Answer = Box<dyn Fn(&Options, usize) -> Result<Reply, String>>;

    /// A flow with a session that answers each command from a script and writes down every call.
    struct Drive {
        flow: Flow,
        script: HashMap<&'static str, Answer>,
        calls: Vec<(String, Options)>,
    }

    impl Drive {
        fn new(props: Props, script: Vec<(&'static str, Result<Reply, &'static str>)>) -> Drive {
            let script = script.into_iter().map(|(text, answer)| (text, Box::new(move |_: &Options, _| answer.clone().map_err(String::from)) as Answer)).collect();
            Drive { flow: Flow::new(props), script, calls: Vec::new() }
        }

        /// Does what a button does, and answers until nothing is out.
        fn press(&mut self, press: impl FnOnce(&mut Flow) -> Option<Command>) -> &Step {
            let mut next = press(&mut self.flow);
            while let Some(command) = next {
                self.calls.push((command.text.clone(), command.options.clone()));
                let answer = self.script.get(command.text.as_str()).unwrap_or_else(|| panic!("the script has no answer to {}", command.text));
                next = self.flow.answer(answer(&command.options, self.calls.len()));
            }
            self.flow.step()
        }

        fn sent(&self) -> Vec<&str> {
            self.calls.iter().map(|(text, _)| text.as_str()).collect()
        }
    }

    #[test]
    fn the_computers_are_the_move_choices_once_each() {
        assert_eq!(move_targets(&list()), ["studio", "mini"]);
        let commands = ["/move studio", "/move studio", "/env", "/move confirm 7", "/move local", "/move auto", "/move normal", "/move -x", "/move a b", "/move x.example_1-2"];
        let mixed = Reply { choices: commands.map(|command| choice("", command)).to_vec(), ..Reply::default() };
        assert_eq!(move_targets(&mixed), ["studio", "x.example_1-2"]);
        assert!(move_targets(&Reply::default()).is_empty());
    }

    #[test]
    fn a_confirmation_is_a_question_with_both_commands_for_one_ticket() {
        let question = Question { text: QUESTION.into(), accept: choice("Move thread", "/move confirm 7"), cancel: choice("Cancel", "/move cancel 7") };
        assert_eq!(confirmation_of(&ask()), Some(question));
        assert_eq!(confirmation_of(&ask_as("Add project and move", 12)).unwrap().accept.command, "/move confirm 12");
        // Anything else is not a confirmation the window may answer.
        let others: [&[&str]; 4] = [&["/move confirm 7"], &["/move confirm 7", "/move cancel 8"], &["/move confirm 7", "/move cancel 7", "/trust"], &["/clear confirm 7", "/clear cancel 7"]];
        for commands in others {
            let reply = Reply { choices: commands.iter().map(|command| choice("", *command)).collect(), ..says(QUESTION) };
            assert_eq!(confirmation_of(&reply), None, "{commands:?}");
        }
        assert_eq!(confirmation_of(&moved()), None);
    }

    #[test]
    fn a_finished_move_names_where_the_thread_continues() {
        let destination = destination_of(&moved()).unwrap();
        assert_eq!((destination.host.as_str(), destination.session.as_str(), destination.detached, destination.branches), ("studio", "a1b2c3d4", None, None));
        let more = Reply { detached: true, branches: vec!["t3code/moved/sa-1".into()], max_mode: Some("ask".into()), ..moved() };
        let destination = destination_of(&more).unwrap();
        assert_eq!((destination.detached, destination.max_mode.as_deref(), destination.branches), (Some(true), Some("ask"), Some(vec!["t3code/moved/sa-1".to_string()])));
        for less in [Reply { moved: false, ..moved() }, Reply { session: None, ..moved() }, Reply { host: Some(String::new()), ..moved() }, says(LOST)] {
            assert_eq!(destination_of(&less), None);
        }
    }

    #[test]
    fn a_project_path_is_absolute_without_parents_controls_or_a_url() {
        for good in ["/Users/me/agent", "C:\\Users\\me\\agent", "D:/work/agent"] {
            assert!(is_project_path(good), "{good}");
        }
        for bad in ["", "   ", "agent", "~/agent", "./agent", "/a/../b", "/srv/a/./b", "//host/project", "..", "/a/b\n", "/a\u{7}b", "https://x.example/y"] {
            assert!(!is_project_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn modes_read_as_the_picker_names_them() {
        let labels = ["plan", "ask", "accept-edits", "auto", "full-access", "custom"].map(mode_label);
        assert_eq!(labels, ["Plan", "Ask", "Accept edits", "Auto", "Full access", "custom"]);
    }

    #[test]
    fn a_receipt_says_what_this_copy_is_and_closes_its_composer() {
        let there = destination_of(&moved()).unwrap();
        let gone = ThreadTransfer { moved: Some(there.clone()), max_mode: Some("ask".into()), ..ThreadTransfer::default() };
        assert_eq!(transfer_state(None), None);
        assert_eq!(transfer_state(Some(&ThreadTransfer::default())), None);
        // A moved copy is read-only whatever else it carries.
        assert_eq!(transfer_state(Some(&gone)), Some(TransferState::Moved(there)));
        assert_eq!(transfer_state(Some(&pending("studio"))), Some(TransferState::Pending("studio".into())));
        assert_eq!(transfer_state(Some(&pending("unavailable"))), Some(TransferState::Unreadable));
        assert_eq!(transfer_state(Some(&limited("ask"))), Some(TransferState::Limited("ask".into())));
        let blocks = [gone, pending("studio"), pending("unavailable"), limited("ask")].map(|transfer| send_block(Some(&transfer)));
        assert_eq!(blocks, [Some("Continues on studio".into()), Some("Moving to studio".into()), Some("Transfer state unreadable".into()), None]);
    }

    #[test]
    fn a_thread_that_cannot_move_opens_on_the_reason_and_sends_nothing() {
        assert_eq!(initial_step(&props()), Step::Listing);
        let there = ThreadTransfer { moved: destination_of(&moved()), ..ThreadTransfer::default() };
        let cases = [
            (Props { owner: false, ..props() }, Step::Owner),
            (Props { capable: false, ..props() }, Step::Update),
            (Props { owner: false, capable: false, ..props() }, Step::Owner),
            (with(there.clone()), Step::Continues(destination_of(&moved()).unwrap())),
            (Props { owner: false, ..with(there) }, Step::Continues(destination_of(&moved()).unwrap())),
            (with(pending("unavailable")), Step::Unreadable),
            (with(limited("auto")), Step::Limited("auto".into())),
        ];
        for (props, step) in cases {
            let mut drive = Drive::new(props, vec![]);
            assert_eq!(*drive.flow.step(), step);
            drive.press(Flow::start);
            drive.press(Flow::go);
            drive.press(Flow::accept);
            assert_eq!(*drive.press(Flow::check), step);
            assert!(drive.calls.is_empty());
        }
    }

    #[test]
    fn one_command_lists_the_computers_and_the_first_is_chosen() {
        let mut drive = Drive::new(props(), vec![("/move", Ok(list()))]);
        let offer = |chosen: &str| Step::Pick(Offer { text: list().text, targets: vec!["studio".into(), "mini".into()], chosen: Some(chosen.into()) });
        assert_eq!(*drive.press(Flow::start), offer("studio"));
        drive.flow.choose("mini");
        // Only a listed computer can be chosen.
        drive.flow.choose("elsewhere");
        assert_eq!(*drive.flow.step(), offer("mini"));
        assert_eq!(drive.calls, [("/move".to_string(), Options::default())]);

        let mut none = Drive::new(props(), vec![("/move", Ok(says("No other computer is available.")))]);
        none.press(Flow::start);
        none.press(Flow::go);
        assert_eq!(none.sent(), ["/move"]);
    }

    #[test]
    fn the_owner_decides_after_the_sessions_question() {
        for scratch in [false, true] {
            let mut drive = Drive::new(Props { scratch, ..props() }, vec![("/move", Ok(list())), ("/move studio", Ok(ask())), ("/move confirm 7", Ok(moved()))]);
            drive.press(Flow::start);
            let question = confirmation_of(&ask()).unwrap();
            assert_eq!(*drive.press(Flow::go), Step::Confirm { host: "studio".into(), normal: false, question });
            assert_eq!(drive.calls[1].1, Options { scratch, ..Options::default() });
            assert_eq!(*drive.press(Flow::accept), Step::Moved { text: moved().text, destination: destination_of(&moved()).unwrap() });
            assert_eq!(drive.sent(), ["/move", "/move studio", "/move confirm 7"]);
        }
    }

    #[test]
    fn an_answer_without_a_confirmation_is_refused() {
        let half = Reply { choices: vec![choice("Move thread", "/move confirm 7")], ..says(QUESTION) };
        let mut drive = Drive::new(props(), vec![("/move", Ok(list())), ("/move studio", Ok(half))]);
        drive.press(Flow::start);
        assert_eq!(*drive.press(Flow::go), Step::Failed { host: Some("studio".into()), text: NO_CONFIRMATION.into() });
        drive.press(Flow::accept);
        assert_eq!(drive.calls.len(), 2);
    }

    #[test]
    fn a_running_move_takes_no_second_press_and_keeps_the_dialog() {
        let mut flow = Flow::new(props());
        flow.start();
        flow.answer(Ok(list()));
        flow.go();
        flow.answer(Ok(ask()));
        assert!(flow.accept().is_some());
        assert_eq!(flow.accept(), None);
        assert_eq!(*flow.step(), Step::Moving { host: "studio".into(), normal: false });
        assert_eq!(flow.dismiss(), (false, None));
    }

    #[test]
    fn cancel_and_closing_give_the_ticket_back_once() {
        let script = || vec![("/move", Ok(list())), ("/move studio", Ok(ask())), ("/move cancel 7", Err("That confirmation expired."))];
        let mut declined = Drive::new(props(), script());
        declined.press(Flow::start);
        declined.press(Flow::go);
        assert_eq!(*declined.press(Flow::decline), Step::Closed);
        assert_eq!(declined.sent().last(), Some(&"/move cancel 7"));

        let mut dismissed = Drive::new(props(), script());
        dismissed.press(Flow::start);
        dismissed.press(Flow::go);
        for _ in 0..2 {
            dismissed.press(|flow| {
                let (closes, command) = flow.dismiss();
                assert!(closes);
                command
            });
        }
        assert_eq!(dismissed.sent(), ["/move", "/move studio", "/move cancel 7"]);

        // Closed before a move was asked, there is nothing to cancel.
        let mut early = Drive::new(props(), script());
        early.press(Flow::start);
        assert_eq!(early.flow.dismiss(), (true, None));
    }

    #[test]
    fn a_question_that_arrives_after_the_dialog_closed_is_cancelled() {
        let mut flow = Flow::new(props());
        flow.start();
        flow.answer(Ok(list()));
        flow.go();
        assert_eq!(flow.dismiss(), (true, None));
        assert_eq!(flow.answer(Ok(ask())).unwrap().text, "/move cancel 7");
        assert_eq!(flow.answer(Ok(says("Kept the conversation here."))), None);
        assert_eq!(*flow.step(), Step::Closed);
        assert_eq!(flow.accept(), None);
    }

    #[test]
    fn a_missing_project_is_added_or_named_and_confirmed_again() {
        let mut drive = Drive::new(props(), vec![("/move", Ok(list())), ("/move confirm 2", Err(MISSING)), ("/move cancel 4", Ok(says("Kept.")))]);
        let again = |options: &Options, call: usize| Ok(ask_as(if options.add_project { "Add project and move" } else { "Move thread" }, call));
        drive.script.insert("/move studio", Box::new(again));
        drive.press(Flow::start);
        drive.press(Flow::go);
        assert_eq!(*drive.press(Flow::accept), Step::Missing { host: "studio".into(), text: MISSING.into(), problem: false });
        // A path that cannot be one never reaches the session.
        for path in ["", "../agent", "relative/agent"] {
            assert!(matches!(drive.press(|flow| flow.use_checkout(path)), Step::Missing { problem: true, .. }));
            assert!(matches!(drive.press(|flow| flow.add_project(path)), Step::Missing { problem: true, .. }));
        }
        assert_eq!(drive.calls.len(), 3);
        assert!(matches!(drive.press(|flow| flow.add_project(" /srv/agent ")), Step::Confirm { question, .. } if question.accept.label == "Add project and move"));
        assert_eq!(drive.calls[3].1, Options { add_project: true, project: Some("/srv/agent".into()), scratch: false });
        assert!(matches!(drive.press(Flow::back), Step::Pick(offer) if offer.chosen.as_deref() == Some("studio")));
        assert_eq!(drive.sent().last(), Some(&"/move cancel 4"));
    }

    #[test]
    fn a_lost_receipt_is_checked_without_a_new_question() {
        let mut drive = Drive::new(with(pending("studio")), vec![("/move studio", Ok(moved()))]);
        assert!(matches!(drive.press(Flow::check), Step::Moved { .. }));
        assert_eq!(drive.calls, [("/move studio".to_string(), Options::default())]);

        let mut still = Drive::new(with(pending("studio")), vec![("/move studio", Err(PENDING))]);
        assert_eq!(*still.press(Flow::check), Step::Pending { host: "studio".into(), text: PENDING.into() });

        // It waits on another computer than the one asked, and is checked there.
        let elsewhere = "Transfer pending on mini. Reconnect and use /move mini to check the receipt before continuing.";
        let mut other = Drive::new(props(), vec![("/move", Ok(list())), ("/move studio", Err(elsewhere)), ("/move mini", Err(elsewhere))]);
        other.press(Flow::start);
        assert_eq!(*other.press(Flow::go), Step::Pending { host: "mini".into(), text: elsewhere.into() });
        other.press(Flow::check);
        assert_eq!(other.sent().last(), Some(&"/move mini"));
    }

    #[test]
    fn try_again_returns_to_what_did_not_change_or_starts_over() {
        let mut refused = Drive::new(with(pending("studio")), vec![("/move studio", Err(BUSY))]);
        assert_eq!(*refused.press(Flow::check), Step::Failed { host: Some("studio".into()), text: BUSY.into() });
        assert_eq!(*refused.press(Flow::retry), Step::Pending { host: "studio".into(), text: String::new() });
        assert_eq!(refused.calls.len(), 1);

        let mut lost = Drive::new(with(pending("studio")), vec![("/move studio", Ok(says(LOST))), ("/move", Ok(list()))]);
        assert_eq!(*lost.press(Flow::check), Step::Done(LOST.into()));
        assert!(matches!(lost.press(Flow::retry), Step::Pick(_)));

        let mut listing = Drive::new(props(), vec![("/move", Err(BUSY))]);
        assert_eq!(*listing.press(Flow::start), Step::Failed { host: None, text: BUSY.into() });
        listing.press(Flow::retry);
        assert_eq!(listing.sent(), ["/move", "/move"]);
    }

    #[test]
    fn a_limited_thread_becomes_normal_only_after_its_question() {
        let normal = Reply { choices: vec![choice("Make it a normal thread", "/move confirm 9"), choice("Cancel", "/move cancel 9")], ..says("Make this a normal thread?") };
        let banner = |script| Drive::new(Props { surface: Surface::Banner, ..with(limited("ask")) }, script);
        let done = "This is now a normal thread. Its current permission mode is unchanged.";
        let mut made = banner(vec![("/move normal", Ok(normal.clone())), ("/move confirm 9", Ok(says(done)))]);
        assert!(matches!(made.press(Flow::normal), Step::Confirm { normal: true, .. }));
        assert_eq!(*made.press(Flow::accept), Step::Done(done.into()));

        let mut kept = banner(vec![("/move normal", Ok(normal.clone())), ("/move cancel 9", Ok(says("Kept.")))]);
        kept.press(Flow::normal);
        assert_eq!(*kept.press(Flow::decline), Step::Limited("ask".into()));

        let mut refused = banner(vec![("/move normal", Err(REFUSAL))]);
        assert_eq!(*refused.press(Flow::normal), Step::Failed { host: Some("normal".into()), text: REFUSAL.into() });
        assert_eq!(*refused.press(Flow::retry), Step::Limited("ask".into()));

        let mut dialog = Drive::new(with(limited("ask")), vec![("/move normal", Ok(normal)), ("/move confirm 9", Ok(says(done))), ("/move", Ok(list()))]);
        dialog.press(Flow::normal);
        dialog.press(Flow::accept);
        assert!(matches!(dialog.press(Flow::retry), Step::Pick(_)));

        // An ordinary thread never asks for it, nor does a window that does not control the session.
        let mut ordinary = Drive::new(props(), vec![]);
        ordinary.press(Flow::normal);
        let mut watched = Drive::new(Props { owner: false, ..with(limited("ask")) }, vec![]);
        watched.press(Flow::normal);
        assert!(ordinary.calls.is_empty() && watched.calls.is_empty());
    }
}
