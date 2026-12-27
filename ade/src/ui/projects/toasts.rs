//! The clones that run on after Add project closed (`add-project-toasts.tsx`): a toast for each in the window that shows
//! the projects, and the banner over the project whose clone has not finished.

use std::collections::HashMap;
use std::time::Duration;

use ade_host::project_sources::{self as host_sources, CloneSnapshot, clone::Phase};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Task, Window};

use super::sources::{clone_name, clone_progress};
use crate::host;
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::toast_stack::{Stays, Toast, dismiss, show};
use crate::ui::nav::{Go, go, shown};

/// The key the workspace asks again under when the projects change.
pub const CLONES: &str = "clones";
/// How often running clones are asked after: git redraws its progress about this fast.
const POLL: Duration = Duration::from_millis(400);

/// Every clone the app tracks: running, failed or cancelled, and those done in the last 30 seconds.
pub fn clones(cx: &mut App) -> Held<Vec<CloneSnapshot>> {
    query::query(CLONES, host_sources::project_clones, cx)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Progress,
    Error,
    Info,
}

/// What stands over a project whose clone has not finished.
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub tone: Tone,
    pub title: String,
    pub description: String,
    /// It can be cancelled, else tried again: `cancel` and `retry`.
    pub cancels: bool,
}

pub fn banner(clone: &CloneSnapshot) -> Option<Banner> {
    let name = clone_name(clone);
    let banner = |tone, title, description, cancels| Some(Banner { tone, title, description, cancels });
    match clone.phase {
        Phase::Done => None,
        Phase::Running => banner(Tone::Progress, format!("Cloning {name}"), clone_progress(clone), true),
        Phase::Failed => banner(Tone::Error, format!("Failed to clone {name}"), clone.error.clone().unwrap_or_else(|| "The clone failed.".into()), false),
        Phase::Cancelled => banner(Tone::Info, format!("Cancelled cloning {name}"), "Retry to bring in the repository.".into(), false),
    }
}

pub fn cancel(path: String, window: &mut Window, cx: &mut App) {
    let doing = host::call(move |app| host_sources::project_clone_cancel(app, path), cx);
    act(doing, "Could not cancel the clone", window, cx);
}

pub fn retry(path: String, window: &mut Window, cx: &mut App) {
    let doing = host::call(move |app| host_sources::project_clone_retry(app, path), cx);
    act(doing, "Could not retry the clone", window, cx);
}

fn act(doing: Task<Result<CloneSnapshot, String>>, failed: &'static str, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let done = doing.await;
            let _ = cx.update(|window, cx| {
                if let Err(error) = done {
                    show(Toast::error(failed).description(error), window, cx);
                }
                query::invalidate(CLONES, cx);
            });
        })
        .detach();
}

/// Whether a clone has a toast: not while its project is in view, running or done, as the banner is there, and not after
/// it was closed, unless it then fails.
fn is_visible(clone: &CloneSnapshot, project: Option<&str>, closed_in: Option<Phase>) -> bool {
    if project == Some(clone.path.as_str()) && matches!(clone.phase, Phase::Running | Phase::Done) {
        return false;
    }
    closed_in.is_none_or(|closed| closed == Phase::Running && clone.phase == Phase::Failed)
}

fn toast(clone: &CloneSnapshot) -> Toast {
    let (name, path) = (clone_name(clone), clone.path.clone());
    match clone.phase {
        Phase::Running => Toast::loading(format!("Cloning {name}")).description(clone_progress(clone)).action("Cancel", move |_, window, cx| cancel(path.clone(), window, cx)),
        Phase::Done => Toast::success(format!("Cloned {name}"))
            .description(path.clone())
            .stays(Stays::For(Duration::from_secs(8)))
            .action("Open project", move |_, window, cx| go(Go::Project(path.clone()), window, cx)),
        Phase::Failed => Toast::error(format!("Failed to clone {name}"))
            .description(clone.error.clone().unwrap_or_else(|| "The clone failed.".into()))
            .action("Retry", move |_, window, cx| retry(path.clone(), window, cx)),
        Phase::Cancelled => Toast::info(format!("Cancelled cloning {name}")).description(path.clone()).action("Retry", move |_, window, cx| retry(path.clone(), window, cx)),
    }
}

/// One attempt at a clone: a retry starts another.
type Attempt = (String, u64);

/// Follows the clones for the toasts of a window, for as long as it is kept.
pub struct Clones {
    held: Held<Vec<CloneSnapshot>>,
    /// The toast of each project, and what it says.
    shown: HashMap<String, (SharedString, String)>,
    /// The attempts whose toast a person closed, and in which phase.
    closed: HashMap<Attempt, Phase>,
    count: usize,
    asking: Option<Task<()>>,
    _watching: [Subscription; 2],
}

