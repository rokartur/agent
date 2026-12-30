//! What a paired device asks of the terminals: six methods and one stream. Every request passes the same three
//! questions, in this order: may who asks have terminals at all, does the request read, and may the session it is
//! about have one. Only then does anything touch a shell.
//!
//! The gate of client access asks the first question before this module hears of a request. It is asked again here,
//! from what the gate hands over, so no path into this module skips it.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use super::policy::{self, Gone, Refusal, Session, Standing};
use super::registry::{Follower, Hello, Owner, Registry, Step};
use super::wire;

/// The app's sessions, as far as a terminal needs them.
pub trait Sessions: Send + Sync {
    /// What the app knows of session `id`, or `None` when it has none by that id.
    fn session(&self, id: &str) -> Option<Session>;
}

/// A method of the table client access is given.
pub struct Method {
    pub name: &'static str,
    /// Its `id` is a session, which the gate checks for a device before the call.
    pub of_session: bool,
}

pub const METHODS: [Method; 6] = [
    Method { name: "terminal_list", of_session: true },
    Method { name: "terminal_open", of_session: true },
    Method { name: "terminal_write", of_session: false },
    Method { name: "terminal_resize", of_session: false },
    Method { name: "terminal_clear", of_session: false },
    Method { name: "terminal_close", of_session: false },
];

pub struct Service {
    registry: Registry,
    sessions: Arc<dyn Sessions>,
}

impl Service {
    pub fn new(registry: Registry, sessions: Arc<dyn Sessions>) -> Service {
        Service { registry, sessions }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Does `method` for the device `owner`, whose standing the gate gave.
    pub fn call(&self, standing: Standing<'_>, owner: Owner<'_>, method: &str, params: Value) -> Result<Value, Refusal> {
        policy::admit(standing)?;
        match method {
            "terminal_list" => {
                let asked: wire::OfSession = wire::read(params)?;
                self.qualify(&asked.id)?;
                Ok(json!({"terminals": self.registry.list(owner.id, &asked.id), "limits": wire::limits()}))
            }
            "terminal_open" => {
                let asked: wire::Open = wire::read(params)?;
                wire::grid(asked.cols, asked.rows)?;
                let session = self.qualify(&asked.id)?;
                Ok(json!(self.registry.open(owner, &asked.id, &session.folder, asked.cols, asked.rows)?))
            }
            "terminal_write" => {
                let asked: wire::Typed = wire::read(params)?;
                wire::typed(&asked.data)?;
                self.qualify_terminal(owner.id, &asked.terminal)?;
                self.registry.write(owner.id, &asked.terminal, asked.data.as_bytes())?;
                Ok(Value::Null)
            }
            "terminal_resize" => {
                let asked: wire::Resize = wire::read(params)?;
                wire::grid(asked.cols, asked.rows)?;
                self.qualify_terminal(owner.id, &asked.terminal)?;
                self.registry.resize(owner.id, &asked.terminal, asked.cols, asked.rows)?;
                Ok(Value::Null)
            }
            "terminal_clear" => {
                let asked: wire::Named = wire::read(params)?;
                self.qualify_terminal(owner.id, &asked.terminal)?;
                self.registry.clear(owner.id, &asked.terminal)?;
                Ok(Value::Null)
            }
            // Closing asks nothing of the session: a device may always end what it started.
            "terminal_close" => {
                let asked: wire::Named = wire::read(params)?;
                self.registry.close(owner.id, &asked.terminal)?;
                Ok(Value::Null)
            }
            _ => Err(Refusal::Invalid(format!("{method} is not a method of the terminals."))),
        }
    }

    /// A stream of `terminal`'s output for a device that has seen `after` bytes of it.
    pub fn follow(&self, standing: Standing<'_>, owner: Owner<'_>, terminal: &str, after: Option<&str>) -> Result<(Follower, Hello), Refusal> {
        policy::admit(standing)?;
        let seen = wire::seen(after)?;
        self.qualify_terminal(owner.id, terminal)?;
        self.registry.follow(owner.id, terminal, seen)
    }

    /// Ends what is past its time, and the terminals of sessions that stopped qualifying. Run every few seconds.
    pub fn sweep(&self) -> usize {
        self.registry.sweep(&|session| policy::eligible(session, self.sessions.session(session).as_ref()).is_ok())
    }

    /// The session, when it may have a terminal. One that may not loses the terminals it has.
    fn qualify(&self, id: &str) -> Result<Session, Refusal> {
        let known = self.sessions.session(id);
        match policy::eligible(id, known.as_ref()) {
            Ok(session) => Ok(session.clone()),
            Err(refusal) => {
                self.registry.drop_session(id, Gone::Session);
                Err(refusal)
            }
        }
    }

    fn qualify_terminal(&self, client: &str, terminal: &str) -> Result<(), Refusal> {
        if !wire::is_terminal_id(terminal) {
            return Err(Refusal::NoTerminal);
        }
        let session = self.registry.session_of(client, terminal)?;
        self.qualify(&session).map(|_| ())
    }
}

/// Writes a stream until the terminal goes, `life` is over, or the device stops reading. A quiet stream says `ping`
/// every `ping`, so a device that left is noticed. Ending at `life` is not an error: the device asks again, and
/// passes the gate again.
pub fn stream(hello: &Hello, mut follower: Follower, out: &mut dyn Write, life: Duration, ping: Duration) -> std::io::Result<()> {
    let started = Instant::now();
    send(out, "hello", &json!(hello))?;
    let mut seq = hello.seq;
    let mut heard = Instant::now();
    loop {
        let Some(left) = life.checked_sub(started.elapsed()).filter(|left| !left.is_zero()) else {
            // The place is given back first: a device that comes again at once must not find this stream still counted.
            drop(follower);
            return send(out, "again", &json!({"seq": seq}));
        };
        match follower.next(left.min(ping.saturating_sub(heard.elapsed()))) {
            Step::Output { seq: at, bytes } => {
                seq = at;
                send(out, "output", &json!({"seq": at, "data": base64::engine::general_purpose::STANDARD.encode(bytes)}))?;
            }
            Step::Cleared { seq: at } => {
                seq = at;
                send(out, "cleared", &json!({"seq": at}))?;
            }
            Step::Exited { seq: at, how } => send(out, "exited", &json!({"seq": at, "how": how}))?,
            Step::Closed(gone) => return send(out, "closed", &json!({"reason": gone.name(), "message": gone.message()})),
            Step::Quiet => {
                if heard.elapsed() >= ping {
                    out.write_all(b": ping\n\n")?;
                    out.flush()?;
                    heard = Instant::now();
                }
                continue;
            }
        }
        heard = Instant::now();
    }
}

fn send(out: &mut dyn Write, name: &str, data: &Value) -> std::io::Result<()> {
    out.write_all(&wire::event(name, data))?;
    out.flush()
}
