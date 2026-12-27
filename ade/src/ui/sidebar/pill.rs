//! The update pill beside the bell: it shows only when an update needs the user, of this app or one that is known for
//! another computer or an agent's program. Its popover has the release notes, the progress and the one action that
//! fits, and counts down a restart that Later stops (`update-pill.tsx`, `pillView` in `update-model.ts`).

use std::future::Future;
use std::time::Duration;

use ade_host::shell::AppHandle;
use ade_host::updates::{self, Status, Step, UpdateState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, Div, Entity, FontWeight, Render, Role, SharedString, Subscription, Task, Transformation, Window, base, div, percentage, px, relative,
};
use serde_json::Value;

use super::Sidebar;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::{desktop, drafts, providers};

/// Seconds before a restart the user asked for, to think again.
const DELAY: u32 = 5;
/// An answer older than this says nothing: a computer in use looks for a newer release itself once a day.
const ANSWER_LASTS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Download,
    Cancel,
    Restart,
    Retry,
    Dismiss,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Action::Download => "Download",
            Action::Cancel => "Cancel",
            Action::Restart => "Restart",
            Action::Retry => "Try again",
            Action::Dismiss => "Dismiss",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Progress,
    Ready,
    Warning,
    Error,
}

/// What the pill and its popover say in one state.
#[derive(Clone, Debug, PartialEq)]
struct View {
    tone: Tone,
    /// The pill's own words.
    label: String,
    /// The popover's first line.
    title: String,
    detail: Option<String>,
    primary: Option<Action>,
    percent: Option<u32>,
}

impl View {
    fn new(tone: Tone, label: &str, title: String, detail: Option<String>, primary: Option<Action>) -> View {
        View { tone, label: label.into(), title, detail, primary, percent: None }
    }
}

/// None when there is nothing to act on. `dismissed` hides one message.
fn view(state: &UpdateState, dismissed: Option<&str>) -> Option<View> {
    let version = state.downloaded_version.as_ref().or(state.available_version.as_ref()).cloned().unwrap_or_default();
    Some(match state.status {
        Status::Available => {
            let detail = if state.error_step == Some(Step::Download) { state.message.clone() } else { Some(format!("You have {}.", state.current_version)) };
            View::new(Tone::Ready, "Update", format!("Agent {version} is available"), detail, Some(Action::Download))
        }
        Status::Downloading => {
            let percent = state.download_percent.unwrap_or(0.).floor() as u32;
            let detail = Some("Agent keeps running while it downloads.".into());
            View { percent: Some(percent), ..View::new(Tone::Progress, &format!("{percent}%"), format!("Downloading Agent {version}"), detail, Some(Action::Cancel)) }
        }
        Status::Verifying => View { percent: Some(100), ..View::new(Tone::Progress, "Checking", format!("Checking the signature of Agent {version}"), None, None) },
        Status::Downloaded => {
            let failed = state.error_step == Some(Step::Install);
            let detail = if failed { state.message.clone() } else { Some("Running agent serve sessions keep going while Agent restarts, and the window reopens where you were.".into()) };
            View::new(Tone::Ready, "Restart", format!("Restart to update to Agent {version}"), detail, Some(Action::Restart))
        }
        Status::Installing => View::new(Tone::Progress, "Restarting", format!("Installing Agent {version}"), None, None),
        Status::Error if state.error_step != Some(Step::Check) => {
            let (tone, label, title) = if state.refused { (Tone::Error, "Refused", "Agent refused the update") } else { (Tone::Warning, "Update failed", "The update did not finish") };
            View::new(tone, label, title.into(), state.message.clone(), Some(if state.can_retry { Action::Retry } else { Action::Dismiss }))
        }
        _ => return notice(state, dismissed),
    })
}

/// Shown once after a start: an install that did not take, or a version that was put back.
fn notice(state: &UpdateState, dismissed: Option<&str>) -> Option<View> {
    let message = state.message.as_deref().filter(|message| !message.is_empty() && Some(*message) != dismissed)?;
    let (label, title) = match (&state.rolled_back_from, &state.not_applied_version) {
        (Some(version), _) => ("Restored", format!("Agent {version} did not start")),
        (None, Some(version)) => ("Not updated", format!("The update to {version} did not take")),
        (None, None) => return None,
    };
    Some(View::new(Tone::Warning, label, title, Some(message.into()), Some(Action::Dismiss)))
}

