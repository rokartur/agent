//! Devices: iOS Simulators, Android Emulators and Android phones, watched and driven beside a thread, as T3 Code's
//! Device panel does (`docs/user/devices.md` of T3 Code). This computer is one device host; another macOS or Linux
//! machine is one too, over `ssh`.
//!
//! Everything waits for consent. Until "Use devices" is on, no device tool runs: nothing is listed, booted or read.
//! A device streams only while a panel shows it, input reaches only a device a thread opened, and closing a panel
//! stops its stream without powering the device off. "Agents can use devices" is a second, separate setting: it
//! decides whether new agent sessions get the device tools (`agent.rs`), and the bridge checks it again on every call.
//! Each command takes typed values and runs fixed programs (`xcrun simctl`, `adb`, `emulator`, `axe`, `idb`, `ssh`)
//! with checked ids, never a line of the page's text.
//!
//! Integration: `mod devices;`, `devices::mcp::run()` for `--device-mcp` before CEF starts,
//! `.manage(devices::Devices::default())`, the commands below in `commands.rs` and `capabilities/default.json`,
//! `devices::listen_agents(&handle)` in `setup`, `devices::forget_window(app, &label)` when a window is destroyed, and
//! `devices::agent_mcp_server(&app, &store.root, &thread)` among a starting agent session's MCP servers. See
//! `plans/ade-t3-evidence/devices.md`.

mod actions;
mod agent;
mod config;
mod control;
mod discover;
mod exec;
mod frame;
pub mod mcp;
mod model;
mod ssh;
mod stream;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ade_core::store::Store;
use serde_json::json;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter as _, Manager as _, Window};

use config::Config;
use exec::{Exec, Local};
use model::{
    Booting, DeviceAction, DeviceConfigure, DeviceDetail, DeviceInput, DeviceSession, DeviceState, DeviceSummary, HostConfig, HostKind, HostStatus, HostSummary, HostTest, LOCAL, LOCAL_LABEL,
    Platform, Screenshot, StreamEvent, ToolVersion,
};

/// The event every window hears when the state changed: `{ "revision": n }`. The page reads `device_state` again.
pub const EVENT: &str = "device-state";
const TICKET_LIFE: Duration = Duration::from_secs(600);
const VERSION_LIMIT: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Devices {
    state: Mutex<State>,
    /// One listing at a time.
    listing: Mutex<()>,
    /// One change of `devices.json` at a time.
    writing: Mutex<()>,
    streams: Arc<Mutex<BTreeMap<u32, StreamEntry>>>,
    screens: Screens,
    next_stream: AtomicU32,
    revision: AtomicU64,
    tickets: Mutex<Vec<Ticket>>,
    /// Agent sessions' tokens, each bound to its thread.
    agents: Mutex<HashMap<String, String>>,
    notify: Mutex<Option<Notify>>,
}

/// The last screen size of each device in pixels, by `(host, device)`, from its stream or a screenshot.
type Screens = Arc<Mutex<HashMap<(String, String), (u32, u32)>>>;

/// Told the new revision after each change.
type Notify = Arc<dyn Fn(u64) + Send + Sync>;

/// A host's probe and its listing, or why they failed.
type Listed = Result<(discover::Probe, discover::Listing), String>;

/// A screenshot: the device it shows, and the PNG with its size in pixels.
struct Shot {
    device: DeviceSummary,
    png: Vec<u8>,
    width: u32,
    height: u32,
}

#[derive(Default)]
struct State {
    /// Loaded on first use; an error keeps devices off and is shown.
    config: Option<Result<Config, String>>,
    hosts: BTreeMap<String, HostState>,
    devices: Vec<DeviceSummary>,
    sessions: Vec<DeviceSession>,
    booting: Vec<Booting>,
    listed_at: Option<u64>,
    /// An iOS Simulator's screen in points, `(host, device)`, as its input tool measured it.
    points: HashMap<(String, String), (f64, f64)>,
}

struct HostState {
    summary: HostSummary,
    probe: Option<discover::Probe>,
}

struct StreamEntry {
    handle: stream::Handle,
    window: String,
    thread: String,
    host: String,
    device: String,
}

struct Ticket {
    id: String,
    host: HostConfig,
    expires: Instant,
}

/// What a command needs of the app: where the store is, which tools this computer has and where its emulator keeps
/// its images.
#[derive(Clone)]
pub(crate) struct Env {
    root: PathBuf,
    local: Local,
    avd_home: Option<PathBuf>,
}

impl Env {
    fn of(app: &AppHandle) -> Env {
        Env { root: app.state::<Mutex<Store>>().lock().unwrap().root.clone(), local: Local::current(), avd_home: discover::avd_home() }
    }

    fn control_dir(&self) -> Option<PathBuf> {
        // Windows' ssh cannot share a connection: asked to, it fails.
        if cfg!(windows) {
            return None;
        }
        let dir = self.root.join("ssh");
        std::fs::create_dir_all(&dir).ok()?;
        #[cfg(unix)]
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).ok()?;
        Some(dir)
    }

    fn exec(&self, host: &str, config: &Config) -> Result<Exec, String> {
        if host == LOCAL {
            return Ok(Exec::Local(self.local.clone()));
        }
        let configured = config.hosts.iter().find(|known| known.id() == host).ok_or_else(|| format!("No device host {host}. It may have been removed; refresh the list."))?;
        Ok(ssh::exec_for(configured, &self.local, self.control_dir()))
    }
}

fn valid_thread(thread: &str) -> Result<(), String> {
    if thread.is_empty() || thread.len() > 256 || thread.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("The device panel belongs to no thread.".into());
    }
    Ok(())
}

const OFF: &str = "Devices are off. Turn on Use devices in Settings → Devices first.";

impl Devices {
    fn set_notify(&self, notify: Notify) {
        let mut slot = self.notify.lock().unwrap();
        if slot.is_none() {
            *slot = Some(notify);
        }
    }

    fn changed(&self) {
        let revision = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        let notify = self.notify.lock().unwrap().clone();
        if let Some(notify) = notify {
            notify(revision);
        }
    }

    /// The settings, read once; a file that could not be read is read again, as the user may have fixed it.
    fn config(&self, env: &Env) -> Result<Config, String> {
        let mut state = self.state.lock().unwrap();
        if !matches!(state.config, Some(Ok(_))) {
            state.config = Some(config::load(&env.root));
        }
        state.config.clone().unwrap_or_else(|| Ok(Config::default()))
    }

    fn enabled_config(&self, env: &Env) -> Result<Config, String> {
        let config = self.config(env)?;
        if config.enabled { Ok(config) } else { Err(OFF.into()) }
    }

