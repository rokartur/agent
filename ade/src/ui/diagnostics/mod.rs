//! Diagnostics, traces, resources, the doctor and feedback (`diagnostics-*.ts*`, `doctor-*.ts`, `host-pressure*.ts*`).

use std::rc::Rc;

use gpui_kit::{AnyElement, App, Window};

/// The sessions on this computer whose agents use much of it (`useHostPressure`): the sidebar marks their rows.
pub fn pressed_sessions(_: &App) -> Vec<String> {
    Vec::new()
}

/// Force stops the turn, the second, of a session; the sidebar asks first.
pub type Stop = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

/// The footer's sign that this computer or a linked one runs low, with what helps; None while all is well
/// (`HostWarnings`). `titles` names the sessions the sidebar knows.
pub fn host_warnings(_titles: &dyn Fn(&str) -> Option<String>, _stop: Stop, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}