fn countdown_label(seconds: u32) -> String {
    if seconds > 0 { format!("Restarting in {seconds}s") } else { "Restarting…".into() }
}

pub struct Pill {
    /// The newest state the host sent, whichever of an answer and an event came last.
    state: Option<UpdateState>,
    dismissed: Option<String>,
    /// The seconds that are left before the restart.
    countdown: Option<u32>,
    failure: Option<SharedString>,
    /// A command runs: the buttons wait for its answer.
    pending: bool,
    pub open: bool,
    environments: Held<ade_host::environments::EnvironmentsView>,
    ticks: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl Pill {
    pub fn new(cx: &mut Context<Sidebar>) -> Pill {
        // The update is the app's own state: an event says that it changed, and it is read where it is kept.
        let heard = host::on::<Value, _>(updates::STATE_EVENT, cx, |sidebar, _, cx| {
            let state = updates::update_state(host::state(cx));
            sidebar.updated(state, cx);
        });
        // Read from two local files, so it is an answer that is already here.
        let environments = query::blocking("environments", |app| ade_host::environments::environments_view(app.state(), app.state()), cx);
        let watch = query::watch(&environments, cx);
        // The window is up after an update: the copy the update kept can go.
        cx.spawn(async move |this, cx| {
            let Ok(launched) = this.update(cx, |_, cx| host::call(|app: AppHandle| async move { updates::update_confirm_launch(app.state()).await }, cx)) else { return };
            let launched = launched.await;
            let _ = this.update(cx, |sidebar, cx| sidebar.answered(launched, cx));
        })
        .detach();
        Pill { state: None, dismissed: None, countdown: None, failure: None, pending: false, open: false, environments, ticks: None, _heard: [heard, watch] }
    }
}

impl Sidebar {
    fn updated(&mut self, state: UpdateState, cx: &mut Context<Self>) {
        let pill = &mut self.footer.pill;
        // A command's answer can come after the event it was sent before: the higher revision is the newer.
        if pill.state.as_ref().is_some_and(|shown| shown.revision >= state.revision) {
            return;
        }
        // A download that went away has nothing left to restart into.
        if state.downloaded_version.is_none() {
            (pill.countdown, pill.ticks) = (None, None);
        }
        pill.state = Some(state);
        cx.notify();
    }

    fn answered(&mut self, answer: Result<UpdateState, String>, cx: &mut Context<Self>) {
        match answer {
            Ok(state) => self.updated(state, cx),
            Err(error) => self.footer.pill.failure = Some(error.into()),
        }
        cx.notify();
    }

