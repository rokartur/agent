//! A plugin's current display is scoped to the live local connection.
//! Only a change notification crosses the event bus. The data goes to
//! authorized app windows through the command, never into Record or a log.

use std::sync::Mutex;

use ade_core::agents;
use ade_core::event::{Event, PluginStatus};
use ade_core::store::{SessionMeta, Store};
use tauri::State;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_unrestricted_persistent_server_can_supply_labels() {
        let local = SessionMeta { command: vec!["agent".into(), "serve".into()], ..SessionMeta::default() };
        assert!(allowed(&local, ""));
        assert!(!allowed(&local, "normal"));
        assert!(!allowed(&SessionMeta { private: true, ..local.clone() }, ""));
        assert!(!allowed(&SessionMeta { max_mode: "plan".into(), ..local.clone() }, ""));
        for args in ["agent acp", "agent serve --on other", "agent serve --private-cwd /tmp", "agent serve --no-session"] {
            let command = args.split_whitespace().map(str::to_owned).collect();
            assert!(!allowed(&SessionMeta { command, ..local.clone() }, ""), "{args}");
        }
    }

    #[test]
    fn a_plugin_update_never_claims_a_sequence_number_or_enters_a_transcript() {
        let plugin = |name: &str| Event::PluginStatus { plugins: vec![PluginStatus { plugin: name.into(), ..PluginStatus::default() }] };
        let mut update = None;
        let batch = [plugin("first"), Event::Replay, plugin("second"), Event::AgentText { text: "ok".into() }];
        let records = batch.into_iter().filter_map(|event| separate(event, &mut update)).collect::<Vec<_>>();
        assert_eq!(records, [Event::Replay, Event::AgentText { text: "ok".into() }]);
        assert_eq!(update.as_ref().unwrap()[0].plugin, "second");
        let transfer = ade_core::event::ThreadTransfer::from_status(&serde_json::json!({"maxMode":"ask"}));
        assert!(transfer.active());
        for event in [Event::Link { up: false }, Event::Replay, Event::TransferChanged { transfer }] {
            assert!(separate(plugin("old"), &mut update).is_none());
            assert!(separate(event, &mut update).is_some());
            assert_eq!(update, Some(Vec::new()));
        }
    }
}
