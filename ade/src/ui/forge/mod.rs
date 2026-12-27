//! Pull requests and issues (`forge-*.ts*`, `conversation-panel.tsx`, `thread-links.tsx`).

mod data;
mod drafts;
mod links_model;
mod model;
mod parts;
mod tracker_model;

use super::nav::{Forge, PullRequest};
use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Forge.
    ForgePage(kind: Forge, session: String, project: String, at: Option<PullRequest>)
);
unbuilt!(
    /// The pull request of a session's branch, in the right panel.
    PullRequestPanel(session: String)
);
unbuilt!(
    /// The pull requests and issues linked to a session.
    LinkedItems(session: String)
);
