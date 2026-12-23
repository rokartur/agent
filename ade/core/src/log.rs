//! The log file every `eprintln!` of the app lands in.

use std::path::{Path, PathBuf};

mod redact;
pub use redact::redact;
pub(crate) use redact::{Lines, credential_hint};

/// A log past this many bytes at start moves to `ade.log.1`, replacing the one there.
const ROTATE_AT: u64 = 1 << 20;

pub fn log_path(root: &Path) -> PathBuf {
    root.join("ade.log")
}

/// The terminal that launched the window and the log receive the same redacted
/// diagnostics. Children inherit the pipe, so this also covers agent stderr.
pub fn capture(log: &Path) -> Result<(), String> {
    use std::io::{BufRead as _, Write as _};

    if std::fs::metadata(log).is_ok_and(|meta| meta.len() > ROTATE_AT) {
        let _ = std::fs::rename(log, log.with_extension("log.1"));
    }
    // Finish cleaning any previous logs before opening the append handle. A
    // panic or a triage request can arrive as soon as the hook is installed.
    for path in [log, &log.with_extension("log.1")] {
        scrub(path)?;
    }
    let mut file = open(log).map_err(|error| format!("Cannot open {}: {error}", log.display()))?;
    let (terminal, reader) = redirect_stderr().map_err(|error| format!("Cannot make a pipe for the log: {error}"))?;
    let last_terminal = terminal.as_ref().map(std::fs::File::try_clone).transpose().map_err(|error| error.to_string())?;
    let _ = LAST.set((last_terminal, file.try_clone().map_err(|error| error.to_string())?));
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        last_words(&format!("thread '{thread}' {info}\n{}", std::backtrace::Backtrace::capture()));
    }));
    std::thread::spawn(move || {
        let mut lines = redact::Lines::default();
        // A non-UTF-8 diagnostic from a child must not stop all later logging.
        for bytes in std::io::BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            let raw = String::from_utf8_lossy(&bytes);
            let Some(line) = lines.line(raw.trim_end_matches('\r')) else { continue };
            if let Some(mut terminal) = terminal.as_ref() {
                let _ = writeln!(terminal, "{line}");
            }
            let _ = writeln!(file, "{} {line}", now());
        }
    });
    Ok(())
}

/// The terminal and the log, past the pipe.
static LAST: std::sync::OnceLock<(Option<std::fs::File>, std::fs::File)> = std::sync::OnceLock::new();

/// Writes what the process says right before it ends. In the pipe it would die with the reader thread, as a panic's
/// message does with panic = "abort".
pub fn last_words(text: &str) {
    use std::io::Write as _;

    let text = redact(text);
    let Some((terminal, file)) = LAST.get() else {
        eprintln!("{text}");
        return;
    };
    if let Some(mut terminal) = terminal.as_ref() {
        let _ = writeln!(terminal, "{text}");
    }
    let _ = writeln!(&*file, "{} {text}", now());
}

/// The log open for appending, readable by its owner only.
fn open(log: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        let file = options.mode(0o600).open(log)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.open(log)
}

/// The triage agent reads these files directly, including logs from older builds.
/// Replace the whole file atomically, retaining its original on a failed write.
fn scrub(log: &Path) -> Result<(), String> {
    let bytes = match std::fs::read(log) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Cannot read {} for redaction: {error}", log.display())),
    };
    let text = String::from_utf8_lossy(&bytes);
    let clean = redact(&text);
    if clean.as_bytes() != bytes {
        crate::store::write_private_bytes(log, clean.as_bytes())?;
    }
    Ok(())
}

/// Points stderr at a new pipe; returns the stderr it had and the pipe's read end.
#[cfg(unix)]
fn redirect_stderr() -> std::io::Result<(Option<std::fs::File>, std::fs::File)> {
    use std::os::fd::FromRawFd as _;
    let mut fds = [0; 2];
    // Safe: plain fd calls; each fd is owned by exactly one File below.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let terminal = libc::dup(2);
        libc::dup2(fds[1], 2);
        libc::close(fds[1]);
        Ok((Some(std::fs::File::from_raw_fd(terminal)), std::fs::File::from_raw_fd(fds[0])))
    }
}

#[cfg(windows)]
use crate::windows::redirect_stderr;

