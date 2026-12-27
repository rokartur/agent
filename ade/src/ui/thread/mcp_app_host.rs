//! The host side of an MCP App's JSON-RPC bridge, after T3 Code's packages/client-runtime/src/mcpApps/host.ts
//! (`mcp-app-host.ts`). An app can show its call's input and result, send the user's text to the thread, open a link,
//! save files and go full screen, each only as the frame decides (a click in the app, the user's confirmation). Agent is
//! not the MCP client of the agent's servers: the server's tools, its resources and the model's context are there only
//! when the agent passes the app's requests on.
//!
//! The bridge holds no page and calls nothing: `receive` says what to do, and the frame answers a request it did with
//! `settle`.

use ade_host::local_page::McpAppCsp;
use serde_json::{Map, Value, json};

use super::mcp_app::{PROTOCOL_VERSION, csp_json, resource_bytes};

const MAX_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_PENDING_REQUESTS: usize = 16;
const MAX_DOWNLOAD_NAME: usize = 120;
/// Why a request the user did not allow failed. A download answers it as a result, not as an error.
pub const DECLINED: &str = "Declined by the user.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    Bytes(Vec<u8>),
    /// The address its server reads it from.
    Uri(String),
}

/// A file the app asks to save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub contents: Contents,
}

/// What an app asks the frame to do; the frame answers with `Bridge::settle`.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Link(String),
    Message(String),
    Mode(String),
    Save(Vec<Download>),
    Tool {
        name: String,
        arguments: Value,
    },
    Read(String),
    /// Replaces what the app tells the agent with the next message; empty text takes it back.
    Context(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Post(Value),
    Do(Value, Ask),
    Height(f64),
    /// The app asks to be closed.
    Close,
    /// The app wrapped up after `teardown`.
    Down,
}

/// Why the user or the frame turned a request down, or how it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Refused(String),
    Failed(String),
}

struct ToolCall {
    arguments: Value,
    result: Option<Value>,
}

pub struct Bridge {
    /// The origins the app declared, already filtered, which it may read back from the initialize answer.
    csp: Option<McpAppCsp>,
    version: String,
    /// The agent passes the app's requests on to its server.
    connected: bool,
    initialized: bool,
    disposed: bool,
    call: Option<ToolCall>,
    call_sent: bool,
    /// The requests the frame has not settled yet, whether each is a download.
    pending: Vec<(Value, bool)>,
    sent_context: Option<Value>,
    app_modes: Option<Vec<String>>,
}

const TEARDOWN: &str = "ade-host-teardown";

fn notification(method: &str, params: Value) -> Out {
    Out::Post(json!({"jsonrpc": "2.0", "method": method, "params": params}))
}

