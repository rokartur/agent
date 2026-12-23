//! Agent's own updates (T3-159): the app checks the Agent releases on the channel it shares with the CLI, downloads
//! its package in the background, checks the signature, and swaps it in on a restart the user picks. The installed
//! version stays aside until the new one starts, and comes back by itself when the new one does not (`install.rs`).
//! From the same place the user updates the Agent CLI that `agent serve` runs (`cli.rs`).
//!
//! The steps run on threads of their own; each change of the state goes to the page as the `update-state` event, the
//! CLI update's as `update-cli`. Every command also returns the state, so a page that missed an event catches up. Each
//! change counts the state's `revision` up, and the page keeps the highest it has seen: a command's answer that
//! arrives after a newer event cannot take the newer state back.
//!
//! Every program a step runs is the system's own, by its absolute path, with nothing of the user's environment that
//! could change what it checks (`tools.rs`).

mod channel;
mod cli;
mod feed;
mod install;
mod manifest;
mod stage;
pub mod state;
pub(crate) mod tools;
mod version;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ade_core::policy::{UpdateLimits, UpdateMode};
use tauri::{AppHandle, Emitter, Manager, State};

pub use cli::{CliCheck, CliUpdate};
use feed::{Offer, Platform, Source};
use install::Launch;
use stage::{Installation, Trust};
pub use state::{Channel, Status, Step, UpdateState};

pub const STATE_EVENT: &str = "update-state";
pub const CLI_EVENT: &str = "update-cli";
/// GitHub allows 60 unauthenticated API calls an hour per address; the CLI checks once a day too.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_STAMP: &str = "update-check";
/// Before the first automatic check, so a start is not slowed by it.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(15);

/// What the updater works with, fixed at start.
pub struct Env {
    pub limits: UpdateLimits,
    /// Who set `limits`, for the refusals.
    pub owner: String,
    /// The home whose `.agents/settings.json` holds the channel.
    pub home: PathBuf,
    /// The app's store root, `~/.agents/app`, where the install record lives.
    pub root: PathBuf,
    pub current: String,
    pub installation: Result<Installation, String>,
    pub platform: Option<Platform>,
    pub source: Source,
    pub trust: Result<Trust, String>,
    /// Checks and downloads on their own: off for benches, tests driven over CDP and the isolated tests.
    pub automatic: bool,
    /// Starts the installed app once this process exits (`install::restart_after_exit`); tests record the call instead.
    pub relaunch: Relaunch,
}

pub type Relaunch = fn(u32, &Path, &Path, Option<(&Path, &Path)>) -> Result<(), String>;

fn effective_channel(limits: &UpdateLimits, saved: Channel) -> Channel {
    match (limits.mode, saved) {
        (Some(UpdateMode::Off), _) => Channel::Off,
        (Some(UpdateMode::Auto), Channel::Off) => Channel::Latest,
        (_, Channel::PreRelease) if limits.allow_nightly == Some(false) => Channel::Latest,
        _ => saved,
    }
}

/// The channels a user may pick under `limits`.
pub fn allowed_channels(limits: &UpdateLimits) -> Vec<Channel> {
    if limits.mode == Some(UpdateMode::Off) {
        return Vec::new();
    }
    [Channel::Latest, Channel::PreRelease, Channel::Off].into_iter().filter(|channel| effective_channel(limits, *channel) == *channel).collect()
}

impl Env {
    fn channel(&self) -> Channel {
        effective_channel(&self.limits, channel::read(&self.home))
    }

    /// Why this build does not update itself, if it does not.
    fn disabled(&self) -> Option<String> {
        if self.limits.mode == Some(UpdateMode::Off) {
            return Some(format!("{} manages updates.", self.owner));
        }
        if let Err(reason) = &self.installation {
            return Some(reason.clone());
        }
        if self.platform.is_none() {
            return Some("Agent has no release package for this system, so it does not update itself. Download a release from github.com/rokartur/agent/releases.".into());
        }
        self.trust.as_ref().err().cloned()
    }
}

#[derive(Clone, Debug)]
struct Staged {
    version: String,
    /// The checked app or folder, ready to swap in.
    app: PathBuf,
    /// Its staging folder, removed with it.
    dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Check,
    Download,
    Install,
}

