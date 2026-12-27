//! The panel of a phone or simulator, in the right panel or floating over the chat (`device-*.ts*`).

use super::unbuilt::unbuilt;

unbuilt!(
    /// The device of a session.
    Device(session: String, floating: bool)
);