#[cfg(unix)]
fn now() -> String {
    // Safe: localtime_r writes only the struct it is given.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

#[cfg(windows)]
fn now() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("the clock is past 1970").as_secs();
    let (tm, _) = crate::windows::local(seconds);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.wYear, tm.wMonth, tm.wDay, tm.wHour, tm.wMinute, tm.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs in a child test process: `capture` takes over the process's stderr.
    #[test]
    fn stderr_lands_in_the_log() {
        if let Some(log) = std::env::var_os("ADE_TEST_STDERR_LOG") {
            use std::io::Write as _;
            capture(Path::new(&log)).unwrap();
            eprintln!("from the window");
            eprintln!("npm said npm_FAKEfakeFAKEfakeFAKEfake0123456789");
            eprintln!("-----BEGIN PRIVATE KEY-----\nZmFrZWZha2U=\n-----END PRIVATE KEY-----");
            let _ = std::panic::catch_unwind(|| panic!("panic with TEST_TOKEN=synthetic-panic-value"));
            #[cfg(windows)]
            std::process::Command::new("cmd").args(["/c", "echo from a child TEST_TOKEN=synthetic-child-value 1>&2"]).status().unwrap();
            #[cfg(unix)]
            std::process::Command::new("sh").args(["-c", "echo from a child TEST_TOKEN=synthetic-child-value 1>&2"]).status().unwrap();
            std::io::stderr().write_all(b"non UTF-8 bytes \xff\n").unwrap();
            eprintln!("stream continues TEST_TOKEN=synthetic-late-value");
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < limit {
                if std::fs::read_to_string(&log).is_ok_and(|text| text.contains("stream continues TEST_TOKEN=[secret]")) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            return;
        }
        let log = std::env::temp_dir().join(format!("ade-499-stderr-{}.log", std::process::id()));
        std::fs::write(&log, "old line\nGITHUB_TOKEN=fake-value-1\n").unwrap();
        let exe = std::env::current_exe().unwrap();
        let output = std::process::Command::new(exe).args(["log::tests::stderr_lands_in_the_log", "--exact", "--nocapture"]).env("ADE_TEST_STDERR_LOG", &log).output().unwrap();
        assert!(output.status.success());
        let text = std::fs::read_to_string(&log).unwrap();
        let terminal = String::from_utf8_lossy(&output.stderr);
        for content in [terminal.as_ref(), text.as_str()] {
            assert!(content.contains("from the window"));
            assert!(content.contains("from a child TEST_TOKEN=[secret]"));
            assert!(content.contains("panic with TEST_TOKEN=[secret]"));
            assert!(content.contains("stream continues TEST_TOKEN=[secret]"));
            assert!(content.contains("npm said [secret]"));
            assert!(!content.contains("synthetic-") && !content.contains("FAKEfake") && !content.contains("ZmFrZ"));
        }
        assert!(text.contains("old line") && text.contains("GITHUB_TOKEN=[secret]") && !text.contains("fake-value"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_file(&log);
    }
}

/// The prompt of a triage session: the agent reads the end of the log and explains what went wrong.
pub fn triage_prompt(log: &Path) -> String {
    format!(
        "The Agent desktop app ({} on {} {}), has a problem. Its log is {}; the lines before a restart are in {}.1. Read the end of the log, find the errors and what led to them, and tell me the likely cause and how to fix or work around it. Do not change any file.",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        log.display(),
        log.display(),
    )
}

/// The last `count` lines of the log without secrets, empty when there is none.
pub fn tail(log: &Path, count: usize) -> String {
    // A tail can start in the middle of a private key. Redact before slicing.
    let bytes = std::fs::read(log).unwrap_or_default();
    let text = redact(&String::from_utf8_lossy(&bytes));
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

#[cfg(test)]
mod triage_tests {
    use super::*;

    #[test]
    fn the_triage_prompt_names_the_log_and_the_tail_keeps_the_last_lines() {
        let dir = std::env::temp_dir().join(format!("ade-m15-diagnostics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = log_path(&dir);
        assert!(triage_prompt(&log).contains(&log.display().to_string()));
        assert_eq!(tail(&log, 2), "");
        std::fs::write(&log, "one\ntwo\nthree\n").unwrap();
        assert_eq!(tail(&log, 2), "two\nthree");
        std::fs::write(&log, "one\nGITHUB_TOKEN=fake-value-1\nthree ghp_FAKEfakeFAKEfakeFAKE0123456789abcd\n").unwrap();
        assert_eq!(tail(&log, 2), "GITHUB_TOKEN=[secret]\nthree [secret]");
        std::fs::write(&log, b"old \xff\n-----BEGIN PRIVATE KEY-----\nsynthetic-private-data\n-----END PRIVATE KEY-----\nrecovered\n").unwrap();
        let end = tail(&log, 3);
        assert!(end.ends_with("[secret]\nrecovered"));
        assert!(!end.contains("synthetic-private-data"));
        let rotated = log.with_extension("log.1");
        std::fs::copy(&log, &rotated).unwrap();
        scrub(&rotated).unwrap();
        let old = std::fs::read_to_string(rotated).unwrap();
        assert!(old.contains("[secret]") && old.contains("recovered"));
        assert!(!old.contains("synthetic-private-data"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
