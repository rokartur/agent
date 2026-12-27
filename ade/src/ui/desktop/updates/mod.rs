//! Agent's own updates and the CLI's: their state, live, and what Settings → About shows for each (`update-ipc.ts`,
//! `update-model.ts`). The words follow T3 Code's track switch; the channel names are the Agent CLI's. The pill is the
//! sidebar's.

pub mod about;
pub mod everything;
pub mod everything_dialog;

use ade_host::shell::AppHandle;
use ade_host::updates::cli::CliStatus;
use ade_host::updates::{self, Channel, CliUpdate, Status, Step, UpdateState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Global, SharedString, Subscription, Task};

use crate::host;
use crate::ui::settings::memory;

/// The update states the host owns: the first read, each event, and what a command returns, each kept only when its
/// revision is newer than the one shown. A command's answer can arrive after an event it came before, and must not take
/// the newer state back.
#[derive(Default)]
pub struct Updates {
    pub app: Option<UpdateState>,
    pub cli: Option<CliUpdate>,
    _events: Vec<Subscription>,
}

struct Shared(Entity<Updates>);

impl Global for Shared {}

/// The states, to read and observe; the first who asks has the host read them.
pub fn updates(cx: &mut App) -> Entity<Updates> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let updates = cx.new(|cx| {
        let events = vec![host::on(updates::STATE_EVENT, cx, Updates::heard), host::on(updates::CLI_EVENT, cx, Updates::heard_cli)];
        let first = host::blocking(|app| (updates::update_state(app.state()), updates::update_cli_state(app.state())), cx);
        cx.spawn(async move |this, cx| {
            let (state, cli) = first.await;
            let _ = this.update(cx, |this: &mut Updates, cx| {
                this.heard(state, cx);
                this.heard_cli(cli, cx);
            });
        })
        .detach();
        Updates { _events: events, ..Updates::default() }
    });
    cx.set_global(Shared(updates.clone()));
    updates
}

impl Updates {
    /// These states, which nothing changes any more.
    pub fn with(app: UpdateState, cli: CliUpdate) -> Updates {
        Updates { app: Some(app), cli: Some(cli), ..Updates::default() }
    }

    pub fn heard(&mut self, next: UpdateState, cx: &mut Context<Updates>) {
        if self.app.as_ref().is_none_or(|current| current.revision < next.revision) {
            self.app = Some(next);
            cx.notify();
        }
    }

    pub fn heard_cli(&mut self, next: CliUpdate, cx: &mut Context<Updates>) {
        if self.cli.as_ref().is_none_or(|current| current.revision < next.revision) {
            self.cli = Some(next);
            cx.notify();
        }
    }
}

/// Runs one of the app's update commands; the state it answers with is shown, and an error is the caller's to say.
fn run<F: Future<Output = Result<UpdateState, String>> + Send + 'static>(command: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut App) -> Task<Result<UpdateState, String>> {
    let (updates, answer) = (updates(cx), host::call(command, cx));
    cx.spawn(async move |cx| {
        let state = answer.await?;
        updates.update(cx, |updates, cx| updates.heard(state.clone(), cx));
        Ok(state)
    })
}

pub fn check(cx: &mut App) -> Task<Result<UpdateState, String>> {
    run(|app| async move { updates::update_check(app.state()).await }, cx)
}

/// Takes the download's slot and answers with its first state, or why it cannot start; progress arrives as events.
pub fn download(cx: &mut App) -> Task<Result<UpdateState, String>> {
    run(|app| async move { updates::update_download(app.state()) }, cx)
}

pub fn cancel(cx: &mut App) -> Task<Result<UpdateState, String>> {
    run(|app| async move { Ok(updates::update_cancel(app.state())) }, cx)
}

/// Installs the download and quits; the new version starts once this one has exited. A memory document with changes
/// that are not saved holds it back.
pub fn install(cx: &mut App) -> Task<Result<UpdateState, String>> {
    if !memory::can_leave(cx) {
        return Task::ready(Err(memory::RESTART_CANCELLED.into()));
    }
    run(|app| async move { updates::update_install(app.clone(), app.state()).await }, cx)
}

pub fn set_channel(channel: Channel, cx: &mut App) -> Task<Result<UpdateState, String>> {
    run(move |app| async move { updates::update_set_channel(app.state(), channel).await }, cx)
}

