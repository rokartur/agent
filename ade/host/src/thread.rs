//! The thread's commands: a stored session's records, as the transcript draws them, and the links in them.

use std::path::Path;
use std::sync::Mutex;

use crate::shell::{AppHandle, State};
use ade_core::agents;
use ade_core::document::{is_document, local_file};
use ade_core::event::{self, Event, Record};
use ade_core::store::{self, Store};
use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct Transcript {
    pub previous_session: Option<String>,
    pub records: Vec<Record>,
    /// The `seq` the thread showed when it was last left: the "new since your last visit" line goes after it.
    pub seen: Option<u64>,
    /// The composer's text when the session was last left, or the prompt a rewind took back.
    pub draft: String,
    pub draft_attachments: Vec<String>,
    /// Intent only. The CLI's one-use confirmation never leaves the live window.
    pub draft_fresh: bool,
    pub worktree_setup: Vec<String>,
    pub setup_status: Option<String>,
    pub served: bool,
    pub working: bool,
    /// Enter sends the prompt; otherwise mod+Enter does.
    pub enter_sends: bool,
    pub hidden_skills: Vec<String>,
    /// Visibility follows the current project, including a managed policy.
    pub tool_calls: store::ToolCalls,
    /// The command line of the session's agent, `agent acp` when it stores none.
    pub command: Vec<String>,
}

/// The records of session `id`, without those a rewind retired.
#[tauri::command]
pub fn session_records(store: State<Mutex<Store>>, sessions: State<crate::ipc::Sessions>, id: String) -> Result<Transcript, String> {
    let store = store.lock().unwrap();
    // The id names a file under the store, so only an indexed session's log is read.
    let meta = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
    let working = store.running().contains(&id);
    let settings = store.settings(Some(meta.project()));
    let command = crate::ipc::command_of(&meta);
    let records = sessions.shown_records(&store, &meta)?;
    let served = agents::attaches(&crate::ipc::launch_of(&store, &meta).0);
    Ok(Transcript {
        previous_session: crate::ipc::previous::source(&store, &meta).map(|previous| previous.id),
        records,
        seen: meta.seen,
        draft_fresh: fresh_draft(&meta),
        draft: meta.draft,
        draft_attachments: meta.draft_attachments,
        worktree_setup: meta.worktree_setup,
        setup_status: meta.extra.get("setup_status").and_then(Value::as_str).map(String::from),
        served,
        working,
        enter_sends: settings.enter_sends,
        hidden_skills: settings.hidden_skills,
        tool_calls: settings.tool_calls,
        command,
    })
}

/// Remembers `seq` as the last record session `id`'s thread showed, when the thread is left.
#[tauri::command]
pub fn mark_seen(store: State<Mutex<Store>>, id: String, seq: u64) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    if meta.seen == Some(seq) {
        return Ok(());
    }
    meta.seen = Some(seq);
    store.save_session(meta)
}

#[tauri::command]
pub fn rename_session(store: State<Mutex<Store>>, id: String, title: String) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
    meta.title = title;
    store.save_session(meta)
}

/// The files of session `id`'s folder, for the composer's `@` menu.
#[tauri::command]
pub async fn session_files(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<String>, String> {
    let cwd = store.lock().unwrap().session(&id).ok_or_else(|| format!("no thread {id}"))?.cwd;
    ade_core::files::list(Path::new(&cwd))
}

/// An image attachment as a data URL, for its preview in a prompt's row; None for any other file.
#[tauri::command]
pub async fn attachment_preview(store: State<'_, Mutex<Store>>, path: String) -> Result<Option<String>, String> {
    let blobs = store.lock().unwrap().blobs();
    // Only the store's own attachments: a stored prompt must not read any file the window names.
    let path = ade_core::workspace::canonicalize(&path).map_err(|error| error.to_string())?;
    if !path.starts_with(ade_core::workspace::canonicalize(&blobs).map_err(|error| error.to_string())?) {
        return Ok(None);
    }
    // No agent takes an AVIF as a picture, so it is not among theirs, but the window draws it.
    let avif = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("avif"));
    let Some(mime) = ade_core::prompt::image_mime(&path.to_string_lossy()).or(avif.then_some("image/avif")) else { return Ok(None) };
    if path.metadata().map_err(|error| error.to_string())?.len() > 10 << 20 {
        return Ok(None);
    }
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
}

