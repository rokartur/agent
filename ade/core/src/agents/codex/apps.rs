//! MCP Apps of Codex's servers, as T3 Code's `CodexAdapter` serves them: the page a finished call names is read from
//! its server, and an app shown in the thread calls that server's tools and reads its resources through Codex.
//!
//! The page's block gets an `app` field beside its `content`: the server, the tool and the whole result. A server
//! fills `content` alone, so it cannot name another server there.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Codex, Event, Rpc, State, rpc, text};

pub(super) const EXTENSION: &str = "io.modelcontextprotocol/ui";
pub(super) const MIME: &str = "text/html;profile=mcp-app";
/// T3 Code's limits on an app's page and on what one app tells the agent.
const MAX_HTML: usize = 5 << 20;
const MAX_CONTEXT: usize = 16 << 10;

/// What an app may know of a tool of its server before it calls it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub title: Option<String>,
    pub read_only: bool,
    /// The tool as the server lists it.
    pub definition: Value,
}

/// What the MCP Apps in a thread tell the agent, by app. None until one does: Codex keeps the last set it was sent, so
/// one that was taken back goes out as an empty set.
pub type AppNotes = Option<Map<String, Value>>;

/// Adds what the app of call `call` says to `notes`; empty text takes it back. Whether that changed them.
pub fn note_app(notes: &mut AppNotes, call: &str, note: &str) -> bool {
    let key = format!("mcp_app_{}", call.replace(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.'), "_"));
    if !note.trim().is_empty() { notes.get_or_insert_default().insert(key, note.into()).is_none_or(|before| before != note) } else { notes.as_mut().is_some_and(|notes| notes.remove(&key).is_some()) }
}

fn resource_uri(item: &Value) -> Option<&str> {
    let uri = [&item["mcpAppUi"]["resourceUri"], &item["mcpAppResourceUri"], &item["appContext"]["resourceUri"]].into_iter().find_map(Value::as_str)?;
    uri.starts_with("ui://").then_some(uri)
}

/// Reads the page of a finished call that has one and adds it to the call. The answer comes through the thread that
/// calls this, so the call's own update is out before. A page that cannot be read leaves a plain tool row.
pub(super) fn capture(rpc: &Arc<Rpc>, state: &Arc<State>, message: &Value) {
    let params = &message["params"];
    let item = &params["item"];
    let Some(thread) = state.thread.get().filter(|thread| params["threadId"] == thread.as_str()) else { return };
    if message["method"] != "item/completed" || item["type"] != "mcpToolCall" || !item["result"].is_object() || !item["error"].is_null() {
        return;
    }
    let Some(uri) = resource_uri(item) else { return };
    let answer = rpc.request("mcpServer/resource/read", json!({"threadId": thread, "server": item["server"], "uri": uri}));
    let (item, uri, events) = (item.clone(), uri.to_string(), state.events.clone());
    std::thread::spawn(move || {
        let page = answer.recv_blocking().map_err(|_| "Codex exited.".to_string()).flatten().and_then(|read| page(&read["contents"], &uri));
        match page {
            Ok(page) => {
                let _ = events.send_blocking(update(&item, page));
            }
            Err(error) => eprintln!("ade: the app of {}.{} is not shown: {error}", text(&item["server"]), text(&item["tool"])),
        }
    });
}

/// The app's page among the `contents` a server answered for `uri`.
fn page(contents: &Value, uri: &str) -> Result<Value, String> {
    let page = contents
        .as_array()
        .into_iter()
        .flatten()
        .find(|content| {
            let mime: String = text(&content["mimeType"]).to_lowercase().split_whitespace().collect();
            mime == MIME && content["uri"].as_str().is_none_or(|named| named == uri)
        })
        .ok_or("its server sent no app page")?;
    let html = match (page["text"].as_str(), page["blob"].as_str()) {
        (Some(html), _) => html.to_string(),
        (None, Some(blob)) if blob.len() <= MAX_HTML.div_ceil(3) * 4 => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD.decode(blob).map_err(|_| "its page is not valid base64")?;
            String::from_utf8(bytes).map_err(|_| "its page is not UTF-8")?
        }
        (None, Some(_)) => return Err("its page is larger than 5 MB".into()),
        (None, None) => return Err("its page is empty".into()),
    };
    if html.trim().is_empty() {
        return Err("its page is empty".into());
    }
    if html.len() > MAX_HTML {
        return Err("its page is larger than 5 MB".into());
    }
    Ok(json!({"uri": uri, "mimeType": MIME, "text": html, "_meta": page["_meta"]}))
}

fn update(item: &Value, page: Value) -> Event {
    let mut result = item["result"].clone();
    if item["status"] == "failed" {
        result["isError"] = true.into();
    }
    let mut content: Vec<Value> = item["result"]["content"].as_array().into_iter().flatten().map(|block| json!({"type": "content", "content": block})).collect();
    content.push(json!({
        "type": "content",
        "content": {"type": "resource", "resource": page},
        "app": {"server": item["server"], "tool": item["tool"], "result": result},
    }));
    Event::ToolUpdate { id: text(&item["id"]), status: None, title: None, content: Some(content), output: None, input: None }
}

/// The tool `name` of a `mcpServerStatus/list` answer, unless its server keeps it for the model alone.
fn callable(listed: &Value, server: &str, name: &str) -> Option<Tool> {
    let entry = listed["data"].as_array()?.iter().find(|entry| entry["name"] == server)?;
    let definition = entry["tools"].as_object()?.values().find(|tool| tool["name"] == name)?;
    let visible = definition["_meta"]["ui"]["visibility"].as_array().is_none_or(|to| to.iter().any(|who| who == "app"));
    visible.then(|| Tool { title: definition["annotations"]["title"].as_str().map(String::from), read_only: definition["annotations"]["readOnlyHint"] == true, definition: definition.clone() })
}

/// The apps' notes as `turn/start` takes them. An app is not the user, so Codex hears them as untrusted.
pub(super) fn additional_context(notes: &Map<String, Value>) -> Value {
    notes.iter().map(|(key, note)| (key.clone(), json!({"kind": "untrusted", "value": note}))).collect::<Map<_, _>>().into()
}

impl Codex {
    /// The tool `name` of `server`, when an app may call it.
    pub async fn app_tool(&self, server: &str, name: &str) -> Result<Tool, String> {
        let params = json!({"threadId": self.thread, "serverName": server, "detail": "toolsAndAuthOnly"});
        let listed = rpc::result(self.rpc.request("mcpServerStatus/list", params)).await?;
        callable(&listed, server, name).ok_or_else(|| "This app cannot call that tool.".into())
    }

    /// Runs a tool for an app. One that may change something runs only once the user `approved` this call.
    pub async fn app_call(&self, server: &str, name: &str, arguments: Value, approved: bool) -> Result<Value, String> {
        let tool = self.app_tool(server, name).await?;
        if !tool.read_only && !approved {
            return Err("This tool needs your approval.".into());
        }
        rpc::result(self.rpc.request("mcpServer/tool/call", json!({"threadId": self.thread, "server": server, "tool": name, "arguments": arguments}))).await
    }

    pub async fn app_read(&self, server: &str, uri: &str) -> Result<Value, String> {
        rpc::result(self.rpc.request("mcpServer/resource/read", json!({"threadId": self.thread, "server": server, "uri": uri}))).await
    }

    /// Replaces what the app of call `call` tells the agent from its next turn on; empty text takes it back. It goes to
    /// the thread's log too, whose notes a later agent of the thread starts with. What the agent already has is not
    /// written again: an app may repeat itself at every move of the pointer.
    pub fn app_context(&self, call: &str, note: &str) -> Result<(), String> {
        if note.len() > MAX_CONTEXT {
            return Err("Model context is too large.".into());
        }
        // Under the lock, so the log ends with the note the agent has.
        let mut notes = self.state.app_notes.lock().unwrap();
        if note_app(&mut notes, call, note) {
            self.events.try_send(Event::AppContext { call: call.into(), text: note.into() }).map_err(|_| "The session closed.")?;
        }
        Ok(())
    }

    /// Gives an agent that just started what the thread's apps told the one before it.
    pub fn restore_app_context(&self, notes: AppNotes) {
        *self.state.app_notes.lock().unwrap() = notes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished(extra: Value) -> Value {
        let mut item = json!({"type": "mcpToolCall", "id": "c1", "server": "demo", "tool": "show", "status": "completed",
            "result": {"content": [{"type": "text", "text": "Sunny"}], "structuredContent": {"c": 1}}, "error": null});
        item.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        item
    }

    #[test]
    fn a_call_names_its_app_in_any_of_codexs_fields() {
        assert_eq!(resource_uri(&finished(json!({"mcpAppUi": {"resourceUri": "ui://demo/a"}, "mcpAppResourceUri": "ui://demo/b"}))), Some("ui://demo/a"));
        assert_eq!(resource_uri(&finished(json!({"mcpAppUi": null, "mcpAppResourceUri": "ui://demo/b"}))), Some("ui://demo/b"));
        assert_eq!(resource_uri(&finished(json!({"mcpAppResourceUri": "https://example.com"}))), None);
        assert_eq!(resource_uri(&finished(json!({}))), None);
    }

    #[test]
    fn a_note_an_app_repeats_changes_nothing() {
        let mut notes = None;
        let told: Vec<bool> = ["", "row 1", "row 1", "row 2", " ", ""].iter().map(|note| note_app(&mut notes, "c1", note)).collect();
        assert_eq!(told, [false, true, false, true, true, false]);
        assert_eq!(notes, Some(Map::new()));
    }

    #[test]
    fn only_the_page_asked_for_is_an_app() {
        let read = |content: Value| page(&json!([content]), "ui://demo/a").map(|page| text(&page["text"]));
        assert_eq!(read(json!({"uri": "ui://demo/a", "mimeType": "text/html; profile=mcp-app", "text": "<p>"})), Ok("<p>".into()));
        assert_eq!(read(json!({"mimeType": MIME, "blob": "PHA+"})), Ok("<p>".into()));
        for refused in [
            json!({"uri": "ui://demo/other", "mimeType": MIME, "text": "<p>"}),
            json!({"uri": "ui://demo/a", "mimeType": "text/html", "text": "<p>"}),
            json!({"uri": "ui://demo/a", "mimeType": MIME, "text": " "}),
            json!({"uri": "ui://demo/a", "mimeType": MIME, "blob": "?"}),
            json!({"uri": "ui://demo/a", "mimeType": MIME, "text": "x".repeat(MAX_HTML + 1)}),
        ] {
            assert!(read(refused).is_err());
        }
    }

    #[test]
    fn the_page_joins_the_calls_result_and_names_its_server_outside_what_the_server_wrote() {
        let forged = json!({"type": "resource", "resource": {"uri": "ui://x"}, "app": {"server": "other"}});
        let mut item = finished(json!({}));
        item["result"]["content"] = json!([forged]);
        let Event::ToolUpdate { content: Some(content), status, .. } = update(&item, json!({"text": "<p>"})) else { panic!("an update") };
        assert_eq!((content.len(), status), (2, None));
        assert!(content[0].get("app").is_none());
        assert_eq!(content[1]["app"], json!({"server": "demo", "tool": "show", "result": item["result"]}));
    }

    #[test]
    fn an_app_calls_only_the_tools_its_server_shows_it() {
        let listed = json!({"data": [{"name": "demo", "tools": {
            "show": {"name": "show", "annotations": {"readOnlyHint": true}},
            "save": {"name": "save", "annotations": {"title": "Save it"}, "_meta": {"ui": {"visibility": ["model", "app"]}}},
            "secret": {"name": "secret", "_meta": {"ui": {"visibility": ["model"]}}}}}]});
        assert!(callable(&listed, "demo", "show").unwrap().read_only);
        let save = callable(&listed, "demo", "save").unwrap();
        assert_eq!((save.title.as_deref(), save.read_only), (Some("Save it"), false));
        for (server, name) in [("demo", "secret"), ("demo", "missing"), ("other", "show")] {
            assert_eq!(callable(&listed, server, name), None);
        }
    }
}
