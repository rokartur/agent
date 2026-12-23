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

use ade_core::store::Store;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;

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
    /// A recording ends after this long; the page collects it then.
    length: Duration,
    /// How late the page may be before the recorder is ended for it.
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

/// Where the capture tools are, read when the page asks. Tests build their own.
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
            Some(ade_core::snap::Window { id, pid: 0, owner: entry["app"].as_str()?.to_string(), title: entry["title"].as_str().unwrap_or_default().to_string() })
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

/// A picture of `source`. A window also gives a note with its accessible text, which goes alone when the picture
/// fails, as it does without the Screen Recording permission.
#[cfg(test)]
fn capture(tools: &Tools, source: &CaptureSource) -> Result<Vec<MediaFile>, String> {
    capture_with_accessibility(tools, source, true)
}

fn capture_with_accessibility(tools: &Tools, source: &CaptureSource, include: bool) -> Result<Vec<MediaFile>, String> {
    let stamp = ade_core::store::now_ms();
    let temp = tempfile::Builder::new().prefix("agent-capture-").tempdir().map_err(|error| error.to_string())?;
    let shot = temp.path().join("shot.png");
    match target(tools, source)? {
        Target::Window(window) if tools.fake.is_none() => {
            let files = ade_core::snap::take_with_accessibility(&window, temp.path(), &format!("snapshot-{stamp}"), include)?;
            let mut attached = Vec::new();
            for path in &files {
                let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
                attached.push(media_file(path.file_name().unwrap_or_default().to_string_lossy().into_owned(), mime_of(path), &bytes));
            }
            Ok(attached)
        }
        // The fake's window has no process to read text from: its picture comes from the fake tool, and its note
        // is the one a window without readable text gets.
        Target::Window(window) => {
            let asked = format!("-l{}", window.id);
            let taken = run(&tool(tools, "screencapture")?, &[OsStr::new("-x"), OsStr::new("-o"), OsStr::new(&asked), shot.as_os_str()], CAPTURING)?;
            let note = if include { format!("Snap shot of the window {}.\n\nThe window has no text the accessibility API can read.\n", window.label()) } else { ade_core::snap::label_only(&window) };
            let note = media_file(format!("snapshot-{stamp}.md"), "text/markdown", note.as_bytes());
            let bytes = std::fs::read(&shot).unwrap_or_default();
            Ok(if taken.ok && bytes.starts_with(PNG_MAGIC) { vec![media_file(format!("snapshot-{stamp}.png"), "image/png", &bytes), note] } else { vec![note] })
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

/// The running recording, one at a time, and the finished one the page has not collected yet.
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

    /// The page ends a recording at its length. When it does not, the recorder is ended for it, and a recording that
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
        // Only the newest waits: a recording the page never collected does not stay in memory behind it.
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

impl Media {
    pub fn new() -> Media {
        Media(Recordings::new(LIMITS))
    }
}

/// `path` when it is one of the store's own attachments: the page names the file, so it gets no other.
fn attachment(blobs: &Path, path: &str) -> Result<PathBuf, String> {
    let refused = || "This file is not one of the app's attachments.".to_string();
    let path = Path::new(path).canonicalize().map_err(|_| refused())?;
    if !path.is_file() || !path.starts_with(blobs.canonicalize().map_err(|_| refused())?) {
        return Err(refused());
    }
    Ok(path)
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
        open::that_detached(Path::new(what).parent().unwrap_or(Path::new(what)))
    } else {
        open::that_detached(what)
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

pub(crate) fn download_folder() -> Result<PathBuf, String> {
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
    tauri::async_runtime::spawn_blocking(|| sources(&Tools::read(), crate::features::phones())).await.map_err(|error| error.to_string())
}

/// A picture of `source` for the draft; a window comes with a note of its text.
#[tauri::command]
pub async fn media_capture(app: tauri::AppHandle, source: CaptureSource, flash: Option<bool>, include_accessibility: Option<bool>) -> Result<Vec<MediaFile>, String> {
    capture_for_window(app, source, flash, include_accessibility, None).await
}

#[tauri::command]
pub async fn snapshot_watch(webview: tauri::Webview, modifiers: Vec<String>) -> Result<(), String> {
    use tauri::Manager;
    if crate::local_page::own_window(&webview)? != "main" {
        return Err("Use the main window for SnapShots.".into());
    }
    let app = webview.app_handle().clone();
    let (send, recv) = async_channel::bounded(1);
    webview
        .run_on_main_thread(move || {
            let _ = send.try_send(snapshot::configure(app, modifiers));
        })
        .map_err(|e| e.to_string())?;
    recv.recv().await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn snapshot_take(webview: tauri::Webview, flash: bool, include_accessibility: bool) -> Result<Vec<MediaFile>, String> {
    use tauri::Manager;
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
    app: tauri::AppHandle,
    source: CaptureSource,
    flash: Option<bool>,
    include_accessibility: Option<bool>,
    expected: Option<ade_core::snap::Window>,
) -> Result<Vec<MediaFile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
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
                let _ = tauri::Manager::run_on_main_thread(&app, move || ade_core::snap::flash(id));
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
    tauri::async_runtime::spawn_blocking(move || recordings.start(&Tools::read(), &source)).await.map_err(|error| error.to_string())?
}

/// Ends the recording `id` and keeps its file for `media_clip`.
#[tauri::command]
pub async fn media_record_stop(media: State<'_, Media>, id: String) -> Result<MediaClip, String> {
    let recordings = media.0.clone();
    tauri::async_runtime::spawn_blocking(move || recordings.stop(&Tools::read(), &id)).await.map_err(|error| error.to_string())?
}

/// Drops the recording `id`, running or finished.
#[tauri::command]
pub async fn media_record_cancel(media: State<'_, Media>, id: String) -> Result<(), String> {
    let recordings = media.0.clone();
    tauri::async_runtime::spawn_blocking(move || recordings.cancel(&id)).await.map_err(|error| error.to_string())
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
    use std::os::unix::fs::PermissionsExt as _;

    use super::record::fixtures::{ADB, RECORDER, ready};
    use super::*;

    const PNG: &str = "\\211PNG\\r\\n\\032\\n-fixture";
    const UDID: &str = "0A1B2C3D-0000-4000-8000-000000000001";
    const SIMULATORS: &str = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"udid":"0A1B2C3D-0000-4000-8000-000000000001","name":"iPhone 17","state":"Booted"}]}}"#;
    const NEEDS_INTERRUPTS: &str = "SIGINT is ignored in this process, so the fake recorders cannot be told to stop: run the tests in the foreground, not with `&` from a script";

    /// A fake tools folder: two windows, and whichever tools a test adds.
    pub(super) fn fake() -> (tempfile::TempDir, Tools) {
        let dir = tempfile::Builder::new().prefix("ade-t3-6517-media-tools-").tempdir_in("/tmp").unwrap();
        std::fs::write(dir.path().join("windows.json"), r#"[{"id":41,"app":"Fixture Editor","title":"notes.txt"},{"id":42,"app":"Fixture Terminal"},{"id":"x","app":"Broken"}]"#).unwrap();
        let tools = Tools { fake: Some(dir.path().to_path_buf()), path: None, home: None };
        (dir, tools)
    }

    /// An executable shell script named `name` in `dir`.
    pub(super) fn script(dir: &Path, name: &str, body: &str) {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Whether an interrupt reaches a child. A process started with `&` from a script ignores SIGINT, and so do its
    /// children: a shell cannot trap a signal that was ignored when it started.
    pub(super) fn interrupts_arrive() -> bool {
        Command::new("/bin/sh").args(["-c", "trap 'exit 7' INT; kill -INT $$; exit 0"]).status().is_ok_and(|status| status.code() == Some(7))
    }

    /// An xcrun with one booted simulator: it gives a small PNG as its screenshot and records as `RECORDER` does.
    fn xcrun(dir: &Path) {
        let pictures =
            format!("if [ \"$2\" = list ]; then\n  echo '{SIMULATORS}'\n  exit 0\nfi\nif [ \"$4\" = screenshot ]; then\n  for last; do :; done\n  printf '{PNG}' > \"$last\"\n  exit 0\nfi\n");
        script(dir, "xcrun", &format!("{pictures}{RECORDER}"));
    }

    fn decoded(file: &MediaFile) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(&file.data).unwrap()
    }

    fn asked(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("asked")).unwrap_or_default()
    }

    /// Waits for `check`, which another thread or process makes true.
    fn eventually(what: &str, check: impl Fn() -> bool) {
        let started = Instant::now();
        while !check() {
            assert!(started.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_contract_keeps_the_names_the_page_reads() {
        let source = |json: serde_json::Value| serde_json::from_value::<CaptureSource>(json).unwrap();
        assert_eq!(source(serde_json::json!({ "kind": "window", "id": 41 })), CaptureSource::Window { id: 41 });
        assert_eq!(source(serde_json::json!({ "kind": "simulator", "id": "A-1" })), CaptureSource::Simulator { id: "A-1".into() });
        assert_eq!(source(serde_json::json!({ "kind": "android", "id": "emulator-5554" })), CaptureSource::Android { id: "emulator-5554".into() });
        let pane = |name: &str| serde_json::from_value::<PrivacyPane>(serde_json::json!(name)).unwrap();
        assert_eq!(
            (pane("screen_recording"), pane("accessibility"), pane("microphone"), pane("speech_recognition")),
            (PrivacyPane::ScreenRecording, PrivacyPane::Accessibility, PrivacyPane::Microphone, PrivacyPane::SpeechRecognition)
        );
        let permissions = MediaPermissions { screen_recording: Permission::Denied, accessibility: Permission::Unknown, microphone: None, full_disk_access: None };
        assert_eq!(serde_json::to_value(permissions).unwrap(), serde_json::json!({ "screen_recording": "denied", "accessibility": "unknown" }));
        let device = DeviceSource { id: "A-1".into(), kind: DeviceKind::Simulator, name: "iPhone 17".into(), detail: "iOS 27.0".into() };
        assert_eq!(serde_json::to_value(device).unwrap(), serde_json::json!({ "id": "A-1", "kind": "simulator", "name": "iPhone 17", "detail": "iOS 27.0" }));
        let info = RecordingInfo { id: "r1".into(), name: "Fixture Editor: notes.txt".into(), limit_seconds: 180 };
        assert_eq!(serde_json::to_value(info).unwrap(), serde_json::json!({ "id": "r1", "name": "Fixture Editor: notes.txt", "limit_seconds": 180 }));
        let clip = MediaClip { id: "r1".into(), name: "recording-1.mov".into(), mime: "video/quicktime".into(), bytes: 10, seconds: 1.5 };
        assert_eq!(serde_json::to_value(clip).unwrap(), serde_json::json!({ "id": "r1", "name": "recording-1.mov", "mime": "video/quicktime", "bytes": 10, "seconds": 1.5 }));
        let file = media_file("shot.png".into(), "image/png", b"\x89PNG");
        assert_eq!(serde_json::to_value(file).unwrap(), serde_json::json!({ "name": "shot.png", "mime": "image/png", "data": "iVBORw==" }));
    }

    #[test]
    fn the_fake_folder_is_the_only_source_of_windows_and_tools() {
        let (dir, tools) = fake();
        assert_eq!(tools.find("screencapture"), None);
        script(dir.path(), "screencapture", "exit 0\n");
        assert_eq!(tools.find("screencapture"), Some(dir.path().join("screencapture")));
        // A tool of the system is not looked for: `sh` exists, but not in the fake folder.
        assert_eq!(tools.find("sh"), None);
        let listed = sources(&tools, true);
        assert_eq!(
            listed.windows,
            vec![
                WindowSource { id: 41, app: "Fixture Editor".into(), title: "notes.txt".into(), label: "Fixture Editor: notes.txt".into() },
                WindowSource { id: 42, app: "Fixture Terminal".into(), title: String::new(), label: "Fixture Terminal".into() },
            ]
        );
        assert!(listed.devices.is_empty(), "{:?}", listed.devices);
        assert_eq!(listed.notes, vec![NO_XCODE.to_string(), NO_ADB.to_string()]);
        assert_eq!(permissions(&tools), MediaPermissions { screen_recording: Permission::Granted, accessibility: Permission::Granted, microphone: None, full_disk_access: None });
        assert_eq!(downloads(&tools), Ok(dir.path().join("Downloads")));
    }

    #[test]
    fn tools_are_found_on_the_path_and_in_the_android_sdk() {
        let dir = tempfile::Builder::new().prefix("ade-t3-6517-media-path-").tempdir_in("/tmp").unwrap();
        let sdk = dir.path().join("home/Library/Android/sdk/platform-tools");
        std::fs::create_dir_all(&sdk).unwrap();
        script(&sdk, "ade-fixture-adb", "exit 0\n");
        script(dir.path(), "ade-fixture-tool", "exit 0\n");
        let tools = Tools { fake: None, path: Some(std::env::join_paths([Path::new("relative"), dir.path()]).unwrap()), home: Some(dir.path().join("home")) };
        assert_eq!(tools.find("ade-fixture-tool"), Some(dir.path().join("ade-fixture-tool")));
        assert_eq!(tools.find("ade-fixture-adb"), Some(sdk.join("ade-fixture-adb")));
        assert_eq!(tools.find("ade-fixture-missing"), None);
        assert_eq!(downloads(&tools), Ok(dir.path().join("home/Downloads")));
        assert_eq!(downloads(&Tools::default()), Err("The Downloads folder is not known.".to_string()));
    }

    #[test]
    fn devices_are_listed_with_what_stands_in_the_way() {
        let (dir, tools) = fake();
        xcrun(dir.path());
        script(dir.path(), "adb", ADB);
        let listed = sources(&tools, true);
        assert_eq!(
            listed.devices,
            vec![
                DeviceSource { id: UDID.into(), kind: DeviceKind::Simulator, name: "iPhone 17".into(), detail: "iOS 27.0".into() },
                DeviceSource { id: "emulator-5554".into(), kind: DeviceKind::Android, name: "Pixel 9".into(), detail: "emulator-5554".into() },
            ]
        );
        assert_eq!(listed.notes, vec!["Android device R58M is not authorized: allow USB debugging on it.".to_string()]);
        // Listing asks adb for its list and nothing else, and records nothing.
        assert_eq!(asked(dir.path()), "devices -l\n");
        // Without the phone options nothing more is asked and only windows are listed.
        let off = sources(&tools, false);
        assert!(off.devices.is_empty() && off.notes.is_empty() && !off.windows.is_empty());
        assert_eq!(asked(dir.path()), "devices -l\n");
    }

    #[test]
    fn a_tool_that_fails_or_hangs_is_a_note_not_a_stall() {
        let (dir, tools) = fake();
        script(dir.path(), "xcrun", "echo 'CoreSimulator is not available.' >&2\nexit 1\n");
        script(dir.path(), "adb", "echo 'cannot bind to 127.0.0.1:5037' >&2\nexit 1\n");
        assert_eq!(
            sources(&tools, true).notes,
            vec!["Simulators are not listed: CoreSimulator is not available.".to_string(), "Android devices are not listed: cannot bind to 127.0.0.1:5037.".to_string()]
        );
        // The command line tools without Xcode have no simctl.
        script(dir.path(), "xcrun", "echo 'xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH' >&2\nexit 72\n");
        script(dir.path(), "adb", "exit 0\n");
        assert_eq!(sources(&tools, true).notes, vec![NO_XCODE.to_string()]);
        script(dir.path(), "slow", "exec sleep 30\n");
        let started = Instant::now();
        assert_eq!(run(&dir.path().join("slow"), &[], Duration::from_millis(200)).err(), Some("slow did not answer in time.".to_string()));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(run(&dir.path().join("absent"), &[], Duration::from_secs(1)).err().unwrap().starts_with("Cannot run absent: "));
        script(dir.path(), "loud", "printf 'out'\nprintf '\\n  first reason.\\nsecond\\n' >&2\nexit 4\n");
        let loud = run(&dir.path().join("loud"), &[], Duration::from_secs(10)).ok().unwrap();
        assert_eq!((loud.ok, loud.stdout.as_slice(), loud.said()), (false, b"out".as_slice(), "first reason"));
    }

    #[test]
    fn a_window_capture_is_its_picture_and_a_note() {
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", &format!("for last; do :; done\necho \"$*\" > \"$(dirname \"$0\")/asked\"\nprintf '{PNG}' > \"$last\"\n"));
        let files = capture(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        assert_eq!(
            files.iter().map(|file| (file.mime.as_str(), file.name.ends_with(".png"), file.name.ends_with(".md"))).collect::<Vec<_>>(),
            vec![("image/png", true, false), ("text/markdown", false, true)]
        );
        assert!(files.iter().all(|file| file.name.starts_with("snapshot-")));
        assert_eq!(decoded(&files[0]), b"\x89PNG\r\n\x1a\n-fixture".to_vec());
        assert_eq!(String::from_utf8(decoded(&files[1])).unwrap(), "Snap shot of the window Fixture Editor: notes.txt.\n\nThe window has no text the accessibility API can read.\n");
        // No sound, no shadow, and the one window that was chosen.
        assert!(asked(dir.path()).starts_with("-x -o -l41 /"), "{}", asked(dir.path()));
    }

    #[test]
    fn a_capture_without_a_picture_is_the_note_alone() {
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", "exit 1\n");
        let files = capture(&tools, &CaptureSource::Window { id: 42 }).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].name.ends_with(".md") && String::from_utf8(decoded(&files[0])).unwrap().starts_with("Snap shot of the window Fixture Terminal."));
        // A tool that writes something that is not a picture gives the note alone as well.
        script(dir.path(), "screencapture", "for last; do :; done\nprintf 'not a picture' > \"$last\"\n");
        assert_eq!(capture(&tools, &CaptureSource::Window { id: 42 }).unwrap().len(), 1);
        std::fs::remove_file(dir.path().join("screencapture")).unwrap();
        assert_eq!(capture(&tools, &CaptureSource::Window { id: 42 }), Err("screencapture is not installed.".to_string()));
    }

    #[test]
    fn only_a_listed_source_is_captured() {
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", "touch \"$(dirname \"$0\")/ran\"\n");
        xcrun(dir.path());
        script(dir.path(), "adb", ADB);
        assert_eq!(capture(&tools, &CaptureSource::Window { id: 7 }), Err("The window has closed.".to_string()));
        assert_eq!(capture(&tools, &CaptureSource::Simulator { id: "0A1B2C3D-0000-4000-8000-00000000FFFF".into() }), Err("The device is no longer connected.".to_string()));
        // A device that is not authorized is not listed, and a simulator's id is not an Android device's.
        assert_eq!(capture(&tools, &CaptureSource::Android { id: "R58M".into() }), Err("The device is no longer connected.".to_string()));
        assert_eq!(capture(&tools, &CaptureSource::Android { id: UDID.into() }), Err("The device is no longer connected.".to_string()));
        assert_eq!(asked(dir.path()), "devices -l\ndevices -l\n");
        // An option is not an id, and no tool is asked about it.
        std::fs::remove_file(dir.path().join("asked")).unwrap();
        assert_eq!(capture(&tools, &CaptureSource::Simulator { id: "--help".into() }), Err("This is not a device's id.".to_string()));
        assert_eq!(capture(&tools, &CaptureSource::Android { id: "-s".into() }), Err("This is not a device's id.".to_string()));
        assert_eq!(asked(dir.path()), "");
        assert!(!dir.path().join("ran").exists(), "nothing was captured");
    }

    #[test]
    fn a_device_capture_is_its_screen() {
        let (dir, tools) = fake();
        xcrun(dir.path());
        script(dir.path(), "adb", ADB);
        for (source, prefix) in [(CaptureSource::Simulator { id: UDID.into() }, "simulator-"), (CaptureSource::Android { id: "emulator-5554".into() }, "android-")] {
            let files = capture(&tools, &source).unwrap();
            assert_eq!(files.len(), 1, "{source:?}");
            assert!(files[0].name.starts_with(prefix) && files[0].name.ends_with(".png"), "{}", files[0].name);
            assert_eq!((files[0].mime.as_str(), decoded(&files[0])), ("image/png", b"\x89PNG\r\n\x1a\n-fixture".to_vec()));
        }
    }

    #[test]
    fn a_device_that_gives_no_picture_says_so() {
        let (dir, tools) = fake();
        script(dir.path(), "adb", "case \"$*\" in\n  'devices -l') printf 'List of devices attached\\nemulator-5554 device\\n' ;;\n  *) echo 'error: device offline' >&2; exit 1 ;;\nesac\n");
        script(dir.path(), "xcrun", &format!("if [ \"$2\" = list ]; then echo '{SIMULATORS}'; else for last; do :; done; printf 'not a picture' > \"$last\"; fi\n"));
        assert_eq!(capture(&tools, &CaptureSource::Android { id: "emulator-5554".into() }), Err("The device gave no picture: error: device offline.".to_string()));
        assert_eq!(capture(&tools, &CaptureSource::Simulator { id: UDID.into() }), Err("The device gave no picture.".to_string()));
    }

    #[test]
    fn a_recording_is_stopped_and_collected_once() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", RECORDER);
        let recordings = Recordings::new(LIMITS);
        let info = recordings.start(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        ready(dir.path());
        assert_eq!((info.name.as_str(), info.limit_seconds), ("Fixture Editor: notes.txt", 180));
        // One recording at a time, and each is stopped by its own id.
        assert_eq!(recordings.start(&tools, &CaptureSource::Window { id: 42 }), Err("A recording is already running. Stop it first.".to_string()));
        assert_eq!(recordings.stop(&tools, "another"), Err("This recording is no longer running.".to_string()));
        let clip = recordings.stop(&tools, &info.id).unwrap();
        assert_eq!((clip.id.as_str(), clip.mime.as_str(), clip.bytes), (info.id.as_str(), "video/quicktime", 10));
        assert!(clip.name.starts_with("recording-") && clip.name.ends_with(".mov"), "{}", clip.name);
        assert!(clip.seconds > 0.0 && clip.seconds < 180.0);
        assert_eq!(recordings.clip("another"), None);
        assert_eq!(recordings.clip(&info.id), Some(b"fake-video".to_vec()));
        assert_eq!(recordings.clip(&info.id), None);
        assert_eq!(recordings.stop(&tools, &info.id), Err("This recording is no longer running.".to_string()));
    }

    #[test]
    fn device_recordings_come_as_mp4() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        xcrun(dir.path());
        script(dir.path(), "adb", ADB);
        let recordings = Recordings::new(LIMITS);
        for (source, name) in [(CaptureSource::Simulator { id: UDID.into() }, "iPhone 17"), (CaptureSource::Android { id: "emulator-5554".into() }, "Pixel 9")] {
            let info = recordings.start(&tools, &source).unwrap();
            ready(dir.path());
            assert_eq!(info.name, name);
            let clip = recordings.stop(&tools, &info.id).unwrap();
            assert_eq!((clip.mime.as_str(), clip.name.ends_with(".mp4")), ("video/mp4", true), "{source:?}");
            assert_eq!(recordings.clip(&info.id), Some(b"fake-video".to_vec()), "{source:?}");
        }
    }

    #[test]
    fn a_recording_needs_a_listed_source_and_its_tool() {
        let (dir, tools) = fake();
        let recordings = Recordings::new(LIMITS);
        assert_eq!(recordings.start(&tools, &CaptureSource::Window { id: 7 }), Err("The window has closed.".to_string()));
        assert_eq!(recordings.start(&tools, &CaptureSource::Window { id: 41 }), Err("screencapture is not installed.".to_string()));
        script(dir.path(), "screencapture", "echo 'could not create image from window' >&2\nexit 1\n");
        assert_eq!(recordings.start(&tools, &CaptureSource::Window { id: 41 }), Err("The recording did not start: could not create image from window.".to_string()));
        // A recording that did not start does not stand in the way of the next.
        assert!(recordings.running.lock().unwrap().is_none());
    }

    #[test]
    fn a_discarded_recording_leaves_nothing() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", RECORDER);
        let recordings = Recordings::new(LIMITS);
        let info = recordings.start(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        ready(dir.path());
        recordings.cancel("another");
        assert!(recordings.running.lock().unwrap().is_some());
        recordings.cancel(&info.id);
        assert!(recordings.running.lock().unwrap().is_none());
        assert!(!dir.path().join("ended").exists(), "a discarded recorder is ended without its file");
        // The next may start at once, and a finished recording that is discarded is not handed out.
        let next = recordings.start(&tools, &CaptureSource::Window { id: 42 }).unwrap();
        ready(dir.path());
        let clip = recordings.stop(&tools, &next.id).unwrap();
        recordings.cancel(&clip.id);
        assert_eq!(recordings.clip(&clip.id), None);
    }

    #[test]
    fn a_recording_too_large_for_a_message_is_saved_instead() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", "for last; do :; done\ntrap 'head -c 2097152 /dev/zero > \"$last\"; exit 0' INT\n: > \"$(dirname \"$0\")/ready\"\nwhile :; do sleep 1 & wait $!; done\n");
        let recordings = Recordings::new(Limits { bytes: 1024 * 1024, ..LIMITS });
        let info = recordings.start(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        ready(dir.path());
        let refused = recordings.stop(&tools, &info.id).err().unwrap();
        let saved: Vec<_> = std::fs::read_dir(dir.path().join("Downloads")).unwrap().map(|entry| entry.unwrap().path()).collect();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(refused, format!("The recording is 2.0 MB, and a message takes files up to 1.0 MB. It is saved as {} instead.", saved[0].display()));
        assert_eq!(std::fs::metadata(&saved[0]).unwrap().len(), 2 * 1024 * 1024);
        assert_eq!(recordings.clip(&info.id), None);
    }

    #[test]
    fn a_recording_the_page_does_not_stop_is_ended_for_it() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", RECORDER);
        let recordings = Recordings::new(Limits { length: Duration::from_secs(2), late: Duration::from_secs(1), ..LIMITS });
        let info = recordings.start(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        ready(dir.path());
        eventually("the recorder is ended at the limit", || dir.path().join("ended").exists());
        // The page may still collect it.
        let clip = recordings.stop(&tools, &info.id).unwrap();
        assert_eq!(clip.bytes, 10);
        assert!(clip.seconds <= 2.0, "{}", clip.seconds);
    }

    #[test]
    fn a_recording_nobody_collects_is_dropped() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, tools) = fake();
        script(dir.path(), "screencapture", RECORDER);
        let recordings = Recordings::new(Limits { length: Duration::from_secs(2), late: Duration::from_secs(1), uncollected: Duration::from_millis(500), ..LIMITS });
        let info = recordings.start(&tools, &CaptureSource::Window { id: 41 }).unwrap();
        ready(dir.path());
        eventually("the recording is dropped", || recordings.running.lock().unwrap().is_none());
        assert_eq!(recordings.stop(&tools, &info.id), Err("This recording is no longer running.".to_string()));
        // The next may start.
        let next = recordings.start(&tools, &CaptureSource::Window { id: 42 }).unwrap();
        ready(dir.path());
        assert_eq!(recordings.stop(&tools, &next.id).map(|clip| clip.bytes), Ok(10));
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
        assert_eq!(attachment(&blobs, &inside.to_string_lossy()), Ok(inside.canonicalize().unwrap()));
        assert_eq!(attachment(&blobs, &blobs.join("ab/../ab/voice.wav").to_string_lossy()), Ok(inside.canonicalize().unwrap()));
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

    #[test]
    fn each_permission_has_its_page_of_system_settings() {
        assert_eq!(privacy_url(PrivacyPane::FullDiskAccess), "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles");
        let panes = [PrivacyPane::ScreenRecording, PrivacyPane::Accessibility, PrivacyPane::Microphone, PrivacyPane::SpeechRecognition];
        let pages: Vec<_> = panes.iter().map(|pane| privacy_url(*pane).rsplit('?').next().unwrap()).collect();
        assert_eq!(pages, vec!["Privacy_ScreenCapture", "Privacy_Accessibility", "Privacy_Microphone", "Privacy_SpeechRecognition"]);
        assert!(panes.iter().all(|pane| privacy_url(*pane).starts_with("x-apple.systempreferences:com.apple.preference.security?")));
    }

    #[test]
    fn kinds_of_captured_files_have_their_types_and_sizes_their_words() {
        assert_eq!(
            ["a.png", "a.MD", "a.mov", "a.mp4", "a", "a.bin"].map(|name| mime_of(Path::new(name))),
            ["image/png", "text/markdown", "video/quicktime", "video/mp4", "application/octet-stream", "application/octet-stream"]
        );
        assert_eq!((megabytes(0), megabytes(50 * 1024 * 1024), megabytes(1_572_864)), ("0.0 MB".to_string(), "50.0 MB".to_string(), "1.5 MB".to_string()));
    }
}