/// A restored large attachment is read a piece at a time. Older clients must never receive a truncated copy.
pub fn draft_bytes(path: &str, offset: Option<u64>) -> Result<Vec<u8>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let failed = |error| format!("Cannot reopen this attachment ({error}). Attach it again.");
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let limit = match offset {
        Some(offset) => {
            file.seek(SeekFrom::Start(offset)).map_err(failed)?;
            crate::client_access::uploads::MAX_CHUNK_BYTES as u64
        }
        None => {
            let limit = crate::client_access::uploads::MAX_FILE_BYTES;
            if file.metadata().map_err(failed)?.len() > limit {
                return Err("Update Agent to reopen this large attachment.".into());
            }
            limit
        }
    };
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

/// A stored upload is private to the draft that references it. A restored preview must not upload it twice.
#[tauri::command]
pub async fn draft_attachment(store: State<'_, Mutex<Store>>, sessions: State<'_, crate::ipc::Sessions>, id: String, path: String, offset: Option<u64>) -> Result<tauri::ipc::Response, String> {
    {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or("This thread is closed.")?;
        if !meta.draft_attachments.contains(&path) {
            return Err("This file is no longer in the draft.".into());
        }
        if meta.private {
            let bytes = sessions.uploads.read(&id, &path)?;
            let chunk = if let Some(at) = offset {
                let start = usize::try_from(at).map_err(|_| "Invalid file offset.")?.min(bytes.len());
                &bytes[start..bytes.len().min(start + crate::client_access::uploads::MAX_CHUNK_BYTES)]
            } else {
                &bytes[..]
            };
            return Ok(tauri::ipc::Response::new(chunk.to_vec()));
        }
        crate::ipc::validate_attachments(&store, std::slice::from_ref(&path))?;
    }
    draft_bytes(&path, offset).map(tauri::ipc::Response::new)
}

const DRAFT_FRESH: &str = "draft_fresh";

fn fresh_draft(meta: &store::SessionMeta) -> bool {
    !meta.private && meta.extra.get(DRAFT_FRESH).and_then(Value::as_bool) == Some(true)
}

