//! Group a new fork or managed session once, when its source first becomes known.
//! A side chat is part of its source. Subagents are transcript events, not managed sessions.

use super::{SessionMeta, Store, Value, json};

fn assign(meta: &mut SessionMeta, group: &str) -> bool {
    let Some(sidebar) = meta.extra.entry("sidebar").or_insert_with(|| json!({})).as_object_mut() else { return false };
    sidebar.remove("groupRemoved");
    sidebar.insert("group".into(), group.into());
    true
}

impl Store {
    pub fn thread_groups_enabled(&self) -> bool {
        self.user["sidebar"]["threadGroupsEnabled"] == true
    }

    /// An existing group needs only the new record. A new group needs both records and the device preference.
    pub(super) fn group_new_thread(&self, meta: &mut SessionMeta, previous: Option<&SessionMeta>) -> Option<(SessionMeta, Value)> {
        if meta.side || (meta.forked_from.is_empty() && meta.parent.is_empty()) || !self.thread_groups_enabled() {
            return None;
        }
        let source = if meta.forked_from.is_empty() { &meta.parent } else { &meta.forked_from };
        if source == &meta.id || previous.is_some_and(|prior| !prior.forked_from.is_empty() || !prior.parent.is_empty()) {
            return None;
        }
        if meta.extra.get("sidebar").is_some_and(|view| view["groupRemoved"] == true || view["group"].is_string()) {
            return None;
        }
        let mut parent = self.session(source)?;
        if parent.side || parent.private || parent.archived || (parent.coordinator && meta.forked_from.is_empty()) {
            return None;
        }
        let mut groups = match &self.user["sidebar"]["threadGroups"] {
            Value::Null => Vec::new(),
            Value::Array(items) => items.clone(),
            _ => return None,
        };
        if let Some(group) = parent.extra.get("sidebar").and_then(|view| view["group"].as_str())
            && groups.iter().any(|entry| entry["id"] == group)
        {
            assign(meta, group);
            return None;
        }
        if self.locked(&["sidebar", "threadGroups"]) {
            return None;
        }
        let id = format!("thread-{}", meta.id);
        if groups.iter().any(|entry| entry["id"] == id) || !assign(&mut parent, &id) || !assign(meta, &id) {
            return None;
        }
        groups.push(json!({"id": id, "name": crate::sidebar::title(&parent)}));
        Some((parent, Value::Array(groups)))
    }
}
