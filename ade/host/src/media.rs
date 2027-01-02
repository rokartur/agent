//! Pictures and recordings of what the user chooses, and the app's own attachments as the thread plays and saves them.
//!
//! A capture comes from a window (`screencapture`), a booted iOS simulator (`xcrun simctl io`) or a connected Android
//! device (`adb`). Listing the sources captures nothing; a picture or a recording is made only of the source the user
//! picked, and only while that source is still listed. Under `ADE_MEDIA_TOOLS=<folder>` every tool comes from that
//! folder and the windows from its `windows.json`: the tests and the e2e suite never look at the real screen, never
//! ask the system for a permission and never open another app.

mod devices;
mod record;
mod snapshot;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::shell::State;
use ade_core::event::Event;
use ade_core::store::Store;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// The player and the viewer take a whole file at once: past this it is opened in its own app instead.
const ATTACHMENT_LIMIT: u64 = 64 * 1024 * 1024;
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
/// How long a tool may take to list its devices, and to give a picture of one.
const LISTING: Duration = Duration::from_secs(15);
const CAPTURING: Duration = Duration::from_secs(30);
const NO_XCODE: &str = "Xcode is not installed, so simulators are not listed.";
const NO_ADB: &str = "adb is not installed, so Android devices are not listed.";

/// The bounds of a recording. Tests shorten them.
#[derive(Clone, Copy)]
struct Limits {
    /// A recording ends after this long; the window collects it then.
    length: Duration,
    /// How late the window may be before the recorder is ended for it.
    late: Duration,
    /// How long an ended recording waits to be collected before it is dropped.
    uncollected: Duration,
    /// The largest file a message takes.
    bytes: u64,
}

/// Three minutes, the longest `adb shell screenrecord` records, and T3 Code's 50 MB for a file of a message.
const LIMITS: Limits = Limits { length: Duration::from_secs(180), late: Duration::from_secs(10), uncollected: Duration::from_secs(60), bytes: 50 * 1024 * 1024 };

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureSource {
    Window { id: u32 },
    Simulator { id: String },
    Android { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct WindowSource {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Simulator,
    Android,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct DeviceSource {
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    /// What tells two devices of one name apart: the system's version, the serial.
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct MediaSources {
    pub windows: Vec<WindowSource>,
    pub devices: Vec<DeviceSource>,
    /// Why some sources are not listed: a tool that is not installed, a device that is not ready.
    pub notes: Vec<String>,
}

/// A captured file for the draft; `data` is its bytes in base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct MediaFile {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct RecordingInfo {
    pub id: String,
    /// What is recorded, as its source was listed.
    pub name: String,
    pub limit_seconds: u32,
}

/// A finished recording; `media_clip` hands out its bytes once.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct MediaClip {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub bytes: u32,
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Granted,
    Denied,
    /// Not a system that asks, or one this build cannot ask.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct MediaPermissions {
    /// Without it a window's picture is empty and its title unknown.
    pub screen_recording: Permission,
    /// Without it a window snapshot has no text.
    pub accessibility: Permission,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<Permission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_disk_access: Option<Permission>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyPane {
    ScreenRecording,
    Accessibility,
    Microphone,
    SpeechRecognition,
    FullDiskAccess,
}

/// Where the capture tools are, read when the window asks. Tests build their own.
#[derive(Clone, Debug, Default)]
struct Tools {
    /// The folder of `ADE_MEDIA_TOOLS`: the only place tools and windows come from, and where what would be opened
    /// or saved goes.
    fake: Option<PathBuf>,
    path: Option<OsString>,
    home: Option<PathBuf>,
}

impl Tools {
    fn read() -> Tools {
        Tools {
            fake: std::env::var_os("ADE_MEDIA_TOOLS").filter(|dir| !dir.is_empty()).map(PathBuf::from),
            path: std::env::var_os("PATH"),
            home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from),
        }
    }

    /// `name` in the fake folder, or on `PATH` and where the system, Homebrew and the Android SDK keep their tools:
    /// an app opened from the Finder has a short `PATH` without them.
    fn find(&self, name: &str) -> Option<PathBuf> {
        let name = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
        if let Some(fake) = &self.fake {
            return Some(fake.join(&name)).filter(|tool| tool.is_file());
        }
        let listed: Vec<PathBuf> = self.path.as_deref().map(|path| std::env::split_paths(path).collect()).unwrap_or_default();
        let usual = ["/usr/sbin", "/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
        let sdk = self.home.iter().flat_map(|home| [home.join("Library/Android/sdk/platform-tools"), home.join("Android/Sdk/platform-tools")]);
        listed.into_iter().chain(usual).chain(sdk).filter(|dir| dir.is_absolute()).map(|dir| dir.join(&name)).find(|tool| tool.is_file())
    }

    /// The windows a person can choose, without the app's own. The fake folder lists its own in `windows.json`.
    fn windows(&self) -> Vec<ade_core::snap::Window> {
        let Some(fake) = &self.fake else { return ade_core::snap::windows() };
        let listed: serde_json::Value = std::fs::read_to_string(fake.join("windows.json")).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let window = |entry: &serde_json::Value| -> Option<ade_core::snap::Window> {
            let id = u32::try_from(entry["id"].as_u64()?).ok()?;
            let pid = entry["pid"].as_i64().and_then(|pid| i32::try_from(pid).ok()).unwrap_or_default();
            Some(ade_core::snap::Window { id, pid, owner: entry["app"].as_str()?.to_string(), title: entry["title"].as_str().unwrap_or_default().to_string() })
        };
        listed.as_array().into_iter().flatten().filter_map(window).collect()
    }
}

/// What a tool printed and whether it ended well.
struct Output {
    ok: bool,
    stdout: Vec<u8>,
    stderr: String,
}

impl Output {
    /// The first thing the tool said about its failure.
    fn said(&self) -> &str {
        self.stderr.lines().map(|line| line.trim().trim_end_matches('.')).find(|line| !line.is_empty()).unwrap_or("it gave no reason")
    }
}

/// Runs `tool` to its end, for at most `limit`. Its output goes to files, not pipes: a tool that leaves a daemon
/// behind, as adb does, would hold a pipe open for good.
fn run(tool: &Path, args: &[&OsStr], limit: Duration) -> Result<Output, String> {
    let name = tool.file_name().unwrap_or(tool.as_os_str()).to_string_lossy().into_owned();
    let dir = tempfile::Builder::new().prefix("agent-media-").tempdir().map_err(|error| error.to_string())?;
    let (out, err) = (dir.path().join("out"), dir.path().join("err"));
    let file = |path: &Path| std::fs::File::create(path).map_err(|error| error.to_string());
    let mut child = Command::new(tool).args(args).stdin(Stdio::null()).stdout(file(&out)?).stderr(file(&err)?).spawn().map_err(|error| format!("Cannot run {name}: {error}"))?;
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} did not answer in time."));
            }
        }
    };
    Ok(Output { ok: status.success(), stdout: std::fs::read(&out).unwrap_or_default(), stderr: std::fs::read_to_string(&err).unwrap_or_default() })
}

