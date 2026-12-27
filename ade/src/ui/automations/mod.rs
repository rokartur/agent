//! Schedules, workflows and background tasks (`automations-*.ts*`, `session-workflows.tsx`).

mod dialogs;
mod editor;
pub mod labs;
pub mod model;
pub mod parts;
pub mod session_workflows;
pub mod tasks;
#[cfg(test)]
pub mod tests;
mod webhooks;
mod workflows;

pub use workflows::WorkflowsPage;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::nav::{Go, Page, go};

/// Settings → Scheduled tasks. A new task starts in `project` with the command `agent`, or in `session`.
pub fn settings_page(project: Option<String>, agent: Vec<String>, session: Option<tasks::OpenSession>, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = format!("{} {}", project.as_deref().unwrap_or_default(), session.as_ref().map_or("", |session| &session.id));
    let page = window.use_keyed_state(gpui_kit::SharedString::from(format!("scheduled tasks {of}")), cx, |_, cx| cx.new(|cx| tasks::ScheduledTasks::new(project, agent, session, cx)));
    page.read(cx).clone().into_any_element()
}

/// Settings → Labs → Workflows.
pub fn workflow_labs(window: &mut Window, cx: &mut App) -> AnyElement {
    let labs = window.use_keyed_state("workflow labs", cx, |window, cx| cx.new(|cx| labs::WorkflowLabs::new(window, cx)));
    labs.read(cx).clone().into_any_element()
}

fn open_workflows(window: &mut Window, cx: &mut App) {
    go(Go::Page(Page::Workflows), window, cx);
}
