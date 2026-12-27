//! Schedules, workflows and background tasks (`automations-*.ts*`, `session-workflows.tsx`).

pub mod model;

use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Workflows.
    WorkflowsPage(project: Option<String>)
);
