//! Settings reads history without creating a conversation or offering file and terminal access.
use super::{Arc, Event, METHOD_NOT_FOUND, Rpc, Stored, event, json, rpc, stored, supports};
use std::collections::HashSet;

struct Reader(Arc<Rpc>);
impl Drop for Reader {
    fn drop(&mut self) {
        self.0.kill();
    }
}

pub struct Listing {
    pub sessions: Vec<Stored>,
    pub events: Vec<Event>,
    pub can_delete: bool,
}

/// A missing selection lists the project. An explicit selection rechecks membership before replay.
pub async fn browse(command: &[String], env: &[(String, String)], cwd: &str, selection: Option<&str>) -> Result<(Vec<Stored>, Vec<Event>), String> {
    let listing = manage(command, env, cwd, selection, false, false).await?;
    Ok((listing.sessions, listing.events))
}

/// A deletion is supported only when explicitly advertised for the selected project.
pub async fn manage(command: &[String], env: &[(String, String)], cwd: &str, selection: Option<&str>, remove: bool, preview: bool) -> Result<Listing, String> {
    if remove && selection.is_none() {
        return Err("Choose a session to delete.".into());
    }
    let (rpc, stdout) = Rpc::spawn(command, cwd, env)?;
    let guard = Reader(Arc::new(rpc));
    let rpc = &guard.0;
    let reader = rpc.clone();
    let (send, events) = async_channel::unbounded();
    let selected = selection.map(str::to_owned);
    let loading = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let active = loading.clone();
    std::thread::spawn(move || {
        rpc::read(&reader, stdout, &send, |msg| {
            if let Some(id) = msg.get("id") {
                let _ = reader.respond(id, Err((METHOD_NOT_FOUND, "History is read-only.".into())));
                return None;
            }
            let params = &msg["params"];
            if active.load(std::sync::atomic::Ordering::Acquire) && msg["method"] == "session/update" && params["sessionId"].as_str() == selected.as_deref() {
                return event(&params["update"]);
            }
            None
        });
    });
    let info = super::initialize(rpc, json!({}), preview).await?;
    let caps = &info["agentCapabilities"];
    if !supports(caps, "session/list") {
        return Err("The agent does not offer session/list.".into());
    }
    let mut list = Vec::new();
    let mut ids = HashSet::new();
    let mut pages = HashSet::new();
    let mut params = json!({"cwd":cwd});
    loop {
        let page = rpc::result(rpc.request("session/list", params.clone())).await?;
        list.extend(stored(&page).into_iter().filter(|s| s.cwd == cwd && !s.id.is_empty() && ids.insert(s.id.clone())));
        let Some(next) = page["nextCursor"].as_str().filter(|s| !s.is_empty()) else { break };
        if !pages.insert(next.to_owned()) {
            return Err("The agent repeated a history page.".into());
        }
        params["cursor"] = json!(next);
    }
    let can_delete = caps["sessionCapabilities"]["delete"].is_object();
    let Some(id) = selection else { return Ok(Listing { sessions: list, events: vec![], can_delete }) };
    if !ids.contains(id) {
        return Err(format!("Unknown session {id}"));
    }
    if remove {
        if !can_delete {
            return Err("The agent does not offer session/delete.".into());
        }
        rpc::result(rpc.request("session/delete", json!({"sessionId":id}))).await?;
        list.retain(|row| row.id != id);
        return Ok(Listing { sessions: list, events: vec![], can_delete });
    }
    for method in ["session/load", "session/resume"] {
        if !supports(caps, method) {
            return Err(format!("The agent does not offer {method}."));
        }
    }
    loading.store(true, std::sync::atomic::Ordering::Release);
    rpc::result(rpc.request("session/load", json!({"sessionId":id,"cwd":cwd,"mcpServers":[]}))).await?;
    loading.store(false, std::sync::atomic::Ordering::Release);
    let mut rows = Vec::new();
    while let Ok(row) = events.try_recv() {
        if !matches!(row, Event::Error { .. }) {
            rows.push(row);
        }
    }
    Ok(Listing { sessions: list, events: rows, can_delete })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::agents::tests::block_on;
    #[test]
    fn delete_requires_explicit_capability_and_project_membership() {
        let script = r#"
read a
echo '{"id":1,"result":{"protocolVersion":2,"agentCapabilities":{"sessionCapabilities":{"list":{}}}}}'
read b
echo '{"id":2,"result":{"sessions":[{"cwd":".","sessionId":"own"},{"cwd":"/other","sessionId":"foreign"}]}}'
read c
case "$c" in *session/delete*own*|*own*session/delete*) echo '{"id":3,"result":{}}' ;; *) exit 1 ;; esac
"#;
        let command = |script: String| vec!["sh".into(), "-c".into(), script];
        let plain = command(script.into());
        let enabled = command(script.replace(r#""list":{}"#, r#""list":{},"delete":{}"#));
        let delete = |cmd: &[String], id: &str| block_on(manage(cmd, &[], ".", Some(id), true, true));
        assert!(matches!(delete(&plain,"own"),Err(e) if e.contains("does not offer")));
        assert!(matches!(delete(&enabled,"foreign"),Err(e) if e.contains("Unknown session")));
        let result = delete(&enabled, "own").unwrap();
        assert!(result.can_delete && result.sessions.is_empty() && result.events.is_empty());
    }
}
