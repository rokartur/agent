//! A running recording of a window or of a device's screen: the recorder's process and the file it leaves.
//!
//! The recorders are command-line tools that record until they are interrupted, as Ctrl-C does in a terminal, and
//! then write the end of their file. The interrupt is sent with `kill`, not through `pre_exec` or a process group:
//! a fork in the app's own process can deadlock (see `ade_core::terminal::macos`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::{args, run};

/// How long a recorder may take to write the end of its file once it is told to stop.
const CLOSING: Duration = Duration::from_secs(20);
/// How long a recorder gets to refuse: a window that has closed, a device that does not record.
const REFUSAL: Duration = Duration::from_millis(400);
/// A recorder that has only just started may not listen for its interrupt yet, and would leave without a file.
const SETTLING: Duration = Duration::from_secs(1);
/// `adb shell screenrecord` records no longer than this, whatever it is asked.
const ANDROID_LIMIT: u64 = 180;
/// Bits a second of an Android recording: its longest then stays within the 50 MB a message takes.
const ANDROID_BIT_RATE: &str = "2000000";

pub(super) struct Recording {
    recorder: Child,
    /// Holds the recording and what the recorder said; removed with them when the recording is dropped.
    dir: tempfile::TempDir,
    file: PathBuf,
    started: Instant,
    length: Duration,
    closing: Duration,
    interrupted: bool,
    /// An Android recording is made on the device and fetched when it ends.
    remote: Option<Remote>,
}

struct Remote {
    adb: PathBuf,
    serial: String,
    /// The file on the device.
    path: String,
    /// A pattern for `pkill -f` that matches the device's recorder but not the command that carries the pattern.
    recorder: String,
}

impl Recording {
    /// Records the window `id`. `screencapture` ends by itself a little after `length`: a recording that is stopped
    /// in time is ended by its interrupt, and one that is never stopped still ends.
    pub(super) fn window(screencapture: &Path, id: u32, length: Duration) -> Result<Recording, String> {
        let (dir, file) = place("mov")?;
        let seconds = (length + Duration::from_secs(5)).as_secs().to_string();
        // No sound is played and none is recorded: `-g`, which records the microphone, is never passed.
        let words: Vec<OsString> = vec!["-v".into(), "-x".into(), "-V".into(), seconds.into(), format!("-l{id}").into(), file.clone().into_os_string()];
        Recording::start(screencapture, words, dir, file, length, None)
    }

    /// Records the screen of the booted simulator `udid`. `simctl` has no limit of its own.
    pub(super) fn simulator(xcrun: &Path, udid: &str, length: Duration) -> Result<Recording, String> {
        let (dir, file) = place("mp4")?;
        let words: Vec<OsString> = vec!["simctl".into(), "io".into(), udid.into(), "recordVideo".into(), "--codec=h264".into(), "--force".into(), file.clone().into_os_string()];
        Recording::start(xcrun, words, dir, file, length, None)
    }

    /// Records the screen of the Android device `serial` on the device itself, in a file named after `id`.
    pub(super) fn android(adb: &Path, serial: &str, id: &str, length: Duration) -> Result<Recording, String> {
        let (dir, file) = place("mp4")?;
        // The id goes into a path and a pattern on the device: only letters and digits of it do.
        let id: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
        // Not the shared storage: a recording there would show among the user's own pictures until it is removed.
        let path = format!("/data/local/tmp/agent-recording-{id}.mp4");
        let seconds = length.as_secs().clamp(1, ANDROID_LIMIT).to_string();
        let words = Vec::from(["-s", serial, "shell", "screenrecord", "--bit-rate", ANDROID_BIT_RATE, "--time-limit", &seconds, &path].map(OsString::from));
        let remote = Remote { adb: adb.to_path_buf(), serial: serial.to_string(), recorder: format!("agent-recordin[g]-{id}"), path };
        Recording::start(adb, words, dir, file, length, Some(remote))
    }

