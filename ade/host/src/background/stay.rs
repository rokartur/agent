//! Agent without its window: `run_in_background` keeps it at work when the main window closes, so jobs and routines
//! go on, and a login item starts it hidden. The item is one small file of the user's own, or one value under `Run` on Windows; its being there is the setting. macOS and Linux read it at the next login.

#[cfg(any(not(windows), test))]
use std::path::Path;
use std::path::PathBuf;

use ade_core::store::Store;
use serde::Serialize;

/// Starts without showing the main window.
pub const FLAG: &str = "--background";
#[cfg(target_os = "macos")]
const LABEL: &str = "com.rokartur.agent.window";
#[cfg(windows)]
const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Stay {
    /// `run_in_background`: closing the window hides it and the work goes on.
    pub enabled: bool,
    /// `policy.json` sets `run_in_background`, so it cannot be changed here.
    pub locked: bool,
    /// Agent starts at login, without its window.
    pub at_login: bool,
}

pub fn state(store: &Store) -> Stay {
    Stay { enabled: store.settings(None).run_in_background, locked: store.locked(&["run_in_background"]), at_login: at_login() }
}

/// What the login item and, off macOS, an `agent://` link start: the app's bundle on macOS, the AppImage's own file, else this executable.
pub(crate) fn program() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    return bundle(&exe).ok_or_else(|| "Agent does not run from an app here, so it cannot start at login.".to_string());
    #[cfg(not(target_os = "macos"))]
    Ok(std::env::var_os("APPIMAGE").map_or(exe, PathBuf::from))
}

#[cfg(any(target_os = "macos", test))]
fn bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|path| path.extension().is_some_and(|ending| ending == "app")).map(Path::to_path_buf)
}

/// A launch agent that opens the app without bringing it to the front. It is not kept alive: a quit is a quit.
#[cfg(any(target_os = "macos", test))]
fn launch_agent(label: &str, app: &Path) -> String {
    let escaped = app.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{label}</string>
	<key>ProgramArguments</key>
	<array>
		<string>/usr/bin/open</string>
		<string>-g</string>
		<string>{escaped}</string>
		<string>--args</string>
		<string>{FLAG}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
</dict>
</plist>
"#
    )
}

/// `path` as one quoted word of a desktop entry's `Exec`, as the Desktop Entry specification says.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn exec_word(path: &Path) -> String {
    let mut word = String::new();
    for letter in path.to_string_lossy().chars() {
        match letter {
            // Once for the quoted argument and once for the file's own escapes.
            '\\' => word.push_str(r"\\\\"),
            '"' | '`' | '$' => word.extend(['\\', '\\', letter]),
            '%' => word.push_str("%%"),
            '\n' => word.push_str(r"\n"),
            letter => word.push(letter),
        }
    }
    format!("\"{word}\"")
}

/// A desktop entry in the autostart folder.
#[cfg(any(target_os = "linux", test))]
fn autostart(exe: &Path) -> String {
    format!("[Desktop Entry]\nType=Application\nName=Agent\nExec={} {FLAG}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n", exec_word(exe))
}

#[cfg(target_os = "macos")]
fn item() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

#[cfg(target_os = "linux")]
fn item() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart/com.rokartur.agent.desktop"))
}

#[cfg(target_os = "macos")]
fn text() -> Result<String, String> {
    Ok(launch_agent(LABEL, &program()?))
}

#[cfg(target_os = "linux")]
fn text() -> Result<String, String> {
    Ok(autostart(&program()?))
}

#[cfg(not(windows))]
pub fn at_login() -> bool {
    item().is_some_and(|item| item.is_file())
}

/// The start of the app and the settings page change the item one after the other: the first never puts back what the
/// second took away.
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn set_at_login(on: bool) -> Result<(), String> {
    let _turn = CHANGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    write(on)
}

#[cfg(not(windows))]
fn write(on: bool) -> Result<(), String> {
    let item = item().ok_or("There is no home folder.")?;
    let failed = |error: std::io::Error| format!("Cannot change {}: {error}", item.display());
    if on {
        let text = text()?;
        std::fs::create_dir_all(item.parent().expect("the item is in a folder")).and_then(|()| std::fs::write(&item, text)).map_err(failed)
    } else {
        std::fs::remove_file(&item).or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) }).map_err(failed)
    }
}

/// An app that moved since is started from where it is now.
#[cfg(not(windows))]
pub fn refresh() {
    let _turn = CHANGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let (Some(item), Ok(text)) = (item(), text())
        && std::fs::read_to_string(&item).is_ok_and(|kept| kept != text)
        && let Err(error) = write(true)
    {
        eprintln!("ade: {error}");
    }
}

#[cfg(windows)]
fn reg(args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|error| error.to_string())
}

#[cfg(windows)]
pub fn at_login() -> bool {
    reg(&["query", RUN, "/v", "Agent"]).is_ok_and(|output| output.status.success())
}

#[cfg(windows)]
fn write(on: bool) -> Result<(), String> {
    let output = if on {
        reg(&["add", RUN, "/v", "Agent", "/t", "REG_SZ", "/d", &format!("\"{}\" {FLAG}", program()?.display()), "/f"])?
    } else if at_login() {
        reg(&["delete", RUN, "/v", "Agent", "/f"])?
    } else {
        return Ok(());
    };
    if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
}

#[cfg(windows)]
pub fn refresh() {
    let _turn = CHANGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if at_login()
        && let Err(error) = write(true)
    {
        eprintln!("ade: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_item_opens_the_app_hidden_whatever_its_path() {
        let app = bundle(Path::new("/Applications/A & B/Agent.app/Contents/MacOS/ade-tauri")).unwrap();
        assert_eq!(app, Path::new("/Applications/A & B/Agent.app"));
        assert!(bundle(Path::new("/usr/bin/ade-tauri")).is_none());
        let plist = launch_agent("x", &app);
        assert!(plist.contains("<string>/Applications/A &amp; B/Agent.app</string>") && plist.contains("<string>--background</string>") && !plist.contains("KeepAlive"));
        assert!(autostart(Path::new("/opt/a $b/100%/agent")).contains("Exec=\"/opt/a \\\\$b/100%%/agent\" --background\n"));
    }
}