type Notify = Box<dyn Fn(&UpdateState) + Send + Sync>;

struct Inner {
    env: Env,
    state: Mutex<UpdateState>,
    busy: Mutex<Option<Busy>>,
    cancel: AtomicBool,
    offer: Mutex<Option<Offer>>,
    staged: Mutex<Option<Staged>>,
    notify: Notify,
    cli: Arc<cli::CliJob>,
}

/// The app's updater, managed by Tauri.
#[derive(Clone)]
pub struct Updater(Arc<Inner>);

/// What the start settled before the window opened (`settle_launch`).
static LAUNCH: OnceLock<Launch> = OnceLock::new();

/// To run in `main` before CEF starts: settles an install the last run made, counts starts of a new version and puts
/// the last working version back after `MAX_UNCONFIRMED_LAUNCHES` starts that never opened a window. Returns true when
/// this process must exit now because the restored version starts in its place.
pub fn settle_launch(root: &Path) -> bool {
    let current = env!("CARGO_PKG_VERSION");
    let installation = std::env::current_exe().ok().and_then(|exe| stage::installation(&exe).ok());
    let launch = install::on_launch(root, current, installation.as_ref());
    let exit = match (&launch, &installation) {
        (Launch::Restart { app, pending }, Some(installation)) => {
            eprintln!("ade: version {current} did not start after its update; starting the previous version from {}", app.display());
            let pending = pending.as_ref().map(|(incoming, aside)| (incoming.as_path(), aside.as_path()));
            install::restart_after_exit(std::process::id(), app, &installation.exe, pending).is_ok()
        }
        _ => false,
    };
    let _ = LAUNCH.set(launch);
    exit
}

/// The updater for the running app; `automatic` checks once a day and downloads what it finds.
pub fn init(app: &AppHandle, root: &Path, automatic: bool) -> Updater {
    let exe = std::env::current_exe().map_err(|error| format!("Agent cannot find its own binary ({error}), so it does not update itself."));
    let platform = feed::platform();
    let policy = app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().policy.clone();
    let limits = policy.updates.clone();
    let env = Env {
        home: std::env::home_dir().unwrap_or_default(),
        root: root.to_path_buf(),
        current: env!("CARGO_PKG_VERSION").to_string(),
        installation: exe.and_then(|exe| stage::installation(&exe)),
        platform,
        source: limits.feed_url.clone().map(Source::Mirror).unwrap_or_else(Source::from_env),
        limits,
        owner: policy.owner(),
        trust: stage::requirement(&app.config().identifier).map(|requirement| {
            let release = Trust { requirement, key: manifest::Key::release(), target: platform.map_or_else(String::new, |platform| platform.target.to_string()) };
            #[cfg(debug_assertions)]
            let release = test_signer(release);
            release
        }),
        automatic,
        relaunch: install::restart_after_exit,
    };
    let emitter = app.clone();
    let notify: Notify = Box::new(move |state| {
        let _ = emitter.emit(STATE_EVENT, state);
    });
    let updater = Updater::new(env, notify);
    if updater.0.env.automatic && updater.0.state.lock().unwrap().status != Status::Disabled {
        let updater = updater.clone();
        std::thread::spawn(move || updater.run_automatic());
    }
    updater
}

/// The signer a test names, so the suite can run a whole update without Agent's release identity: a codesign
/// requirement on macOS, an Ed25519 public key in base64 elsewhere. A release build does not contain this.
#[cfg(debug_assertions)]
fn test_signer(release: Trust) -> Trust {
    match std::env::var("ADE_TEST_UPDATE_SIGNER") {
        Ok(requirement) if cfg!(target_os = "macos") => Trust { requirement, ..release },
        Ok(key) => Trust { key: manifest::Key::from_base64(&key), ..release },
        Err(_) => release,
    }
}

fn now_ms() -> f64 {
    install::now_ms() as f64
}

fn is_refusal(message: &str) -> bool {
    message.starts_with("Refused the update")
}

