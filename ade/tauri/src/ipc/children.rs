//! A device user, unlike an agent, may open a child from the Subagents panel.
use super::*;

fn parent_ok(parent: &SessionMeta) -> Result<(), String> {
    peers::require_target(parent)?;
    if !parent.parent.is_empty() || parent.coordinator || parent.side || transfer::stored(parent).is_some() || pending_worktree(parent) {
        return Err("Choose a top-level conversation in a local checkout.".into());
    }
    if let Some(reason) = setup_refusal(parent.extra.get("setup_status").and_then(Value::as_str)) {
        return Err(reason);
    }
    Ok(())
}

#[tauri::command]
pub fn child_sessions(store: State<Mutex<Store>>, id: String) -> Option<Vec<(String, String, bool)>> {
    let store = store.lock().unwrap();
    parent_ok(&store.session(&id)?).ok()?;
    Some(
        store
            .sessions()
            .into_iter()
            .filter(|m| m.parent == id && peers::require_target(m).is_ok())
            .map(|m| {
                let working = store.running().contains(&m.id);
                let title = ade_core::sidebar::title(&m);
                (m.id, title, working)
            })
            .collect(),
    )
}

pub(super) fn capacity(store: &Store, parent: &SessionMeta) -> Result<(), String> {
    if !parent.parent.is_empty() {
        return Err("A child session cannot start sessions of its own.".into());
    }
    if store.sessions().iter().filter(|child| child.parent == parent.id && !child.archived).count() >= 8 {
        return Err("A session runs at most 8 child sessions. Archive an idle child first.".into());
    }
    Ok(())
}

fn within_parent(mode: &str, current: &str, cap: &str, policy: &str) -> bool {
    !mode.is_empty() && event::mode_within(mode, current) && [cap, policy].iter().all(|limit| limit.is_empty() || event::mode_within(mode, limit))
}

fn check_owner(app: &AppHandle, store: &Store, parent: &SessionMeta, mode: &str) -> Result<(), String> {
    parent_ok(parent)?;
    let owner = live(app, store, &parent.id)?;
    let state = owner.state.lock().unwrap();
    let allowed = state.options.iter().find(|o| o.category == "mode").map_or("", |o| o.current.as_str());
    if !within_parent(mode, allowed, &state.max_mode, &store.policy.max_mode) {
        return Err("The parent must confirm an equal or broader permission mode first.".into());
    }
    Ok(())
}

/// A child whose access this window has to bound. The server of a session that another one started with `agent serve`
/// does that itself, from the mode its starter had.
pub(super) fn delegated(meta: &SessionMeta) -> bool {
    !meta.parent.is_empty() && !meta.side && !meta.extra.contains_key("crew_task") && !agents::attaches(&meta.command)
}

/// The recorded cap cannot widen. A later change of the parent can narrow it.
pub(super) fn check_access(app: &AppHandle, store: &Store, child: &SessionMeta, mode: &str) -> Result<(), String> {
    if !delegated(child) {
        return Ok(());
    }
    let parent = store.session(&child.parent).ok_or("Reopen the parent before continuing this subagent.")?;
    check_owner(app, store, &parent, mode)
}

pub(super) fn check_workspace(app: &AppHandle, store: &Store, child: &SessionMeta) -> Result<(), String> {
    let parent = store.session(&child.parent).filter(|m| m.project() == child.project() && m.cwd == child.cwd).ok_or("The parent workspace changed. Review the subagent again.")?;
    check_owner(app, store, &parent, &child.max_mode)?;
    capacity(store, &parent)?;
    crate::providers::require_enabled(store, &child.command, parent.project())
}

/// A live provider may change mode outside the window. Stop an in-flight child
/// before it can continue using a ceiling its parent no longer has.
pub(super) fn enforce(app: &AppHandle, store: &Store, id: &str, records: &[Record]) {
    if !records.iter().any(|r| matches!(r.event, Event::TurnStart | Event::Config { .. } | Event::Mode { .. } | Event::Handoff { .. })) {
        return;
    }
    let sessions = app.state::<Sessions>();
    let candidates: Vec<_> = sessions.live.lock().unwrap().iter().filter(|(key, v)| !v.parent.is_empty() && (key.as_str() == id || v.parent == id)).map(|(key, v)| (key.clone(), v.clone())).collect();
    for (key, child) in candidates {
        let Some(meta) = store.session(&key).filter(delegated) else { continue };
        let mode = {
            let state = child.state.lock().unwrap();
            if !state.turn.open {
                continue;
            }
            state.options.iter().find(|o| o.category == "mode").map(|o| o.current.clone()).unwrap_or_default()
        };
        if !event::mode_within(&mode, &meta.max_mode) || check_access(app, store, &meta, &mode).is_err() {
            // A simultaneous answer may have retired a request already. The stop
            // signal must still reach the turn even if that answer lost the race.
            if cancel_local(&child).is_err()
                && let Some(cancel) = child.cancel.lock().unwrap().as_ref()
            {
                let _ = cancel.stop.try_send(());
            }
        }
    }
}

