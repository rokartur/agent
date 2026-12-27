//! The job that makes a worktree: its steps, what its script prints, how it ended, with Cancel and Retry (`JobView` and
//! `WorktreeJobPanel` of `worktrees.tsx`, `workspace-progress.tsx`).

use std::rc::Rc;
use std::time::Duration;

use ade_core::workspace::job::{Outcome, Stage};
use ade_host::worktrees::JobEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, FontWeight, Role, Stateful, Subscription, Window, div, px};

use super::raw::{list, mono, note, pre, small, small_button, status};
use super::worktrees::{JobState, JobStatus, afterwards, describe_failure};
use crate::host;
use crate::look::{fade, look, text};
use crate::ui::kit::button::Variant;

type Retry = Rc<dyn Fn(&mut Window, &mut App)>;

/// A job by its id: what it does now, Cancel while it runs and Retry once it failed.
pub struct JobPanel {
    state: JobState,
    /// What the log file holds, for a job whose lines are not here.
    log: Option<String>,
    /// The missed events are being asked for.
    replaying: bool,
    /// The composer keeps what was typed while a job runs, and a failure says so.
    draft_kept: bool,
    retry: Option<Retry>,
    _events: Subscription,
}

impl JobPanel {
    pub fn new(job: String, draft_kept: bool, retry: Option<Retry>, cx: &mut Context<JobPanel>) -> JobPanel {
        let events = host::on(ade_host::worktrees::EVENT, cx, |panel: &mut JobPanel, event: JobEvent, cx| {
            if event.job == panel.state.job {
                panel.state.apply(event);
                panel.changed(cx);
            }
        });
        let mut panel = JobPanel { state: JobState::new(job), log: None, replaying: false, draft_kept, retry, _events: events };
        // What the job said before this panel listened.
        panel.replay(cx);
        panel
    }

    fn replay(&mut self, cx: &mut Context<JobPanel>) {
        if self.replaying {
            return;
        }
        self.replaying = true;
        let (job, since) = (self.state.job.clone(), self.state.next);
        let missed = host::blocking(move |app| ade_host::worktrees::worktree_job_events(app.state(), job, since), cx);
        cx.spawn(async move |this, cx| {
            let missed = missed.await;
            let _ = this.update(cx, |panel, cx| {
                panel.replaying = false;
                if let Ok(events) = missed {
                    panel.state.gap = false;
                    panel.state.apply_all(events);
                    panel.changed(cx);
                }
            });
        })
        .detach();
    }