impl Updater {
    pub fn new(env: Env, notify: Notify) -> Updater {
        let channel = env.channel();
        let mut state = state::initial(&env.current, channel, env.disabled());
        if let Ok(installation) = &env.installation {
            // A download of an earlier run is not trusted across restarts: it is fetched and checked again.
            stage::clear_leftovers(installation, None);
        }
        match LAUNCH.get() {
            Some(Launch::NotApplied { target }) => {
                state.not_applied_version = Some(target.clone());
                state.message = Some(format!("The update to {target} did not take, so Agent {} keeps running with your data as it was. Download it again to retry.", env.current));
            }
            Some(Launch::RolledBack { target }) => {
                state.rolled_back_from = Some(target.clone());
                state.message = Some(format!("Agent {target} did not start after the update, so Agent put {} back. Your sessions and settings stay as they were.", env.current));
            }
            _ => {}
        }
        Updater(Arc::new(Inner {
            env,
            state: Mutex::new(state),
            busy: Mutex::new(None),
            cancel: AtomicBool::new(false),
            offer: Mutex::new(None),
            staged: Mutex::new(None),
            notify,
            cli: Arc::new(cli::CliJob::default()),
        }))
    }

    pub fn state(&self) -> UpdateState {
        self.0.state.lock().unwrap().clone()
    }

    /// Changes the state one revision on and tells the page. The notices may cross on their way; the revision orders them.
    fn set(&self, change: impl FnOnce(&UpdateState) -> UpdateState) -> UpdateState {
        let next = {
            let mut state = self.0.state.lock().unwrap();
            let revision = state.revision + 1;
            *state = UpdateState { revision, ..change(&state) };
            state.clone()
        };
        (self.0.notify)(&next);
        next
    }

    /// Takes the one slot for a step; another step running is the answer instead.
    fn claim(&self, step: Busy) -> Result<BusyGuard, String> {
        let mut busy = self.0.busy.lock().unwrap();
        if let Some(running) = *busy {
            return Err(format!(
                "Agent is busy with the update ({}). Wait for it to finish, or cancel it.",
                match running {
                    Busy::Check => "checking",
                    Busy::Download => "downloading",
                    Busy::Install => "installing",
                }
            ));
        }
        *busy = Some(step);
        self.0.cancel.store(false, Ordering::SeqCst);
        Ok(BusyGuard(self.clone()))
    }

    fn ready(&self) -> Result<(&Installation, &Platform, &Trust), String> {
        let env = &self.0.env;
        if let Some(reason) = env.disabled() {
            return Err(reason);
        }
        match (&env.installation, &env.platform, &env.trust) {
            (Ok(installation), Some(platform), Ok(trust)) => Ok((installation, platform, trust)),
            _ => Err(env.disabled().unwrap_or_default()),
        }
    }

    /// The new version's window is up: drops the backup the install kept, and says which version it came from.
    pub fn confirm_launch(&self) -> UpdateState {
        match install::confirm(&self.0.env.root, &self.0.env.current) {
            Some(from) => self.set(|state| UpdateState { message: Some(format!("Agent updated from {from} to {}. Your sessions and settings came along.", state.current_version)), ..state.clone() }),
            None => self.state(),
        }
    }

    /// Checks the channel now. `off` checks stable releases, as `agent update` does when asked.
    pub fn check(&self) -> Result<UpdateState, String> {
        self.ready()?;
        let _guard = self.claim(Busy::Check)?;
        let channel = self.0.env.channel();
        self.set(|state| state::on_check_start(&UpdateState { channel, ..state.clone() }));
        let (_, platform, _) = self.ready()?;
        let found = feed::fetch(&self.0.env.source).and_then(|releases| feed::offer(&releases, channel == Channel::PreRelease, &self.0.env.current, platform, &self.0.env.source));
        let _ = std::fs::create_dir_all(&self.0.env.root).and_then(|()| std::fs::write(self.0.env.root.join(CHECK_STAMP), channel.as_str()));
        let at = now_ms();
        Ok(match found {
            Ok(Some(offer)) => {
                let (version, notes, omitted) = (offer.version.clone(), offer.notes.clone(), offer.omitted);
                *self.0.offer.lock().unwrap() = Some(offer);
                self.set(|state| state::on_available(state, &version, notes, omitted, at))
            }
            Ok(None) => {
                *self.0.offer.lock().unwrap() = None;
                self.set(|state| state::on_up_to_date(state, at))
            }
            Err(error) => self.set(|state| state::on_check_failure(state, error.message(), at)),
        })
    }

