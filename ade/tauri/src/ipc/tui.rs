//! A terminal view borrows the session's PTY. Closing a view never kills the agent.
use super::{Sessions, command_of, require_unarchived};
use ade_core::{
    agents::{self, Agent},
    store::Store,
    terminal::{Activity, Terminal},
};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) fn attach(app: &AppHandle, id: &str) -> Result<Arc<Terminal>, String> {
    let sessions = app.state::<Sessions>();
    let live = sessions.live.lock().unwrap().get(id).cloned().ok_or("The session is inactive.")?;
    let terminal = match live.agent.lock().unwrap().as_deref() {
        Some(Agent::Terminal(tui)) => tui.terminal(),
        _ => return Err("This session does not have a terminal agent.".into()),
    };
    live.tui_watcher.call_once(|| {
        let weak = Arc::downgrade(&terminal);
        let source = Arc::downgrade(&live);
        let handle = app.clone();
        let id = id.to_owned();
        let changes = terminal.changed();
        tauri::async_runtime::spawn(async move {
            let mut active = false;
            loop {
                {
                    let Some(term) = weak.upgrade() else { break };
                    let exited = term.exit_status().is_some();
                    let state = term.activity();
                    let busy = !exited && state == Activity::Working;
                    if active != busy || state == Activity::Done || exited {
                        let sessions = handle.state::<Sessions>();
                        let mut store = handle.state::<Mutex<Store>>().inner().lock().unwrap();
                        let Some(live) = source.upgrade() else { break };
                        if !sessions.live.lock().unwrap().get(&id).is_some_and(|s| Arc::ptr_eq(s, &live)) {
                            break;
                        }
                        if !busy && (active || state == Activity::Done) {
                            term.mark_read();
                            if !sessions.is_shown(&id)
                                && let Some(mut meta) = store.session(&id)
                            {
                                meta.unread = true;
                                meta.updated = ade_core::store::now_ms();
                                meta.worked = meta.updated;
                                let _ = store.save_session(meta);
                            }
                        }
                        active = busy;
                        drop(store);
                        let _ = handle.emit("session-progress", &id);
                    }
                    if exited {
                        break;
                    }
                }
                if changes.recv().await.is_err() {
                    break;
                }
            }
        });
    });
    Ok(terminal)
}

/// The provider, session id, workspace and account come only from the indexed session.
pub(super) fn restart(app: &AppHandle, id: &str, action: &str) -> Result<(), String> {
    let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
    let sessions = app.state::<Sessions>();
    let mut meta = store.session(id).ok_or("This session is closed.")?;
    require_unarchived(&meta)?;
    let command = command_of(&meta);
    let abilities = agents::abilities(&command);
    if !abilities.in_terminal || meta.remote_host().is_some() || meta.private || store.running().contains(id) {
        return Err("Choose an inactive local terminal agent.".into());
    }
    let live = sessions.live.lock().unwrap().get(id).cloned().ok_or("This agent is not connected.")?;
    if !live.agent.lock().unwrap().as_deref().is_some_and(Agent::tui_exited) {
        return Err("Exit the terminal program before restarting it.".into());
    }
    match action {
        "restart" => crate::providers::require_enabled(&store, &command, meta.project())?,
        "chat" => {
            let chat = abilities.chat.filter(|_| !meta.agent_session.is_empty()).ok_or("This agent has no resumable chat.")?;
            crate::providers::require_enabled(&store, &chat, meta.project())?;
            meta.command = chat;
            meta.handoff = false;
            meta.extra.insert("terminal_replay".into(), serde_json::json!(meta.agent_session));
            store.save_session(meta)?;
        }
        _ => return Err("Choose Restart or Resume in chat.".into()),
    }
    sessions.forget(id);
    Ok(())
}