    fn state(&self, env: &Env) -> DeviceState {
        let loaded = self.config(env);
        let state = self.state.lock().unwrap();
        let (config, notice) = match loaded {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error)),
        };
        let mut hosts = vec![host_summary(LOCAL, LOCAL_LABEL, HostKind::Local, &config, &state)];
        hosts.extend(config.hosts.iter().map(|host| host_summary(host.id(), host.label(), HostKind::Ssh, &config, &state)));
        let enabled = config.enabled;
        DeviceState {
            enabled,
            agent_access: config.agent_access,
            onboarding_completed: config.onboarding_completed,
            hosts,
            devices: if enabled { state.devices.clone() } else { vec![] },
            sessions: if enabled { state.sessions.clone() } else { vec![] },
            booting: if enabled { state.booting.clone() } else { vec![] },
            sources: config.hosts.clone(),
            listed_at: state.listed_at,
            notice,
            revision: self.revision.load(Ordering::SeqCst),
        }
    }

    fn configure(&self, env: &Env, change: &DeviceConfigure) -> Result<DeviceState, String> {
        let _one = self.writing.lock().unwrap();
        let mut config = self.config(env).map_err(|error| format!("{error} Nothing was changed."))?;
        if let Some(enabled) = change.enabled {
            config.enabled = enabled;
        }
        if let Some(agent_access) = change.agent_access {
            config.agent_access = agent_access;
        }
        if let Some(done) = change.onboarding_completed {
            config.onboarding_completed = done;
        }
        let turned_off = change.enabled == Some(false);
        // As in T3 Code, turning devices off takes agents' access too: turning them on again never grants it.
        if turned_off {
            config.agent_access = false;
        }
        config::save(&env.root, &config)?;
        {
            let mut state = self.state.lock().unwrap();
            state.config = Some(Ok(config));
            if turned_off {
                // Off stops what runs for devices: every stream; listing and sessions start over when it is on again.
                state.devices.clear();
                state.sessions.clear();
                state.booting.clear();
                state.hosts.clear();
                state.points.clear();
                state.listed_at = None;
            }
        }
        if turned_off {
            self.stop_streams(|_| true);
            self.agents.lock().unwrap().clear();
        }
        self.changed();
        Ok(self.state(env))
    }

    /// Lists the devices of every host, or of `only`. Hosts are asked side by side.
    fn refresh(&self, env: &Env, only: Option<&str>) -> Result<DeviceState, String> {
        let config = self.enabled_config(env)?;
        let _one = self.listing.lock().unwrap();
        let mut ids: Vec<String> = std::iter::once(LOCAL.to_string()).chain(config.hosts.iter().map(|host| host.id().to_string())).collect();
        if let Some(only) = only {
            if !ids.iter().any(|id| id == only) {
                return Err(format!("No device host {only}."));
            }
            ids.retain(|id| id == only);
        }
        {
            let mut state = self.state.lock().unwrap();
            for id in &ids {
                let entry = state.hosts.entry(id.clone()).or_insert_with(|| HostState { summary: blank_summary(id, &config), probe: None });
                entry.summary.status = HostStatus::Starting;
            }
        }
        self.changed();
        let avd_home = env.avd_home.clone();
        let results: Vec<(String, Listed)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = ids
                .iter()
                .map(|id| {
                    let (env, config, avd_home) = (env.clone(), &config, avd_home.clone());
                    scope.spawn(move || {
                        let listed = env.exec(id, config).and_then(|exec| {
                            let probe = if id == LOCAL { discover::probe_local(&exec) } else { remote_probe(&exec, id, config)? };
                            let avds = if id == LOCAL { avd_home.as_deref() } else { None };
                            Ok((probe.clone(), discover::list(&exec, id, &probe, avds)))
                        });
                        (id.clone(), listed)
                    })
                })
                .collect();
            jobs.into_iter().map(|job| job.join().unwrap_or_else(|_| (String::new(), Err("The listing stopped unexpectedly.".into())))).collect()
        });
        {
            let mut state = self.state.lock().unwrap();
            if !state.config.as_ref().is_some_and(|config| config.as_ref().is_ok_and(|config| config.enabled)) {
                return Err(OFF.into());
            }
            for (id, result) in results {
                let mut summary = blank_summary(&id, &config);
                state.devices.retain(|device| device.host != id);
                match result {
                    Ok((probe, listing)) => {
                        summary.platforms = probe.platforms();
                        summary.ios_input = probe.ios_input.clone();
                        summary.status = HostStatus::Ready;
                        summary.incomplete = listing.incomplete.iter().map(|(platform, _)| *platform).collect();
                        summary.incomplete.dedup();
                        let notes: Vec<String> = listing.incomplete.iter().map(|(_, why)| why.clone()).chain(listing.waiting.iter().cloned()).collect();
                        summary.detail = (!notes.is_empty()).then(|| notes.join("\n"));
                        state.devices.extend(listing.devices);
                        state.hosts.insert(id.clone(), HostState { summary, probe: Some(probe) });
                    }
                    Err(error) => {
                        summary.status = HostStatus::Failed;
                        summary.detail = Some(error);
                        state.hosts.insert(id.clone(), HostState { summary, probe: None });
                    }
                }
            }
            state.devices.sort_by(|a, b| (a.host != LOCAL, &a.host, a.platform, a.physical, !a.booted, &a.name).cmp(&(b.host != LOCAL, &b.host, b.platform, b.physical, !b.booted, &b.name)));
            // A session whose device went away, such as an emulator closed from its own window, ends.
            let listed: Vec<(String, String)> = state.devices.iter().map(|device| (device.host.clone(), device.id.clone())).collect();
            let gone: Vec<DeviceSession> = state.sessions.iter().filter(|session| !listed.contains(&(session.host.clone(), session.device.clone()))).cloned().collect();
            state.sessions.retain(|session| listed.contains(&(session.host.clone(), session.device.clone())));
            state.listed_at = Some(stream::now_ms());
            drop(state);
            self.stop_streams(|entry| gone.iter().any(|session| session.thread == entry.thread && session.host == entry.host && session.device == entry.device));
        }
        self.changed();
        Ok(self.state(env))
    }

    fn device(&self, host: &str, id: &str) -> Result<DeviceSummary, String> {
        let state = self.state.lock().unwrap();
        state.devices.iter().find(|device| device.host == host && device.id == id).cloned().ok_or_else(|| format!("Device {id} was not found on host {host}. Refresh the list."))
    }

    /// A device a thread opened: only those take input, stream or change.
    fn opened(&self, host: &str, id: &str) -> Result<DeviceSummary, String> {
        let device = self.device(host, id)?;
        if !self.state.lock().unwrap().sessions.iter().any(|session| session.host == host && session.device == id) {
            return Err(format!("Open {} in a Device panel first.", device.name));
        }
        Ok(device)
    }

    /// Opens a device in `thread`'s panel, starting it when it is off and `boot` allows.
    fn open(&self, env: &Env, thread: &str, host: &str, id: &str, boot: bool, by_agent: bool) -> Result<DeviceSession, String> {
        let config = self.enabled_config(env)?;
        valid_thread(thread)?;
        let device = self.device(host, id)?;
        if self.state.lock().unwrap().booting.iter().any(|booting| booting.device.host == host && booting.device.id == id) {
            return Err(format!("{} is starting. Wait for it, then open it again.", device.name));
        }
        if let Some(open) =
            self.state.lock().unwrap().sessions.iter().find(|session| session.thread == thread && session.host == host && (session.device == id || session.opened_as.as_deref() == Some(id)))
        {
            return Ok(open.clone());
        }
        let mut opened_id = device.id.clone();
        if !device.booted {
            if !boot {
                return Err(format!("{} is off. Start it to open it.", device.name));
            }
            let exec = env.exec(host, &config)?;
            self.state.lock().unwrap().booting.push(Booting { device: device.clone(), thread: thread.into() });
            self.changed();
            let booted = control::boot(&exec, &device, &env.root.join("logs"));
            self.state.lock().unwrap().booting.retain(|booting| !(booting.device.host == host && booting.device.id == id));
            match booted {
                Ok(new_id) => opened_id = new_id,
                Err(error) => {
                    self.changed();
                    return Err(error);
                }
            }
            // The list now shows it running, under the id it runs as.
            let _ = self.refresh(env, Some(host));
        }
        let session = DeviceSession {
            thread: thread.into(),
            host: host.into(),
            device: opened_id.clone(),
            opened_as: (opened_id != device.id).then(|| device.id.clone()),
            platform: device.platform,
            opened_at: stream::now_ms(),
            by_agent,
        };
        {
            let mut state = self.state.lock().unwrap();
            if !state.devices.iter().any(|known| known.host == host && known.id == opened_id) {
                // The listing has not caught up with a device that just started.
                state.devices.push(DeviceSummary { id: opened_id.clone(), booted: true, ..device.clone() });
            }
            state.sessions.retain(|known| !(known.thread == thread && known.host == host && known.device == opened_id));
            state.sessions.push(session.clone());
        }
        self.changed();
        Ok(session)
    }

    /// Closes `thread`'s device, or all of its devices; `shutdown` also turns simulators and emulators off.
    fn close(&self, env: &Env, thread: &str, host: Option<&str>, id: Option<&str>, shutdown: bool) -> Result<(), String> {
        let closing: Vec<DeviceSession> = {
            let mut state = self.state.lock().unwrap();
            let matches = |session: &DeviceSession| {
                session.thread == thread && host.is_none_or(|host| session.host == host) && id.is_none_or(|id| session.device == id || session.opened_as.as_deref() == Some(id))
            };
            let closing: Vec<DeviceSession> = state.sessions.iter().filter(|session| matches(session)).cloned().collect();
            state.sessions.retain(|session| !matches(session));
            closing
        };
        self.stop_streams(|entry| closing.iter().any(|session| session.thread == entry.thread && session.host == entry.host && session.device == entry.device));
        self.changed();
        if !shutdown {
            return Ok(());
        }
        let config = self.enabled_config(env)?;
        let mut errors = Vec::new();
        for session in &closing {
            if let Err(error) = self.power_off(env, &config, &session.host, &session.device) {
                errors.push(error);
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
    }

    /// Turns a simulator or emulator off, closing it in every thread.
    fn shutdown(&self, env: &Env, host: &str, id: &str) -> Result<(), String> {
        let config = self.enabled_config(env)?;
        self.device(host, id)?;
        self.state.lock().unwrap().sessions.retain(|session| !(session.host == host && session.device == id));
        self.stop_streams(|entry| entry.host == host && entry.device == id);
        self.changed();
        self.power_off(env, &config, host, id)
    }

    fn power_off(&self, env: &Env, config: &Config, host: &str, id: &str) -> Result<(), String> {
        let device = self.device(host, id)?;
        if device.physical {
            return Ok(());
        }
        control::shutdown(&env.exec(host, config)?, &device)?;
        self.screens.lock().unwrap().remove(&(host.to_string(), id.to_string()));
        let _ = self.refresh(env, Some(host));
        Ok(())
    }

    fn stop_streams(&self, which: impl Fn(&StreamEntry) -> bool) {
        let stopped: Vec<StreamEntry> = {
            let mut streams = self.streams.lock().unwrap();
            let ids: Vec<u32> = streams.iter().filter(|(_, entry)| which(entry)).map(|(id, _)| *id).collect();
            ids.into_iter().filter_map(|id| streams.remove(&id)).collect()
        };
        for entry in stopped {
            entry.handle.stop();
        }
    }

    /// Starts a stream of an opened device for `window`; frames and events go to the page's channels.
    fn stream_start(&self, env: &Env, window: &str, thread: &str, host: &str, id: &str, pump: impl FnOnce(Exec, DeviceSummary) -> Result<Box<dyn stream::Pump>, String>) -> Result<u32, String> {
        let config = self.enabled_config(env)?;
        valid_thread(thread)?;
        let device = self.opened(host, id)?;
        if !self.state.lock().unwrap().sessions.iter().any(|session| session.thread == thread && session.host == host && session.device == id) {
            return Err(format!("Open {} in this thread's Device panel first.", device.name));
        }
        let exec = env.exec(host, &config)?;
        let pump = pump(exec, device)?;
        let stream_id = self.next_stream.fetch_add(1, Ordering::SeqCst) + 1;
        let streams = self.streams.clone();
        // Held until the stream is registered, so one that ends at once is removed after, not before.
        let mut registered = self.streams.lock().unwrap();
        let handle = stream::start(BoxedPump(pump), move || {
            streams.lock().unwrap().remove(&stream_id);
        });
        registered.insert(stream_id, StreamEntry { handle, window: window.into(), thread: thread.into(), host: host.into(), device: id.into() });
        Ok(stream_id)
    }

    fn stream_stop(&self, stream_id: u32) {
        let removed = self.streams.lock().unwrap().remove(&stream_id);
        if let Some(entry) = removed {
            entry.handle.stop();
        }
    }

    /// The screen's size in pixels, from the last frame or screenshot, else read now.
    fn screen_size(&self, exec: &Exec, device: &DeviceSummary) -> Result<(u32, u32), String> {
        let key = (device.host.clone(), device.id.clone());
        if let Some(size) = self.screens.lock().unwrap().get(&key).copied() {
            return Ok(size);
        }
        let image = control::screen(exec, device, false)?;
        let size = frame::size(&image).ok_or("The screen could not be read.")?;
        self.screens.lock().unwrap().insert(key, size);
        Ok(size)
    }

    fn input(&self, env: &Env, host: &str, id: &str, input: &DeviceInput) -> Result<(), String> {
        let config = self.enabled_config(env)?;
        control::validate(input)?;
        let device = self.opened(host, id)?;
        let exec = env.exec(host, &config)?;
        let ios_input = self.state.lock().unwrap().hosts.get(host).and_then(|known| known.probe.as_ref()).and_then(|probe| probe.ios_input.clone());
        let size = self.screen_size(&exec, &device)?;
        let points = match (device.platform, ios_input.as_deref()) {
            (Platform::Ios, Some(tool)) => {
                let key = (host.to_string(), id.to_string());
                let known = self.state.lock().unwrap().points.get(&key).copied();
                match known.or_else(|| control::ios_points(&exec, tool, id)) {
                    Some(points) => {
                        self.state.lock().unwrap().points.insert(key, points);
                        Some(points)
                    }
                    None => None,
                }
            }
            _ => None,
        };
        control::send(&exec, &device, input, size, ios_input.as_deref(), points)?;
        for entry in self.streams.lock().unwrap().values().filter(|entry| entry.host == host && entry.device == id) {
            entry.handle.touched();
        }
        Ok(())
    }

    fn detail(&self, env: &Env, host: &str, id: &str) -> Result<DeviceDetail, String> {
        let config = self.enabled_config(env)?;
        let device = self.opened(host, id)?;
        let exec = env.exec(host, &config)?;
        let ios_input = self.state.lock().unwrap().hosts.get(host).and_then(|known| known.probe.as_ref()).and_then(|probe| probe.ios_input.clone());
        let (settings, foreground_app) = actions::read(&exec, &device);
        Ok(DeviceDetail {
            host: host.into(),
            device: id.into(),
            platform: device.platform,
            settings,
            foreground_app,
            supports: actions::supports(&device),
            input: control::input_support(&device, ios_input.as_deref()),
            read_at: stream::now_ms(),
        })
    }

    fn action(&self, env: &Env, host: &str, id: &str, action: &DeviceAction) -> Result<DeviceDetail, String> {
        let config = self.enabled_config(env)?;
        actions::validate(action)?;
        let device = self.opened(host, id)?;
        actions::run(&env.exec(host, &config)?, &device, action)?;
        if matches!(action, DeviceAction::SetOrientation { .. }) {
            self.screens.lock().unwrap().remove(&(host.to_string(), id.to_string()));
            self.state.lock().unwrap().points.remove(&(host.to_string(), id.to_string()));
        }
        for entry in self.streams.lock().unwrap().values().filter(|entry| entry.host == host && entry.device == id) {
            entry.handle.touched();
        }
        self.detail(env, host, id)
    }

    fn screen_of(&self, env: &Env, host: &str, id: &str) -> Result<(u32, u32), String> {
        let config = self.enabled_config(env)?;
        let device = self.opened(host, id)?;
        self.screen_size(&env.exec(host, &config)?, &device)
    }

    /// The screen as a PNG.
    fn screenshot_png(&self, env: &Env, host: &str, id: &str) -> Result<Shot, String> {
        let config = self.enabled_config(env)?;
        let device = self.opened(host, id)?;
        let png = control::screen(&env.exec(host, &config)?, &device, true)?;
        let (width, height) = frame::size(&png).ok_or("The screen could not be read.")?;
        self.screens.lock().unwrap().insert((host.to_string(), id.to_string()), (width, height));
        Ok(Shot { device, png, width, height })
    }

    /// Saves the screen as a PNG in Downloads.
    fn screenshot(&self, env: &Env, host: &str, id: &str, downloads: &Path) -> Result<Screenshot, String> {
        let Shot { device, png, width, height } = self.screenshot_png(env, host, id)?;
        std::fs::create_dir_all(downloads).map_err(|error| format!("Cannot create {}: {error}", downloads.display()))?;
        let name: String = device.name.chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '-' }).collect();
        let base = format!("{} {}", name.trim(), timestamp(stream::now_ms() / 1000));
        let path = (1..).map(|n| if n == 1 { downloads.join(format!("{base}.png")) } else { downloads.join(format!("{base} {n}.png")) }).find(|path| !path.exists()).unwrap_or_default();
        std::fs::write(&path, png).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
        Ok(Screenshot { width, height, path: Some(path.to_string_lossy().into_owned()) })
    }

    /// The device tools' versions on every host, for "Check versions".
    fn versions(&self, env: &Env) -> Result<Vec<ToolVersion>, String> {
        let config = self.enabled_config(env)?;
        let ids: Vec<String> = std::iter::once(LOCAL.to_string()).chain(config.hosts.iter().map(|host| host.id().to_string())).collect();
        let mut versions = Vec::new();
        for id in ids {
            let exec = env.exec(&id, &config)?;
            versions.extend(tool_versions(&exec, &id));
        }
        Ok(versions)
    }

    /// Tests a host before it is saved. A new host, with no id, gets one from its label.
    fn host_test(&self, env: &Env, host: &HostConfig) -> Result<HostTest, String> {
        let mut host = host.clone();
        if host.id().is_empty() {
            let config = self.config(env).unwrap_or_default();
            let taken: Vec<&str> = config.hosts.iter().map(HostConfig::id).collect();
            let HostConfig::Ssh { id, label, .. } = &mut host;
            *id = config::new_host_id(label, &taken);
        }
        let host = &host;
        let (mut test, _) = ssh::test(host, &env.local, env.control_dir());
        if test.ok {
            let id = random_id()?;
            let mut tickets = self.tickets.lock().unwrap();
            tickets.retain(|ticket| ticket.expires > Instant::now());
            tickets.push(Ticket { id: id.clone(), host: host.clone(), expires: Instant::now() + TICKET_LIFE });
            test.ticket = Some(id);
        }
        Ok(test)
    }

    /// Saves the host a passed test was given `ticket` for, once.
    fn host_save(&self, env: &Env, ticket: &str) -> Result<DeviceState, String> {
        let _one = self.writing.lock().unwrap();
        let host = {
            let mut tickets = self.tickets.lock().unwrap();
            let at = tickets
                .iter()
                .position(|known| known.id == ticket && known.expires > Instant::now())
                .ok_or("Test the connection again: a host is saved only after a test that passed, within ten minutes.")?;
            tickets.remove(at).host
        };
        let mut config = self.config(env).map_err(|error| format!("{error} Nothing was saved."))?;
        match config.hosts.iter_mut().find(|known| known.id() == host.id()) {
            Some(known) => *known = host,
            None => config.hosts.push(host),
        }
        config::save(&env.root, &config)?;
        self.state.lock().unwrap().config = Some(Ok(config));
        self.changed();
        Ok(self.state(env))
    }

    fn host_remove(&self, env: &Env, id: &str) -> Result<DeviceState, String> {
        let _one = self.writing.lock().unwrap();
        let mut config = self.config(env).map_err(|error| format!("{error} Nothing was changed."))?;
        let before = config.hosts.len();
        config.hosts.retain(|host| host.id() != id);
        if config.hosts.len() == before {
            return Err(format!("No device host {id}."));
        }
        config::save(&env.root, &config)?;
        {
            let mut state = self.state.lock().unwrap();
            state.config = Some(Ok(config));
            state.hosts.remove(id);
            state.devices.retain(|device| device.host != id);
            state.sessions.retain(|session| session.host != id);
            state.booting.retain(|booting| booting.device.host != id);
        }
        self.stop_streams(|entry| entry.host == id);
        self.changed();
        Ok(self.state(env))
    }

    /// The session an agent's token belongs to, while agents may use devices.
    fn agent_thread(&self, env: &Env, token: &str) -> Result<String, String> {
        let config = self.config(env).unwrap_or_default();
        if !config.enabled || !config.agent_access {
            return Err(agent::ACCESS_OFF.into());
        }
        self.agents.lock().unwrap().get(token).cloned().ok_or_else(|| agent::ACCESS_OFF.into())
    }
}

