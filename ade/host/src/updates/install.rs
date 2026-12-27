//! Putting a checked update in place, and the way back. The installed version moves aside to a backup beside it before
//! the new one takes its name, and stays there until the new version proves it starts: its window confirms the launch
//! (`confirm`). A new version that starts `MAX_UNCONFIRMED_LAUNCHES` times without confirming is replaced by the
//! backup on its next start (`on_launch`), so a broken update puts the last working version back by itself. Neither
//! step touches `~/.agents`: sessions, settings and the app's store stay as they are.
//!
//! macOS and Linux rename a running app's folder, so the swap runs in the app and the restart waits for it to exit.
//! Windows cannot rename a folder whose exe or DLLs run, so there a PowerShell step does the swap after the app exits.
//! The restart's programs are the system's by their paths (`tools.rs`): nothing earlier on PATH runs in their place.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use super::stage::Installation;
use super::tools::tool;

pub const RECORD: &str = "update-install.json";
pub const MAX_UNCONFIRMED_LAUNCHES: u32 = 3;

/// What an install left for the next start to settle, in the app's store root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub from: String,
    pub target: String,
    pub app: PathBuf,
    pub backup: PathBuf,
    pub started_at: u64,
    pub launches: u32,
    #[serde(default)]
    pub rolled_back: bool,
}

pub fn backup_path(app: &Path) -> PathBuf {
    let parent = app.parent().unwrap_or(Path::new("/"));
    let suffix = if app.extension().is_some_and(|extension| extension == "app") { ".app" } else { "" };
    parent.join(format!(".Agent-previous{suffix}"))
}

fn failed_path(app: &Path, version: &str) -> PathBuf {
    app.parent().unwrap_or(Path::new("/")).join(format!(".Agent-failed-{version}"))
}

pub fn read_record(root: &Path) -> Option<Record> {
    serde_json::from_str(&std::fs::read_to_string(root.join(RECORD)).ok()?).ok()
}

pub fn write_record(root: &Path, record: &Record) -> Result<(), String> {
    let path = root.join(RECORD);
    let temp = root.join(format!("{RECORD}.{}.tmp", std::process::id()));
    std::fs::create_dir_all(root).map_err(|error| format!("Cannot create {}: {error}.", root.display()))?;
    std::fs::write(&temp, serde_json::to_string_pretty(record).expect("a record serializes")).and_then(|()| std::fs::rename(&temp, &path)).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("Cannot write {}: {error}.", path.display())
    })
}

fn remove_record(root: &Path) {
    let _ = std::fs::remove_file(root.join(RECORD));
}

/// Moves `app` aside to `aside` and `incoming` into its place; on a failure puts `app` back as it was.
pub fn swap(app: &Path, incoming: &Path, aside: &Path) -> Result<(), String> {
    if !incoming.is_dir() {
        return Err(format!("Cannot put the update in place: {} is gone. The installed version stays.", incoming.display()));
    }
    if aside.exists() {
        std::fs::remove_dir_all(aside).map_err(|error| format!("Cannot clear {}: {error}. The installed version stays.", aside.display()))?;
    }
    std::fs::rename(app, aside).map_err(|error| format!("Cannot move {} aside: {error}. The installed version stays.", app.display()))?;
    if let Err(error) = std::fs::rename(incoming, app) {
        return Err(match std::fs::rename(aside, app) {
            Ok(()) => format!("Cannot put the update in place: {error}. The installed version stays."),
            Err(back) => format!("Cannot put the update in place: {error}; putting the installed version back failed too ({back}). It is at {}.", aside.display()),
        });
    }
    Ok(())
}

/// What `on_launch` found, for the update state and for `main`.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    /// No update to settle.
    Normal,
    /// This is the first starts of the update from `from`; `confirm` settles it.
    Updated { from: String },
    /// The update to `target` did not take: this is still the version it started from.
    NotApplied { target: String },
    /// `target` failed to start, so this version was put back.
    RolledBack { target: String },
    /// The backup goes back in place of this failing version: `main` starts it and exits. On Windows the swap of
    /// `pending` (the backup, then where this version moves) happens after the exit.
    Restart { app: PathBuf, pending: Option<(PathBuf, PathBuf)> },
}

