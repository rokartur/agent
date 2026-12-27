//! The panel of a phone or simulator, in the right panel or floating over the chat (`device-*.ts*`).

use super::unbuilt::unbuilt;

unbuilt!(
    /// The device of a session.
    Device(session: String, floating: bool)
);

/// Whether the device of a session floats over its chat: one an agent opened does until the user docks or closes it
/// (`device-presentation.ts`).
pub fn floats(_session: &str, _: &mut gpui_kit::App) -> bool {
    false
}

/// The user floats it, or docks or closes it.
pub fn float(_session: &str, _floating: bool, _: &mut gpui_kit::App) {}