#[tauri::command]
pub async fn start_child(app: AppHandle, id: String, provider: Option<String>, mode: String, review: bool, model: Option<String>, worktree: Option<bool>) -> Result<String, String> {
    let choice = provider
        .map(|key| {
            crate::providers::providers_view(app.state::<Mutex<Store>>()).providers.into_iter().find(|p| p.id == key && p.enabled && p.path.is_some()).ok_or("Choose an installed, enabled provider.")
        })
        .transpose()?;
    let child = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let parent = store.session(&id).ok_or("Choose a session first.")?;
        if !matches!(mode.as_str(), "ask" | "plan") || (review && mode != "plan") {
            return Err("Choose Plan for reviews or Plan or Ask for a subagent.".into());
        }
        check_owner(&app, &store, &parent, &mode)?;
        require_cloned(&store.root, parent.project())?;
        capacity(&store, &parent)?;
        let (command, account) = if let Some(provider) = choice {
            let account = initial_account(&store, parent.project(), &provider.command);
            (provider.command, account)
        } else {
            let command = command_of(&parent);
            // Never attach a second view to the parent's server. A new local CLI child runs over ACP.
            (if agents::attaches(&command) { vec!["agent".into(), "acp".into()] } else { command }, parent.account.clone())
        };
        if agents::attaches(&command) || command.first().is_some_and(|s| s == "terminal") || agents::attach::private_command(&command) {
            return Err("Choose an independent local agent.".into());
        }
        crate::providers::require_enabled(&store, &command, parent.project())?;
        let mut child = SessionMeta {
            id: new_id(),
            title: if review { "Review".into() } else { "Subagent".into() },
            cwd: parent.cwd.clone(),
            project: parent.project.clone(),
            parent: id,
            command,
            account,
            max_mode: mode,
            updated: store::now_ms(),
            ..SessionMeta::default()
        };
        super::allow_as(&parent, &mut child);
        if let Some(model) = model {
            if model.trim().is_empty() || model.len() > 512 || model.chars().any(char::is_control) {
                return Err("Use a valid model ID.".into());
            }
            child.extra.insert("child_model".into(), json!(model));
        }
        if !worktree.unwrap_or(false) {
            let key = child.id.clone();
            store.save_session(child)?;
            return Ok(key);
        }
        if review {
            return Err("Review the current checkout without creating a worktree.".into());
        }
        child
    };
    let project = child.project().to_owned();
    let id = child.id.clone();
    let pick = default_worktree(&app, &project).await?;
    // Use the isolated checkout path. Never inherit setup scripts, custom commands or shared files.
    new_workspace(&app, Some(WorkspaceSource::Child(Box::new(child))), project, id, pick, None, Checkout::Isolated).await
}

pub(super) fn report(app: &AppHandle, store: &Store, child: &SessionMeta, target: &Arc<Live>) -> Result<(), String> {
    let Some(parent) = store.session(&child.parent).filter(|m| parent_ok(m).is_ok()) else { return Ok(()) };
    if !target.state.lock().unwrap().turn.queued.is_empty() {
        return Ok(());
    }
    let history = app.state::<Sessions>().records(store, child)?;
    let Some(start) = history.iter().rposition(|r| matches!(r.event, Event::User { .. })) else { return Ok(()) };
    let text: String = history[start..].iter().filter_map(|r| if let Event::AgentText { text } = &r.event { Some(text.as_str()) } else { None }).collect();
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    let owner = live(app, store, &parent.id)?;
    let report = event::bound(Event::Report { session: child.id.clone(), title: ade_core::sidebar::title(child), text: text.into() });
    // A session server owns its transcript. Preserve this local card alongside the handoff prefix.
    if agents::attaches(&command_of(&parent)) {
        let (mut log, records) = store.open_session(&parent.id)?;
        log.append(&[Record { seq: records.last().map_or(0, |r| r.seq + 1), at: store::now_ms(), event: report.clone() }])?;
    }
    owner.events.try_send(report).map_err(|_| "The parent session closed before its report arrived.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delegated_permissions_are_bounded_by_parent_snapshot_live_mode_and_policy() {
        for allowed in ["plan", "ask", "auto", "full-access"] {
            assert!(within_parent("plan", allowed, "", ""));
        }
        assert!(within_parent("ask", "default", "ask", "auto"));
        for (current, cap, policy) in [("plan", "ask", ""), ("ask", "plan", ""), ("auto", "", "plan"), ("", "", ""), ("unknown", "", "")] {
            assert!(!within_parent("ask", current, cap, policy));
        }
        assert!(!within_parent("", "", "", ""));
    }

    #[test]
    fn a_child_of_an_agent_server_is_bounded_by_that_server_and_not_by_the_window() {
        let child = |command: &[&str]| SessionMeta { parent: "root".into(), command: command.iter().map(|part| part.to_string()).collect(), ..SessionMeta::default() };
        assert!(delegated(&child(&["agent", "acp"])));
        assert!(!delegated(&child(&["agent", "serve"])) && !delegated(&child(&["agent", "serve", "--on", "studio"])));
    }
}