/// `Box<dyn Pump>` as a `Pump`.
struct BoxedPump(Box<dyn stream::Pump>);

impl stream::Pump for BoxedPump {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        self.0.read()
    }
    fn frame(&mut self, bytes: Vec<u8>) -> bool {
        self.0.frame(bytes)
    }
    fn event(&mut self, event: StreamEvent) -> bool {
        self.0.event(event)
    }
    fn size(&mut self, width: u32, height: u32) {
        self.0.size(width, height)
    }
}

/// The app's stream: reads the device and sends over the page's channels.
struct ChannelPump {
    exec: Exec,
    device: DeviceSummary,
    frames: Channel<InvokeResponseBody>,
    events: Channel<StreamEvent>,
    screens: Screens,
}

impl stream::Pump for ChannelPump {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        control::screen(&self.exec, &self.device, false)
    }
    fn frame(&mut self, bytes: Vec<u8>) -> bool {
        self.frames.send(InvokeResponseBody::Raw(bytes)).is_ok()
    }
    fn event(&mut self, event: StreamEvent) -> bool {
        self.events.send(event).is_ok()
    }
    fn size(&mut self, width: u32, height: u32) {
        self.screens.lock().unwrap().insert((self.device.host.clone(), self.device.id.clone()), (width, height));
    }
}