    /// Downloads, unpacks and checks the offered update beside the installation. Blocks until done.
    pub fn download(&self) -> Result<UpdateState, String> {
        Ok(match self.begin_download()? {
            Some((offer, _guard, _)) => self.fetch(&offer),
            None => self.state(),
        })
    }

    /// Takes the slot for the download of the offer and says it started; None when that version is already downloaded.
    /// The command answers with this before the download runs, so a refusal, such as another step running, is its answer.
    fn begin_download(&self) -> Result<Option<(Offer, BusyGuard, UpdateState)>, String> {
        self.ready()?;
        let offer = self.0.offer.lock().unwrap().clone().ok_or("No update is offered yet. Check for updates first.")?;
        let guard = self.claim(Busy::Download)?;
        // Under the slot, so a download that finishes meanwhile is seen and not fetched again over its folder.
        if self.0.staged.lock().unwrap().as_ref().is_some_and(|staged| staged.version == offer.version) {
            return Ok(None);
        }
        let started = self.set(state::on_download_start);
        Ok(Some((offer, guard, started)))
    }

    /// The download `begin_download` started, to its end, while the caller holds the slot.
    fn fetch(&self, offer: &Offer) -> UpdateState {
        let (installation, platform, trust) = match self.ready() {
            Ok(ready) => ready,
            Err(error) => return self.set(|state| state::on_download_failure(state, &error)),
        };
        let (dir, archive) = stage::staging(installation, &offer.version);
        stage::clear_leftovers(installation, None);
        let last = Mutex::new(-1i64);
        let progress = |received: u64| {
            let percent = (received as f64 * 100.0 / offer.size as f64).min(100.0);
            let mut last = last.lock().unwrap();
            if percent.floor() as i64 != *last {
                *last = percent.floor() as i64;
                self.set(|state| state::on_download_progress(state, percent));
            }
        };
        let cancelled = || self.0.cancel.load(Ordering::SeqCst);
        let result = feed::download(&self.0.env.source, offer, &archive, &progress, &cancelled).and_then(|()| {
            if cancelled() {
                return Err(feed::CANCELLED.to_string());
            }
            self.set(state::on_verify_start);
            let staged = stage::unpack(&archive, &dir, platform.folder)?;
            let version = stage::verify(&staged, &installation.exe, trust, &self.0.env.current)?;
            if version != offer.version {
                return Err(format!("Refused the update, it carries version {version} where the release says {}.", offer.version));
            }
            Ok(staged)
        });
        let _ = std::fs::remove_file(&archive);
        match result {
            Ok(app) => {
                *self.0.staged.lock().unwrap() = Some(Staged { version: offer.version.clone(), app, dir });
                self.set(|state| state::on_downloaded(state, &offer.version))
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(&dir);
                if is_refusal(&error) {
                    eprintln!("ade: {error}");
                    self.set(|state| state::on_refused(state, &format!("{error} It was deleted; Agent {} keeps running.", self.0.env.current)))
                } else {
                    let message = if error.contains("Permission denied") || error.contains("Operation not permitted") || error.contains("Access is denied") {
                        format!("{error} Agent cannot write beside {}. Move Agent to a folder you own, or download the new version by hand.", installation.app.display())
                    } else {
                        error
                    };
                    self.set(|state| state::on_download_failure(state, &message))
                }
            }
        }
    }

    /// Stops a running download; the offer stays.
    pub fn cancel(&self) -> UpdateState {
        self.0.cancel.store(true, Ordering::SeqCst);
        self.state()
    }