fn set_fresh_draft(meta: &mut store::SessionMeta, fresh: bool) {
    // Store::save_session restores omitted extension fields from the previous
    // record for older clients. Clearing a previously set flag needs an explicit false.
    if !meta.private && (fresh || meta.extra.contains_key(DRAFT_FRESH)) {
        meta.extra.insert(DRAFT_FRESH.into(), Value::Bool(fresh));
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftFresh {
    pub previous: bool,
    pub value: bool,
}

#[tauri::command]
pub fn save_draft(
    app: AppHandle,
    id: String,
    draft: String,
    attachments: Option<Vec<String>>,
    previous: Option<String>,
    previous_attachments: Option<Vec<String>>,
    fresh: Option<DraftFresh>,
) -> Result<(), String> {
    let store = app.state::<Mutex<Store>>();
    let mut store = store.lock().unwrap();
    let Some(mut meta) = store.session(&id) else { return Ok(()) };
    let prior = fresh_draft(&meta);
    // Older clients edit the draft text without making a decision about /clear.
    let fresh = fresh.unwrap_or(DraftFresh { previous: prior, value: prior });
    if fresh.value && meta.private {
        return Err("Private conversations require a separate confirmation to clear.".into());
    }
    if prior == fresh.value && meta.draft == draft && attachments.as_ref().is_none_or(|paths| *paths == meta.draft_attachments) {
        return Ok(());
    }
    crate::ipc::require_unarchived(&meta)?;
    if prior != fresh.previous || previous.is_some_and(|text| text != meta.draft) || previous_attachments.is_some_and(|paths| paths != meta.draft_attachments) {
        return Err("The draft changed in another window. Copy your text, reopen this chat and merge your changes.".into());
    }
    if let Some(paths) = attachments
        && meta.draft_attachments != paths
    {
        if meta.private {
            app.state::<crate::ipc::Sessions>().save_private_draft(&id, &paths)?;
        } else {
            crate::ipc::validate_attachments(&store, &paths)?;
        }
        meta.draft_attachments = paths;
    }
    set_fresh_draft(&mut meta, fresh.value);
    meta.draft = draft;
    store.save_session(meta.clone())?;
    crate::worktrees::ahead::follow(&store, &meta);
    Ok(())
}

/// What a rewind changes from the chosen prompt on: the four choices of the CLI's /rewind.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RewindScope {
    Both,
    Conversation,
    /// The files alone; the conversation stays.
    Code,
    /// A summary takes the place of the prompt and everything after it.
    Summary,
}

/// A server owns its rewind points and file snapshots. For adapters with a local log the next
/// prompt hands the remaining context to a new agent session.
#[tauri::command]
pub async fn rewind_session(app: AppHandle, id: String, nth: usize, scope: RewindScope, expected: String) -> Result<String, String> {
    let files = matches!(scope, RewindScope::Both | RewindScope::Code);
    let store = app.state::<Mutex<Store>>();
    let sessions = app.state::<crate::ipc::Sessions>();
    let (served, prior, check) = {
        let mut store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
        if store.running().contains(&id) {
            return Err("A turn is running. Stop it before rewinding.".into());
        }
        let served = agents::attaches(&crate::ipc::launch_of(&store, &meta).0);
        if !served {
            if matches!(scope, RewindScope::Code | RewindScope::Summary) {
                return Err("Only an Agent thread can keep the conversation or summarize it.".into());
            }
            if files {
                if meta.remote_host().is_some() {
                    return Err("Rewind files only in a local ACP workspace.".into());
                }
                let root = ade_core::workspace::canonicalize(&meta.cwd).map_err(|error| error.to_string())?;
                for other in store.sessions().into_iter().filter(|s| s.id != id && s.remote_host().is_none() && (store.running().contains(&s.id) || sessions.has_live_agent(&s.id))) {
                    if ade_core::workspace::canonicalize(&other.cwd).is_ok_and(|peer| peer.starts_with(&root) || root.starts_with(peer)) || shared_checkout(&meta.cwd, &[other.cwd]) {
                        return Err("Another active thread uses this worktree. Revert and keep changes instead.".into());
                    }
                }
            }
            return rewind_local(&mut store, &sessions, meta, nth, &expected, files);
        }
        // The CLI can check its own host. It cannot see private, in-process adapters.
        let check = (files && meta.remote_host().is_none()).then(|| {
            let peers = store
                .sessions()
                .into_iter()
                .filter(|other| other.id != id && other.remote_host().is_none() && (store.running().contains(&other.id) || sessions.has_live_agent(&other.id)))
                .map(|other| other.cwd)
                .collect::<Vec<_>>();
            (meta.cwd, peers)
        });
        (meta.agent_session, meta.draft, check)
    };
    if let Some((cwd, peers)) = check
        && !peers.is_empty()
        && crate::shell::task::spawn_blocking(move || shared_checkout(&cwd, &peers)).await.map_err(|error| error.to_string())?
    {
        return Err("Another active thread uses this worktree. Revert and keep changes instead.".into());
    }
    // An older server knows only `files`, and refuses the two scopes it cannot do.
    let request = match scope {
        RewindScope::Both | RewindScope::Conversation => serde_json::json!({"method":"rewind","nth":nth,"files":files,"expected":expected}),
        RewindScope::Code => serde_json::json!({"method":"rewind","nth":nth,"scope":"code","expected":expected}),
        RewindScope::Summary => serde_json::json!({"method":"rewind","nth":nth,"scope":"summary","expected":expected}),
    };
    let reply = crate::ipc::control(&app, &id, request).await?;
    if matches!(scope, RewindScope::Code | RewindScope::Summary) {
        return Ok(reply.text);
    }
    let draft = reply.draft.ok_or("The server did not return the prompt. Check the conversation before trying again.")?;
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("The original thread was closed.")?;
    if meta.agent_session != served {
        return Err("The active thread changed during the rewind. Reopen the original thread.".into());
    }
    if meta.draft == prior {
        restore_prompt(&mut meta, draft, Vec::new());
    } else {
        meta.stash.push(draft);
    }
    store.save_session(meta)?;
    Ok(reply.text)
}

/// Ends "Summarize from here" while the model still writes. The conversation stays as it is, and so do the session's
/// children and pull request watches, which a Stop of its turn would end.
#[tauri::command]
pub fn cancel_rewind(app: AppHandle, id: String) -> Result<(), String> {
    crate::ipc::cancel_one(&app.state::<crate::ipc::Sessions>(), &id)
}

fn shared_checkout(cwd: &str, peers: &[String]) -> bool {
    let root = |path: &str| {
        let path = ade_core::workspace::canonicalize(path).ok()?;
        path.ancestors().find(|dir| dir.join(".git").exists()).map(Path::to_owned)
    };
    root(cwd).is_some_and(|tree| peers.iter().any(|peer| root(peer).as_ref() == Some(&tree)))
}

fn restore_prompt(meta: &mut store::SessionMeta, text: String, attachments: Vec<String>) {
    if !meta.draft.is_empty() && meta.draft != text {
        meta.stash.push(std::mem::take(&mut meta.draft));
    }
    set_fresh_draft(meta, false);
    meta.draft = text;
    meta.draft_attachments = attachments;
}

fn rewind_local(store: &mut Store, sessions: &crate::ipc::Sessions, mut meta: store::SessionMeta, nth: usize, expected: &str, files: bool) -> Result<String, String> {
    let id = meta.id.clone();
    let (mut log, records) = store.open_session(&id)?;
    let next = records.last().map_or(0, |record| record.seq + 1);
    let visible = event::retire(records);
    let (from, text, attachments) = visible
        .iter()
        .filter_map(|record| match &record.event {
            Event::User { text, attachments } => Some((record.seq, text, attachments)),
            _ => None,
        })
        .nth(nth)
        .ok_or_else(|| format!("no prompt {nth}"))?;
    if text != expected {
        return Err("The conversation changed. Select the prompt again.".into());
    }
    let mut append = || log.append(&[Record { seq: next, at: store::now_ms(), event: Event::Rewind { from } }]);
    if files {
        let paths = visible.iter().filter(|r| r.seq >= from).filter_map(|r| if let Event::Wrote { path, .. } = &r.event { Some(path.as_str()) } else { None }).collect::<Vec<_>>();
        sessions.rewind_acp_files(&id, Path::new(&meta.cwd), &paths, append)?;
    } else {
        append()?;
    }
    sessions.forget(&id);
    // A native checkpoint belongs to a completed SDK run. A steering message inside a run,
    // a switch between providers or an older log must use the exact surviving transcript.
    let previous = visible.iter().rev().find(|r| r.seq < from && matches!(&r.event, Event::User { .. } | Event::TurnEnd { .. } | Event::Handoff { .. }));
    let restore = previous
        .filter(|r| meta.command == crate::providers::grok::COMMAND && matches!(&r.event,Event::TurnEnd{stop_reason,..} if stop_reason=="end_turn"))
        .and_then(|r| meta.extra.get("grok_runs")?.as_array()?.iter().find(|entry| entry["session"] == meta.agent_session && entry["seq"] == r.seq))
        .cloned();
    let pi = previous
        .filter(|r| meta.command == ["pi", "--mode", "rpc"] && matches!(&r.event,Event::TurnEnd{stop_reason,..} if stop_reason=="end_turn"))
        .and_then(|r| meta.extra.get("pi_runs")?.as_array()?.iter().find(|entry| entry["session"] == meta.agent_session && entry["seq"] == r.seq))
        .cloned();
    // Copilot copies the conversation up to the prompt, so its earlier sessions stay whole and can be copied from too.
    let copilot = previous
        .filter(|r| ade_core::agents::copilot::speaks(&meta.command) && matches!(&r.event,Event::TurnEnd{stop_reason,..} if stop_reason=="end_turn"))
        .and_then(|r| meta.extra.get("copilot_runs")?.as_array()?.iter().find(|entry| entry["seq"] == r.seq))
        .cloned();
    if let Some(copilot) = copilot {
        meta.extra.insert("copilot_fork".into(), copilot);
        meta.agent_session.clear();
        meta.handoff = false;
    } else if let Some(pi) = pi {
        // Fork at the original native boundary. Never truncate the source file.
        meta.extra.insert("pi_fork".into(), pi);
        meta.agent_session.clear();
        meta.handoff = false;
    } else if let Some(restore) = restore {
        meta.extra.insert("grok_restore".into(), restore);
        meta.handoff = false;
    } else {
        if meta.extra.contains_key("grok_restore") {
            meta.extra.insert("grok_restore".into(), Value::Null);
        }
        meta.agent_session.clear();
        meta.handoff = true;
    }
    restore_prompt(&mut meta, text.clone(), attachments.clone());
    store.save_session(meta)?;
    Ok("Rewound the conversation".into())
}

/// Opens a link from session `id`'s thread: a web or mail link in the browser, a document in its app, any other file
/// that exists only in its folder. `ade://session/` links the window opens itself.
#[tauri::command]
pub async fn open_link(store: State<'_, Mutex<Store>>, id: String, url: String) -> Result<(), String> {
    if ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme)) {
        return crate::media::open_target(url.as_ref(), false);
    }
    let session = store.lock().unwrap().session(&id).ok_or_else(|| format!("no thread {id}"))?;
    let cwd = crate::files::local_folder(&session)?;
    open_local(&url, &cwd.to_string_lossy())
}

