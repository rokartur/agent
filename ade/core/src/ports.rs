//! The local servers of a worktree: TCP ports that processes working in it listen on, read from `lsof`.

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

/// The servers whose process works in `dir` or below it, by port. An `lsof` that fails or is missing finds none.
pub fn listening(dir: &Path) -> Vec<Server> {
    if std::env::var_os("T3CODE_PORT_DISCOVERY").is_some_and(|value| value == "0") {
        return Vec::new();
    }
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

fn lsof(args: &[&str]) -> Option<String> {
    // lsof exits 1 when it lists nothing, with the output still good.
    let output = Command::new("lsof").args(args).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `lsof -Fpcn` of listening sockets: a `p` line per process, its `c` command, an `n` line per socket such as
/// `*:3000`, `127.0.0.1:5173` or `[::1]:5173`. One server per port, the first process that listens on it.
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

/// A server the window's tests find through `lsof`.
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

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    #[test]
    fn listeners_give_one_server_per_port_with_its_process() {
        let text = "p101\ncnode\nf23\nn*:3000\nf24\nn[::1]:3000\np202\ncpython3.12\nf3\nn127.0.0.1:8000\n";
        let servers = parse_listeners(text);
        assert_eq!(servers, [Server { port: 3000, pid: 101, command: "node".into() }, Server { port: 8000, pid: 202, command: "python3.12".into() }]);
        assert_eq!(servers[0].url(), "http://localhost:3000");
    }

    #[test]
    fn cwds_map_each_process_to_its_directory() {
        let cwds = parse_cwds("p101\nfcwd\nn/tmp/a b\np202\nfcwd\nn/\n");
        assert_eq!(cwds.get(&101).map(String::as_str), Some("/tmp/a b"));
        assert_eq!(cwds.get(&202).map(String::as_str), Some("/"));
    }

    /// A server started in a worktree is found with its port; the same scan of another folder does not find it.
    #[test]
    fn a_server_started_in_a_worktree_is_found_with_its_port() {
        let dir = std::env::temp_dir().join(format!("ade-ports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = crate::workspace::canonicalize(&dir).unwrap();
        let (mut child, port) = serve_in(&dir);
        let found = listening(&dir);
        let elsewhere = listening(&dir.join("other"));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.iter().any(|server| server.port == port), "{port} not in {found:?}");
        assert!(!elsewhere.iter().any(|server| server.port == port));
    }
}
