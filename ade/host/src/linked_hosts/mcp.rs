//! `ade --linked-hosts-mcp`: the MCP server an agent session starts for the linked environment tools. It speaks MCP
//! over stdio and hands each call to the running app through `ADE_LINKS_SOCKET` with the session's `ADE_LINKS_TOKEN`;
//! the app checks the token, that linked environments are on, and that the session was not itself started by a link,
//! then runs the tool (`tools.rs`). The bridge keeps no state, reads nothing else and holds no link's token: those
//! never leave the app.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::tools::{self, INSTRUCTIONS, SERVER_NAME};

/// The flag the app is started with to be the bridge.
pub const FLAG: &str = "--linked-hosts-mcp";
pub const SOCKET_ENV: &str = "ADE_LINKS_SOCKET";
pub const TOKEN_ENV: &str = "ADE_LINKS_TOKEN";

/// The MCP versions this server speaks, newest first.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub const UNREACHABLE: &str = "Agent is not running, or it restarted after this session started. Ask the user to start a new session to use linked environments.";

/// A request is one line of JSON; a prompt for another computer is the longest thing in one.
const MAX_REQUEST: u64 = 256 << 10;

/// What a bridge says of itself and its tools; the bots' bridge (`bots/mcp.rs`) is another one of this kind.
pub struct Server {
    pub name: &'static str,
    pub title: &'static str,
    pub instructions: &'static str,
    /// Said when the app is gone.
    pub unreachable: &'static str,
    /// With their titles and hints.
    pub tools: Vec<Value>,
}

fn links() -> Server {
    Server { name: SERVER_NAME, title: "Linked environments", instructions: INSTRUCTIONS, unreachable: UNREACHABLE, tools: listed() }
}

/// Serves stdin until it closes.
pub fn run() {
    serve_stdin(&links(), SOCKET_ENV, TOKEN_ENV);
}

pub fn serve_stdin(server: &Server, socket_env: &str, token_env: &str) {
    let socket = std::env::var_os(socket_env).filter(|socket| !socket.is_empty()).map(PathBuf::from);
    let token = std::env::var(token_env).unwrap_or_default();
    let call = |tool: &str, input: &Value| ask(socket.as_deref(), &token, tool, input, server.unreachable);
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|message| handle(server, message, &call)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => handle(server, &message, &call),
            Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } })),
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
}

/// One message's reply; a notification or a response gets none.
pub fn handle(server: &Server, message: &Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null())?.clone();
    let method = message.get("method").and_then(Value::as_str)?;
    let result = match method {
        "initialize" => Ok(initialize(server, &message["params"])),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": server.tools })),
        "tools/call" => Ok(call_tool(server, &message["params"], call)),
        other => Err(format!("Method not found: {}", other.chars().take(64).collect::<String>())),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": error } }),
    })
}

fn initialize(server: &Server, params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = VERSIONS.iter().copied().find(|version| *version == asked).unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": server.name, "title": server.title, "version": env!("CARGO_PKG_VERSION") },
        "instructions": server.instructions,
    })
}

/// The tools with their titles and hints: reading changes nothing; unlinking and stopping end something.
fn listed() -> Vec<Value> {
    tools::tools()
        .into_iter()
        .map(|mut tool| {
            let name = tool["name"].as_str().unwrap_or_default().to_string();
            let title = match name.as_str() {
                "environment_links" => "List linked environments",
                "environment_link" => "Ask to link an environment",
                "environment_unlink" => "Unlink an environment",
                "environment_sessions" => "List sessions there",
                "environment_projects" => "List projects there",
                "environment_start" => "Start a session there",
                "environment_send" => "Message a session there",
                "environment_session_read" => "Read a session there",
                "environment_wait" => "Wait for a session there",
                _ => "Stop a session there",
            };
            let read_only = matches!(name.as_str(), "environment_links" | "environment_sessions" | "environment_projects" | "environment_session_read" | "environment_wait");
            let destructive = matches!(name.as_str(), "environment_unlink" | "environment_stop");
            tool["title"] = json!(title);
            tool["annotations"] = json!({ "title": title, "readOnlyHint": read_only, "destructiveHint": destructive, "idempotentHint": read_only, "openWorldHint": name != "environment_link" });
            tool
        })
        .collect()
}

fn call_tool(server: &Server, params: &Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    if !server.tools.iter().any(|tool| tool["name"] == name) {
        return failure(format!("{} has no tool {}.", server.title, name.chars().take(64).collect::<String>()));
    }
    let arguments = params.get("arguments").filter(|arguments| arguments.is_object()).cloned().unwrap_or_else(|| json!({}));
    match call(name, &arguments) {
        Ok(mut result) => {
            // A picture is content of its own: as text the model would read its base64.
            let image = result.get_mut("image").map(Value::take).filter(|image| image["data"].is_string());
            let mut content = vec![json!({ "type": "text", "text": result.to_string() })];
            content.extend(image.map(|image| json!({ "type": "image", "data": image["data"], "mimeType": image["mimeType"] })));
            json!({ "content": content, "structuredContent": result, "isError": false })
        }
        Err(error) => failure(error),
    }
}

fn failure(message: String) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

/// One request to the app and its reply. It waits as long as the tool does: `environment_wait` waits minutes.
pub fn ask(socket: Option<&Path>, token: &str, tool: &str, input: &Value, unreachable: &str) -> Result<Value, String> {
    let socket = socket.ok_or(unreachable)?;
    let mut stream = ade_core::local_socket::connect(socket).map_err(|_| unreachable.to_string())?;
    writeln!(stream, "{}", json!({ "token": token, "tool": tool, "input": input })).map_err(|_| unreachable.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|error| format!("Agent did not answer: {error}."))?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| "Agent closed the connection before it answered.".to_string())?;
    match reply.get("ok") {
        Some(result) => Ok(result.clone()),
        None => Err(reply["error"].as_str().unwrap_or("The tool failed.").to_string()),
    }
}

