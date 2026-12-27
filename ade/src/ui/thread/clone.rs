//! The clone of a conversation's project while it is not done (`cloneBannerFor`, `cloneSendBlockReason`).

use ade_host::project_sources::{CloneSnapshot, clone::Phase};
use gpui_kit::SharedString;

use crate::ui::projects::toasts;

/// What the banner says, and what can be done about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Clone {
    pub path: String,
    pub started_at: u64,
    pub title: SharedString,
    pub description: SharedString,
    pub failed: bool,
    pub running: bool,
    /// The action is to cancel it, else to try again.
    pub cancels: bool,
    /// Why a message has to wait: None while the clone runs, as it goes out once the checkout is there.
    pub reason: Option<SharedString>,
}

pub fn of(clones: &[CloneSnapshot], project: &str) -> Option<Clone> {
    let clone = clones.iter().find(|clone| clone.path == project)?;
    let banner = toasts::banner(clone)?;
    let running = clone.phase == Phase::Running;
    Some(Clone {
        path: clone.path.clone(),
        started_at: clone.started_at,
        title: banner.title.into(),
        description: banner.description.into(),
        failed: banner.tone == toasts::Tone::Error,
        running,
        cancels: banner.cancels,
        reason: (!running).then(|| "Repository not cloned".into()),
    })
}
