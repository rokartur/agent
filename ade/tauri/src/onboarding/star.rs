//! The star prompt (WIN-40) on Agent's own repository, through the GitHub CLI's sign-in as T3 Code goes through its
//! server's: whether that account starred it already, asked once before the prompt shows, and the star itself on the
//! user's click. When `gh` cannot star, the repository's page opens instead. No other repository is ever named.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::process;

/// The only repository the prompt names.
pub const REPOSITORY: &str = "rokartur/agent";
pub const PAGE: &str = "https://github.com/rokartur/agent";
const TIMEOUT: Duration = Duration::from_secs(20);

/// Whether the GitHub CLI's account starred the repository: None when `gh` is missing, signed out or cannot tell,
/// and the prompt then does not ask, as T3 Code does not when its check fails.
pub fn starred(gh: &str) -> Option<bool> {
    let mut command = Command::new(gh);
    command.args(["api", &format!("/user/starred/{REPOSITORY}"), "--silent"]).env("GH_PROMPT_DISABLED", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = process::spawn(&mut command).ok()?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(stderr) = stderr {
            let _ = stderr.take(4096).read_to_string(&mut text);
        }
        text
    });
    let Some(status) = process::wait_for(&mut child, TIMEOUT) else {
        process::stop(&mut child);
        return None;
    };
    let said = reader.join().unwrap_or_default();
    // GitHub answers 204 for a starred repository and 404 for one that is not.
    if status.success() {
        Some(true)
    } else if said.contains("(HTTP 404)") {
        Some(false)
    } else {
        None
    }
}

/// Stars the repository with `gh`; false when `gh` is missing, signed out or fails. Its output is not read.
pub fn star(gh: &str) -> bool {
    let mut command = Command::new(gh);
    command.args(["api", "--method", "PUT", &format!("/user/starred/{REPOSITORY}"), "--silent"]).env("GH_PROMPT_DISABLED", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = process::spawn(&mut command) else { return false };
    match process::wait_for(&mut child, TIMEOUT) {
        Some(status) => status.success(),
        None => {
            process::stop(&mut child);
            false
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::scan::tests::Scratch;
    use super::*;

    #[test]
    fn the_star_goes_to_agents_repository_only() {
        let scratch = Scratch::new("star");
        let log = scratch.0.join("args");
        let gh = scratch.write("gh", &format!("#!/bin/sh\nprintf '%s ' \"$@\" > '{}'\n", log.display()));
        Command::new("chmod").args(["755", &gh.to_string_lossy()]).status().unwrap();
        assert!(star(&gh.to_string_lossy()));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "api --method PUT /user/starred/rokartur/agent --silent ");
        let refusing = scratch.write("gh-out", "#!/bin/sh\nexit 4\n");
        Command::new("chmod").args(["755", &refusing.to_string_lossy()]).status().unwrap();
        assert!(!star(&refusing.to_string_lossy()));
        assert!(!star(&scratch.0.join("missing").to_string_lossy()));
    }

    #[test]
    fn the_check_tells_starred_from_not_starred_from_unknown() {
        let scratch = Scratch::new("starred");
        let script = |name: &str, body: &str| {
            let path = scratch.write(name, &format!("#!/bin/sh\n{body}"));
            Command::new("chmod").args(["755", &path.to_string_lossy()]).status().unwrap();
            path.to_string_lossy().into_owned()
        };
        let log = scratch.0.join("args");
        let yes = script("gh-yes", &format!("printf '%s ' \"$@\" > '{}'\n", log.display()));
        assert_eq!(starred(&yes), Some(true));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "api /user/starred/rokartur/agent --silent ");
        assert_eq!(starred(&script("gh-no", "echo 'gh: Not Found (HTTP 404)' >&2; exit 1\n")), Some(false));
        assert_eq!(starred(&script("gh-out", "echo 'To get started with GitHub CLI, please run:  gh auth login' >&2; exit 4\n")), None);
        assert_eq!(starred(&scratch.0.join("missing").to_string_lossy()), None);
    }
}
