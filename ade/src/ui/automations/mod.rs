//! Schedules, workflows and background tasks (`automations-*.ts*`, `session-workflows.tsx`).

mod editor;
pub mod model;
pub mod parts;
pub mod tasks;
mod webhooks;

use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Workflows.
    WorkflowsPage(project: Option<String>)
);