impl Clones {
    pub fn new(window: &mut Window, cx: &mut Context<Clones>) -> Clones {
        let held = clones(cx);
        let place = shown(window, cx);
        let _watching = [cx.observe_in(&*held, window, |clones, _, window, cx| clones.follow(window, cx)), cx.observe_in(&place, window, |clones, _, window, cx| clones.follow(window, cx))];
        Clones { held, shown: HashMap::new(), closed: HashMap::new(), count: 0, asking: None, _watching }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Clones>) {
        let all: Vec<CloneSnapshot> = self.held.data(cx).map(|all| all.to_vec()).unwrap_or_default();
        let project = shown(window, cx).read(cx).session.clone().and_then(|id| data::session(&id, cx)).map(|session| session.project);
        for clone in &all {
            let attempt = (clone.path.clone(), clone.started_at);
            if !is_visible(clone, project.as_deref(), self.closed.get(&attempt).copied()) {
                if let Some((id, _)) = self.shown.remove(&clone.path) {
                    dismiss(&id, window, cx);
                }
                continue;
            }
            let says = format!("{} {:?} {} {}", clone.started_at, clone.phase, clone_progress(clone), clone.error.as_deref().unwrap_or_default());
            let last = self.shown.get(&clone.path);
            if last.is_some_and(|(_, last)| *last == says) {
                continue;
            }
            // A toast that is closing takes no more words, so one shown again has a new id.
            let id = last.map(|(id, _)| id.clone()).unwrap_or_else(|| {
                self.count += 1;
                format!("clone:{}:{}", clone.path, self.count).into()
            });
            let (this, phase): (Entity<Clones>, _) = (cx.entity(), clone.phase);
            let toast = toast(clone).id(id.clone()).on_close(move |_, _, cx| {
                this.update(cx, |clones, _| {
                    clones.closed.insert(attempt.clone(), phase);
                })
            });
            self.shown.insert(clone.path.clone(), (id, says));
            show(toast, window, cx);
        }
        let gone: Vec<String> = self.shown.keys().filter(|path| !all.iter().any(|clone| clone.path == **path)).cloned().collect();
        for path in gone {
            if let Some((id, _)) = self.shown.remove(&path) {
                dismiss(&id, window, cx);
            }
        }
        let is_running = all.iter().any(|clone| clone.phase == Phase::Running);
        if is_running && self.asking.is_none() {
            self.asking = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(POLL).await;
                let _ = this.update(cx, |clones, cx| {
                    clones.asking = None;
                    clones.held.update(cx, |query, cx| query.refetch(cx));
                });
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use ade_host::project_sources::clone::Stage;

    use super::*;

    fn clone(phase: Phase) -> CloneSnapshot {
        CloneSnapshot {
            path: "/p/demo".into(),
            remote_url: "https://example.com/o/demo.git".into(),
            repository: Some("o/demo".into()),
            phase,
            stage: Stage::Receiving,
            percent: Some(42),
            detail: None,
            stalled: false,
            error: (phase == Phase::Failed).then(|| "No such repository".into()),
            started_at: 1,
            ended_at: None,
        }
    }

    #[test]
    fn a_clone_in_view_or_closed_has_no_toast() {
        let running = clone(Phase::Running);
        assert!(is_visible(&running, None, None));
        assert!(is_visible(&running, Some("/p/other"), None));
        assert!(!is_visible(&running, Some("/p/demo"), None));
        assert!(is_visible(&clone(Phase::Failed), Some("/p/demo"), None));
        assert!(!is_visible(&running, None, Some(Phase::Running)));
        assert!(is_visible(&clone(Phase::Failed), None, Some(Phase::Running)));
        assert!(!is_visible(&clone(Phase::Failed), None, Some(Phase::Failed)));
        assert!(!is_visible(&clone(Phase::Done), None, Some(Phase::Running)));
    }

    #[test]
    fn the_banner_says_how_the_clone_stands() {
        assert_eq!(banner(&clone(Phase::Done)), None);
        let running = banner(&clone(Phase::Running)).unwrap();
        assert_eq!((running.title.as_str(), running.description.as_str(), running.cancels), ("Cloning o/demo", "Receiving objects · 42%", true));
        let failed = banner(&clone(Phase::Failed)).unwrap();
        assert_eq!((failed.tone, failed.title.as_str(), failed.description.as_str(), failed.cancels), (Tone::Error, "Failed to clone o/demo", "No such repository", false));
        assert_eq!(banner(&clone(Phase::Cancelled)).unwrap().title, "Cancelled cloning o/demo");
    }
}
