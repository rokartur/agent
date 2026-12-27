//! The programs Add project runs (`git`, `gh`): which executable, what environment on top of the app's, and a run
//! with a deadline that reads both pipes so a chatty child cannot block on a full one.

use std::ffi::OsString;
use std::io::Read;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// An executable found on `PATH`, with variables added to the inherited environment and some taken out of it. Tests
/// point it at fixtures.
#[derive(Clone, Debug, Default)]
pub struct Tool {
    pub program: OsString,
    pub env: Vec<(OsString, OsString)>,
    pub unset: Vec<&'static str>,
}

impl Tool {
    /// `program` from `PATH` with the app's own environment: the user's git config, credential helpers and gh login.
    pub fn system(program: &str) -> Self {
        Tool { program: program.into(), ..Tool::default() }
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.envs(self.env.iter().map(|(key, value)| (key, value)));
        for key in &self.unset {
            command.env_remove(key);
        }
        command
    }
}

#[derive(Debug)]
pub enum RunError {
    /// The executable is not installed (not on `PATH`).
    Missing,
    TimedOut,
    Other(String),
}

/// Runs `command` to its end, or kills it at `timeout`; stdin is closed so nothing waits on a prompt.
pub fn run(mut command: Command, timeout: Duration) -> Result<Output, RunError> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => RunError::Missing,
        _ => RunError::Other(error.to_string()),
    })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = wait(&mut child, timeout);
    let output = |status| Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() };
    match status {
        Ok(Some(status)) => Ok(output(status)),
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(RunError::TimedOut)
        }
        Err(error) => Err(RunError::Other(error.to_string())),
    }
}

/// The child's exit status, or None once `timeout` passed with it still running.
pub fn wait(child: &mut Child, timeout: Duration) -> std::io::Result<Option<std::process::ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

/// The first line of `text` fit to show: no blank lines, nothing that looks like a token, at most 200 characters.
pub fn first_safe_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|line| !line.is_empty() && !looks_secret(line)).map(|line| clamp(line, 200))
}

fn looks_secret(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("token") || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"].iter().any(|prefix| lower.contains(prefix))
}

/// `text` cut to `max` characters, with an ellipsis when cut.
pub fn clamp(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// `git` with only `config` as its configuration, in `home`: no system or user settings, no identity from the
/// environment.
#[cfg(test)]
pub fn fixture_git(home: &std::path::Path, config: &str) -> Tool {
    let global = home.join(".gitconfig-fixture");
    std::fs::write(&global, config).unwrap();
    Tool {
        program: "git".into(),
        env: vec![("GIT_CONFIG_GLOBAL".into(), global.into_os_string()), ("GIT_CONFIG_NOSYSTEM".into(), "1".into()), ("HOME".into(), home.as_os_str().to_owned())],
        unset: vec!["GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "EMAIL", "GIT_DIR", "GIT_WORK_TREE", "GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_says_so() {
        let tool = Tool::system("ade-t3-6517-add-project-no-such-program");
        assert!(matches!(run(tool.command(), Duration::from_secs(5)), Err(RunError::Missing)));
    }

    #[cfg(unix)]
    #[test]
    fn a_run_past_its_deadline_is_killed() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "sleep 30"]);
        let started = Instant::now();
        assert!(matches!(run(command, Duration::from_millis(200)), Err(RunError::TimedOut)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn both_pipes_are_read_and_the_environment_is_added() {
        let tool = Tool { program: "/bin/sh".into(), env: vec![("ADE_T3_6517_PROBE".into(), "yes".into())], unset: Vec::new() };
        let mut command = tool.command();
        command.args(["-c", "printf out; printf \"$ADE_T3_6517_PROBE\" >&2"]);
        let output = run(command, Duration::from_secs(10)).unwrap();
        assert_eq!(output.stdout, b"out");
        assert_eq!(output.stderr, b"yes");
    }

    #[test]
    fn shown_lines_skip_secrets_and_stay_short() {
        assert_eq!(first_safe_line("\n  token: gho_abc\nLogged out of github.com\n").as_deref(), Some("Logged out of github.com"));
        assert_eq!(first_safe_line("\n \n"), None);
        assert_eq!(clamp("abcdef", 4), "abc…");
        assert_eq!(clamp("abc", 4), "abc");
    }
}
