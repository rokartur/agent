//! Network access: the owner lets the devices of a local network reach client access without a route of their own. It
//! is off until they turn it on for the networks this computer is on, and it adds listeners beside the one on
//! 127.0.0.1, each bound to one address and never to `0.0.0.0`, so a public address of this computer is never one of
//! them.
//!
//! What the owner allows is a network, by its range and its router (`interfaces`), not whatever this computer joins
//! next. While network access is on, the addresses are read again every few seconds: a new address on an allowed
//! network is listened on, the listener of one that is gone closes, and a network the owner did not allow gets none
//! until they allow it too, also when it has the range of an allowed one.

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::address::{Door, Lan};
use super::api::{self, Context};
use super::hub::End;
use super::interfaces::Interface;
use super::server::Server;

/// How often this computer's addresses are read again.
pub const EVERY: Duration = Duration::from_secs(5);

/// How many looks in a row may find no router before the listener on a network that had one closes.
const UNREAD: u32 = 12;

/// What reads this computer's addresses. A test gives its own.
pub type Read = Arc<dyn Fn() -> Vec<Interface> + Send + Sync>;

/// The listeners on the networks the owner allowed, for as long as it lives.
pub struct Network {
    shared: Arc<Shared>,
    stop: Option<Sender<()>>,
    watching: Option<JoinHandle<()>>,
}

struct Shared {
    context: Arc<Context>,
    port: u16,
    read: Read,
    open: Mutex<Open>,
}

struct Listening {
    lan: Lan,
    /// The network as the owner allowed it.
    network: String,
    /// The looks in a row that could not say which router the network has.
    unread: u32,
    /// Dropped to close the port.
    server: Server,
}

impl Listening {
    /// Whether its address is still on the network the owner allowed. A system may forget the router for a moment;
    /// another router is another network at once.
    fn stays(&mut self, seen: &[Interface], allowed: &[String]) -> bool {
        let Some(found) = seen.iter().find(|found| found.lan == self.lan).filter(|_| allowed.contains(&self.network)) else { return false };
        if found.network() == self.network {
            self.unread = 0;
            return true;
        }
        self.unread += 1;
        found.router.is_none() && self.unread <= UNREAD
    }
}

#[derive(Default)]
struct Open {
    servers: Vec<Listening>,
    /// The addresses as last read, for the settings page, which hears when they change.
    seen: Vec<Interface>,
    /// Why an address on an allowed network has no listener.
    problem: String,
}

impl Network {
    /// Listens on `port` of this computer's addresses on the networks the owner allowed, and keeps up with them.
    pub fn start(context: Arc<Context>, port: u16, read: Read) -> Network {
        Network::start_with(context, port, read, EVERY)
    }

    /// `start` with the time between two looks at the addresses, which a test shortens.
    pub fn start_with(context: Arc<Context>, port: u16, read: Read, every: Duration) -> Network {
        let shared = Arc::new(Shared { context, port, read, open: Mutex::default() });
        shared.follow();
        let (stop, stopped) = channel::<()>();
        let watched = shared.clone();
        // Without this thread the listeners stay as they are until network access is turned on again.
        let watching = std::thread::Builder::new()
            .name("client-access-network".into())
            .spawn(move || {
                while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                    if watched.follow() {
                        watched.context.changed();
                    }
                }
            })
            .ok();
        Network { shared, stop: Some(stop), watching }
    }

    /// Looks at the addresses now instead of at the next turn.
    pub fn follow(&self) {
        self.shared.follow();
    }

    pub fn problem(&self) -> String {
        self.shared.open.lock().unwrap().problem.clone()
    }
}

impl Drop for Network {
    /// Closes the port on every network. A request already read is refused; the caller ends the open streams.
    fn drop(&mut self) {
        self.stop.take();
        if let Some(watching) = self.watching.take() {
            let _ = watching.join();
        }
        self.shared.context.access.lock().unwrap().set_open_at(Vec::new());
        self.shared.open.lock().unwrap().servers.clear();
    }
}

impl Shared {
    /// Brings the listeners in line with this computer's addresses. Whether what the settings show changed.
    fn follow(&self) -> bool {
        // Locked before the look: a turn that looked earlier would undo what a later one opened.
        let mut open = self.open.lock().unwrap();
        let seen = (self.read)();
        let allowed = self.context.access.lock().unwrap().networks().to_vec();
        let mut left = Vec::new();
        // Closed when this returns, unless the next network has the same address. Closing such a port to open it again
        // fails while a program this app is starting holds a copy of it, which it does until its `exec`.
        let mut ports = HashMap::new();
        for mut listening in std::mem::take(&mut open.servers) {
            if listening.stays(&seen, &allowed) {
                open.servers.push(listening);
                continue;
            }
            ports.extend(listening.server.stop().map(|port| (listening.lan.ip, port)));
            left.push(listening.network);
        }
        let origins = |open: &Open| open.servers.iter().map(|listening| origin(listening.lan.ip, self.port)).collect();
        // Before anything opens in its place: on the next network the same address is another one, and a link waiting
        // for it is cancelled.
        let closed = !left.is_empty() && self.context.access.lock().unwrap().set_open_at(origins(&open));
        self.end_streams(&left);
        let mut problem = String::new();
        for found in seen.iter().filter(|found| allowed.contains(&found.network())) {
            let (lan, network) = (found.lan, found.network());
            if open.servers.iter().any(|listening| listening.lan == lan) {
                continue;
            }
            let door = Door::Network { lan, network: network.clone(), port: self.port };
            let listener = ports.remove(&lan.ip).map_or_else(|| TcpListener::bind((lan.ip, self.port)), Ok);
            match listener.and_then(|listener| Server::listen(self.context.clone(), door, listener, api::PING)) {
                Ok(server) => open.servers.push(Listening { lan, network, unread: 0, server }),
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    problem =
                        format!("Port {} on {} is in use by another program. Choose another port for client access, or stop that program. Agent does not listen on this address.", self.port, lan.ip);
                }
                Err(error) => problem = format!("Agent cannot listen on {} ({error}).", lan.ip),
            }
        }
        let opened = self.context.access.lock().unwrap().set_open_at(origins(&open));
        let changed = closed || opened || open.problem != problem || open.seen != seen;
        open.problem = problem;
        open.seen = seen;
        changed
    }

    /// Ends what devices of the networks `left` have open: on the next network their addresses are someone else's.
    fn end_streams(&self, left: &[String]) {
        let paired: Vec<String> = {
            let access = self.context.access.lock().unwrap();
            access.clients().iter().filter(|client| client.network.as_ref().is_some_and(|network| left.contains(network))).map(|client| client.id.clone()).collect()
        };
        for id in &paired {
            self.context.hub.kick(id, End::Stopped);
        }
    }
}

/// What a device on the network opens.
pub fn origin(ip: Ipv4Addr, port: u16) -> String {
    format!("http://{ip}:{port}")
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
