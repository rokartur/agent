//! ADE's own agent: the program `ade-agent` that comes with the app (ade/agent), made of the engine the `agent` CLI has.
//! The command line of its sessions says `agent`, as it always did in saved sessions and settings. An `agent` on `PATH`
//! is the CLI, a program of its own: only a build without `ade-agent` beside it runs that one.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// What the command lines of ADE's own agent start with.
pub const NAME: &str = "agent";
const FILE: &str = if cfg!(windows) { "ade-agent.exe" } else { "ade-agent" };

static PROGRAM: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The program of ADE's own agent.
pub fn program() -> Option<&'static Path> {
    PROGRAM.get_or_init(beside).as_deref()
}

/// What to run for `program`: ADE's own agent for its name, and anything else as it is.
pub fn resolved(program: &str) -> String {
    let own = if program == NAME { self::program() } else { None };
    own.map_or_else(|| program.to_string(), |own| own.to_string_lossy().into_owned())
}

/// Beside the running app. The end to end tests put agents of their own on `PATH` and turn this one off.
fn beside() -> Option<PathBuf> {
    if cfg!(debug_assertions) && std::env::var_os("ADE_BUILT_IN_AGENT").is_some_and(|value| value == "off") {
        return None;
    }
    let file = std::env::current_exe().ok()?.with_file_name(FILE);
    file.is_file().then_some(file)
}

/// Runs the agent from a copy under `root` from here on. Sessions go on after the window closes and the listener starts at
/// login, but the app's folder is moved by an update, and on Windows it could not be while a program in it runs.
pub fn install(root: &Path) {
    // A build of cargo's runs what cargo last built.
    if cfg!(debug_assertions) {
        return;
    }
    let Some(source) = beside() else { return };
    let kept = copy(&source, &root.join("engine")).unwrap_or_else(|error| {
        eprintln!("ade: the agent runs from the app's folder: {error}");
        source
    });
    let _ = PROGRAM.set(Some(kept));
}

/// The copy of `source` in `dir`, made anew when `source` is another build.
fn copy(source: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let (target, mark) = (dir.join(FILE), dir.join("build"));
    let about = source.metadata()?;
    let changed = about.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let build = format!("{} {} {changed}", env!("CARGO_PKG_VERSION"), about.len());
    if target.is_file() && std::fs::read_to_string(&mark).is_ok_and(|kept| kept == build) {
        return Ok(target);
    }
    std::fs::create_dir_all(dir)?;
    // Copies that ran when an update replaced them, and one that was not finished.
    for old in std::fs::read_dir(dir)?.flatten().filter(|old| old.file_name().to_string_lossy().starts_with('.')) {
        let _ = std::fs::remove_file(old.path());
    }
    let pid = std::process::id();
    let staged = dir.join(format!(".new-{pid}-{FILE}"));
    std::fs::copy(source, &staged)?;
    // Windows renames a program that runs but does not replace it.
    if cfg!(windows) && target.exists() {
        std::fs::rename(&target, dir.join(format!(".old-{pid}-{FILE}")))?;
    }
    std::fs::rename(&staged, &target)?;
    std::fs::write(&mark, build)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_made_once_for_each_build() {
        let dir = tempfile::tempdir().unwrap();
        let (source, kept) = (dir.path().join(FILE), dir.path().join("engine"));
        std::fs::write(&source, "first").unwrap();
        let target = copy(&source, &kept).unwrap();
        assert_eq!((target.clone(), std::fs::read_to_string(&target).unwrap()), (kept.join(FILE), "first".to_string()));
        // The same build is left alone, so what runs keeps its file.
        std::fs::write(&target, "as it is").unwrap();
        assert_eq!(std::fs::read_to_string(copy(&source, &kept).unwrap()).unwrap(), "as it is");
        std::fs::write(&source, "the next one").unwrap();
        std::fs::write(kept.join(".new-1-ade-agent"), "half").unwrap();
        assert_eq!(std::fs::read_to_string(copy(&source, &kept).unwrap()).unwrap(), "the next one");
        let mut left: Vec<_> = std::fs::read_dir(&kept).unwrap().flatten().map(|file| file.file_name().to_string_lossy().into_owned()).filter(|name| !name.starts_with(".old-")).collect();
        left.sort();
        assert_eq!(left, [FILE, "build"]);
        assert!(copy(&dir.path().join("missing"), &kept).is_err());
    }

    #[test]
    fn only_its_own_name_means_the_agent_of_the_app() {
        assert_eq!((resolved("codex"), resolved("/opt/agent"), resolved("")), ("codex".into(), "/opt/agent".into(), String::new()));
    }
}