/// Starts `agent update` for the CLI `agent serve` uses, or stops it.
pub fn run_cli(start: bool, cx: &mut App) -> Task<CliUpdate> {
    let updates = updates(cx);
    let answer = host::blocking(move |app| if start { updates::update_cli_start(app.clone(), app.state()) } else { updates::update_cli_cancel(app.clone(), app.state()) }, cx);
    cx.spawn(async move |cx| {
        let state = answer.await;
        updates.update(cx, |updates, cx| updates.heard_cli(state.clone(), cx));
        state
    })
}

/// The channels with the name and the line the settings show.
pub const CHANNELS: [(Channel, &str, &str); 3] = [
    (Channel::Latest, "Stable", "Releases only. The Agent CLI follows the same channel."),
    (Channel::PreRelease, "Pre-release", "Releases and their betas, as soon as they are out. The Agent CLI follows the same channel."),
    (Channel::Off, "Off", "Agent and the CLI stop checking on their own. Check for updates still finds stable releases."),
];

pub fn channel_label(channel: Channel) -> &'static str {
    CHANNELS.iter().find(|(value, ..)| *value == channel).map_or("", |(_, label, _)| label)
}

fn offered(state: &UpdateState) -> &str {
    state.downloaded_version.as_deref().or(state.available_version.as_deref()).unwrap_or_default()
}

fn percent(state: &UpdateState) -> u32 {
    state.download_percent.unwrap_or(0.) as u32
}

/// The line under "Check for updates" in Settings → About.
pub fn status_line(state: Option<&UpdateState>, now: f64) -> String {
    let Some(state) = state else { return "Reading the update state…".into() };
    let version = offered(state);
    let said = |otherwise: String| state.message.clone().unwrap_or(otherwise);
    match state.status {
        Status::Disabled => said("This build does not update itself.".into()),
        Status::Idle => said(if state.channel == Channel::Off { "Automatic checks are off." } else { "Not checked yet." }.into()),
        Status::Checking => "Checking for updates…".into(),
        Status::UpToDate => format!("Agent {} is up to date. Checked {}.", state.current_version, ago(state.checked_at, now)),
        Status::Available => said(format!("Agent {version} is available.")),
        Status::Downloading => format!("Downloading Agent {version}: {}%.", percent(state)),
        Status::Verifying => format!("Checking the signature of Agent {version}…"),
        Status::Downloaded => said(format!("Agent {version} is ready. Restart to update.")),
        Status::Installing => format!("Installing Agent {version}…"),
        Status::Error => said("The update failed.".into()),
    }
}

/// Both in epoch milliseconds.
pub fn ago(at: Option<f64>, now: f64) -> String {
    let Some(at) = at else { return "never".into() };
    let seconds = ((now - at) / 1000.).round().max(0.);
    if seconds < 60. {
        return "just now".into();
    }
    let minutes = (seconds / 60.).round();
    if minutes < 60. {
        return format!("{minutes} min ago");
    }
    let hours = (minutes / 60.).round();
    if hours < 48. { format!("{hours} h ago") } else { format!("{} days ago", (hours / 24.).round()) }
}

/// What a switch to `to` will do, for the confirmation before it is saved.
pub fn switch_notice(state: &UpdateState, to: Channel) -> String {
    let dropped = state.downloaded_version.as_ref().filter(|version| version.contains('-'));
    match (to, dropped) {
        (Channel::Latest, _) if state.current_version.contains('-') => format!(
            "Agent keeps {} until a stable release is newer. It never installs an older version, so your sessions and settings stay as they are.",
            state.current_version
        ),
        (Channel::Latest, Some(version)) => format!("The downloaded pre-release {version} is dropped. Agent then checks the stable channel."),
        (Channel::Latest, None) => "Agent checks the stable channel right away.".into(),
        (Channel::PreRelease, _) => "Pre-releases come out more often and can have rough edges. Agent checks the pre-release channel right away.".into(),
        (Channel::Off, _) => "Agent and the Agent CLI stop checking on their own. Check for updates in this section still finds stable releases.".into(),
    }
}

/// The seconds a restart waits, so Later can stop it.
pub const RESTART_DELAY: u32 = 5;