fn blank_summary(id: &str, config: &Config) -> HostSummary {
    let (label, kind) = if id == LOCAL {
        (LOCAL_LABEL.to_string(), HostKind::Local)
    } else {
        (config.hosts.iter().find(|host| host.id() == id).map(|host| host.label().to_string()).unwrap_or_else(|| id.to_string()), HostKind::Ssh)
    };
    HostSummary { id: id.into(), label, kind, status: HostStatus::Idle, detail: None, platforms: vec![], incomplete: vec![], ios_input: None }
}

fn host_summary(id: &str, label: &str, kind: HostKind, config: &Config, state: &State) -> HostSummary {
    if !config.enabled {
        return HostSummary { id: id.into(), label: label.into(), kind, status: HostStatus::Disabled, detail: None, platforms: vec![], incomplete: vec![], ios_input: None };
    }
    match state.hosts.get(id) {
        Some(known) => HostSummary { label: label.into(), ..known.summary.clone() },
        None => HostSummary { label: label.into(), ..blank_summary(id, config) },
    }
}

/// Asks another machine what it can run; an `ssh` failure says what to do.
fn remote_probe(exec: &Exec, id: &str, config: &Config) -> Result<discover::Probe, String> {
    let out = exec.run_script(discover::PROBE_SCRIPT, Duration::from_secs(45))?;
    if !out.ok() {
        let target = config.hosts.iter().find(|host| host.id() == id).map(|HostConfig::Ssh { target, .. }| target.clone()).unwrap_or_default();
        return Err(ssh::explain(&target, &out).unwrap_or_else(|| format!("SSH to {target} failed: {}.", out.reason())));
    }
    let probe = discover::parse_probe(&out.text());
    if !matches!(probe.os.as_str(), "Darwin" | "Linux") {
        return Err("This host does not run macOS or Linux, which SSH device hosts need.".into());
    }
    Ok(probe)
}

