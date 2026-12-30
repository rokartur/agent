//! The endpoint: `POST /mcp` with one JSON-RPC message and the token of a paired client, answered with one JSON
//! message, or for `events/stream` with a stream. Nothing is kept between requests: no session id, no stream a
//! client opens with GET. That is MCP's Streamable HTTP without its optional parts.

use std::sync::Arc;

use serde_json::{Value, json};

use super::access::{Access, Answer, Request};
use super::state::{Shared, plain};
use super::{events, tools, webhooks};
use crate::client_access::{Client, Reply, Response};

pub const PARSE: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL: i64 = -32603;
/// A header a proxy routes by says something else than the body.
pub const HEADER_MISMATCH: i64 = -32020;
pub const UNSUPPORTED_VERSION: i64 = -32022;
pub const NOT_FOUND: i64 = -32023;
pub const FORBIDDEN: i64 = -32024;
pub const EXHAUSTED: i64 = -32025;
pub const UNSUPPORTED: i64 = -32026;
pub const CALLBACK_ENDPOINT: i64 = -32027;

/// The revisions of MCP this endpoint answers, newest first.
pub const VERSIONS: [&str; 5] = [events::REVISION, "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// What a client that names none, or one not listed, is answered with.
const FALLBACK: &str = "2025-06-18";
/// A prompt may be long; nothing else comes near this. It is the limit client access keeps for its own calls.
const MAX_BODY: usize = 1024 * 1024;
const INSTRUCTIONS: &str = "Agent runs coding agents in sessions on this computer; here a session is called a thread. List projects with agent_project_list and threads with agent_thread_list, and read one with agent_thread_read. If this client was paired to operate, start a thread with agent_thread_launch and continue one with agent_thread_send; agent_thread_wait waits for a turn to end, and events/poll reports ended turns and threads that wait for an answer. Give clientRequestId to a launch or a send you may repeat: the same id happens once. A tool this client was not paired for is not listed. Approving what an agent asks to do, and changing its permission mode, stay with the person at the computer.";

/// Why a request is not answered with a result.
pub enum Fail {
    /// The request itself was wrong: a JSON-RPC error.
    Rpc { code: i64, message: String, data: Option<Value> },
    /// A tool ran and refused: a result marked as an error, with a code the client can act on.
    Tool { code: &'static str, message: String },
    /// The client is no longer one: the HTTP answer, as client access gave it.
    Http(Response),
}

impl Fail {
    pub fn rpc(code: i64, message: impl Into<String>) -> Fail {
        Fail::Rpc { code, message: message.into(), data: None }
    }

    pub fn rpc_with(code: i64, message: impl Into<String>, data: Value) -> Fail {
        Fail::Rpc { code, message: message.into(), data: Some(data) }
    }

    pub fn params(message: impl Into<String>) -> Fail {
        Fail::rpc(INVALID_PARAMS, message)
    }

    pub fn internal(message: impl Into<String>) -> Fail {
        Fail::rpc(INTERNAL, message)
    }

    pub fn tool(code: &'static str, message: impl Into<String>) -> Fail {
        Fail::Tool { code, message: message.into() }
    }
}

/// A refusal of client access, read: its status, its code and its words.
pub struct Refused {
    pub status: u16,
    pub code: String,
    pub message: String,
    response: Response,
}

impl Refused {
    fn of(response: Response) -> Refused {
        let body: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
        let text = |key: &str| body["error"][key].as_str().unwrap_or_default().to_string();
        Refused { status: response.status, code: text("code"), message: text("message"), response }
    }

    /// As the answer to a request that is no tool call.
    pub fn for_rpc(self) -> Fail {
        match self.status {
            401 => Fail::Http(self.response),
            403 => Fail::rpc(FORBIDDEN, self.message),
            400 => Fail::params(self.message),
            _ => Fail::internal(self.message),
        }
    }

    /// As the result of a tool: a code the client can act on, and the gate's own words where they say what to do.
    pub fn for_tool(self) -> Fail {
        match (self.status, self.code.as_str()) {
            (401, _) => Fail::Http(self.response),
            (403, _) => Fail::tool("capability_denied", self.message),
            (404, "not_found") => Fail::tool("thread_not_found", "This computer has no thread with that id that this client may see."),
            (400, _) => Fail::tool("invalid_request", self.message),
            (409, "busy") => Fail::tool("thread_busy", self.message),
            (409, _) => Fail::tool("conflict", self.message),
            (429, _) => Fail::tool("rate_limited", self.message),
            _ => Fail::tool("orchestration_error", self.message),
        }
    }
}

/// Calls a method of client access's table as `client`. This is the only way anything here reaches the app.
pub fn gate(access: &dyn Access, client: &Client, method: &str, params: Value) -> Result<Value, Refused> {
    match access.call(client, method, params) {
        Ok(Reply::Json(value)) => Ok(value),
        Ok(Reply::Bytes(_)) => Err(Refused::of(Response::error(500, "failed", "This computer answered with a file where a value was expected."))),
        Err(response) => Err(Refused::of(response)),
    }
}

/// The rows of the app's session list as `client` sees it, with `view` laid over the list of everything. With `crew`
/// the sessions a coordinator runs are listed too, which the app otherwise folds away while they need nothing.
pub fn rows(access: &dyn Access, client: &Client, view: Value, crew: bool) -> Result<Vec<Value>, Refused> {
    let listed = |shown: &[String]| -> Result<Vec<Value>, Refused> {
        let mut asked = json!({"by_project": false, "show_hidden": true, "show_archived": false});
        if let (Some(asked), Some(view)) = (asked.as_object_mut(), view.as_object()) {
            asked.extend(view.clone());
            if !shown.is_empty() {
                asked.insert("crew_shown".into(), json!(shown));
            }
        }
        let sidebar = gate(access, client, "sidebar", json!({"view": asked}))?;
        let mut rows: Vec<Value> = Vec::new();
        for row in sidebar["groups"].as_array().into_iter().flatten().flat_map(|group| group["rows"].as_array().into_iter().flatten()) {
            if row["id"].is_string() && !rows.iter().any(|known| known["id"] == row["id"]) {
                rows.push(row.clone());
            }
        }
        Ok(rows)
    };
    let rows = listed(&[])?;
    let coordinators: Vec<String> = rows.iter().filter(|row| row["coordinator"] == true).filter_map(|row| row["id"].as_str().map(str::to_string)).collect();
    if crew && !coordinators.is_empty() { listed(&coordinators) } else { Ok(rows) }
}

fn message(id: &Value, body: (&str, Value)) -> Value {
    json!({"jsonrpc": "2.0", "id": id, body.0: body.1})
}

fn error(code: i64, text: &str, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": text});
    if let Some(data) = data {
        error["data"] = data;
    }
    error
}

/// A request this endpoint cannot read at all: the HTTP status says so too.
fn unread(id: &Value, code: i64, text: &str, data: Option<Value>) -> Answer {
    Response::json(400, &message(id, ("error", error(code, text, data)))).into()
}

/// Where a client that has no token, or one that no longer works, learns how to get one.
fn challenged(access: &dyn Access, mut response: Response) -> Response {
    response.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("www-authenticate"));
    response.with("WWW-Authenticate", format!("Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"", access.origin()))
}

fn refused(access: &dyn Access, response: Response) -> Response {
    if response.status == 401 { challenged(access, response) } else { response }
}

pub fn handle(shared: &Arc<Shared>, access: &dyn Access, request: &Request) -> Answer {
    if request.method != "POST" {
        return Response::error(405, "method_not_allowed", "This endpoint takes one JSON-RPC message in a POST. It keeps no session and opens no stream of its own.").with("Allow", "POST").into();
    }
    // Only a token in the Authorization header names a client: a cookie is something a browser sends by itself.
    let client = match request.bearer() {
        Some(token) => match access.client_of(token) {
            Ok(client) => client,
            Err(response) => return refused(access, response).into(),
        },
        None => return challenged(access, Response::error(401, "unpaired", "This endpoint takes the token of a client paired with this computer, as `Authorization: Bearer`.")).into(),
    };
    let body = match request.body(MAX_BODY) {
        Ok(body) => body,
        Err(response) => return response.into(),
    };
    let Ok(sent) = serde_json::from_slice::<Value>(&body) else { return unread(&Value::Null, PARSE, "The body is not JSON.", None) };
    let Some(fields) = sent.as_object() else {
        let text = if sent.is_array() { "One message for each request: this endpoint takes no batch." } else { "The body is a JSON-RPC message." };
        return unread(&Value::Null, INVALID_REQUEST, text, None);
    };
    let id = match fields.get("id") {
        None => None,
        Some(id) if id.is_string() || id.is_i64() || id.is_u64() => Some(id.clone()),
        Some(_) => return unread(&Value::Null, INVALID_REQUEST, "id is text or a whole number.", None),
    };
    let known = id.clone().unwrap_or(Value::Null);
    if fields.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return unread(&known, INVALID_REQUEST, "jsonrpc is \"2.0\".", None);
    }
    let method = match fields.get("method") {
        Some(Value::String(method)) => method.as_str(),
        // A client's answer to something this server asked: it asks nothing, so there is nothing to do with it.
        None if id.is_some() && (fields.contains_key("result") || fields.contains_key("error")) => return Response::empty().status(202).into(),
        _ => return unread(&known, INVALID_REQUEST, "method names what is asked.", None),
    };
    let params = fields.get("params").cloned().unwrap_or_else(|| json!({}));
    if let Some(version) = request.header("mcp-protocol-version").filter(|version| !VERSIONS.contains(version)) {
        return unread(&known, UNSUPPORTED_VERSION, "This endpoint does not speak that revision of MCP.", Some(json!({"supported": VERSIONS, "requested": plain(version, 32)})));
    }
    if request.header("mcp-method").is_some_and(|named| named != method) {
        return unread(&known, HEADER_MISMATCH, "The Mcp-Method header names another method than the message.", None);
    }
    if request.header("mcp-name").is_some_and(|named| params.get("name").and_then(Value::as_str) != Some(named)) {
        return unread(&known, HEADER_MISMATCH, "The Mcp-Name header names something else than the message.", None);
    }
    let Some(id) = id else {
        // A notification: nothing is answered.
        return Response::empty().status(202).into();
    };
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list(access, &client, request.header("agent-tool-exposure"))),
        "tools/call" => tools::call(shared, access, &client, &params),
        "events/list" => Ok(events::list(shared)),
        "events/poll" => events::poll(shared, access, &client, &params),
        "events/stream" => match events::stream(shared, access, &client, &id, &params) {
            Ok(stream) => return stream,
            Err(fail) => Err(fail),
        },
        "events/subscribe" => webhooks::subscribe(shared, access, &client, &params),
        "events/unsubscribe" => webhooks::unsubscribe(shared, access, &client, &params),
        _ => Err(Fail::rpc(METHOD_NOT_FOUND, "This endpoint has no such method. It serves tools and events.")),
    };
    match result {
        Ok(result) => Response::json(200, &message(&id, ("result", result))).into(),
        Err(Fail::Rpc { code, message: text, data }) => Response::json(200, &message(&id, ("error", error(code, &text, data)))).into(),
        Err(Fail::Tool { message: text, .. }) => Response::json(200, &message(&id, ("error", error(INTERNAL, &text, None)))).into(),
        Err(Fail::Http(response)) => refused(access, response).into(),
    }
}

fn initialize(params: &Value) -> Value {
    let version = params.get("protocolVersion").and_then(Value::as_str).filter(|version| VERSIONS.contains(version)).unwrap_or(FALLBACK);
    json!({
        "protocolVersion": version,
        // Only what is served: tools, and events by the extension and under the name earlier drafts gave it.
        "capabilities": {"tools": {"listChanged": false}, "extensions": {events::EXTENSION: {}}, "events": {}},
        "serverInfo": {"name": "agent", "title": "Agent", "version": env!("CARGO_PKG_VERSION")},
        "instructions": INSTRUCTIONS,
    })
}
