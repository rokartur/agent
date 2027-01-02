//! Whether a draft's worktree is made while its first message is typed (`ade_core::workspace::ahead`).

use std::path::PathBuf;

use ade_core::store::{Layers, SessionMeta, Store};
use ade_core::workspace::{ahead, fast};

/// The draft of `meta` was saved.
pub(crate) fn follow(store: &Store, meta: &SessionMeta) {
    let layers = store.layers(meta.project());
    if wanted(&layers, meta, cfg!(target_os = "macos")) {
        ahead::typed(&meta.id, store.root.clone(), PathBuf::from(meta.project()), layers);
    } else {
        ahead::abandon(&meta.id);
    }
}

fn wanted(layers: &Layers, meta: &SessionMeta, clones: bool) -> bool {
    let typed = !meta.draft.trim().is_empty() || !meta.draft_attachments.is_empty();
    typed && !clones && fast::enabled(layers) && crate::ipc::pending_worktree(meta) && super::valid_id(&meta.id).is_ok()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn only_a_typed_first_message_of_a_worktree_thread_with_the_setting_on_makes_one() {
        let on = Layers { user: json!({"fastWorktreeCheckout": true}), ..Layers::default() };
        let mut meta = SessionMeta { id: "draft".into(), cwd: "/repo".into(), draft: "Fix".into(), ..SessionMeta::default() };
        meta.extra.insert("worktree_on_prompt".into(), json!(true));
        assert!(wanted(&on, &meta, false));
        assert!(!wanted(&on, &meta, true), "macOS clones its checkouts");
        assert!(!wanted(&Layers::default(), &meta, false), "the setting is off");
        let locked = Layers { policy: json!({"fastWorktreeCheckout": false}), ..on.clone() };
        assert!(!wanted(&locked, &meta, false), "the policy turned it off");
        assert!(!wanted(&on, &SessionMeta { draft: " ".into(), ..meta.clone() }, false));
        assert!(wanted(&on, &SessionMeta { draft: String::new(), draft_attachments: vec!["a.png".into()], ..meta.clone() }, false));
        meta.extra.insert("worktree_on_prompt".into(), Value::Bool(false));
        assert!(!wanted(&on, &meta, false), "the thread works in the project itself");
    }
}