/// Each device tool's version line on a host; a tool that is not there has none.
fn tool_versions(exec: &Exec, host: &str) -> Vec<ToolVersion> {
    let tools: [(&str, &str, &[&str]); 5] =
        [("xcode", "xcodebuild", &["-version"]), ("adb", "adb", &["version"]), ("emulator", "emulator", &["-version"]), ("axe", "axe", &["--version"]), ("idb", "idb", &["--version"])];
    tools
        .iter()
        .map(|(tool, program, words)| {
            let path = match exec {
                Exec::Local(local) => local.which(program).map(|path| path.to_string_lossy().into_owned()),
                Exec::Ssh(_) => exec.run_script(&format!("command -v {program}\n"), VERSION_LIMIT).ok().filter(|out| out.ok()).map(|out| out.text().trim().to_string()).filter(|path| !path.is_empty()),
            };
            let version = path.as_ref().and_then(|_| {
                let out = exec.run(program, &discover::args(words), None, VERSION_LIMIT).ok().filter(|out| out.ok())?;
                let text = format!("{}\n{}", out.text(), out.stderr);
                text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with("INFO") && !line.starts_with("WARNING")).map(|line| line.chars().take(120).collect())
            });
            ToolVersion { host: host.into(), tool: tool.to_string(), version, path }
        })
        .collect()
}

