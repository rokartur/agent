//! An owner-requested preview lives for one window only. Rust owns the ephemeral listener; the browser never
//! supplies an SSH destination or a bind address. Dropping the entry tears down all of its connections.
use std::io::{self, ErrorKind, Read};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use ade_core::store::Store;
use serde_json::{Value, json};
use tauri::{State, Webview};

use super::Browsers;
use crate::environments::{self, Environments};

pub(super) struct Forward {
    pub(super) window: String,
    session: String,
    target: String,
    port: u16,
    local: u16,
    stop: mpsc::Sender<()>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Forward {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

struct Connection {
    child: Child,
    socket: TcpStream,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn connect(socket: TcpStream, command: &mut Command) -> io::Result<Connection> {
    let mut request = socket.try_clone()?;
    let mut response = socket.try_clone()?;
    let child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut connection = Connection { child, socket };
    let mut input = connection.child.stdin.take().expect("piped input");
    let mut output = connection.child.stdout.take().expect("piped output");
    // `dyn Read` keeps std off splice, which on Linux holds the pipe's lock while it waits for the browser's next bytes:
    // ssh could not read the request that already arrived.
    std::thread::Builder::new().spawn(move || {
        let _ = io::copy(&mut request as &mut dyn Read, &mut input);
    })?;
    std::thread::Builder::new().spawn(move || {
        let _ = io::copy(&mut output as &mut dyn Read, &mut response);
        let _ = response.shutdown(Shutdown::Both);
    })?;
    Ok(connection)
}

fn serve(listener: TcpListener, mut command: Command, stop: mpsc::Receiver<()>) {
    let mut clients: Vec<Connection> = Vec::new();
    while matches!(stop.recv_timeout(Duration::from_millis(25)), Err(mpsc::RecvTimeoutError::Timeout)) {
        clients.retain_mut(|client| matches!(client.child.try_wait(), Ok(None)));
        if clients.len() >= 12 {
            continue;
        }
        match listener.accept() {
            Ok((socket, _)) => {
                if let Ok(connection) = connect(socket, &mut command) {
                    clients.push(connection);
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return,
        }
    }
}

/// Why no tunnel runs: the policy forbids them, or the device setting is off.
fn denied(settings: bool, policy: &ade_core::policy::Policy) -> Option<String> {
    if policy.preview_tunnel == Some(false) || policy.settings.get("previewTunnel").is_some_and(|value| value.as_bool() != Some(true)) {
        return Some(format!("{} turned preview tunnels off.", policy.owner()));
    }
    (!settings).then(|| "Preview tunnels are off. Turn them on in Settings.".into())
}

/// Returns the forwards this window owns in the chosen session. Starting one requires a known SSH route.
/// A stop never needs that route to still work.
#[tauri::command]
pub fn browser_forward(
    webview: Webview,
    browsers: State<Browsers>,
    store: State<Mutex<Store>>,
    environments: State<Environments>,
    id: String,
    action: String,
    port: Option<u16>,
) -> Result<Value, String> {
    let label = crate::local_page::own_window(&webview)?;
    let (root, host, denial) = {
        let store = store.lock().unwrap();
        (store.root.clone(), store.session(&id).and_then(|session| session.remote_host().map(str::to_owned)), denied(store.settings(None).enable_preview_tunnel, &store.policy))
    };
    let mut forwards = browsers.forwards.lock().unwrap();
    if denial.is_some() {
        forwards.clear();
    }
    let owns = |entry: &Forward| entry.window == label && entry.session == id;
    if action == "stop" {
        forwards.retain(|entry| !(owns(entry) && Some(entry.port) == port));
    } else if action != "list" && action != "start" {
        return Err("Unknown preview action.".into());
    }
    let route = if let Some(reason) = denial {
        Err(reason)
    } else if let Some(host) = host {
        environments::editor_destination(&environments, &root, &host)
    } else {
        Err("Open a session on a computer with an SSH route first.".into())
    };
    forwards.retain(|entry| !owns(entry) || (route.as_ref().ok() == Some(&entry.target) && entry.task.as_ref().is_some_and(|task| !task.is_finished())));
    if action == "start" {
        let target = route.clone()?;
        let port = port.filter(|port| *port != 0).ok_or("Choose a port from 1 to 65535.")?;
        if !forwards.iter().any(|entry| owns(entry) && entry.port == port) {
            if forwards.len() >= 16 {
                return Err("Stop a preview before starting another.".into());
            }
            let home = std::env::home_dir().ok_or("No home directory.")?;
            let command = environments::ssh::preview(&home, &target, port)?;
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| error.to_string())?;
            listener.set_nonblocking(true).map_err(|error| error.to_string())?;
            let local = listener.local_addr().map_err(|error| error.to_string())?.port();
            let (stop, rx) = mpsc::channel();
            let task = std::thread::Builder::new().spawn(move || serve(listener, command, rx)).map_err(|error| error.to_string())?;
            forwards.push(Forward { window: label.clone(), session: id.clone(), target, port, local, stop, task: Some(task) });
        }
    }
    let items: Vec<_> = forwards.iter().filter(|entry| owns(entry)).map(|entry| json!({"port":entry.port,"local":entry.local})).collect();
    Ok(json!({"items":items,"reason":route.err()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_require_both_device_and_policy_consent() {
        let mut policy = ade_core::policy::Policy { organization: "Orchard".into(), ..Default::default() };
        assert!(denied(true, &policy).is_none());
        assert!(denied(false, &policy).unwrap().contains("in Settings"));
        policy.preview_tunnel = Some(false);
        assert!(denied(true, &policy).unwrap().starts_with("Orchard turned"));
        policy.preview_tunnel = None;
        policy.settings = json!({"previewTunnel":false});
        assert!(denied(true, &policy).is_some());
    }
}
