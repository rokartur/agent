//! What the update control shows, and how each step changes it. Pure functions over one value, as T3 Code's
//! `updateMachine.ts` reduces its desktop update state, so every transition has a test of its own.

use serde::{Deserialize, Serialize};

/// The release line Agent follows: the Agent CLI's `update_channel` in `~/.agents/settings.json`, shared by the app
/// and the CLI. `off` stops automatic checks only; a check the user asks for follows stable releases, as `agent update` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    Latest,
    PreRelease,
    Off,
}

impl Channel {
    pub fn parse(text: &str) -> Option<Channel> {
        match text {
            "latest" => Some(Channel::Latest),
            "pre-release" => Some(Channel::PreRelease),
            "off" => Some(Channel::Off),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Latest => "latest",
            Channel::PreRelease => "pre-release",
            Channel::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// This build cannot update itself; `message` says why and what to do instead.
    Disabled,
    /// Nothing checked yet in this run.
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    /// The download is being unpacked and its signature checked.
    Verifying,
    /// Verified and waiting beside the app for a restart.
    Downloaded,
    /// The swap runs; the app restarts next.
    Installing,
    Error,
}

/// The step an error or refusal came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    Check,
    Download,
    Verify,
    Install,
    Channel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ReleaseNote {
    pub version: String,
    /// The release body as Markdown.
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct UpdateState {
    pub status: Status,
    pub channel: Channel,
    pub current_version: String,
    pub available_version: Option<String>,
    pub downloaded_version: Option<String>,
    /// Newest first; at most five.
    pub release_notes: Vec<ReleaseNote>,
    /// Releases between the running version and the offer whose notes are not shown.
    pub omitted_release_count: u32,
    /// 0 to 100 while downloading.
    pub download_percent: Option<f64>,
    /// Epoch milliseconds of the last finished check.
    pub checked_at: Option<f64>,
    /// What happened, what Agent kept and how to go on.
    pub message: Option<String>,
    pub error_step: Option<Step>,
    /// The download was refused by the signature or version check: a retry downloads it again, it never installs it.
    pub refused: bool,
    pub can_retry: bool,
    /// The last install of this version did not take; Agent still runs `current_version`.
    pub not_applied_version: Option<String>,
    /// This version failed to start after an update, so Agent put back `current_version`.
    pub rolled_back_from: Option<String>,
    /// One more on every change in this run of the app: the window keeps the highest it has seen, so a command's answer
    /// that arrives after a newer event cannot take it back.
    pub revision: u64,
}

pub fn initial(current: &str, channel: Channel, disabled: Option<String>) -> UpdateState {
    UpdateState {
        status: if disabled.is_some() { Status::Disabled } else { Status::Idle },
        channel,
        current_version: current.to_string(),
        available_version: None,
        downloaded_version: None,
        release_notes: Vec::new(),
        omitted_release_count: 0,
        download_percent: None,
        checked_at: None,
        message: disabled,
        error_step: None,
        refused: false,
        can_retry: false,
        not_applied_version: None,
        rolled_back_from: None,
        revision: 0,
    }
}

fn settled(state: &UpdateState) -> UpdateState {
    UpdateState { message: None, error_step: None, refused: false, ..state.clone() }
}

pub fn on_check_start(state: &UpdateState) -> UpdateState {
    let downloaded = state.downloaded_version.is_some();
    UpdateState {
        status: Status::Checking,
        release_notes: if downloaded { state.release_notes.clone() } else { Vec::new() },
        omitted_release_count: if downloaded { state.omitted_release_count } else { 0 },
        download_percent: downloaded.then_some(100.0),
        can_retry: false,
        ..settled(state)
    }
}

/// A failed check keeps a downloaded update ready: it is still verified and newer.
pub fn on_check_failure(state: &UpdateState, message: &str, at: f64) -> UpdateState {
    if state.downloaded_version.is_some() {
        return UpdateState { status: Status::Downloaded, checked_at: Some(at), download_percent: Some(100.0), can_retry: true, ..settled(state) };
    }
    UpdateState {
        status: Status::Error,
        message: Some(message.to_string()),
        error_step: Some(Step::Check),
        checked_at: Some(at),
        download_percent: None,
        can_retry: true,
        refused: false,
        ..state.clone()
    }
}

pub fn on_available(state: &UpdateState, version: &str, notes: Vec<ReleaseNote>, omitted: u32, at: f64) -> UpdateState {
    let downloaded = state.downloaded_version.as_deref() == Some(version);
    let keep_notes = downloaded && notes.is_empty();
    UpdateState {
        status: if downloaded { Status::Downloaded } else { Status::Available },
        available_version: Some(version.to_string()),
        downloaded_version: downloaded.then(|| version.to_string()),
        release_notes: if keep_notes { state.release_notes.clone() } else { notes },
        omitted_release_count: if keep_notes { state.omitted_release_count } else { omitted },
        download_percent: downloaded.then_some(100.0),
        checked_at: Some(at),
        can_retry: downloaded,
        ..settled(state)
    }
}

pub fn on_up_to_date(state: &UpdateState, at: f64) -> UpdateState {
    if let Some(version) = &state.downloaded_version {
        return UpdateState { status: Status::Downloaded, available_version: Some(version.clone()), download_percent: Some(100.0), checked_at: Some(at), can_retry: true, ..settled(state) };
    }
    UpdateState {
        status: Status::UpToDate,
        available_version: None,
        release_notes: Vec::new(),
        omitted_release_count: 0,
        download_percent: None,
        checked_at: Some(at),
        can_retry: false,
        ..settled(state)
    }
}

pub fn on_download_start(state: &UpdateState) -> UpdateState {
    UpdateState { status: Status::Downloading, download_percent: Some(0.0), can_retry: false, ..settled(state) }
}

pub fn on_download_progress(state: &UpdateState, percent: f64) -> UpdateState {
    UpdateState { status: Status::Downloading, download_percent: Some(percent.clamp(0.0, 100.0)), ..state.clone() }
}

pub fn on_verify_start(state: &UpdateState) -> UpdateState {
    UpdateState { status: Status::Verifying, download_percent: Some(100.0), ..state.clone() }
}

/// The download stopped or was cancelled: the offer stays, so the user can start it again.
pub fn on_download_failure(state: &UpdateState, message: &str) -> UpdateState {
    let offered = state.available_version.is_some();
    UpdateState {
        status: if offered { Status::Available } else { Status::Error },
        message: Some(message.to_string()),
        error_step: Some(Step::Download),
        refused: false,
        download_percent: None,
        downloaded_version: None,
        can_retry: offered,
        ..state.clone()
    }
}

/// The download did not pass the signature or version check. It is deleted; the running version stays.
pub fn on_refused(state: &UpdateState, message: &str) -> UpdateState {
    UpdateState {
        status: Status::Error,
        message: Some(message.to_string()),
        error_step: Some(Step::Verify),
        refused: true,
        download_percent: None,
        downloaded_version: None,
        can_retry: state.available_version.is_some(),
        ..state.clone()
    }
}

pub fn on_downloaded(state: &UpdateState, version: &str) -> UpdateState {
    UpdateState {
        status: Status::Downloaded,
        available_version: Some(version.to_string()),
        downloaded_version: Some(version.to_string()),
        download_percent: Some(100.0),
        can_retry: true,
        ..settled(state)
    }
}

/// The verified download disappeared from beside the app (removed by hand, or by a cleanup).
pub fn on_download_lost(state: &UpdateState) -> UpdateState {
    match &state.downloaded_version {
        None => state.clone(),
        Some(version) => UpdateState { status: Status::Available, available_version: Some(version.clone()), downloaded_version: None, download_percent: None, can_retry: false, ..settled(state) },
    }
}

pub fn on_install_start(state: &UpdateState) -> UpdateState {
    UpdateState { status: Status::Installing, can_retry: false, ..settled(state) }
}

/// The swap failed and was undone: the running version is intact, the download stays for another try.
pub fn on_install_failure(state: &UpdateState, message: &str) -> UpdateState {
    let still = state.downloaded_version.is_some();
    UpdateState {
        status: if still { Status::Downloaded } else { Status::Error },
        message: Some(message.to_string()),
        error_step: Some(Step::Install),
        refused: false,
        can_retry: true,
        ..state.clone()
    }
}

/// A new channel drops the old channel's offer: the next check finds the new one's. A downloaded build stays only
/// when it is a release the new channel takes too.
pub fn on_channel(state: &UpdateState, channel: Channel) -> UpdateState {
    let keep = state.downloaded_version.as_deref().is_some_and(|version| channel != Channel::Latest || !super::version::is_pre_release(version));
    let status = match state.status {
        Status::Disabled => Status::Disabled,
        _ if keep => Status::Downloaded,
        _ => Status::Idle,
    };
    UpdateState {
        status,
        channel,
        available_version: if keep { state.available_version.clone() } else { None },
        downloaded_version: if keep { state.downloaded_version.clone() } else { None },
        release_notes: if keep { state.release_notes.clone() } else { Vec::new() },
        omitted_release_count: if keep { state.omitted_release_count } else { 0 },
        download_percent: keep.then_some(100.0),
        can_retry: keep,
        message: if status == Status::Disabled { state.message.clone() } else { None },
        error_step: None,
        refused: false,
        ..state.clone()
    }
}
