//! The system programs an update starts: what lists and unpacks a download, `codesign`, which decides its trust on
//! macOS, curl, and what restarts Agent or stops a CLI update. Each comes by its absolute path from the system's own
//! folders, never from a lookup on PATH: a folder earlier on it, Homebrew's or a user's `bin`, could otherwise answer
//! for `codesign` and pass a build nobody signed, or for `zipinfo` and hide a link in an archive (T3-159).
//!
//! macOS and Linux take the first of /usr/bin and /bin that has the program, and only while root owns it, what it
//! links to and every folder above them, and nobody else may write any of them; on macOS that is the sealed system
//! volume. Windows takes System32 of `SystemRoot`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The folders of macOS and Linux a system program comes from, in order; also the whole PATH of a sealed program.
const SYSTEM_PATH: &str = "/usr/bin:/bin";

/// A system program by its absolute path, from `tool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool(PathBuf);

impl Tool {
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The program with Agent's environment: curl reads the user's proxy from it, and a restart hands it on to the
    /// version it starts.
    pub fn command(&self) -> Command {
        Command::new(&self.0)
    }

    /// The program without the user's environment on macOS and Linux: the system PATH alone, for what it starts itself
    /// (tar starts gzip), and the C locale, so no variable such as ZIPINFO, TAR_OPTIONS or GZIP changes what it does
    /// or prints. Windows keeps the environment, which its programs need.
    pub fn sealed(&self) -> Command {
        let mut command = Command::new(&self.0);
        if cfg!(unix) {
            command.env_clear().env("PATH", SYSTEM_PATH).env("LC_ALL", "C");
        }
        command
    }
}

/// The system's `name`, such as `codesign`, or `tar.exe` on Windows: a program this module's callers name, never a
/// name from outside.
pub fn tool(name: &'static str) -> Result<Tool, String> {
    let folders: Vec<PathBuf> =
        if cfg!(windows) { std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32")).into_iter().collect() } else { std::env::split_paths(SYSTEM_PATH).collect() };
    let Some(path) = folders.iter().map(|folder| folder.join(name)).find(|path| path.is_file()) else {
        let places = folders.iter().map(|folder| folder.display().to_string()).collect::<Vec<_>>().join(" or ");
        return Err(format!(
            "Agent found no {name} of the system in {}, so it did not take this step of the update. Agent keeps running this version; install {name} with the system's package manager and try again.",
            if places.is_empty() { "System32 (SystemRoot is not set)".to_string() } else { places }
        ));
    };
    system_owned(&path)?;
    Ok(Tool(path))
}

/// Root owns `path`, what it links to and every folder above either, and nobody else may write any of them: no one
/// but root can have put it there or can swap it.
#[cfg(unix)]
fn system_owned(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let real = ade_core::workspace::canonicalize(path).map_err(|error| format!("Cannot read {}: {error}.", path.display()))?;
    for part in path.ancestors().chain(real.ancestors()) {
        let meta = std::fs::metadata(part).map_err(|error| format!("Cannot read {}: {error}.", part.display()))?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(format!("Agent did not run {}, because others than root may change {}. Agent keeps running this version.", path.display(), part.display()));
        }
    }
    Ok(())
}

/// System32 is the system's: its ACL lets no user change it.
#[cfg(not(unix))]
fn system_owned(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use super::{system_owned, tool};

    /// What an update starts on this system: macOS checks with codesign, Linux unpacks with tar.
    const NAMES: &[&str] = if cfg!(target_os = "macos") { &["codesign", "curl", "ditto", "kill", "open", "plutil", "sh", "sleep", "zipinfo"] } else { &["curl", "kill", "sh", "sleep", "tar"] };

    #[test]
    fn each_program_is_the_systems_by_its_absolute_path() {
        for name in NAMES {
            let found = tool(name).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(["/usr/bin", "/bin"].iter().any(|folder| found.path() == Path::new(folder).join(name)), "{name} at {}", found.path().display());
            // What runs is that path: Command looks a name up on PATH, never a path.
            assert_eq!(found.command().get_program(), found.path().as_os_str());
            assert_eq!(found.sealed().get_program(), found.path().as_os_str());
        }
        let missing = tool("ade-updates-no-such-program").unwrap_err();
        assert!(missing.starts_with("Agent found no ade-updates-no-such-program of the system in /usr/bin or /bin, so it did not take this step"), "{missing}");
    }

    #[test]
    fn a_program_others_than_root_may_change_is_not_run() {
        let dir = std::env::temp_dir().join(format!("ade-updates-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let planted = dir.join("codesign");
        std::fs::write(&planted, "#!/bin/sh\nexit 0\n").unwrap();
        let error = system_owned(&planted).unwrap_err();
        assert!(error.starts_with(&format!("Agent did not run {}, because others than root may change ", planted.display())), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_sealed_program_sees_the_system_path_and_nothing_of_the_users_environment() {
        let output = tool("sh").unwrap().sealed().args(["-c", r#"printf '%s|%s|%s' "$PATH" "$LC_ALL" "${HOME-none}""#]).output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout), "/usr/bin:/bin|C|none");
    }
}