/// Settings → About's CLI row: its line, and whether its button stops instead of starts.
pub fn cli_line(state: Option<&CliUpdate>) -> (String, bool) {
    match state {
        None | Some(CliUpdate { status: CliStatus::Idle, .. }) => ("Runs agent update for the CLI that agent serve uses.".into(), false),
        Some(CliUpdate { status: CliStatus::Running, version_before, .. }) => {
            let from = version_before.as_ref().map(|version| format!(" from {version}")).unwrap_or_default();
            (format!("Updating the agent CLI{from}…"), true)
        }
        Some(state) => (state.message.clone().unwrap_or_else(|| "The CLI update ended.".into()), false),
    }
}

#[cfg(test)]
pub mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    pub fn at(status: Status) -> UpdateState {
        UpdateState { status, ..updates::state::initial("0.1.149", Channel::Latest, None) }
    }

    fn offer(status: Status) -> UpdateState {
        UpdateState { available_version: Some("0.1.150".into()), ..at(status) }
    }

    fn cli(status: CliStatus) -> CliUpdate {
        CliUpdate { status, program: None, version_before: None, version_after: None, output: Vec::new(), exit_code: None, message: None, revision: 0 }
    }

    #[test]
    fn the_status_line_follows_the_state() {
        let now = 1_000_000_000.;
        let line = |state: &UpdateState| status_line(Some(state), now);
        assert_eq!(line(&UpdateState { checked_at: Some(now - 5. * 60_000.), ..at(Status::UpToDate) }), "Agent 0.1.149 is up to date. Checked 5 min ago.");
        assert_eq!(line(&UpdateState { message: Some("No.".into()), ..at(Status::Disabled) }), "No.");
        assert_eq!(line(&UpdateState { channel: Channel::Off, ..at(Status::Idle) }), "Automatic checks are off.");
        assert_eq!(line(&UpdateState { download_percent: Some(99.9), ..offer(Status::Downloading) }), "Downloading Agent 0.1.150: 99%.");
        assert_eq!([ago(None, now), ago(Some(now - 3. * 3_600_000.), now)], ["never", "3 h ago"]);
    }

    #[test]
    fn a_switch_says_that_agent_never_goes_back_to_an_older_version() {
        let beta = UpdateState { current_version: "0.1.150-beta.1".into(), ..at(Status::Idle) };
        assert!(switch_notice(&beta, Channel::Latest).contains("keeps 0.1.150-beta.1 until a stable release is newer"));
        let waiting = UpdateState { downloaded_version: Some("0.1.150-beta.2".into()), ..at(Status::Downloaded) };
        assert!(switch_notice(&waiting, Channel::Latest).contains("is dropped"));
        assert!(switch_notice(&waiting, Channel::Off).contains("stop checking on their own"));
        assert_eq!(channel_label(Channel::PreRelease), "Pre-release");
    }

    #[test]
    fn the_cli_row_runs_stops_and_reports() {
        assert!(!cli_line(None).1);
        assert_eq!(cli_line(Some(&cli(CliStatus::Running))), ("Updating the agent CLI…".into(), true));
        assert_eq!(cli_line(Some(&CliUpdate { version_before: Some("0.1.149".into()), ..cli(CliStatus::Running) })).0, "Updating the agent CLI from 0.1.149…");
        assert_eq!(cli_line(Some(&CliUpdate { message: Some("offline".into()), ..cli(CliStatus::Failed) })).0, "offline");
    }

    #[gpui_kit::test]
    fn an_answer_that_arrives_late_never_takes_a_newer_state_back(cx: &mut TestAppContext) {
        let shown = |cx: &mut TestAppContext, order: &[(Status, u64)]| {
            let updates = cx.new(|_| Updates::default());
            for (status, revision) in order {
                updates.update(cx, |updates, cx| updates.heard(UpdateState { revision: *revision, ..at(*status) }, cx));
            }
            updates.read_with(cx, |updates, _| updates.app.as_ref().unwrap().revision)
        };
        // The download command answers with its start; its failure can arrive first as an event.
        let (offered, started, failed) = ((Status::Available, 2), (Status::Downloading, 3), (Status::Available, 4));
        for order in [[offered, started, failed], [offered, failed, started], [failed, offered, started]] {
            assert_eq!(shown(cx, &order), 4);
        }
        assert_eq!(shown(cx, &[(Status::Checking, 1), (Status::Idle, 0)]), 1);
    }
}
