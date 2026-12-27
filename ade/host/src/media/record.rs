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

/// Fake recorders, for the tests here and for those of the commands above.
#[cfg(all(test, unix))]
pub(super) mod fixtures {
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// A recorder that, when it is interrupted, writes `fake-video` to its last argument and marks that it ended, as
    /// the real ones end their file. It waits in `wait`, where a shell runs a trap at once, and marks `ready` when it
    /// listens for the interrupt.
    pub(in crate::media) const RECORDER: &str = "for last; do :; done\nhere=\"$(dirname \"$0\")\"\necho \"$*\" >> \"$here/asked\"\ntrap 'printf fake-video > \"$last\"; : > \"$here/ended\"; exit 0' INT\n: > \"$here/ready\"\nwhile :; do sleep 1 & wait $!; done\n";

    /// An adb with one device, which records until its recorder is interrupted and gives the file when it is pulled.
    pub(in crate::media) const ADB: &str = "here=\"$(dirname \"$0\")\"\necho \"$*\" >> \"$here/asked\"\ncase \"$*\" in\n  'devices -l') printf 'List of devices attached\\nemulator-5554 device model:Pixel_9\\nR58M unauthorized\\n' ;;\n  '-s emulator-5554 exec-out screencap -p') printf '\\211PNG\\r\\n\\032\\n-fixture' ;;\n  *'shell screenrecord'*) echo $$ > \"$here/recorder.pid\"; trap ': > \"$here/ended\"; exit 0' INT; : > \"$here/ready\"; while :; do sleep 1 & wait $!; done ;;\n  *'pkill -INT'*) kill -INT \"$(cat \"$here/recorder.pid\")\" ;;\n  *' pull '*) if [ -e \"$here/ended\" ]; then printf fake-video > \"$5\"; else echo 'adb: error: remote object does not exist' >&2; exit 1; fi ;;\n  *'pkill -KILL'*) ;;\n  *) echo \"unexpected: $*\" >&2; exit 2 ;;\nesac\n";

    /// Waits until the fake recorder in `dir` listens for its interrupt: one sent before its trap is set would end
    /// it without a file. Each recorder says so once.
    pub(in crate::media) fn ready(dir: &Path) {
        let (mark, waited) = (dir.join("ready"), Instant::now());
        while !mark.exists() {
            assert!(waited.elapsed() < Duration::from_secs(30), "the fake recorder did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::remove_file(mark).unwrap();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::fixtures::{ADB, RECORDER, ready};
    use super::*;
    use crate::media::tests::{fake, interrupts_arrive, script};

    const NEEDS_INTERRUPTS: &str = "SIGINT is ignored in this process, so the fake recorders cannot be told to stop: run the tests in the foreground, not with `&` from a script";

    fn alive(recording: &Recording) -> bool {
        Command::new("kill").args(["-0", &recording.recorder.id().to_string()]).stderr(Stdio::null()).status().unwrap().success()
    }

    fn asked(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("asked")).unwrap_or_default().lines().map(str::to_string).collect()
    }

    #[test]
    fn a_window_recording_ends_on_an_interrupt_and_leaves_its_file() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        script(dir.path(), "screencapture", RECORDER);
        let mut recording = Recording::window(&dir.path().join("screencapture"), 41, Duration::from_secs(180)).unwrap();
        ready(dir.path());
        assert!(alive(&recording));
        let file = recording.finish().unwrap().to_path_buf();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fake-video");
        assert!(file.file_name().unwrap().to_string_lossy().starts_with("recording-") && file.extension().unwrap() == "mov", "{}", file.display());
        // Video of the one chosen window, silent, with the recorder's own limit a little past the window's.
        assert_eq!(asked(dir.path()), vec![format!("-v -x -V 185 -l41 {}", file.display())]);
        assert!(recording.seconds() > 0.0 && recording.seconds() <= 180.0);
        // The file goes with the recording.
        drop(recording);
        assert!(!file.exists() && !file.parent().unwrap().exists());
    }

    #[test]
    fn a_simulator_recording_asks_simctl_for_h264() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        script(dir.path(), "xcrun", RECORDER);
        let mut recording = Recording::simulator(&dir.path().join("xcrun"), "0A1B2C3D-0000-4000-8000-000000000001", Duration::from_secs(180)).unwrap();
        ready(dir.path());
        let file = recording.finish().unwrap().to_path_buf();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fake-video");
        assert_eq!(file.extension().unwrap(), "mp4");
        assert_eq!(asked(dir.path()), vec![format!("simctl io 0A1B2C3D-0000-4000-8000-000000000001 recordVideo --codec=h264 --force {}", file.display())]);
    }

