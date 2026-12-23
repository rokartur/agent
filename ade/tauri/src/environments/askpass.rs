//! What `ssh` asks while it connects, a host key to confirm, a password, a one-time code, reaches the window instead
//! of a terminal. `ssh` runs the program named by `SSH_ASKPASS` for each question. An answer goes to that program
//! alone: it is never an argument, an environment variable or a file on disk, and never enters a log or the job's
//! events.
//!
//! Host key checking stays `ssh`'s: an unknown key is a question the user answers with its fingerprint in view, a
//! changed key is refused by `ssh` before any question.

#[cfg(unix)]
mod unix;
// Its tests run everywhere; only Windows, which has no FIFO and starts no script, answers through it.
#[cfg(any(windows, test))]
mod windows;

#[cfg(unix)]
pub use unix::Askpass;
#[cfg(windows)]
pub use windows::{Askpass, helper};

const GONE: &str = "ssh no longer waits for this answer. Nothing was sent.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A password, passphrase or one-time code: typed hidden.
    Secret,
    /// A yes or no question, such as an unknown host key.
    Confirm,
    /// A message to acknowledge.
    Notice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub kind: Kind,
    pub text: String,
}

impl Request {
    /// `hint` is `SSH_ASKPASS_PROMPT`, empty when `ssh` set none.
    fn new(id: &str, hint: &str, text: &str) -> Request {
        let kind = match hint {
            "confirm" => Kind::Confirm,
            "none" => Kind::Notice,
            // ssh reads the host key question as a passphrase with echo and gives no hint for it.
            _ if yes_or_no(text) => Kind::Confirm,
            _ => Kind::Secret,
        };
        Request { id: id.to_string(), kind, text: text.trim().to_string() }
    }
}

/// The question of `confirm` in OpenSSH's sshconnect.c, and its repeat after an answer it did not take.
fn yes_or_no(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with("(yes/no/[fingerprint])?") || text.ends_with("(yes/no)?") || text.starts_with("Please type 'yes'")
}

fn one_line(answer: Option<&str>) -> Result<(), String> {
    if answer.is_some_and(|answer| answer.contains(['\n', '\r', '\0'])) { Err("An answer is one line. Nothing was sent.".into()) } else { Ok(()) }
}
