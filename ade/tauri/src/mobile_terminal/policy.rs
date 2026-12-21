//! Who may have a terminal from a paired device, and for which session. A terminal is a shell as the owner, so every
//! request is asked again: how it came, what the pairing holds, and what the app knows of the session. Nothing here
//! reads the app: the caller hands in what it knows.

use std::path::PathBuf;

/// Running terminals one device may have.
pub const MAX_PER_CLIENT: usize = 4;
/// Running terminals of all devices together.
pub const MAX_RUNNING: usize = 16;
/// What one `terminal_write` may carry, in bytes of UTF-8. T3 Code's `TERMINAL_WRITE_MAX_LENGTH`.
pub const MAX_WRITE_BYTES: usize = 65_536;
/// Typed bytes a terminal holds for a program that is not reading them.
pub const MAX_PENDING_BYTES: usize = 1024 * 1024;
/// T3 Code's bounds of a terminal's grid.
pub const MAX_COLS: u16 = 1000;
pub const MAX_ROWS: u16 = 500;
/// Output kept per terminal for a device that connects again. T3 Code keeps 8 MiB, on disk.
pub const KEPT_BYTES: usize = 2 * 1024 * 1024;
/// Streams of one terminal at a time: the screen, and the same screen in a second tab.
pub const MAX_STREAMS: usize = 2;
/// A stream ends by itself after this long, so the next one passes the gate again.
pub const STREAM_LIFE_MS: u64 = 30_000;
/// A running terminal ends when its device has not asked about it for this long.
pub const IDLE_LIFE_MS: u64 = 2 * 60 * 60 * 1000;
/// An ended terminal stays listed this long, for its last output.
pub const ENDED_LIFE_MS: u64 = 10 * 60 * 1000;

/// What the gate says of who asks.
#[derive(Clone, Copy, Debug)]
pub struct Standing<'a> {
    /// `Client::kind`: empty for a device's browser. An outside agent and a linked computer have a kind.
    pub kind: &'a str,
    /// The pairing holds `terminal:operate`, which only the owner's confirmation at the computer gives.
    pub granted: bool,
    /// The request came through an address declared as `https://`, or from this computer itself.
    pub sealed: bool,
}

/// What the app knows of the session a terminal is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// `agent serve --no-session`: no device hears of it.
    pub private: bool,
    /// The tighter of the session's and the managed policy's `max_mode`; empty for none.
    pub limit: String,
    /// The owner trusted the session's project on this computer.
    pub trusted: bool,
    /// Where the session works: the shell starts here.
    pub folder: PathBuf,
}

/// Which count of running terminals is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Device,
    Computer,
}

/// Why a terminal went away, as its streams and the owner's list say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// Its device closed it.
    Closed,
    /// The owner ended it at the computer.
    Ended,
    /// The pairing of its device ended.
    Revoked,
    /// Its device did not ask about it for `IDLE_LIFE_MS`, or it had ended `ENDED_LIFE_MS` ago.
    Expired,
    /// Client access went off, or the app quit.
    Stopped,
    /// The owner's policy turned terminals off for paired devices.
    Policy,
    /// Its session stopped qualifying: deleted, limited, or its project no longer trusted.
    Session,
}

impl Gone {
    pub fn name(self) -> &'static str {
        match self {
            Gone::Closed => "closed",
            Gone::Ended => "ended",
            Gone::Revoked => "revoked",
            Gone::Expired => "expired",
            Gone::Stopped => "stopped",
            Gone::Policy => "policy",
            Gone::Session => "session",
        }
    }

    /// What the device shows in place of the terminal.
    pub fn message(self) -> &'static str {
        match self {
            Gone::Closed => "This terminal was closed.",
            Gone::Ended => "This terminal was ended on the computer.",
            Gone::Revoked => "This device's access was removed on the computer, and its terminals ended with it.",
            Gone::Expired => "This terminal ended after two hours without this device.",
            Gone::Stopped => "Client access was turned off on the computer, and its terminals ended with it.",
            Gone::Policy => "Terminals for paired devices were turned off on the computer, and this one ended with it.",
            Gone::Session => "This session no longer has a terminal for a paired device, and the one it had ended.",
        }
    }
}

