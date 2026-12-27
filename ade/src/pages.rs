//! The web pages over a window (`ade_host::view`): browser tabs, rendered HTML and the sign-in pages, each in the
//! system's own web view.

use std::path::Path;

use ade_host::view::{Act, Spec};
use gpui_kit::App;

pub fn open(_: Spec, answer: async_channel::Sender<Result<(), String>>, _: &mut App) {
    let _ = answer.try_send(Err("Web pages are not built yet.".into()));
}

pub fn act(_: &str, _: Act, _: &mut App) {}

pub fn forget_profile(_: &Path) {}