fn random_id() -> Result<String, String> {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "No random numbers for a ticket.".to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `2026-12-20 17.32.05` in UTC, for file names.
fn timestamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}.{:02}.{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

fn devices(app: &AppHandle) -> (tauri::State<'_, Devices>, Env) {
    let devices = app.state::<Devices>();
    let emitter = app.clone();
    devices.set_notify(Arc::new(move |revision| {
        let _ = emitter.emit(EVENT, json!({ "revision": revision }));
    }));
    (devices, Env::of(app))
}

async fn blocking<T: Send + 'static>(app: AppHandle, work: impl FnOnce(&Devices, &Env) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (devices, env) = devices(&app);
        work(&devices, &env)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The settings, hosts, devices and open devices. Runs no device tool.
#[tauri::command]
pub async fn device_state(app: AppHandle) -> Result<DeviceState, String> {
    blocking(app, |devices, env| Ok(devices.state(env))).await
}

/// Changes "Use devices", "Agents can use devices" or the first run's state. Turning devices on lists them.
#[tauri::command]
pub async fn device_configure(app: AppHandle, change: DeviceConfigure) -> Result<DeviceState, String> {
    let listing = app.clone();
    let state = blocking(app, move |devices, env| devices.configure(env, &change)).await?;
    if state.enabled && state.listed_at.is_none() {
        tauri::async_runtime::spawn_blocking(move || {
            let (devices, env) = devices(&listing);
            let _ = devices.refresh(&env, None);
        });
    }
    Ok(state)
}

#[tauri::command]
pub async fn device_refresh(app: AppHandle, host: Option<String>) -> Result<DeviceState, String> {
    blocking(app, move |devices, env| devices.refresh(env, host.as_deref())).await
}

#[tauri::command]
pub async fn device_open(app: AppHandle, thread: String, host: String, device: String, boot: Option<bool>) -> Result<DeviceSession, String> {
    blocking(app, move |devices, env| devices.open(env, &thread, &host, &device, boot.unwrap_or(true), false)).await
}

/// Closes a thread's device, or all of them; the device keeps running unless `shutdown`.
#[tauri::command]
pub async fn device_close(app: AppHandle, thread: String, host: Option<String>, device: Option<String>, shutdown: Option<bool>) -> Result<DeviceState, String> {
    blocking(app, move |devices, env| {
        devices.close(env, &thread, host.as_deref(), device.as_deref(), shutdown.unwrap_or(false))?;
        Ok(devices.state(env))
    })
    .await
}

#[tauri::command]
pub async fn device_shutdown(app: AppHandle, host: String, device: String) -> Result<DeviceState, String> {
    blocking(app, move |devices, env| {
        devices.shutdown(env, &host, &device)?;
        Ok(devices.state(env))
    })
    .await
}

/// Streams an opened device's screen to the calling window; the stream's id, for `device_stream_stop`.
#[tauri::command]
pub async fn device_stream_start(
    window: Window,
    app: AppHandle,
    thread: String,
    host: String,
    device: String,
    frames: Channel<InvokeResponseBody>,
    events: Channel<StreamEvent>,
) -> Result<u32, String> {
    let label = window.label().to_string();
    blocking(app, move |devices, env| {
        let screens = devices.screens.clone();
        devices.stream_start(env, &label, &thread, &host, &device, move |exec, summary| Ok(Box::new(ChannelPump { exec, device: summary, frames, events, screens })))
    })
    .await
}

#[tauri::command]
pub fn device_stream_stop(app: AppHandle, stream: u32) {
    app.state::<Devices>().stream_stop(stream);
}

#[tauri::command]
pub async fn device_input(app: AppHandle, host: String, device: String, input: DeviceInput) -> Result<(), String> {
    blocking(app, move |devices, env| devices.input(env, &host, &device, &input)).await
}

#[tauri::command]
pub async fn device_action(app: AppHandle, host: String, device: String, action: DeviceAction) -> Result<DeviceDetail, String> {
    blocking(app, move |devices, env| devices.action(env, &host, &device, &action)).await
}

#[tauri::command]
pub async fn device_detail(app: AppHandle, host: String, device: String) -> Result<DeviceDetail, String> {
    blocking(app, move |devices, env| devices.detail(env, &host, &device)).await
}

/// Saves the screen as a PNG in Downloads.
#[tauri::command]
pub async fn device_screenshot(app: AppHandle, host: String, device: String) -> Result<Screenshot, String> {
    let downloads = app.path().download_dir().or_else(|_| app.path().home_dir().map(|home| home.join("Downloads"))).map_err(|error| error.to_string())?;
    blocking(app, move |devices, env| devices.screenshot(env, &host, &device, &downloads)).await
}

#[tauri::command]
pub async fn device_versions(app: AppHandle) -> Result<Vec<ToolVersion>, String> {
    blocking(app, |devices, env| devices.versions(env)).await
}

/// Logs in to a host once and says what it can run; a passed test carries the ticket `device_host_save` takes.
#[tauri::command]
pub async fn device_host_test(app: AppHandle, host: HostConfig) -> Result<HostTest, String> {
    blocking(app, move |devices, env| devices.host_test(env, &host)).await
}

#[tauri::command]
pub async fn device_host_save(app: AppHandle, ticket: String) -> Result<DeviceState, String> {
    let listing = app.clone();
    let state = blocking(app, move |devices, env| devices.host_save(env, &ticket)).await?;
    if state.enabled {
        tauri::async_runtime::spawn_blocking(move || {
            let (devices, env) = devices(&listing);
            let _ = devices.refresh(&env, None);
        });
    }
    Ok(state)
}

#[tauri::command]
pub async fn device_host_remove(app: AppHandle, id: String) -> Result<DeviceState, String> {
    blocking(app, move |devices, env| devices.host_remove(env, &id)).await
}

/// Stops the streams a closed window watched. The devices keep running.
pub fn forget_window(app: &AppHandle, label: &str) {
    if let Some(devices) = app.try_state::<Devices>() {
        devices.stop_streams(|entry| entry.window == label);
    }
}

/// Serves the agents' device tools on `devices.sock` in the store, for this user only.
pub fn listen_agents(app: &AppHandle) -> std::io::Result<()> {
    let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
    let socket = agent::socket_path(&root);
    let handle = app.clone();
    agent::listen(&socket, move |token, tool, input| {
        let (devices, env) = devices(&handle);
        let thread = devices.agent_thread(&env, &token)?;
        agent::call(&devices, &env, &thread, &tool, &input)
    })
}

/// A device tool for a bot, on the one device the user gave it. `thread` is the bot's own.
pub(crate) fn call_for_bot(app: &AppHandle, thread: &str, tool: &str, input: &serde_json::Value) -> Result<serde_json::Value, String> {
    let (devices, env) = devices(app);
    let config = devices.config(&env)?;
    if !config.enabled || !config.agent_access {
        return Err(agent::ACCESS_OFF.into());
    }
    agent::call(&devices, &env, thread, tool, input)
}

/// The MCP server an agent session of `thread` gets as it starts, while devices and agent access are both on; `root`
/// is the store's, so a caller that holds the store's lock may call it. A session started before agent access was
/// turned on has none, as in T3 Code.
pub fn agent_mcp_server(app: &AppHandle, root: &Path, thread: &str) -> Option<serde_json::Value> {
    let devices = app.try_state::<Devices>()?;
    let env = Env { root: root.to_path_buf(), local: Local::default(), avd_home: None };
    let config = devices.config(&env).ok()?;
    if !config.enabled || !config.agent_access || valid_thread(thread).is_err() {
        return None;
    }
    let token = {
        let mut agents = devices.agents.lock().unwrap();
        match agents.iter().find(|(_, known)| *known == thread) {
            Some((token, _)) => token.clone(),
            None => {
                let token = random_id().ok()?;
                agents.insert(token.clone(), thread.to_string());
                token
            }
        }
    };
    let exe = std::env::current_exe().ok()?;
    Some(agent::mcp_server(&exe, &agent::socket_path(root), &token))
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use exec::tests::fake_tools;

    const UDID: &str = "6F1E2B5C-0A6B-4E2D-9C8B-1D2E3F4A5B6C";

    /// A store and fake device tools: a booted iPhone simulator, a running emulator and a phone, and one emulator
    /// image that is off. Every call is logged; nothing reaches a real device.
    pub(crate) struct Fixture {
        pub env: Env,
        pub log: PathBuf,
        _dirs: (tempfile::TempDir, tempfile::TempDir),
    }

    pub(crate) fn fixture() -> Fixture {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("calls.log");
        let screen = root.path().join("screen.png");
        std::fs::write(&screen, frame::png(6, 12)).unwrap();
        let simctl = format!(
            r#"echo "xcrun $*" >> '{log}'
case "$*" in
  "simctl list devices available --json") echo '{{"devices": {{"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{{"udid": "{UDID}", "isAvailable": true, "state": "Booted", "name": "iPhone 17 Pro"}}]}}}}';;
  *screenshot*) /bin/cat '{screen}';;
esac"#,
            log = log.display(),
            screen = screen.display()
        );
        let adb = format!(
            r#"echo "adb $*" >> '{log}'
case "$*" in
  "devices -l"|devices) printf 'List of devices attached\nemulator-5554 device product:x model:y transport_id:1\nR5CT1234 device usb:1 transport_id:2\n';;
  "-s emulator-5554 shell getprop") printf '[ro.boot.qemu.avd_name]: [Pixel_9]\n[ro.build.version.release]: [15]\n';;
  "-s R5CT1234 shell getprop") printf '[ro.product.manufacturer]: [Google]\n[ro.product.model]: [Pixel 8]\n[ro.build.version.release]: [14]\n';;
  *screencap*) /bin/cat '{screen}';;