/// Why a request was not done. `message` is written for the person holding the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a device's browser: an outside agent or a linked computer.
    NotADevice,
    /// The pairing does not hold the scope.
    Ungranted,
    /// Neither an `https://` address nor this computer itself.
    Unsealed,
    /// No such session for a device: missing or private, in the same words.
    NoSession(String),
    /// The session has a ceiling on its permission mode, which a shell is not held to.
    Limited(String),
    /// The session's project is not trusted on this computer.
    Untrusted,
    /// The session's folder is not there.
    NoFolder,
    /// No such terminal for this device: never opened, gone, or another device's.
    NoTerminal,
    /// The terminal's shell has ended: there is nothing to type into or to resize.
    Over,
    TooMany(Limit),
    /// The program is not reading what was typed, and no more is held for it.
    Full,
    /// The terminal has `MAX_STREAMS` streams already.
    Streams,
    /// The request does not read.
    Invalid(String),
    /// The computer could not start a shell.
    Unavailable(String),
    /// The PTY did not take a new size.
    Unresized(String),
}

impl Refusal {
    /// The HTTP status and the error code of an answer that carries this refusal. None is a code of the gate
    /// (`scope`, `kind`, `policy`, `insecure`): the gate answers those itself, before this module is asked.
    pub fn status(&self) -> (u16, &'static str) {
        match self {
            Refusal::NotADevice | Refusal::Ungranted | Refusal::Unsealed | Refusal::Limited(_) | Refusal::Untrusted => (403, "forbidden"),
            Refusal::NoSession(_) | Refusal::NoTerminal => (404, "not_found"),
            Refusal::Over => (409, "conflict"),
            Refusal::TooMany(_) | Refusal::Full => (409, "busy"),
            Refusal::Streams => (429, "rate_limited"),
            Refusal::Invalid(_) => (400, "invalid"),
            Refusal::NoFolder | Refusal::Unavailable(_) | Refusal::Unresized(_) => (503, "unavailable"),
        }
    }

    pub fn message(&self) -> String {
        match self {
            Refusal::NotADevice => "Terminals are for a paired device's own browser. An agent or a linked computer cannot open one.".into(),
            Refusal::Ungranted => "This device was paired without the permission \"Use terminals\". Pair it again from Agent with that permission.".into(),
            Refusal::Unsealed => "Terminals need an encrypted connection. Open this computer through an https:// address, then open the terminal again.".into(),
            // The app's own words for a session that is not there, so a private one reads as a missing one.
            Refusal::NoSession(id) => format!("no session {id}"),
            Refusal::Limited(mode) => format!("This session is limited to {mode} mode on the computer. A terminal has no such limit, so a paired device cannot open one here."),
            Refusal::Untrusted => "This project is not trusted on the computer. Trust it in Agent there, then open the terminal again.".into(),
            Refusal::NoFolder => "The session's folder is missing on the computer. Restore it, then open the terminal again.".into(),
            Refusal::NoTerminal => "This terminal is not open on the computer any more.".into(),
            Refusal::Over => "The shell of this terminal has ended. Open a new terminal.".into(),
            Refusal::TooMany(Limit::Device) => format!("This device has {MAX_PER_CLIENT} terminals running, the most a device may have. Close one, then open another."),
            Refusal::TooMany(Limit::Computer) => format!("The computer runs {MAX_RUNNING} terminals for paired devices, the most it will. Close one, then try again."),
            Refusal::Full => "The program in this terminal is not reading what you type. Wait for it, or close the terminal.".into(),
            Refusal::Streams => "This device shows this terminal twice already. Close one of them, then try again.".into(),
            Refusal::Invalid(reason) => reason.clone(),
            Refusal::Unavailable(reason) => format!("The computer could not start a shell: {reason}"),
            Refusal::Unresized(reason) => format!("The computer could not resize this terminal: {reason}"),
        }
    }
}

/// Whether who asks may have terminals at all. Asked before anything is said about a session.
pub fn admit(standing: Standing<'_>) -> Result<(), Refusal> {
    if !standing.kind.is_empty() {
        return Err(Refusal::NotADevice);
    }
    if !standing.granted {
        return Err(Refusal::Ungranted);
    }
    if !standing.sealed {
        return Err(Refusal::Unsealed);
    }
    Ok(())
}

/// Session `id` when it may have a terminal for a paired device. `session` is what the app knows of it, or `None`.
pub fn eligible<'a>(id: &str, session: Option<&'a Session>) -> Result<&'a Session, Refusal> {
    let Some(session) = session.filter(|session| !session.private) else {
        return Err(Refusal::NoSession(id.to_string()));
    };
    if !session.limit.is_empty() {
        return Err(Refusal::Limited(session.limit.clone()));
    }
    if !session.trusted {
        return Err(Refusal::Untrusted);
    }
    if !session.folder.is_dir() {
        return Err(Refusal::NoFolder);
    }
    Ok(session)
}
