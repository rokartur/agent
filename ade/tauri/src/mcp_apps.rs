//! MCP Apps in the thread: where their pages are kept, and what a shown app may ask of its MCP server.
//!
//! The session log cuts a tool call to 64 KiB and an app's page is often larger, so the page and the call's whole
//! result go to a file of the blob store and the log names it. An app's requests go through the session's running
//! agent, which holds the connection to the server; only Codex offers that. Agent starts none for an app.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::agents::Agent;
use ade_core::event::Event;
use ade_core::store::{Store, write_json};
use serde_json::{Value, json};
use tauri::{AppHandle, State};

const UNSUPPORTED: &str = "This thread's agent cannot run MCP app requests.";

fn folder(blobs: &Path) -> PathBuf {
    blobs.join("mcp-apps")
}

/// Moves the page of each app in `event` out to `blobs`. An app that cannot be kept leaves its call a plain row.
pub fn keep(blobs: &Path, mut event: Event) -> Event {
    if let Event::ToolUpdate { content: Some(content), .. } = &mut event {
        content.retain_mut(|block| match block["app"].is_object() && block["content"]["resource"]["text"].is_string() {
            true => save(blobs, block).inspect_err(|error| eprintln!("ade: an MCP app was not saved: {error}")).is_ok(),
            false => true,
        });
    }
    event
}

fn save(blobs: &Path, block: &mut Value) -> Result<(), String> {
    let page = json!({"html": block["content"]["resource"]["text"], "result": block["app"]["result"]});
    let name = crate::linked_hosts::secret::digest(&page.to_string());
    let path = folder(blobs).join(format!("{name}.json"));
    if !path.is_file() {
        std::fs::create_dir_all(folder(blobs)).map_err(|error| error.to_string())?;
        write_json(&path, &page)?;
    }
    if let Some(resource) = block["content"]["resource"].as_object_mut() {
        resource.remove("text");
    }
    if let Some(app) = block["app"].as_object_mut() {
        app.remove("result");
        app.insert("document".into(), name.into());
    }
    Ok(())
}

fn read(blobs: &Path, document: &str) -> Result<Value, String> {
    if document.len() != 64 || !document.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("This is not a saved app.".into());
    }
    ade_core::store::read_json(&folder(blobs).join(format!("{document}.json")))?.ok_or_else(|| "The app's page is no longer on this computer.".into())
}

/// The page and the call's result that the log of a session names as `document`.
#[tauri::command]
pub async fn mcp_app_stored(store: State<'_, Mutex<Store>>, document: String) -> Result<Value, String> {
    let blobs = store.lock().unwrap().blobs();
    tauri::async_runtime::spawn_blocking(move || read(&blobs, &document)).await.map_err(|error| error.to_string())?
}

/// What the app may know of its server's tool `name`; an error when it may not call it.
#[tauri::command]
pub async fn mcp_app_tool(app: AppHandle, id: String, server: String, name: String) -> Result<Value, String> {
    let agent = crate::ipc::running_agent(&app, &id)?;
    let Agent::Codex(codex) = &*agent else { return Err(UNSUPPORTED.into()) };
    let tool = codex.app_tool(&server, &name).await?;
    Ok(json!({"title": tool.title, "readOnly": tool.read_only, "tool": tool.definition}))
}

/// Runs a tool of the app's server. `approved` says the user agreed to this call; without it only a read-only one runs.
#[tauri::command]
pub async fn mcp_app_call(app: AppHandle, id: String, server: String, name: String, arguments: Value, approved: bool) -> Result<Value, String> {
    let agent = crate::ipc::running_agent(&app, &id)?;
    let Agent::Codex(codex) = &*agent else { return Err(UNSUPPORTED.into()) };
    codex.app_call(&server, &name, arguments, approved).await
}

#[tauri::command]
pub async fn mcp_app_read(app: AppHandle, id: String, server: String, uri: String) -> Result<Value, String> {
    let agent = crate::ipc::running_agent(&app, &id)?;
    let Agent::Codex(codex) = &*agent else { return Err(UNSUPPORTED.into()) };
    codex.app_read(&server, &uri).await
}

/// Replaces what the app of call `call` tells the agent with each message from the next one on, until `/clear`,
/// which ends it for good: the app's page stays above it, and what it says there is refused.
#[tauri::command]
pub async fn mcp_app_context(app: AppHandle, id: String, call: String, text: String) -> Result<(), String> {
    let agent = crate::ipc::running_agent(&app, &id)?;
    let Agent::Codex(codex) = &*agent else { return Err(UNSUPPORTED.into()) };
    crate::ipc::app_heard(&app, &id, &call)?;
    codex.app_context(&call, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(content: Value) -> Event {
        Event::ToolUpdate { id: "c1".into(), status: None, title: None, content: Some(serde_json::from_value(content).unwrap()), output: None, input: None }
    }

    #[test]
    fn a_large_page_is_kept_whole_beside_the_log() {
        let blobs = tempfile::tempdir().unwrap();
        let html = format!("<p>{}</p>", "x".repeat(1 << 20));
        let result = json!({"content": [], "structuredContent": {"rows": "y".repeat(100_000)}});
        let block = json!({"type": "content", "content": {"type": "resource", "resource": {"uri": "ui://demo/a", "text": html}}, "app": {"server": "demo", "tool": "show", "result": result}});
        let Event::ToolUpdate { content: Some(kept), .. } =
            ade_core::event::bound(keep(blobs.path(), update(json!([block.clone(), {"type": "content", "content": {"type": "text", "text": "Sunny"}}]))))
        else {
            panic!("an update")
        };
        assert_eq!(kept.len(), 2);
        assert!(kept[0]["content"]["resource"].get("text").is_none() && kept[0]["app"].get("result").is_none());
        let document = kept[0]["app"]["document"].as_str().unwrap();
        assert_eq!(read(blobs.path(), document).unwrap(), json!({"html": html, "result": result}));
        keep(blobs.path(), update(json!([block])));
        assert_eq!(std::fs::read_dir(folder(blobs.path())).unwrap().filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|end| end == "json")).count(), 1);
    }

    #[test]
    fn only_a_digest_names_a_saved_app() {
        let blobs = tempfile::tempdir().unwrap();
        std::fs::write(blobs.path().join("secret.json"), "{}").unwrap();
        for document in ["../secret", "", "a", &"g".repeat(64), &"a".repeat(64)] {
            assert!(read(blobs.path(), document).is_err(), "{document}");
        }
    }

    #[test]
    fn an_app_that_cannot_be_kept_leaves_a_plain_call() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let block = json!({"type": "content", "content": {"type": "resource", "resource": {"text": "<p>"}}, "app": {"server": "demo"}});
        let Event::ToolUpdate { content: Some(kept), .. } = keep(file.path(), update(json!([block]))) else { panic!("an update") };
        assert!(kept.is_empty());
    }
}
