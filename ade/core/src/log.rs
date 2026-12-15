//! The log file every `eprintln!` of the app lands in.

use std::path::{Path, PathBuf};

/// A log past this many bytes at start moves to `ade.log.1`, replacing the one there.
const ROTATE_AT: u64 = 1 << 20;

pub fn log_path(root: &Path) -> PathBuf {
    root.join("ade.log")
}

/// From here on, what the process writes to stderr also goes to `log`, each line after the local time. The terminal
/// that started the window still sees it. Children inherit the pipe, so an agent's stderr lands there too.
pub fn capture(log: &Path) -> Result<(), String> {
    use std::io::{BufRead as _, Write as _};

    if std::fs::metadata(log).is_ok_and(|meta| meta.len() > ROTATE_AT) {
        let _ = std::fs::rename(log, log.with_extension("log.1"));
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|error| format!("Cannot open {}: {error}", log.display()))?;
    let (terminal, reader) = redirect_stderr().map_err(|error| format!("Cannot make a pipe for the log: {error}"))?;
    // With panic = "abort" a panic's message in the pipe dies with the reader thread, so the hook writes it itself.
    let panic_terminal = terminal.as_ref().map(std::fs::File::try_clone).transpose().map_err(|error| error.to_string())?;
    let panic_file = file.try_clone().map_err(|error| error.to_string())?;
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let text = format!("thread '{thread}' {info}\n{}", std::backtrace::Backtrace::capture());
        if let Some(terminal) = &panic_terminal {
            let _ = writeln!(&*terminal, "{text}");
        }
        let _ = writeln!(&panic_file, "{} {text}", now());
    }));
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(reader).lines().map_while(Result::ok) {
            if let Some(mut terminal) = terminal.as_ref() {
                let _ = writeln!(terminal, "{line}");
            }
            let _ = writeln!(file, "{} {line}", now());
        }
    });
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
            capture(Path::new(&log)).unwrap();
            eprintln!("from the window");
            #[cfg(windows)]
            std::process::Command::new("cmd").args(["/c", "echo from a child 1>&2"]).status().unwrap();
            #[cfg(unix)]
            std::process::Command::new("sh").args(["-c", "echo from a child 1>&2"]).status().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            return;
        }
        let log = std::env::temp_dir().join(format!("ade-499-stderr-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        let exe = std::env::current_exe().unwrap();
        let status = std::process::Command::new(exe).args(["log::tests::stderr_lands_in_the_log", "--exact", "--nocapture"]).env("ADE_TEST_STDERR_LOG", &log).status().unwrap();
        assert!(status.success());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("from the window") && text.contains("from a child"), "{text}");
        let _ = std::fs::remove_file(&log);
    }
}

/// The prompt of a triage session: the agent reads the end of the log and explains what went wrong.
pub fn triage_prompt(log: &Path) -> String {
    format!(
        "ADE, the Agent desktop app ({} on {} {}), has a problem. Its log is {}; the lines before a restart are in {}.1. Read the end of the log, find the errors and what led to them, and tell me the likely cause and how to fix or work around it. Do not change any file.",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        log.display(),
        log.display(),
    )
}

/// The last `count` lines of the log, empty when there is none.
pub fn tail(log: &Path, count: usize) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
