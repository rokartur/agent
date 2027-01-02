//! Installs one CLI's update and checks it: an update that fails leaves the version from before, which starts.
use super::install::{Cli, Install, Machine, Update, numbers, recognise};
use crate::providers::probe::{Ran, version_in};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// An installer stopped halfway leaves half a CLI, so only one that hangs is stopped.
const LIMIT: Duration = Duration::from_secs(60 * 60);
const START: Duration = Duration::from_secs(20);

/// What a CLI says of itself.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub version: String,
    /// `--version` ended without an error.
    pub starts: bool,
}

/// Asking a version must not start the CLI's own update in the background.
fn quiet() -> Vec<(String, String)> {
    [("DISABLE_AUTOUPDATER", "1"), ("MUSE_NO_AUTO_UPDATE", "1"), ("COPILOT_AUTO_UPDATE", "false"), ("OPENCODE_DISABLE_AUTOUPDATE", "1")]
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .to_vec()
}

pub fn state(path: &Path, install: &Install, machine: &Machine) -> State {
    let ran = (machine.run)(path, &["--version"], &quiet(), START).unwrap_or_default();
    let said = format!("{}\n{}", ran.stdout, ran.stderr).split_whitespace().map(|word| word.trim_end_matches('.')).collect::<Vec<_>>().join(" ");
    State { version: install.package.as_deref().and_then(packed).unwrap_or_else(|| version_in(&said)), starts: ran.ok() }
}

/// The version in the folder of an npm package.
fn packed(folder: &Path) -> Option<String> {
    let manifest: Value = serde_json::from_slice(&std::fs::read(folder.join("package.json")).ok()?).ok()?;
    manifest["version"].as_str().map(str::to_string)
}

fn now(cli: &Cli, path: &Path, machine: &Machine) -> State {
    state(path, &recognise(cli, path, machine), machine)
}

/// Updates the CLI at `path` from `before` to `target` and returns the version it has then, or why it has not and what
/// runs now. The computer stays awake meanwhile.
pub fn update(cli: &Cli, path: &Path, install: &Install, before: &State, target: &str, machine: &Machine) -> Result<String, String> {
    let update = install.update.as_ref().ok_or("This CLI is not updated from here.")?;
    let _awake = ade_core::awake::hold().map_err(|error| eprintln!("ade: {error}"));
    let sound = |state: &State| state.starts || !before.starts;
    let failed = match put(update, target, machine) {
        Ok(()) => {
            let after = now(cli, path, machine);
            if numbers(&after.version) >= numbers(target) && sound(&after) {
                return Ok(after.version);
            }
            if after.version == before.version { format!("The installer did not install {target}.") } else { format!("Version {} does not start.", after.version) }
        }
        Err(error) => error,
    };
    let same = |state: &State| state.version == before.version && sound(state);
    let left = now(cli, path, machine);
    let told = if same(&left) {
        format!("Version {} still runs.", before.version)
    } else if update.package.is_some() && numbers(&before.version).is_some() && put(update, &before.version, machine).is_ok() && same(&now(cli, path, machine)) {
        format!("Version {} was put back and runs.", before.version)
    } else if left.starts {
        format!("Version {} runs now.", left.version)
    } else {
        format!("It no longer starts. Install it again with: {}", install.command)
    };
    Err(format!("{failed} {told}"))
}

fn put(update: &Update, version: &str, machine: &Machine) -> Result<(), String> {
    let package = update.package.map(|package| format!("{package}@{version}"));
    let args: Vec<&str> = update.args.iter().chain(&package).map(String::as_str).collect();
    let ran = (machine.run)(&update.program, &args, &update.env, LIMIT)?;
    if ran.ok() {
        return Ok(());
    }
    let name = update.program.file_stem().unwrap_or_default().to_string_lossy();
    Err(format!("{name} could not install {version}: {}", reason(&ran)))
}

/// The line that says why an installer failed, as one sentence without secrets.
fn reason(ran: &Ran) -> String {
    let lines: Vec<&str> = ran.stderr.lines().chain(ran.stdout.lines()).map(str::trim).filter(|line| !line.is_empty()).collect();
    // npm names its code first and says the reason right below.
    let npm = lines.iter().position(|line| line.starts_with("npm error code E") || line.starts_with("npm ERR! code E"));
    let npm = npm.and_then(|at| lines[at + 1..].iter().find(|line| !["errno", "syscall", "path", "dest"].iter().any(|word| line.split(' ').nth(2) == Some(word))));
    let named = lines.iter().rev().find(|line| {
        let line = line.to_lowercase();
        (line.contains("error") || line.contains("fail")) && !line.contains("a complete log of this run")
    });
    let line = npm.or(named).or(lines.last()).copied().unwrap_or("it said nothing");
    let line: String = ade_core::log::redact(line).chars().filter(|c| !c.is_control()).take(300).collect();
    format!("{}.", line.trim_end_matches('.'))
}

/// A program an update would replace that runs now. Windows refuses to replace it, and npm would stop halfway.
#[cfg(windows)]
pub fn in_use(install: &Install) -> Option<PathBuf> {
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION and ERROR_USER_MAPPED_FILE.
    const HELD: [i32; 3] = [32, 33, 1224];
    // Claude Code, Codex and the others replace their own running program themselves.
    if install.source == "own installer" {
        return None;
    }
    // `append` would leave out FILE_WRITE_DATA, the one right Windows refuses on a program that runs.
    let held = |path: &Path| std::fs::OpenOptions::new().write(true).open(path).is_err_and(|error| error.raw_os_error().is_some_and(|code| HELD.contains(&code)));
    let mut folders = vec![install.replaces.clone()];
    while let Some(path) = folders.pop() {
        if path.is_file() {
            if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")) && held(&path) {
                return Some(path);
            }
        } else if let Ok(entries) = std::fs::read_dir(&path) {
            folders.extend(entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink())).map(|entry| entry.path()));
        }
    }
    None
}

#[cfg(not(windows))]
pub fn in_use(_: &Install) -> Option<PathBuf> {
    None
}