/// Opens a link a terminal in `cwd` printed, as `open_link` opens one from a thread.
#[tauri::command]
pub async fn open_terminal_link(cwd: String, url: String) -> Result<(), String> {
    if url.starts_with("https://") || url.starts_with("http://") {
        return crate::media::open_target(url.as_ref(), false);
    }
    open_local(&url, &cwd)
}

fn open_local(url: &str, cwd: &str) -> Result<(), String> {
    let Some(path) = local_file(url, cwd) else { return Ok(()) };
    crate::media::open_target(path.as_os_str(), !is_document(&path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::agents::copilot::{ACP, COMMAND};
    use serde_json::json;

    #[test]
    fn a_copilot_thread_rewinds_to_a_copy_of_its_conversation_and_an_older_one_to_the_transcript() {
        let rewound = |command: Vec<String>| {
            let home = tempfile::tempdir().unwrap();
            let mut store = Store::open(home.path()).unwrap();
            let runs = json!([{"seq": 2, "session": "before", "run": "run-1"}, {"seq": 5, "session": "now", "run": "run-2"}]);
            let mut meta = store::SessionMeta { id: "s".into(), cwd: home.path().to_string_lossy().into_owned(), command, agent_session: "now".into(), ..Default::default() };
            meta.extra.insert("copilot_runs".into(), runs);
            store.save_session(meta.clone()).unwrap();
            let user = |text: &str| Event::User { text: text.into(), attachments: Vec::new() };
            let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
            let events = [user("first"), Event::TurnStart, end(), user("second"), Event::TurnStart, end()];
            let records: Vec<_> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 1, event }).collect();
            store.open_session("s").unwrap().0.append(&records).unwrap();
            rewind_local(&mut store, &Default::default(), meta, 1, "second", false).unwrap();
            let meta = store.session("s").unwrap();
            let fork = crate::ipc::launch_of(&store, &meta).1.copilot_fork;
            (meta.agent_session, meta.handoff, fork)
        };
        assert_eq!(rewound(COMMAND.map(str::to_string).to_vec()), (String::new(), false, Some(("before".to_string(), "run-1".to_string()))));
        assert_eq!(rewound(ACP.map(str::to_string).to_vec()), (String::new(), true, None));
    }
}