/// `words` as the arguments of a tool.
fn args<'a>(words: &'a [&'a str]) -> Vec<&'a OsStr> {
    words.iter().map(OsStr::new).collect()
}

/// Devices, and a note for each thing that keeps others from being listed.
type Found = (Vec<DeviceSource>, Vec<String>);

/// The booted simulators. Only a Mac has them, and `xcrun` is asked only where the developer tools are selected:
/// without them the system answers its launch with an offer to install them.
fn simulators(tools: &Tools) -> Found {
    if tools.fake.is_none() && !cfg!(target_os = "macos") {
        return Found::default();
    }
    let missing = || -> Found { (Vec::new(), vec![NO_XCODE.to_string()]) };
    let Some(xcrun) = tools.find("xcrun") else { return missing() };
    if tools.fake.is_none() && !run(Path::new("/usr/bin/xcode-select"), &args(&["-p"]), LISTING).is_ok_and(|selected| selected.ok) {
        return missing();
    }
    match run(&xcrun, &args(&["simctl", "list", "--json", "devices", "booted"]), LISTING) {
        Ok(listed) if listed.ok => (devices::simulators(&String::from_utf8_lossy(&listed.stdout)), Vec::new()),
        // The command line tools alone have no simulators.
        Ok(listed) if listed.stderr.contains("unable to find utility") => missing(),
        Ok(listed) => (Vec::new(), vec![format!("Simulators are not listed: {}.", listed.said())]),
        Err(error) => (Vec::new(), vec![format!("Simulators are not listed: {error}")]),
    }
}

/// The connected Android devices that are ready. Asking starts adb's daemon when it is not running.
fn androids(tools: &Tools) -> Found {
    let Some(adb) = tools.find("adb") else { return (Vec::new(), vec![NO_ADB.to_string()]) };
    match run(&adb, &args(&["devices", "-l"]), LISTING) {
        Ok(listed) if listed.ok => devices::android(&String::from_utf8_lossy(&listed.stdout)),
        Ok(listed) => (Vec::new(), vec![format!("Android devices are not listed: {}.", listed.said())]),
        Err(error) => (Vec::new(), vec![format!("Android devices are not listed: {error}")]),
    }
}

/// What can be captured now. The two kinds of devices are asked for at once, so the list waits for the slower one.
/// Without `phones` no device is asked for: `adb` would start its daemon for a list nobody sees.
fn sources(tools: &Tools, phones: bool) -> MediaSources {
    let windows = tools.windows().into_iter().map(|window| WindowSource { id: window.id, label: window.label(), app: window.owner, title: window.title }).collect();
    if !phones {
        return MediaSources { windows, devices: Vec::new(), notes: Vec::new() };
    }
    let ((mut devices, mut notes), (more, said)): (Found, Found) = std::thread::scope(|scope| {
        let android = scope.spawn(|| androids(tools));
        (simulators(tools), android.join().unwrap_or_default())
    });
    devices.extend(more);
    notes.extend(said);
    MediaSources { windows, devices, notes }
}

/// The source as it is listed now: a capture is made only of something the user can still see in the list.
enum Target {
    Window(ade_core::snap::Window),
    Device(DeviceSource),
}

impl Target {
    fn name(&self) -> String {
        match self {
            Target::Window(window) => window.label(),
            Target::Device(device) => device.name.clone(),
        }
    }
}

fn target(tools: &Tools, source: &CaptureSource) -> Result<Target, String> {
    let (id, listed) = match source {
        CaptureSource::Window { id } => return tools.windows().into_iter().find(|window| window.id == *id).map(Target::Window).ok_or_else(|| "The window has closed.".to_string()),
        // An id that is not one never reaches a tool, where it could be read as an option.
        CaptureSource::Simulator { id } | CaptureSource::Android { id } if !devices::plain_id(id) => return Err("This is not a device's id.".into()),
        CaptureSource::Simulator { id } => (id, simulators(tools).0),
        CaptureSource::Android { id } => (id, androids(tools).0),
    };
    listed.into_iter().find(|device| device.id == *id).map(Target::Device).ok_or_else(|| "The device is no longer connected.".to_string())
}

fn tool(tools: &Tools, name: &str) -> Result<PathBuf, String> {
    tools.find(name).ok_or_else(|| format!("{name} is not installed."))
}

fn media_file(name: String, mime: &str, bytes: &[u8]) -> MediaFile {
    MediaFile { name, mime: mime.to_string(), data: base64::engine::general_purpose::STANDARD.encode(bytes) }
}

fn capture_with_accessibility(tools: &Tools, source: &CaptureSource, include: bool) -> Result<Vec<MediaFile>, String> {
    let stamp = ade_core::store::now_ms();
    let temp = tempfile::Builder::new().prefix("agent-capture-").tempdir().map_err(|error| error.to_string())?;
    let shot = temp.path().join("shot.png");
    match target(tools, source)? {
        Target::Window(window) => {
            let stem = format!("snapshot-{stamp}");
            let files = if tools.fake.is_none() {
                ade_core::snap::take_with_accessibility(&window, temp.path(), &stem, include)?
            } else {
                // The picture comes from the fake tool. A window of the fake has elements to read only when it names a process.
                let shoot = |shot: &Path| {
                    let asked = format!("-l{}", window.id);
                    run(&tool(tools, "screencapture")?, &[OsStr::new("-x"), OsStr::new("-o"), OsStr::new(&asked), shot.as_os_str()], CAPTURING).map(|taken| taken.ok)
                };
                ade_core::snap::take_from(&window, temp.path(), &stem, include, shoot, || tools.windows())?
            };
            let mut attached = Vec::new();
            for path in &files {
                let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
                attached.push(media_file(path.file_name().unwrap_or_default().to_string_lossy().into_owned(), mime_of(path), &bytes));
            }
            Ok(attached)
        }
        Target::Device(device) => {
            let (name, taken, bytes) = match device.kind {
                DeviceKind::Simulator => {
                    let taken = run(
                        &tool(tools, "xcrun")?,
                        &[OsStr::new("simctl"), OsStr::new("io"), OsStr::new(&device.id), OsStr::new("screenshot"), OsStr::new("--type=png"), shot.as_os_str()],
                        CAPTURING,
                    )?;
                    (format!("simulator-{stamp}.png"), taken, std::fs::read(&shot).unwrap_or_default())
                }
                DeviceKind::Android => {
                    // The picture comes on the tool's output, as it is.
                    let mut taken = run(&tool(tools, "adb")?, &args(&["-s", &device.id, "exec-out", "screencap", "-p"]), CAPTURING)?;
                    let bytes = std::mem::take(&mut taken.stdout);
                    (format!("android-{stamp}.png"), taken, bytes)
                }
            };
            if !taken.ok {
                return Err(format!("The device gave no picture: {}.", taken.said()));
            }
            if !bytes.starts_with(PNG_MAGIC) {
                return Err("The device gave no picture.".into());
            }
            Ok(vec![media_file(name, "image/png", &bytes)])
        }
    }
}

fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "md" => "text/markdown",
        "mov" => "video/quicktime",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The running recording, one at a time, and the finished one the window has not collected yet.
struct Recordings {
    limits: Limits,
    running: Mutex<Option<(String, record::Recording)>>,
    clip: Mutex<Option<(String, Vec<u8>)>>,
}

impl Recordings {
    fn new(limits: Limits) -> Arc<Recordings> {
        Arc::new(Recordings { limits, running: Mutex::new(None), clip: Mutex::new(None) })
    }

    fn start(self: &Arc<Self>, tools: &Tools, source: &CaptureSource) -> Result<RecordingInfo, String> {
        if cfg!(windows) {
            return Err("Recording does not work on Windows yet.".into());
        }
        let target = target(tools, source)?;
        let mut running = self.running.lock().unwrap();
        if running.is_some() {
            return Err("A recording is already running. Stop it first.".into());
        }
        let (id, length) = (crate::ipc::new_id(), self.limits.length);
        let recording = match &target {
            Target::Window(window) => record::Recording::window(&tool(tools, "screencapture")?, window.id, length)?,
            Target::Device(device) if device.kind == DeviceKind::Simulator => record::Recording::simulator(&tool(tools, "xcrun")?, &device.id, length)?,
            Target::Device(device) => record::Recording::android(&tool(tools, "adb")?, &device.id, &id, length)?,
        };
        *running = Some((id.clone(), recording));
        drop(running);
        self.watch(id.clone());
        Ok(RecordingInfo { id, name: target.name(), limit_seconds: length.as_secs() as u32 })
    }

    /// The window ends a recording at its length. When it does not, the recorder is ended for it, and a recording that
    /// still nobody collects is dropped: a page that went away leaves no recorder running.
    fn watch(self: &Arc<Self>, id: String) {
        let (owner, limits) = (Arc::downgrade(self), self.limits);
        std::thread::spawn(move || {
            for (wait, last) in [(limits.length + limits.late, false), (limits.uncollected, true)] {
                std::thread::sleep(wait);
                let Some(recordings) = owner.upgrade() else { return };
                let mut running = recordings.running.lock().unwrap();
                let mine = running.as_ref().is_some_and(|(current, _)| *current == id);
                if !mine {
                    return;
                }
                if last {
                    let dropped = running.take();
                    drop(running);
                    drop(dropped);
                } else if let Some((_, recording)) = running.as_mut() {
                    recording.interrupt();
                }
            }
        });
    }

    fn take(&self, id: &str) -> Option<record::Recording> {
        let mut running = self.running.lock().unwrap();
        let taken = running.take_if(|(current, _)| current.as_str() == id);
        taken.map(|(_, recording)| recording)
    }

    /// Ends the recording `id` and keeps its file for `clip`. A file too large for a message is not lost with the
    /// minutes it took: it is saved among the user's downloads, and the refusal says where.
    fn stop(&self, tools: &Tools, id: &str) -> Result<MediaClip, String> {
        let mut recording = self.take(id).ok_or("This recording is no longer running.")?;
        let seconds = recording.seconds();
        let file = recording.finish()?.to_path_buf();
        let size = std::fs::metadata(&file).map_err(|error| error.to_string())?.len();
        if size > self.limits.bytes {
            let large = format!("The recording is {}, and a message takes files up to {}.", megabytes(size), megabytes(self.limits.bytes));
            return Err(match downloads(tools).and_then(|folder| save_copy(&file, &folder)) {
                Ok(copy) => format!("{large} It is saved as {} instead.", copy.display()),
                Err(_) => large,
            });
        }
        let bytes = std::fs::read(&file).map_err(|error| error.to_string())?;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let clip = MediaClip { id: id.to_string(), name, mime: mime_of(&file).to_string(), bytes: bytes.len() as u32, seconds };
        // Only the newest waits: a recording the window never collected does not stay in memory behind it.
        *self.clip.lock().unwrap() = Some((id.to_string(), bytes));
        Ok(clip)
    }

    /// Drops the recording `id`, running or finished.
    fn cancel(&self, id: &str) {
        drop(self.take(id));
        drop(self.clip(id));
    }

    /// The bytes of the finished recording `id`, once.
    fn clip(&self, id: &str) -> Option<Vec<u8>> {
        let mut clip = self.clip.lock().unwrap();
        let taken = clip.take_if(|(finished, _)| finished.as_str() == id);
        taken.map(|(_, bytes)| bytes)
    }
}

pub struct Media(Arc<Recordings>);

impl Default for Media {
    fn default() -> Media {
        Media(Recordings::new(LIMITS))
    }
}

/// `path` when it is one of the store's own attachments: the window names the file, so it gets no other.
fn attachment(blobs: &Path, path: &str) -> Result<PathBuf, String> {
    let refused = || "This file is not one of the app's attachments.".to_string();
    let path = ade_core::workspace::canonicalize(path).map_err(|_| refused())?;
    if !path.is_file() || !path.starts_with(ade_core::workspace::canonicalize(blobs).map_err(|_| refused())?) {
        return Err(refused());
    }
    Ok(path)
}

/// A served agent names a sent file by its place in the store, `blobs/<folder>/<name>`: the window needs its path.
pub fn sent(root: &Path, mut event: Event) -> Event {
    if let Event::User { attachments, .. } = &mut event {
        for path in attachments {
            if let Some(file) = stored(root, path) {
                *path = file.to_string_lossy().into_owned();
            }
        }
    }
    event
}

fn stored(root: &Path, place: &str) -> Option<PathBuf> {
    let (folder, name) = place.strip_prefix("blobs/")?.split_once('/')?;
    // The agent cuts a name at `#` or `?`. Each upload has a folder of its own, so the start of the name is enough.
    let files = std::fs::read_dir(root.join("blobs").join(folder)).ok()?;
    files.flatten().find(|file| file.file_name().to_string_lossy().starts_with(name)).map(|file| file.path())
}

/// Whether the system's app for this kind of file shows it rather than runs it. Anything else is shown in its folder.
fn opens_safely(path: &Path) -> bool {
    const SHOWN: &[&str] = &[
        "png", "jpg", "jpeg", "webp", "gif", "avif", "bmp", "heic", "heif", "tif", "tiff", "wav", "mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "mp4", "m4v", "mov", "webm", "mkv", "pdf", "txt",
        "md", "log", "json", "csv",
    ];
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| SHOWN.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Opens `what`, or shows it in its folder. Under the fake it is written down instead: a test opens no other app.
fn open(tools: &Tools, what: &OsStr, reveal: bool) -> Result<(), String> {
    if let Some(fake) = &tools.fake {
        use std::io::Write as _;
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(fake.join("opened.log")).map_err(|error| error.to_string())?;
        return writeln!(log, "{}{}", if reveal { "reveal " } else { "" }, what.to_string_lossy()).map_err(|error| error.to_string());
    }
    let opened = if reveal && cfg!(target_os = "macos") {
        // `open` on the folder would launch it when the folder is an app bundle: the Finder selects the file instead.
        Command::new("open").arg("-R").arg(what).status().map(drop)
    } else if reveal {
        crate::outside::open(Path::new(what).parent().unwrap_or(Path::new(what)))
    } else {
        crate::outside::open(what)
    };
    opened.map_err(|error| error.to_string())
}

/// Use the same system opener and test recorder for attachments and links.
pub(crate) fn open_target(what: &OsStr, reveal: bool) -> Result<(), String> {
    open(&Tools::read(), what, reveal)
}

/// Where the user's saved files go. The fake keeps its own, inside its folder.
fn downloads(tools: &Tools) -> Result<PathBuf, String> {
    tools.fake.as_ref().or(tools.home.as_ref()).map(|base| base.join("Downloads")).ok_or_else(|| "The Downloads folder is not known.".to_string())
}

pub fn download_folder() -> Result<PathBuf, String> {
    downloads(&Tools::read())
}

/// Copies `path` into `folder` under its own name, or `name-2`, `name-3`… when that is taken. Nothing is overwritten,
/// and the copy appears only when it is whole: a missing source or a full disk leaves no empty file of that name.
fn save_copy(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    let source = std::fs::File::open(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    copy_open_file(path, &source, folder, || Ok(()))
}

/// Keep the same open handle from the caller's checks until publication, even if the name changes underneath us.
pub(crate) fn copy_open_file(path: &Path, source: &std::fs::File, folder: &Path, validate: impl FnOnce() -> Result<(), String>) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    let name = Path::new(path.file_name().ok_or("The file has no name.")?);
    let stem = name.file_stem().unwrap_or(name.as_os_str()).to_string_lossy().into_owned();
    let extension = name.extension().map(|extension| extension.to_string_lossy().into_owned());
    let mut staged = tempfile::Builder::new().prefix(".agent-attachment-").tempfile_in(folder).map_err(|error| format!("Cannot save in {}: {error}", folder.display()))?;
    let failed = |error| format!("Cannot save {}: {error}", path.display());
    let length = source.metadata().map_err(failed)?.len();
    let copied = std::io::copy(&mut std::io::Read::take(source, length), &mut staged).map_err(failed)?;
    staged.as_file().sync_all().map_err(failed)?;
    if copied != length || ade_core::store::current_file_len(staged.as_file(), staged.path()).map_err(failed)? != Some(length) {
        return Err("The file changed while it was being copied. Try again.".to_string());
    }
    validate()?;
    for nth in 1..10_000 {
        let numbered = if nth == 1 { stem.clone() } else { format!("{stem}-{nth}") };
        let copy = folder.join(match &extension {
            Some(extension) => format!("{numbered}.{extension}"),
            None => numbered,
        });
        match staged.persist_noclobber(&copy) {
            Ok(_) => return Ok(copy),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => staged = error.file,
            Err(error) => return Err(format!("Cannot save {}: {}", copy.display(), error.error)),
        }
    }
    Err("Too many files of this name are in the folder.".into())
}

fn permissions(tools: &Tools) -> MediaPermissions {
    // The fake's windows need no permission, and a test never asks the system about one.
    if tools.fake.is_some() {
        return MediaPermissions { screen_recording: Permission::Granted, accessibility: Permission::Granted, microphone: None, full_disk_access: None };
    }
    let permission = |granted: Option<bool>| match granted {
        Some(true) => Permission::Granted,
        Some(false) => Permission::Denied,
        None => Permission::Unknown,
    };
    MediaPermissions { screen_recording: permission(system::screen_recording()), accessibility: permission(system::accessibility()), microphone: None, full_disk_access: None }
}

/// What the system says about the app's permissions, without asking the user for any.
#[cfg(target_os = "macos")]
mod system {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        // `Boolean`, an unsigned char.
        fn AXIsProcessTrusted() -> u8;
    }

    pub(super) fn screen_recording() -> Option<bool> {
        // SAFETY: a plain call without arguments; it reads the permission and shows no prompt.
        Some(unsafe { CGPreflightScreenCaptureAccess() })
    }

    pub(super) fn accessibility() -> Option<bool> {
        // SAFETY: a plain call without arguments; it reads the permission and shows no prompt.
        Some(unsafe { AXIsProcessTrusted() } != 0)
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub(super) fn screen_recording() -> Option<bool> {
        None
    }

    pub(super) fn accessibility() -> Option<bool> {
        None
    }
}

/// The page of System Settings where the user grants `pane`.
fn privacy_url(pane: PrivacyPane) -> &'static str {
    match pane {
        PrivacyPane::FullDiskAccess => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles",
        PrivacyPane::ScreenRecording => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        PrivacyPane::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        PrivacyPane::Microphone => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
        PrivacyPane::SpeechRecognition => "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition",
    }
}

/// What can be captured now. Asking captures nothing and shows no prompt.
#[tauri::command]
pub async fn media_sources() -> Result<MediaSources, String> {
    crate::shell::task::spawn_blocking(|| sources(&Tools::read(), crate::features::phones())).await.map_err(|error| error.to_string())
}

/// A picture of `source` for the draft; a window comes with a note of its text.
#[tauri::command]
pub async fn media_capture(app: crate::shell::AppHandle, source: CaptureSource, flash: Option<bool>, include_accessibility: Option<bool>) -> Result<Vec<MediaFile>, String> {
    capture_for_window(app, source, flash, include_accessibility, None).await
}

#[tauri::command]
pub async fn snapshot_watch(webview: crate::shell::Window, modifiers: Vec<String>) -> Result<(), String> {
    if crate::local_page::own_window(&webview)? != "main" {
        return Err("Use the main window for SnapShots.".into());
    }
    let app = webview.app_handle().clone();
    let (send, recv) = async_channel::bounded(1);
    webview
        .app_handle()
        .run_on_main_thread(move || {
            let _ = send.try_send(snapshot::configure(app, modifiers));
        })
        .map_err(|e| e.to_string())?;
    recv.recv().await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn snapshot_take(webview: crate::shell::Window, flash: bool, include_accessibility: bool) -> Result<Vec<MediaFile>, String> {
    if crate::local_page::own_window(&webview)? != "main" {
        return Err("Use the main window for SnapShots.".into());
    }
    let app = webview.app_handle().clone();
    let result = async {
        let target = snapshot::take()?;
        let source = CaptureSource::Window { id: target.id };
        capture_for_window(app.clone(), source, Some(flash), Some(include_accessibility), Some(target)).await
    }
    .await;
    crate::desktop::raise(&app);
    result
}

async fn capture_for_window(
    app: crate::shell::AppHandle,
    source: CaptureSource,
    flash: Option<bool>,
    include_accessibility: Option<bool>,
    expected: Option<ade_core::snap::Window>,
) -> Result<Vec<MediaFile>, String> {
    crate::shell::task::spawn_blocking(move || {
        let tools = Tools::read();
        if let Some(window) = expected.as_ref() {
            if permissions(&tools).screen_recording != Permission::Granted {
                return Err("Allow Screen Recording for Agent before taking a SnapShot.".into());
            }
            if !tools.windows().contains(window) {
                return Err("The captured window changed or closed. Try again.".into());
            }
        }
        let files = capture_with_accessibility(&tools, &source, include_accessibility.unwrap_or(true))?;
        if let Some(window) = expected {
            if !tools.windows().contains(&window) {
                return Err("The captured window changed or closed. Try again.".into());
            }
            if !files.iter().any(|f| f.mime == "image/png") {
                return Err("Could not capture the window. Check Screen Recording permission.".into());
            }
        }
        if flash == Some(true)
            && let CaptureSource::Window { id } = source
            && files.iter().any(|f| f.mime == "image/png")
        {
            if let Some(fake) = &tools.fake {
                let _ = std::fs::write(fake.join("flash"), id.to_string());
            }
            // A fake's windows are made up, unless its folder says that the id is one of a window on screen.
            #[cfg(target_os = "macos")]
            if tools.fake.as_ref().is_none_or(|fake| fake.join("show-flash").is_file()) {
                let _ = app.run_on_main_thread(move || ade_core::snap::flash(id));
            }
            #[cfg(not(target_os = "macos"))]
            let _ = app;
        }
        Ok(files)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Starts recording `source`. One recording runs at a time, and it ends by itself at its limit.
#[tauri::command]
pub async fn media_record_start(media: State<'_, Media>, source: CaptureSource) -> Result<RecordingInfo, String> {
    let recordings = media.0.clone();
    crate::shell::task::spawn_blocking(move || recordings.start(&Tools::read(), &source)).await.map_err(|error| error.to_string())?
}

/// Ends the recording `id` and keeps its file for `media_clip`.
#[tauri::command]
pub async fn media_record_stop(media: State<'_, Media>, id: String) -> Result<MediaClip, String> {
    let recordings = media.0.clone();
    crate::shell::task::spawn_blocking(move || recordings.stop(&Tools::read(), &id)).await.map_err(|error| error.to_string())?
}

/// Drops the recording `id`, running or finished.
#[tauri::command]
pub async fn media_record_cancel(media: State<'_, Media>, id: String) -> Result<(), String> {
    let recordings = media.0.clone();
    crate::shell::task::spawn_blocking(move || recordings.cancel(&id)).await.map_err(|error| error.to_string())
}

/// The bytes of the finished recording `id`, once.
#[tauri::command]
pub fn media_clip(media: State<Media>, id: String) -> Result<tauri::ipc::Response, String> {
    media.0.clip(&id).map(tauri::ipc::Response::new).ok_or_else(|| "This recording was already collected.".to_string())
}

/// The bytes of one of the store's attachments, for its player.
#[tauri::command]
pub async fn media_attachment(store: State<'_, Mutex<Store>>, path: String) -> Result<tauri::ipc::Response, String> {
    let blobs = store.lock().unwrap().blobs();
    let path = attachment(&blobs, &path)?;
    use std::io::Read;
    const TOO_LARGE: &str = "This file is too large to play here. Open it in its app instead.";
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size > ATTACHMENT_LIMIT {
        return Err(TOO_LARGE.into());
    }
    // A recording may still grow after metadata was read.
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(ATTACHMENT_LIMIT + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > ATTACHMENT_LIMIT {
        return Err(TOO_LARGE.into());
    }
    Ok(tauri::ipc::Response::new(bytes))
}

fn attachment_size(blobs: &Path, path: &str) -> Result<u64, String> {
    std::fs::metadata(attachment(blobs, path)?).map(|file| file.len()).map_err(|error| error.to_string())
}

/// How many bytes one of the store's attachments has, for its card.
#[tauri::command]
pub async fn media_attachment_size(store: State<'_, Mutex<Store>>, path: String) -> Result<u64, String> {
    let blobs = store.lock().unwrap().blobs();
    attachment_size(&blobs, &path)
}

/// One of the store's attachments, for the system's clipboard.
pub fn attachment_to_copy(store: &Mutex<Store>, path: &str) -> Result<PathBuf, String> {
    let blobs = store.lock().unwrap().blobs();
    attachment(&blobs, path)
}

/// Opens one of the store's attachments in the system's app for it; a kind that could run is shown in its folder.
#[tauri::command]
pub async fn media_open(store: State<'_, Mutex<Store>>, path: String) -> Result<(), String> {
    let blobs = store.lock().unwrap().blobs();
    let path = attachment(&blobs, &path)?;
    open(&Tools::read(), path.as_os_str(), !opens_safely(&path))
}

/// Copies one of the store's attachments to the Downloads folder and returns the copy's path.
#[tauri::command]
pub async fn media_save(store: State<'_, Mutex<Store>>, path: String) -> Result<String, String> {
    let blobs = store.lock().unwrap().blobs();
    let path = attachment(&blobs, &path)?;
    save_copy(&path, &downloads(&Tools::read())?).map(|copy| copy.to_string_lossy().into_owned())
}

/// What the system allows the app now. Asking shows no prompt.
#[tauri::command]
pub fn media_permissions(detailed: Option<bool>) -> MediaPermissions {
    let tools = Tools::read();
    let mut result = permissions(&tools);
    if detailed == Some(true) {
        if let Some(dir) = tools.fake {
            let status = |key| if dir.join(key).exists() { Permission::Denied } else { Permission::Granted };
            result.screen_recording = status("deny-screen");
            result.accessibility = status("deny-accessibility");
            result.microphone = Some(status("deny-microphone"));
            result.full_disk_access = Some(status("deny-disk"));
        } else {
            #[cfg(target_os = "macos")]
            {
                use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
                // SAFETY: AVFoundation supplies the constant. Reading status does not start capture or request access.
                let status = unsafe { AVMediaTypeAudio.map(|media| AVCaptureDevice::authorizationStatusForMediaType(media)) };
                result.microphone = Some(match status {
                    Some(AVAuthorizationStatus::Authorized) => Permission::Granted,
                    Some(AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted) => Permission::Denied,
                    _ => Permission::Unknown,
                });
                // macOS has no public full-disk authorization status. Probe only after a manual check.
                // Drop the handle immediately, without reading any bytes or retaining the path.
                result.full_disk_access = Some(match std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db") {
                    Ok(_) => Permission::Granted,
                    Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Permission::Denied,
                    Err(_) => Permission::Unknown,
                });
            }
        }
    }
    result
}

/// Opens the page of System Settings where `pane` is granted.
#[tauri::command]
pub fn media_open_privacy(pane: PrivacyPane) -> Result<(), String> {
    let tools = Tools::read();
    if tools.fake.is_none() && !cfg!(target_os = "macos") {
        return Err("These settings are in System Settings on a Mac only.".into());
    }
    open(&tools, OsStr::new(privacy_url(pane)), false)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A fake tools folder: two windows, and whichever tools a test adds.
    pub(super) fn fake() -> (tempfile::TempDir, Tools) {
        let dir = tempfile::Builder::new().prefix("ade-t3-6517-media-tools-").tempdir_in("/tmp").unwrap();
        std::fs::write(dir.path().join("windows.json"), r#"[{"id":41,"app":"Fixture Editor","title":"notes.txt"},{"id":42,"app":"Fixture Terminal"},{"id":"x","app":"Broken"}]"#).unwrap();
        let tools = Tools { fake: Some(dir.path().to_path_buf()), path: None, home: None };
        (dir, tools)
    }

    #[test]
    fn only_the_stores_attachments_are_read() {
        let dir = tempfile::Builder::new().prefix("ade-t3-6517-media-blobs-").tempdir_in("/tmp").unwrap();
        let blobs = dir.path().join("blobs");
        std::fs::create_dir_all(blobs.join("ab")).unwrap();
        std::fs::write(blobs.join("ab/voice.wav"), "RIFF").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "private").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), blobs.join("ab/link.txt")).unwrap();
        let inside = blobs.join("ab/voice.wav");
        assert_eq!(attachment(&blobs, &inside.to_string_lossy()), Ok(ade_core::workspace::canonicalize(&inside).unwrap()));
        assert_eq!(attachment(&blobs, &blobs.join("ab/../ab/voice.wav").to_string_lossy()), Ok(ade_core::workspace::canonicalize(&inside).unwrap()));
        assert_eq!(attachment_size(&blobs, &inside.to_string_lossy()), Ok(4));
        assert!(attachment_size(&blobs, &dir.path().join("secret.txt").to_string_lossy()).is_err());
        let refused = Err("This file is not one of the app's attachments.".to_string());
        for path in [
            dir.path().join("secret.txt"),
            blobs.join("ab/../../secret.txt"),
            blobs.join("ab/link.txt"),
            blobs.join("ab"),
            blobs.join("ab/missing.wav"),
            PathBuf::from("/etc/hosts"),
            PathBuf::from("relative.wav"),
        ] {
            assert_eq!(attachment(&blobs, &path.to_string_lossy()), refused, "{}", path.display());
        }
        assert_eq!(attachment(&dir.path().join("no-store"), &inside.to_string_lossy()), refused);
    }

    #[test]
    fn a_sent_file_named_by_a_served_agent_gets_its_path_back() {
        let dir = tempfile::Builder::new().prefix("ade-media-sent-").tempdir_in("/tmp").unwrap();
        let file = |folder: &str, name: &str| {
            let path = dir.path().join("blobs").join(folder).join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
            path.to_string_lossy().into_owned()
        };
        let (first, second, cut) = (file("1a", "image.png"), file("2b", "image.png"), file("3c", "Bug #12.png"));
        let named = ["blobs/2b/image.png", "blobs/1a/image.png", "blobs/3c/Bug ", "blobs/4d/gone.png", "notes.md"].map(String::from);
        let Event::User { attachments, .. } = sent(dir.path(), Event::User { text: "Look".into(), attachments: named.to_vec() }) else { panic!("another event") };
        assert_eq!(attachments, [second, first, cut, "blobs/4d/gone.png".into(), "notes.md".into()]);
    }

    #[test]
    fn a_saved_copy_never_overwrites() {
        let dir = tempfile::Builder::new().prefix("ade-t3-6517-media-save-").tempdir_in("/tmp").unwrap();
        let (source, folder) = (dir.path().join("clip.tar.gz"), dir.path().join("Downloads"));
        std::fs::write(&source, "one").unwrap();
        assert_eq!(save_copy(&source, &folder), Ok(folder.join("clip.tar.gz")));
        std::fs::write(&source, "two").unwrap();
        assert_eq!(save_copy(&source, &folder), Ok(folder.join("clip.tar-2.gz")));
        assert_eq!(save_copy(&source, &folder), Ok(folder.join("clip.tar-3.gz")));
        assert_eq!((std::fs::read_to_string(folder.join("clip.tar.gz")).unwrap(), std::fs::read_to_string(folder.join("clip.tar-2.gz")).unwrap()), ("one".to_string(), "two".to_string()));
        let bare = dir.path().join("README");
        std::fs::write(&bare, "x").unwrap();
        assert_eq!((save_copy(&bare, &folder), save_copy(&bare, &folder)), (Ok(folder.join("README")), Ok(folder.join("README-2"))));
        assert!(save_copy(&dir.path().join("missing.wav"), &folder).is_err());
        // A copy that failed leaves nothing: no empty file of that name, no half-written one beside it.
        let mut left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec!["README", "README-2", "clip.tar-2.gz", "clip.tar-3.gz", "clip.tar.gz"]);
    }

    #[test]
    fn a_file_that_could_run_is_shown_in_its_folder_and_the_fake_opens_nothing() {
        for name in ["shot.PNG", "voice.wav", "clip.mov", "notes.md", "paper.pdf"] {
            assert!(opens_safely(Path::new(name)), "{name}");
        }
        for name in ["run.command", "Evil.app", "setup.sh", "tool.exe", "page.html", "drawing.svg", "README", "macro.docm"] {
            assert!(!opens_safely(Path::new(name)), "{name}");
        }
        let (dir, tools) = fake();
        open(&tools, OsStr::new("/blobs/ab/voice.wav"), false).unwrap();
        open(&tools, OsStr::new("/blobs/ab/run.command"), true).unwrap();
        open(&tools, OsStr::new(privacy_url(PrivacyPane::ScreenRecording)), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("opened.log")).unwrap(),
            "/blobs/ab/voice.wav\nreveal /blobs/ab/run.command\nx-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture\n"
        );
    }
}