fn respond(id: &Value, result: Value) -> Out {
    Out::Post(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn fail(id: &Value, code: i32, message: &str) -> Out {
    Out::Post(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
}

fn is_content_block(block: &Value) -> bool {
    let has = |value: &Value, fields: &[&str]| fields.iter().all(|field| value[*field].is_string());
    match block["type"].as_str() {
        Some("text") => has(block, &["text"]),
        Some("image" | "audio") => has(block, &["data", "mimeType"]),
        Some("resource_link") => has(block, &["uri", "name"]),
        Some("resource") => has(&block["resource"], &["uri"]) && (has(&block["resource"], &["text"]) || has(&block["resource"], &["blob"])),
        _ => false,
    }
}

/// The MCP Apps SDK rejects a whole notification over one field it does not accept: null for an absent field (Codex sends
/// `_meta: null`), or a block MCP does not define, such as an image whose bytes were stripped.
fn normalize(result: &Value) -> Value {
    let content: Vec<&Value> = result["content"].as_array().map(|blocks| blocks.iter().filter(|block| is_content_block(block)).collect()).unwrap_or_default();
    let mut clean = Map::from_iter([("content".to_string(), json!(content))]);
    if result["isError"] == true {
        clean.insert("isError".into(), true.into());
    }
    for key in ["structuredContent", "_meta"] {
        if result[key].is_object() {
            clean.insert(key.into(), result[key].clone());
        }
    }
    Value::Object(clean)
}

/// A name the user's file system takes, from the file's own or the end of its address.
fn download_name(uri: &Value, name: &Value) -> String {
    let last = uri.as_str().and_then(|uri| uri.split(['?', '#']).next()?.split('/').rfind(|part| !part.is_empty()));
    let raw = name.as_str().filter(|name| !name.trim().is_empty()).or(last).unwrap_or("download");
    let safe: String = raw.chars().map(|char| if "\\/:*?\"<>|".contains(char) || char < ' ' { '-' } else { char }).take(MAX_DOWNLOAD_NAME).collect();
    if safe.is_empty() { "download".into() } else { safe }
}

fn downloads(contents: &Value) -> Option<Vec<Download>> {
    let read = |entry: &Value| {
        let embedded = entry["type"] == "resource";
        let source = if embedded { &entry["resource"] } else { entry };
        let contents = if embedded { Contents::Bytes(resource_bytes(source)?) } else { Contents::Uri(entry["uri"].as_str().filter(|_| entry["type"] == "resource_link")?.into()) };
        Some(Download { name: download_name(&source["uri"], &source["name"]), contents })
    };
    contents.as_array().filter(|entries| !entries.is_empty())?.iter().map(read).collect()
}

/// The words of a message's text blocks, or None when one is not text.
fn texts(blocks: &[&Value]) -> Option<Vec<String>> {
    blocks.iter().map(|block| block["text"].as_str().filter(|_| block["type"] == "text").map(String::from)).collect()
}

impl Bridge {
    pub fn new(csp: Option<McpAppCsp>, version: String, connected: bool) -> Bridge {
        Bridge { csp, version, connected, initialized: false, disposed: false, call: None, call_sent: false, pending: Vec::new(), sent_context: None, app_modes: None }
    }

    /// One message the app posted; the caller has already checked that it came from the app's document. `context` is what
    /// the host tells the app about where it shows, now.
    pub fn receive(&mut self, message: &Value, context: &Value) -> Vec<Out> {
        if self.disposed || message["jsonrpc"] != "2.0" {
            return Vec::new();
        }
        let id = Some(&message["id"]).filter(|id| id.is_string() || id.is_number());
        let method = message["method"].as_str();
        if message.to_string().len() > MAX_MESSAGE_BYTES {
            return id.filter(|_| method.is_some()).map(|id| fail(id, -32600, "Message too large.")).into_iter().collect();
        }
        let empty = json!({});
        let params = if message["params"].is_object() { &message["params"] } else { &empty };
        match (method, id) {
            (Some(method), Some(id)) => vec![self.request(id, method, params, context)],
            (Some(method), None) => self.heard(method, params, context),
            (None, Some(id)) if *id == TEARDOWN && (message.get("result").is_some() || message.get("error").is_some()) => {
                self.disposed = true;
                vec![Out::Down]
            }
            _ => Vec::new(),
        }
    }

    fn ask(&mut self, id: &Value, ask: Ask) -> Out {
        if self.pending.len() >= MAX_PENDING_REQUESTS {
            return fail(id, -32000, "Too many requests in flight.");
        }
        self.pending.push((id.clone(), matches!(ask, Ask::Save(_))));
        Out::Do(id.clone(), ask)
    }

    /// The answer to a request the frame did or turned down.
    pub fn settle(&mut self, id: &Value, result: Result<Value, Refusal>) -> Vec<Out> {
        let Some(at) = self.pending.iter().position(|(pending, _)| pending == id) else { return Vec::new() };
        let (_, download) = self.pending.remove(at);
        if self.disposed {
            return Vec::new();
        }
        vec![match result {
            Ok(result) => respond(id, result),
            Err(Refusal::Refused(_)) if download => respond(id, json!({"isError": true})),
            Err(Refusal::Refused(message) | Refusal::Failed(message)) => fail(id, -32000, if message.trim().is_empty() { "Request failed." } else { &message }),
        }]
    }

    fn request(&mut self, id: &Value, method: &str, params: &Value, context: &Value) -> Out {
        match method {
            "ui/initialize" => {
                self.app_modes = params["appCapabilities"]["availableDisplayModes"].as_array().map(|modes| modes.iter().filter_map(Value::as_str).map(String::from).collect());
                self.sent_context = Some(context.clone());
                // No permissions: the frame's sandbox grants none, whatever the app asks for.
                let sandbox = self.csp.as_ref().map_or_else(|| json!({}), |csp| json!({ "csp": csp_json(csp) }));
                let mut capabilities = json!({"openLinks": {}, "logging": {}, "message": {"text": {}}, "downloadFile": {}, "sandbox": sandbox});
                if self.connected {
                    capabilities["serverTools"] = json!({});
                    capabilities["serverResources"] = json!({});
                    capabilities["updateModelContext"] = json!({"text": {}, "structuredContent": {}});
                }
                respond(id, json!({"protocolVersion": PROTOCOL_VERSION, "hostInfo": {"name": "ade", "version": self.version}, "hostCapabilities": capabilities, "hostContext": context}))
            }
            "ping" => respond(id, json!({})),
            "ui/open-link" => match params["url"].as_str().filter(|url| ["http://", "https://"].iter().any(|scheme| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))) {
                Some(url) => self.ask(id, Ask::Link(url.into())),
                None => fail(id, -32602, "Only http(s) links can be opened."),
            },
            "ui/message" => {
                // The SDK sends an array of content blocks; the spec's text shows one block.
                let blocks: Vec<&Value> = params["content"].as_array().map_or_else(|| vec![&params["content"]], |blocks| blocks.iter().collect());
                match texts(&blocks).filter(|texts| params["role"] == "user" && !texts.is_empty()).map(|texts| texts.join("\n").trim().to_string()) {
                    None => fail(id, -32602, "Only text messages from the user role are supported."),
                    Some(text) if text.is_empty() => fail(id, -32602, "ui/message needs non-empty text."),
                    Some(text) => self.ask(id, Ask::Message(text)),
                }
            }
            "ui/request-display-mode" => {
                let current = &context["displayMode"];
                let offered = |mode: &str| {
                    context["availableDisplayModes"].as_array().is_some_and(|modes| modes.iter().any(|offered| offered == mode))
                        && self.app_modes.as_ref().is_none_or(|modes| modes.iter().any(|known| known == mode))
                };
                // A mode the host lacks, or the app did not declare, keeps the current one, which the answer names.
                match params["mode"].as_str().filter(|mode| offered(mode) && current != mode) {
                    Some(mode) => self.ask(id, Ask::Mode(mode.into())),
                    None => respond(id, json!({ "mode": current })),
                }
            }
            "ui/download-file" => match downloads(&params["contents"]) {
                Some(files) => self.ask(id, Ask::Save(files)),
                None => fail(id, -32602, "ui/download-file needs embedded resources or resource links."),
            },
            // What Agent leaves to the agent's MCP client, which the app would otherwise reach through the host.
            "tools/call" | "resources/read" | "ui/update-model-context" if !self.connected => {
                fail(id, -32601, &format!("{method} is not available: this agent does not connect apps to their MCP server."))
            }
            "tools/call" => {
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match params["name"].as_str().filter(|name| !name.trim().is_empty() && arguments.is_object()) {
                    Some(name) => self.ask(id, Ask::Tool { name: name.into(), arguments }),
                    None => fail(id, -32602, "tools/call needs a tool name and object arguments."),
                }
            }
            "resources/read" => match params["uri"].as_str().filter(|uri| !uri.trim().is_empty()) {
                Some(uri) => self.ask(id, Ask::Read(uri.into())),
                None => fail(id, -32602, "resources/read needs a uri."),
            },
            "ui/update-model-context" => {
                let (none, structured) = (json!([]), params.get("structuredContent"));
                let content = params.get("content").unwrap_or(&none).as_array();
                let Some(content) = content.filter(|_| structured.is_none_or(Value::is_object)) else {
                    return fail(id, -32602, "Model context needs content blocks or an object of structured content.");
                };
                let Some(mut texts) = texts(&content.iter().collect::<Vec<_>>()) else { return fail(id, -32602, "Only text and structured content are supported.") };
                texts.extend(structured.map(Value::to_string));
                self.ask(id, Ask::Context(texts.join("\n")))
            }
            _ => fail(id, -32601, &format!("Method not found: {method}")),
        }
    }

    fn heard(&mut self, method: &str, params: &Value, context: &Value) -> Vec<Out> {
        match method {
            "ui/notifications/initialized" if !self.initialized => {
                self.initialized = true;
                let mut out = self.send_call();
                out.extend(self.context_changed(context));
                out
            }
            "ui/notifications/size-changed" => params["height"].as_f64().map(Out::Height).into_iter().collect(),
            "ui/notifications/request-teardown" => vec![Out::Close],
            _ => Vec::new(),
        }
    }

    fn send_call(&mut self) -> Vec<Out> {
        let Some(call) = self.call.as_ref().filter(|_| self.initialized && !self.call_sent && !self.disposed) else { return Vec::new() };
        self.call_sent = true;
        let arguments = if call.arguments.is_object() { call.arguments.clone() } else { json!({}) };
        let input = notification("ui/notifications/tool-input", json!({ "arguments": arguments }));
        std::iter::once(input).chain(call.result.as_ref().map(|result| notification("ui/notifications/tool-result", normalize(result)))).collect()
    }

    pub fn set_call(&mut self, arguments: Value, result: Option<Value>) -> Vec<Out> {
        // A running call has no result yet; only its completion may replace it.
        let known = self.call.as_ref().is_some_and(|call| call.result.is_some());
        if !self.call_sent {
            if !known {
                self.call = Some(ToolCall { arguments, result });
            }
            return self.send_call();
        }
        // The app already has this call's input; it only needs the result.
        let (Some(result), Some(call), false) = (result, &mut self.call, known || self.disposed) else { return Vec::new() };
        let out = vec![notification("ui/notifications/tool-result", normalize(&result))];
        call.result = Some(result);
        out
    }

    /// Tells the app what changed in `context`; nothing before it finishes initializing, as it read the context from the
    /// initialize answer.
    pub fn context_changed(&mut self, context: &Value) -> Vec<Out> {
        let (Some(sent), Some(next), true, false) = (&self.sent_context, context.as_object(), self.initialized, self.disposed) else { return Vec::new() };
        let changes: Map<String, Value> = next.iter().filter(|(key, value)| sent[key.as_str()] != **value).map(|(key, value)| (key.clone(), value.clone())).collect();
        self.sent_context = Some(context.clone());
        if changes.is_empty() { Vec::new() } else { vec![notification("ui/notifications/host-context-changed", Value::Object(changes))] }
    }

    /// Asks the app to wrap up. None when it has nothing to save and may not listen yet; the caller drops the page once
    /// `Out::Down` comes or two seconds pass.
    pub fn teardown(&mut self) -> Option<Out> {
        if self.disposed || !self.initialized {
            self.disposed = true;
            return None;
        }
        Some(Out::Post(json!({"jsonrpc": "2.0", "id": TEARDOWN, "method": "ui/resource-teardown", "params": {}})))
    }

    pub fn dispose(&mut self) {
        self.disposed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(theme: &str, mode: &str) -> Value {
        json!({"theme": theme, "displayMode": mode, "availableDisplayModes": ["inline", "fullscreen"], "platform": "desktop"})
    }

    fn host(connected: bool) -> Bridge {
        Bridge::new(super::super::mcp_app::read_csp(&json!({"connectDomains": ["https://api.weather.example"]})), "0.1.0".into(), connected)
    }

    fn ask(host: &mut Bridge, id: u64, method: &str, params: Value) -> Out {
        let mut out = host.receive(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}), &context("dark", "inline"));
        assert_eq!(out.len(), 1, "{out:?}");
        out.remove(0)
    }

    fn tell(host: &mut Bridge, method: &str, params: Value) -> Vec<Out> {
        host.receive(&json!({"jsonrpc": "2.0", "method": method, "params": params}), &context("dark", "inline"))
    }

    fn initialize(host: &mut Bridge, capabilities: Value) -> Vec<Out> {
        ask(host, 0, "ui/initialize", json!({ "appCapabilities": capabilities }));
        tell(host, "ui/notifications/initialized", json!({}))
    }

    fn code(out: &Out) -> Option<i64> {
        if let Out::Post(message) = out { message["error"]["code"].as_i64() } else { None }
    }

    fn block(text: &str) -> Value {
        json!({"type": "text", "text": text})
    }

    #[test]
    fn initialize_is_answered_then_the_input_and_result_follow_once() {
        let mut host = host(false);
        assert_eq!(host.set_call(json!({"city": "Kraków"}), Some(json!({"content": [block("Sunny")]}))), []);
        let Out::Post(answer) = ask(&mut host, 1, "ui/initialize", json!({"protocolVersion": "2026-01-26"})) else { panic!("an answer") };
        assert_eq!(answer["result"]["protocolVersion"], "2026-01-26");
        assert_eq!(answer["result"]["hostInfo"], json!({"name": "ade", "version": "0.1.0"}));
        assert_eq!(answer["result"]["hostContext"], context("dark", "inline"));
        // Without an agent that connects apps it offers no tools, resources or model context, and never permissions.
        assert_eq!(
            answer["result"]["hostCapabilities"],
            json!({"openLinks": {}, "logging": {}, "message": {"text": {}}, "downloadFile": {}, "sandbox": {"csp": {"connectDomains": ["https://api.weather.example"]}}})
        );
        let sent = tell(&mut host, "ui/notifications/initialized", json!({}));
        assert_eq!(sent, [notification("ui/notifications/tool-input", json!({"arguments": {"city": "Kraków"}})), notification("ui/notifications/tool-result", json!({"content": [block("Sunny")]}))]);
        assert_eq!(tell(&mut host, "ui/notifications/initialized", json!({})), []);
    }

    #[test]
    fn null_fields_and_unknown_blocks_are_dropped() {
        let mut host = host(false);
        initialize(&mut host, json!({}));
        let sent = host.set_call(json!([]), Some(json!({"content": [block("t"), {"type": "image"}, {"type": "mystery", "text": "x"}], "structuredContent": {"time": "t"}, "_meta": null})));
        assert_eq!(
            sent,
            [notification("ui/notifications/tool-input", json!({"arguments": {}})), notification("ui/notifications/tool-result", json!({"content": [block("t")], "structuredContent": {"time": "t"}}))]
        );
    }

    #[test]
    fn a_later_result_comes_without_its_input_again() {
        let mut host = host(false);
        initialize(&mut host, json!({}));
        assert_eq!(host.set_call(json!({"city": "Oslo"}), None), [notification("ui/notifications/tool-input", json!({"arguments": {"city": "Oslo"}}))]);
        let result = |text: &str| Some(json!({"content": [block(text)]}));
        assert_eq!(host.set_call(json!({"city": "Oslo"}), result("Sunny")), [notification("ui/notifications/tool-result", json!({"content": [block("Sunny")]}))]);
        assert_eq!(host.set_call(json!({"city": "Bergen"}), result("Rain")), []);
    }

    #[test]
    fn a_message_goes_only_as_the_users_text() {
        let mut host = host(false);
        let mut send = |id: u64, params: Value| ask(&mut host, id, "ui/message", params);
        assert_eq!(send(1, json!({"role": "user", "content": block("one")})), Out::Do(1.into(), Ask::Message("one".into())));
        assert_eq!(send(2, json!({"role": "user", "content": [block("two"), block("lines")]})), Out::Do(2.into(), Ask::Message("two\nlines".into())));
        for (id, params) in
            [(3, json!({"role": "user", "content": [{"type": "image", "data": "x"}]})), (4, json!({"role": "user", "content": block("  ")})), (5, json!({"role": "assistant", "content": block("x")}))]
        {
            assert_eq!(code(&send(id, params)), Some(-32602));
        }
        assert_eq!(host.settle(&1.into(), Ok(json!({}))), [respond(&1.into(), json!({}))]);
        assert_eq!(host.settle(&2.into(), Err(Refusal::Refused(DECLINED.into()))), [fail(&2.into(), -32000, DECLINED)]);
        assert_eq!(host.settle(&2.into(), Ok(json!({}))), []);
    }

    #[test]
    fn only_web_links_open() {
        let mut host = host(false);
        for url in ["javascript:alert(1)", "file:///etc/passwd"] {
            assert_eq!(code(&ask(&mut host, 1, "ui/open-link", json!({ "url": url }))), Some(-32602));
        }
        assert_eq!(ask(&mut host, 3, "ui/open-link", json!({"url": "https://example.com/a"})), Out::Do(3.into(), Ask::Link("https://example.com/a".into())));
    }

    #[test]
    fn what_agent_does_not_offer_and_large_messages_are_refused() {
        let mut host = host(false);
        for method in ["tools/call", "resources/read", "ui/update-model-context", "ui/unknown", "sampling/createMessage"] {
            assert_eq!(code(&ask(&mut host, 1, method, json!({"name": "refresh", "uri": "ui://x"}))), Some(-32601));
        }
        assert_eq!(host.receive(&json!({"jsonrpc": "1.0", "id": 7, "method": "ping"}), &Value::Null), []);
        assert_eq!(host.receive(&json!("ping"), &Value::Null), []);
        assert_eq!(ask(&mut host, 1, "ping", json!({})), respond(&1.into(), json!({})));
        let padding = json!({"padding": "x".repeat(MAX_MESSAGE_BYTES)});
        assert_eq!(ask(&mut host, 2, "ping", padding.clone()), fail(&2.into(), -32600, "Message too large."));
        assert_eq!(tell(&mut host, "ui/notifications/size-changed", padding), []);
    }

    #[test]
    fn at_most_16_requests_are_in_flight() {
        let mut host = host(false);
        let mut send = |id: u64| ask(&mut host, id, "ui/message", json!({"role": "user", "content": block("m")}));
        assert!((1..=16).all(|id| matches!(send(id), Out::Do(..))));
        assert_eq!(send(17), fail(&17.into(), -32000, "Too many requests in flight."));
        host.settle(&4.into(), Ok(json!({})));
        assert!(matches!(ask(&mut host, 18, "ui/message", json!({"role": "user", "content": block("m")})), Out::Do(..)));
    }

    #[test]
    fn the_display_mode_changes_only_to_one_both_sides_offer() {
        let mut host = host(false);
        initialize(&mut host, json!({"availableDisplayModes": ["inline", "fullscreen"]}));
        assert_eq!(ask(&mut host, 1, "ui/request-display-mode", json!({"mode": "pip"})), respond(&1.into(), json!({"mode": "inline"})));
        assert_eq!(ask(&mut host, 2, "ui/request-display-mode", json!({"mode": "fullscreen"})), Out::Do(2.into(), Ask::Mode("fullscreen".into())));
        assert_eq!(host.context_changed(&context("light", "fullscreen")), [notification("ui/notifications/host-context-changed", json!({"theme": "light", "displayMode": "fullscreen"}))]);
        assert_eq!(host.context_changed(&context("light", "fullscreen")), []);
        initialize(&mut host, json!({"availableDisplayModes": ["inline"]}));
        assert_eq!(ask(&mut host, 3, "ui/request-display-mode", json!({"mode": "fullscreen"})), respond(&3.into(), json!({"mode": "inline"})));
    }

    #[test]
    fn no_context_change_comes_before_the_app_is_initialized() {
        assert_eq!(host(false).context_changed(&context("light", "inline")), []);
    }

    #[test]
    fn sizes_and_a_request_to_close_pass_on() {
        let mut host = host(false);
        assert_eq!(tell(&mut host, "ui/notifications/size-changed", json!({"height": 480})), [Out::Height(480.)]);
        assert_eq!(tell(&mut host, "ui/notifications/size-changed", json!({"height": "tall"})), []);
        assert_eq!(tell(&mut host, "ui/notifications/request-teardown", json!({})), [Out::Close]);
    }

    #[test]
    fn an_initialized_app_is_asked_to_wrap_up_and_a_disposed_one_hears_nothing() {
        let mut early = host(false);
        assert_eq!(early.teardown(), None);
        let mut host = host(false);
        initialize(&mut host, json!({}));
        let Some(Out::Post(request)) = host.teardown() else { panic!("a request") };
        assert_eq!(request["method"], "ui/resource-teardown");
        assert_eq!(host.receive(&json!({"jsonrpc": "2.0", "id": request["id"], "result": {}}), &Value::Null), [Out::Down]);
        assert_eq!(host.receive(&json!({"jsonrpc": "2.0", "id": 9, "method": "ping"}), &Value::Null), []);
    }

    #[test]
    fn a_connected_app_reaches_its_servers_tools_resources_and_the_models_context() {
        let mut host = host(true);
        let Out::Post(answer) = ask(&mut host, 1, "ui/initialize", json!({})) else { panic!("an answer") };
        assert!(["serverTools", "serverResources", "updateModelContext"].iter().all(|name| answer["result"]["hostCapabilities"][name].is_object()));
        assert_eq!(ask(&mut host, 1, "tools/call", json!({"name": "save", "arguments": {"a": 1}})), Out::Do(1.into(), Ask::Tool { name: "save".into(), arguments: json!({"a": 1}) }));
        assert_eq!(ask(&mut host, 2, "tools/call", json!({"name": "save"})), Out::Do(2.into(), Ask::Tool { name: "save".into(), arguments: json!({}) }));
        assert_eq!(ask(&mut host, 3, "resources/read", json!({"uri": "ui://demo/data"})), Out::Do(3.into(), Ask::Read("ui://demo/data".into())));
        assert_eq!(host.settle(&2.into(), Err(Refusal::Failed("no such tool".into()))), [fail(&2.into(), -32000, "no such tool")]);
        assert_eq!(
            ask(&mut host, 4, "ui/update-model-context", json!({"content": [block("picked 3")], "structuredContent": {"row": 3}})),
            Out::Do(4.into(), Ask::Context("picked 3\n{\"row\":3}".into()))
        );
        assert_eq!(ask(&mut host, 5, "ui/update-model-context", json!({})), Out::Do(5.into(), Ask::Context(String::new())));
        for (method, params) in [
            ("ui/update-model-context", json!({"content": [{"type": "image", "data": ""}]})),
            ("ui/update-model-context", json!({"content": "text"})),
            ("tools/call", json!({"name": "save", "arguments": []})),
            ("resources/read", json!({"uri": " "})),
        ] {
            assert_eq!(code(&ask(&mut host, 6, method, params)), Some(-32602));
        }
    }

    #[test]
    fn saved_files_get_names_a_file_system_takes() {
        let mut host = host(false);
        let contents = json!([
            {"type": "resource", "resource": {"uri": "file:///a/../report.csv?x=1", "mimeType": "text/csv", "text": "a,b"}},
            {"type": "resource", "resource": {"uri": "x", "name": "../a:b\u{0}.bin", "blob": "AAE="}},
            {"type": "resource_link", "uri": "ui://demo/full", "name": "full.csv"},
        ]);
        let file = |name: &str, contents: Contents| Download { name: name.into(), contents };
        let expected = vec![file("report.csv", Contents::Bytes(b"a,b".into())), file("..-a-b-.bin", Contents::Bytes(vec![0, 1])), file("full.csv", Contents::Uri("ui://demo/full".into()))];
        assert_eq!(ask(&mut host, 1, "ui/download-file", json!({ "contents": contents })), Out::Do(1.into(), Ask::Save(expected)));
        for contents in [json!([]), json!([block("x")]), json!([{"type": "resource", "resource": {"uri": "x", "blob": "?"}}])] {
            assert_eq!(code(&ask(&mut host, 2, "ui/download-file", json!({ "contents": contents }))), Some(-32602));
        }
        assert_eq!(host.settle(&1.into(), Err(Refusal::Refused(DECLINED.into()))), [respond(&1.into(), json!({"isError": true}))]);
    }
}