esac"#,
            log = log.display(),
            screen = screen.display()
        );
        let emulator = format!("echo \"emulator $*\" >> '{log}'\n[ \"$1\" = -list-avds ] && printf 'Pixel_9\\nTablet_35\\n'", log = log.display());
        let axe = format!("echo \"axe $*\" >> '{log}'", log = log.display());
        let (tools, local) = fake_tools(&[("xcrun", &simctl), ("adb", &adb), ("emulator", &emulator), ("axe", &axe)]);
        Fixture { env: Env { root: root.path().to_path_buf(), local, avd_home: None }, log, _dirs: (root, tools) }
    }

    fn calls(fixture: &Fixture) -> String {
        std::fs::read_to_string(&fixture.log).unwrap_or_default()
    }

    #[test]
    fn until_devices_are_on_no_device_tool_runs_and_nothing_is_listed() {
        let fixture = fixture();
        let devices = Devices::default();
        let state = devices.state(&fixture.env);
        assert!(!state.enabled && !state.agent_access && state.devices.is_empty());
        assert_eq!(state.hosts[0].status, HostStatus::Disabled);
        assert_eq!(devices.refresh(&fixture.env, None).unwrap_err(), OFF);
        assert!(devices.open(&fixture.env, "t1", LOCAL, UDID, true, false).is_err());
        assert!(devices.versions(&fixture.env).is_err());
        assert_eq!(calls(&fixture), "", "no tool ran");
    }

    #[test]
    fn turning_devices_on_lists_every_platform_and_grants_agents_nothing() {
        let fixture = fixture();
        let devices = Devices::default();
        let state = devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        assert!(state.enabled && !state.agent_access, "turning devices on grants agents nothing");
        let state = devices.refresh(&fixture.env, None).unwrap();
        let names: Vec<(&str, bool, bool)> = state.devices.iter().map(|device| (device.name.as_str(), device.booted, device.physical)).collect();
        if cfg!(target_os = "macos") {
            assert!(names.contains(&("iPhone 17 Pro", true, false)));
        }
        assert!(names.contains(&("Pixel 9", true, false)) && names.contains(&("Google Pixel 8", true, true)) && names.contains(&("Tablet 35", false, false)));
        assert!(!names.iter().any(|(name, booted, _)| *name == "Pixel 9" && !booted), "a running emulator hides its image");
        assert_eq!(state.hosts[0].status, HostStatus::Ready);
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config::path(&fixture.env.root)).unwrap()).unwrap();
        assert_eq!((saved["enabled"].as_bool(), saved["agent_access"].as_bool()), (Some(true), Some(false)));
    }

    #[test]
    fn input_reaches_only_an_opened_device_and_closing_keeps_it_running() {
        let fixture = fixture();
        let devices = Devices::default();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        devices.refresh(&fixture.env, None).unwrap();
        let tap = DeviceInput::Tap { x: 0.5, y: 0.5 };
        assert!(devices.input(&fixture.env, LOCAL, "emulator-5554", &tap).unwrap_err().contains("Open Pixel 9"));
        let session = devices.open(&fixture.env, "thread-1", LOCAL, "emulator-5554", true, false).unwrap();
        assert_eq!((session.device.as_str(), session.opened_as.as_deref()), ("emulator-5554", None));
        devices.input(&fixture.env, LOCAL, "emulator-5554", &tap).unwrap();
        assert!(calls(&fixture).contains("adb -s emulator-5554 shell input tap 3 6\n"), "{}", calls(&fixture));
        devices.close(&fixture.env, "thread-1", Some(LOCAL), Some("emulator-5554"), false).unwrap();
        assert!(!calls(&fixture).contains("emu kill"), "closing a tab keeps the device running");
        assert!(devices.state(&fixture.env).sessions.is_empty());
        assert!(devices.input(&fixture.env, LOCAL, "emulator-5554", &tap).is_err());
    }

    #[test]
    fn power_off_stops_an_emulator_and_never_a_phone() {
        let fixture = fixture();
        let devices = Devices::default();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        devices.refresh(&fixture.env, None).unwrap();
        devices.open(&fixture.env, "t", LOCAL, "R5CT1234", true, false).unwrap();
        devices.close(&fixture.env, "t", None, None, true).unwrap();
        assert!(!calls(&fixture).contains("R5CT1234 reboot") && !calls(&fixture).contains("-s R5CT1234 emu"));
        devices.open(&fixture.env, "t", LOCAL, "emulator-5554", true, false).unwrap();
        devices.close(&fixture.env, "t", Some(LOCAL), Some("emulator-5554"), true).unwrap();
        assert!(calls(&fixture).contains("adb -s emulator-5554 emu kill"));
    }

    #[test]
    fn turning_devices_off_stops_streams_and_forgets_sessions() {
        let fixture = fixture();
        let devices = Devices::default();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        devices.refresh(&fixture.env, None).unwrap();
        devices.open(&fixture.env, "t", LOCAL, "emulator-5554", true, false).unwrap();
        let (sent, received) = std::sync::mpsc::channel();
        struct Recorder(std::sync::mpsc::Sender<u32>, Exec, DeviceSummary);
        impl stream::Pump for Recorder {
            fn read(&mut self) -> Result<Vec<u8>, String> {
                control::screen(&self.1, &self.2, false)
            }
            fn frame(&mut self, bytes: Vec<u8>) -> bool {
                self.0.send(u32::from_le_bytes(bytes[4..8].try_into().unwrap())).is_ok()
            }
            fn event(&mut self, _: StreamEvent) -> bool {
                true
            }
            fn size(&mut self, _: u32, _: u32) {}
        }
        let id = devices.stream_start(&fixture.env, "main", "t", LOCAL, "emulator-5554", |exec, device| Ok(Box::new(Recorder(sent, exec, device)))).unwrap();
        assert_eq!(received.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        assert!(devices.stream_start(&fixture.env, "main", "other-thread", LOCAL, "emulator-5554", |_, _| unreachable!()).is_err(), "only the thread that opened it streams it");
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(false), ..Default::default() }).unwrap();
        assert!(devices.streams.lock().unwrap().get(&id).is_none());
        assert!(devices.state(&fixture.env).sessions.is_empty());
    }

    #[test]
    fn a_host_is_saved_only_from_a_passed_test_and_only_once() {
        let fixture = fixture();
        let devices = Devices::default();
        assert!(devices.host_save(&fixture.env, "made-up").unwrap_err().contains("Test the connection"));
        let (_ssh, local) = fake_tools(&[("ssh", "/bin/cat >/dev/null; echo 'ssh: connect to host mini port 22: Connection refused' >&2; exit 255")]);
        let env = Env { local, ..fixture.env.clone() };
        let host = HostConfig::Ssh { id: "mini".into(), label: "Mac mini".into(), target: "me@mini".into(), identity_file: None, port: None };
        let test = devices.host_test(&env, &host).unwrap();
        assert!(!test.ok && test.ticket.is_none() && test.error.unwrap().contains("Could not reach"));
        assert!(config::load(&env.root).unwrap().hosts.is_empty(), "a failed test saves nothing");
        let (_ssh, local) = fake_tools(&[("ssh", "/bin/cat >/dev/null; printf 'os=Linux\\nadb=1\\n'")]);
        let env = Env { local, ..fixture.env.clone() };
        let ticket = devices.host_test(&env, &host).unwrap().ticket.unwrap();
        let state = devices.host_save(&env, &ticket).unwrap();
        assert_eq!(state.sources, vec![host]);
        assert!(devices.host_save(&env, &ticket).is_err(), "a ticket saves once");
        assert_eq!(devices.host_remove(&env, "mini").unwrap().sources, vec![]);
    }

    #[test]
    fn agents_get_tools_only_while_both_settings_are_on() {
        let fixture = fixture();
        let devices = Devices::default();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        devices.agents.lock().unwrap().insert("token".into(), "thread-1".into());
        assert_eq!(devices.agent_thread(&fixture.env, "token").unwrap_err(), agent::ACCESS_OFF);
        devices.configure(&fixture.env, &DeviceConfigure { agent_access: Some(true), ..Default::default() }).unwrap();
        assert_eq!(devices.agent_thread(&fixture.env, "token").unwrap(), "thread-1");
        assert!(devices.agent_thread(&fixture.env, "guess").is_err());
        devices.configure(&fixture.env, &DeviceConfigure { agent_access: Some(false), ..Default::default() }).unwrap();
        assert!(devices.agent_thread(&fixture.env, "token").is_err(), "turning access off refuses the next call");
        devices.configure(&fixture.env, &DeviceConfigure { agent_access: Some(true), ..Default::default() }).unwrap();
        devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(false), ..Default::default() }).unwrap();
        let state = devices.configure(&fixture.env, &DeviceConfigure { enabled: Some(true), ..Default::default() }).unwrap();
        assert!(state.enabled && !state.agent_access, "turning devices off takes agents' access, and on again does not give it back");
    }

    #[test]
    fn a_new_host_gets_an_id_from_its_label() {
        let fixture = fixture();
        let devices = Devices::default();
        let (_ssh, local) = fake_tools(&[("ssh", "/bin/cat >/dev/null; printf 'os=Darwin\\nxcrun=1\\n'")]);
        let env = Env { local, ..fixture.env.clone() };
        let host = HostConfig::Ssh { id: String::new(), label: "Mac mini (office)".into(), target: "mini".into(), identity_file: None, port: None };
        let ticket = devices.host_test(&env, &host).unwrap().ticket.unwrap();
        assert_eq!(devices.host_save(&env, &ticket).unwrap().sources[0].id(), "mac-mini-office");
    }
}

#[cfg(test)]
mod bindings {
    use super::*;

    #[test]
    fn timestamps_are_utc_dates() {
        assert_eq!(timestamp(0), "1970-01-01 00.00.00");
        assert_eq!(timestamp(1_798_219_925), "2026-12-25 17.32.05");
    }

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/device-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn device_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<DeviceState>()
                .register::<DeviceConfigure>()
                .register::<DeviceSession>()
                .register::<DeviceInput>()
                .register::<DeviceAction>()
                .register::<DeviceDetail>()
                .register::<HostConfig>()
                .register::<HostTest>()
                .register::<StreamEvent>()
                .register::<ToolVersion>()
                .register::<Screenshot>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/devices.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/device-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }
}
