//! The session an agent started on a linked computer (`linked-hosts-call.ts`), and which link the agent meant.

use ade_host::linked_hosts::LinkView;

/// A session on a linked computer that a call started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedCall {
    /// The computer as the agent named it: its name here, the name it gives itself, or its id.
    pub environment: String,
    pub session: String,
}

/// The link the agent meant, as the host resolves it: an id exactly, else a name in any ASCII case.
pub fn link_named<'a>(links: &'a [LinkView], named: &str) -> Option<&'a LinkView> {
    let wanted = named.trim();
    if wanted.is_empty() {
        return None;
    }
    let by_id = links.iter().find(|link| link.id == named || link.environment == named);
    by_id.or_else(|| links.iter().find(|link| link.label.eq_ignore_ascii_case(wanted) || link.own_label.eq_ignore_ascii_case(wanted)))
}
