//! Diagnostics, traces, resources, the doctor and feedback (`diagnostics-*.ts*`, `doctor-*.ts`, `host-pressure*.ts*`).

use gpui_kit::App;

/// The sessions on this computer whose agents use much of it (`useHostPressure`): the sidebar marks their rows.
pub fn pressed_sessions(_: &App) -> Vec<String> {
    Vec::new()
}
