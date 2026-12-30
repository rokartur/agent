//! The local servers of a worktree: TCP ports that processes working in it listen on, read from `lsof`, or on Windows from
//! `netstat` and the processes themselves.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub port: u16,
    pub pid: u32,
    pub command: String,
}

impl Server {
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

/// The servers whose process works in `dir`, a canonical path, or below it, by port. An `lsof` that fails or is missing
/// finds none.
pub fn listening(dir: &Path) -> Vec<Server> {
    if std::env::var_os("T3CODE_PORT_DISCOVERY").is_some_and(|value| value == "0") {
        return Vec::new();
    }
    working_in(dir)
}

#[cfg(windows)]
fn working_in(dir: &Path) -> Vec<Server> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(output) = Command::new("netstat").arg("-ano").output() else { return Vec::new() };
    let listeners = parse_netstat(&String::from_utf8_lossy(&output.stdout));
    let pids: Vec<Pid> = listeners.iter().map(|&(_, pid)| Pid::from_u32(pid)).collect();
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), ProcessRefreshKind::new().with_cwd(UpdateKind::Always));
    let mut by_port = BTreeMap::new();
    for (port, pid) in listeners {
        let Some(process) = system.process(Pid::from_u32(pid)) else { continue };
        // Windows writes a folder in several ways, and `dir` is canonical.
        if process.cwd().and_then(|cwd| crate::workspace::canonicalize(cwd).ok()).is_some_and(|cwd| cwd.starts_with(dir)) {
            let name = process.name().to_string_lossy();
            by_port.entry(port).or_insert_with(|| Server { port, pid, command: name.strip_suffix(".exe").unwrap_or(&name).to_string() });
        }
    }
    by_port.into_values().collect()
}

/// `netstat -ano`: the port and process of each listening TCP socket, whose other end is port 0. The word for its state
/// is in the language of Windows.
#[cfg(windows)]
fn parse_netstat(text: &str) -> Vec<(u16, u32)> {
    text.lines()
        .filter_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["TCP", local, other, .., pid] if other.ends_with(":0") => Some((local.rsplit(':').next()?.parse().ok()?, pid.parse().ok()?)),
            _ => None,
        })
        .collect()
}

#[cfg(not(windows))]
fn working_in(dir: &Path) -> Vec<Server> {
    let Some(listeners) = lsof(&["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]) else { return Vec::new() };
    let servers = parse_listeners(&listeners);
    if servers.is_empty() {
        return servers;
    }
    let pids: Vec<String> = servers.iter().map(|server| server.pid.to_string()).collect();
    let Some(cwds) = lsof(&["-a", "-d", "cwd", "-Fpn", "-p", &pids.join(",")]) else { return Vec::new() };
    let cwds = parse_cwds(&cwds);
    servers.into_iter().filter(|server| cwds.get(&server.pid).is_some_and(|cwd| Path::new(cwd).starts_with(dir))).collect()
}

#[cfg(not(windows))]
fn lsof(args: &[&str]) -> Option<String> {
    // lsof exits 1 when it lists nothing, with the output still good.
    let output = Command::new("lsof").args(args).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `lsof -Fpcn` of listening sockets: a `p` line per process, its `c` command, an `n` line per socket such as
/// `*:3000`, `127.0.0.1:5173` or `[::1]:5173`. One server per port, the first process that listens on it.
#[cfg(not(windows))]
fn parse_listeners(text: &str) -> Vec<Server> {
    let mut by_port = BTreeMap::new();
    let (mut pid, mut command) = (0, String::new());
    for line in text.lines() {
        let (tag, value) = line.split_at(line.len().min(1));
        match tag {
            "p" => pid = value.parse().unwrap_or(0),
            "c" => command = value.to_string(),
            "n" => {
                let Some(port) = value.rsplit(':').next().and_then(|port| port.parse().ok()) else { continue };
                by_port.entry(port).or_insert_with(|| Server { port, pid, command: command.clone() });
            }
            _ => {}
        }
    }
    by_port.into_values().collect()
}

/// `lsof -d cwd -Fpn`: each process's working directory.
#[cfg(not(windows))]
fn parse_cwds(text: &str) -> BTreeMap<u32, String> {
    let mut cwds = BTreeMap::new();
    let mut pid = 0;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse().unwrap_or(0);
        } else if let Some(path) = line.strip_prefix('n') {
            cwds.insert(pid, path.to_string());
        }
    }
    cwds
}

/// A server the window's tests find by its process.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use super::*;

    /// A test server listening in `dir`, and its port.
    pub fn serve_in(dir: &Path) -> (std::process::Child, u16) {
        let script = "import socket,sys\ns=socket.socket()\ns.bind(('127.0.0.1',0))\ns.listen()\nprint(s.getsockname()[1],flush=True)\nsys.stdin.read()";
        let mut child =
            Command::new("python3").args(["-c", script]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().expect("python3 runs the test server");
        let mut port = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut port).unwrap();
        (child, port.trim().parse().unwrap())
    }
}
