//! The tools Agent gives the agent of a session: pull requests, issues and secrets, for the owning local session only. The session, folder and Git remote
//! come from the app. A caller cannot supply a different working directory.
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::sync::Mutex;

use ade_core::store::{SessionMeta, Store};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::{Live, Sessions};
use crate::forge;
use crate::linked_hosts::{mcp, secret};

pub const FLAG: &str = "--pull-request-mcp";
const NAME: &str = "ade-pull-requests";
const SOCKET: &str = "ADE_PULL_REQUEST_SOCKET";
const TOKEN: &str = "ADE_PULL_REQUEST_TOKEN";
const WATCH: &str = "watch_pull_request";
const STOP: &str = "unwatch_pull_request";
const LINK: &str = "link_issue";
const UNLINK: &str = "unlink_issue";
const LIST: &str = "list_thread_issues";

pub(crate) fn eligible(meta: &SessionMeta) -> bool {
    !meta.private
        && !meta.side
        && !meta.coordinator
        && meta.parent.is_empty()
        && meta.remote_host().is_none()
        && super::transfer::stored(meta).is_none()
        && !meta.archived
        && std::env::home_dir().is_some_and(|home| crate::tool_settings::trusted(&home, Path::new(&meta.cwd)))
}

pub(super) fn server(app: &AppHandle, live: &Live, meta: &SessionMeta) -> Option<Value> {
    if !eligible(meta) {
        return None;
    }
    let socket = live.root.join("pr.sock");
    let sessions = app.state::<Sessions>();
    let connected = sessions.pull_requests.get_or_init(|| {
        let app = app.clone();
        mcp::listen(&socket, move |token, tool, input| call(&app, &token, &tool, input)).is_ok()
    });
    if !connected {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let token = live.pull_request_token.get_or_init(|| secret::token().ok()).as_ref()?;
    Some(json!({"name":NAME,"command":exe.to_str()?,"args":[FLAG],"env":[{"name":SOCKET,"value":socket.to_str()?},{"name":TOKEN,"value":token.expose()}]}))
}

fn call(app: &AppHandle, raw: &str, tool: &str, input: Value) -> Result<Value, String> {
    let denied = "This session cannot use Agent's tools.";
    let token = secret::Token::presented(raw).ok_or(denied)?;
    let sessions = app.state::<Sessions>();
    let id = sessions
        .live
        .lock()
        .unwrap()
        .iter()
        .find_map(|(id, live)| {
            let expected = live.pull_request_token.get()?.as_ref()?;
            (secret::same(expected.expose(), token.expose()) && live.agent.lock().unwrap().is_some()).then(|| id.clone())
        })
        .ok_or(denied)?;
    let meta = app.state::<Mutex<Store>>().lock().unwrap().session(&id).ok_or(denied)?;
    if !eligible(&meta) {
        return Err(denied.into());
    }
    let on = match tool {
        LINK | UNLINK | LIST => return forge::issue_links::call(app, &meta, input, (tool != LIST).then_some(tool == LINK)),
        super::secret_request::TOOL => return super::secret_request::call(app, &meta, input),
        _ if named(&forge::agent_issues::tools(), tool) => return forge::agent_issues::call(app, &meta, tool, input),
        WATCH => true,
        STOP => false,
        _ => return forge::agent::call(app, &meta, tool, input),
    };
    forge::watch_from_agent(app, &meta, input, on)
}

fn named(tools: &[Value], name: &str) -> bool {
    tools.iter().any(|tool| tool["name"] == name)
}

fn handle(request: &Value, forward: impl FnOnce(&str, &Value) -> Result<Value, String>) -> Option<Value> {
    let id = request.get("id").filter(|id| id.is_string() || id.is_number())?;
    let params = &request["params"];
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"].as_str().filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")).unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":NAME,"version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => {
            let schema = json!({"type":"object","properties":{"url":{"type":"string"},"number":{"type":"integer","minimum":1},"host":{"type":"string"},"repository":{"type":"string"},"threadId":{"type":"string"}},"additionalProperties":false,"anyOf":[{"required":["number"]},{"required":["url"]}]});
            let issue = json!({"type":"object","properties":{"url":{"type":"string"},"key":{"type":"string"},"projectId":{"type":"string"},"threadId":{"type":"string"}},"additionalProperties":false,"anyOf":[{"required":["key"]},{"required":["url"]}]});
            let mut tools = json!([{"name":LINK,"description":"Link an issue from this repository to this thread by URL or numeric key.","inputSchema":issue},
                            {"name":UNLINK,"description":"Remove a link in this thread without changing the issue.","inputSchema":issue},
                            {"name":LIST,"description":"List issues linked to this thread.","inputSchema":{"type":"object","properties":{"threadId":{"type":"string"}},"additionalProperties":false}},
                            {"name":WATCH,"description":"Link and watch a pull request in this session's repository. Use its number or full URL. Changes wake this session. No polling is needed.","inputSchema":schema},
                            {"name":STOP,"description":"Stop watching this repository's pull request. Keep its link in this session.","inputSchema":schema}]);
            if let Some(tools) = tools.as_array_mut() {
                tools.extend(forge::agent_issues::tools());
                tools.extend(forge::agent::tools());
                tools.push(super::secret_request::tool());
            }
            json!({"tools": tools})
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let reply = if matches!(name, WATCH | STOP | LINK | UNLINK | LIST | super::secret_request::TOOL) || named(&forge::agent::tools(), name) || named(&forge::agent_issues::tools(), name) {
                forward(name, &params["arguments"])
            } else {
                Err("Unknown tool.".to_string())
            };
            match reply {
                Ok(value) => json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value}),
                Err(error) => json!({"isError":true,"content":[{"type":"text","text":ade_core::log::redact(&error)}]}),
            }
        }
        _ => return Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}})),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

/// The longest request: a review of fifty line comments.
const MAX_LINE: u64 = 256 << 10;

/// Serves stdin until it closes. Each request has its own thread, as a push may wait on the person for long and the
/// agent asks for other things meanwhile.
pub fn run() {
    let socket = std::env::var_os(SOCKET).map(std::path::PathBuf::from);
    let token = std::env::var(TOKEN).unwrap_or_default();
    let mut input = std::io::stdin().lock();
    let out = Mutex::new(std::io::stdout());
    let say = |reply: Value| {
        let mut out = out.lock().unwrap();
        _ = writeln!(out, "{reply}").and_then(|_| out.flush());
    };
    std::thread::scope(|scope| {
        loop {
            let mut line = Vec::new();
            if !matches!(input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line), Ok(1..)) || !line.ends_with(b"\n") {
                break;
            }
            let Ok(request) = serde_json::from_slice::<Value>(&line) else {
                say(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}));
                continue;
            };
            let (socket, token, say) = (socket.as_deref(), &token, &say);
            scope.spawn(move || {
                if let Some(reply) = handle(&request, |name, args| mcp::ask(socket, token, name, args, mcp::UNREACHABLE)) {
                    say(reply);
                }
            });
        }
    });
}