/// Settles an install at start, before the window opens. Counts the starts of a new version and puts the backup back
/// when it started too often without confirming. A record of another installation, or one that does not read, is dropped.
pub fn on_launch(root: &Path, current: &str, installation: Option<&Installation>) -> Launch {
    let Some(mut record) = read_record(root) else {
        remove_record(root);
        return Launch::Normal;
    };
    let ours = installation.is_some_and(|installation| installation.app == record.app);
    if !ours {
        remove_record(root);
        return Launch::Normal;
    }
    if record.target == current && !record.rolled_back {
        record.launches += 1;
        if record.launches > MAX_UNCONFIRMED_LAUNCHES && record.backup.is_dir() {
            let failed = failed_path(&record.app, &record.target);
            if let Ok(pending) = restore(&record.app, &record.backup, &failed) {
                record.rolled_back = true;
                let _ = write_record(root, &record);
                return Launch::Restart { app: record.app, pending };
            }
        }
        let _ = write_record(root, &record);
        return Launch::Updated { from: record.from };
    }
    if record.from == current {
        remove_record(root);
        if record.rolled_back {
            let _ = std::fs::remove_dir_all(failed_path(&record.app, &record.target));
            return Launch::RolledBack { target: record.target };
        }
        // The swap did not happen or was undone: what sits at the backup path is no version to go back to.
        let _ = std::fs::remove_dir_all(&record.backup);
        return Launch::NotApplied { target: record.target };
    }
    remove_record(root);
    Launch::Normal
}

/// Swaps back on macOS and Linux; on Windows returns the swap for the restart step to do after this process exits.
fn restore(app: &Path, backup: &Path, failed: &Path) -> Result<Option<(PathBuf, PathBuf)>, String> {
    if cfg!(windows) { Ok(Some((backup.to_path_buf(), failed.to_path_buf()))) } else { swap(app, backup, failed).map(|()| None) }
}

/// The new version's window is up: the update took. Drops the backup and the record; returns the version it came from.
pub fn confirm(root: &Path, current: &str) -> Option<String> {
    let record = read_record(root)?;
    if record.target != current || record.rolled_back {
        return None;
    }
    let _ = std::fs::remove_dir_all(&record.backup);
    remove_record(root);
    Some(record.from)
}

/// Starts `app` once process `pid` has exited, doing the swap of `incoming` into `app` first on Windows. The caller exits next.
pub fn restart_after_exit(pid: u32, app: &Path, exe: &Path, pending_swap: Option<(&Path, &Path)>) -> Result<(), String> {
    let mut command = relaunch_command(pid, app, exe, pending_swap)?;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.spawn().map(drop).map_err(|error| format!("Cannot schedule the restart: {error}."))
}