    /// Swaps the checked download in and schedules the start of the new version. On Ok the caller exits the app; on an
    /// error the installed version is as it was and keeps running.
    pub fn install(&self) -> Result<(), String> {
        let (installation, _, trust) = self.ready()?;
        let staged = self.0.staged.lock().unwrap().clone().ok_or("No update is downloaded yet.")?;
        let _guard = self.claim(Busy::Install)?;
        self.set(state::on_install_start);
        let fail = |message: String| {
            self.set(|state| state::on_install_failure(state, &message));
            Err(message)
        };
        // Checked again right before the swap: the folder sat beside the app since the download.
        match stage::verify(&staged.app, &installation.exe, trust, &self.0.env.current) {
            Ok(version) if version == staged.version => {}
            Ok(version) => return fail(format!("Refused the update, it now carries version {version}. Agent keeps running.")),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staged.dir);
                *self.0.staged.lock().unwrap() = None;
                self.set(|state| state::on_refused(&state::on_download_lost(state), &format!("{error} It was deleted; Agent keeps running.")));
                return Err(error);
            }
        }
        let backup = install::backup_path(&installation.app);
        let record = install::Record {
            from: self.0.env.current.clone(),
            target: staged.version.clone(),
            app: installation.app.clone(),
            backup: backup.clone(),
            started_at: install::now_ms(),
            launches: 0,
            rolled_back: false,
        };
        if let Err(error) = install::write_record(&self.0.env.root, &record) {
            return fail(format!("{error} Nothing was installed."));
        }
        let pending = if cfg!(windows) {
            Some((staged.app.as_path(), backup.as_path()))
        } else {
            if let Err(error) = install::swap(&installation.app, &staged.app, &backup) {
                let _ = std::fs::remove_file(self.0.env.root.join(install::RECORD));
                return fail(error);
            }
            None
        };
        if let Err(error) = (self.0.env.relaunch)(std::process::id(), &installation.app, &installation.exe, pending) {
            if pending.is_none() {
                let _ = install::swap(&installation.app, &backup, &staged.app);
            }
            let _ = std::fs::remove_file(self.0.env.root.join(install::RECORD));
            return fail(format!("{error} The update was put back aside; Agent keeps running."));
        }
        Ok(())
    }

    /// Saves `channel` for the app and the CLI, then checks it unless it is `off`.
    pub fn set_channel(&self, channel: Channel) -> Result<UpdateState, String> {
        if !allowed_channels(&self.0.env.limits).contains(&channel) {
            return Err(format!("{} does not allow this update channel.", self.0.env.owner));
        }
        if let Err(error) = channel::write(&self.0.env.home, channel) {
            self.set(|state| UpdateState { message: Some(error.clone()), error_step: Some(Step::Channel), ..state.clone() });
            return Err(error);
        }
        let next = self.set(|state| state::on_channel(state, channel));
        if next.downloaded_version.is_none()
            && let Some(staged) = self.0.staged.lock().unwrap().take()
        {
            let _ = std::fs::remove_dir_all(staged.dir);
        }
        *self.0.offer.lock().unwrap() = None;
        if channel == Channel::Off || next.status == Status::Disabled {
            return Ok(next);
        }
        self.check()
    }

    fn run_automatic(&self) {
        std::thread::sleep(FIRST_CHECK_AFTER);
        loop {
            let channel = self.0.env.channel();
            if channel != Channel::Off && due(&self.0.env.root.join(CHECK_STAMP), channel) && self.check().is_ok_and(|state| state.status == Status::Available) {
                let _ = self.download();
            }
            std::thread::sleep(Duration::from_secs(60 * 60));
        }
    }

    fn managed_cli(&self) -> Option<CliUpdate> {
        // The standalone CLI fetches its own release feed and channel. Never use it
        // when those choices would disagree with desktop policy.
        let limits = &self.0.env.limits;
        if limits.mode == Some(UpdateMode::Off) || limits.feed_url.is_some() || (limits.allow_nightly == Some(false) && channel::read(&self.0.env.home) == Channel::PreRelease) {
            return Some(CliUpdate { status: cli::CliStatus::Failed, message: Some(format!("{} manages CLI updates.", self.0.env.owner)), ..CliUpdate::idle() });
        }
        None
    }

    pub fn cli_state(&self) -> CliUpdate {
        self.managed_cli().unwrap_or_else(|| self.0.cli.snapshot())
    }
}

/// The slot a step holds until it is dropped, on whichever thread finishes the step.
struct BusyGuard(Updater);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        *self.0.0.busy.lock().unwrap() = None;
    }
}

/// The stamp holds the channel last checked, so a new channel checks at once.
fn due(stamp: &Path, channel: Channel) -> bool {
    let Ok(checked) = std::fs::read_to_string(stamp) else { return true };
    let age = std::fs::metadata(stamp).and_then(|meta| meta.modified()).ok().and_then(|modified| modified.elapsed().ok());
    checked != channel.as_str() || age.is_none_or(|age| age >= CHECK_EVERY)
}

