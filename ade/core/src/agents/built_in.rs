//! ADE's own agent: the program `ade-agent` that comes with the app (ade/agent), made of the engine the `agent` CLI has.
//! The command line of its sessions says `agent`, as it always did in saved sessions and settings. An `agent` on `PATH`
//! is the CLI, a program of its own: only a build without `ade-agent` beside it runs that one.

use std::path::{Path, PathBuf};
use std::process::Command;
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

/// The copy of `source` and its tools in `dir`, made anew when `source` is another build.
fn copy(source: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let (target, mark) = (dir.join(FILE), dir.join("build"));
    let about = source.metadata()?;
    let changed = about.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let build = format!("{} {} {changed}", env!("CARGO_PKG_VERSION"), about.len());
    if target.is_file() && std::fs::read_to_string(&mark).is_ok_and(|kept| kept == build) {
        return Ok(target);
    }
    empty(dir)?;
    if let Some(tools) = tools(source) {
        copy_folder(&tools, &dir.join("tools"))?;
        let blood = dir.join("tools").join(".agent-blood");
        // Blood is built for macOS 15 and a recent glibc. Where it does not start, rg and the others stay.
        if !Command::new(blood.join("bin").join("bgrep")).arg("--version").output().is_ok_and(|output| output.status.success()) {
            let _ = std::fs::remove_dir_all(blood);
        }
    }
    replace(source, &target)?;
    std::fs::write(&mark, build)?;
    Ok(target)
}

/// The folder package.sh puts the tools of `agent` in, as the engine looks for it (cli/src/process.rs).
fn tools(agent: &Path) -> Option<PathBuf> {
    let beside = agent.parent()?;
    [beside.join("tools"), beside.with_file_name("Resources").join("tools")].into_iter().find(|dir| dir.is_dir())
}

/// Creates `dir`, or removes from it the copies that ran when an update replaced them and one that was not finished.
fn empty(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for old in std::fs::read_dir(dir)?.flatten().filter(|old| old.file_name().to_string_lossy().starts_with('.')) {
        let _ = std::fs::remove_file(old.path());
    }
    Ok(())
}

fn copy_folder(source: &Path, dir: &Path) -> std::io::Result<()> {
    empty(dir)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = dir.join(entry.file_name());
        if entry.file_type()?.is_dir() { copy_folder(&entry.path(), &target)? } else { replace(&entry.path(), &target)? }
    }
    Ok(())
}

fn replace(source: &Path, target: &Path) -> std::io::Result<()> {
    let (pid, name) = (std::process::id(), target.file_name().unwrap_or_default().to_string_lossy());
    let staged = target.with_file_name(format!(".new-{pid}-{name}"));
    std::fs::copy(source, &staged)?;
    // Windows renames a program that runs but does not replace it.
    if cfg!(windows) && target.exists() {
        std::fs::rename(target, target.with_file_name(format!(".old-{pid}-{name}")))?;
    }
    std::fs::rename(&staged, target)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn the_copy_takes_the_tools_along_and_leaves_out_blood_that_does_not_start() {
        let root = std::env::temp_dir().join(format!("ade-engine-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (app, dir) = (root.join("app"), root.join("engine"));
        let write = |path: &str, text: &str| {
            let path = app.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        write(FILE, "engine 1");
        write("tools/rg", "rg 1");
        write("tools/.agent-blood/bin/bgrep", "#!/bin/sh\n");
        write("tools/.agent-blood/shims/rg", "shim");
        copy(&app.join(FILE), &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("tools/rg")).unwrap(), "rg 1");
        assert!(dir.join("tools/.agent-blood/shims/rg").is_file());

        write(FILE, "engine 2.0");
        write("tools/rg", "rg 2");
        write("tools/.agent-blood/bin/bgrep", "#!/bin/sh\nexit 1\n");
        copy(&app.join(FILE), &dir).unwrap();
        let rg = dir.join("tools/rg");
        assert_eq!((std::fs::read_to_string(&rg).unwrap().as_str(), rg.metadata().unwrap().permissions().mode() & 0o777), ("rg 2", 0o755));
        assert!(!dir.join("tools/.agent-blood").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
