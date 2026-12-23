//! Network access: the owner lets the devices of a local network reach client access without a route of their own. It
//! is off until they turn it on for the networks this computer is on, and it adds listeners beside the one on
//! 127.0.0.1, each bound to one address and never to `0.0.0.0`, so a public address of this computer is never one of
//! them.
//!
//! What the owner allows is a network (`192.168.1.0/24`), not whatever this computer joins next. While network access
//! is on, the addresses are read again every few seconds: a new address on an allowed network is listened on, the
//! listener of one that is gone closes, and a network the owner did not allow gets none until they allow it too.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::address::{Door, Lan};
use super::api::{self, Context};
use super::server::Server;

/// How often this computer's addresses are read again.
pub const EVERY: Duration = Duration::from_secs(5);

/// One of this computer's addresses that network access may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    /// As the system calls it, such as `en0`.
    pub name: String,
    pub lan: Lan,
    /// The network is inside this computer, for its virtual machines or containers, by the interface's name. The
    /// owner may allow it, but turning network access on does not offer it when there is another.
    pub internal: bool,
}

/// What reads this computer's addresses. A test gives its own.
pub type Read = Arc<dyn Fn() -> Vec<Interface> + Send + Sync>;

/// This computer's addresses on private IPv4 networks (10/8, 172.16/12, 192.168/16), the outside ones first. Public
/// addresses, those a system gives itself (169.254/16), the tailnet's and every other tunnel's are left out: a tunnel
/// reaches a network the owner of this computer may not run.
pub fn interfaces() -> Vec<Interface> {
    let mut found: Vec<Interface> = system().into_iter().filter(|found| found.lan.ip.is_private() && (8..=30).contains(&found.lan.prefix)).collect();
    found.sort_by(|a, b| (a.internal, &a.name, a.lan.ip).cmp(&(b.internal, &b.name, b.lan.ip)));
    found.dedup_by(|a, b| a.lan == b.lan);
    found
}

fn internal(name: &str) -> bool {
    ["docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "vEthernet", "VirtualBox", "VMware"].iter().any(|start| name.starts_with(start))
        || name.strip_prefix("bridge").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

#[cfg(unix)]
fn system() -> Vec<Interface> {
    let mut list = std::ptr::null_mut();
    // SAFETY: `getifaddrs` fills `list`, which is read here and freed once.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut at = list;
    while !at.is_null() {
        // SAFETY: `at` is an entry of the list, whose pointers are null or valid until `freeifaddrs`. An entry whose
        // address says `AF_INET` holds a `sockaddr_in` in its address and its mask.
        unsafe {
            let entry = &*at;
            at = entry.ifa_next;
            let flags = entry.ifa_flags as libc::c_int;
            let usable = flags & libc::IFF_UP != 0 && flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) == 0;
            if !usable || entry.ifa_addr.is_null() || entry.ifa_netmask.is_null() || i32::from((*entry.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let read = |address: *const libc::sockaddr| u32::from_be((*address.cast::<libc::sockaddr_in>()).sin_addr.s_addr);
            let name = std::ffi::CStr::from_ptr(entry.ifa_name).to_string_lossy().into_owned();
            let lan = Lan { ip: Ipv4Addr::from_bits(read(entry.ifa_addr)), prefix: read(entry.ifa_netmask).leading_ones() as u8 };
            found.push(Interface { internal: internal(&name), name, lan });
        }
    }
    // SAFETY: the list `getifaddrs` gave, freed once and not used again.
    unsafe { libc::freeifaddrs(list) };
    found
}

/// Windows says nothing here of what is a tunnel; the owner sees each network by its name before allowing it.
#[cfg(windows)]
fn system() -> Vec<Interface> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut found = Vec::new();
    for (name, data) in &networks {
        for network in data.ip_networks() {
            if let std::net::IpAddr::V4(ip) = network.addr {
                found.push(Interface { name: name.clone(), lan: Lan { ip, prefix: network.prefix }, internal: internal(name) });
            }
        }
    }
    found
}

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

#[derive(Default)]
struct Open {
    servers: Vec<(Lan, Server)>,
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
        let seen = (self.read)();
        let allowed = self.context.access.lock().unwrap().networks().to_vec();
        let wanted: Vec<Lan> = seen.iter().map(|found| found.lan).filter(|lan| allowed.contains(&lan.network())).collect();
        let mut open = self.open.lock().unwrap();
        open.servers.retain(|(lan, _)| wanted.contains(lan));
        let mut problem = String::new();
        for lan in wanted {
            if open.servers.iter().any(|(listening, _)| *listening == lan) {
                continue;
            }
            let door = Door::Network { lan, port: self.port };
            match Server::listen(self.context.clone(), door, SocketAddr::from((lan.ip, self.port)), api::PING) {
                Ok(server) => open.servers.push((lan, server)),
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    problem =
                        format!("Port {} on {} is in use by another program. Choose another port for client access, or stop that program. Agent does not listen on this address.", self.port, lan.ip);
                }
                Err(error) => problem = format!("Agent cannot listen on {} ({error}).", lan.ip),
            }
        }
        let origins = open.servers.iter().map(|(lan, _)| origin(lan.ip, self.port)).collect();
        let moved = self.context.access.lock().unwrap().set_open_at(origins);
        let changed = moved || open.problem != problem || open.seen != seen;
        open.problem = problem;
        open.seen = seen;
        changed
    }
}

/// What a device on the network opens.
pub fn origin(ip: Ipv4Addr, port: u16) -> String {
    format!("http://{ip}:{port}")
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
