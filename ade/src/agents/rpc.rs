//! JSON-RPC 2.0 over a child's stdin and stdout, one message per line. Used by the `acp` adapter.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{Value, json};

pub struct Rpc {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    next_id: AtomicU64,
    killed: AtomicBool,
    pending: Mutex<HashMap<u64, async_channel::Sender<Result<Value, String>>>>,
}

impl Rpc {
    /// Starts `command` in `cwd`; the caller reads the returned stdout and passes each message to `route`.
    pub fn spawn(command: &[String], cwd: &str) -> Result<(Rpc, ChildStdout), String> {
        let (program, args) = command.split_first().ok_or("The agent command is empty.")?;
        let mut child = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("Cannot start {}: {error}", command.join(" ")))?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        Ok((Rpc { stdin: Mutex::new(stdin), child: Mutex::new(child), next_id: AtomicU64::new(1), killed: AtomicBool::new(false), pending: Mutex::default() }, stdout))
    }

    /// Sends a request; the returned receiver gets its result or its error message.
    pub fn request(&self, method: &str, params: Value) -> async_channel::Receiver<Result<Value, String>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = async_channel::bounded(1);
        self.pending.lock().unwrap().insert(id, sender);
        if let Err(error) = self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})) {
            self.pending.lock().unwrap().remove(&id).map(|sender| sender.try_send(Err(error)));
        }
        receiver
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub fn respond(&self, id: &Value, result: Result<Value, (i64, String)>) -> Result<(), String> {
        self.write(&match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    /// Resolves a response to its request. A request or notification from the agent comes back for the caller.
    pub fn route(&self, message: Value) -> Option<Value> {
        if message.get("method").is_some() {
            return Some(message);
        }
        let id = message["id"].as_u64()?;
        let sender = self.pending.lock().unwrap().remove(&id)?;
        let result = match message.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or("The agent answered with an error.").to_string()),
            None => Ok(message["result"].clone()),
        };
        let _ = sender.try_send(result);
        None
    }

    /// Fails every request still waiting, once the agent's stdout has closed.
    pub fn closed(&self) {
        self.pending.lock().unwrap().clear();
    }

    /// True once `kill` ran, so the agent's exit was asked for.
    pub fn killed(&self) -> bool {
        self.killed.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap().id()
    }

    pub fn kill(&self) {
        self.killed.store(true, Ordering::Relaxed);
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }

    fn write(&self, message: &Value) -> Result<(), String> {
        let mut line = serde_json::to_vec(message).expect("a Value serializes");
        line.push(b'\n');
        let mut stdin = self.stdin.lock().unwrap();
        stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(|error| format!("The agent is gone: {error}"))
    }
}

/// The result of a request, or why it has none.
pub async fn result(receiver: async_channel::Receiver<Result<Value, String>>) -> Result<Value, String> {
    receiver.recv().await.map_err(|_| "The agent exited before it answered.".to_string())?
}
