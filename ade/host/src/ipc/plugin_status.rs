//! A plugin's current display is scoped to the live local connection.
//! Only a change notification crosses the event bus. The data goes to
//! authorized app windows through the command, never into Record or a log.

use std::sync::Mutex;

use crate::shell::State;
use ade_core::agents;
use ade_core::event::{Event, PluginStatus};
use ade_core::store::{SessionMeta, Store};

use super::Sessions;

fn allowed(meta: &SessionMeta, policy_max: &str) -> bool {
    !meta.private
        && meta.max_mode.is_empty()
        && policy_max.is_empty()
        && meta.remote_cwd().is_none()
        && super::transfer::stored(meta).is_none()
        && agents::attaches(&meta.command)
        && agents::attach::host(&meta.command).is_none()
        && !meta.command.iter().any(|arg| matches!(arg.as_str(), "--no-session" | "--private-cwd"))
}

/// A single intake batch only publishes the last value. Dropping the
/// connection or resetting the mirror also retires its displayed labels.
pub(super) fn separate(event: Event, update: &mut Option<Vec<PluginStatus>>) -> Option<Event> {
    match event {
        Event::PluginStatus { plugins } => {
            *update = Some(plugins);
            None
        }
        Event::Replay | Event::Link { up: false } | Event::Handoff { .. } | Event::Started { private: true, .. } => {
            *update = Some(Vec::new());
            Some(event)
        }
        Event::TransferChanged { ref transfer } if transfer.active() => {
            *update = Some(Vec::new());
            Some(event)
        }
        _ => Some(event),
    }
}

pub(super) fn replace(store: &Store, id: &str, live: &super::Live, mut next: Vec<PluginStatus>) -> bool {
    if !next.is_empty() && !store.session(id).is_some_and(|meta| allowed(&meta, &store.policy.max_mode)) {
        next.clear();
    }
    let mut previous = live.plugins.lock().unwrap();
    if *previous == next {
        return false;
    }
    *previous = next;
    true
}

#[tauri::command]
pub fn session_plugin_status(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Vec<PluginStatus> {
    let store = store.lock().unwrap();
    if !store.session(&id).is_some_and(|meta| allowed(&meta, &store.policy.max_mode)) {
        return Vec::new();
    }
    let all = sessions.live.lock().unwrap();
    all.get(&id).map(|live| live.plugins.lock().unwrap().clone()).unwrap_or_default()
}