async fn blocking<T: Send + 'static>(run: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(run).await.map_err(|error| format!("The update step stopped early ({error}). Agent keeps running; try again."))?
}

#[tauri::command]
pub fn update_state(updater: State<'_, Updater>) -> UpdateState {
    updater.state()
}

/// The page calls this once it is on screen: the version runs, so an install's backup can go. Off the main thread,
/// since that removes a whole app.
#[tauri::command]
pub async fn update_confirm_launch(updater: State<'_, Updater>) -> Result<UpdateState, String> {
    let updater = updater.inner().clone();
    blocking(move || Ok(updater.confirm_launch())).await
}

#[tauri::command]
pub async fn update_check(updater: State<'_, Updater>) -> Result<UpdateState, String> {
    let updater = updater.inner().clone();
    blocking(move || updater.check()).await
}

/// Takes the download's slot and answers at once with its first state; the `update-state` events follow its progress.
/// Why it cannot start, another step running for one, is the answer instead.
#[tauri::command]
pub fn update_download(updater: State<'_, Updater>) -> Result<UpdateState, String> {
    let Some((offer, guard, started)) = updater.begin_download()? else {
        return Ok(updater.state());
    };
    let running = updater.inner().clone();
    let spawned = std::thread::Builder::new().name("ade-update-download".into()).spawn(move || {
        running.fetch(&offer);
        drop(guard);
    });
    // The thread never started: its slot went with it, and the state says so.
    if let Err(error) = spawned {
        return Ok(updater.set(|state| state::on_download_failure(state, &format!("Agent could not start the download ({error}). Agent keeps running this version; try again."))));
    }
    Ok(started)
}

#[tauri::command]
pub fn update_cancel(updater: State<'_, Updater>) -> UpdateState {
    updater.cancel()
}

/// Installs the download and restarts into it. The app exits when the swap is done; an error leaves it running.
#[tauri::command]
pub async fn update_install(app: AppHandle, updater: State<'_, Updater>) -> Result<UpdateState, String> {
    if crate::window::working(app.state()) {
        return Err("A turn is still running. Your update is ready. Restart after the turn finishes.".to_string());
    }
    if app.windows().keys().any(|label| label.starts_with("pop-")) {
        return Err("Return detached tabs to the main window before restarting. Your update is ready.".to_string());
    }
    let running = updater.inner().clone();
    blocking(move || running.install()).await?;
    let state = updater.state();
    // Lets the reply reach the page before the window goes.
    let exiting = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        crate::window::quit(exiting);
    });
    Ok(state)
}

#[tauri::command]
pub async fn update_set_channel(updater: State<'_, Updater>, channel: Channel) -> Result<UpdateState, String> {
    let updater = updater.inner().clone();
    blocking(move || updater.set_channel(channel)).await
}

#[tauri::command]
pub fn update_cli_state(updater: State<'_, Updater>) -> CliUpdate {
    updater.cli_state()
}

/// Whether the CLI has a newer release, asked by the CLI itself on its own channel.
#[tauri::command]
pub async fn update_cli_check(updater: State<'_, Updater>) -> Result<CliCheck, String> {
    if let Some(blocked) = updater.managed_cli() {
        return Ok(CliCheck { message: blocked.message, ..CliCheck::default() });
    }
    blocking(|| Ok(cli::check(cli::find(&ade_core::agents::path()).as_deref()))).await
}

/// Answers at once: the job reads the CLI's version and runs the update on threads of its own.
#[tauri::command]
pub fn update_cli_start(app: AppHandle, updater: State<'_, Updater>) -> CliUpdate {
    let emitter = app.clone();
    if let Some(blocked) = updater.managed_cli() {
        return blocked;
    }
    let program = cli::find(&ade_core::agents::path());
    let state = updater.0.cli.start(
        program,
        Arc::new(move |state: &CliUpdate| {
            let _ = emitter.emit(CLI_EVENT, state);
        }),
    );
    let _ = app.emit(CLI_EVENT, &state);
    state
}

#[tauri::command]
pub fn update_cli_cancel(app: AppHandle, updater: State<'_, Updater>) -> CliUpdate {
    let state = updater.0.cli.cancel();
    let _ = app.emit(CLI_EVENT, &state);
    state
}

#[cfg(test)]
mod tests;
