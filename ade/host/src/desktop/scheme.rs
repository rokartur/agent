//! Tells the system that `agent://` links are Agent's, at each start, so an app that moved is found again. macOS reads
//! the scheme from Info.plist. Windows gets the user's own class in the registry, and Linux a hidden desktop entry made
//! the scheme's default handler, after T3 Code's `apps/desktop/src/app/DesktopLinuxUrlHandler.ts` at 3f4e5a2. A link
//! then starts Agent with the link as an argument, which a running Agent takes over (`ade_core::instance`).

use std::path::Path;
#[cfg(target_os = "linux")]
use std::time::Duration;

/// Its own file, not the name of an entry someone made for the app: a dock matches windows to those.
#[cfg(target_os = "linux")]
const ENTRY: &str = "com.rokartur.agent.links.desktop";
#[cfg(target_os = "linux")]
const TOOL_TIMEOUT: Duration = Duration::from_secs(5);

/// Registers `program`, started with `args` before the link.
#[cfg(windows)]
pub fn register(program: &Path, args: &[String]) -> Result<(), String> {
    ade_core::link::register(program, args)
}

#[cfg(target_os = "linux")]
pub fn register(program: &Path, args: &[String]) -> Result<(), String> {
    let folder = dirs::data_dir().ok_or("There is no home folder.")?.join("applications");
    let (path, text) = (folder.join(ENTRY), entry(program, args));
    // Left alone when it is right: a browser may be reading it.
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, text)).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    }
    // GLib finds a scheme's handlers through this cache. Without the tool xdg-mime still makes Agent the default.
    if let Err(error) = run("update-desktop-database", &[&folder.to_string_lossy()]) {
        eprintln!("ade: {error}");
    }
    run("xdg-mime", &["default", ENTRY, "x-scheme-handler/agent"]).map_err(|error| format!("Cannot make Agent open agent:// links: {error}"))
}

#[cfg(target_os = "linux")]
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    use crate::project_sources::run::{RunError, run};
    let mut command = std::process::Command::new(program);
    command.args(args);
    match run(command, TOOL_TIMEOUT) {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!("{program} ended with {}", output.status)),
        Err(RunError::Missing) => Err(format!("{program} is not installed")),
        Err(RunError::TimedOut) => Err(format!("{program} did not finish")),
        Err(RunError::Other(error)) => Err(format!("{program}: {error}")),
    }
}

/// The hidden entry that opens links. An older xdg-open looks for the first word of `Exec` as it stands, quotes
/// included, so a path is quoted only when it has to be.
#[cfg(target_os = "linux")]
fn entry(program: &Path, args: &[String]) -> String {
    let plain = program.to_string_lossy();
    let program = if plain.contains(|letter: char| letter.is_whitespace() || r#""'\><~|&;$*?#()`"#.contains(letter)) { crate::background::stay::exec_word(program) } else { plain.replace('%', "%%") };
    let args: String = args.iter().map(|arg| format!(" {arg}")).collect();
    format!("[Desktop Entry]\nType=Application\nName=Agent\nExec={program}{args} %U\nTerminal=false\nNoDisplay=true\nStartupNotify=false\nMimeType=x-scheme-handler/agent;\n")
}