    /// One command at a time.
    fn command<F: Future<Output = Result<UpdateState, String>> + Send + 'static>(&mut self, command: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut Context<Self>) {
        self.footer.pill.pending = true;
        let answer = host::call(command, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |sidebar, cx| {
                sidebar.footer.pill.pending = false;
                sidebar.answered(answer, cx);
            });
        })
        .detach();
    }

    fn act_on_update(&mut self, action: Action, cx: &mut Context<Self>) {
        let pill = &mut self.footer.pill;
        if pill.pending {
            return;
        }
        pill.failure = None;
        match action {
            Action::Download | Action::Retry => self.command(|app| async move { updates::update_download(app.state()) }, cx),
            Action::Cancel => self.command(|app| async move { Ok(updates::update_cancel(app.state())) }, cx),
            Action::Restart => self.count_down(cx),
            Action::Dismiss => pill.dismissed = pill.state.as_ref().and_then(|state| state.message.clone()),
        }
        cx.notify();
    }

    fn count_down(&mut self, cx: &mut Context<Self>) {
        self.footer.pill.countdown = Some(DELAY);
        self.footer.pill.ticks = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let left = this.update(cx, |sidebar, cx| {
                    let left = sidebar.footer.pill.countdown?.saturating_sub(1);
                    sidebar.footer.pill.countdown = Some(left);
                    cx.notify();
                    if left == 0 {
                        sidebar.restart(cx);
                    }
                    Some(left)
                });
                if !matches!(left, Ok(Some(1..))) {
                    break;
                }
            }
        }));
    }

    /// Saves what is written and installs the update; the app exits when it is in place.
    fn restart(&mut self, cx: &mut Context<Self>) {
        if self.footer.pill.pending {
            return;
        }
        self.footer.pill.pending = true;
        let saved = drafts::flush(cx);
        cx.spawn(async move |this, cx| {
            let done = async {
                saved.await?;
                cx.update(desktop::updates::install).await.map(drop)
            };
            if let Err(error) = done.await {
                let _ = this.update(cx, |sidebar, cx| {
                    let pill = &mut sidebar.footer.pill;
                    (pill.pending, pill.countdown, pill.failure) = (false, None, Some(error.into()));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// An update that an answer which is already here names, of another computer or of an agent's program.
    fn update_elsewhere(&self, cx: &App) -> Option<View> {
        let now = jiff::Timestamp::now().as_millisecond().max(0) as u64;
        let there = self.footer.pill.environments.data(cx).is_some_and(|view| {
            let facts = view.hosts.iter().filter_map(|host| host.facts.as_ref());
            facts.into_iter().any(|facts| !facts.agent.is_empty() && facts.latest.as_ref().is_some_and(|latest| !latest.is_empty()) && now.saturating_sub(facts.checked) < ANSWER_LASTS)
        });
        (there || providers::update_known(cx)).then(|| {
            let detail = tr("For the CLIs here or agent on another computer.", cx).to_string();
            View::new(Tone::Ready, &tr("Update", cx), tr("Updates are available", cx).to_string(), Some(detail), None)
        })
    }

    pub fn update_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pill = &self.footer.pill;
        let state = pill.state.as_ref()?;
        let view = view(state, pill.dismissed.as_deref()).or_else(|| self.update_elsewhere(cx))?;
        let look = look(cx);
        let (over, foreground) = (look.surface_muted, look.foreground);
        let (color, glyph) = match view.tone {
            Tone::Progress => (look.text_secondary, "loader-circle"),
            Tone::Ready => (look.foreground, "arrow-down"),
            Tone::Warning => (look.warning, "triangle-alert"),
            Tone::Error => (look.danger, "circle-alert"),
        };
        let label = pill.countdown.map_or_else(|| view.label.clone(), |left| format!("{left}s"));
        let title = SharedString::from(view.title.clone());
        let name = pill.countdown.map_or_else(|| view.title.clone(), |left| format!("{}, {}", view.title, countdown_label(left)));
        let sign = if view.tone == Tone::Progress && !cx.reduce_motion() {
            let turning = Animation::new(Duration::from_secs(1)).repeat();
            icon(glyph, 16.).with_animation("turning", turning, |glyph, turn| glyph.transform(Transformation::rotate(percentage(turn)))).into_any_element()
        } else {
            icon(glyph, 16.).into_any_element()
        };
        let (this, panel) = (cx.weak_entity(), cx.entity());
        let popover = Popover::new("update")
            .trigger(move |trigger| {
                let button = text(base::Button::new("update-pill"), 400, 12., 16.)
                    .track_focus(&trigger.focus)
                    .accessibility_label(name)
                    .aria_expanded(trigger.open)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(radius::MD)
                    .text_color(color)
                    .hover(move |button| button.bg(over).text_color(foreground))
                    .child(sign)
                    .child(label)
                    .child(super::footer::Ring(trigger.focus));
                tooltip::tip(button, title)
            })
            .content(move |_, window, cx| panel.update(cx, |sidebar, cx| sidebar.update_panel(&view, window, cx)))
            .open(pill.open)
            .on_change(move |open, _, cx| {
                let _ = this.update(cx, |sidebar, cx| {
                    sidebar.footer.pill.open = open;
                    cx.notify();
                });
            });
        Some(popover.into_any_element())
    }

    fn update_panel(&self, view: &View, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pill = &self.footer.pill;
        let look = look(cx);
        let (secondary, danger, track, bar) = (look.text_secondary, look.danger, look.surface_muted, look.foreground);
        let line = |says: SharedString| text(div(), 400, 12., 16.).text_color(secondary).child(says);
        let progress = view.percent.map(|percent| {
            div()
                .id("progress")
                .role(Role::ProgressIndicator)
                .aria_label(tr("Download", cx))
                .aria_numeric_value(f64::from(percent))
                .h(px(4.))
                .overflow_hidden()
                .rounded_full()
                .bg(track)
                .child(div().h_full().w(relative(percent as f32 / 100.)).bg(bar))
        });
        let small =
            |id: &'static str, quiet: bool, label: SharedString| Button::new(id).size_of(Size::Sm).variant(if quiet { Variant::Ghost } else { Variant::Primary }).disabled(pill.pending).label(label);
        let buttons = div().flex().justify_end().gap(px(6.));
        let buttons = if let Some(left) = pill.countdown {
            let later = small("later", true, tr("Later", cx)).on_click(cx.listener(|sidebar, _, _, cx| {
                (sidebar.footer.pill.countdown, sidebar.footer.pill.ticks) = (None, None);
                cx.notify();
            }));
            let now = small("now", false, tr("Restart now", cx)).on_click(cx.listener(|sidebar, _, _, cx| {
                (sidebar.footer.pill.countdown, sidebar.footer.pill.ticks) = (Some(0), None);
                sidebar.restart(cx);
                cx.notify();
            }));
            buttons.items_center().child(line(countdown_label(left).into()).id("countdown").role(Role::Status).mr_auto()).child(later).child(now)
        } else {
            let everything = (view.tone != Tone::Progress && view.primary != Some(Action::Dismiss)).then(|| {
                small("everything", view.primary.is_some(), tr("Update everything…", cx)).on_click(cx.listener(|sidebar, _, window, cx| {
                    // Its window is modal: the popover would stay open under it.
                    sidebar.footer.pill.open = false;
                    cx.notify();
                    window.defer(cx, desktop::update_everything);
                }))
            });
            let primary = view.primary.map(|action| {
                small("primary", matches!(action, Action::Cancel | Action::Dismiss), tr(action.label(), cx)).on_click(cx.listener(move |sidebar, _, _, cx| sidebar.act_on_update(action, cx)))
            });
            buttons.children(everything).children(primary)
        };
        let failure = pill.failure.clone().map(|says| line(says.clone()).text_color(danger).id("failure").role(Role::Alert).aria_label(says));
        let notes = pill.state.as_ref().filter(|state| !state.release_notes.is_empty()).map(|state| release_notes(state, window, cx));
        div().child(
            div()
                .id("update-panel")
                .role(Role::Region)
                .aria_label(tr("Agent update", cx))
                .flex()
                .flex_col()
                .gap(px(8.))
                .w(px(320.))
                .p(px(4.))
                .child(div().font_weight(FontWeight::MEDIUM).child(view.title.clone()))
                .children(view.detail.clone().map(|detail| line(detail.into())))
                .children(failure)
                .children(progress)
                .children(notes)
                .child(buttons),
        )
    }
}

/// The pill in one state over what its popover shows, for the piece that is held against the web's.
pub struct Shown(Entity<Sidebar>);

impl Shown {
    pub fn new(state: UpdateState, countdown: Option<u32>, window: &mut Window, cx: &mut Context<Shown>) -> Shown {
        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        sidebar.update(cx, |sidebar, _| {
            // The newest there can be: what the app itself knows of an update stays out.
            sidebar.footer.pill.state = Some(UpdateState { revision: u64::MAX, ..state });
            sidebar.footer.pill.countdown = countdown;
        });
        Shown(sidebar)
    }
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shown>) -> impl IntoElement {
        self.0.update(cx, |sidebar, cx| {
            let view = sidebar.footer.pill.state.as_ref().and_then(|state| view(state, None));
            let panel = view.map(|view| text(sidebar.update_panel(&view, window, cx), 400, 14., 20.));
            div().flex().flex_col().items_start().gap(px(8.)).children(sidebar.update_pill(cx)).children(panel)
        })
    }
}

/// The notes of each release after this one, newest first, as text.
fn release_notes(state: &UpdateState, _: &mut Window, cx: &App) -> impl IntoElement + use<> {
    let (border, secondary) = (look(cx).border, look(cx).text_secondary);
    let notes = state.release_notes.iter().map(|note| {
        let body = if note.body.is_empty() { tr("No notes for this release.", cx) } else { note.body.clone().into() };
        div().child(div().font_weight(FontWeight::MEDIUM).child(format!("Agent {}", note.version))).child(div().text_color(secondary).child(body))
    });
    let more = (state.omitted_release_count > 0).then(|| {
        let releases = if state.omitted_release_count == 1 { "And {n} earlier release." } else { "And {n} earlier releases." };
        div().text_color(secondary).child(tr_with(releases, &[("n", &state.omitted_release_count.to_string())], cx))
    });
    text(div(), 400, 12., 16.)
        .id("notes")
        .role(Role::Region)
        .aria_label(tr("Release notes", cx))
        .flex()
        .flex_col()
        .gap(px(8.))
        .max_h(px(240.))
        .overflow_y_scroll()
        .border_t_1()
        .border_color(border)
        .pt(px(8.))
        .children(notes.collect::<Vec<_>>())
        .children(more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(status: Status) -> UpdateState {
        UpdateState {
            status,
            channel: updates::Channel::Latest,
            current_version: "0.1.149".into(),
            available_version: None,
            downloaded_version: None,
            release_notes: Vec::new(),
            omitted_release_count: 0,
            download_percent: None,
            checked_at: None,
            message: None,
            error_step: None,
            refused: false,
            can_retry: false,
            not_applied_version: None,
            rolled_back_from: None,
            revision: 0,
        }
    }

    fn offered(status: Status) -> UpdateState {
        UpdateState { available_version: Some("0.1.150".into()), ..at(status) }
    }

    #[test]
    fn it_stays_away_while_nothing_needs_the_user_and_for_a_failed_check() {
        for status in [Status::Idle, Status::Checking, Status::UpToDate, Status::Disabled] {
            assert_eq!(view(&at(status), None), None);
        }
        let failed = UpdateState { error_step: Some(Step::Check), message: Some("Cannot reach GitHub".into()), can_retry: true, ..at(Status::Error) };
        assert_eq!(view(&failed, None), None);
    }

    #[test]
    fn it_offers_the_download_then_shows_its_progress_with_a_cancel() {
        let offer = view(&offered(Status::Available), None).unwrap();
        assert_eq!((offer.label.as_str(), offer.title.as_str(), offer.primary), ("Update", "Agent 0.1.150 is available", Some(Action::Download)));
        let running = view(&UpdateState { download_percent: Some(41.7), ..offered(Status::Downloading) }, None).unwrap();
        assert_eq!((running.label.as_str(), running.percent, running.primary), ("41%", Some(41), Some(Action::Cancel)));
        assert_eq!(view(&offered(Status::Verifying), None).unwrap().primary, None);
    }

    #[test]
    fn a_cancelled_download_keeps_the_offer_and_says_what_happened() {
        let says = "The download was cancelled. Nothing was installed.";
        let shown = view(&UpdateState { error_step: Some(Step::Download), message: Some(says.into()), can_retry: true, ..offered(Status::Available) }, None).unwrap();
        assert_eq!((shown.detail.as_deref(), shown.primary), (Some(says), Some(Action::Download)));
    }

    #[test]
    fn a_ready_update_asks_for_the_restart_and_a_failed_install_keeps_it_with_the_reason() {
        let ready = UpdateState { downloaded_version: Some("0.1.150".into()), ..at(Status::Downloaded) };
        let shown = view(&ready, None).unwrap();
        assert_eq!((shown.label.as_str(), shown.primary), ("Restart", Some(Action::Restart)));
        let failed = view(&UpdateState { error_step: Some(Step::Install), message: Some("Cannot move Agent.app aside".into()), ..ready }, None).unwrap();
        assert_eq!((failed.detail.as_deref(), failed.primary), (Some("Cannot move Agent.app aside"), Some(Action::Restart)));
    }

    #[test]
    fn a_refused_download_is_an_error_to_retry_and_never_to_install() {
        let refused = UpdateState { error_step: Some(Step::Verify), refused: true, can_retry: true, message: Some("Refused.".into()), ..offered(Status::Error) };
        let shown = view(&refused, None).unwrap();
        assert_eq!((shown.tone, shown.label.as_str(), shown.primary), (Tone::Error, "Refused", Some(Action::Retry)));
    }

    #[test]
    fn a_version_that_was_put_back_or_not_applied_shows_until_it_is_dismissed() {
        let message = "Agent 0.1.150 did not start after the update, so Agent put 0.1.149 back.";
        let back = UpdateState { rolled_back_from: Some("0.1.150".into()), message: Some(message.into()), ..at(Status::Idle) };
        assert_eq!(view(&back, None).unwrap().title, "Agent 0.1.150 did not start");
        assert_eq!(view(&back, Some(message)), None);
        let not = UpdateState { not_applied_version: Some("0.1.150".into()), message: Some("did not take".into()), ..at(Status::Idle) };
        assert_eq!(view(&not, None).unwrap().label, "Not updated");
    }

    #[test]
    fn the_countdown_counts_to_restarting() {
        assert_eq!([5, 1, 0].map(countdown_label), ["Restarting in 5s", "Restarting in 1s", "Restarting…"]);
    }
}