    #[test]
    fn an_android_recording_is_made_on_the_device_and_fetched() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        script(dir.path(), "adb", ADB);
        let mut recording = Recording::android(&dir.path().join("adb"), "emulator-5554", "19b2/../c3", Duration::from_secs(600)).unwrap();
        ready(dir.path());
        let file = recording.finish().unwrap().to_path_buf();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fake-video");
        drop(recording);
        assert_eq!(
            asked(dir.path()),
            vec![
                "-s emulator-5554 shell screenrecord --bit-rate 2000000 --time-limit 180 /data/local/tmp/agent-recording-19b2c3.mp4".to_string(),
                "-s emulator-5554 shell pkill -INT -f 'agent-recordin[g]-19b2c3'".to_string(),
                format!("-s emulator-5554 pull /data/local/tmp/agent-recording-19b2c3.mp4 {}", file.display()),
                "-s emulator-5554 shell pkill -KILL -f 'agent-recordin[g]-19b2c3'; rm -f /data/local/tmp/agent-recording-19b2c3.mp4".to_string(),
            ]
        );
    }

    #[test]
    fn a_recorder_that_refuses_gives_its_reason() {
        let (dir, _) = fake();
        script(dir.path(), "screencapture", "echo 'type any character to stop' >&2\necho 'could not create image from window.' >&2\nexit 1\n");
        let refused = Recording::window(&dir.path().join("screencapture"), 41, Duration::from_secs(180)).err().unwrap();
        assert_eq!(refused, "The recording did not start: could not create image from window.");
        script(dir.path(), "xcrun", "exit 3\n");
        let silent = Recording::simulator(&dir.path().join("xcrun"), "A-1", Duration::from_secs(180)).err().unwrap();
        assert_eq!(silent, "The recording did not start: the recorder gave no reason.");
        let absent = Recording::window(&dir.path().join("absent"), 41, Duration::from_secs(180)).err().unwrap();
        assert!(absent.starts_with("Cannot start the recording: "), "{absent}");
    }

    #[test]
    fn a_recorder_that_does_not_end_is_ended_and_its_recording_fails() {
        let (dir, _) = fake();
        script(dir.path(), "screencapture", "trap '' INT\nwhile :; do sleep 1 & wait $!; done\n");
        let mut recording = Recording::window(&dir.path().join("screencapture"), 41, Duration::from_secs(180)).unwrap();
        recording.closing = Duration::from_millis(300);
        assert_eq!(recording.finish().err().unwrap(), "The recorder did not finish its file.");
        assert!(!alive(&recording));
    }

    #[test]
    fn a_recorder_that_leaves_no_file_recorded_nothing() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        script(dir.path(), "screencapture", "trap 'echo \"screen recording is not allowed\" >&2; exit 1' INT\n: > \"$(dirname \"$0\")/ready\"\nwhile :; do sleep 1 & wait $!; done\n");
        let mut recording = Recording::window(&dir.path().join("screencapture"), 41, Duration::from_secs(180)).unwrap();
        ready(dir.path());
        assert_eq!(recording.finish().err().unwrap(), "Nothing was recorded: screen recording is not allowed.");
    }

    #[test]
    fn a_recorder_is_interrupted_once_and_a_dropped_one_is_ended() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        // This recorder counts its interrupts and goes on, as one that is writing the end of its file does.
        script(dir.path(), "screencapture", "here=\"$(dirname \"$0\")\"\ntrap 'echo interrupted >> \"$here/interrupts\"' INT\n: > \"$here/ready\"\nwhile :; do sleep 1 & wait $!; done\n");
        let mut recording = Recording::window(&dir.path().join("screencapture"), 41, Duration::from_secs(180)).unwrap();
        ready(dir.path());
        assert!(recording.interrupt(), "the first interrupt is sent");
        assert!(!recording.interrupt(), "and no second one after it");
        let counted = || std::fs::read_to_string(dir.path().join("interrupts")).unwrap_or_default().lines().count();
        let waited = Instant::now();
        while counted() == 0 {
            assert!(waited.elapsed() < Duration::from_secs(30), "the interrupt arrives");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(counted(), 1);
        assert!(alive(&recording));
        let (pid, folder) = (recording.recorder.id().to_string(), recording.dir.path().to_path_buf());
        drop(recording);
        assert!(!Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().unwrap().success(), "the recorder is gone");
        assert!(!folder.exists());
    }

    #[test]
    fn a_device_that_does_not_give_the_file_fails_the_recording() {
        assert!(interrupts_arrive(), "{NEEDS_INTERRUPTS}");
        let (dir, _) = fake();
        // This device's recorder ends without the mark the pull looks for.
        let forgetful = ADB.replace(": > \"$here/ended\"; exit 0", "exit 0");
        assert_ne!(forgetful, ADB);
        script(dir.path(), "adb", &forgetful);
        let mut recording = Recording::android(&dir.path().join("adb"), "emulator-5554", "a1", Duration::from_secs(180)).unwrap();
        ready(dir.path());
        assert_eq!(recording.finish().err().unwrap(), "The device gave no recording: adb: error: remote object does not exist.");
    }
}