    fn start(tool: &Path, words: Vec<OsString>, dir: tempfile::TempDir, file: PathBuf, length: Duration, remote: Option<Remote>) -> Result<Recording, String> {
        let said = std::fs::File::create(dir.path().join("said")).map_err(|error| error.to_string())?;
        // The recorder's input stays open and empty: one that stops on a key must not read the end of input as one.
        let recorder = Command::new(tool).args(&words).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(said).spawn().map_err(|error| format!("Cannot start the recording: {error}"))?;
        let mut recording = Recording { recorder, dir, file, started: Instant::now(), length, closing: CLOSING, interrupted: false, remote };
        std::thread::sleep(REFUSAL);
        if !recording.runs() {
            return Err(format!("The recording did not start: {}.", recording.said()));
        }
        Ok(recording)
    }

    fn runs(&mut self) -> bool {
        matches!(self.recorder.try_wait(), Ok(None))
    }

    /// The last thing the recorder said: its reason when it fails.
    fn said(&self) -> String {
        let said = std::fs::read_to_string(self.dir.path().join("said")).unwrap_or_default();
        said.lines().rev().map(|line| line.trim().trim_end_matches('.')).find(|line| !line.is_empty()).unwrap_or("the recorder gave no reason").to_string()
    }

    /// How long the recording has run, up to its length.
    pub(super) fn seconds(&self) -> f32 {
        self.started.elapsed().min(self.length).as_secs_f32()
    }

    /// Tells the recorder to end its file, and says whether it was told now. It is told once: a recorder interrupted
    /// again while it writes the end of the file may leave without it.
    pub(super) fn interrupt(&mut self) -> bool {
        if self.interrupted || !self.runs() {
            return false;
        }
        self.interrupted = true;
        std::thread::sleep(SETTLING.saturating_sub(self.started.elapsed()));
        match &self.remote {
            // The recorder runs on the device. Its interrupt ends the file there, and the local adb leaves after it.
            Some(remote) => {
                let pattern = format!("'{}'", remote.recorder);
                let _ = run(&remote.adb, &args(&["-s", &remote.serial, "shell", "pkill", "-INT", "-f", &pattern]), Duration::from_secs(10));
            }
            // The process has not been waited for, so its id is still its own.
            None => {
                let _ = Command::new("kill").args(["-INT", &self.recorder.id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        }
        true
    }

    /// Ends the recording and returns its file, which is there for as long as this recording is.
    pub(super) fn finish(&mut self) -> Result<&Path, String> {
        self.interrupt();
        let deadline = Instant::now() + self.closing;
        while self.runs() {
            if Instant::now() >= deadline {
                let _ = self.recorder.kill();
                let _ = self.recorder.wait();
                if self.remote.is_none() {
                    return Err("The recorder did not finish its file.".into());
                }
                // The device ends its recorder when the connection goes, and the recorder then ends its file.
                std::thread::sleep(Duration::from_secs(2));
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(remote) = &self.remote {
            let pulled = run(&remote.adb, &[OsStr::new("-s"), OsStr::new(&remote.serial), OsStr::new("pull"), OsStr::new(&remote.path), self.file.as_os_str()], Duration::from_secs(120))?;
            if !pulled.ok {
                return Err(format!("The device gave no recording: {}.", pulled.said()));
            }
        }
        if std::fs::metadata(&self.file).map(|file| file.len()).unwrap_or(0) == 0 {
            return Err(format!("Nothing was recorded: {}.", self.said()));
        }
        Ok(&self.file)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // A recording dropped while it runs is not wanted: its recorder ends at once, file or no file.
        if self.runs() {
            let _ = self.recorder.kill();
        }
        let _ = self.recorder.wait();
        if let Some(remote) = &self.remote {
            let tidy = format!("pkill -KILL -f '{}'; rm -f {}", remote.recorder, remote.path);
            let _ = run(&remote.adb, &args(&["-s", &remote.serial, "shell", &tidy]), Duration::from_secs(10));
        }
    }
}

/// A private folder for one recording and the file the recorder writes in it.
fn place(extension: &str) -> Result<(tempfile::TempDir, PathBuf), String> {
    let dir = tempfile::Builder::new().prefix("agent-recording-").tempdir().map_err(|error| format!("Cannot make room for the recording: {error}"))?;
    let file = dir.path().join(format!("recording-{}.{extension}", ade_core::store::now_ms()));
    Ok((dir, file))
}
