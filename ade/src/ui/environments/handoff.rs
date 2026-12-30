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
    use super::*;

    #[test]
    fn a_project_path_is_absolute_without_parents_controls_or_a_url() {
        for good in ["/Users/me/agent", "C:\\Users\\me\\agent", "D:/work/agent"] {
            assert!(is_project_path(good), "{good}");
        }
        for bad in ["", "   ", "agent", "~/agent", "./agent", "/a/../b", "/srv/a/./b", "//host/project", "..", "/a/b\n", "/a\u{7}b", "https://x.example/y"] {
            assert!(!is_project_path(bad), "{bad:?}");
        }
    }
}