    fn changed(&mut self, cx: &mut Context<JobPanel>) {
        if self.state.gap {
            self.replay(cx);
        }
        if self.state.status() != JobStatus::Running && self.log.is_none() {
            let job = self.state.job.clone();
            let read = host::blocking(move |app| ade_host::worktrees::worktree_job_log(app, job, 0), cx);
            cx.spawn(async move |this, cx| {
                let read = read.await;
                let _ = this.update(cx, |panel, cx| {
                    panel.log = read.ok().map(|chunk| chunk.text);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<JobPanel>) {
        let job = self.state.job.clone();
        host::blocking(move |app| ade_host::worktrees::worktree_job_cancel(app.state(), job), cx).detach();
    }
}

/// A box with lines of output that scrolls.
fn output(id: &'static str, name: &'static str, lines: String, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    div().id((id, 0usize)).role(Role::Log).child(pre(id, name, lines, 240., cx).rounded(px(4.)).border_1().border_color(look.border).bg(look.surface).p(px(8.)))
}

fn told(name: &'static str, lines: &[String], cx: &App) -> Stateful<Div> {
    list(name, text(div(), 400, 12., 16.).flex().flex_col().gap(px(2.)).text_color(look(cx).text_secondary), lines.iter().cloned())
}

impl Render for JobPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<JobPanel>) -> impl IntoElement {
        let state = &self.state;
        let running = state.status();
        let failure = match &state.outcome {
            Some(Outcome::Failed { failure }) => Some(failure),
            Some(Outcome::Created { setup_failure, .. }) => setup_failure.as_ref(),
            _ => state.setup_failure.as_ref(),
        };
        let heading = match running {
            JobStatus::Running => state.steps.last().cloned().unwrap_or_else(|| "Starting…".into()),
            JobStatus::Failed => "Creation failed".into(),
            JobStatus::Cancelled => "Creation cancelled".into(),
            _ if failure.is_some() => "Created, setup failed".into(),
            _ => "Created".into(),
        };
        let mut header = div().flex().items_center().justify_between().gap(px(8.)).child(status("job-status", heading).font_weight(FontWeight::MEDIUM));
        if running == JobStatus::Running {
            header = header.child(small_button("job-cancel", "Cancel", Variant::Ghost).on_click(cx.listener(|panel, _, _, cx| panel.cancel(cx))));
        } else if (running == JobStatus::Failed || running == JobStatus::Created && failure.is_some())
            && let Some(retry) = self.retry.clone()
        {
            header = header.child(small_button("job-retry", "Retry", Variant::Secondary).on_click(move |_, window, cx| retry(window, cx)));
        }
        let danger = look(cx).danger;
        let problem = failure.map(|failure| {
            let (title, detail) = describe_failure(failure);
            let setup = failure.stage == Stage::Setup;
            // The script's last lines show once: in the output above when it is here.
            let detail = match (setup, state.lines.is_empty()) {
                _ if detail.is_empty() => None,
                (true, false) => None,
                (true, true) => Some(mono(text(div(), 400, 12., 16.), cx).child(detail.join("\n"))),
                (false, _) => Some(text(div(), 400, 12., 16.).child(detail.join(" "))),
            };
            let title = small(div()).font_weight(FontWeight::MEDIUM).text_color(danger).child(title);
            div().id("job-problem").role(Role::Alert).flex().flex_col().gap(px(4.)).rounded(px(4.)).border_1().border_color(fade(danger, 0.4)).p(px(8.)).child(title).children(detail)
        });
        let after = state.outcome.as_ref().and_then(|outcome| afterwards(outcome, self.draft_kept));
        let file = failure.and_then(|failure| failure.log.as_deref()).or(state.log());
        let file = file.map(|file| note(div().flex().flex_wrap().gap(px(4.)).child("Log:").child(mono(div().min_w_0(), cx).child(file.to_string())), cx));
        let section = small(div())
            .id("job")
            .role(Role::Region)
            .aria_label("Worktree creation")
            .data("aria-busy", running == JobStatus::Running)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(header)
            .children((state.steps.len() > 1).then(|| told("Steps", &state.steps, cx)))
            .children((!state.warnings.is_empty()).then(|| told("Warnings", &state.warnings, cx)))
            .children((!state.lines.is_empty()).then(|| output("job-output", "Script output", state.lines.join("\n"), cx)))
            .children(problem)
            .children(after.map(|after| note(after, cx)))
            .children(file);
        let saved = self.log.clone().filter(|log| !log.is_empty() && state.lines.is_empty());
        div().flex().flex_col().gap(px(8.)).child(section).children(saved.map(|log| output("job-log", "Saved log", log, cx)))
    }
}

/// The job of a session whose worktree is being made, found by the session's id (`WorktreeProgress`).
pub struct Progress {
    panel: Option<Entity<JobPanel>>,
}

impl Progress {
    pub fn new(session: String, cx: &mut Context<Progress>) -> Progress {
        let prefix = format!("{session}-");
        // The job starts after the session shows, so it is asked for until it is there.
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(jobs) = this.update(cx, |_, cx| host::blocking(|app| ade_host::worktrees::worktree_jobs(app.state()), cx)) else { return };
                if let Some(job) = jobs.await.into_iter().rfind(|job| job.job.starts_with(&prefix)) {
                    let _ = this.update(cx, |progress, cx| {
                        progress.panel = Some(cx.new(|cx| JobPanel::new(job.job, true, None, cx)));
                        cx.notify();
                    });
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(500)).await;
            }
        })
        .detach();
        Progress { panel: None }
    }
}

impl Render for Progress {
    fn render(&mut self, _: &mut Window, _: &mut Context<Progress>) -> impl IntoElement {
        match self.panel.clone() {
            Some(panel) => div().child(panel),
            None => div().child(status("preparing", "Preparing worktree…")),
        }
    }
}
