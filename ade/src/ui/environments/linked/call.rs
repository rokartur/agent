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

#[cfg(test)]
mod tests {
    use super::super::model::tests::link;
    use super::*;

    #[test]
    fn the_link_the_agent_meant() {
        let named = |id: &str, environment: &str, label: &str, own: &str| LinkView { id: id.into(), environment: environment.into(), label: label.into(), own_label: own.into(), ..link() };
        let links = [named("l1", "env-studio", "Studio", "Mac Studio"), named("l2", "env-build", "Build box", "ci-runner"), named("l3", "env-l1", "l1", ""), named("l9", "env-x", "Łódź", "")];
        let found = |name| link_named(&links, name).map(|link| link.id.as_str());
        assert_eq!([found("l2"), found("env-studio"), found("l1"), found("L2")], [Some("l2"), Some("l1"), Some("l1"), None], "an id wins over a name");
        assert_eq!([found("build BOX"), found(" mac studio "), found("CI-RUNNER"), found("Laptop"), found("")], [Some("l2"), Some("l1"), Some("l2"), None, None]);
        assert_eq!([found("Łódź"), found("łódź")], [Some("l9"), None], "letters outside ASCII match only as written");
    }
}