/// The shell waits with its own `kill` and the system's `sleep`, then `open -n` starts a new instance through Launch
/// Services, as the Dock does. Both programs come in as arguments, by path.
#[cfg(target_os = "macos")]
fn relaunch_command(pid: u32, app: &Path, _exe: &Path, _pending_swap: Option<(&Path, &Path)>) -> Result<Command, String> {
    let mut command = tool("sh")?.command();
    command.args(["-c", r#"while kill -0 "$0" 2>/dev/null; do "$1" 0.2; done; exec "$2" -n "$3""#]).arg(pid.to_string()).arg(tool("sleep")?.path()).arg(tool("open")?.path()).arg(app);
    Ok(command)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn relaunch_command(pid: u32, app: &Path, exe: &Path, _pending_swap: Option<(&Path, &Path)>) -> Result<Command, String> {
    let mut command = tool("sh")?.command();
    command.args(["-c", r#"while kill -0 "$0" 2>/dev/null; do "$1" 0.2; done; exec "$2""#]).arg(pid.to_string()).arg(tool("sleep")?.path()).arg(app.join(exe));
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    Ok(command)
}

/// The paths travel in the environment, never in the script text, so no path can change what PowerShell runs.
#[cfg(windows)]
fn relaunch_command(pid: u32, app: &Path, exe: &Path, pending_swap: Option<(&Path, &Path)>) -> Result<Command, String> {
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
try { Wait-Process -Id ([int]$env:ADE_UPDATE_PID) -Timeout 120 } catch {}
$app = $env:ADE_UPDATE_APP
if ($env:ADE_UPDATE_INCOMING) {
  $incoming = $env:ADE_UPDATE_INCOMING; $aside = $env:ADE_UPDATE_ASIDE
  if (Test-Path -LiteralPath $aside) { Remove-Item -LiteralPath $aside -Recurse -Force }
  $moved = $false
  for ($try = 0; $try -lt 40 -and -not $moved; $try++) {
    try { Move-Item -LiteralPath $app -Destination $aside; $moved = $true } catch { Start-Sleep -Milliseconds 500 }
  }
  if ($moved) {
    try { Move-Item -LiteralPath $incoming -Destination $app } catch { Move-Item -LiteralPath $aside -Destination $app }
  }
}
Start-Process -FilePath (Join-Path $app $env:ADE_UPDATE_EXE)
"#;
    let mut command = tool(r"WindowsPowerShell\v1.0\powershell.exe")?.command();
    command.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", SCRIPT]);
    command.env("ADE_UPDATE_PID", pid.to_string()).env("ADE_UPDATE_APP", app).env("ADE_UPDATE_EXE", exe);
    if let Some((incoming, aside)) = pending_swap {
        command.env("ADE_UPDATE_INCOMING", incoming).env("ADE_UPDATE_ASIDE", aside);
    }
    // Not DETACHED_PROCESS: without a console Windows PowerShell exits with 0 and runs nothing.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    Ok(command)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as u64).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Launch, MAX_UNCONFIRMED_LAUNCHES, RECORD, Record, backup_path, confirm, on_launch, read_record, swap, write_record};
    use crate::updates::stage::Installation;

    struct Fixture {
        root: PathBuf,
        store: PathBuf,
        installation: Installation,
    }

    fn version_of(app: &Path) -> String {
        std::fs::read_to_string(app.join("VERSION")).unwrap()
    }

    fn fixture(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("ade-updates-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("Applications/Agent.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("VERSION"), "0.1.149").unwrap();
        let store = root.join("home/.agents/app");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("sessions.json"), "user data").unwrap();
        Fixture { root, store, installation: Installation { app, exe: PathBuf::from("Contents/MacOS/ade-tauri") } }
    }

    fn staged(fixture: &Fixture, version: &str) -> PathBuf {
        let staged = fixture.root.join(format!("Applications/.Agent-update-{version}/Agent.app"));
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("VERSION"), version).unwrap();
        staged
    }

    fn install(fixture: &Fixture, version: &str) {
        let app = &fixture.installation.app;
        let backup = backup_path(app);
        swap(app, &staged(fixture, version), &backup).unwrap();
        write_record(&fixture.store, &Record { from: "0.1.149".into(), target: version.into(), app: app.clone(), backup, started_at: 1, launches: 0, rolled_back: false }).unwrap();
    }

    #[test]
    fn a_swap_keeps_the_old_version_aside_and_a_failed_swap_changes_nothing() {
        let fixture = fixture("swap");
        let app = &fixture.installation.app;
        let missing = fixture.root.join("Applications/.Agent-update-x/Agent.app");
        assert!(swap(app, &missing, &backup_path(app)).unwrap_err().ends_with("is gone. The installed version stays."));
        assert_eq!(version_of(app), "0.1.149");
        install(&fixture, "0.1.150");
        assert_eq!(version_of(app), "0.1.150");
        assert_eq!(version_of(&backup_path(app)), "0.1.149");
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_confirmed_update_drops_the_backup_and_keeps_user_data() {
        let fixture = fixture("confirm");
        install(&fixture, "0.1.150");
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Updated { from: "0.1.149".into() });
        assert_eq!(confirm(&fixture.store, "0.1.150"), Some("0.1.149".into()));
        assert!(!backup_path(&fixture.installation.app).exists());
        assert!(!fixture.store.join(RECORD).exists());
        assert_eq!(std::fs::read_to_string(fixture.store.join("sessions.json")).unwrap(), "user data");
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Normal);
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_update_that_never_confirms_is_rolled_back_with_the_data_intact() {
        let fixture = fixture("rollback");
        install(&fixture, "0.1.150");
        for launch in 1..=MAX_UNCONFIRMED_LAUNCHES {
            assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Updated { from: "0.1.149".into() });
            assert_eq!(read_record(&fixture.store).unwrap().launches, launch);
        }
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Restart { app: fixture.installation.app.clone(), pending: None });
        assert_eq!(version_of(&fixture.installation.app), "0.1.149");
        // The restored version starts, says what happened and clears the failed copy.
        assert_eq!(on_launch(&fixture.store, "0.1.149", Some(&fixture.installation)), Launch::RolledBack { target: "0.1.150".into() });
        assert!(!fixture.root.join("Applications/.Agent-failed-0.1.150").exists());
        assert_eq!(std::fs::read_to_string(fixture.store.join("sessions.json")).unwrap(), "user data");
        assert_eq!(on_launch(&fixture.store, "0.1.149", Some(&fixture.installation)), Launch::Normal);
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    /// Windows cannot move the folder of the running exe, so the start hands the swap to the restart step.
    #[cfg(windows)]
    #[test]
    fn an_update_that_never_confirms_hands_the_way_back_to_the_restart_on_windows() {
        let fixture = fixture("rollback-windows");
        install(&fixture, "0.1.150");
        for launch in 1..=MAX_UNCONFIRMED_LAUNCHES {
            assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Updated { from: "0.1.149".into() });
            assert_eq!(read_record(&fixture.store).unwrap().launches, launch);
        }
        let app = fixture.installation.app.clone();
        let pending = Some((backup_path(&app), app.parent().unwrap().join(".Agent-failed-0.1.150")));
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Restart { app: app.clone(), pending });
        assert_eq!(version_of(&app), "0.1.150", "the swap waits for the exit");
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn an_install_that_did_not_take_is_reported_once() {
        let fixture = fixture("not-applied");
        let app = fixture.installation.app.clone();
        write_record(&fixture.store, &Record { from: "0.1.149".into(), target: "0.1.150".into(), app: app.clone(), backup: backup_path(&app), started_at: 1, launches: 0, rolled_back: false })
            .unwrap();
        assert_eq!(on_launch(&fixture.store, "0.1.149", Some(&fixture.installation)), Launch::NotApplied { target: "0.1.150".into() });
        assert_eq!(on_launch(&fixture.store, "0.1.149", Some(&fixture.installation)), Launch::Normal);
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }

    #[test]
    fn a_record_of_another_installation_or_a_broken_one_is_dropped() {
        let fixture = fixture("other");
        install(&fixture, "0.1.150");
        let elsewhere = Installation { app: fixture.root.join("Elsewhere/Agent.app"), exe: fixture.installation.exe.clone() };
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&elsewhere)), Launch::Normal);
        assert!(!fixture.store.join(RECORD).exists());
        std::fs::write(fixture.store.join(RECORD), "{ half").unwrap();
        assert_eq!(on_launch(&fixture.store, "0.1.150", Some(&fixture.installation)), Launch::Normal);
        assert!(!fixture.store.join(RECORD).exists());
        std::fs::remove_dir_all(&fixture.root).unwrap();
    }
}