pub fn socket_path(root: &Path) -> PathBuf {
    root.join("linked-hosts.sock")
}

/// The ACP `McpServer` that runs this app as the bridge for one session.
pub fn mcp_server(exe: &Path, socket: &Path, token: &str) -> Value {
    json!({
        "name": SERVER_NAME,
        "command": exe.to_string_lossy(),
        "args": [FLAG],
        "env": [
            {"name": SOCKET_ENV, "value": socket.to_string_lossy()},
            {"name": TOKEN_ENV, "value": token},
        ],
    })
}

type Handler = dyn Fn(String, String, Value) -> Result<Value, String> + Send + Sync;

/// Answers the bridges on `socket`: one request a connection, `{"token", "tool", "input"}`, and one reply,
/// `{"ok": result}` or `{"error": message}`.
pub fn listen(socket: &Path, handler: impl Fn(String, String, Value) -> Result<Value, String> + Send + Sync + 'static) -> std::io::Result<()> {
    let _ = std::fs::remove_file(socket);
    let listener = ade_core::local_socket::bind(socket)?;
    // Only this user may connect. On Windows the socket takes the ACL of the user's profile it sits in.
    #[cfg(unix)]
    std::fs::set_permissions(socket, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let handler: Arc<Handler> = Arc::new(handler);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let handler = handler.clone();
            std::thread::spawn(move || serve(stream, &*handler));
        }
    });
    Ok(())
}

fn serve(stream: ade_core::local_socket::Stream, handler: &Handler) {
    // A client that connects and sends nothing must not hold a thread for long.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(mut writer) = stream.try_clone() else { return };
    let mut line = String::new();
    if BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Value>(&line) {
        Ok(request) => {
            let field = |key: &str| request[key].as_str().unwrap_or_default().to_string();
            match handler(field("token"), field("tool"), request.get("input").cloned().unwrap_or_else(|| json!({}))) {
                Ok(result) => json!({ "ok": result }),
                Err(error) => json!({ "error": error }),
            }
        }
        Err(_) => json!({ "error": "The request was not one line of JSON." }),
    };
    let _ = writeln!(writer, "{reply}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(message: &Value, call: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Option<Value> {
        super::handle(&links(), message, call)
    }

    fn forward(socket: Option<&Path>, token: &str, tool: &str, input: &Value) -> Result<Value, String> {
        ask(socket, token, tool, input, UNREACHABLE)
    }

    fn never(_: &str, _: &Value) -> Result<Value, String> {
        unreachable!("no tool runs")
    }

    #[test]
    fn it_speaks_the_clients_version_and_answers_no_notification() {
        let reply = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}), &never).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["serverInfo"]["name"], "ade-links");
        assert!(reply["result"]["instructions"].as_str().unwrap().contains("never ask for a pairing code"));
        let reply = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}), &never).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], VERSIONS[0]);
        assert_eq!(handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &never), None);
        assert_eq!(handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}), &never).unwrap()["error"]["code"], -32601);
    }

    #[test]
    fn reading_tools_say_so_and_ending_ones_warn() {
        let tools = listed();
        let hint = |name: &str, key: &str| tools.iter().find(|tool| tool["name"] == name).unwrap()["annotations"][key].clone();
        assert_eq!(hint("environment_links", "readOnlyHint"), true);
        assert_eq!(hint("environment_wait", "readOnlyHint"), true);
        assert_eq!(hint("environment_start", "readOnlyHint"), false);
        assert_eq!(hint("environment_stop", "destructiveHint"), true);
        assert_eq!(hint("environment_unlink", "destructiveHint"), true);
        assert_eq!(hint("environment_link", "openWorldHint"), false, "asking the user reaches no other computer");
    }

    #[test]
    fn a_call_goes_to_the_app_and_an_unknown_tool_does_not() {
        let call = |tool: &str, input: &Value| -> Result<Value, String> {
            match tool {
                "environment_stop" => Err(format!("refused {input}")),
                _ => Ok(json!({"echo": input})),
            }
        };
        let reply = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "environment_links", "arguments": {}}}), &call).unwrap();
        assert_eq!(reply["result"]["structuredContent"], json!({"echo": {}}));
        let reply = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "environment_stop", "arguments": {"session": "s"}}}), &call).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let reply = handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "rm_rf"}}), &never).unwrap();
        assert_eq!(reply["result"]["isError"], true);
    }

    #[test]
    fn without_the_app_a_call_says_to_start_a_new_session() {
        assert_eq!(forward(None, "t", "environment_links", &json!({})).unwrap_err(), UNREACHABLE);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(forward(Some(&dir.path().join("none.sock")), "t", "environment_links", &json!({})).unwrap_err(), UNREACHABLE);
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_is_this_users_alone_and_carries_the_token_to_the_handler() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let socket = socket_path(dir.path());
        listen(&socket, |token, tool, input| if token == "right" { Ok(json!({"tool": tool, "input": input})) } else { Err("This session may not use linked environments.".into()) }).unwrap();
        assert_eq!(std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(forward(Some(&socket), "right", "environment_links", &json!({"a": 1})).unwrap(), json!({"tool": "environment_links", "input": {"a": 1}}));
        assert_eq!(forward(Some(&socket), "wrong", "environment_links", &json!({})).unwrap_err(), "This session may not use linked environments.");
    }
}
