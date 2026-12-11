//! The log file every `eprintln!` of the window lands in, and the prompt that points an agent at it.

use std::path::{Path, PathBuf};

/// A log past this many bytes at start moves to `ade.log.1`, replacing the one there.
const ROTATE_AT: u64 = 1 << 20;

pub fn log_path(root: &Path) -> PathBuf {
    root.join("ade.log")
}

/// The prompt of a triage session: the agent reads the end of the log and explains what went wrong.
pub fn triage_prompt(log: &Path) -> String {
    format!(
        "ADE, the Agent desktop app ({} on {} {}), has a problem. Its log is {}; the lines before a restart are in {}.1. Read the end of the log, find the errors and what led to them, and tell me the likely cause and how to fix or work around it. Do not change any file.",
        crate::update::CURRENT,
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

/// From here on, what the process writes to stderr also goes to `log`, each line after the local time. The terminal
/// that started the window still sees it. Children inherit the pipe, so an agent's stderr lands there too.
#[cfg(unix)]
pub fn capture(log: &Path) -> Result<(), String> {
    use std::io::{BufRead as _, Write as _};
    use std::os::fd::FromRawFd as _;

    if std::fs::metadata(log).is_ok_and(|meta| meta.len() > ROTATE_AT) {
        let _ = std::fs::rename(log, log.with_extension("log.1"));
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|error| format!("Cannot open {}: {error}", log.display()))?;
    let mut fds = [0; 2];
    // Safe: plain fd calls; each fd is owned by exactly one File below.
    let (terminal, reader) = unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return Err(format!("Cannot make a pipe for the log: {}", std::io::Error::last_os_error()));
        }
        let terminal = libc::dup(2);
        libc::dup2(fds[1], 2);
        libc::close(fds[1]);
        (std::fs::File::from_raw_fd(terminal), std::fs::File::from_raw_fd(fds[0]))
    };
    // With panic = "abort" a panic's message in the pipe dies with the reader thread, so the hook writes it itself.
    let (panic_terminal, panic_file) = (terminal.try_clone().map_err(|error| error.to_string())?, file.try_clone().map_err(|error| error.to_string())?);
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let text = format!("thread '{thread}' {info}\n{}", std::backtrace::Backtrace::capture());
        let _ = writeln!(&panic_terminal, "{text}");
        let _ = writeln!(&panic_file, "{} {text}", now());
    }));
    let mut terminal = terminal;
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(reader).lines().map_while(Result::ok) {
            let _ = writeln!(terminal, "{line}");
            let _ = writeln!(file, "{} {line}", now());
        }
    });
    Ok(())
}

#[cfg(not(unix))]
pub fn capture(_: &Path) -> Result<(), String> {
    Ok(())
}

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

#[cfg(test)]
mod tests {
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
