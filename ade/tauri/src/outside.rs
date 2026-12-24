//! Files and links in the system's own app for them.

use std::ffi::OsStr;

/// Opens `what` in the app the system has for it. That app stays open after Agent quits, so it gets none of CEF's sockets
/// and files.
pub(crate) fn open(what: impl AsRef<OsStr>) -> std::io::Result<()> {
    #[cfg(unix)]
    ade_core::prepare_spawn();
    open::that_detached(what)
}
