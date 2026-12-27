//! Diagnostics, traces, resources, the doctor and feedback (`diagnostics-*.ts*`, `doctor-*.ts`, `host-pressure*.ts*`).

mod doctor;
mod doctor_model;
pub mod feedback;
pub mod model;
mod otlp;
mod page;
pub(crate) mod parts;
pub mod pressure;
mod pressure_model;
mod resources;
mod settings;
mod traces;
pub mod triage;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

pub use pressure::{Stop, host_warnings, pressed_sessions};
pub use settings::settings_page;

/// Settings → Diagnostics → Processes and traces. It scrolls by itself.
pub fn details_page(window: &mut Window, cx: &mut App) -> AnyElement {
    window.use_keyed_state("diagnostics-details", cx, |window, cx| page::DiagnosticsPage::new(window, cx)).into_any_element()
}
